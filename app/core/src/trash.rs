// SPDX-License-Identifier: GPL-3.0
//! v0.25.0 b 级「歌曲回收站」：可恢复删除与自动清理。
//!
//! - 删除歌曲时把文件 rename 进 `<曲库>/.mt/trash/`，同时把该行完整元数据、
//!   曲源归属与播放列表引用写入 `<曲库>/.mt/trash/manifest.json`，实现**无损恢复**
//!   （恢复后曲源 / 标签 / 列表引用原样回来，不退化成「未指定来源」）。
//! - 两个写入口：右键删除（reason=manual_delete，可恢复）与重复决策自动替换旧版本
//!   （reason=auto_replace，只提供彻底删除，不提供恢复）。
//! - manifest 是唯一真相：文件在回收站 ⟺ manifest 有条目，两者同生共死。扫描天然跳过
//!   `.mt`/trash，回收站文件不会被重新入库（见 `library::is_excluded_dir`）。
//! - 彻底删除按 EQ identity 清理特征缓存，但先确认库内无其它曲目共用该 identity，
//!   避免误删正在使用的 `.bin`/.failed。

use crate::config::Config;
use crate::db;
use crate::eq_features;
use crate::Result;
use std::sync::{Mutex, OnceLock};
use anyhow::Context;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// 删除原因：手动删除可恢复；自动替换的旧版本只可彻底删除。
pub const REASON_MANUAL: &str = "manual_delete";
pub const REASON_AUTO: &str = "auto_replace";
/// v1.4.0：右键「加入黑名单」触发的删除（可恢复；还原时顺带解除黑名单）。
pub const REASON_BLACKLIST: &str = "blacklist";
/// 自动清理期限（天，固定）。
pub const AUTO_CLEAN_DAYS: i64 = 30;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// 回收站条目：文件本体在 trash_dir/stored_name，其余信息全在 manifest。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrashEntry {
    /// 稳定 id（删除时刻毫秒 + 序号），供前端定位单行操作。
    pub id: String,
    pub reason: String,
    /// 删除时刻（UNIX 毫秒），用于 30 天自动清理。
    pub deleted_at: i64,
    /// 原文件相对曲库根的路径（恢复时 root.join 还原；不存绝对路径以支持迁库）。
    pub original_rel: String,
    /// 文件在回收站中的文件名（同名加 _1/_2 后缀，故不等于原文件名）。
    pub stored_name: String,
    pub name: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<i64>,
    pub format: Option<String>,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub bitrate: Option<i64>,
    pub channels: Option<i64>,
    pub quality_tier: Option<String>,
    pub file_size: i64,
    pub created_at: Option<i64>,
    pub genre: Option<String>,
    pub year: Option<i64>,
    /// 原曲源 id（source_kind），恢复时原样写回。
    pub source_kind: String,
    /// 原播放列表 id 列表，恢复时逐条重新挂回。
    pub playlist_ids: Vec<i64>,
    /// 删除前是否已收藏；恢复时写回 download_records.favorite（旧 manifest 缺字段按未收藏）。
    #[serde(default)]
    pub favorite: bool,
    /// EQ 特征身份（artist+name+duration 哈希），彻底删除时防误伤清理。
    pub eq_identity: String,
    /// v1.4.0：运行时派生字段，不落 manifest；供前端显示「已拉黑」徽标与解除图标。
    #[serde(skip, default)]
    pub blacklisted: bool,
    /// v1.4.0：运行时派生的归一化黑名单键，供前端与黑名单规则关联。
    #[serde(skip, default)]
    pub blacklist_key: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Manifest {
    #[serde(default)]
    entries: Vec<TrashEntry>,
}

fn manifest_path(cfg: &Config) -> PathBuf {
    cfg.paths.app_data.join("trash").join("manifest.json")
}

fn trash_dir(cfg: &Config) -> PathBuf {
    cfg.paths.app_data.join("trash")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// v1.0.0：manifest 级互斥——所有 read-modify-write 在业务函数内短持锁；
// read_manifest/write_manifest 本身不取锁（避免业务函数组合调用时嵌套死锁）。
static MANIFEST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
fn manifest_lock() -> &'static Mutex<()> { MANIFEST_LOCK.get_or_init(|| Mutex::new(())) }

fn read_manifest(cfg: &Config) -> Manifest {
    let p = manifest_path(cfg);
    match std::fs::read_to_string(&p) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => Manifest::default(),
    }
}

fn write_manifest(cfg: &Config, m: &Manifest) -> Result<()> {
    let p = manifest_path(cfg);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_string_pretty(m).context("序列化回收站 manifest 失败")?;
    std::fs::write(&p, body).context("写回收站 manifest 失败")?;
    Ok(())
}

/// 生成稳定唯一 id：删除时刻毫秒 + manifest 现有条目数（同毫秒多次删除也不撞）。
fn next_id(m: &Manifest) -> String {
    format!("{}-{}", now_ms(), m.entries.len())
}

/// 原文件相对曲库根的路径：strip_prefix 失败则回退文件名。
fn relative_to_root(cfg: &Config, abs: &Path) -> String {
    let root = cfg.paths.download_root.clone();
    match abs.strip_prefix(&root) {
        Ok(rel) => rel.to_string_lossy().to_string(),
        Err(_) => abs
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
    }
}

/// 查询某曲目所在的所有播放列表 id（恢复时原样挂回）。
fn playlist_ids_for(conn: &Connection, local_id: i64) -> Vec<i64> {
    let mut stmt = match conn.prepare("SELECT playlist_id FROM playlist_items WHERE local_id=?1 ORDER BY playlist_id") {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    stmt.query_map(params![local_id], |r| r.get::<_, i64>(0))
        .map(|rows| rows.filter_map(|r| r.ok()).collect())
        .unwrap_or_default()
}

/// 从下载记录读取完整元数据组装条目。
#[allow(clippy::too_many_arguments)]
fn entry_from_row(
    cfg: &Config,
    conn: &Connection,
    local_id: i64,
    id: String,
    reason: &str,
    original_abs: &Path,
    stored_name: String,
    name: String,
) -> Result<TrashEntry> {
    let row: Option<(
        Option<String>, Option<String>, Option<i64>, Option<String>, Option<i64>,
        Option<i64>, Option<i64>, Option<i64>, Option<String>, i64, Option<i64>,
        Option<String>, Option<i64>, String, i64,
    )> = conn
        .query_row(
            "SELECT artist,album,duration_ms,format,sample_rate,bit_depth,bitrate,channels,
                    quality_tier,file_size,created_at,genre,year,source_kind,COALESCE(favorite,0)
             FROM download_records WHERE local_id=?1",
            params![local_id],
            |r| Ok((
                r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?,
                r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?,
                r.get(12)?, r.get(13)?, r.get(14)?,
            )),
        )
        .optional()?;
    let (artist, album, duration_ms, format, sample_rate, bit_depth, bitrate, channels,
         quality_tier, file_size, created_at, genre, year, source_kind, favorite) = row
        .ok_or_else(|| anyhow::anyhow!("曲目记录已不存在：local_id={}", local_id))?;
    let eq_identity = eq_features::identity_hash(artist.as_deref().unwrap_or(""), &name, duration_ms);
    Ok(TrashEntry {
        id,
        reason: reason.to_string(),
        deleted_at: now_ms(),
        original_rel: relative_to_root(cfg, original_abs),
        stored_name,
        name,
        artist,
        album,
        duration_ms,
        format,
        sample_rate,
        bit_depth,
        bitrate,
        channels,
        quality_tier,
        file_size,
        created_at,
        genre,
        year,
        source_kind,
        playlist_ids: playlist_ids_for(conn, local_id),
        favorite: favorite != 0,
        eq_identity,
        blacklisted: false,
        blacklist_key: String::new(),
    })
}

/// 登记一个手动删除条目（在 trash_track 已把文件 rename 进回收站之后调用）。
pub fn register_manual(
    cfg: &Config,
    conn: &Connection,
    local_id: i64,
    original_abs: &Path,
    stored_name: String,
    name: String,
) -> Result<String> {
    register_manual_with_reason(cfg, conn, local_id, original_abs, stored_name, name, REASON_MANUAL)
}

/// 同上，但可指定删除原因（v1.4.0：加入黑名单时登记 REASON_BLACKLIST）。
pub fn register_manual_with_reason(
    cfg: &Config,
    conn: &Connection,
    local_id: i64,
    original_abs: &Path,
    stored_name: String,
    name: String,
    reason: &str,
) -> Result<String> {
    let _guard = manifest_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut m = read_manifest(cfg);
    let id = next_id(&m);
    let entry = entry_from_row(
        cfg, conn, local_id, id.clone(), reason, original_abs, stored_name, name,
    )?;
    m.entries.push(entry);
    write_manifest(cfg, &m)?;
    Ok(id)
}

/// 自动替换旧版本的元数据快照（由重复决策的库内 existing 提供）。
/// v1.3.25：与此前「只存歌名/歌手/时长」不同，现在完整落盘专辑与音质指标，
/// 与手动删除条目在回收站表格里的展示口径一致（此前的空值是 bug）。
#[derive(Debug, Clone, Default)]
pub struct AutoMeta {
    pub name: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<i64>,
    pub format: Option<String>,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub bitrate: Option<i64>,
    pub channels: Option<i64>,
    pub quality_tier: Option<String>,
    pub file_size: i64,
    pub source_kind: String,
}

/// 登记一个自动替换的旧版本条目（只可彻底删除，不提供恢复）。
/// 由重复决策「采用新版本 → 旧文件进回收站」调用；元数据来自库内 existing 快照。
pub fn register_auto(
    cfg: &Config,
    original_abs: &Path,
    stored_name: String,
    meta: AutoMeta,
) -> Result<()> {
    let _guard = manifest_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut m = read_manifest(cfg);
    let eq_identity = eq_features::identity_hash(
        meta.artist.as_deref().unwrap_or(""), &meta.name, meta.duration_ms,
    );
    let entry = TrashEntry {
        id: next_id(&m),
        reason: REASON_AUTO.to_string(),
        deleted_at: now_ms(),
        original_rel: relative_to_root(cfg, original_abs),
        stored_name,
        name: meta.name,
        artist: meta.artist,
        album: meta.album,
        duration_ms: meta.duration_ms,
        format: meta.format,
        sample_rate: meta.sample_rate,
        bit_depth: meta.bit_depth,
        bitrate: meta.bitrate,
        channels: meta.channels,
        quality_tier: meta.quality_tier,
        file_size: meta.file_size,
        created_at: None,
        genre: None,
        year: None,
        source_kind: meta.source_kind,
        playlist_ids: Vec::new(),
        favorite: false,
        eq_identity,
        blacklisted: false,
        blacklist_key: String::new(),
    };
    m.entries.push(entry);
    write_manifest(cfg, &m)
}

/// 列出回收站条目（前端表格数据源），按删除时间倒序。
pub fn list(cfg: &Config) -> Vec<TrashEntry> {
    let mut m = read_manifest(cfg);
    let rules = crate::blacklist::list(cfg);
    for e in &mut m.entries {
        let k = crate::blacklist::key(&e.name, e.artist.as_deref(), e.album.as_deref());
        e.blacklisted = rules.iter().any(|r| r.key == k);
        e.blacklist_key = k;
    }
    m.entries.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
    m.entries
}

/// 回收站条目试听路径：只按 manifest id 查回收站文件，不接受请求方传入任意路径。
pub fn preview_path(cfg: &Config, id: &str) -> Option<PathBuf> {
    let p = trash_dir(cfg).join(list(cfg).into_iter().find(|e| e.id == id)?.stored_name);
    if p.is_file() && crate::is_playable_audio(&p) { Some(p) } else { None }
}

/// 回收站条目内嵌封面：与试听同口径按 manifest id 定位，实时从音频标签提取，
/// 文件本体仍在回收站目录，无需回填 manifest；无内嵌封面返回 None。
pub fn cover_data(cfg: &Config, id: &str) -> Option<Vec<u8>> {
    let p = preview_path(cfg, id)?;
    crate::audio_meta::extract_cover(&p)
}

/// 彻底删除单条：删回收站文件 + manifest 条目 + 条件清理 EQ 特征。
/// 返回被物理删除的文件数（0/1），供「按结果弹 toast」使用。
pub fn delete_forever(cfg: &Config, id: &str) -> Result<usize> {
    let _guard = manifest_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut m = read_manifest(cfg);
    let Some(pos) = m.entries.iter().position(|e| e.id == id) else {
        return Ok(0);
    };
    let entry = m.entries.remove(pos);
    write_manifest(cfg, &m)?;
    let file = trash_dir(cfg).join(&entry.stored_name);
    let removed = if file.is_file() && std::fs::remove_file(&file).is_ok() { 1 } else { 0 };
    maybe_cleanup_eq(cfg, &entry.eq_identity);
    Ok(removed)
}

/// 清空回收站：删除全部文件 + EQ 条件清理。返回物理删除的文件数。
pub fn empty(cfg: &Config) -> Result<usize> {
    let _guard = manifest_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut m = read_manifest(cfg);
    let mut removed = 0usize;
    for entry in &m.entries {
        let file = trash_dir(cfg).join(&entry.stored_name);
        if file.is_file() && std::fs::remove_file(&file).is_ok() {
            removed += 1;
        }
        maybe_cleanup_eq(cfg, &entry.eq_identity);
    }
    m.entries.clear();
    write_manifest(cfg, &m)?;
    Ok(removed)
}

/// 彻底清理超过 30 天的条目（启动延时 / 打开回收站时调用，开关由调用方判断）。
/// 返回物理删除的文件数（0 则不弹 toast）。
pub fn auto_clean(cfg: &Config) -> Result<usize> {
    let _guard = manifest_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut m = read_manifest(cfg);
    if m.entries.is_empty() {
        return Ok(0);
    }
    let cutoff = now_ms() - AUTO_CLEAN_DAYS * DAY_MS;
    let mut keep = Vec::with_capacity(m.entries.len());
    let mut removed = 0usize;
    let mut changed = false;
    for entry in m.entries.into_iter() {
        if entry.deleted_at < cutoff {
            let file = trash_dir(cfg).join(&entry.stored_name);
            let present = file.is_file();
            // 文件删除失败时保留条目（下次重试）：此前无论成败都从 manifest 丢弃，失败条目会永久失控。
            let gone = !present || std::fs::remove_file(&file).is_ok();
            if gone {
                if present {
                    removed += 1;
                }
                changed = true;
                maybe_cleanup_eq(cfg, &entry.eq_identity);
            } else {
                keep.push(entry);
            }
        } else {
            keep.push(entry);
        }
    }
    if changed {
        m.entries = keep;
        write_manifest(cfg, &m)?;
    }
    Ok(removed)
}

/// 恢复一条手动删除的曲目：文件移回原路径 + 还原索引行 + 播放列表引用。
/// auto_replace 条目不可恢复。返回恢复后的 local_id。
pub fn restore(cfg: &Config, conn: &Connection, id: &str) -> Result<i64> {
    let _guard = manifest_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut m = read_manifest(cfg);
    let Some(pos) = m.entries.iter().position(|e| e.id == id) else {
        return Err(anyhow::anyhow!("回收站条目不存在"));
    };
    let entry = m.entries[pos].clone();
    if entry.reason == REASON_AUTO {
        return Err(anyhow::anyhow!("自动替换的旧版本不支持恢复"));
    }
    let src = trash_dir(cfg).join(&entry.stored_name);
    if !src.is_file() {
        return Err(anyhow::anyhow!("回收站文件已丢失，无法恢复"));
    }
    let root = cfg.paths.download_root.clone();
    let original = root.join(&entry.original_rel);
    if let Some(parent) = original.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // 目标已存在（删后用户又放了同名文件）→ 改名并存，不覆盖。
    let dest = if original.exists() {
        crate::library::unique_destination(
            original.parent().unwrap_or(&root),
            original.file_name().unwrap_or_default(),
        )
    } else {
        original.clone()
    };
    std::fs::rename(&src, &dest).context("从回收站移回文件失败")?;

    let md = std::fs::metadata(&dest)?;
    let fsize = entry.file_size.max(md.len() as i64);
    let fmtime = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    db::upsert_local_record_with_source(
        conn,
        &dest.to_string_lossy(),
        &entry.name,
        entry.artist.as_deref(),
        entry.album.as_deref(),
        entry.duration_ms,
        entry.format.as_deref(),
        entry.sample_rate,
        entry.bit_depth,
        entry.bitrate,
        entry.channels,
        entry.quality_tier.as_deref(),
        fsize,
        fmtime,
        entry.created_at,
        entry.genre.as_deref(),
        entry.year,
        Some(&entry.source_kind),
        None,
        None,
    )?;
    let new_id: i64 = conn.query_row(
        "SELECT local_id FROM download_records WHERE file_path=?1 AND status='downloaded'",
        params![dest.to_string_lossy()],
        |r| r.get(0),
    )?;
    // 删除前的收藏标记随条目保存，恢复时写回（与曲源 / 元数据 / 播放列表引用同为无损恢复口径）。
    if entry.favorite {
        db::set_favorite(conn, new_id, true)?;
    }
    for pid in &entry.playlist_ids {
        if db::playlist_exists(conn, *pid)? {
            db::add_to_playlist(conn, *pid, new_id)?;
        }
    }
    m.entries.remove(pos);
    write_manifest(cfg, &m)?;
    // v1.4.0：还原即放行——无论条目是否因「加入黑名单」进站，都顺带解除同键黑名单规则。
    crate::blacklist::remove_for_trash(cfg, &entry)?;
    Ok(new_id)
}

/// 库内是否仍有曲目解析出与该 identity 相同的 EQ 身份。
fn eq_identity_in_library(conn: &Connection, identity: &str) -> bool {
    let mut stmt = match conn.prepare(
        "SELECT artist, name, duration_ms FROM download_records
         WHERE status='downloaded' AND file_path IS NOT NULL",
    ) {
        Ok(s) => s,
        Err(_) => return true,
    };
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, Option<String>>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<i64>>(2)?,
        ))
    });
    if let Ok(rows) = rows {
        for row in rows.flatten() {
            let (artist, name, dur) = row;
            if eq_features::identity_hash(artist.as_deref().unwrap_or(""), &name, dur) == identity {
                return true;
            }
        }
    }
    false
}

/// 若库内没有其它曲目共用该 EQ identity，才删对应特征文件（防误伤共享缓存）。
fn maybe_cleanup_eq(cfg: &Config, identity: &str) {
    if identity.is_empty() || eq_identity_in_memory(cfg, identity) {
        return;
    }
    let dir = cfg.paths.download_root.join(".mt").join("eq-features");
    for ext in ["bin", "failed"] {
        let _ = std::fs::remove_file(dir.join(format!("{}.{}", identity, ext)));
    }
}

/// 用只读连接检查身份是否仍被占用；失败时保守返回 true（宁可不删）。
fn eq_identity_in_memory(cfg: &Config, identity: &str) -> bool {
    match Connection::open(cfg.paths.app_data.join("library.db")) {
        Ok(conn) => eq_identity_in_library(&conn, identity),
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{self, LibrarySettings};

    fn test_cfg(tag: &str) -> (Config, std::path::PathBuf) {
        let base = std::env::temp_dir().join(format!("kqk-trashbin-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let lib: LibrarySettings = config::default_library_settings(&base);
        let app: config::AppSettings = toml::from_str("").unwrap();
        (Config::merge(&app, &lib), base)
    }

    fn insert_track(cfg: &Config, name: &str, source: &str) -> (rusqlite::Connection, i64) {
        let conn = db::open(cfg).unwrap();
        db::upsert_local_record_with_source(
            &conn,
            &cfg.paths.download_root.join(format!("{}.flac", name)).to_string_lossy(),
            name,
            Some("Artist"),
            Some("Album"),
            Some(200000),
            Some("flac"),
            Some(44100),
            Some(24),
            None,
            Some(2),
            Some("lossless"),
            1000,
            0,
            None,
            Some("Pop"),
            Some(2020),
            Some(source),
            None,
            None,
        )
        .unwrap();
        let id: i64 = conn.query_row(
            "SELECT local_id FROM download_records WHERE name=?1",
            params![name],
            |r| r.get(0),
        ).unwrap();
        (conn, id)
    }

    #[test]
    fn manual_delete_and_restore_preserves_source_and_playlist() {
        let (cfg, base) = test_cfg("restore");
        let (conn, id) = insert_track(&cfg, "SongA", "netease_x");
        let pl = db::create_playlist(&conn, "MyList").unwrap();
        db::add_to_playlist(&conn, pl, id).unwrap();
        let src = cfg.paths.download_root.join("SongA.flac");
        std::fs::write(&src, b"audio").unwrap();
        let stored = "SongA.flac".to_string();
        let tid = register_manual(&cfg, &conn, id, &src, stored.clone(), "SongA".to_string()).unwrap();
        db::delete_track(&conn, id).unwrap();
        std::fs::rename(&src, trash_dir(&cfg).join(&stored)).unwrap();
        assert_eq!(list(&cfg).len(), 1);
        assert_eq!(list(&cfg)[0].source_kind, "netease_x");
        assert_eq!(list(&cfg)[0].playlist_ids, vec![pl]);
        let new_id = restore(&cfg, &conn, &tid).unwrap();
        assert!(cfg.paths.download_root.join("SongA.flac").is_file());
        let sk: String = conn.query_row(
            "SELECT source_kind FROM download_records WHERE local_id=?1", params![new_id], |r| r.get(0)
        ).unwrap();
        assert_eq!(sk, "netease_x");
        let in_pl: i64 = conn.query_row(
            "SELECT COUNT(*) FROM playlist_items WHERE playlist_id=?1 AND local_id=?2",
            params![pl, new_id], |r| r.get(0)
        ).unwrap();
        assert_eq!(in_pl, 1, "恢复后应重新挂回原播放列表");
        assert_eq!(list(&cfg).len(), 0);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn delete_forever_removes_file_and_entry() {
        let (cfg, base) = test_cfg("forever");
        let (conn, _id) = insert_track(&cfg, "SongB", "local_scan");
        let src = cfg.paths.download_root.join("SongB.flac");
        std::fs::write(&src, b"audio").unwrap();
        let stored = "SongB.flac".to_string();
        register_auto(&cfg, &src, stored.clone(), AutoMeta {
            name: "SongB".into(), artist: Some("Artist".into()), duration_ms: Some(200000),
            source_kind: "local_scan".into(), ..AutoMeta::default()
        }).unwrap();
        let idstr = list(&cfg)[0].id.clone();
        std::fs::rename(&src, trash_dir(&cfg).join(&stored)).unwrap();
        let removed = delete_forever(&cfg, &idstr).unwrap();
        assert_eq!(removed, 1);
        assert!(!trash_dir(&cfg).join(&stored).exists());
        assert_eq!(list(&cfg).len(), 0);
        drop(conn);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn auto_replace_preserves_album_and_audio_meta() {
        let (cfg, base) = test_cfg("auto_meta");
        let src = cfg.paths.download_root.join("Old.flac");
        std::fs::write(&src, b"audio").unwrap();
        register_auto(&cfg, &src, "Old.flac".into(), AutoMeta {
            name: "Song".into(),
            artist: Some("Artist".into()),
            album: Some("Album".into()),
            duration_ms: Some(200000),
            format: Some("flac".into()),
            sample_rate: Some(96000),
            bit_depth: Some(24),
            bitrate: Some(1411000),
            channels: Some(2),
            quality_tier: Some("hires".into()),
            file_size: 123456,
            source_kind: "local_scan".into(),
        }).unwrap();
        let entry = &list(&cfg)[0];
        assert_eq!(entry.reason, REASON_AUTO);
        assert_eq!(entry.album.as_deref(), Some("Album"));
        assert_eq!(entry.format.as_deref(), Some("flac"));
        assert_eq!(entry.sample_rate, Some(96000));
        assert_eq!(entry.bit_depth, Some(24));
        assert_eq!(entry.bitrate, Some(1411000));
        assert_eq!(entry.channels, Some(2));
        assert_eq!(entry.quality_tier.as_deref(), Some("hires"));
        assert_eq!(entry.file_size, 123456);
        drop(src);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn auto_clean_only_removes_entries_older_than_30_days() {
        let (cfg, base) = test_cfg("autoclean");
        let (conn, _id) = insert_track(&cfg, "Old", "local_scan");
        let src = cfg.paths.download_root.join("Old.flac");
        std::fs::write(&src, b"audio").unwrap();
        let stored = "Old.flac".to_string();
        register_auto(&cfg, &src, stored.clone(), AutoMeta {
            name: "Old".into(), artist: Some("Artist".into()), duration_ms: Some(200000),
            source_kind: "local_scan".into(), ..AutoMeta::default()
        }).unwrap();
        std::fs::rename(&src, trash_dir(&cfg).join(&stored)).unwrap();
        // 手动把该条目的 deleted_at 改成 31 天前。
        let mp = manifest_path(&cfg);
        let mut m: Manifest = serde_json::from_str(&std::fs::read_to_string(&mp).unwrap()).unwrap();
        m.entries[0].deleted_at = now_ms() - 31 * DAY_MS;
        std::fs::write(&mp, serde_json::to_string_pretty(&m).unwrap()).unwrap();
        let removed = auto_clean(&cfg).unwrap();
        assert_eq!(removed, 1);
        assert_eq!(list(&cfg).len(), 0);
        drop(conn);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn blacklist_reason_restores_and_unblocks() {
        let (cfg, base) = test_cfg("blacklist_restore");
        let (conn, id) = insert_track(&cfg, "Banned", "local_scan");
        let src = cfg.paths.download_root.join("Banned.flac");
        std::fs::write(&src, b"audio").unwrap();
        let stored = "Banned.flac".to_string();
        crate::blacklist::add(&cfg, "Banned", Some("Artist"), Some("Album")).unwrap();
        let tid = register_manual_with_reason(
            &cfg, &conn, id, &src, stored.clone(), "Banned".into(), REASON_BLACKLIST,
        ).unwrap();
        db::delete_track(&conn, id).unwrap();
        std::fs::rename(&src, trash_dir(&cfg).join(&stored)).unwrap();
        let entry = &list(&cfg)[0];
        assert_eq!(entry.reason, REASON_BLACKLIST);
        assert!(entry.blacklisted);
        assert!(!entry.blacklist_key.is_empty());
        restore(&cfg, &conn, &tid).unwrap();
        assert!(!crate::blacklist::contains(&cfg, "Banned", Some("Artist"), Some("Album")));
        assert!(list(&cfg).is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn restore_keeps_favorite_flag() {
        let (cfg, base) = test_cfg("restore_fav");
        let (conn, id) = insert_track(&cfg, "FavSong", "local_scan");
        db::set_favorite(&conn, id, true).unwrap();
        let src = cfg.paths.download_root.join("FavSong.flac");
        std::fs::write(&src, b"audio").unwrap();
        let stored = "FavSong.flac".to_string();
        let tid = register_manual(&cfg, &conn, id, &src, stored.clone(), "FavSong".to_string()).unwrap();
        db::delete_track(&conn, id).unwrap();
        std::fs::rename(&src, trash_dir(&cfg).join(&stored)).unwrap();
        assert!(list(&cfg)[0].favorite, "回收站条目应记录删除前的收藏状态");
        let new_id = restore(&cfg, &conn, &tid).unwrap();
        let fav: i64 = conn.query_row(
            "SELECT favorite FROM download_records WHERE local_id=?1",
            params![new_id],
            |r| r.get(0),
        ).unwrap();
        assert_eq!(fav, 1, "恢复后收藏标记不得丢失");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn auto_clean_keeps_entries_whose_file_delete_fails() {
        let (cfg, base) = test_cfg("autoclean_fail");
        let src = cfg.paths.download_root.join("Stuck.flac");
        std::fs::write(&src, b"audio").unwrap();
        let stored = "Stuck.flac".to_string();
        register_auto(&cfg, &src, stored.clone(), AutoMeta {
            name: "Stuck".into(), artist: Some("Artist".into()), duration_ms: Some(200000),
            source_kind: "local_scan".into(), ..AutoMeta::default()
        }).unwrap();
        let stored_path = trash_dir(&cfg).join(&stored);
        std::fs::rename(&src, &stored_path).unwrap();
        let mp = manifest_path(&cfg);
        let mut m: Manifest = serde_json::from_str(&std::fs::read_to_string(&mp).unwrap()).unwrap();
        m.entries[0].deleted_at = now_ms() - 31 * DAY_MS;
        std::fs::write(&mp, serde_json::to_string_pretty(&m).unwrap()).unwrap();

        // 制造删除失败：Windows 以不含 FILE_SHARE_DELETE 的句柄占用文件；Unix 锁住回收站目录。
        #[cfg(windows)]
        let _blocker = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&stored_path)
                .unwrap()
        };
        #[cfg(not(windows))]
        let _restore_perm = {
            use std::os::unix::fs::PermissionsExt;
            let td = trash_dir(&cfg);
            let orig = std::fs::metadata(&td).unwrap().permissions();
            let mut ro = orig.clone();
            ro.set_mode(0o555);
            std::fs::set_permissions(&td, ro).unwrap();
            (td, orig)
        };

        let removed = auto_clean(&cfg).unwrap();
        assert_eq!(removed, 0, "删除失败不得计入已清理");
        assert_eq!(list(&cfg).len(), 1, "删除失败的条目必须保留在 manifest 供下次重试");

        #[cfg(not(windows))]
        {
            let (td, orig) = _restore_perm;
            std::fs::set_permissions(&td, orig).unwrap();
        }
        #[cfg(windows)]
        drop(_blocker);
        let _ = std::fs::remove_dir_all(&base);
    }
}

