// SPDX-License-Identifier: GPL-3.0
//! SQLite 存储（rusqlite，bundled）。对应 docs/03 §2 的表结构草案。
use crate::audio_meta::quality_tier_from_parts;
use crate::config::Config;
use crate::Result;
use anyhow::bail;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
/// 再导出连接类型，便于 CLI/GUI 在不直接依赖 rusqlite 的情况下引用。
pub use rusqlite::Connection as SqliteConnection;
/// v1.5.14：曲源候选缓存结构版本。v0.23.17 起 format/target 按 lofty 探测的
/// 真实容器生成；旧版缓存（schema_version=0）存的是按文件后缀推导的 Candidate，
/// 命中即跳过探测，导致「后缀 .mp3、内容 fLaC」一直被按 mp3 归位，必须失效重抽。
/// v1.5.18：derive_names 不再把父目录名当歌手、改为解析文件名，旧候选中的
/// `artist="CloudMusic"` 等错误身份必须失效重抽。
pub const SOURCE_CACHE_SCHEMA_VERSION: i64 = 3;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize)]
pub struct TrackView {
    /// 下载记录自增主键，恒有值；播放/详情/封面一律以此检索（本地文件 song_id 可空）。
    pub local_id: i64,
    pub song_id: Option<i64>,
    pub name: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub format: Option<String>,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub bitrate: Option<i64>,
    pub channels: Option<i64>,
    pub duration_ms: Option<i64>,
    pub quality_tier: Option<String>,
    pub file_size: i64,
    pub file_path: String,
    /// 首次入库（导入）时刻，UNIX **毫秒**；更新元数据时不覆盖，保留「首次加入曲库」的时间。
    /// 旧库迁移时由 `downloaded_at` / `file_mtime` 回填，可能为 NULL。
    pub imported_at: Option<i64>,
    /// 音频文件的**文件系统创建时间**，UNIX 毫秒。
    /// Windows 取 birth time；某些平台拿不到创建时间时退化为文件修改时间。
    pub created_at: Option<i64>,
    /// 收藏标记（用户侧「已收藏」）。SQLite 存储为 INTEGER（0/1），读取时转 bool。
    pub favorite: bool,
    /// #28：曲级流派 / 发行年份（音频标签）。空串视为无流派，前端按「空字段不渲染」处理。
    pub genre: Option<String>,
    pub year: Option<i64>,
    /// 歌曲列表「有歌词」标记——与 `lyrics::get_lyrics` 同源：同名 `.lrc` 侧车或音频内嵌歌词命中即为 true。
    pub has_lyrics: bool,
    /// v0.17.7：文件当前不可访问（404 / 扫描判定），UI 以 ⚠ 标记展示；不代表记录被删除。
    pub unavailable: bool,
}

#[derive(Debug, Clone)]
pub struct ScanStats {
    pub scanned: u32,
    pub inserted: u32,
    pub updated: u32,
    /// 本次扫描清理的孤儿记录数（磁盘上已不存在的文件）。
    pub removed: u32,
    /// v0.17.7：本次扫描新标记为不可访问的曲目数（不删记录）。
    pub marked: u32,
    /// v0.17.7：本次扫描复核后恢复可访问的曲目数（清标）。
    pub recovered: u32,
    /// FR-22：本次扫描登记为「重复待决策」的文件数（P1① 静默登记，启动不弹窗）。
    pub held: u32,
    /// 扫描发现的散落加密文件（不在旧 ing/ncm 暂存目录 / .mt 内）。
    /// 由前端弹窗询问是否处理（v0.17.3：原件不删不挪，有工具才转换入库、无工具跳过）。
    pub loose_encrypted: Vec<String>,
}

/// 扫描时一次读入内存的文件级增量清单（供增量门控判断是否需重新抽取音质元数据）。
#[derive(Debug, Clone)]
pub struct ScanIndexEntry {
    pub size: i64,
    pub mtime: Option<i64>,
    pub created_at: Option<i64>,
    /// `genre IS NOT NULL` 视为已尝试抽取（空串=尝试过但无标签）。
    pub tags_extracted: bool,
}

pub type ScanIndex = HashMap<String, ScanIndexEntry>;

/// 未变更文件需要校正的文件系统创建时间（扫描末尾单事务批量写）。
#[derive(Debug, Clone)]
pub struct CreatedAtFix {
    pub path: String,
    pub created_ms: i64,
}

/// 快速扫描的目录指纹：mtime + 子项数命中时整棵子树跳过文件枚举，
/// 仅按 `child_dirs` 递归到各子目录继续做指纹比对。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirCacheRow {
    pub dir_path: String,
    pub mtime_secs: i64,
    pub child_count: i64,
    pub audio_count: u32,
    pub child_dirs: Vec<String>,
}

/// v0.19.1：单个曲源文件的候选缓存命中信息。
#[derive(Debug, Clone)]
pub struct SourceCacheRow {
    pub path: String,
    pub size: i64,
    pub mtime: i64,
    /// `duplicates::Candidate` 的 JSON 快照。
    pub candidate: String,
}

/// v0.19.4：曲源整源跳过状态。`dirs` 为源目录树的指纹清单，
/// `last_result` 为上次 `ImportResult` 的 JSON，跳过时原样回放计数。
#[derive(Debug, Clone)]
pub struct SourceState {
    pub source_id: String,
    pub lib_rev: i64,
    pub dirs: Vec<DirCacheRow>,
    pub last_result: String,
}

/// 连接级 PRAGMA：外键约束 + WAL 读并发所需的 busy_timeout。
/// WAL 是库文件级持久设置，写连接打开时开启一次即可；每条连接重设无害。
fn apply_pragmas(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 5000;",
    )?;
    Ok(())
}

/// 按 config 初始化（打开写连接 + 建表）。开启外键约束与 WAL。
pub fn open(cfg: &Config) -> Result<Connection> {
    std::fs::create_dir_all(&cfg.paths.app_data)?;
    let db_path = cfg.paths.app_data.join("library.db");
    let conn = Connection::open(&db_path)?;
    apply_pragmas(&conn)?;
    init_schema(&conn)?;
    Ok(conn)
}

/// 打开只读连接：不跑 init_schema（避免读连接参与 DDL / 破坏性迁移分支），
/// 供纯读 handler 使用。WAL 下读不阻塞写，导入/扫描期间列表与播放可读。
/// 必须在写连接 `open()` 之后调用（库与表已就绪）。
pub fn open_read(cfg: &Config) -> Result<Connection> {
    let db_path = cfg.paths.app_data.join("library.db");
    let conn = Connection::open(&db_path)?;
    apply_pragmas(&conn)?;
    Ok(conn)
}

fn init_schema(conn: &Connection) -> Result<()> {
    // 迁移：本清理阶段（2026-11）重建了 playlists / playlist_items 表，去掉网易云时代遗留的
    // kind / playlist_id 等列。对已存在的旧结构表（早期开发版/测试库）直接丢弃并重建——
    // 旧 playlists 属于网易云同步，业务已移除，无保留价值；playlist_items 随之级联丢弃。
    let legacy: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('playlists') WHERE name='kind'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if legacy > 0 {
        // 先删子表再删父表（外键开启时顺序敏感）。
        conn.execute_batch(
            "DROP TABLE IF EXISTS playlist_items; DROP TABLE IF EXISTS playlists;",
        )?;
    }
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS download_records (
            local_id      INTEGER PRIMARY KEY AUTOINCREMENT,
            song_id       INTEGER,                -- 可空：保留列（历史/未来关联），本地文件为 NULL
            source_kind   TEXT NOT NULL,
            status        TEXT NOT NULL,
            file_path     TEXT,
            name          TEXT,                   -- 冗余存储，供列表/详情直取（本地文件 song_id 为 NULL）
            artist        TEXT,
            album         TEXT,
            duration_ms   INTEGER,
            format        TEXT,
            sample_rate   INTEGER,
            bit_depth     INTEGER,
            bitrate       INTEGER,
            channels      INTEGER,
            quality_tier  TEXT,
            file_size     INTEGER,
            file_mtime    INTEGER,                -- 增量门控：文件修改时间（秒），用于跳过未变文件的 lofty 抽取
            imported_at   INTEGER,                -- 首次入库时刻（UNIX 毫秒）；UPDATE 不覆盖
            created_at    INTEGER,                -- 音频文件创建时间（UNIX 毫秒）；文件系统 birth time
            fail_reason   TEXT,
            downloaded_at TEXT,
            ncm_origin_id TEXT,                  -- v0.14.0：NCM 转换产物的来源曲源 id（转换短路键的一部分）
            ncm_original_name TEXT,              -- v0.14.0：NCM 转换产物的原始 .ncm 文件名（不含路径）
            ncm_original_size INTEGER,           -- v0.17.5：原始 .ncm 文件大小（字节），短路键第三部分
            unavailable INTEGER DEFAULT 0,       -- v0.17.7：文件当前不可访问标记（0=可访问，1=不可访问）
            unavailable_at INTEGER,              -- v0.17.7：首次标记为不可访问的时刻（UNIX 毫秒）
            has_lyrics INTEGER                   -- v1.3.11：歌词存在性缓存（NULL=待计算，0/1=已算）；列表零磁盘 IO
        );
        CREATE TABLE IF NOT EXISTS playlists (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            name          TEXT NOT NULL,
            created_at    TEXT DEFAULT CURRENT_TIMESTAMP
        );
        CREATE TABLE IF NOT EXISTS playlist_items (
            playlist_id   INTEGER NOT NULL,
            local_id      INTEGER NOT NULL,
            position      INTEGER NOT NULL,
            added_at      TEXT DEFAULT CURRENT_TIMESTAMP,
            PRIMARY KEY (playlist_id, local_id),
            FOREIGN KEY (playlist_id) REFERENCES playlists(id) ON DELETE CASCADE
        );
        CREATE INDEX IF NOT EXISTS idx_dr_path ON download_records(file_path);
        -- v0.19.2：判重身份索引。existing_for 的 WHERE 用 lower(COALESCE(...)) 与
        -- duration_ms/1000，表达式必须逐字一致才能命中；避免每首歌一次全表扫描。
        CREATE INDEX IF NOT EXISTS idx_dr_identity
            ON download_records(lower(COALESCE(artist,'')), lower(COALESCE(name,'')), duration_ms/1000)
            WHERE status='downloaded' AND file_path IS NOT NULL;
        -- v0.19.4：库版本计数器。用触发器覆盖所有 download_records 写路径，
        -- 曲源整源跳过据此判断"库未变"，避免漏 bump 导致删歌后不再从曲源恢复。
        CREATE TABLE IF NOT EXISTS library_meta (
            key TEXT PRIMARY KEY,
            value INTEGER NOT NULL
        );
        INSERT OR IGNORE INTO library_meta(key, value) VALUES('lib_rev', 0);
        CREATE TRIGGER IF NOT EXISTS trg_dr_rev_ins AFTER INSERT ON download_records
            BEGIN UPDATE library_meta SET value=value+1 WHERE key='lib_rev'; END;
        CREATE TRIGGER IF NOT EXISTS trg_dr_rev_upd AFTER UPDATE ON download_records
            BEGIN UPDATE library_meta SET value=value+1 WHERE key='lib_rev'; END;
        CREATE TRIGGER IF NOT EXISTS trg_dr_rev_del AFTER DELETE ON download_records
            BEGIN UPDATE library_meta SET value=value+1 WHERE key='lib_rev'; END;
        -- 曲源级状态：目录指纹 + 上次导入时的库版本 + 上次结果快照，用于整源跳过。
        CREATE TABLE IF NOT EXISTS source_state (
            source_id TEXT PRIMARY KEY,
            lib_rev INTEGER NOT NULL,
            dirs TEXT NOT NULL,
            last_result TEXT NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_pi_playlist ON playlist_items(playlist_id);
        -- v1.7.6：邻居定位索引。move_playlist_item 按 (playlist_id, position, local_id)
        -- 直接取上/下一项，避免每次 ±1 拖拽全表 ORDER BY 扫描。
        CREATE INDEX IF NOT EXISTS idx_pi_order ON playlist_items(playlist_id, position, local_id);
        -- v0.17.8：NCM 转换短路缓存。与 download_records 的 ncm_origin 三列解耦，
        -- 转换后无论入库还是判重跳过都记一条，避免旧库 NULL 列导致短路永不命中、
        -- 以及「转换→判 Skip→不写标记→重复转换」死循环。主键即短路三元组。
        CREATE TABLE IF NOT EXISTS ncm_processed (
            source_key TEXT NOT NULL,
            ncm_name TEXT NOT NULL,
            ncm_size INTEGER NOT NULL,
            processed_at INTEGER NOT NULL,
            PRIMARY KEY (source_key, ncm_name, ncm_size)
        );
        -- v0.18.11：可选快速扫描的目录指纹。仅在 [import].fast_scan 开启时读写；
        -- audio_count 用于跳过目录时保持 scanned 计数语义，child_dirs 为 JSON 数组。
        CREATE TABLE IF NOT EXISTS scan_dir_cache (
            dir_path TEXT PRIMARY KEY,
            mtime_secs INTEGER NOT NULL,
            child_count INTEGER NOT NULL,
            audio_count INTEGER NOT NULL,
            child_dirs TEXT NOT NULL
        );
        -- v0.19.1：曲源导入 C-like 缓存。命中 (source_id, path, size, mtime) 时复用
        -- 上次抽取的 Candidate（含标签/音质），跳过 lofty 与 sidecar 探测；判重仍走当前库状态。
        CREATE TABLE IF NOT EXISTS source_file_cache (
            source_id TEXT NOT NULL,
            path TEXT NOT NULL,
            size INTEGER NOT NULL,
            mtime INTEGER NOT NULL,
            candidate TEXT NOT NULL,
            schema_version INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (source_id, path)
        );
        "#,
    )?;
    // 增量门控需要 file_mtime 列；对已有库做无破坏迁移（CREATE TABLE IF NOT EXISTS 不会补列）。
    let has_mtime: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('download_records') WHERE name='file_mtime'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map(|c| c > 0)
        .unwrap_or(false);
    if !has_mtime {
        conn.execute_batch("ALTER TABLE download_records ADD COLUMN file_mtime INTEGER;")?;
    }
    // 时间列（导入时间 / 文件创建时间）：同样对已有库无破坏迁移。
    // 旧记录没有这两列 → 回填近似值，保证升级后列表立刻有内容可显示：
    //   imported_at ← downloaded_at（datetime('now') 是 UTC 文本，strftime('%s') 按 UTC 解析），
    //                 缺失时退到 file_mtime；
    //   created_at  ← file_mtime（文件修改时间，秒）。
    for col in ["imported_at", "created_at"] {
        let has: bool = conn
            .query_row(
                &format!(
                    "SELECT COUNT(*) FROM pragma_table_info('download_records') WHERE name='{col}'"
                ),
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|c| c > 0)
            .unwrap_or(false);
        if has {
            continue;
        }
        conn.execute_batch(&format!(
            "ALTER TABLE download_records ADD COLUMN {col} INTEGER;"
        ))?;
        let backfill = if col == "imported_at" {
            "UPDATE download_records SET imported_at =
                 COALESCE(CAST(strftime('%s', downloaded_at) AS INTEGER) * 1000,
                          file_mtime * 1000)
             WHERE imported_at IS NULL;"
        } else {
            "UPDATE download_records SET created_at = file_mtime * 1000
             WHERE created_at IS NULL;"
        };
        conn.execute_batch(backfill)?;
    }
    // 收藏标记：无破坏迁移，默认 0（未收藏）。旧记录无需回填。
    let has_fav: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('download_records') WHERE name='favorite'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map(|c| c > 0)
        .unwrap_or(false);
    if !has_fav {
        conn.execute_batch(
            "ALTER TABLE download_records ADD COLUMN favorite INTEGER DEFAULT 0;",
        )?;
    }
    // #28：曲级流派 / 年份，无破坏迁移。旧记录两列保持 NULL，
    // 由扫描增量门控识别为「从未抽取过标签」而下探一次（用户拍板的回填策略）。
    // genre 约定：NULL=从未尝试；''=已尝试但文件无此标签；非空=实际流派。
    for (col, decl) in [("genre", "TEXT"), ("year", "INTEGER")] {
        let has_col: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('download_records') WHERE name=?1",
                params![col],
                |r| r.get::<_, i64>(0),
            )
            .map(|c| c > 0)
            .unwrap_or(false);
        if !has_col {
            conn.execute_batch(&format!(
                "ALTER TABLE download_records ADD COLUMN {col} {decl};"
            ))?;
        }
    }
    // v0.14.0：NCM 转换来源两列，无破坏迁移。旧记录保持 NULL（非转换产物）。
    // v0.17.5：追加 ncm_original_size，历史转换产物 size 为 NULL —— 查询侧据此降级为
    // 「不跳过」（宁可多转一次），由导入侧转换成功后回填 size 闭环。
    for (col, decl) in [
        ("ncm_origin_id", "TEXT"),
        ("ncm_original_name", "TEXT"),
        ("ncm_original_size", "INTEGER"),
        ("unavailable", "INTEGER DEFAULT 0"),
        ("unavailable_at", "INTEGER"),
        ("has_lyrics", "INTEGER"),
    ] {
        let has_col: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('download_records') WHERE name=?1",
                params![col],
                |r| r.get::<_, i64>(0),
            )
            .map(|c| c > 0)
            .unwrap_or(false);
        if !has_col {
            conn.execute_batch(&format!(
                "ALTER TABLE download_records ADD COLUMN {col} {decl};"
            ))?;
        }
    }
    // v1.5.14：曲源候选缓存版本列。旧库无此列 → 默认 0 < SOURCE_CACHE_SCHEMA_VERSION，
    // 读取侧自动忽略旧候选、下次导入按真实容器重抽，避免「旧缓存锁死错误扩展名」。
    let has_cache_ver: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('source_file_cache') WHERE name='schema_version'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map(|c| c > 0)
        .unwrap_or(false);
    if !has_cache_ver {
        conn.execute_batch(
            "ALTER TABLE source_file_cache ADD COLUMN schema_version INTEGER NOT NULL DEFAULT 0;",
        )?;
    }
    // v0.14.0：索引必须在补列迁移之后创建——旧库在建表批次时尚无这两列，
    // 提前建索引会报错并跳过整个迁移（由 legacy_schema_migrates_idempotently 守护）。
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_dr_ncm_origin
             ON download_records(ncm_origin_id, ncm_original_name);",
    )?;
    // v0.17.5：三列短路索引。老库的两列索引 IF NOT EXISTS 不会改列，故另建新名索引；
    // 查询 WHERE id+name+size 走此覆盖索引。旧索引保留不删（幂等、无破坏）。
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_dr_ncm_origin_size
             ON download_records(ncm_origin_id, ncm_original_name, ncm_original_size);",
    )?;
    // v0.17.7：不可访问标记的复核扫描/筛选走此索引。
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_dr_unavailable
             ON download_records(unavailable, status);",
    )?;
    backfill_quality_tiers(conn)?;
    fix_mislabeled_extensions(conn)?;
    Ok(())
}

/// v0.22.8：一次性回填质量层级。旧启发式把 ≥320kbps 的有损文件标成 lossless、
/// 把 24bit/44.1kHz 标成 hires；这里按当前口径用已存元数据重算，不读音频文件。
/// 标记写在 library_meta('tier_v2')，每库只跑一次；触发的 lib_rev 自增是预期的一次性写。
pub fn backfill_quality_tiers(conn: &Connection) -> Result<usize> {
    let done: Option<i64> = conn
        .query_row(
            "SELECT value FROM library_meta WHERE key='tier_v2'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if done.is_some() {
        return Ok(0);
    }
    let rows: Vec<(i64, String, Option<i64>, Option<i64>, Option<i64>, String)> = {
        let mut stmt = conn.prepare(
            "SELECT local_id, COALESCE(format,''), sample_rate, bit_depth, bitrate,
                    COALESCE(quality_tier,'')
             FROM download_records
             WHERE status='downloaded' AND file_path IS NOT NULL
               AND (format IS NOT NULL OR sample_rate IS NOT NULL
                    OR bit_depth IS NOT NULL OR bitrate IS NOT NULL)",
        )?;
        let collected = stmt.query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
        collected
    };
    let tx = conn.unchecked_transaction()?;
    let mut update = tx.prepare(
        "UPDATE download_records SET quality_tier=?1 WHERE local_id=?2",
    )?;
    let mut changed = 0usize;
    for (id, format, sr, bd, br, old) in rows {
        let tier = quality_tier_from_parts(
            &format,
            sr.map(|v| v as u32),
            bd.map(|v| v as u8),
            br.map(|v| v as u32),
        );
        if tier == old {
            continue;
        }
        update.execute(params![tier, id])?;
        changed += 1;
    }
    drop(update);
    tx.execute(
        "INSERT OR REPLACE INTO library_meta(key, value) VALUES('tier_v2', 1)",
        [],
    )?;
    tx.commit()?;
    Ok(changed)
}

/// 轻量魔数嗅探：只读前 36 字节，筛出「真实容器可能与扩展名不符」的候选；
/// 命中的文件再交由 `audio_meta::extract` 精准确认，避免全库逐首完整解析。
fn sniff_ext_hint(path: &std::path::Path) -> Option<&'static str> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut buf = [0u8; 36];
    let n = file.read(&mut buf).ok()?;
    let b = &buf[..n];
    if b.starts_with(b"fLaC") {
        Some("flac")
    } else if b.starts_with(b"ID3") || (b.len() >= 2 && b[0] == 0xFF && (b[1] & 0xE0) == 0xE0) {
        Some("mp3")
    } else if b.starts_with(b"OggS") {
        Some("ogg")
    } else if b.starts_with(b"RIFF") && b.len() >= 12 && &b[8..12] == b"WAVE" {
        Some("wav")
    } else if b.len() >= 8 && &b[4..8] == b"ftyp" {
        Some("m4a")
    } else {
        None
    }
}

/// v1.5.14：一次性纠正「扩展名与真实音频容器不符」的存量曲目。
/// 典型场景：外部工具把 FLAC 音频写成 `.mp3`（网易云源目录常见），旧版候选缓存
/// 又按后缀归位并登记成 mp3，导致曲库出现「扩展名 .mp3、内容 fLaC」的歌曲。
/// 只处理 `download_records` 中已登记、魔数与后缀（或登记格式）明确不符的文件：
/// 精确 lofty 探测 → 重命名磁盘文件（stem 不变，同名 .lrc 不受影响）→ 同步
/// file_path / format / quality_tier。标记写在 library_meta('ext_fix_v1')，每库只跑一次；
/// 中途重命名失败不写标记，下次启动重试。
pub fn fix_mislabeled_extensions(conn: &Connection) -> Result<usize> {
    let done: Option<i64> = conn
        .query_row(
            "SELECT value FROM library_meta WHERE key='ext_fix_v1'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if done.is_some() {
        return Ok(0);
    }
    let rows: Vec<(i64, String, String)> = {
        let mut stmt = conn.prepare(
            "SELECT local_id, COALESCE(format,''), file_path
             FROM download_records
             WHERE status='downloaded' AND file_path IS NOT NULL",
        )?;
        let collected = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        collected
    };
    let mut changed = 0usize;
    let mut failed = false;
    for (id, stored_fmt, path_s) in rows {
        let path = std::path::Path::new(&path_s);
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let Some(hint) = sniff_ext_hint(path) else {
            continue;
        };
        if hint == ext && stored_fmt == hint {
            continue;
        }
        let meta = match crate::audio_meta::extract(path) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("扩展名纠正：探测失败 {}：{e}", path.display());
                continue;
            }
        };
        let real = meta.format.to_ascii_lowercase();
        if real.is_empty() || !crate::PLAYABLE_EXTS.contains(&real.as_str()) {
            continue;
        }
        let new_path = path.with_extension(&real);
        if new_path != path {
            if new_path.exists() {
                eprintln!(
                    "扩展名纠正：目标已存在，跳过 {} -> {}",
                    path.display(),
                    new_path.display()
                );
                continue;
            }
            if let Err(e) = std::fs::rename(path, &new_path) {
                eprintln!(
                    "扩展名纠正：重命名失败 {} -> {}：{e}",
                    path.display(),
                    new_path.display()
                );
                failed = true;
                continue;
            }
        }
        let tier = quality_tier_from_parts(&real, meta.sample_rate, meta.bit_depth, meta.bitrate);
        let new_s = new_path.to_string_lossy().to_string();
        if let Err(e) = conn.execute(
            "UPDATE download_records
             SET file_path=?1, format=?2, quality_tier=?3
             WHERE local_id=?4",
            params![new_s, real, tier, id],
        ) {
            // 文件已改名而 DB 更新失败：立刻回滚文件名，避免 DB 路径失配＋新文件孤儿。
            if let Err(re) = std::fs::rename(&new_path, path) {
                eprintln!(
                    "扩展名纠正：DB 更新失败且文件名回滚失败 {} -> {}：{e} / {re}",
                    new_path.display(),
                    path.display()
                );
            }
            return Err(e.into());
        }
        changed += 1;
        eprintln!("扩展名纠正：{} -> {}（{} / {}）", path_s, new_s, real, tier);
    }
    if !failed {
        conn.execute(
            "INSERT OR REPLACE INTO library_meta(key, value) VALUES('ext_fix_v1', 1)",
            [],
        )?;
    }
    Ok(changed)
}

/// 写入一条本地扫描/导入记录，幂等：同一 file_path 已存在则仅更新音质元数据。
/// 返回 true 表示新插入，false 表示已存在并更新。file_mtime 用于增量门控。
///
/// `created_at_ms` = 音频文件的文件系统创建时间（UNIX 毫秒）；`imported_at` 只在**新增**时
/// 由 SQL 取当前时刻写入，更新元数据时不覆盖 → 始终保留「首次加入曲库」的时间。
/// 「未指定来源」的持久化标记：历史歌曲 / 扫描 / NCM 回填 / 已删除曲源的孤儿归属。
/// 复用既有 `source_kind` 列（该列原本就硬编码为此值），避免 `ALTER TABLE` 与
/// `track_from_row()` 固定列序改动。
pub const UNSPECIFIED_SOURCE: &str = "local_scan";

/// v0.24.0：拖入歌曲专用曲源固定 id（不可删、可改名；无曲目时主界面隐藏）。
pub const DROP_SOURCE_ID: &str = "drop_inbox";

pub fn upsert_local_record(
    conn: &Connection,
    file_path: &str,
    name: &str,
    artist: Option<&str>,
    album: Option<&str>,
    duration_ms: Option<i64>,
    format: Option<&str>,
    sample_rate: Option<i64>,
    bit_depth: Option<i64>,
    bitrate: Option<i64>,
    channels: Option<i64>,
    quality_tier: Option<&str>,
    file_size: i64,
    file_mtime: i64,
    created_at_ms: Option<i64>,
    genre: Option<&str>,
    year: Option<i64>,
) -> Result<bool> {
    upsert_local_record_with_source(
        conn, file_path, name, artist, album, duration_ms, format, sample_rate, bit_depth,
        bitrate, channels, quality_tier, file_size, file_mtime, created_at_ms, genre, year, None,
        None, None,
    )
}

/// 与 `upsert_local_record` 相同，但可显式写曲源归属。
///
/// `source_id` 语义：
/// - `None` = 不改动已有归属（扫描 / 重扫 / 标签修正不得抹掉曲源信息）；
/// - `Some(id)` = 明确设为该曲源；替换决策用 `Some(UNSPECIFIED_SOURCE)` 归「未指定来源」。
///
/// 仅在 INSERT 时缺省回落 `UNSPECIFIED_SOURCE`。UPDATE 用 `COALESCE(?, source_kind)`
/// 一条语句同时满足「不改动」与「修正归属」两种语义，保留 `local_id` 及播放列表引用。
///
/// `ncm_origin`：v0.14.0 NCM 转换产物的来源信息 `(曲源 id, 原始 .ncm 文件名)`。
/// - `Some((id, name))` = 明确写入转换来源（转换短路键），INSERT/UPDATE 均写；
/// - `None` = 普通音频，不改动已有值（UPDATE 用 COALESCE 保留原值）。
///
/// `ncm_size`：v0.17.5 原始 .ncm 源文件大小（字节），与上面两列共同构成短路三元组。
/// `Some` 时 INSERT/UPDATE 均写；`None` 保留原值（普通音频 / 扫描刷新）。
pub fn upsert_local_record_with_source(
    conn: &Connection,
    file_path: &str,
    name: &str,
    artist: Option<&str>,
    album: Option<&str>,
    duration_ms: Option<i64>,
    format: Option<&str>,
    sample_rate: Option<i64>,
    bit_depth: Option<i64>,
    bitrate: Option<i64>,
    channels: Option<i64>,
    quality_tier: Option<&str>,
    file_size: i64,
    file_mtime: i64,
    created_at_ms: Option<i64>,
    genre: Option<&str>,
    year: Option<i64>,
    source_id: Option<&str>,
    ncm_origin: Option<(&str, &str)>,
    ncm_size: Option<i64>,
) -> Result<bool> {
    let (ncm_id, ncm_name) = match ncm_origin {
        Some((id, name)) => (Some(id), Some(name)),
        None => (None, None),
    };
    // v1.3.11：每次入库 / 文件变更时算一次歌词存在性并固化，列表/详情视图从此零文件 IO。
    // 仅发生在新增或元数据更新的记录上，未变文件的启动扫描完全不触发。
    let has_lyrics_val = crate::lyrics::has_lyrics_fast(std::path::Path::new(file_path));
    let existing: Option<i64> = conn
        .query_row(
            "SELECT local_id FROM download_records WHERE file_path=?1 AND status='downloaded'",
            params![file_path],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(rec_id) = existing {
        // 已存在：仅更新元数据（本地文件不再补建 songs 行，song_id 保持 NULL）。
        // imported_at 刻意不进 SET 列表：曲目重扫/标签修正不应改写首次导入时间。
        conn.execute(
            "UPDATE download_records SET name=?1,artist=?2,album=?3,duration_ms=?4,format=?5,
                sample_rate=?6,bit_depth=?7,bitrate=?8,channels=?9,quality_tier=?10,
                file_size=?11,file_mtime=?12,created_at=?13,genre=COALESCE(?14,''),year=?15,
                source_kind=COALESCE(?16,source_kind),
                ncm_origin_id=COALESCE(?18,ncm_origin_id),ncm_original_name=COALESCE(?19,ncm_original_name),
                ncm_original_size=COALESCE(?20,ncm_original_size),has_lyrics=?21
             WHERE local_id=?17",
            params![
                name, artist, album, duration_ms, format, sample_rate, bit_depth, bitrate,
                channels, quality_tier, file_size, file_mtime, created_at_ms, genre, year,
                source_id, rec_id, ncm_id, ncm_name, ncm_size, has_lyrics_val as i64
            ],
        )?;
        Ok(false)
    } else {
        // 新增：song_id 显式 NULL（本地文件不关联网易云）。
        conn.execute(
            "INSERT INTO download_records(song_id,source_kind,status,name,artist,album,duration_ms,
                file_path,format,sample_rate,bit_depth,bitrate,channels,quality_tier,file_size,
                file_mtime,imported_at,created_at,downloaded_at,genre,year,ncm_origin_id,ncm_original_name,
                ncm_original_size,has_lyrics)
             VALUES(NULL,COALESCE(?17,'local_scan'),'downloaded',?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,
                    CAST(strftime('%s','now') AS INTEGER)*1000,?14,datetime('now'),COALESCE(?15,''),?16,?18,?19,?20,?21)",
            params![
                name, artist, album, duration_ms, file_path, format, sample_rate, bit_depth,
                bitrate, channels, quality_tier, file_size, file_mtime, created_at_ms, genre, year,
                source_id, ncm_id, ncm_name, ncm_size, has_lyrics_val as i64
            ],
        )?;
        Ok(true)
    }
}

/// v0.14.0 / v0.17.5：NCM 转换前短路查询。判断该 (来源标识, 原始 .ncm 文件名, 原始大小)
/// 是否已有**同版本**转换产物入库；命中才跳过外部工具解码。
/// 带 size 是为了同名 .ncm 被更高清版本覆盖时（size 变大）不误跳过、让高清版正常入库。
/// 历史记录 size 为 NULL → `ncm_original_size=?3` 不匹配 → 降级为「不跳过」（宁可多转不丢歌）。
/// 查询走 idx_dr_ncm_origin_size 联合索引；查询失败由调用方降级为「不跳过」。
pub fn encrypted_conversion_exists(
    conn: &Connection,
    source_id: &str,
    original_name: &str,
    original_size: i64,
) -> Result<bool> {
    let found = conn
        .query_row(
            "SELECT 1 FROM download_records
             WHERE status='downloaded'
               AND ncm_origin_id=?1 AND ncm_original_name=?2 AND ncm_original_size=?3
             LIMIT 1",
            params![source_id, original_name, original_size],
            |_| Ok(true),
        )
        .optional()?;
    Ok(found.is_some())
}

/// v0.17.5：NCM 转换产物源文件大小回填（短路闭环）。
/// 导入侧**每次实际转换成功后**按 (来源标识, 原始文件名) 把当前 .ncm 的 size 写回，
/// 使下次同版本扫描直接短路。覆盖两种场景：
/// - 老库记录 size=NULL → 回填后首次实现短路；
/// - 同名 .ncm 被新版覆盖且判重为等价/更差（不触发 upsert）→ 更新为新 size，
///   避免每次扫描都重复转换再跳过。
/// 库内同一 (id,name) 只有一条归位记录（upsert 按路径），不存在多版本共存，故可覆盖。
pub fn backfill_encrypted_original_size(
    conn: &Connection,
    source_id: &str,
    original_name: &str,
    original_size: i64,
) -> Result<usize> {
    let n = conn.execute(
        "UPDATE download_records SET ncm_original_size=?1
         WHERE status='downloaded' AND ncm_origin_id=?2 AND ncm_original_name=?3",
        params![original_size, source_id, original_name],
    )?;
    Ok(n)
}

/// v0.17.8：NCM 转换是否已处理过（短路查询，基于独立缓存表）。
/// 与 download_records 的 ncm_origin 三列无关 —— 旧库那三列为 NULL 时本表依然能命中。
/// 三元组 (来源标识, 原始 .ncm 文件名, 源字节数) 全等才算已处理；同名高清版 size 变大不命中。
pub fn encrypted_processed_exists(
    conn: &Connection,
    source_key: &str,
    ncm_name: &str,
    ncm_size: i64,
) -> Result<bool> {
    let found = conn
        .query_row(
            "SELECT 1 FROM ncm_processed
             WHERE source_key=?1 AND ncm_name=?2 AND ncm_size=?3
             LIMIT 1",
            params![source_key, ncm_name, ncm_size],
            |_| Ok(true),
        )
        .optional()?;
    Ok(found.is_some())
}

/// v0.17.8：记录一次 NCM 转换已处理（转换成功后**无条件**调用，不管后续判重是入库还是跳过）。
/// INSERT OR REPLACE：同三元组重复调用幂等；processed_at 取最新。
pub fn mark_encrypted_processed(
    conn: &Connection,
    source_key: &str,
    ncm_name: &str,
    ncm_size: i64,
) -> Result<()> {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    conn.execute(
        "INSERT OR REPLACE INTO ncm_processed(source_key, ncm_name, ncm_size, processed_at)
         VALUES(?1, ?2, ?3, ?4)",
        params![source_key, ncm_name, ncm_size, now_ms],
    )?;
    Ok(())
}

/// 更新某曲目的文件落点（切换文件结构方案重组时调用，docs/05 §4c）。
pub fn update_file_path(conn: &Connection, local_id: i64, file_path: &str) -> Result<()> {
    conn.execute(
        "UPDATE download_records SET file_path=?1 WHERE local_id=?2",
        params![file_path, local_id],
    )?;
    Ok(())
}

/// v1.5.0：编辑歌曲信息成功后，单事务把文件标签与新 (size, mtime) 同步到 DB 缓存。
/// 刻意不动 imported_at / created_at / source_kind / favorite / file_path，
/// 与扫描增量门控保持同一 stat 口径，避免下次扫描或切歌把编辑结果覆盖。
pub fn update_track_tags(
    conn: &Connection,
    local_id: i64,
    name: &str,
    artist: Option<&str>,
    album: Option<&str>,
    genre: Option<&str>,
    year: Option<i64>,
    file_size: i64,
    file_mtime: i64,
    has_lyrics: bool,
) -> Result<()> {
    conn.execute(
        "UPDATE download_records SET name=?1,artist=?2,album=?3,genre=COALESCE(?4,''),year=?5,
            file_size=?6,file_mtime=?7,has_lyrics=?8
         WHERE local_id=?9 AND status='downloaded'",
        params![
            name, artist, album, genre, year, file_size, file_mtime, has_lyrics as i64, local_id
        ],
    )?;
    Ok(())
}

// 行 → TrackView 映射（多个查询复用，保证列序一致，避免各查询各自维护字段顺序）。
// v1.3.11：has_lyrics 只读 DB 缓存列，行映射彻底零文件 IO；真源计算见 lyrics::has_lyrics_fast。
fn track_from_row(row: &rusqlite::Row) -> rusqlite::Result<TrackView> {
    Ok(TrackView {
        local_id: row.get(0)?,
        song_id: row.get(1)?,
        name: row.get(2)?,
        artist: row.get(3)?,
        album: row.get(4)?,
        format: row.get(5)?,
        sample_rate: row.get(6)?,
        bit_depth: row.get(7)?,
        bitrate: row.get(8)?,
        channels: row.get(9)?,
        duration_ms: row.get(10)?,
        quality_tier: row.get(11)?,
        file_size: row.get(12)?,
        file_path: row.get(13)?,
        imported_at: row.get(14)?,
        created_at: row.get(15)?,
        favorite: row.get::<_, i64>(16)? != 0,
        genre: row.get(17)?,
        year: row.get(18)?,
        has_lyrics: row.get::<_, Option<i64>>(20)?.unwrap_or(0) != 0,
        unavailable: row.get::<_, i64>(19)? != 0,
    })
}

/// 查询曲库中可播放曲目（来自 download_records 中 status='downloaded' 且有文件路径者）。
/// 直接读 download_records 的冗余列（本地文件 song_id 为 NULL，无需关联其它表）。
/// 支持按关键词（曲名/艺人/专辑）、音质层级（quality）、仅看收藏（favorite_only）过滤。
pub fn list_tracks(
    conn: &Connection,
    q: Option<&str>,
    quality: Option<&str>,
    favorite_only: bool,
    unavailable_only: bool,
) -> Result<Vec<TrackView>> {
    let mut sql = String::from(
        "SELECT dr.local_id, dr.song_id, dr.name, dr.artist, dr.album, dr.format, dr.sample_rate,
                dr.bit_depth, dr.bitrate, dr.channels, dr.duration_ms, dr.quality_tier, dr.file_size, dr.file_path, dr.imported_at, dr.created_at, dr.favorite, dr.genre, dr.year, dr.unavailable, dr.has_lyrics
         FROM download_records dr
         WHERE dr.status='downloaded' AND dr.file_path IS NOT NULL",
    );
    // 动态 WHERE：关键词 LIKE / 音质 quality_tier / 收藏 favorite。
    // 用 Vec<&dyn ToSql> 持有参数引用，避免在迭代器存活期间因 Vec 重分配导致悬垂引用。
    let mut text_vals: Vec<String> = Vec::new();
    let mut fav_val: i64 = 0;
    let mut has_fav = false;
    let mut clauses: Vec<String> = Vec::new();
    let mut idx = 1usize;
    if let Some(kw) = q {
        let kw = kw.trim();
        if !kw.is_empty() {
            text_vals.push(format!("%{kw}%"));
            clauses.push(format!(
                "(dr.name LIKE ?{idx} OR dr.artist LIKE ?{idx} OR dr.album LIKE ?{idx})"
            ));
            idx += 1;
        }
    }
    match quality {
        Some("lossless") | Some("hires") => {
            text_vals.push(quality.unwrap().to_string());
            clauses.push(format!("dr.quality_tier = ?{idx}"));
            idx += 1;
        }
        Some("lossless_up") => {
            text_vals.push("lossless".to_string());
            text_vals.push("hires".to_string());
            clauses.push(format!(
                "dr.quality_tier IN (?{idx}, ?{idx2})",
                idx = idx,
                idx2 = idx + 1
            ));
            idx += 2;
        }
        _ => {}
    }
    // v0.17.7：仅看不可访问曲目（正向筛选；默认关闭时全部含 ⚠ 标记项）。
    if unavailable_only {
        clauses.push("dr.unavailable = 1".to_string());
    }
    if favorite_only {
        clauses.push(format!("dr.favorite = ?{idx}"));
        fav_val = 1;
        has_fav = true;
        // favorite 是最后一个带参数的过滤条件，idx 不再被读取。
    }
    for c in &clauses {
        sql.push_str(" AND ");
        sql.push_str(c);
    }
    // v1.3.11：去掉历史 LIMIT 2000 硬顶——go 去逐行歌词 IO 后全量查询为纯内存读，
    // 且 EQ 分析 / 重组 / 播放查表原先都只能覆盖前 2000 首，大曲库会静默截断。
    sql.push_str(" ORDER BY dr.artist, dr.name");


    let mut args: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(text_vals.len() + 1);
    for v in &text_vals {
        args.push(v);
    }
    if has_fav {
        args.push(&fav_val);
    }

    let map = track_from_row;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(args), map)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// v1.7.4：搜索框联想下拉的轻量建议项（名称 + 副信息 + 命中曲目数）。
#[derive(Debug, Clone, Serialize, Default)]
pub struct SuggestItem {
    pub name: String,
    pub sub: String,
    pub count: i64,
}

/// v1.7.4：搜索联想结果——按「歌曲 / 歌手 / 专辑」三类各取最多 limit 条。
#[derive(Debug, Clone, Serialize, Default)]
pub struct SearchSuggest {
    pub q: String,
    pub songs: Vec<SuggestItem>,
    pub artists: Vec<SuggestItem>,
    pub albums: Vec<SuggestItem>,
    pub has_matches: bool,
}

/// v1.7.4：搜索联想查询——与 list_tracks 同口径（SQLite LIKE %kw%，% / _ 为通配符，
/// ASCII 不区分大小写），只取去重名称 + 曲目数，不构造完整 TrackView、不设全量 LIMIT。
/// 排序：前缀命中优先，其次按名称排序；每类 LIMIT limit。
pub fn suggest_search(conn: &Connection, q: &str, limit: i64) -> Result<SearchSuggest> {
    let kw = q.trim();
    if kw.is_empty() || limit <= 0 {
        return Ok(SearchSuggest::default());
    }
    let like = format!("%{}%", kw);
    let prefix = format!("{}%", kw);
    let mut songs = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT dr.name, COALESCE(MIN(dr.artist), ''), COUNT(*)
             FROM download_records dr
             WHERE dr.status='downloaded' AND dr.file_path IS NOT NULL AND dr.name LIKE ?1
             GROUP BY dr.name
             ORDER BY CASE WHEN dr.name LIKE ?2 THEN 0 ELSE 1 END, dr.name COLLATE NOCASE, dr.name
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![like, prefix, limit], |r| {
            Ok(SuggestItem { name: r.get(0)?, sub: r.get(1)?, count: r.get(2)? })
        })?;
        for row in rows { songs.push(row?); }
    }
    let mut artists = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT dr.artist, '', COUNT(*)
             FROM download_records dr
             WHERE dr.status='downloaded' AND dr.file_path IS NOT NULL AND dr.artist LIKE ?1
             GROUP BY dr.artist
             ORDER BY CASE WHEN dr.artist LIKE ?2 THEN 0 ELSE 1 END, dr.artist COLLATE NOCASE, dr.artist
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![like, prefix, limit], |r| {
            Ok(SuggestItem { name: r.get(0)?, sub: String::new(), count: r.get(2)? })
        })?;
        for row in rows { artists.push(row?); }
    }
    let mut albums = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT dr.album, '', COUNT(*)
             FROM download_records dr
             WHERE dr.status='downloaded' AND dr.file_path IS NOT NULL AND dr.album LIKE ?1
             GROUP BY dr.album
             ORDER BY CASE WHEN dr.album LIKE ?2 THEN 0 ELSE 1 END, dr.album COLLATE NOCASE, dr.album
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![like, prefix, limit], |r| {
            Ok(SuggestItem { name: r.get(0)?, sub: String::new(), count: r.get(2)? })
        })?;
        for row in rows { albums.push(row?); }
    }
    Ok(SearchSuggest {
        q: kw.to_string(),
        has_matches: !songs.is_empty() || !artists.is_empty() || !albums.is_empty(),
        songs, artists, albums,
    })
}

/// EQ 批量入队等内部任务用的轻量曲目行（不取 TrackView 展示字段，不读任何文件）。
#[derive(Debug, Clone)]
pub struct TrackMinimal {
    pub local_id: i64,
    pub artist: Option<String>,
    pub name: String,
    pub duration_ms: Option<i64>,
    pub file_path: String,
    pub format: Option<String>,
}

/// 全量轻量曲目查询：供 build_eq_jobs 使用，零文件 IO、无条数上限。
pub fn list_tracks_minimal(conn: &Connection) -> Result<Vec<TrackMinimal>> {
    let mut stmt = conn.prepare(
        "SELECT dr.local_id, dr.artist, dr.name, dr.duration_ms, dr.file_path, dr.format
         FROM download_records dr
         WHERE dr.status='downloaded' AND dr.file_path IS NOT NULL AND dr.unavailable = 0
         ORDER BY dr.local_id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(TrackMinimal {
            local_id: r.get(0)?,
            artist: r.get(1)?,
            name: r.get(2)?,
            duration_ms: r.get(3)?,
            file_path: r.get(4)?,
            format: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// 写入单曲歌词缓存（0/1）。由扫描补算 / 按需回填调用。
pub fn set_has_lyrics(conn: &Connection, local_id: i64, has: bool) -> Result<()> {
    conn.execute(
        "UPDATE download_records SET has_lyrics=?1 WHERE local_id=?2",
        params![has as i64, local_id],
    )?;
    Ok(())
}

/// 取待补算歌词缓存的曲目（has_lyrics IS NULL），按批返回供首屏后分批回填。
pub fn list_has_lyrics_pending(conn: &Connection, limit: i64) -> Result<Vec<(i64, String)>> {
    let mut stmt = conn.prepare(
        "SELECT local_id, file_path FROM download_records
         WHERE status='downloaded' AND file_path IS NOT NULL AND has_lyrics IS NULL
         ORDER BY local_id LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![limit], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// 取某本地记录的当前可播放文件路径（播放/封面服务用，按 local_id）。
pub fn lookup_path_by_local_id(conn: &Connection, local_id: i64) -> Result<Option<String>> {
    let p: Option<String> = conn
        .query_row(
            "SELECT file_path FROM download_records WHERE local_id=?1 AND status='downloaded'
             AND file_path IS NOT NULL ORDER BY local_id DESC LIMIT 1",
            params![local_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(p)
}

/// v1.4.0：播放服务取 (路径, 歌名, 歌手, 专辑)，用于黑名单硬拒绝。
pub fn lookup_audio_identity_by_local_id(
    conn: &Connection,
    local_id: i64,
) -> Result<Option<(String, String, Option<String>, Option<String>)>> {
    let row = conn
        .query_row(
            "SELECT file_path, name, artist, album FROM download_records
             WHERE local_id=?1 AND status='downloaded' AND file_path IS NOT NULL
             ORDER BY local_id DESC LIMIT 1",
            params![local_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    Ok(row)
}

/// v0.23.17：取单曲增量门控所需的 (路径, 大小, 修改时间秒)。
/// 供切歌自动刷新按 local_id 比对磁盘与库内记录；无记录返回 None。
pub fn lookup_track_stat_by_local_id(
    conn: &Connection,
    local_id: i64,
) -> Result<Option<(String, i64, Option<i64>)>> {
    let row: Option<(String, i64, Option<i64>)> = conn
        .query_row(
            "SELECT file_path, file_size, file_mtime FROM download_records
             WHERE local_id=?1 AND status='downloaded' AND file_path IS NOT NULL
             ORDER BY local_id DESC LIMIT 1",
            params![local_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(row)
}

/// 取某曲目的元数据（供详情面板），按 local_id 检索。
pub fn get_track_by_local_id(conn: &Connection, local_id: i64) -> Result<Option<TrackView>> {
    let opt: Option<TrackView> = conn
        .query_row(
            "SELECT dr.local_id, dr.song_id, dr.name, dr.artist, dr.album, dr.format, dr.sample_rate,
                    dr.bit_depth, dr.bitrate, dr.channels, dr.duration_ms, dr.quality_tier, dr.file_size, dr.file_path, dr.imported_at, dr.created_at, dr.favorite, dr.genre, dr.year, dr.unavailable, dr.has_lyrics
             FROM download_records dr
             WHERE dr.local_id=?1 AND dr.status='downloaded' AND dr.file_path IS NOT NULL
             ORDER BY dr.local_id DESC LIMIT 1",
            params![local_id],
            track_from_row,
        )
        .optional()?;
    Ok(opt)
}

/// 按归位后的文件路径取完整曲目视图（导入落库后回读增量明细用）。
/// 与 `get_track_by_local_id` 同一套列序，复用 `track_from_row`。
pub fn get_track_by_path(conn: &Connection, file_path: &str) -> Result<Option<TrackView>> {
    let opt: Option<TrackView> = conn
        .query_row(
            "SELECT dr.local_id, dr.song_id, dr.name, dr.artist, dr.album, dr.format, dr.sample_rate,
                    dr.bit_depth, dr.bitrate, dr.channels, dr.duration_ms, dr.quality_tier, dr.file_size, dr.file_path, dr.imported_at, dr.created_at, dr.favorite, dr.genre, dr.year, dr.unavailable, dr.has_lyrics
             FROM download_records dr
             WHERE dr.file_path=?1 AND dr.status='downloaded' AND dr.file_path IS NOT NULL
             ORDER BY dr.local_id DESC LIMIT 1",
            params![file_path],
            track_from_row,
        )
        .optional()?;
    Ok(opt)
}

/// 切换某曲目的收藏标记（按 local_id；只写 download_records.favorite 列）。
/// 返回受影响的行数（0 表示该 local_id 不存在）。
pub fn set_favorite(conn: &Connection, local_id: i64, favorite: bool) -> Result<usize> {
    let n = conn.execute(
        "UPDATE download_records SET favorite = ?1 WHERE local_id = ?2",
        params![favorite as i64, local_id],
    )?;
    Ok(n)
}

/// v0.17.7：扫描对账三段式的第②③段 —— 不可访问打标/复核恢复 + 孤儿清理。
/// 不再自动删库（本地文件暂时读不到可能是占用/写入中/权限问题）：
/// - `metadata` 失败或空文件 且当前未标记 → 打 `unavailable=1`（首次记录 `unavailable_at`）；
/// - 可访问（metadata 成功且非空）且当前已标记 → 清标（文件被放回 / 服务器恢复）；
/// - 孤儿清理只针对「真删记录」遗留的 playlist_items（trash_track 删索引后本会清，这里是历史兜底）。
/// 返回 `(新标记数, 恢复数)`。
pub fn reconcile_unavailable(conn: &Connection) -> Result<(u32, u32)> {
    reconcile_unavailable_with_seen(conn, None)
}

/// `seen` 为本次扫描已枚举到的 `path -> file_size`：这些文件用枚举时的元数据判定，
/// 不再二次 stat；未枚举到的记录（如曲库外的历史路径）仍逐条 stat。
pub fn reconcile_unavailable_with_seen(
    conn: &Connection,
    seen: Option<&HashMap<String, i64>>,
) -> Result<(u32, u32)> {
    let rows: Vec<(i64, String, i64)> = {
        let mut stmt = conn.prepare(
            "SELECT local_id, file_path, unavailable FROM download_records
             WHERE status='downloaded' AND file_path IS NOT NULL",
        )?;
        let mut out = Vec::new();
        let rows = stmt.query_map((), |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
        })?;
        for r in rows {
            out.push(r?);
        }
        out
    };
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let mut marked = 0u32;
    let mut recovered = 0u32;
    for (local_id, path, current) in rows {
        let accessible = match seen.and_then(|m| m.get(&path)) {
            Some(size) => *size > 0,
            None => std::fs::metadata(&path).map(|m| m.len() > 0).unwrap_or(false),
        };
        if !accessible && current == 0 {
            conn.execute(
                "UPDATE download_records SET unavailable=1, unavailable_at=?1 WHERE local_id=?2",
                params![now_ms, local_id],
            )?;
            marked += 1;
        } else if accessible && current != 0 {
            conn.execute(
                "UPDATE download_records SET unavailable=0, unavailable_at=NULL WHERE local_id=?1",
                params![local_id],
            )?;
            recovered += 1;
        }
    }
    conn.execute(
        "DELETE FROM playlist_items
         WHERE NOT EXISTS (
             SELECT 1 FROM download_records dr WHERE dr.local_id = playlist_items.local_id
         )",
        [],
    )?;
    Ok((marked, recovered))
}

/// v0.17.7：单点打标（播放 404 / verify 判定文件不可访问时）。
/// `unavailable_at` 只在首次标记时写入（COALESCE），保留「首次失效时刻」语义。
pub fn mark_unavailable(conn: &Connection, local_id: i64) -> Result<()> {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    conn.execute(
        "UPDATE download_records SET unavailable=1, unavailable_at=COALESCE(unavailable_at, ?1)
         WHERE local_id=?2",
        params![now_ms, local_id],
    )?;
    Ok(())
}

/// v0.17.7：单点清标（verify 复核 / 双击恢复成功）。
pub fn clear_unavailable(conn: &Connection, local_id: i64) -> Result<()> {
    conn.execute(
        "UPDATE download_records SET unavailable=0, unavailable_at=NULL WHERE local_id=?1",
        params![local_id],
    )?;
    Ok(())
}

/// v0.17.7：原位恢复（曲源重新导入命中不可访问记录时）。
/// 把新文件的归位路径与新元数据写回**同一条**记录并清标，保留 local_id →
/// 播放列表 / 收藏 / 历史引用全部不断。source_id 与 NCM 短路来源一并不覆盖（保留原值）。
pub fn restore_unavailable_record(
    conn: &Connection,
    local_id: i64,
    file_path: &str,
    file_size: i64,
    file_mtime: i64,
    format: Option<&str>,
    sample_rate: Option<i64>,
    bit_depth: Option<i64>,
    bitrate: Option<i64>,
    channels: Option<i64>,
    duration_ms: Option<i64>,
    quality_tier: Option<&str>,
    genre: Option<&str>,
    year: Option<i64>,
) -> Result<()> {
    conn.execute(
        "UPDATE download_records SET file_path=?1, file_size=?2, file_mtime=?3, format=?4,
             sample_rate=?5, bit_depth=?6, bitrate=?7, channels=?8, duration_ms=?9,
             quality_tier=?10, genre=?11, year=?12,
             unavailable=0, unavailable_at=NULL, status='downloaded'
         WHERE local_id=?13",
        params![
            file_path, file_size, file_mtime, format, sample_rate, bit_depth, bitrate, channels,
            duration_ms, quality_tier, genre, year, local_id
        ],
    )?;
    Ok(())
}

/// v1.6.5：曲库当前不可访问曲目数（走 idx_dr_unavailable 索引，/api/status 供筛选按钮条件显隐）。
pub fn count_unavailable(conn: &Connection) -> Result<u64> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM download_records WHERE unavailable=1 AND status='downloaded'",
        [],
        |r| r.get(0),
    )?;
    Ok(n.max(0) as u64)
}

/// v0.17.7：列出所有当前不可访问的曲目 ID（供谓词/单测；扫描复核本身在 reconcile 内完成）。
pub fn list_unavailable_ids(conn: &Connection) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare(
        "SELECT local_id FROM download_records WHERE unavailable=1 AND status='downloaded'",
    )?;
    let rows = stmt.query_map([], |r| r.get::<_, i64>(0))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 删除曲目索引：连同所有播放列表里指向它的条目一起清掉（单个事务）。
///
/// 调用方（`library::trash_track`）必须先把音频文件移入回收站：只删索引而磁盘文件仍在，
/// 下一次扫描会把文件原样重新入库，等于没删。本函数不碰任何磁盘文件。
/// 返回受影响的播放列表条目数，供 UI 提示「已从 N 个列表移除」。
pub fn delete_track(conn: &Connection, local_id: i64) -> Result<u32> {
    let tx = conn.unchecked_transaction()?;
    // playlist_items 对 download_records 没有外键，必须显式删，否则留下孤儿
    // （左侧 track_count 仍计入、右侧 JOIN 取不到，播放队列也会撞上失效 id）。
    let items = tx.execute(
        "DELETE FROM playlist_items WHERE local_id=?1",
        params![local_id],
    )? as u32;
    let rows = tx.execute(
        "DELETE FROM download_records WHERE local_id=?1",
        params![local_id],
    )?;
    if rows == 0 {
        tx.rollback()?;
        bail!("曲目不存在或已被删除");
    }
    tx.commit()?;
    Ok(items)
}

/// 一次查询把扫描所需的 `(size, mtime, created_at, 是否已抽取标签)` 全部读进内存。
/// 替代逐文件点查，旧库 `genre IS NULL` 的记录标记为未抽取，仍由扫描下探回填一次。
pub fn load_scan_index(conn: &Connection) -> Result<ScanIndex> {
    let mut stmt = conn.prepare(
        "SELECT file_path, file_size, file_mtime, created_at, genre
         FROM download_records WHERE status='downloaded' AND file_path IS NOT NULL",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, Option<i64>>(2)?,
            r.get::<_, Option<i64>>(3)?,
            r.get::<_, Option<String>>(4)?,
        ))
    })?;
    let mut out = ScanIndex::new();
    for row in rows {
        let (path, size, mtime, created_at, genre) = row?;
        out.insert(
            path,
            ScanIndexEntry {
                size,
                mtime,
                created_at,
                tags_extracted: genre.is_some(),
            },
        );
    }
    Ok(out)
}

/// 扫描末尾把未变更文件的创建时间校正合并为一个事务，避免逐条 autocommit。
pub fn apply_created_at_fixes(conn: &Connection, fixes: &[CreatedAtFix]) -> Result<()> {
    if fixes.is_empty() {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    for fix in fixes {
        tx.execute(
            "UPDATE download_records SET created_at=?1
             WHERE file_path=?2 AND status='downloaded'
               AND (created_at IS NULL OR created_at<>?1)",
            params![fix.created_ms, fix.path],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// 读取快速扫描的目录指纹表（表在 `init_schema` 中已建，旧库同样可用）。
pub fn load_dir_cache(conn: &Connection) -> Result<HashMap<String, DirCacheRow>> {
    let mut stmt = conn.prepare(
        "SELECT dir_path, mtime_secs, child_count, audio_count, child_dirs FROM scan_dir_cache",
    )?;
    let rows = stmt.query_map([], |r| {
        let child_dirs: Vec<String> =
            serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default();
        Ok((
            r.get::<_, String>(0)?,
            DirCacheRow {
                dir_path: String::new(),
                mtime_secs: r.get::<_, i64>(1)?,
                child_count: r.get::<_, i64>(2)?,
                audio_count: r.get::<_, i64>(3)? as u32,
                child_dirs,
            },
        ))
    })?;
    let mut out = HashMap::new();
    for row in rows {
        let (path, mut cached) = row?;
        cached.dir_path = path.clone();
        out.insert(path, cached);
    }
    Ok(out)
}

/// 事务化重写目录指纹表：只在 `[import].fast_scan` 开启时调用，条目数为目录数量级。
pub fn replace_dir_cache(conn: &Connection, rows: &HashMap<String, DirCacheRow>) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM scan_dir_cache", [])?;
    for row in rows.values() {
        tx.execute(
            "INSERT INTO scan_dir_cache(dir_path,mtime_secs,child_count,audio_count,child_dirs)
             VALUES(?1,?2,?3,?4,?5)",
            params![
                row.dir_path,
                row.mtime_secs,
                row.child_count,
                row.audio_count as i64,
                serde_json::to_string(&row.child_dirs)?,
            ],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// v0.19.1：读取单个曲源的文件候选缓存，按路径索引。
/// v1.5.14：仅加载不低于 `SOURCE_CACHE_SCHEMA_VERSION` 的条目，旧口径缓存自动失效。
pub fn load_source_cache(conn: &Connection, source_id: &str) -> Result<HashMap<String, SourceCacheRow>> {
    let mut stmt = conn.prepare(
        "SELECT path, size, mtime, candidate FROM source_file_cache
         WHERE source_id=?1 AND schema_version>=?2",
    )?;
    let rows = stmt.query_map(params![source_id, SOURCE_CACHE_SCHEMA_VERSION], |r| {
        Ok(SourceCacheRow {
            path: r.get(0)?,
            size: r.get(1)?,
            mtime: r.get(2)?,
            candidate: r.get(3)?,
        })
    })?;
    let mut out = HashMap::new();
    for row in rows {
        let row = row?;
        out.insert(row.path.clone(), row);
    }
    Ok(out)
}

/// v0.19.1：事务化重写某个曲源的候选缓存（先清后插），条目数为源文件数量级。
pub fn replace_source_cache(
    conn: &Connection,
    source_id: &str,
    rows: &[SourceCacheRow],
) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM source_file_cache WHERE source_id=?1", params![source_id])?;
    for row in rows {
        tx.execute(
            "INSERT INTO source_file_cache(source_id,path,size,mtime,candidate,schema_version)
             VALUES(?1,?2,?3,?4,?5,?6)",
            params![
                source_id,
                row.path,
                row.size,
                row.mtime,
                row.candidate,
                SOURCE_CACHE_SCHEMA_VERSION
            ],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// v0.19.4：当前库版本（由 `download_records` 上的触发器单调递增）。
pub fn library_rev(conn: &Connection) -> Result<i64> {
    Ok(conn
        .query_row(
            "SELECT value FROM library_meta WHERE key='lib_rev'",
            [],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

/// v0.19.4：读取曲源整源跳过状态。
pub fn load_source_state(conn: &Connection, source_id: &str) -> Result<Option<SourceState>> {
    let row: Option<(i64, String, String)> = conn
        .query_row(
            "SELECT lib_rev, dirs, last_result FROM source_state WHERE source_id=?1",
            params![source_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(row.map(|(lib_rev, dirs, last_result)| SourceState {
        source_id: source_id.to_string(),
        lib_rev,
        dirs: serde_json::from_str(&dirs).unwrap_or_default(),
        last_result,
    }))
}

/// v0.19.4：写入/替换曲源整源跳过状态。
pub fn save_source_state(conn: &Connection, state: &SourceState) -> Result<()> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    conn.execute(
        "INSERT INTO source_state(source_id,lib_rev,dirs,last_result,updated_at)
         VALUES(?1,?2,?3,?4,?5)
         ON CONFLICT(source_id) DO UPDATE SET lib_rev=excluded.lib_rev,
             dirs=excluded.dirs, last_result=excluded.last_result, updated_at=excluded.updated_at",
        params![
            state.source_id,
            state.lib_rev,
            serde_json::to_string(&state.dirs)?,
            state.last_result,
            now
        ],
    )?;
    Ok(())
}

/// v0.19.4：删除曲源状态（配置变更 / 强制重建时调用）。
pub fn clear_source_state(conn: &Connection, source_id: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM source_state WHERE source_id=?1",
        params![source_id],
    )?;
    Ok(())
}

/// 播放列表（本地曲库内用户自建，local_id 体系，与网易云同步无关）。
#[derive(Debug, Clone, Serialize)]
pub struct PlaylistView {
    pub id: i64,
    pub name: String,
    pub track_count: i64,
}

/// 播放列表内的曲目（含排序位与曲目元数据快照）。
#[derive(Debug, Clone, Serialize)]
pub struct PlaylistItemView {
    pub position: i64,
    pub local_id: i64,
    pub name: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub format: Option<String>,
    pub duration_ms: Option<i64>,
    pub quality_tier: Option<String>,
    pub file_size: i64,
    pub file_path: String,
    pub imported_at: Option<i64>,
    pub created_at: Option<i64>,
    /// 收藏标记（用户侧「已收藏」）。SQLite 存 INTEGER（0/1），读取转 bool。
    pub favorite: bool,
    /// #28：曲级流派 / 发行年份（与 TrackView 同源）。
    pub genre: Option<String>,
    pub year: Option<i64>,
    /// 歌曲列表「有歌词」标记——与 `TrackView` 同源判定（`.lrc` 侧车或内嵌歌词）。
    pub has_lyrics: bool,
}

/// 播放列表名称上限（按 Unicode 字符计）。
pub const MAX_PLAYLIST_NAME_CHARS: usize = 60;

/// 名称规范：去首尾空白、非空、长度受限。
fn normalize_playlist_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        bail!("播放列表名称不能为空");
    }
    if name.chars().count() > MAX_PLAYLIST_NAME_CHARS {
        bail!("播放列表名称不能超过 {} 个字符", MAX_PLAYLIST_NAME_CHARS);
    }
    Ok(name.to_string())
}

/// 同名检查（大小写不敏感）；`except_id` 用于重命名时排除自身。
fn ensure_playlist_name_available(conn: &Connection, name: &str, except_id: i64) -> Result<()> {
    let dup: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM playlists WHERE lower(name)=lower(?1) AND id<>?2)",
        params![name, except_id],
        |r| r.get(0),
    )?;
    if dup {
        bail!("已存在同名播放列表：{name}");
    }
    Ok(())
}

/// 播放列表是否存在（供删除 / 加曲 / 移除给出明确错误，而非静默成功）。
pub fn playlist_exists(conn: &Connection, playlist_id: i64) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM playlists WHERE id=?1)",
        params![playlist_id],
        |r| r.get::<_, bool>(0),
    )?)
}

/// 新建播放列表，返回其自增 id。名称非空 / ≤60 字符 / 不允许同名。
pub fn create_playlist(conn: &Connection, name: &str) -> Result<i64> {
    let name = normalize_playlist_name(name)?;
    ensure_playlist_name_available(conn, &name, -1)?;
    conn.execute("INSERT INTO playlists(name) VALUES(?1)", params![name])?;
    Ok(conn.last_insert_rowid())
}

/// 新建播放列表并一次性按序写入曲目（保存当前播放队列用，单事务）。
/// 非正数 local_id 跳过；重复 id 去重保留首次出现顺序；position 连续 1..N
/// （与 add_to_playlist 首曲 position=1、replace_playlist_items 1..N 同口径）。
pub fn create_playlist_with_tracks(
    conn: &Connection,
    name: &str,
    local_ids: &[i64],
) -> Result<i64> {
    let tx = conn.unchecked_transaction()?;
    let id = create_playlist(&tx, name)?;
    let mut pos = 1i64;
    let mut seen = HashSet::new();
    for lid in local_ids {
        if *lid <= 0 || !seen.insert(*lid) {
            continue;
        }
        tx.execute(
            "INSERT OR IGNORE INTO playlist_items(playlist_id, local_id, position) VALUES(?1,?2,?3)",
            params![id, lid, pos],
        )?;
        pos += 1;
    }
    tx.commit()?;
    Ok(id)
}

/// 用给定 local_id 序列整单覆盖已有播放列表（单事务，保序去重，position 连续 1..N）。
/// 歌单本身与名称不动；不存在的 playlist_id 报错。供播放队列「保存 / 覆盖歌单」用。
pub fn replace_playlist_items(
    conn: &Connection,
    playlist_id: i64,
    local_ids: &[i64],
) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    if !playlist_exists(&tx, playlist_id)? {
        bail!("播放列表不存在或已被删除");
    }
    tx.execute(
        "DELETE FROM playlist_items WHERE playlist_id=?1",
        params![playlist_id],
    )?;
    let mut pos = 1i64;
    let mut seen = HashSet::new();
    for lid in local_ids {
        if *lid <= 0 || !seen.insert(*lid) {
            continue;
        }
        tx.execute(
            "INSERT INTO playlist_items(playlist_id, local_id, position) VALUES(?1,?2,?3)",
            params![playlist_id, lid, pos],
        )?;
        pos += 1;
    }
    tx.commit()?;
    Ok(())
}

/// 复制播放列表为新命名列表（单事务，保留曲目顺序与 position）。
pub fn duplicate_playlist(conn: &Connection, source_id: i64, name: &str) -> Result<i64> {
    let tx = conn.unchecked_transaction()?;
    if !playlist_exists(&tx, source_id)? {
        bail!("播放列表不存在或已被删除");
    }
    let new_id = create_playlist(&tx, name)?;
    let items: Vec<(i64, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT local_id, position FROM playlist_items WHERE playlist_id=?1 ORDER BY position",
        )?;
        let iter = stmt.query_map(params![source_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
        iter.collect::<std::result::Result<Vec<_>, _>>()?
    };
    for (local_id, position) in items {
        tx.execute(
            "INSERT OR IGNORE INTO playlist_items(playlist_id, local_id, position) VALUES(?1,?2,?3)",
            params![new_id, local_id, position],
        )?;
    }
    tx.commit()?;
    Ok(new_id)
}

/// 重命名播放列表（校验规则与新建一致）。
pub fn rename_playlist(conn: &Connection, playlist_id: i64, name: &str) -> Result<()> {
    let name = normalize_playlist_name(name)?;
    ensure_playlist_name_available(conn, &name, playlist_id)?;
    let n = conn.execute(
        "UPDATE playlists SET name=?1 WHERE id=?2",
        params![name, playlist_id],
    )?;
    if n == 0 {
        bail!("播放列表不存在或已被删除");
    }
    Ok(())
}

/// 列出全部播放列表（含各自曲目数）。
pub fn list_playlists(conn: &Connection) -> Result<Vec<PlaylistView>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, (SELECT COUNT(*) FROM playlist_items WHERE playlist_id=playlists.id)
         FROM playlists ORDER BY id",
    )?;
    let rows = stmt.query_map((), |r| {
        Ok(PlaylistView {
            id: r.get(0)?,
            name: r.get(1)?,
            track_count: r.get(2)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 删除播放列表（级联删除其条目）。
pub fn delete_playlist(conn: &Connection, playlist_id: i64) -> Result<()> {
    let n = conn.execute("DELETE FROM playlists WHERE id=?1", params![playlist_id])?;
    if n == 0 {
        bail!("播放列表不存在或已被删除");
    }
    Ok(())
}

/// 取播放列表内的曲目（按 position 排序），关联 download_records 取元数据。
pub fn get_playlist_tracks(conn: &Connection, playlist_id: i64) -> Result<Vec<PlaylistItemView>> {
    let mut stmt = conn.prepare(
        "SELECT pi.position, dr.local_id, dr.name, dr.artist, dr.album, dr.format,
                dr.duration_ms, dr.quality_tier, dr.file_size, dr.file_path, dr.imported_at, dr.created_at, dr.favorite, dr.genre, dr.year, dr.has_lyrics
         FROM playlist_items pi
         JOIN download_records dr ON dr.local_id = pi.local_id
         WHERE pi.playlist_id=?1
         ORDER BY pi.position",
    )?;
    let rows = stmt.query_map(params![playlist_id], |r| {
        Ok(PlaylistItemView {
            position: r.get(0)?,
            local_id: r.get(1)?,
            name: r.get(2)?,
            artist: r.get(3)?,
            album: r.get(4)?,
            format: r.get(5)?,
            duration_ms: r.get(6)?,
            quality_tier: r.get(7)?,
            file_size: r.get(8)?,
            file_path: r.get(9)?,
            imported_at: r.get(10)?,
            created_at: r.get(11)?,
            favorite: r.get::<_, i64>(12)? != 0,
            genre: r.get(13)?,
            year: r.get(14)?,
            has_lyrics: r.get::<_, Option<i64>>(15)?.unwrap_or(0) != 0,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 将曲目加入播放列表（追加到末尾）；已存在则忽略（幂等）。
/// 主键 `(playlist_id, local_id)` 禁止同一曲目重复出现（FR-19 已拍板，不做破坏性迁移）。
pub fn add_to_playlist(conn: &Connection, playlist_id: i64, local_id: i64) -> Result<()> {
    if !playlist_exists(conn, playlist_id)? {
        bail!("播放列表不存在或已被删除");
    }
    let max_pos: Option<i64> = conn
        .query_row(
            "SELECT MAX(position) FROM playlist_items WHERE playlist_id=?1",
            params![playlist_id],
            |r| r.get::<_, Option<i64>>(0),
        )?;
    let pos = max_pos.unwrap_or(0) + 1;
    conn.execute(
        "INSERT OR IGNORE INTO playlist_items(playlist_id, local_id, position) VALUES(?1,?2,?3)",
        params![playlist_id, local_id, pos],
    )?;
    Ok(())
}

/// 从播放列表移除曲目。
pub fn remove_from_playlist(conn: &Connection, playlist_id: i64, local_id: i64) -> Result<()> {
    let n = conn.execute(
        "DELETE FROM playlist_items WHERE playlist_id=?1 AND local_id=?2",
        params![playlist_id, local_id],
    )?;
    if n == 0 {
        bail!("该曲目不在此播放列表中");
    }
    Ok(())
}

/// v1.6.10：一次事务从播放列表移除多首曲目，返回实际删除条数。
/// 非正数 id 与重复 id 均忽略；只删 playlist_items 引用，不触碰音频文件与曲库索引。
pub fn remove_from_playlist_batch(
    conn: &Connection,
    playlist_id: i64,
    local_ids: &[i64],
) -> Result<usize> {
    let mut seen = std::collections::HashSet::new();
    let ids: Vec<i64> = local_ids
        .iter()
        .copied()
        .filter(|x| *x > 0 && seen.insert(*x))
        .collect();
    if ids.is_empty() {
        return Ok(0);
    }
    let tx = conn.unchecked_transaction()?;
    let placeholders = vec!["?"; ids.len()].join(",");
    let sql = format!(
        "DELETE FROM playlist_items WHERE playlist_id=?1 AND local_id IN ({})",
        placeholders
    );
    let n = tx.execute(&sql, params_from_iter(std::iter::once(playlist_id).chain(ids)))?;
    tx.commit()?;
    Ok(n)
}

/// 在列表内上移 / 下移一首（`delta = -1` 上移 / `+1` 下移）。
///
/// `position` 在移除曲目后会留下空洞，所以按「当前有序序列」定位相邻项并交换两者的
/// `position` 值，而不是简单 `position ± 1`。返回 `false` 表示已在边界或曲目不在列表内，
/// 属于 UI 可静默忽略的情况，不报错。
pub fn move_playlist_item(
    conn: &Connection,
    playlist_id: i64,
    local_id: i64,
    delta: i64,
) -> Result<bool> {
    if delta != -1 && delta != 1 {
        return Ok(false);
    }
    // v1.7.6：借 idx_pi_order(playlist_id, position, local_id) 用行值比较直接取
    // 「ORDER BY position, local_id」的上/下一项，取代全表排序读；查询与交换同处事务，
    // 保证邻居快照一致，避免中途失败留下两行同 position 的不确定顺序。
    let tx = conn.unchecked_transaction()?;
    let own_pos: Option<i64> = tx
        .query_row(
            "SELECT position FROM playlist_items WHERE playlist_id=?1 AND local_id=?2",
            params![playlist_id, local_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(own_pos) = own_pos else {
        return Ok(false);
    };
    let sql = if delta > 0 {
        "SELECT local_id, position FROM playlist_items
         WHERE playlist_id=?1 AND (position, local_id) > (?2, ?3)
         ORDER BY position, local_id LIMIT 1"
    } else {
        "SELECT local_id, position FROM playlist_items
         WHERE playlist_id=?1 AND (position, local_id) < (?2, ?3)
         ORDER BY position DESC, local_id DESC LIMIT 1"
    };
    let neighbor: Option<(i64, i64)> = tx
        .query_row(sql, params![playlist_id, own_pos, local_id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    let Some((other_id, other_pos)) = neighbor else {
        return Ok(false);
    };
    if own_pos == other_pos {
        return Ok(false);
    }
    tx.execute(
        "UPDATE playlist_items SET position=?1 WHERE playlist_id=?2 AND local_id=?3",
        params![other_pos, playlist_id, local_id],
    )?;
    tx.execute(
        "UPDATE playlist_items SET position=?1 WHERE playlist_id=?2 AND local_id=?3",
        params![own_pos, playlist_id, other_id],
    )?;
    tx.commit()?;
    Ok(true)
}

/// 分组视图（专辑 / 歌手）：分组名称 + 组内曲目数 + 代表曲目 local_id（用于取封面）。
/// 用于左侧导航二级列表。NULL 或空字符串折叠为统一的占位名称，便于浏览未标注元数据的曲目。
/// `cover_id` 由 `MIN(local_id)` 聚合得到（组内稳定代表曲目），前端据此请求 `/api/cover/:id`；
/// 加字段不新增查询、不改变分组语义，`renderGroupList` 只消费 name/track_count，忽略此字段。
#[derive(Debug, Clone, Serialize)]
pub struct GroupView {
    pub name: String,
    pub track_count: i64,
    pub cover_id: Option<i64>,
    /// #28：组内流派（字典序最小的非空流派）与年份范围，供歌手行 / 专辑卡片副信息展示。
    /// 全组无标签时为 None，前端按「空字段不渲染」处理。
    pub genre: Option<String>,
    pub year_min: Option<i64>,
    pub year_max: Option<i64>,
}

/// 列出全部专辑（按名称分组，含曲目数 / 代表曲目 id / 流派 / 年份范围）。
/// NULL/空 album 折叠为「未知专辑」；按专辑名称字典序。
/// #28 的聚合全部在同一次 GROUP BY 内完成，不新增查询。
pub fn list_albums(conn: &Connection) -> Result<Vec<GroupView>> {
    let mut stmt = conn.prepare(
        "SELECT COALESCE(NULLIF(dr.album,''),'未知专辑') AS album, COUNT(*), MIN(dr.local_id),
                MIN(CASE WHEN dr.genre IS NOT NULL AND dr.genre <> '' THEN dr.genre END),
                MIN(dr.year), MAX(dr.year)
         FROM download_records dr
         WHERE dr.status='downloaded' AND dr.file_path IS NOT NULL
         GROUP BY COALESCE(NULLIF(dr.album,''),'未知专辑')
         ORDER BY album",
    )?;
    let rows = stmt.query_map((), |r| {
        Ok(GroupView {
            name: r.get(0)?,
            track_count: r.get(1)?,
            cover_id: r.get(2)?,
            genre: r.get(3)?,
            year_min: r.get(4)?,
            year_max: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// 列出全部歌手（按整字段分组，含曲目数 / 代表曲目 id / 流派 / 年份范围）。
/// NULL/空 artist 折叠为「未知艺人」；艺人字段含多人协作分隔符时不拆分。
pub fn list_artists(conn: &Connection) -> Result<Vec<GroupView>> {
    let mut stmt = conn.prepare(
        "SELECT COALESCE(NULLIF(dr.artist,''),'未知艺人') AS artist, COUNT(*), MIN(dr.local_id),
                MIN(CASE WHEN dr.genre IS NOT NULL AND dr.genre <> '' THEN dr.genre END),
                MIN(dr.year), MAX(dr.year)
         FROM download_records dr
         WHERE dr.status='downloaded' AND dr.file_path IS NOT NULL
         GROUP BY COALESCE(NULLIF(dr.artist,''),'未知艺人')
         ORDER BY artist",
    )?;
    let rows = stmt.query_map((), |r| {
        Ok(GroupView {
            name: r.get(0)?,
            track_count: r.get(1)?,
            cover_id: r.get(2)?,
            genre: r.get(3)?,
            year_min: r.get(4)?,
            year_max: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// 取某专辑内曲目（按名称排序）；`album` 传入「未知专辑」时匹配 album 为 NULL/空的曲目。
pub fn get_tracks_by_album(conn: &Connection, album: &str) -> Result<Vec<TrackView>> {
    let mut stmt = conn.prepare(
        "SELECT dr.local_id, dr.song_id, dr.name, dr.artist, dr.album, dr.format, dr.sample_rate,
                dr.bit_depth, dr.bitrate, dr.channels, dr.duration_ms, dr.quality_tier, dr.file_size, dr.file_path, dr.imported_at, dr.created_at, dr.favorite, dr.genre, dr.year, dr.unavailable, dr.has_lyrics
         FROM download_records dr
         WHERE dr.status='downloaded' AND dr.file_path IS NOT NULL
           AND COALESCE(NULLIF(dr.album,''),'未知专辑')=?1
         ORDER BY dr.name",
    )?;
    let rows = stmt.query_map(params![album], track_from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// 取某歌手内曲目（按名称排序）；`artist` 传入「未知艺人」时匹配 artist 为 NULL/空的曲目。
pub fn get_tracks_by_artist(conn: &Connection, artist: &str) -> Result<Vec<TrackView>> {
    let mut stmt = conn.prepare(
        "SELECT dr.local_id, dr.song_id, dr.name, dr.artist, dr.album, dr.format, dr.sample_rate,
                dr.bit_depth, dr.bitrate, dr.channels, dr.duration_ms, dr.quality_tier, dr.file_size, dr.file_path, dr.imported_at, dr.created_at, dr.favorite, dr.genre, dr.year, dr.unavailable, dr.has_lyrics
         FROM download_records dr
         WHERE dr.status='downloaded' AND dr.file_path IS NOT NULL
           AND COALESCE(NULLIF(dr.artist,''),'未知艺人')=?1
         ORDER BY dr.name",
    )?;
    let rows = stmt.query_map(params![artist], track_from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

// ============================================================
// 曲源归属（复用既有 source_kind 列，不改 track_from_row 固定列序）
// ============================================================

/// 按 `source_kind` 统计曲目数。返回原始分组 key，由上层映射成曲源名称并把
/// 未知 key / 未指定来源合并为「未指定来源」组（零写库，删曲源不批量 UPDATE）。
pub fn source_counts(conn: &Connection) -> Result<Vec<(String, u32)>> {
    let mut stmt = conn.prepare(
        "SELECT COALESCE(dr.source_kind,'local_scan'), COUNT(*)
         FROM download_records dr
         WHERE dr.status='downloaded' AND dr.file_path IS NOT NULL
         GROUP BY COALESCE(dr.source_kind,'local_scan')
         ORDER BY 1",
    )?;
    let rows = stmt.query_map((), |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// 当前曲库已入库歌曲文件总大小（字节，与 source_counts 同口径）。
/// 单条 SQL 聚合，不遍历磁盘；file_size 缺失按 0 计。
pub fn library_size(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COALESCE(SUM(COALESCE(file_size,0)),0)
         FROM download_records
         WHERE status='downloaded' AND file_path IS NOT NULL",
        [],
        |r| r.get::<_, i64>(0),
    )?)
}

/// 取某曲源导入的曲目（按名称排序）。
///
/// `source_id == UNSPECIFIED_SOURCE` 时取「未指定来源」：历史 `'local_scan'` +
/// 所有不在 `known_ids`（当前仍存在的曲源）里的孤儿归属。曲源删除后无需批量
/// UPDATE，歌曲自然归入该组。曲目列与 `track_from_row()` 严格一致。
pub fn get_tracks_by_source(
    conn: &Connection,
    source_id: &str,
    known_ids: &[String],
) -> Result<Vec<TrackView>> {
    let select = "SELECT dr.local_id, dr.song_id, dr.name, dr.artist, dr.album, dr.format, dr.sample_rate,
                dr.bit_depth, dr.bitrate, dr.channels, dr.duration_ms, dr.quality_tier, dr.file_size, dr.file_path, dr.imported_at, dr.created_at, dr.favorite, dr.genre, dr.year, dr.unavailable, dr.has_lyrics
         FROM download_records dr
         WHERE dr.status='downloaded' AND dr.file_path IS NOT NULL AND ";
    if source_id != UNSPECIFIED_SOURCE {
        let sql = format!("{select} dr.source_kind=?1 ORDER BY dr.name");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![source_id], track_from_row)?;
        return Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?);
    }
    // 未指定来源：COALESCE 归一的 'local_scan' 或不属于任何现存曲源的 key。
    let mut sql = format!(
        "{select} (COALESCE(dr.source_kind,'local_scan')='{UNSPECIFIED_SOURCE}'"
    );
    if !known_ids.is_empty() {
        let placeholders = (1..=known_ids.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(",");
        sql.push_str(&format!(
            " OR COALESCE(dr.source_kind,'local_scan') NOT IN ({placeholders})"
        ));
    }
    sql.push_str(") ORDER BY dr.name");
    let mut stmt = conn.prepare(&sql)?;
    let rows = if known_ids.is_empty() {
        stmt.query_map([], track_from_row)?
    } else {
        stmt.query_map(
            rusqlite::params_from_iter(known_ids.iter().map(|s| s.as_str())),
            track_from_row,
        )?
    };
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[cfg(test)]
mod playlist_tests {
    use super::*;
    use rusqlite::Connection;

    /// 构造内存库并建表（含播放列表迁移后的新结构）。
    fn test_conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        init_schema(&c).unwrap();
        c
    }

    #[test]
    fn scan_index_and_dir_cache_roundtrip() {
        let c = test_conn();
        c.execute_batch(
            "INSERT INTO download_records(source_kind,status,file_path,name,file_size,file_mtime,genre,created_at)
             VALUES('local_scan','downloaded','/x/a.flac','a',100,1000,'',700),
                   ('local_scan','downloaded','/x/b.flac','b',200,NULL,NULL,NULL);",
        )
        .unwrap();
        let idx = load_scan_index(&c).unwrap();
        let a = idx.get("/x/a.flac").unwrap();
        assert_eq!(a.size, 100);
        assert_eq!(a.mtime, Some(1000));
        assert!(a.tags_extracted, "genre='' 视为已尝试抽取");
        assert!(!idx.get("/x/b.flac").unwrap().tags_extracted);

        apply_created_at_fixes(
            &c,
            &[CreatedAtFix {
                path: "/x/a.flac".into(),
                created_ms: 900,
            }],
        )
        .unwrap();
        let created: Option<i64> = c
            .query_row(
                "SELECT created_at FROM download_records WHERE file_path='/x/a.flac'",
                [],
                |r| r.get(0),
            )
            .optional()
            .unwrap()
            .flatten();
        assert_eq!(created, Some(900));

        let mut rows = HashMap::new();
        rows.insert(
            "/x".to_string(),
            DirCacheRow {
                dir_path: "/x".into(),
                mtime_secs: 123,
                child_count: 2,
                audio_count: 2,
                child_dirs: vec!["/x/sub".into()],
            },
        );
        replace_dir_cache(&c, &rows).unwrap();
        let loaded = load_dir_cache(&c).unwrap();
        assert_eq!(loaded["/x"].mtime_secs, 123);
        assert_eq!(loaded["/x"].audio_count, 2);
        assert_eq!(loaded["/x"].child_dirs, vec!["/x/sub"]);
    }

    #[test]
    fn source_cache_roundtrip() {
        let c = test_conn();
        let rows = vec![
            SourceCacheRow {
                path: "/src/a.flac".into(),
                size: 100,
                mtime: 1000,
                candidate: "{\"id\":\"a\"}".into(),
            },
            SourceCacheRow {
                path: "/src/b.flac".into(),
                size: 200,
                mtime: 2000,
                candidate: "{\"id\":\"b\"}".into(),
            },
        ];
        replace_source_cache(&c, "src-1", &rows).unwrap();
        let got = load_source_cache(&c, "src-1").unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got["/src/a.flac"].size, 100);
        assert_eq!(got["/src/b.flac"].candidate, "{\"id\":\"b\"}");
        assert!(load_source_cache(&c, "src-other").unwrap().is_empty());

        replace_source_cache(&c, "src-1", &rows[..1]).unwrap();
        let got = load_source_cache(&c, "src-1").unwrap();
        assert_eq!(got.len(), 1, "整源重写应清掉已移除文件的旧条目");
        assert!(got.contains_key("/src/a.flac"));
    }

    #[test]
    fn source_cache_invalidates_legacy_schema_rows() {
        let c = test_conn();
        // 模拟 v0.23.17 之前入库的旧缓存：format/target 按扩展名推导，不能复用。
        c.execute(
            "INSERT INTO source_file_cache(source_id,path,size,mtime,candidate,schema_version)
             VALUES('src-old','/src/听妈妈的话.mp3',100,1000,'{\"format\":\"mp3\"}',0)",
            [],
        )
        .unwrap();
        assert!(
            load_source_cache(&c, "src-old").unwrap().is_empty(),
            "旧口径缓存必须失效，避免绕过真实容器探测"
        );
        replace_source_cache(
            &c,
            "src-old",
            &[SourceCacheRow {
                path: "/src/听妈妈的话.mp3".into(),
                size: 100,
                mtime: 1000,
                candidate: "{\"format\":\"flac\"}".into(),
            }],
        )
        .unwrap();
        let got = load_source_cache(&c, "src-old").unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got["/src/听妈妈的话.mp3"].candidate, "{\"format\":\"flac\"}");
        let ver: i64 = c
            .query_row(
                "SELECT schema_version FROM source_file_cache WHERE source_id='src-old'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(ver, SOURCE_CACHE_SCHEMA_VERSION);
    }

    #[test]
    fn reconcile_unavailable_reuses_seen_size() {
        let c = test_conn();
        c.execute_batch(
            "INSERT INTO download_records(local_id,source_kind,status,file_path,name,file_size)
             VALUES(1,'local_scan','downloaded','/nonexistent/a.flac','a',1);",
        )
        .unwrap();
        let mut seen = HashMap::new();
        seen.insert("/nonexistent/a.flac".to_string(), 100i64);
        let (marked, recovered) = reconcile_unavailable_with_seen(&c, Some(&seen)).unwrap();
        assert_eq!((marked, recovered), (0, 0), "已枚举文件不再二次 stat");
        let (marked2, _) = reconcile_unavailable(&c).unwrap();
        assert_eq!(marked2, 1, "未提供 seen 时仍按磁盘判定打标");
    }

    #[test]
    fn playlist_full_crud() {
        let c = test_conn();
        // 创建。
        let id = create_playlist(&c, "我的歌单").unwrap();
        assert!(id > 0, "新建播放列表应返回正 id");

        // 列出：初建曲目数为 0。
        let pls = list_playlists(&c).unwrap();
        assert_eq!(pls.len(), 1);
        assert_eq!(pls[0].name, "我的歌单");
        assert_eq!(pls[0].track_count, 0);

        // 准备一条 download_records 行（local_id=10），否则 get_playlist_tracks 的 JOIN 取不到元数据。
        c.execute_batch(
            "INSERT INTO download_records(local_id,song_id,source_kind,status,file_path,name,artist,album,format,duration_ms,file_size) \
             VALUES(10,NULL,'local_scan','downloaded','/x/test.flac','测试曲','测试人','测试辑','flac',180000,5000000)",
        )
        .unwrap();

        // 加入曲目：空列表首次加曲时 MAX(position) 为 NULL，必须正确处理（回归点）。
        add_to_playlist(&c, id, 10).unwrap();
        // 幂等：重复加入同一首应忽略。
        add_to_playlist(&c, id, 10).unwrap();

        let items = get_playlist_tracks(&c, id).unwrap();
        assert_eq!(items.len(), 1, "幂等加曲后应有且仅有一首");
        assert_eq!(items[0].local_id, 10);
        assert_eq!(items[0].name, "测试曲");
        assert_eq!(items[0].position, 1);

        // 列出计数应反映为 1。
        let pls = list_playlists(&c).unwrap();
        assert_eq!(pls[0].track_count, 1);

        // 移除。
        remove_from_playlist(&c, id, 10).unwrap();
        assert_eq!(get_playlist_tracks(&c, id).unwrap().len(), 0);

        // 删除歌单（级联删除条目）。
        delete_playlist(&c, id).unwrap();
        assert_eq!(list_playlists(&c).unwrap().len(), 0);
    }

    #[test]
    fn add_to_empty_playlist_first_position_is_one() {
        let c = test_conn();
        let id = create_playlist(&c, "X").unwrap();
        c.execute_batch(
            "INSERT INTO download_records(local_id,song_id,source_kind,status,file_path,name,file_size) \
             VALUES(7,NULL,'local_scan','downloaded','/x/a.flac','A',3000000)",
        )
        .unwrap();
        add_to_playlist(&c, id, 7).unwrap();
        let items = get_playlist_tracks(&c, id).unwrap();
        assert_eq!(items[0].position, 1, "首曲 position 应为 1 而非 0");
    }

    /// 造若干条「磁盘上不存在」的曲目记录，供孤儿清理测试使用。
    fn insert_missing_tracks(c: &Connection, ids: &[i64]) {
        for id in ids {
            c.execute(
                "INSERT INTO download_records(local_id,source_kind,status,file_path,name,file_size)
                 VALUES(?1,'local_scan','downloaded',?2,?3,1000)",
                params![id, format!("/definitely/missing/{id}.flac"), format!("曲{id}")],
            )
            .unwrap();
        }
    }

    #[test]
    fn reconcile_unavailable_marks_not_deletes_and_clears_real_orphans() {
        let c = test_conn();
        let id = create_playlist(&c, "孤儿测试").unwrap();
        insert_missing_tracks(&c, &[1, 2, 3]);
        for i in 1..=3 {
            add_to_playlist(&c, id, i).unwrap();
        }
        assert_eq!(list_playlists(&c).unwrap()[0].track_count, 3);

        // v0.17.7：文件不存在只打标、不删记录 → 播放列表引用完整保留。
        let (marked, recovered) = reconcile_unavailable(&c).unwrap();
        assert_eq!(marked, 3, "3 条文件不存在的记录应被标记");
        assert_eq!(recovered, 0);
        assert_eq!(list_unavailable_ids(&c).unwrap().len(), 3);
        assert_eq!(list_playlists(&c).unwrap()[0].track_count, 3, "打标不删记录，引用保留");
        assert_eq!(get_playlist_tracks(&c, id).unwrap().len(), 3);

        // 再次对账：已标记的不重复计数。
        let (marked2, _) = reconcile_unavailable(&c).unwrap();
        assert_eq!(marked2, 0, "已标记记录不应重复计数");

        // 真删记录后（模拟用户删除），孤儿条目被清扫。
        c.execute("DELETE FROM download_records WHERE local_id=1", []).unwrap();
        let (_, _) = reconcile_unavailable(&c).unwrap();
        assert_eq!(list_playlists(&c).unwrap()[0].track_count, 2, "真删后孤儿引用清扫");

        // 历史孤儿（旧版本遗留，download_records 里已无对应行）也要被清掉。
        c.execute(
            "INSERT INTO playlist_items(playlist_id,local_id,position) VALUES(?1,999,4)",
            params![id],
        )
        .unwrap();
        assert_eq!(list_playlists(&c).unwrap()[0].track_count, 3);
        reconcile_unavailable(&c).unwrap();
        assert_eq!(list_playlists(&c).unwrap()[0].track_count, 2, "历史孤儿也要清扫");
    }

    #[test]
    fn unavailable_mark_clear_and_restore_preserves_local_id() {
        let c = test_conn();
        insert_missing_tracks(&c, &[10]);
        mark_unavailable(&c, 10).unwrap();
        assert_eq!(list_unavailable_ids(&c).unwrap(), vec![10]);
        // 首次标记时间不因重复打标而变。
        let t1: i64 = c.query_row("SELECT unavailable_at FROM download_records WHERE local_id=10", [], |r| r.get(0)).unwrap();
        mark_unavailable(&c, 10).unwrap();
        let t2: i64 = c.query_row("SELECT unavailable_at FROM download_records WHERE local_id=10", [], |r| r.get(0)).unwrap();
        assert_eq!(t1, t2, "unavailable_at 保留首次时刻");

        // 原位恢复：写回新路径 + 元数据 + 清标，local_id 不变。
        restore_unavailable_record(
            &c, 10, "/lib/restored.flac", 2048, 123, Some("flac"),
            Some(44100), Some(16), Some(1000), Some(2), Some(5000),
            Some("lossless"), Some("流行"), Some(2024),
        ).unwrap();
        assert!(list_unavailable_ids(&c).unwrap().is_empty());
        let p: String = c.query_row("SELECT file_path FROM download_records WHERE local_id=10", [], |r| r.get(0)).unwrap();
        assert_eq!(p, "/lib/restored.flac");

        // 清标幂等。
        clear_unavailable(&c, 10).unwrap();
        assert!(list_unavailable_ids(&c).unwrap().is_empty());
    }

    #[test]
    fn playlist_name_constraints_and_rename() {
        let c = test_conn();
        assert!(create_playlist(&c, "   ").is_err(), "空白名称应拒绝");
        assert!(create_playlist(&c, &"长".repeat(61)).is_err(), "超长名称应拒绝");
        let id = create_playlist(&c, "My List").unwrap();
        assert!(create_playlist(&c, "my list").is_err(), "同名（大小写不敏感）应拒绝");
        assert!(create_playlist(&c, "  My List  ").is_err(), "trim 后同名应拒绝");

        // 重命名为自身大小写变体不应误判为冲突。
        rename_playlist(&c, id, "MY LIST").unwrap();
        assert_eq!(list_playlists(&c).unwrap()[0].name, "MY LIST");
        let other = create_playlist(&c, "另一列表").unwrap();
        assert!(rename_playlist(&c, other, "my list").is_err(), "改成他人同名应拒绝");
        assert!(rename_playlist(&c, 9999, "新名").is_err(), "不存在的 id 应报错");
        assert!(rename_playlist(&c, id, &"长".repeat(61)).is_err(), "重命名也受长度约束");
    }

    #[test]
    fn create_playlist_with_tracks_keeps_order_and_dedups() {
        let c = test_conn();
        insert_missing_tracks(&c, &[1, 2, 3]);
        let id = create_playlist_with_tracks(&c, "保存歌单", &[3, -1, 1, 3, 2]).unwrap();
        let rows = get_playlist_tracks(&c, id).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.local_id).collect::<Vec<_>>(),
            vec![3, 1, 2],
            "跳过非正数、去重并保留队列顺序"
        );
        assert_eq!(
            rows.iter().map(|r| r.position).collect::<Vec<_>>(),
            vec![1, 2, 3],
            "position 连续 1..N，与 replace_playlist_items 同口径"
        );
        assert!(create_playlist_with_tracks(&c, "保存歌单", &[1]).is_err(), "重名仍应拒绝");
        assert_eq!(list_playlists(&c).unwrap().len(), 1, "重名失败不得留下空列表");
    }

    #[test]
    fn replace_playlist_items_keeps_name_and_dedups_with_contiguous_positions() {
        let c = test_conn();
        insert_missing_tracks(&c, &[1, 2, 3, 4]);
        let id = create_playlist_with_tracks(&c, "周末", &[1, 2, 3]).unwrap();
        replace_playlist_items(&c, id, &[3, -1, 1, 3, 2]).unwrap();
        let rows = get_playlist_tracks(&c, id).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.local_id).collect::<Vec<_>>(),
            vec![3, 1, 2],
            "整单覆盖跳过非正数、去重并保序"
        );
        assert_eq!(
            rows.iter().map(|r| r.position).collect::<Vec<_>>(),
            vec![1, 2, 3],
            "position 连续 1..N，无空洞与并列（兼容 idx_pi_order 邻居查询）"
        );
        assert_eq!(list_playlists(&c).unwrap()[0].name, "周末", "歌单名与 id 不动");
        replace_playlist_items(&c, id, &[]).unwrap();
        assert!(get_playlist_tracks(&c, id).unwrap().is_empty(), "空序列清空条目");
        assert!(replace_playlist_items(&c, 9999, &[1]).is_err(), "不存在的歌单应报错");
    }

    #[test]
    fn duplicate_playlist_keeps_order_and_rejects_dup_name() {
        let c = test_conn();
        insert_missing_tracks(&c, &[1, 2, 3]);
        let src = create_playlist_with_tracks(&c, "原列表", &[3, 1, 2]).unwrap();
        let dst = duplicate_playlist(&c, src, "原列表 副本").unwrap();
        assert_ne!(src, dst);
        let src_ids = get_playlist_tracks(&c, src).unwrap().iter().map(|r| r.local_id).collect::<Vec<_>>();
        let dst_ids = get_playlist_tracks(&c, dst).unwrap().iter().map(|r| r.local_id).collect::<Vec<_>>();
        assert_eq!(src_ids, vec![3, 1, 2]);
        assert_eq!(dst_ids, src_ids, "副本保留原列表曲目顺序");
        assert!(duplicate_playlist(&c, src, "原列表 副本").is_err(), "重名副本应拒绝");
        assert!(duplicate_playlist(&c, 9999, "不存在的副本").is_err(), "源列表不存在应拒绝");
        assert_eq!(list_playlists(&c).unwrap().len(), 2, "失败不得留下空列表");
    }

    #[test]
    fn remove_from_playlist_batch_dedups_and_keeps_tracks() {
        let c = test_conn();
        insert_missing_tracks(&c, &[1, 2, 3, 4]);
        let pid = create_playlist_with_tracks(&c, "批量移除", &[3, 1, 4, 2]).unwrap();
        let removed = remove_from_playlist_batch(&c, pid, &[1, 3, 1, 0, -2, 999]).unwrap();
        assert_eq!(removed, 2, "只删列表内存在且去重的曲目");
        let left = get_playlist_tracks(&c, pid).unwrap().iter().map(|r| r.local_id).collect::<Vec<_>>();
        assert_eq!(left, vec![4, 2], "保留未移除曲目的相对顺序");
        assert_eq!(list_tracks(&c, None, None, false, false).unwrap().len(), 4, "曲库曲目不受影响");
        assert_eq!(remove_from_playlist_batch(&c, pid, &[]).unwrap(), 0);
    }

    #[test]
    fn move_playlist_item_swaps_neighbors() {
        let c = test_conn();
        let id = create_playlist(&c, "重排").unwrap();
        insert_missing_tracks(&c, &[1, 2, 3]);
        for i in 1..=3 {
            add_to_playlist(&c, id, i).unwrap();
        }
        let ids = |c: &Connection| {
            get_playlist_tracks(c, id)
                .unwrap()
                .into_iter()
                .map(|t| t.local_id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&c), vec![1, 2, 3]);

        assert!(move_playlist_item(&c, id, 3, -1).unwrap(), "第 3 首上移应成功");
        assert_eq!(ids(&c), vec![1, 3, 2]);
        assert!(move_playlist_item(&c, id, 1, 1).unwrap(), "第 1 首下移应成功");
        assert_eq!(ids(&c), vec![3, 1, 2]);
        assert!(!move_playlist_item(&c, id, 3, -1).unwrap(), "首项上移应返回 false");
        assert!(!move_playlist_item(&c, id, 2, 1).unwrap(), "末项下移应返回 false");
        assert!(!move_playlist_item(&c, id, 999, -1).unwrap(), "不在列表内应返回 false");

        // 移除中间项留下 position 空洞后，重排仍按有序序列正确工作。
        remove_from_playlist(&c, id, 1).unwrap();
        assert!(move_playlist_item(&c, id, 2, -1).unwrap());
        assert_eq!(ids(&c), vec![2, 3]);
    }

    #[test]
    fn move_playlist_item_keeps_exact_order_with_holes_and_ties() {
        let c = test_conn();
        let id = create_playlist(&c, "重排边界").unwrap();
        insert_missing_tracks(&c, &[1, 2, 3, 4]);
        for i in 1..=4 {
            add_to_playlist(&c, id, i).unwrap();
        }
        // 制造 position 空洞与同 position 并列，验证邻居查询与 ORDER BY position, local_id 完全等价。
        c.execute(
            "DELETE FROM playlist_items WHERE playlist_id=?1 AND local_id=2",
            params![id],
        ).unwrap();
        c.execute(
            "UPDATE playlist_items SET position=10 WHERE playlist_id=?1 AND local_id IN (3,4)",
            params![id],
        ).unwrap();
        let ids = |c: &Connection| {
            get_playlist_tracks(c, id)
                .unwrap()
                .into_iter()
                .map(|t| t.local_id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&c), vec![1, 3, 4]); // position: 1, 10, 10
        assert!(move_playlist_item(&c, id, 1, 1).unwrap());
        assert_eq!(ids(&c), vec![3, 1, 4]); // 1 ↔ 3
        assert!(
            !move_playlist_item(&c, id, 1, 1).unwrap(),
            "同 position 的相邻项不交换（与既有口径一致）"
        );
        assert_eq!(ids(&c), vec![3, 1, 4]);
        assert!(move_playlist_item(&c, id, 3, 1).unwrap());
        assert_eq!(ids(&c), vec![1, 3, 4]);
    }

    #[test]
    fn missing_playlist_id_returns_error() {
        let c = test_conn();
        assert!(delete_playlist(&c, 9999).is_err(), "删除不存在的列表应报错");
        assert!(add_to_playlist(&c, 9999, 1).is_err(), "向不存在的列表加曲应报错");
        let id = create_playlist(&c, "X").unwrap();
        assert!(remove_from_playlist(&c, id, 999).is_err(), "移除不在列表内的曲目应报错");
    }

    #[test]
    fn delete_track_removes_index_and_all_playlist_refs() {
        let c = test_conn();
        insert_missing_tracks(&c, &[1, 2]);
        let p1 = create_playlist(&c, "A").unwrap();
        let p2 = create_playlist(&c, "B").unwrap();
        add_to_playlist(&c, p1, 1).unwrap();
        add_to_playlist(&c, p2, 1).unwrap();
        add_to_playlist(&c, p1, 2).unwrap();

        let affected = delete_track(&c, 1).unwrap();
        assert_eq!(affected, 2, "两个列表里的引用都应清掉");
        let exists: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM download_records WHERE local_id=1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(exists, 0, "索引记录应消失");
        assert_eq!(get_playlist_tracks(&c, p1).unwrap().len(), 1, "另一首曲目不受影响");
        assert!(get_playlist_tracks(&c, p2).unwrap().is_empty());
        assert!(delete_track(&c, 1).is_err(), "重复删除应报错");
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;
    use rusqlite::Connection;

    fn test_conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        init_schema(&c).unwrap();
        c
    }

    /// 准备若干 download_records 行（含空 album/artist 以验证占位折叠）。
    fn seed(conn: &Connection) {
        conn.execute_batch(
            "INSERT INTO download_records(local_id,song_id,source_kind,status,file_path,name,artist,album,file_size) VALUES \
             (1,NULL,'local_scan','downloaded','/x/1.flac','曲一','周杰伦','范特西',1000), \
             (2,NULL,'local_scan','downloaded','/x/2.flac','曲二','周杰伦','范特西',2000), \
             (3,NULL,'local_scan','downloaded','/x/3.flac','曲三','陈奕迅','U87',3000), \
             (4,NULL,'local_scan','downloaded','/x/4.flac','曲四','','',4000), \
             (5,NULL,'local_scan','downloaded','/x/5.flac','曲五',NULL,NULL,5000)",
        )
        .unwrap();
    }

    #[test]
    fn albums_group_and_member_query() {
        let c = test_conn();
        seed(&c);
        let albums = list_albums(&c).unwrap();
        // 3 个分组：范特西(2) / U87(1) / 未知专辑(2)。
        assert_eq!(albums.len(), 3, "应得到 3 个专辑分组");
        let fan = albums.iter().find(|a| a.name == "范特西").unwrap();
        assert_eq!(fan.track_count, 2);
        let unknown = albums.iter().find(|a| a.name == "未知专辑").unwrap();
        assert_eq!(unknown.track_count, 2);

        // 成员查询：范特西 应包含曲一、曲二。
        let tracks = get_tracks_by_album(&c, "范特西").unwrap();
        assert_eq!(tracks.len(), 2);
        assert!(tracks.iter().all(|t| t.album.as_deref() == Some("范特西")));

        // 成员查询：未知专辑 应包含 file_path 为空 album 的两首（4、5）。
        let tracks = get_tracks_by_album(&c, "未知专辑").unwrap();
        assert_eq!(tracks.len(), 2);
    }

    #[test]
    fn artists_group_and_member_query() {
        let c = test_conn();
        seed(&c);
        let artists = list_artists(&c).unwrap();
        // 3 个分组：周杰伦(2) / 陈奕迅(1) / 未知艺人(2)。
        assert_eq!(artists.len(), 3);
        let jay = artists.iter().find(|a| a.name == "周杰伦").unwrap();
        assert_eq!(jay.track_count, 2);

        let tracks = get_tracks_by_artist(&c, "周杰伦").unwrap();
        assert_eq!(tracks.len(), 2);
        assert!(tracks.iter().all(|t| t.artist.as_deref() == Some("周杰伦")));

        let unknown = get_tracks_by_artist(&c, "未知艺人").unwrap();
        assert_eq!(unknown.len(), 2);
    }

    #[test]
    fn suggest_search_groups_by_song_artist_album_with_counts() {
        let c = test_conn();
        seed(&c);
        // 空词 / 空白词不产生联想。
        assert!(!suggest_search(&c, "  ", 3).unwrap().has_matches);
        // 「曲」命中 5 首歌名；「周」命中歌手 周杰伦(2)；「范」命中专辑 范特西(2)。
        let s = suggest_search(&c, "曲", 2).unwrap();
        assert!(s.has_matches);
        assert_eq!(s.songs.len(), 2, "每类 LIMIT 2");
        assert_eq!(s.songs[0].name, "曲一");
        assert_eq!(s.songs[0].sub, "周杰伦");
        assert_eq!(s.songs[0].count, 1);
        let s = suggest_search(&c, "周", 3).unwrap();
        assert_eq!(s.artists.len(), 1);
        assert_eq!(s.artists[0].name, "周杰伦");
        assert_eq!(s.artists[0].count, 2);
        let s = suggest_search(&c, "范", 3).unwrap();
        assert_eq!(s.albums.len(), 1);
        assert_eq!(s.albums[0].name, "范特西");
        assert_eq!(s.albums[0].count, 2);
        let s = suggest_search(&c, "不存在的词", 3).unwrap();
        assert!(!s.has_matches);
    }

    #[test]
    fn empty_library_yields_no_groups() {
        let c = test_conn();
        assert!(list_albums(&c).unwrap().is_empty());
        assert!(list_artists(&c).unwrap().is_empty());
        assert!(get_tracks_by_album(&c, "范特西").unwrap().is_empty());
    }

    /// 简化调用：`source_id` 之外全部给最小可用值。
    fn upsert(conn: &Connection, path: &str, name: &str, source_id: Option<&str>) -> bool {
        upsert_local_record_with_source(
            conn,
            path,
            name,
            Some("艺人"),
            None,
            None,
            Some("flac"),
            None,
            None,
            None,
            None,
            Some("lossless"),
            1000,
            0,
            None,
            None,
            None,
            source_id,
            None,
            None,
        )
        .unwrap()
    }

    fn kind_of(conn: &Connection, path: &str) -> String {
        conn.query_row(
            "SELECT source_kind FROM download_records WHERE file_path=?1",
            params![path],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn source_attribution_is_written_and_grouped() {
        let c = test_conn();
        assert!(upsert(&c, "/lib/a.flac", "曲一", Some("src-a")));
        assert!(upsert(&c, "/lib/b.flac", "曲二", Some("src-a")));
        assert!(upsert(&c, "/lib/c.flac", "曲三", Some("src-b")));
        // 历史 / 扫描记录：None 落「未指定来源」。
        assert!(upsert(&c, "/lib/d.flac", "曲四", None));

        let counts = source_counts(&c).unwrap();
        assert_eq!(
            counts.iter().find(|(k, _)| k == "src-a").map(|x| x.1),
            Some(2)
        );
        assert_eq!(
            counts.iter().find(|(k, _)| k == "src-b").map(|x| x.1),
            Some(1)
        );
        assert_eq!(
            counts
                .iter()
                .find(|(k, _)| k == UNSPECIFIED_SOURCE)
                .map(|x| x.1),
            Some(1)
        );

        let known = vec!["src-a".to_string(), "src-b".to_string()];
        assert_eq!(get_tracks_by_source(&c, "src-a", &known).unwrap().len(), 2);
        assert_eq!(get_tracks_by_source(&c, "src-b", &known).unwrap().len(), 1);
        assert_eq!(
            get_tracks_by_source(&c, UNSPECIFIED_SOURCE, &known)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn library_size_sums_downloaded_file_sizes() {
        let c = test_conn();
        assert_eq!(library_size(&c).unwrap(), 0);
        assert!(upsert(&c, "/lib/a.flac", "曲一", Some("src-a")));
        assert!(upsert(&c, "/lib/b.flac", "曲二", Some("src-b")));
        c.execute(
            "UPDATE download_records SET file_size=?1 WHERE file_path='/lib/a.flac'",
            params![1024],
        ).unwrap();
        c.execute(
            "UPDATE download_records SET file_size=?1 WHERE file_path='/lib/b.flac'",
            params![2048],
        ).unwrap();
        assert_eq!(library_size(&c).unwrap(), 3072);
        // 与 source_counts 同口径：只统计 downloaded 且有路径的记录。
        c.execute(
            "UPDATE download_records SET status='pending' WHERE file_path='/lib/b.flac'",
            [],
        ).unwrap();
        assert_eq!(library_size(&c).unwrap(), 1024);
    }

    #[test]
    fn rescan_does_not_erase_attribution_but_replacement_fixes_it() {
        let c = test_conn();
        assert!(upsert(&c, "/lib/a.flac", "曲一", Some("src-a")));
        let first_id: i64 = c
            .query_row(
                "SELECT local_id FROM download_records WHERE file_path='/lib/a.flac'",
                [],
                |r| r.get(0),
            )
            .unwrap();

        // 启动扫描 / 标签重扫传 None：不得抹掉曲源归属，也不得改写首次导入时间。
        assert!(!upsert(&c, "/lib/a.flac", "曲一(重扫)", None));
        assert_eq!(kind_of(&c, "/lib/a.flac"), "src-a");

        // 替换决策明确传新曲源：UPDATE 同一行，local_id 与播放列表引用保留。
        assert!(!upsert(&c, "/lib/a.flac", "曲一(替换)", Some("src-b")));
        assert_eq!(kind_of(&c, "/lib/a.flac"), "src-b");
        let after_id: i64 = c
            .query_row(
                "SELECT local_id FROM download_records WHERE file_path='/lib/a.flac'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(first_id, after_id, "替换必须复用同一行，不能 DELETE+INSERT");

        // 旧挂起组无来源信息：显式归「未指定来源」。
        assert!(!upsert(
            &c,
            "/lib/a.flac",
            "曲一(旧组)",
            Some(UNSPECIFIED_SOURCE)
        ));
        assert_eq!(kind_of(&c, "/lib/a.flac"), UNSPECIFIED_SOURCE);
    }

    #[test]
    fn deleted_source_orphans_fall_into_unspecified_group() {
        let c = test_conn();
        assert!(upsert(&c, "/lib/a.flac", "曲一", Some("src-gone")));
        assert!(upsert(&c, "/lib/b.flac", "曲二", None));
        // 曲源已从配置移除，只剩仍存在的曲源列表。
        let known = vec!["src-live".to_string()];
        let unknown = get_tracks_by_source(&c, UNSPECIFIED_SOURCE, &known).unwrap();
        assert_eq!(unknown.len(), 2, "孤儿归属 + 历史歌曲都归入未指定来源");
        assert!(get_tracks_by_source(&c, "src-gone", &known).unwrap().len() == 1);
    }
}

// ============================================================
// v0.14.0：NCM 转换来源两列 + 短路判重
// ============================================================
#[cfg(test)]
mod ncm_tests {
    use super::*;
    use rusqlite::Connection;

    fn columns(conn: &Connection) -> Vec<String> {
        conn.prepare("PRAGMA table_info(download_records)")
            .unwrap()
            .query_map([], |r| r.get::<_, String>(1))
            .unwrap()
            .map(|x| x.unwrap())
            .collect()
    }

    #[test]
    fn fresh_schema_has_ncm_origin_columns_and_index() {
        let c = Connection::open_in_memory().unwrap();
        init_schema(&c).unwrap();
        let cols = columns(&c);
        assert!(cols.iter().any(|x| x == "ncm_origin_id"));
        assert!(cols.iter().any(|x| x == "ncm_original_name"));
        assert!(cols.iter().any(|x| x == "ncm_original_size"));
        let idx: String = c
            .query_row(
                "SELECT name FROM sqlite_master WHERE type='index' AND name='idx_dr_ncm_origin'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(idx, "idx_dr_ncm_origin");
        let size_idx: String = c
            .query_row(
                "SELECT name FROM sqlite_master WHERE type='index' AND name='idx_dr_ncm_origin_size'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(size_idx, "idx_dr_ncm_origin_size");
    }

    #[test]
    fn identity_index_is_used_by_existing_for_query() {
        let c = Connection::open_in_memory().unwrap();
        init_schema(&c).unwrap();
        let plan: Vec<String> = c
            .prepare(
                "EXPLAIN QUERY PLAN
                 SELECT local_id FROM download_records
                 WHERE status='downloaded' AND file_path IS NOT NULL
                   AND lower(COALESCE(artist,''))=lower(?1)
                   AND lower(COALESCE(name,''))=lower(?2)
                   AND duration_ms/1000=?3
                 ORDER BY unavailable DESC, local_id ASC LIMIT 32",
            )
            .unwrap()
            .query_map(params!["artist", "title", 30i64], |r| r.get(3))
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();
        assert!(
            plan.iter().any(|s| s.contains("idx_dr_identity")),
            "判重查询应走身份索引，实际计划：{plan:?}"
        );
    }

    #[test]
    fn legacy_schema_migrates_idempotently() {
        let c = Connection::open_in_memory().unwrap();
        // 模拟旧库：无 genre/year 与 NCM 两列，init_schema 应无破坏补列。
        c.execute_batch(
            "CREATE TABLE download_records(local_id INTEGER PRIMARY KEY, song_id INTEGER,
             source_kind TEXT NOT NULL, status TEXT NOT NULL, file_path TEXT, name TEXT,
             artist TEXT, album TEXT, duration_ms INTEGER, format TEXT, sample_rate INTEGER,
             bit_depth INTEGER, bitrate INTEGER, channels INTEGER, quality_tier TEXT,
             file_size INTEGER, file_mtime INTEGER, imported_at INTEGER, created_at INTEGER,
             fail_reason TEXT, downloaded_at TEXT);",
        )
        .unwrap();
        init_schema(&c).unwrap();
        init_schema(&c).unwrap(); // 重复初始化必须幂等
        let cols = columns(&c);
        assert!(cols.iter().any(|x| x == "genre"));
        assert!(cols.iter().any(|x| x == "ncm_origin_id"));
        assert!(cols.iter().any(|x| x == "ncm_original_name"));
        assert!(cols.iter().any(|x| x == "ncm_original_size"));
    }

    #[test]
    fn encrypted_conversion_exists_matches_exact_source_name_and_size() {
        let c = Connection::open_in_memory().unwrap();
        init_schema(&c).unwrap();
        c.execute(
            "INSERT INTO download_records(local_id,source_kind,status,file_path,name,
             ncm_origin_id,ncm_original_name,ncm_original_size)
             VALUES (1,'src-1','downloaded','/lib/a.flac','A','src-1','song.ncm',1024)",
            [],
        )
        .unwrap();
        assert!(encrypted_conversion_exists(&c, "src-1", "song.ncm", 1024).unwrap());
        // 同名但更高清（size 变大）→ 不命中，让高清版正常转换入库。
        assert!(!encrypted_conversion_exists(&c, "src-1", "song.ncm", 51200).unwrap());
        assert!(!encrypted_conversion_exists(&c, "src-2", "song.ncm", 1024).unwrap());
        assert!(!encrypted_conversion_exists(&c, "src-1", "other.ncm", 1024).unwrap());
        // 历史 size=NULL → 不命中（降级为多转一次）。
        c.execute(
            "UPDATE download_records SET ncm_original_size=NULL WHERE local_id=1",
            [],
        )
        .unwrap();
        assert!(!encrypted_conversion_exists(&c, "src-1", "song.ncm", 1024).unwrap());
        // 回填后命中；再回填新版本 size 会覆盖（等价/更差判重不落库时避免重复转换）。
        assert_eq!(backfill_encrypted_original_size(&c, "src-1", "song.ncm", 2048).unwrap(), 1);
        assert!(encrypted_conversion_exists(&c, "src-1", "song.ncm", 2048).unwrap());
        assert_eq!(backfill_encrypted_original_size(&c, "src-1", "song.ncm", 9999).unwrap(), 1);
        assert!(encrypted_conversion_exists(&c, "src-1", "song.ncm", 9999).unwrap());
        assert!(!encrypted_conversion_exists(&c, "src-1", "song.ncm", 2048).unwrap());
    }

    #[test]
    fn ncm_processed_cache_is_triple_keyed_and_independent_of_origin_columns() {
        // v0.17.8：缓存表不依赖 download_records 的 ncm_origin 三列（旧库为 NULL 也能用）。
        let c = Connection::open_in_memory().unwrap();
        init_schema(&c).unwrap();
        // 故意不插入任何 download_records 记录（模拟旧库无 ncm_origin 信息）。
        assert!(!encrypted_processed_exists(&c, "CloudMusic", "song.ncm", 1024).unwrap());
        // 转换成功后无条件记一笔（哪怕后续判重 Skip 不入库）。
        mark_encrypted_processed(&c, "CloudMusic", "song.ncm", 1024).unwrap();
        assert!(encrypted_processed_exists(&c, "CloudMusic", "song.ncm", 1024).unwrap());
        // 三元组任一不同都不命中：来源不同 / 名字不同 / size 不同（高清版）。
        assert!(!encrypted_processed_exists(&c, "other-source", "song.ncm", 1024).unwrap());
        assert!(!encrypted_processed_exists(&c, "CloudMusic", "other.ncm", 1024).unwrap());
        assert!(!encrypted_processed_exists(&c, "CloudMusic", "song.ncm", 51200).unwrap());
        // 同名高清版转换后另记一条，旧 size 仍在（各自独立短路）。
        mark_encrypted_processed(&c, "CloudMusic", "song.ncm", 51200).unwrap();
        assert!(encrypted_processed_exists(&c, "CloudMusic", "song.ncm", 1024).unwrap());
        assert!(encrypted_processed_exists(&c, "CloudMusic", "song.ncm", 51200).unwrap());
        // 同三元组重复写幂等（主键约束）。
        mark_encrypted_processed(&c, "CloudMusic", "song.ncm", 1024).unwrap();
        let cnt: i64 = c.query_row(
            "SELECT COUNT(*) FROM ncm_processed WHERE source_key='CloudMusic' AND ncm_name='song.ncm'",
            [], |r| r.get(0),
        ).unwrap();
        assert_eq!(cnt, 2, "两个 size 各一条，重复写不新增");
    }
}

#[cfg(test)]
mod tier_backfill_tests {
    use super::backfill_quality_tiers;
    use rusqlite::Connection;

    #[test]
    fn quality_tier_backfill_recomputes_once() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE library_meta(key TEXT PRIMARY KEY, value INTEGER NOT NULL);
             CREATE TABLE download_records(
                 local_id INTEGER PRIMARY KEY AUTOINCREMENT,
                 status TEXT, file_path TEXT, format TEXT,
                 sample_rate INTEGER, bit_depth INTEGER, bitrate INTEGER,
                 quality_tier TEXT);
             INSERT INTO download_records(status,file_path,format,sample_rate,bit_depth,bitrate,quality_tier)
                 VALUES('downloaded','a.mp3','mp3',44100,NULL,320,'lossless'),
                       ('downloaded','b.flac','flac',44100,24,1411,'hires'),
                       ('downloaded','c.flac','flac',96000,24,1411,'hires');",
        ).unwrap();
        assert_eq!(backfill_quality_tiers(&c).unwrap(), 2);
        let got: Vec<String> = c
            .prepare("SELECT quality_tier FROM download_records ORDER BY local_id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(got, vec!["exhigh", "lossless", "hires"]);
        assert_eq!(backfill_quality_tiers(&c).unwrap(), 0, "标记后不再重复回填");
    }
}
#[cfg(test)]
mod lyrics_cache_tests {
    use super::*;
    use rusqlite::Connection;

    fn test_conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        init_schema(&c).unwrap();
        c
    }

    #[test]
    fn list_tracks_has_no_2000_cap_and_reads_lyrics_from_cache() {
        let c = test_conn();
        let batch = (1..=2005)
            .map(|i| format!(
                "({i},NULL,'local_scan','downloaded','/x/{i}.flac','曲{i}','艺人','专辑',1000,0,NULL)"
            ))
            .collect::<Vec<_>>()
            .join(",");
        c.execute_batch(&format!(
            "INSERT INTO download_records(local_id,song_id,source_kind,status,file_path,name,artist,album,file_size,file_mtime,has_lyrics) VALUES {batch};"
        ))
        .unwrap();
        let rows = list_tracks(&c, None, None, false, false).unwrap();
        assert_eq!(rows.len(), 2005, "列表不应再被 LIMIT 2000 截断");
        assert_eq!(list_tracks_minimal(&c).unwrap().len(), 2005, "轻量查询也不应有上限");
        assert!(rows.iter().all(|t| !t.has_lyrics), "缓存列为 NULL 时按 false 显示");

        set_has_lyrics(&c, 2, false).unwrap();
        let pending = list_has_lyrics_pending(&c, 100).unwrap();
        assert_eq!(pending.len(), 100, "待回填应按批返回");
        set_has_lyrics(&c, 1, true).unwrap();
        assert!(get_track_by_local_id(&c, 1).unwrap().unwrap().has_lyrics);
        assert!(!get_track_by_local_id(&c, 2).unwrap().unwrap().has_lyrics);

        let pl = create_playlist(&c, "P").unwrap();
        add_to_playlist(&c, pl, 1).unwrap();
        assert!(get_playlist_tracks(&c, pl).unwrap()[0].has_lyrics, "播放列表视图同样读缓存列");
    }

    #[test]
    fn legacy_schema_migrates_has_lyrics_column() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE download_records(local_id INTEGER PRIMARY KEY AUTOINCREMENT,
             song_id INTEGER, source_kind TEXT NOT NULL, status TEXT NOT NULL, file_path TEXT,
             name TEXT, artist TEXT, album TEXT, duration_ms INTEGER, format TEXT,
             sample_rate INTEGER, bit_depth INTEGER, bitrate INTEGER, channels INTEGER,
             quality_tier TEXT, file_size INTEGER, downloaded_at TEXT,
             ncm_origin_id TEXT, ncm_original_name TEXT);",
        )
        .unwrap();
        init_schema(&c).unwrap();
        let has: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('download_records') WHERE name='has_lyrics'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(has, 1, "旧库应无破坏补上 has_lyrics 列");
    }

    #[test]
    fn fix_mislabeled_extensions_renames_flac_as_mp3_and_updates_db() {
        let c = test_conn();
        let dir = std::env::temp_dir().join(format!("mt-ext-fix-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let wrong = dir.join("周杰伦 - 听妈妈的话.mp3");
        let right = dir.join("周杰伦 - 听妈妈的话.flac");
        // 最小合法 FLAC（与 audio_meta::tests 同源），写成 .mp3 后缀复现线上问题。
        let mut bytes = b"fLaC".to_vec();
        bytes.extend_from_slice(&[0x00, 0x00, 0x00, 0x22]);
        let mut si = [0u8; 34];
        si[0..2].copy_from_slice(&4096u16.to_be_bytes());
        si[2..4].copy_from_slice(&4096u16.to_be_bytes());
        let packed = (44100u64 << 44) | (1u64 << 41) | (15u64 << 36);
        si[10..18].copy_from_slice(&packed.to_be_bytes());
        bytes.extend_from_slice(&si);
        let mut vc = Vec::new();
        vc.extend_from_slice(&4u32.to_le_bytes());
        vc.extend_from_slice(b"test");
        vc.extend_from_slice(&1u32.to_le_bytes());
        let comment = "TITLE=听妈妈的话".as_bytes();
        vc.extend_from_slice(&(comment.len() as u32).to_le_bytes());
        vc.extend_from_slice(comment);
        bytes.push(0x84);
        bytes.extend_from_slice(&(vc.len() as u32).to_be_bytes()[1..4]);
        bytes.extend_from_slice(&vc);
        std::fs::write(&wrong, &bytes).unwrap();
        c.execute(
            "INSERT INTO download_records(local_id,source_kind,status,file_path,name,format,quality_tier,file_size)
             VALUES(1,'local_scan','downloaded',?1,'周杰伦 - 听妈妈的话','mp3','higher',?2)",
            params![wrong.to_string_lossy().to_string(), bytes.len() as i64],
        )
        .unwrap();
        // test_conn 已跑过 init_schema（写过迁移标记），清掉标记以触发本次迁移。
        c.execute("DELETE FROM library_meta WHERE key='ext_fix_v1'", [])
            .unwrap();
        assert_eq!(fix_mislabeled_extensions(&c).unwrap(), 1);
        assert!(!wrong.exists() && right.is_file(), "磁盘文件应改为 .flac");
        let (fmt, tier, path): (String, String, String) = c
            .query_row(
                "SELECT format, quality_tier, file_path FROM download_records WHERE local_id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(fmt, "flac");
        assert_eq!(tier, "lossless");
        assert_eq!(path, right.to_string_lossy().to_string());
        assert_eq!(fix_mislabeled_extensions(&c).unwrap(), 0, "迁移应幂等");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fix_mislabeled_extensions_rolls_back_rename_when_db_update_fails() {
        let c = test_conn();
        let dir = std::env::temp_dir().join(format!("mt-ext-fix-rollback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let wrong = dir.join("回滚测试.mp3");
        let right = dir.join("回滚测试.flac");
        let mut bytes = b"fLaC".to_vec();
        bytes.extend_from_slice(&[0x00, 0x00, 0x00, 0x22]);
        let mut si = [0u8; 34];
        si[0..2].copy_from_slice(&4096u16.to_be_bytes());
        si[2..4].copy_from_slice(&4096u16.to_be_bytes());
        let packed = (44100u64 << 44) | (1u64 << 41) | (15u64 << 36);
        si[10..18].copy_from_slice(&packed.to_be_bytes());
        bytes.extend_from_slice(&si);
        let mut vc = Vec::new();
        vc.extend_from_slice(&4u32.to_le_bytes());
        vc.extend_from_slice(b"test");
        vc.extend_from_slice(&1u32.to_le_bytes());
        let comment = "TITLE=回滚测试".as_bytes();
        vc.extend_from_slice(&(comment.len() as u32).to_le_bytes());
        vc.extend_from_slice(comment);
        bytes.push(0x84);
        bytes.extend_from_slice(&(vc.len() as u32).to_be_bytes()[1..4]);
        bytes.extend_from_slice(&vc);
        std::fs::write(&wrong, &bytes).unwrap();
        c.execute(
            "INSERT INTO download_records(local_id,source_kind,status,file_path,name,format,quality_tier,file_size)
             VALUES(1,'local_scan','downloaded',?1,'回滚测试','mp3','higher',?2)",
            params![wrong.to_string_lossy().to_string(), bytes.len() as i64],
        )
        .unwrap();
        // 注入 DB UPDATE 失败，验证磁盘重命名已回滚。
        c.execute_batch(
            "CREATE TRIGGER fail_ext_update BEFORE UPDATE ON download_records
             BEGIN SELECT RAISE(ABORT, 'injected update failure'); END;",
        )
        .unwrap();
        c.execute("DELETE FROM library_meta WHERE key='ext_fix_v1'", [])
            .unwrap();
        assert!(fix_mislabeled_extensions(&c).is_err(), "UPDATE 失败应向上返回");
        assert!(wrong.is_file(), "原文件名应回滚存在");
        assert!(!right.exists(), "改名后的孤儿文件应已回滚移除");
        let (fmt, path): (String, String) = c
            .query_row(
                "SELECT format, file_path FROM download_records WHERE local_id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(fmt, "mp3");
        assert_eq!(path, wrong.to_string_lossy().to_string());
        let done: Option<i64> = c
            .query_row(
                "SELECT value FROM library_meta WHERE key='ext_fix_v1'",
                [],
                |r| r.get(0),
            )
            .optional()
            .unwrap();
        assert!(done.is_none(), "失败不得写入幂等标记");
        let _ = std::fs::remove_dir_all(&dir);
    }
}


