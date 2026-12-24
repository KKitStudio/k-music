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
    /// EQ 特征身份（artist+name+duration 哈希），彻底删除时防误伤清理。
    pub eq_identity: String,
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
        Option<String>, Option<i64>, String,
    )> = conn
        .query_row(
            "SELECT artist,album,duration_ms,format,sample_rate,bit_depth,bitrate,channels,
                    quality_tier,file_size,created_at,genre,year,source_kind
             FROM download_records WHERE local_id=?1",
            params![local_id],
            |r| Ok((
                r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?,
                r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?,
                r.get(12)?, r.get(13)?,
            )),
        )
        .optional()?;
    let (artist, album, duration_ms, format, sample_rate, bit_depth, bitrate, channels,
         quality_tier, file_size, created_at, genre, year, source_kind) = row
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
        eq_identity,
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
    let _guard = manifest_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut m = read_manifest(cfg);
    let id = next_id(&m);
    let entry = entry_from_row(
        cfg, conn, local_id, id.clone(), REASON_MANUAL, original_abs, stored_name, name,
    )?;
    m.entries.push(entry);
    write_manifest(cfg, &m)?;
    Ok(id)
}

/// 登记一个自动替换的旧版本条目（只可彻底删除，不提供恢复）。
/// 由重复决策「采用新版本 → 旧文件进回收站」调用；只记录展示与 EQ 清理所需的最小信息。
#[allow(clippy::too_many_arguments)]
pub fn register_auto(
    cfg: &Config,
    original_abs: &Path,
    stored_name: String,
    name: String,
    artist: Option<String>,
    duration_ms: Option<i64>,
    source_kind: String,
) -> Result<()> {
    let _guard = manifest_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut m = read_manifest(cfg);
    let eq_identity = eq_features::identity_hash(artist.as_deref().unwrap_or(""), &name, duration_ms);
    let entry = TrashEntry {
        id: next_id(&m),
        reason: REASON_AUTO.to_string(),
        deleted_at: now_ms(),
        original_rel: relative_to_root(cfg, original_abs),
        stored_name,
        name,
        artist,
        album: None,
        duration_ms,
        format: None,
        sample_rate: None,
        bit_depth: None,
        bitrate: None,
        channels: None,
        quality_tier: None,
        file_size: 0,
        created_at: None,
        genre: None,
        year: None,
        source_kind,
        playlist_ids: Vec::new(),
        eq_identity,
    };
    m.entries.push(entry);
    write_manifest(cfg, &m)
}

/// 列出回收站条目（前端表格数据源），按删除时间倒序。
pub fn list(cfg: &Config) -> Vec<TrashEntry> {
    let mut m = read_manifest(cfg);
    m.entries.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
    m.entries
}

/// 回收站条目试听路径：只按 manifest id 查回收站文件，不接受请求方传入任意路径。
pub fn preview_path(cfg: &Config, id: &str) -> Option<PathBuf> {
    let p = trash_dir(cfg).join(list(cfg).into_iter().find(|e| e.id == id)?.stored_name);
    if p.is_file() && crate::is_playable_audio(&p) { Some(p) } else { None }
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
    for entry in m.entries.into_iter() {
        if entry.deleted_at < cutoff {
            let file = trash_dir(cfg).join(&entry.stored_name);
            if file.is_file() && std::fs::remove_file(&file).is_ok() {
                removed += 1;
            }
            maybe_cleanup_eq(cfg, &entry.eq_identity);
        } else {
            keep.push(entry);
        }
    }
    if removed > 0 {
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
    if entry.reason != REASON_MANUAL {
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
    for pid in &entry.playlist_ids {
        if db::playlist_exists(conn, *pid)? {
            db::add_to_playlist(conn, *pid, new_id)?;
        }
    }
    m.entries.remove(pos);
    write_manifest(cfg, &m)?;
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
        register_auto(&cfg, &src, stored.clone(), "SongB".to_string(), Some("Artist".to_string()), Some(200000), "local_scan".to_string()).unwrap();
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
    fn auto_clean_only_removes_entries_older_than_30_days() {
        let (cfg, base) = test_cfg("autoclean");
        let (conn, _id) = insert_track(&cfg, "Old", "local_scan");
        let src = cfg.paths.download_root.join("Old.flac");
        std::fs::write(&src, b"audio").unwrap();
        let stored = "Old.flac".to_string();
        register_auto(&cfg, &src, stored.clone(), "Old".to_string(), Some("Artist".to_string()), Some(200000), "local_scan".to_string()).unwrap();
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
}

