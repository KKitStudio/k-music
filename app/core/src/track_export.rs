// SPDX-License-Identifier: GPL-3.0
//! 批量导出歌曲（音频文件本体）：按 local_id[] 复制音频副本到用户指定目录，不动原曲库。
//! v1.8.0：支持可选转码导出（内置 MP3/FLAC/WAV 编码器，见 `transcode`），缺省仍为纯复制。
//!
//! - 固定平铺命名 `<曲名> - <艺人>.<ext>`，复用 `config::target_path("flat", ...)` 与
//!   `library::unique_destination` 的既有口径；
//! - v1.8.5：目标同名文件已存在时整首自动跳过（不复制不转码、不写歌词）；
//!   同名 `.lrc` 随目标 stem 复制，目标歌词已存在则跳过；
//! - 目标目录不得落在曲库根或任一曲源目录内（含其父目录），避免副本被扫描入库或污染上游目录；
//! - unavailable / 源文件缺失 / 单条复制失败均逐条报告，不中断整批；
//! - 进度复用全局 `import_progress`（与重复决策、曲库重组同通道）。

use crate::config::Config;
use crate::db::TrackView;
use crate::progress::{EntryStatus, ImportAction, ProgressTracker};
use crate::ffmpeg::FfmpegTool;
use crate::transcode::{self, ExportAction, TranscodeReq};
use crate::Result;
use rusqlite::Connection;
use serde::Serialize;
use std::collections::HashSet;
use std::path::Path;

/// 单次最多导出的曲目数（防误传全库超大批次）。
pub const MAX_EXPORT_TRACKS: usize = 5000;

#[derive(Debug, Clone, Serialize)]
pub struct ExportReport {
    pub dir: String,
    pub requested: usize,
    pub exported: usize,
    /// v1.8.0：其中经转码输出的数量（其余为直接复制）。
    pub transcoded: usize,
    pub skipped: usize,
    pub failed: usize,
    /// 实际落盘的音频文件路径。
    pub files: Vec<String>,
    /// 逐条说明：目标同名已跳过 / 不可访问 / 源文件缺失 / 歌词跳过 / 复制失败。
    pub notes: Vec<String>,
    /// v1.8.5：逐曲结果（前端按 id 回填到导出窗口列表行尾说明列）。
    /// kind：`copy_ok` / `transcode_ok` / `skipped` / `failed`；message 为跳过或失败原因。
    pub results: Vec<ExportItemResult>,
    /// v1.8.5：实际使用的转码引擎（`builtin` / `ffmpeg`），未转码时为空。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub engine: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportItemResult {
    pub id: i64,
    pub kind: String,
    pub message: String,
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

/// 平铺目标文件名（指定扩展名）：`<曲名> - <艺人>.<ext>`，与 `config::target_path("flat", ...)` 同口径。
pub fn flat_export_name_with_ext(track: &TrackView, ext: &str) -> String {
    let artist = track.artist.as_deref().unwrap_or("");
    let rel = crate::config::target_path("flat", artist, "", &track.name);
    let mut stem = rel.to_string_lossy().to_string();
    if stem.trim().is_empty() {
        stem = "未命名".to_string();
    }
    format!("{stem}.{ext}")
}

/// 平铺目标文件名：`<曲名> - <艺人>.<ext>`，与 `config::target_path("flat", ...)` 同口径。
pub fn flat_export_name(track: &TrackView) -> String {
    let ext = Path::new(&track.file_path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .or_else(|| track.format.as_ref().map(|s| s.to_ascii_lowercase()))
        .unwrap_or_else(|| "mp3".to_string());
    flat_export_name_with_ext(track, &ext)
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
    export_tracks_with(conn, cfg, dir, local_ids, tracker, None, None)
}

fn copy_sidecar_lrc(src: &Path, dst: &Path, title: &str, rep: &mut ExportReport) {
    let src_lrc = src.with_extension("lrc");
    if !src_lrc.is_file() {
        return;
    }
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

/// v1.8.0 b 级：带可选转码的批量导出。`transcode = None` 时与旧纯复制路径完全一致。
/// v1.8.5：`engine = Some` 时转码走 FFmpeg 插件（规则见 `transcode::decide_ffmpeg`）。
pub fn export_tracks_with(
    conn: &Connection,
    cfg: &Config,
    dir: &Path,
    local_ids: &[i64],
    tracker: Option<&ProgressTracker>,
    transcode: Option<&TranscodeReq>,
    engine: Option<&FfmpegTool>,
) -> Result<ExportReport> {
    if let Some(req) = transcode {
        req.validate()?;
        if engine.is_none() && !req.target.builtin_supported() {
            anyhow::bail!("该导出格式需要 FFmpeg 转码插件，请在设置 → 插件中配置 FFmpeg");
        }
    }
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
        transcoded: 0,
        skipped: 0,
        failed: 0,
        files: Vec::new(),
        notes: Vec::new(),
        results: Vec::new(),
        engine: if transcode.is_some() { if engine.is_some() { "ffmpeg".into() } else { "builtin".into() } } else { String::new() },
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
        // v1.8.12：先按 local_id 标记当前行（缺记录也能标到行），取到标题后再补文件名。
        if let Some(t) = tracker {
            t.begin_export_file(id, "");
        }
        let Some(track) = crate::db::get_track_by_local_id(conn, id)? else {
            rep.skipped += 1;
            rep.notes.push(format!("local_id={id} 曲目记录不存在，已跳过"));
            rep.results.push(ExportItemResult { id, kind: "skipped".into(), message: "曲目记录不存在".into() });
            if let Some(t) = tracker {
                t.log_track(id, ImportAction::Skip, &format!("local_id={id}"), EntryStatus::Skipped, "曲目记录不存在");
                t.end_file(EntryStatus::Skipped);
            }
            continue;
        };
        let title = track.name.clone();
        if let Some(t) = tracker {
            t.begin_export_file(id, &title);
            t.set_action(ImportAction::Copy);
        }
        if track.unavailable {
            rep.skipped += 1;
            rep.notes.push(format!("「{title}」文件不可访问，已跳过"));
            rep.results.push(ExportItemResult { id, kind: "skipped".into(), message: "文件不可访问".into() });
            if let Some(t) = tracker {
                t.log_track(id, ImportAction::Copy, &title, EntryStatus::Skipped, "文件不可访问");
                t.end_file(EntryStatus::Skipped);
            }
            continue;
        }
        let src = Path::new(&track.file_path);
        if !src.is_file() {
            rep.skipped += 1;
            rep.notes.push(format!("「{title}」源文件不存在，已跳过"));
            rep.results.push(ExportItemResult { id, kind: "skipped".into(), message: "源文件不存在".into() });
            if let Some(t) = tracker {
                t.log_track(id, ImportAction::Copy, &title, EntryStatus::Skipped, "源文件不存在");
                t.end_file(EntryStatus::Skipped);
            }
            continue;
        }
        let (action, _code, reason) = match (transcode, engine) {
            (Some(req), Some(tool)) => transcode::decide_ffmpeg(&track, req, Some(&tool.info)),
            (Some(req), None) => transcode::decide(&track, req),
            (None, _) => (ExportAction::Copy, None, String::new()),
        };
        if action == ExportAction::Reject {
            rep.skipped += 1;
            rep.notes.push(format!("「{title}」{reason}"));
            rep.results.push(ExportItemResult { id, kind: "skipped".into(), message: reason.clone() });
            if let Some(t) = tracker {
                t.log_track(id, ImportAction::Transcode, &title, EntryStatus::Skipped, &reason);
                t.end_file(EntryStatus::Skipped);
            }
            continue;
        }
        if action == ExportAction::Transcode {
            let req = transcode.expect("transcode req present when action is Transcode");
            if let Some(t) = tracker {
                t.set_action(ImportAction::Transcode);
            }
            let fname = flat_export_name_with_ext(&track, req.target.ext());
            let dst = dir.join(&fname);
            // v1.8.5：目标同名文件已存在 → 整首跳过（不复制不转码、不写歌词）。
            if dst.exists() {
                rep.skipped += 1;
                rep.notes.push(format!("「{title}」目标同名已跳过：{fname}"));
                rep.results.push(ExportItemResult { id, kind: "skipped".into(), message: "目标同名已跳过".into() });
                if let Some(t) = tracker {
                    t.log_track(id, ImportAction::Transcode, &title, EntryStatus::Skipped, "目标同名已跳过");
                    t.end_file(EntryStatus::Skipped);
                }
                continue;
            }
            let encoded = match engine {
                Some(tool) => crate::ffmpeg::transcode_file(tool, src, &dst, req, &track),
                None => transcode::transcode_file(src, &dst, req, &track),
            };
            match encoded {
                Ok(note) => {
                    rep.exported += 1;
                    rep.transcoded += 1;
                    rep.files.push(dst.to_string_lossy().to_string());
                    rep.results.push(ExportItemResult { id, kind: "transcode_ok".into(), message: String::new() });
                    if let Some(n) = note {
                        rep.notes.push(format!("「{title}」{n}"));
                    }
                    copy_sidecar_lrc(src, &dst, &title, &mut rep);
                    if let Some(t) = tracker {
                        t.log_track(id, ImportAction::Transcode, &title, EntryStatus::Imported, "");
                        t.end_file(EntryStatus::Imported);
                    }
                }
                Err(e) => {
                    // 失败时清理半成品，避免留下损坏文件。
                    let _ = std::fs::remove_file(&dst);
                    rep.failed += 1;
                    let msg = format!("转码失败：{e}");
                    rep.notes.push(format!("「{title}」{msg}"));
                    rep.results.push(ExportItemResult { id, kind: "failed".into(), message: msg });
                    if let Some(t) = tracker {
                        t.log_track(id, ImportAction::Transcode, &title, EntryStatus::Failed, &e.to_string());
                        t.end_file(EntryStatus::Failed);
                    }
                }
            }
            continue;
        }
        // 直接复制（含同格式不降码率 / 低码率放行）
        let fname = flat_export_name(&track);
        let dst = dir.join(&fname);
        // v1.8.5：目标同名文件已存在 → 整首跳过（不复制不转码、不写歌词）。
        if dst.exists() {
            rep.skipped += 1;
            rep.notes.push(format!("「{title}」目标同名已跳过：{fname}"));
            rep.results.push(ExportItemResult { id, kind: "skipped".into(), message: "目标同名已跳过".into() });
            if let Some(t) = tracker {
                t.log_track(id, ImportAction::Copy, &title, EntryStatus::Skipped, "目标同名已跳过");
                t.end_file(EntryStatus::Skipped);
            }
            continue;
        }
        match std::fs::copy(src, &dst) {
            Ok(_) => {
                rep.exported += 1;
                rep.files.push(dst.to_string_lossy().to_string());
                rep.results.push(ExportItemResult { id, kind: "copy_ok".into(), message: String::new() });
                copy_sidecar_lrc(src, &dst, &title, &mut rep);
                if let Some(t) = tracker {
                    t.log_track(id, ImportAction::Copy, &title, EntryStatus::Imported, "");
                    t.end_file(EntryStatus::Imported);
                }
            }
            Err(e) => {
                rep.failed += 1;
                let msg = format!("复制失败：{e}");
                rep.notes.push(format!("「{title}」{msg}"));
                rep.results.push(ExportItemResult { id, kind: "failed".into(), message: msg });
                if let Some(t) = tracker {
                    t.log_track(id, ImportAction::Copy, &title, EntryStatus::Failed, &e.to_string());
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

    #[test]
    fn export_skips_existing_target_and_reports_per_item_results() {
        let root = std::env::temp_dir().join(format!("mt-export-skip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let lib = root.join("lib");
        let out = root.join("out");
        std::fs::create_dir_all(&lib).unwrap();
        let mut cfg = cfg_with(&lib.to_string_lossy(), &[]);
        cfg.paths.app_data = lib.join(".mt");
        cfg.paths.convert_dir = lib.join(".mt").join("convert");
        cfg.ensure_dirs().unwrap();
        let src = lib.join("song.mp3");
        std::fs::write(&src, b"fake-mp3-bytes").unwrap();
        let conn = crate::db::open(&cfg).unwrap();
        conn.execute(
            "INSERT INTO download_records(source_kind,status,file_path,name,artist,format,file_size,file_mtime,genre,created_at)
             VALUES('local_scan','downloaded',?1,'歌曲','歌手','mp3',14,1,'',1)",
            rusqlite::params![src.to_string_lossy()],
        )
        .unwrap();
        let id: i64 = conn.query_row("SELECT local_id FROM download_records LIMIT 1", [], |r| r.get(0)).unwrap();

        let rep = export_tracks(&conn, &cfg, &out, &[id], None).unwrap();
        assert_eq!(rep.exported, 1);
        assert_eq!(rep.skipped, 0);
        assert_eq!(rep.results.len(), 1);
        assert_eq!(rep.results[0].kind, "copy_ok");
        assert_eq!(rep.files.len(), 1);
        assert!(Path::new(&rep.files[0]).is_file());

        // 第二次同名导出：整首跳过、不生成 _1 避让副本
        let rep2 = export_tracks(&conn, &cfg, &out, &[id], None).unwrap();
        assert_eq!(rep2.exported, 0);
        assert_eq!(rep2.skipped, 1);
        assert_eq!(rep2.results.len(), 1);
        assert_eq!(rep2.results[0].kind, "skipped");
        assert_eq!(rep2.results[0].message, "目标同名已跳过");
        let names: Vec<String> = std::fs::read_dir(&out).unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(names.len(), 1, "不应生成 _1 避让文件：{names:?}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
