// SPDX-License-Identifier: GPL-3.0
//! v1.8.5：FFmpeg 转码插件（外置可执行文件）。
//!
//! - 只记录用户所选 ffmpeg 可执行文件路径，**不复制、不解压、不随包分发**；
//!   自动探测顺序：已记录路径 → `<exe目录>/plugin/` → `<exe目录>/` → 系统 `PATH`；
//! - `probe` 读取版本与可用编码器集合（按「路径 + mtime」缓存，插件页刷新时最多各起 1 次进程）；
//! - `build_encode_args` 为纯函数（便于单测）；编码通过 `silent_command` + 参数数组调用，不弹控制台；
//! - 编码后标签/封面/歌词：除 WMA 外统一复用 `transcode::write_output_tags`（lofty）；
//!   WMA 由 ffmpeg `-metadata` 写入文本标签与歌词（lofty 不支持 ASF/WMA）；
//! - MP3 多声道混缩立体声（`-ac 2`），采样率由 ffmpeg 自动重采样到合法档。

use crate::db::TrackView;
use crate::transcode::{self, TranscodeReq, TranscodeTarget};
use crate::Result;
use anyhow::{anyhow, bail};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// 平台可执行文件名候选。
#[cfg(windows)]
pub const FFMPEG_NAMES: &[&str] = &["ffmpeg.exe"];
#[cfg(not(windows))]
pub const FFMPEG_NAMES: &[&str] = &["ffmpeg"];

/// FFmpeg 探测结果（版本 + 编码器集合）。
#[derive(Debug, Clone, Default)]
pub struct FfmpegInfo {
    pub version: String,
    pub encoders: HashSet<String>,
}

impl FfmpegInfo {
    pub fn has_encoder(&self, name: &str) -> bool {
        self.encoders.contains(name)
    }

    /// 目标格式缺失的编码器清单（空 = 齐全）。
    pub fn missing_for(&self, target: TranscodeTarget) -> Vec<&'static str> {
        required_encoders(target)
            .iter()
            .copied()
            .filter(|e| !self.has_encoder(e))
            .collect()
    }
}

/// 已就绪的 FFmpeg 工具（路径 + 探测信息）。
#[derive(Debug, Clone)]
pub struct FfmpegTool {
    pub path: PathBuf,
    pub info: FfmpegInfo,
}

/// 各目标格式所需编码器（任一缺失即预检拒绝 encoder_missing）。
pub fn required_encoders(target: TranscodeTarget) -> &'static [&'static str] {
    match target {
        TranscodeTarget::Mp3 => &["libmp3lame"],
        TranscodeTarget::Flac => &["flac"],
        TranscodeTarget::Wav => &["pcm_s16le", "pcm_s24le"],
        TranscodeTarget::M4a => &["aac"],
        TranscodeTarget::Opus => &["libopus"],
        TranscodeTarget::Alac => &["alac"],
        TranscodeTarget::Wma => &["wmav2"],
        TranscodeTarget::Aiff => &["pcm_s16be", "pcm_s24be"],
    }
}

/// 解析 `ffmpeg -version` 首行版本号（如 `7.1-full`）；失败返回空串。
pub fn parse_version(stdout: &str) -> String {
    let first = stdout.lines().next().unwrap_or("");
    let mut parts = first.split_whitespace();
    while let Some(tok) = parts.next() {
        if tok == "version" {
            return parts.next().unwrap_or("").trim().to_string();
        }
    }
    String::new()
}

/// 解析 `ffmpeg -encoders` 输出中的音频编码器名集合。
pub fn parse_encoders(stdout: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for line in stdout.lines() {
        let mut parts = line.split_whitespace();
        let Some(flags) = parts.next() else { continue };
        if flags.len() != 6 {
            continue;
        }
        if !flags.chars().all(|c| matches!(c, 'V' | 'A' | 'S' | 'X' | 'B' | 'D' | 'F' | '.')) {
            continue;
        }
        if !flags.contains('A') {
            continue;
        }
        if let Some(name) = parts.next() {
            out.insert(name.to_string());
        }
    }
    out
}

/// 探测 ffmpeg 路径：已记录路径 → plugin 目录 → exe 同目录 → PATH。
pub fn detect_ffmpeg(configured: &Path) -> Option<PathBuf> {
    if crate::is_executable_file(configured) {
        return Some(configured.to_path_buf());
    }
    let mut dirs = vec![crate::config::plugin_dir(), crate::config::app_dir()];
    if let Some(path) = std::env::var_os("PATH") {
        for d in std::env::split_paths(&path) {
            if !d.as_os_str().is_empty() {
                dirs.push(d);
            }
        }
    }
    for dir in dirs {
        for name in FFMPEG_NAMES {
            let p = dir.join(name);
            if crate::is_executable_file(&p) {
                return Some(p);
            }
        }
    }
    None
}

static PROBE_CACHE: OnceLock<Mutex<HashMap<PathBuf, (u128, FfmpegInfo)>>> = OnceLock::new();

fn mtime_key(p: &Path) -> u128 {
    std::fs::metadata(p)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// 探测 ffmpeg 版本与编码器集合；结果按「路径 + mtime」缓存。
pub fn probe_ffmpeg(path: &Path) -> Option<FfmpegInfo> {
    if !crate::is_executable_file(path) {
        return None;
    }
    let key = mtime_key(path);
    if let Some(cache) = PROBE_CACHE.get() {
        if let Ok(guard) = cache.lock() {
            if let Some((k, info)) = guard.get(path) {
                if *k == key {
                    return Some(info.clone());
                }
            }
        }
    }
    let program = path.to_string_lossy().to_string();
    let ver_out = crate::silent_command(&program)
        .args(["-hide_banner", "-version"])
        .output()
        .ok()?;
    if !ver_out.status.success() {
        return None;
    }
    let version = parse_version(&String::from_utf8_lossy(&ver_out.stdout));
    let enc_out = crate::silent_command(&program)
        .args(["-hide_banner", "-encoders"])
        .output()
        .ok()?;
    let encoders = parse_encoders(&String::from_utf8_lossy(&enc_out.stdout));
    let info = FfmpegInfo { version, encoders };
    if let Some(cache) = PROBE_CACHE.get() {
        if let Ok(mut guard) = cache.lock() {
            guard.insert(path.to_path_buf(), (key, info.clone()));
        }
    }
    Some(info)
}

/// 由配置构造就绪的 FFmpeg 工具（`None` = 未配置/已停用/不可执行/探测失败）。
pub fn resolve_tool(cfg_tool: &Path, enabled: bool) -> Option<FfmpegTool> {
    if !enabled {
        return None;
    }
    let path = detect_ffmpeg(cfg_tool)?;
    let info = probe_ffmpeg(&path)?;
    Some(FfmpegTool { path, info })
}

/// 构造 ffmpeg 编码参数（纯函数）。
pub fn build_encode_args(
    src: &Path,
    dst: &Path,
    req: &TranscodeReq,
    track: &TrackView,
    bits: u16,
    lyrics: Option<&str>,
) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-i".into(),
        src.to_string_lossy().into_owned(),
        "-map".into(),
        "0:a:0".into(),
    ];
    match req.target {
        TranscodeTarget::Mp3 => {
            a.extend(["-c:a".into(), "libmp3lame".into(), "-b:a".into(), format!("{}k", req.bitrate_kbps)]);
            if track.channels.unwrap_or(0) > 2 {
                a.extend(["-ac".into(), "2".into()]);
            }
        }
        TranscodeTarget::M4a => {
            a.extend(["-c:a".into(), "aac".into(), "-b:a".into(), format!("{}k", req.bitrate_kbps)]);
        }
        TranscodeTarget::Opus => {
            a.extend(["-c:a".into(), "libopus".into(), "-b:a".into(), format!("{}k", req.bitrate_kbps)]);
        }
        TranscodeTarget::Wma => {
            a.extend(["-c:a".into(), "wmav2".into(), "-b:a".into(), format!("{}k", req.bitrate_kbps)]);
        }
        TranscodeTarget::Flac => {
            a.extend(["-c:a".into(), "flac".into()]);
        }
        TranscodeTarget::Alac => {
            a.extend(["-c:a".into(), "alac".into()]);
        }
        TranscodeTarget::Wav => {
            let codec = if bits >= 24 { "pcm_s24le" } else { "pcm_s16le" };
            a.extend(["-c:a".into(), codec.into()]);
        }
        TranscodeTarget::Aiff => {
            let codec = if bits >= 24 { "pcm_s24be" } else { "pcm_s16be" };
            a.extend(["-c:a".into(), codec.into()]);
        }
    }
    // WMA：lofty 不支持 ASF 标签，文本标签与歌词改由 ffmpeg -metadata 写入。
    if req.target == TranscodeTarget::Wma {
        let mut push = |k: &str, v: &str| {
            if !v.trim().is_empty() {
                a.push("-metadata".into());
                a.push(format!("{k}={}", v.trim()));
            }
        };
        push("title", &track.name);
        if let Some(v) = track.artist.as_deref() { push("artist", v); }
        if let Some(v) = track.album.as_deref() { push("album", v); }
        if let Some(v) = track.genre.as_deref() { push("genre", v); }
        if let Some(y) = track.year {
            if y > 0 && y <= 9999 { push("date", &y.to_string()); }
        }
        if let Some(v) = lyrics { push("lyrics", v); }
    }
    a.push(dst.to_string_lossy().into_owned());
    a
}

/// 用 FFmpeg 转码单曲到 `dst`（音频编码 → 标签/封面/歌词）。
/// 返回 `Ok(Some(note))` 表示音频成功但有非致命备注。
pub fn transcode_file(
    tool: &FfmpegTool,
    src: &Path,
    dst: &Path,
    req: &TranscodeReq,
    track: &TrackView,
) -> Result<Option<String>> {
    req.validate()?;
    let missing = tool.info.missing_for(req.target);
    if !missing.is_empty() {
        bail!("FFmpeg 缺少编码器：{}", missing.join("、"));
    }
    let lyrics = crate::lyrics::get_lyrics(src).map(|l| l.text);
    let bits = transcode::output_bits(req.target, track);
    let args = build_encode_args(src, dst, req, track, bits, lyrics.as_deref());
    let output = crate::silent_command(&tool.path.to_string_lossy())
        .args(&args)
        .output()
        .map_err(|e| anyhow!("启动 FFmpeg 失败：{e}"))?;
    if !output.status.success() {
        let _ = std::fs::remove_file(dst);
        let err = String::from_utf8_lossy(&output.stderr);
        let tail: Vec<&str> = err.lines().rev().take(2).collect();
        let msg = tail.into_iter().rev().collect::<Vec<_>>().join("；");
        bail!("FFmpeg 转码失败：{}", if msg.trim().is_empty() { "未知错误".to_string() } else { msg });
    }
    if req.target == TranscodeTarget::Wma {
        return Ok(None);
    }
    match std::panic::catch_unwind(|| {
        transcode::write_output_tags(dst, req.target, track, req.keep_cover, src, lyrics.as_deref())
    }) {
        Ok(Ok(note)) => Ok(note),
        Ok(Err(e)) => Ok(Some(format!("标签写入失败：{e}"))),
        Err(_) => Ok(Some("标签写入异常，已跳过标签".to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(fmt: &str) -> TrackView {
        TrackView {
            local_id: 1,
            song_id: None,
            name: "测试曲".into(),
            artist: Some("艺人".into()),
            album: Some("专辑".into()),
            format: Some(fmt.into()),
            sample_rate: Some(44100),
            bit_depth: Some(16),
            bitrate: Some(320),
            channels: Some(6),
            duration_ms: Some(180000),
            quality_tier: None,
            file_size: 0,
            file_path: "D:/lib/a.mp3".into(),
            imported_at: None,
            created_at: None,
            favorite: false,
            genre: None,
            year: Some(2020),
            has_lyrics: false,
            unavailable: false,
        }
    }

    fn req(target: TranscodeTarget, br: u32) -> TranscodeReq {
        TranscodeReq { target, bitrate_kbps: br, keep_cover: true, copy_low_bitrate_mp3: true }
    }

    #[test]
    fn version_and_encoders_are_parsed() {
        assert_eq!(parse_version("ffmpeg version 7.1-full-abc Copyright (c) 2000-2024"), "7.1-full-abc");
        assert_eq!(parse_version("ffmpeg version n7.0.2"), "n7.0.2");
        assert_eq!(parse_version("garbage"), "");
        let enc = "\
Encoders:
 V..... = Video
 ------
 A....D aac                  AAC (Advanced Audio Coding)
 A....D libmp3lame          libmp3lame MP3 (MPEG audio layer 3)
 A....D libopus             libopus Opus
 A....D wmav2               Windows Media Audio 2
 A....D alac                 ALAC (Apple Lossless Audio Codec)
 A....D flac                 FLAC (Free Lossless Audio Codec)
 A....D pcm_s16le            PCM signed 16-bit little-endian
";
        let set = parse_encoders(enc);
        assert!(set.contains("libmp3lame"));
        assert!(set.contains("flac"));
        assert!(set.contains("pcm_s16le"));
        assert!(set.contains("aac"));
        assert!(!set.contains("V....."));
    }

    #[test]
    fn required_encoders_cover_all_targets() {
        for t in [
            TranscodeTarget::Mp3, TranscodeTarget::Flac, TranscodeTarget::Wav, TranscodeTarget::M4a,
            TranscodeTarget::Opus, TranscodeTarget::Alac, TranscodeTarget::Wma, TranscodeTarget::Aiff,
        ] {
            assert!(!required_encoders(t).is_empty(), "{t:?}");
        }
    }

    #[test]
    fn encode_args_cover_codecs_bitrates_and_downmix() {
        let src = Path::new("D:/lib/src.mp3");
        let dst = Path::new("D:/out/dst.ext");
        let t = track("mp3");
        let a = build_encode_args(src, dst, &req(TranscodeTarget::Mp3, 192), &t, 0, None);
        let s = a.join(" ");
        assert!(s.contains("-c:a libmp3lame -b:a 192k"), "{s}");
        assert!(s.contains("-ac 2"), "多声道 MP3 应混缩立体声：{s}");
        assert!(s.starts_with("-y -hide_banner"), "{s}");
        assert!(s.contains("-map 0:a:0"), "{s}");

        let a = build_encode_args(src, dst, &req(TranscodeTarget::M4a, 256), &t, 0, None);
        assert!(a.join(" ").contains("-c:a aac -b:a 256k"));
        let a = build_encode_args(src, dst, &req(TranscodeTarget::Opus, 96), &t, 0, None);
        assert!(a.join(" ").contains("-c:a libopus -b:a 96k"));
        let a = build_encode_args(src, dst, &req(TranscodeTarget::Alac, 192), &t, 0, None);
        assert!(a.join(" ").contains("-c:a alac"));
        let a = build_encode_args(src, dst, &req(TranscodeTarget::Aiff, 192), &t, 24, None);
        assert!(a.join(" ").contains("-c:a pcm_s24be"));
        let a = build_encode_args(src, dst, &req(TranscodeTarget::Wav, 192), &t, 16, Some("歌词文本"));
        let s = a.join(" ");
        assert!(s.contains("-c:a pcm_s16le"));
        assert!(!s.contains("-metadata title"), "非 WMA 由 lofty 写标签：{s}");
        let a = build_encode_args(src, dst, &req(TranscodeTarget::Wma, 128), &t, 0, Some("歌词文本"));
        let s = a.join(" ");
        assert!(s.contains("-c:a wmav2 -b:a 128k"), "{s}");
        assert!(s.contains("-metadata title=测试曲"), "{s}");
        assert!(s.contains("-metadata lyrics=歌词文本"), "{s}");
    }
}
