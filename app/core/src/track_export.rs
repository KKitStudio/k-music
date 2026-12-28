// SPDX-License-Identifier: GPL-3.0
//! 批量导出歌曲（音频文件本体）：按 local_id[] 复制音频副本到用户指定目录，不动原曲库。
//!
//! - 固定平铺命名 `<曲名> - <艺人>.<ext>`，复用 `config::target_path("flat", ...)` 与
//!   `library::unique_destination` 的既有口径；
//! - 目标已存在自动 `<stem>_1.<ext>` 避让，绝不覆盖；同名 `.lrc` 随避让后的 stem 复制，
//!   目标歌词已存在则跳过；
//! - 目标目录不得落在曲库根或任一曲源目录内（含其父目录），避免副本被扫描入库或污染上游目录；
//! - unavailable / 源文件缺失 / 单条复制失败均逐条报告，不中断整批；
//! - 进度复用全局 `import_progress`（与重复决策、曲库重组同通道）。

use crate::config::Config;
use crate::db::TrackView;
use crate::progress::{EntryStatus, ImportAction, ProgressTracker};
use crate::Result;
use rusqlite::Connection;
use serde::Serialize;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::Path;

/// 单次最多导出的曲目数（防误传全库超大批次）。
pub const MAX_EXPORT_TRACKS: usize = 5000;

#[derive(Debug, Clone, Serialize)]
pub struct ExportReport {
    pub dir: String,
    pub requested: usize,
    pub exported: usize,
    pub skipped: usize,
    pub failed: usize,
    /// 实际落盘的音频文件路径（含避让后的文件名）。
    pub files: Vec<String>,
    /// 逐条说明：重名避让 / 不可访问 / 源文件缺失 / 歌词跳过 / 复制失败。
    pub notes: Vec<String>,
}

/// 路径规范化比较键（Windows 大小写不敏感、统一 `/`、去尾斜杠、折解 `.` / `..`）。
fn path_key(p: &Path) -> String {
    let raw = p.to_string_lossy().replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for seg in raw.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            if matches!(parts.last(), Some(x) if *x != "..") {
                parts.pop();
            } else {
                parts.push("..");
            }
        } else {
            parts.push(seg);
        }
    }
    parts.join("/").to_ascii_lowercase()
}

/// 两个路径是否「同一目录或互为父子」（包含关系双向判定）。
fn overlaps(a: &str, b: &str) -> bool {
    let (a, b) = (path_key(Path::new(a)), path_key(Path::new(b)));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    a == b || a.starts_with(&format!("{b}/")) || b.starts_with(&format!("{a}/"))
}

/// 目标目录护栏：不得是曲库根或任一曲源目录（含其子目录或父目录）。
pub fn validate_export_dir(dir: &Path, cfg: &Config) -> Result<()> {
    let raw = dir.to_string_lossy();
    if raw.trim().is_empty() {
        anyhow::bail!("导出目录不能为空");
    }
    let root = cfg.paths.download_root.to_string_lossy().to_string();
    if overlaps(&raw, &root) {
        anyhow::bail!("不能导出到曲库目录或其父目录，请选择曲库以外的文件夹");
    }
    for s in &cfg.sources {
        if !s.path.trim().is_empty() && overlaps(&raw, &s.path) {
            anyhow::bail!("不能导出到曲源目录或其父目录，请选择曲源以外的文件夹");
        }
    }
    Ok(())
}

/// 平铺目标文件名：`<曲名> - <艺人>.<ext>`，与 `config::target_path("flat", ...)` 同口径。
pub fn flat_export_name(track: &TrackView) -> String {
    let artist = track.artist.as_deref().unwrap_or("");
    let rel = crate::config::target_path("flat", artist, "", &track.name);
    let mut stem = rel.to_string_lossy().to_string();
    if stem.trim().is_empty() {
        stem = "未命名".to_string();
    }
    let ext = Path::new(&track.file_path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .or_else(|| track.format.as_ref().map(|s| s.to_ascii_lowercase()))
        .unwrap_or_else(|| "mp3".to_string());
    format!("{stem}.{ext}")
}

fn file_name_of(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().to_string()
}

/// 按 local_id[] 全量复制歌曲（不受播放队列截断上限影响），返回逐条报告。
pub fn export_tracks(
    conn: &Connection,
    cfg: &Config,
    dir: &Path,
    local_ids: &[i64],
    tracker: Option<&ProgressTracker>,
) -> Result<ExportReport> {
    validate_export_dir(dir, cfg)?;
    std::fs::create_dir_all(dir)?;
    let mut seen = HashSet::new();
    let ids: Vec<i64> = local_ids
        .iter()
        .copied()
        .filter(|id| *id > 0 && seen.insert(*id))
        .collect();
    if ids.is_empty() {
        anyhow::bail!("没有可导出的歌曲");
    }
    if ids.len() > MAX_EXPORT_TRACKS {
        anyhow::bail!("单次最多导出 {MAX_EXPORT_TRACKS} 首歌曲");
    }
    let mut rep = ExportReport {
        dir: dir.to_string_lossy().to_string(),
        requested: local_ids.len(),
        exported: 0,
        skipped: 0,
        failed: 0,
        files: Vec::new(),
        notes: Vec::new(),
    };
    if let Some(t) = tracker {
        t.set_total(ids.len() as u32);
    }
    for id in ids {
        if let Some(t) = tracker {
            if t.is_cancelled() {
                break;
            }
        }
        let Some(track) = crate::db::get_track_by_local_id(conn, id)? else {
            rep.skipped += 1;
            rep.notes.push(format!("local_id={id} 曲目记录不存在，已跳过"));
            if let Some(t) = tracker {
                t.end_file(EntryStatus::Skipped);
            }
            continue;
        };
        let title = track.name.clone();
        if let Some(t) = tracker {
            t.begin_file(&title);
            t.set_action(ImportAction::Copy);
        }
        if track.unavailable {
            rep.skipped += 1;
            rep.notes.push(format!("「{title}」文件不可访问，已跳过"));
            if let Some(t) = tracker {
                t.log(ImportAction::Copy, &title, EntryStatus::Skipped, "文件不可访问");
                t.end_file(EntryStatus::Skipped);
            }
            continue;
        }
        let src = Path::new(&track.file_path);
        if !src.is_file() {
            rep.skipped += 1;
            rep.notes.push(format!("「{title}」源文件不存在，已跳过"));
            if let Some(t) = tracker {
                t.log(ImportAction::Copy, &title, EntryStatus::Skipped, "源文件不存在");
                t.end_file(EntryStatus::Skipped);
            }
            continue;
        }
        let fname = flat_export_name(&track);
        let dst = crate::library::unique_destination(dir, OsStr::new(&fname));
        if dst != dir.join(&fname) {
            rep.notes.push(format!(
                "「{title}」重名避让：{fname} → {}",
                file_name_of(&dst)
            ));
        }
        match std::fs::copy(src, &dst) {
            Ok(_) => {
                rep.exported += 1;
                rep.files.push(dst.to_string_lossy().to_string());
                // 同名 .lrc 跟随避让后的 stem；目标已存在不覆盖。
                let src_lrc = src.with_extension("lrc");
                if src_lrc.is_file() {
                    let dst_lrc = dst.with_extension("lrc");
                    if !dst_lrc.exists() {
                        if let Err(e) = std::fs::copy(&src_lrc, &dst_lrc) {
                            rep.notes.push(format!("「{title}」歌词复制失败：{e}"));
                        }
                    } else {
                        rep.notes.push(format!(
                            "「{title}」同名歌词已存在，跳过：{}",
                            file_name_of(&dst_lrc)
                        ));
                    }
                }
                if let Some(t) = tracker {
                    t.log(ImportAction::Copy, &title, EntryStatus::Imported, "");
                    t.end_file(EntryStatus::Imported);
                }
            }
            Err(e) => {
                rep.failed += 1;
                rep.notes.push(format!("「{title}」复制失败：{e}"));
                if let Some(t) = tracker {
                    t.log(ImportAction::Copy, &title, EntryStatus::Failed, &e.to_string());
                    t.end_file(EntryStatus::Failed);
                }
            }
        }
    }
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SourceEntry;
    use std::path::PathBuf;

    fn cfg_with(root: &str, sources: &[&str]) -> Config {
        let mut c = crate::config::default_config();
        c.paths.download_root = PathBuf::from(root);
        c.sources = sources
            .iter()
            .map(|p| SourceEntry {
                id: "s".into(),
                name: "曲源".into(),
                path: (*p).into(),
                protected_source: false,
                mode: "copy".into(),
                enabled: true,
                watch: false,
            })
            .collect();
        c
    }

    #[test]
    fn export_dir_rejects_library_and_sources_and_parents() {
        let cfg = cfg_with("D:/Lib/Music", &["E:/Netease/Cloud"]);
        assert!(validate_export_dir(Path::new("D:/Lib/Music"), &cfg).is_err());
        assert!(validate_export_dir(Path::new("D:/Lib/Music/Artist"), &cfg).is_err());
        assert!(validate_export_dir(Path::new("D:/Lib"), &cfg).is_err());
        assert!(validate_export_dir(Path::new("E:/Netease/Cloud"), &cfg).is_err());
        assert!(validate_export_dir(Path::new("E:/Netease/Cloud/Sub"), &cfg).is_err());
        assert!(validate_export_dir(Path::new("E:/Netease"), &cfg).is_err());
        assert!(validate_export_dir(Path::new("D:/Export"), &cfg).is_ok());
        assert!(validate_export_dir(Path::new("d:\\export\\out"), &cfg).is_ok());
    }

    #[test]
    fn flat_name_uses_title_artist_and_safe_chars() {
        let t = TrackView {
            local_id: 1,
            song_id: None,
            name: "A/Tribute:?".into(),
            artist: Some("周杰伦".into()),
            album: None,
            format: Some("flac".into()),
            sample_rate: None,
            bit_depth: None,
            bitrate: None,
            channels: None,
            duration_ms: None,
            quality_tier: None,
            file_size: 0,
            file_path: "D:/Lib/Music/x.flac".into(),
            imported_at: None,
            created_at: None,
            favorite: false,
            genre: None,
            year: None,
            has_lyrics: false,
            unavailable: false,
        };
        assert_eq!(flat_export_name(&t), "A_Tribute__ - 周杰伦.flac");
    }
}
