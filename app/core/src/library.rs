// SPDX-License-Identifier: GPL-3.0
//! 曲库扫描与文件整理入库。
//! - scan_library：遍历 download_root，抽取音质元数据并入库（本地文件 song_id 为 NULL）。
//! - 内部工具：derive_names / target_path / convert_ncm 同时供 import 模块复用。
//! 说明：网易云服务端登录与下载已于 2026-10-29 移除；同步能力未来若恢复将基于官方开发者 API
//! 另起授权模块，本文件不再保留 WEAPI 相关逻辑。
use crate::audio_meta::AudioMeta;
use crate::config::Config;
use crate::db;
use crate::duplicates::{self, Candidate, FileMode, Origin};
use crate::Result;
use crate::is_playable_audio;
use anyhow::{anyhow, bail};
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::Metadata;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// 递归扫描曲库目录，写入 download_records，并清理磁盘上已不存在的孤儿记录。
///
/// FR-22 W3-A′ 两阶段：阶段① 只把「新增/变更」文件收集成候选（`(size,mtime)` 门控仍生效），
/// 阶段② 由 `duplicates::finalize()` 按三元组分桶统一判定「正常入库 / 静默跳过 / 挂起成重复组」。
/// 启动 boot scan 只静默登记挂起组（P1①），不弹窗；角标由 `/api/status` 读当前曲库的未决组数。
pub fn scan_library(cfg: &Config, conn: &Connection) -> Result<db::ScanStats> {
    scan_library_with_options(cfg, conn, false)
}

/// v0.18.11：`force=true` 忽略快速扫描缓存、强制全量枚举并重写目录指纹。
/// 默认路径仍是全量枚举，但每个文件只取一次 `Metadata`、DB 清单一次读入。
pub fn scan_library_with_options(
    cfg: &Config,
    conn: &Connection,
    force: bool,
) -> Result<db::ScanStats> {
    static NEVER_CANCEL: AtomicBool = AtomicBool::new(false);
    scan_library_with_cancel(cfg, conn, force, &NEVER_CANCEL)
}

/// v0.19.6：可被切库取消的扫描。取消只在目录项边界检查；阶段①只收集候选不写库，
/// 所以置位后直接返回，绝不进入 finalize / 对账 / 缓存写盘，不留半份结果。
pub fn scan_library_with_cancel(
    cfg: &Config,
    conn: &Connection,
    force: bool,
    cancel: &AtomicBool,
) -> Result<db::ScanStats> {
    let mut stats = db::ScanStats {
        scanned: 0,
        inserted: 0,
        updated: 0,
        removed: 0,
        marked: 0,
        recovered: 0,
        held: 0,
        loose_encrypted: Vec::new(),
    };
    let index = db::load_scan_index(conn)?;
    let mut paths_by_dir: HashMap<String, Vec<(String, i64)>> = HashMap::new();
    for (path, entry) in &index {
        if let Some(parent) = Path::new(path).parent() {
            paths_by_dir
                .entry(parent.to_string_lossy().into_owned())
                .or_default()
                .push((path.clone(), entry.size));
        }
    }
    let fast = cfg.import.fast_scan;
    let mut ctx = ScanCtx {
        cfg,
        conn,
        index: &index,
        paths_by_dir,
        dir_cache: if fast { db::load_dir_cache(conn)? } else { HashMap::new() },
        fixes: Vec::new(),
        seen: HashMap::new(),
        fast,
        force,
        cancel,
    };
    let mut batch: Vec<Candidate> = Vec::new();
    scan_dir(&cfg.paths.download_root, &mut ctx, None, &mut stats, &mut batch)?;
    if cancel.load(Ordering::Relaxed) {
        return Ok(stats); // 切库停止：不写库、不对账、不刷目录缓存
    }
    db::apply_created_at_fixes(conn, &ctx.fixes)?;
    let outcome = duplicates::finalize(cfg, conn, &batch)?;
    stats.inserted += outcome.imported;
    stats.updated += outcome.updated;
    stats.held = outcome.held;
    // v0.17.7 第三段：不可访问打标 / 复核恢复 / 真删后的孤儿清理（不自动删库）。
    // v0.18.11：枚举过的文件复用 size 判定，跳过时按缓存清单填充，避免二次 stat。
    let (marked, recovered) = db::reconcile_unavailable_with_seen(conn, Some(&ctx.seen))?;
    stats.marked = marked;
    stats.recovered = recovered;
    if ctx.fast {
        db::replace_dir_cache(conn, &ctx.dir_cache)?;
    }
    Ok(stats)
}

/// 一次扫描的共享状态：文件级清单只读，写缓冲（创建时间校正 / 已见文件 / 目录指纹）
/// 在末尾分别批量落库，避免逐文件 SQLite 语句。
struct ScanCtx<'a> {
    cfg: &'a Config,
    conn: &'a Connection,
    index: &'a db::ScanIndex,
    /// 目录 → 该目录下已入库文件的 `(path, size)`，快筛跳过时用它填充 seen。
    paths_by_dir: HashMap<String, Vec<(String, i64)>>,
    dir_cache: HashMap<String, db::DirCacheRow>,
    fixes: Vec<db::CreatedAtFix>,
    seen: HashMap<String, i64>,
    fast: bool,
    force: bool,
    cancel: &'a AtomicBool,
}

/// 「删除歌曲」的结果摘要（对应 docs/01 FR-21）。
#[derive(Debug, Clone)]
pub struct TrashOutcome {
    pub name: String,
    /// 文件已移入回收站时的目标路径；源文件本就不存在时为 None（仅清理索引）。
    pub trashed_path: Option<String>,
    /// 被一并清掉的播放列表引用条数。
    pub playlists_affected: u32,
    /// v0.25.0：回收站登记条目的 id（仅文件成功移入时有）。
    pub trash_id: Option<String>,
}

/// 把一首曲目移入曲库回收站 `<曲库>/.mt/trash/`，并从索引与所有播放列表移除。
///
/// - **不做不可逆删除**：`std::fs::rename` 到回收站，用户可手动取回；同名自动加 `_1/_2` 后缀。
/// - **先移文件、后删索引**；索引删除失败时把文件移回，保证「文件在回收站 ⟺ 曲库里没有它」。
/// - 只删索引是无效的（文件还在磁盘，下次扫描会重新入库），故两者必须同时发生，
///   且扫描端必须跳过 `.mt`（见 `is_excluded_dir`）。
/// - 路径必须落在当前曲库根内，防止 DB 里的 file_path 被篡改成指向任意位置的文件。
pub fn trash_track(cfg: &Config, conn: &Connection, local_id: i64) -> Result<TrashOutcome> {
    trash_track_with_reason(cfg, conn, local_id, crate::trash::REASON_MANUAL)
}

/// 同 `trash_track`，但可指定回收站原因（v1.4.0：加入黑名单时登记 REASON_BLACKLIST）。
pub fn trash_track_with_reason(
    cfg: &Config,
    conn: &Connection,
    local_id: i64,
    reason: &str,
) -> Result<TrashOutcome> {
    let row: Option<(Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT name, file_path FROM download_records WHERE local_id=?1",
            [local_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (name, file_path) = row.ok_or_else(|| anyhow!("曲目不存在或已被删除"))?;
    let name = name.unwrap_or_default();

    // 无路径的历史占位记录：没有文件可移，只清索引。
    let Some(file_path) = file_path.filter(|s| !s.trim().is_empty()) else {
        let affected = db::delete_track(conn, local_id)?;
        return Ok(TrashOutcome {
            name,
            trashed_path: None,
            playlists_affected: affected,
            trash_id: None,
        });
    };

    let src = ensure_within_library(cfg, Path::new(&file_path))?;
    let trash_dir = cfg.paths.app_data.join("trash");
    std::fs::create_dir_all(&trash_dir)?;

    let mut moved: Option<PathBuf> = None;
    let mut trash_id: Option<String> = None;
    if src.exists() {
        let dest = unique_destination(&trash_dir, src.file_name().unwrap_or_else(|| OsStr::new("track")));
        std::fs::rename(&src, &dest).map_err(|e| {
            anyhow!("无法把文件移入回收站：{e}（文件可能被播放器占用，曲目索引保持不变）")
        })?;
        // v0.25.0：在删索引之前登记 manifest（此时 DB 记录还在，可无损读曲源/元数据/列表引用）。
        // 登记失败 → 文件移回原位，保证「文件在回收站 ⟺ manifest 有条目」不失衡。
        let stored = dest.file_name().unwrap_or_default().to_string_lossy().to_string();
        match crate::trash::register_manual_with_reason(cfg, conn, local_id, &src, stored, name.clone(), reason) {
            Ok(id) => {
                trash_id = Some(id);
                moved = Some(dest);
            }
            Err(e) => {
                let _ = std::fs::rename(&dest, &src);
                return Err(e.context("登记回收站失败，已取消删除"));
            }
        }
    }

    match db::delete_track(conn, local_id) {
        Ok(affected) => Ok(TrashOutcome {
            name,
            trashed_path: moved.map(|p| p.to_string_lossy().to_string()),
            playlists_affected: affected,
            trash_id,
        }),
        Err(e) => {
            // 索引没删掉 → 把文件放回原位并撤销 manifest 条目。
            if let Some(dest) = &moved {
                let _ = std::fs::rename(dest, &src);
            }
            if let Some(id) = &trash_id {
                let _ = crate::trash::delete_forever(cfg, id);
            }
            Err(e)
        }
    }
}

/// v1.4.0：右键「加入黑名单」= 建立曲库级黑名单规则 + 把曲目移入回收站（reason=blacklist）。
/// 规则先写、删除后做；若删除失败则撤销本次新建的规则（幂等语义下保留原有规则）。
pub fn blacklist_track(cfg: &Config, conn: &Connection, local_id: i64) -> Result<TrashOutcome> {
    let row: Option<(Option<String>, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT name, artist, album FROM download_records WHERE local_id=?1",
            [local_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let (name, artist, album) = row.ok_or_else(|| anyhow!("曲目不存在或已被删除"))?;
    let name = name.unwrap_or_default();
    let had_rule = crate::blacklist::contains(cfg, &name, artist.as_deref(), album.as_deref());
    let entry = crate::blacklist::add(cfg, &name, artist.as_deref(), album.as_deref())?;
    match trash_track_with_reason(cfg, conn, local_id, crate::trash::REASON_BLACKLIST) {
        Ok(out) => Ok(out),
        Err(e) => {
            if !had_rule {
                let _ = crate::blacklist::remove(cfg, &entry.key);
            }
            Err(e)
        }
    }
}

/// 校验并规范化曲目路径：必须是绝对（或相对曲库根）且词法上落在当前曲库根内。
/// 供 `trash_track` 与 `/api/tracks/reveal` 共用，避免越界操作曲库外文件。
pub fn ensure_within_library(cfg: &Config, path: &Path) -> Result<PathBuf> {
    let root = lexical_clean(&cfg.paths.download_root);
    let abs = if path.is_absolute() {
        lexical_clean(path)
    } else {
        lexical_clean(&root.join(path))
    };
    if !abs.starts_with(&root) {
        bail!("文件不在当前曲库目录内，拒绝操作：{}", abs.display());
    }
    Ok(abs)
}

/// 词法消除 `.` / `..`（不访问磁盘，对已不存在的文件同样有效）。
fn lexical_clean(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// 回收站里同名文件自动避让：`<stem>_1.<ext>`、`<stem>_2.<ext>`……
pub(crate) fn unique_destination(dir: &Path, name: &OsStr) -> PathBuf {
    let base = Path::new(name);
    let stem = base.file_stem().and_then(|s| s.to_str()).unwrap_or("track");
    let ext = base.extension().and_then(|s| s.to_str()).unwrap_or("");
    let direct = dir.join(name);
    if !direct.exists() {
        return direct;
    }
    for i in 1..1000 {
        let candidate = if ext.is_empty() {
            dir.join(format!("{stem}_{i}"))
        } else {
            dir.join(format!("{stem}_{i}.{ext}"))
        };
        if !candidate.exists() {
            return candidate;
        }
    }
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    dir.join(format!("{stem}_{ms}.{ext}"))
}

/// 曲库扫描要跳过的目录名：暂存目录 + **元数据目录 `.mt`** + 回收站目录 `trash`。
///
/// `.mt` 里放 config.toml / library.db / playstate.json / trash/，本就不是音乐目录；
/// 尤其 `trash/` 存的是「已删除」的音频，若不跳过，下次扫描会把它们**重新入库**，
/// 右键「删除歌曲」就会失效。FR-22 的 `pending-duplicates/` 同理（挂起文件不能重新入库）。
/// 曲库根即扫描根（`cfg.paths.download_root`），故这层判断是必需的。
fn is_excluded_dir(name: &OsStr) -> bool {
    matches!(
        name.to_str(),
        Some(".mt")
            | Some("_ncm_raw")
            | Some("ing")
            | Some("ncm")
            | Some("pending-duplicates")
            | Some("trash")
    )
}

fn scan_dir(
    root: &Path,
    ctx: &mut ScanCtx,
    parent_md: Option<&Metadata>,
    stats: &mut db::ScanStats,
    batch: &mut Vec<Candidate>,
) -> Result<()> {
    if ctx.cancel.load(Ordering::Relaxed) {
        return Ok(());
    }
    let path_s = root.to_string_lossy().into_owned();
    let md = match parent_md {
        Some(m) => Some(m.clone()),
        None => std::fs::metadata(root).ok(),
    };
    let dir_mtime = md.as_ref().map(metadata_mtime_secs).unwrap_or(0);
    // v0.18.11 A：目录 mtime + 子项数命中缓存 → 不枚举该目录文件，
    // 但仍递归到缓存记录的子目录（子目录内新增文件会改它自己的 mtime）。
    if ctx.fast && !ctx.force {
        if let Some(cached) = ctx.dir_cache.get(&path_s) {
            // 目录 mtime 只取秒，密集操作时同一秒内的增删可能被漏掉；补一次轻量 read_dir
            // 计数比对（不逐文件 stat / 不查库），命中才真正跳过整棵子树。
            let child_count_now = std::fs::read_dir(root).ok().map(|rd| rd.count() as i64);
            if dir_mtime != 0
                && cached.mtime_secs == dir_mtime
                && child_count_now == Some(cached.child_count)
            {
                stats.scanned = stats.scanned.saturating_add(cached.audio_count);
                if let Some(files) = ctx.paths_by_dir.get(&path_s) {
                    for (p, size) in files {
                        ctx.seen.insert(p.clone(), *size);
                    }
                }
                let children = cached.child_dirs.clone();
                for child in children {
                    scan_dir(Path::new(&child), ctx, None, stats, batch)?;
                }
                return Ok(());
            }
        }
    }
    let mut child_count = 0i64;
    let mut audio_count = 0u32;
    let mut child_dirs = Vec::new();
    for entry in std::fs::read_dir(root)? {
        if ctx.cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        let entry = entry?;
        child_count += 1;
        let path = entry.path();
        let ft = entry.file_type()?;
        if ft.is_dir() {
            if path.file_name().map(is_excluded_dir).unwrap_or(false) {
                continue; // 暂存 / 元数据 / 回收站 / 挂起目录不参与可播放曲库扫描
            }
            let child_md = entry.metadata().ok();
            child_dirs.push(path.to_string_lossy().into_owned());
            scan_dir(&path, ctx, child_md.as_ref(), stats, batch)?;
        } else if ft.is_file() && is_playable_audio(&path) {
            audio_count += 1;
            let file_md = entry.metadata()?;
            scan_file(&path, ctx, &file_md, stats, batch)?;
        } else if ft.is_file() && crate::encrypted::is_encrypted(&path) {
            // 散落加密文件（不在旧 ing/ncm 暂存目录内）：不作为音频入库，仅记录路径，
            // 由前端扫描完成后弹窗询问是否处理（v0.17.3：原件不删不挪，有工具才转换入库）。
            stats.loose_encrypted.push(path.to_string_lossy().to_string());
        }
    }
    if ctx.fast {
        ctx.dir_cache.insert(
            path_s.clone(),
            db::DirCacheRow {
                dir_path: path_s,
                mtime_secs: dir_mtime,
                child_count,
                audio_count,
                child_dirs,
            },
        );
    }
    Ok(())
}

/// 阶段①：只收集候选，不写 DB、不搬文件。判重与入库统一在批次结束后做（P4 / W3-A′）。
/// v0.18.11：`md` 由 `DirEntry::metadata()` 一次取得（Windows 上随目录枚举返回，无额外 stat）。
fn scan_file(
    path: &Path,
    ctx: &mut ScanCtx,
    md: &Metadata,
    stats: &mut db::ScanStats,
    batch: &mut Vec<Candidate>,
) -> Result<()> {
    stats.scanned += 1;
    let size = md.len() as i64;
    let mtime = metadata_mtime_secs(md);
    let created_ms = metadata_created_ms(md);
    let path_s = path.to_string_lossy().to_string();
    ctx.seen.insert(path_s.clone(), size);
    // 增量门控：已有记录且 (file_size, file_mtime) 均未变 → 跳过 lofty 抽取（省去主要 I/O）。
    // mtime 不可得（0）或缓存为 NULL 时视为「未缓存」，下探抽取。
    let cached = ctx.index.get(&path_s);
    if let Some(entry) = cached {
        if entry.size == size && entry.mtime == Some(mtime) && mtime != 0 {
            // 文件未变：仍校正「文件创建时间」。旧库迁移时该列回填的是 file_mtime 近似值，
            // 这里先缓冲，扫描末尾按同一条件单事务批量写；值没变化则不产生写入。
            if let Some(ms) = created_ms {
                if entry.created_at != Some(ms) {
                    ctx.fixes.push(db::CreatedAtFix {
                        path: path_s.clone(),
                        created_ms: ms,
                    });
                }
            }
            // #28（用户拍板）：genre IS NULL 的旧记录仍下探抽取一次，回填流派 / 年份。
            // 抽取后即使文件没有这些标签，genre 也会落空串标记为「已尝试」，
            // 因此这次额外 I/O 只发生一次，后续扫描恢复原有零 lofty 抽取的性能。
            if entry.tags_extracted {
                return Ok(()); // 未变更且标签已抽取，无需重抽
            }
        }
    }
    match duplicates::candidate_from_audio(ctx.cfg, path, FileMode::Scan, Origin::Scan) {
        Ok(c) if cached.is_some() => {
            // 已有路径只刷新元数据，不参与查重、不搬文件：外部改 tag 后不再因撞身份被 Skip/Hold。
            refresh_existing_metadata(ctx.cfg, ctx.conn, &c, path)?;
            stats.updated += 1;
        }
        Ok(c) => batch.push(c),
        Err(e) => eprintln!("扫描抽取元数据失败 {}: {e}", path.display()),
    }
    Ok(())
}

/// 扫描时按文件标签就地刷新库内已有记录；source_kind / ncm 来源传 None 由 upsert 保留原值。
fn refresh_existing_metadata(
    cfg: &Config,
    conn: &rusqlite::Connection,
    c: &Candidate,
    path: &Path,
) -> Result<()> {
    duplicates::forget_pending_groups_for_path(cfg, &c.source)?;
    db::upsert_local_record_with_source(
        conn,
        &c.source,
        &c.name,
        Some(&c.artist),
        c.album.as_deref(),
        c.duration_ms,
        Some(&c.format),
        c.sample_rate,
        c.bit_depth,
        c.bitrate,
        c.channels,
        Some(&c.quality_tier),
        c.size,
        c.mtime,
        file_created_ms(path),
        c.genre.as_deref(),
        c.year,
        None,
        None,
        None,
    )?;
    Ok(())
}

/// v0.23.17：切歌时单曲检测并按标签就地刷新。
/// 仅当磁盘 (size, mtime) 与库内记录不一致时才 lofty 抽取 + UPDATE；
/// 内容未变返回 Ok(false)（绝大多数切歌走此路径，零额外抽取）。
/// 半写文件导致抽取失败时静默返回 Ok(false)，不写库、不提示，下次切歌再试。
/// 写连接用 try_lock：导入长事务占用时跳过，本次不刷新，交给下次扫描/切歌。
pub fn refresh_track_if_changed(
    cfg: &Config,
    path_s: &str,
    db_size: i64,
    db_mtime: Option<i64>,
    write_conn: &Connection,
) -> Result<bool> {
    let path = Path::new(path_s);
    let md = match std::fs::metadata(path) {
        Ok(md) if md.len() > 0 => md,
        _ => return Ok(false), // 文件不可访问/半写：交给 verify 与全量扫描，静默跳过
    };
    let size = md.len() as i64;
    let mtime = metadata_mtime_secs(&md);
    let changed = size != db_size || (mtime != 0 && db_mtime != Some(mtime));
    if !changed {
        return Ok(false);
    }
    let c = match duplicates::candidate_from_audio(cfg, path, FileMode::Scan, Origin::Scan) {
        Ok(c) => c,
        Err(_) => return Ok(false), // 静默跳过半写 / 探测失败
    };
    refresh_existing_metadata(cfg, write_conn, &c, path)?;
    Ok(true)
}

/// 从已取得的 `Metadata` 取修改时间（秒，UNIX 纪元）。不可得返回 0（视为未缓存）。
pub(crate) fn metadata_mtime_secs(md: &Metadata) -> i64 {
    use std::time::UNIX_EPOCH;
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 从已取得的 `Metadata` 取创建时间（UNIX 毫秒），不可用时退化为修改时间。
fn metadata_created_ms(md: &Metadata) -> Option<i64> {
    use std::time::UNIX_EPOCH;
    let t = md.created().ok().or_else(|| md.modified().ok())?;
    t.duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as i64)
}

/// 取音频文件的**文件系统创建时间**（UNIX 毫秒），供列表「创建时间」列显示。
///
/// Windows 上 `Metadata::created()` 即资源管理器里的「创建时间」（birth time）。
/// 部分文件系统 / 平台不提供 birth time → 退化为文件修改时间，保证这一列不会整列为空；
/// 完全取不到（文件已消失等）时返回 None，前端按「隐藏而非占位」契约渲染空单元格。
pub fn file_created_ms(path: &Path) -> Option<i64> {
    use std::time::UNIX_EPOCH;
    let md = std::fs::metadata(path).ok()?;
    let t = md.created().ok().or_else(|| md.modified().ok())?;
    t.duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as i64)
}

/// 计算下载/导入目标路径：按 `cfg.library.file_scheme` 组织到 download_root 下。
/// 方案见 docs/05 §4a：artist_album | album | artist | flat。
pub fn target_path(cfg: &Config, artist: &str, album: &str, title: &str, ext: &str) -> PathBuf {
    let rel = crate::config::target_path(&cfg.library.file_scheme, artist, album, title);
    let mut p = cfg.paths.download_root.join(&rel);
    p.set_extension(ext);
    p
}

/// 从文件路径与音频标签推导（曲名, 艺人, 专辑）。标签优先，缺失时回退到目录/文件名。
pub fn derive_names(path: &Path, meta: &AudioMeta) -> (String, Option<String>, Option<String>) {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("未知曲目")
        .to_string();
    let parent = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .map(|s| s.to_string());
    let name = meta.title.clone().unwrap_or(stem);
    let artist = meta.artist.clone().or(parent);
    let album = meta.album.clone();
    (name, artist, album)
}

/// 调用加密文件转换工具：在 `input` 同目录产出解码后的音频文件，返回其路径。
/// 按文件后缀与已安装工具经 `encrypted::pick_converter` 选择能力规格，
/// 模板支持 `{tool}` / `{input}` / `{input_dir}`；用户自定义模板优先于规格默认模板。
/// 提取为 pub 供 import 模块复用（导入加密文件分支）。
pub fn convert_encrypted(cfg: &Config, input: &Path) -> Result<PathBuf> {
    let tools = cfg.converter.installed_tools();
    let (spec, tool) = crate::encrypted::pick_converter_for_config(input, &cfg.converter.tool_path, &tools)
        .ok_or_else(|| anyhow::anyhow!("未配置可用于该加密文件的转换工具"))?;
    let template = if cfg.converter.command_template != crate::encrypted::CONVERTERS[0].template {
        cfg.converter.command_template.as_str()
    } else {
        spec.template
    };
    let cmd = crate::encrypted::expand_template(template, &tool, input);
    let parts = shell_split(&cmd);
    if parts.is_empty() {
        return Err(anyhow::anyhow!("ncm 命令模板为空"));
    }
    let parent = input
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    // 记录转换前目录内文件，用于定位新产出的音频。
    let before: std::collections::HashSet<PathBuf> = std::fs::read_dir(&parent)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).collect())
        .unwrap_or_default();
    let mut command = crate::silent_command(&parts[0]);
    for a in &parts[1..] {
        command.arg(a);
    }
    // 捕获子进程输出：既避免污染宿主终端，也能在失败时把工具的 stderr 带回错误信息。
    // 配合 silent_command 的 CREATE_NO_WINDOW，转换过程中不会反复弹出控制台窗口。
    let output = command
        .output()
        .map_err(|e| anyhow::anyhow!("执行转换工具失败：{e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            anyhow::anyhow!("转换工具返回非零退出码：{}", output.status)
        } else {
            anyhow::anyhow!("转换工具返回非零退出码：{}（{}）", output.status, detail)
        });
    }
    // 找新出现的音频文件（非 input 本身）。
    let after: Vec<PathBuf> = std::fs::read_dir(&parent)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).collect())
        .unwrap_or_default();
    for p in &after {
        if p.as_path() == input {
            continue;
        }
        if is_playable_audio(p) && !before.contains(p) {
            return Ok(p.clone());
        }
    }
    Err(anyhow::anyhow!("转换后未找到产出音频文件"))
}

/// 极简命令行切分：按空白分割，支持双引号包裹的整段（可含空白）。
fn shell_split(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_q = false;
    for c in s.chars() {
        match c {
            '"' => in_q = !in_q,
            c if c.is_whitespace() && !in_q => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod trash_tests {
    use super::*;

    #[test]
    fn excluded_dirs_include_metadata_and_trash() {
        for n in [
            ".mt",
            "trash",
            "pending-duplicates",
            "_ncm_raw",
            "ing",
            "ncm",
        ] {
            assert!(is_excluded_dir(OsStr::new(n)), "{n} 必须跳过扫描");
        }
        for n in ["artist", "范特西", "download", "周杰伦"] {
            assert!(!is_excluded_dir(OsStr::new(n)), "{n} 是普通音乐目录，不能跳过");
        }
    }

    #[test]
    fn lexical_clean_resolves_parent_dirs() {
        assert_eq!(
            lexical_clean(Path::new("D:/lib/artist/../album/a.flac")),
            PathBuf::from("D:/lib/album/a.flac")
        );
        assert_eq!(
            lexical_clean(Path::new("D:/lib/./x//y.flac")),
            PathBuf::from("D:/lib/x/y.flac")
        );
    }

    #[test]
    fn unique_destination_avoids_existing_names() {
        let dir = std::env::temp_dir().join(format!("kqk-trash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("song.flac"), b"x").unwrap();
        std::fs::write(dir.join("song_1.flac"), b"x").unwrap();
        let got = unique_destination(&dir, OsStr::new("song.flac"));
        assert_eq!(got, dir.join("song_2.flac"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
