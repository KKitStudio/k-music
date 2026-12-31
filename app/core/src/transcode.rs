// SPDX-License-Identifier: GPL-3.0
//! 导出转码（v1.8.0 b 级）：内置纯 Rust 编码器，解码复用 symphonia，不依赖外部二进制。
//!
//! - 目标：MP3（`rusty_mp3` CBR 128/192/320 kbps）、FLAC（`flacenc` 无损）、WAV（手写 PCM 16/24-bit）；
//! - 预检 `preflight`：按 DB 字段判定每首曲目 `copy / transcode / reject`，与导出时的 `decide` 同源；
//! - 规则：MP3 仅接受合法 MP3 采样率（32/44.1/48、16/22.05/24、8/11.025/12 kHz）且声道 ≤ 2；
//!   有损源不允许转无损目标；同格式源码率低于目标档默认拒绝（可用 `copy_low_bitrate_mp3` 放行为直接复制）；
//!   同格式不降码率直接复制；FLAC 整首驻留内存，估算解码 PCM 超 400 MB 拒绝；
//! - 元数据：以曲库 DB 的曲名/艺人/专辑/流派/年份写入目标格式标签；封面仅 PNG/JPEG 时写入，WAV/AIFF/WMA 不写封面。

use crate::db::TrackView;
use crate::ffmpeg::{FfmpegInfo, FfmpegTool};
use crate::Result;
use anyhow::{anyhow, bail};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

/// MP3（MPEG-1/2/2.5 Layer III）合法采样率（Hz）。
pub const MP3_SAMPLE_RATES: &[u32] = &[8000, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000];
/// MP3 目标码率档位（kbps）。
pub const MP3_BITRATES: &[u32] = &[128, 192, 320];
/// v1.8.5：M4A（AAC）目标码率档位（kbps）。
pub const AAC_BITRATES: &[u32] = &[128, 192, 256, 320];
/// v1.8.5：OPUS 目标码率档位（kbps）。
pub const OPUS_BITRATES: &[u32] = &[96, 128, 160, 192, 256];
/// v1.8.5：WMA 目标码率档位（kbps）。
pub const WMA_BITRATES: &[u32] = &[128, 192];
/// FLAC 目标的单曲解码 PCM 内存保护阈值（字节）。
pub const FLAC_MAX_PCM_BYTES: u64 = 400 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TranscodeTarget {
    Mp3,
    Flac,
    Wav,
    /// v1.8.5：以下目标需要 FFmpeg 插件（未安装/停用时界面上不提供）。
    M4a,
    Opus,
    Alac,
    Wma,
    Aiff,
}

impl TranscodeTarget {
    pub fn ext(&self) -> &'static str {
        match self {
            TranscodeTarget::Mp3 => "mp3",
            TranscodeTarget::Flac => "flac",
            TranscodeTarget::Wav => "wav",
            TranscodeTarget::M4a => "m4a",
            TranscodeTarget::Opus => "opus",
            TranscodeTarget::Alac => "m4a",
            TranscodeTarget::Wma => "wma",
            TranscodeTarget::Aiff => "aiff",
        }
    }

    /// 无损目标集合（FLAC / WAV / ALAC / AIFF）：有损源不允许转入。
    pub fn is_lossless(&self) -> bool {
        matches!(self, TranscodeTarget::Flac | TranscodeTarget::Wav | TranscodeTarget::Alac | TranscodeTarget::Aiff)
    }

    /// 内置编码器支持范围（MP3 / FLAC / WAV）；其余目标必须走 FFmpeg 插件。
    pub fn builtin_supported(&self) -> bool {
        matches!(self, TranscodeTarget::Mp3 | TranscodeTarget::Flac | TranscodeTarget::Wav)
    }
}

/// 目标的码率档位（kbps）；无损目标返回空切片（码率选项隐藏）。
pub fn bitrates_for(t: TranscodeTarget) -> &'static [u32] {
    match t {
        TranscodeTarget::Mp3 => MP3_BITRATES,
        TranscodeTarget::M4a => AAC_BITRATES,
        TranscodeTarget::Opus => OPUS_BITRATES,
        TranscodeTarget::Wma => WMA_BITRATES,
        _ => &[],
    }
}

fn default_bitrate() -> u32 {
    192
}

fn default_true() -> bool {
    true
}

/// 导出转码请求（前端 `transcode` 字段；缺省 = 纯复制导出）。
#[derive(Debug, Clone, Deserialize)]
pub struct TranscodeReq {
    pub target: TranscodeTarget,
    #[serde(default = "default_bitrate")]
    pub bitrate_kbps: u32,
    #[serde(default)]
    pub keep_cover: bool,
    #[serde(default = "default_true")]
    pub copy_low_bitrate_mp3: bool,
}

impl TranscodeReq {
    pub fn validate(&self) -> Result<()> {
        let tiers = bitrates_for(self.target);
        if !tiers.is_empty() && !tiers.contains(&self.bitrate_kbps) {
            let list: Vec<String> = tiers.iter().map(|v| v.to_string()).collect();
            bail!("{} 目标码率仅支持 {} kbps", self.target.ext().to_uppercase(), list.join(" / "));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportAction {
    Copy,
    Transcode,
    Reject,
}

/// 拒绝原因机器码（前端按 code 映射中英文短标签与提示；`unsupported_format` 即二期外置插件承接位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RejectCode {
    UnsupportedFormat,
    Mp3SampleRate,
    Mp3Channels,
    /// v1.8.5：通用低码率拒因（原 mp3_low_bitrate；MP3/AAC/OPUS/WMA 同格式共用）。
    LowBitrate,
    LossyToLossless,
    FlacChannels,
    FlacBitDepth,
    FlacPcmLimit,
    TrackMissing,
    /// v1.8.5：FFmpeg 缺少目标格式所需编码器。
    EncoderMissing,
}

#[derive(Debug, Clone, Serialize)]
pub struct PreflightItem {
    pub id: i64,
    pub action: ExportAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<RejectCode>,
    pub reason: String,
}

fn fmt_of(track: &TrackView) -> String {
    let f = track.format.as_deref().unwrap_or("").trim().to_ascii_lowercase();
    if !f.is_empty() {
        return f;
    }
    Path::new(&track.file_path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

fn is_decodable(fmt: &str) -> bool {
    matches!(fmt, "mp3" | "flac" | "wav" | "wave" | "m4a" | "mp4" | "aac" | "ogg" | "oga")
}

fn is_lossy(fmt: &str) -> bool {
    matches!(fmt, "mp3" | "m4a" | "mp4" | "aac" | "ogg" | "oga" | "opus" | "wma")
}

fn khz(sr: u32) -> String {
    let v = sr as f64 / 1000.0;
    if (v.fract() - 0.0).abs() < f64::EPSILON {
        format!("{} kHz", v as u32)
    } else {
        format!("{} kHz", v)
    }
}

/// 单曲转码决策（预检与导出共用同一口径）。返回 `(动作, 拒绝码, 中文说明)`；
/// 拒绝码仅供预检透传给前端做界面文案映射，中文说明用于导出进度日志与兜底。
pub fn decide(track: &TrackView, req: &TranscodeReq) -> (ExportAction, Option<RejectCode>, String) {
    if !req.target.builtin_supported() {
        return (
            ExportAction::Reject,
            Some(RejectCode::UnsupportedFormat),
            "该导出格式需要 FFmpeg 转码插件，请在设置 → 插件中配置 FFmpeg".to_string(),
        );
    }
    let fmt = fmt_of(track);
    if !is_decodable(&fmt) {
        return (
            ExportAction::Reject,
            Some(RejectCode::UnsupportedFormat),
            format!("源格式（{}）不支持转码，请改选其他目标格式", fmt.to_uppercase()),
        );
    }
    match req.target {
        TranscodeTarget::Mp3 => {
            if let Some(sr) = track.sample_rate {
                let sr = sr as u32;
                if !MP3_SAMPLE_RATES.contains(&sr) {
                    return (
                        ExportAction::Reject,
                        Some(RejectCode::Mp3SampleRate),
                        format!(
                            "源采样率 {}，MP3 仅支持 8/11.025/12/16/22.05/24/32/44.1/48 kHz，请改选 FLAC / WAV",
                            khz(sr)
                        ),
                    );
                }
            }
            if let Some(ch) = track.channels {
                if ch > 2 {
                    return (
                        ExportAction::Reject,
                        Some(RejectCode::Mp3Channels),
                        format!("源为 {ch} 声道，MP3 仅支持单声道或立体声，请改选 FLAC / WAV"),
                    );
                }
            }
            if fmt == "mp3" {
                if let Some(br) = track.bitrate {
                    let target = req.bitrate_kbps as i64;
                    if br < target {
                        if !req.copy_low_bitrate_mp3 {
                            return (
                                ExportAction::Reject,
                                Some(RejectCode::LowBitrate),
                                format!(
                                    "源码率 {} kbps 低于目标 {} kbps（无法提升码率），请改选不高于 {} kbps 的档位，或勾选「源码率低于目标档时直接复制」",
                                    br, req.bitrate_kbps, br
                                ),
                            );
                        }
                        return (ExportAction::Copy, None, String::new());
                    }
                    if br == target {
                        return (ExportAction::Copy, None, String::new());
                    }
                    // 目标码率低于源码率 → 重编码（降码率）
                    return (ExportAction::Transcode, None, String::new());
                }
                return (ExportAction::Transcode, None, String::new());
            }
            (ExportAction::Transcode, None, String::new())
        }
        TranscodeTarget::Flac | TranscodeTarget::Wav => {
            if is_lossy(&fmt) {
                return (
                    ExportAction::Reject,
                    Some(RejectCode::LossyToLossless),
                    format!("源为有损格式（{}），不支持转为无损格式，请改选 MP3", fmt.to_uppercase()),
                );
            }
            let same = match req.target {
                TranscodeTarget::Flac => fmt == "flac",
                TranscodeTarget::Wav => fmt == "wav" || fmt == "wave",
                _ => false,
            };
            if same {
                return (ExportAction::Copy, None, String::new());
            }
            if req.target == TranscodeTarget::Flac {
                if let Some(ch) = track.channels {
                    if ch > 8 {
                        return (
                            ExportAction::Reject,
                            Some(RejectCode::FlacChannels),
                            format!("源为 {ch} 声道，FLAC 最多支持 8 声道"),
                        );
                    }
                }
                if let Some(bd) = track.bit_depth {
                    if bd > 24 {
                        return (
                            ExportAction::Reject,
                            Some(RejectCode::FlacBitDepth),
                            format!("源位深 {bd} bit，FLAC 最多支持 24 bit"),
                        );
                    }
                }
                if let Some(est) = flac_pcm_estimate(track) {
                    if est > FLAC_MAX_PCM_BYTES {
                        return (
                            ExportAction::Reject,
                            Some(RejectCode::FlacPcmLimit),
                            "曲目过长或规格过高（估算解码内存超 400 MB），暂不支持转为 FLAC".to_string(),
                        );
                    }
                }
            }
            (ExportAction::Transcode, None, String::new())
        }
        _ => (ExportAction::Reject, Some(RejectCode::UnsupportedFormat), "该导出格式需要 FFmpeg 转码插件".to_string()),
    }
}

/// FLAC 目标内存估算：duration_ms × sample_rate × channels × 4（i32 PCM 字节）。
fn flac_pcm_estimate(track: &TrackView) -> Option<u64> {
    let dur = track.duration_ms? as u64;
    let sr = track.sample_rate? as u64;
    let ch = track.channels.unwrap_or(2) as u64;
    Some(dur.saturating_mul(sr).saturating_mul(ch).saturating_mul(4) / 1000)
}

/// v1.8.5：FFmpeg 引擎下的单曲决策（与导出时同源）。
/// 与内置规则差异：MP3 采样率/声道、FLAC 声道/位深/内存限制全部解除（交给 ffmpeg 重采样/混缩/流式）；
/// 新增源文件存在性检查与编码器缺失拒因；同格式低码率规则对 MP3/AAC/OPUS/WMA 统一生效。
pub fn decide_ffmpeg(track: &TrackView, req: &TranscodeReq, info: Option<&FfmpegInfo>) -> (ExportAction, Option<RejectCode>, String) {
    let fmt = fmt_of(track);
    if track.file_path.trim().is_empty() || !Path::new(&track.file_path).is_file() {
        return (ExportAction::Reject, Some(RejectCode::TrackMissing), "源文件不存在".to_string());
    }
    if let Some(info) = info {
        let missing = info.missing_for(req.target);
        if !missing.is_empty() {
            return (
                ExportAction::Reject,
                Some(RejectCode::EncoderMissing),
                format!("FFmpeg 缺少编码器：{}，请安装完整版 FFmpeg", missing.join("、")),
            );
        }
    }
    if req.target.is_lossless() {
        if is_lossy(&fmt) {
            return (
                ExportAction::Reject,
                Some(RejectCode::LossyToLossless),
                format!("源为有损格式（{}），不支持转为无损格式，请改选有损格式", fmt.to_uppercase()),
            );
        }
        let same = match req.target {
            TranscodeTarget::Flac => fmt == "flac",
            TranscodeTarget::Wav => fmt == "wav" || fmt == "wave",
            TranscodeTarget::Aiff => fmt == "aiff" || fmt == "aif",
            TranscodeTarget::Alac => fmt == "alac",
            _ => false,
        };
        if same {
            return (ExportAction::Copy, None, String::new());
        }
        return (ExportAction::Transcode, None, String::new());
    }
    // 有损目标：同格式按码率判定（源码率低于目标且关闭直接复制 → 拒绝）
    let same_lossy = match req.target {
        TranscodeTarget::Mp3 => fmt == "mp3",
        TranscodeTarget::M4a => fmt == "m4a",
        TranscodeTarget::Opus => fmt == "opus",
        TranscodeTarget::Wma => fmt == "wma",
        _ => false,
    };
    if same_lossy {
        if let Some(br) = track.bitrate {
            let target = req.bitrate_kbps as i64;
            if br < target {
                if !req.copy_low_bitrate_mp3 {
                    return (
                        ExportAction::Reject,
                        Some(RejectCode::LowBitrate),
                        format!(
                            "源码率 {} kbps 低于目标 {} kbps（无法提升码率），请改选不高于 {} kbps 的档位，或勾选「源码率低于目标档时直接复制」",
                            br, req.bitrate_kbps, br
                        ),
                    );
                }
                return (ExportAction::Copy, None, String::new());
            }
            if br == target {
                return (ExportAction::Copy, None, String::new());
            }
            return (ExportAction::Transcode, None, String::new());
        }
    }
    (ExportAction::Transcode, None, String::new())
}

/// 批量预检（只读）：返回每首曲目的动作与原因（内置引擎）。
pub fn preflight(conn: &Connection, local_ids: &[i64], req: &TranscodeReq) -> Result<Vec<PreflightItem>> {
    preflight_with(conn, local_ids, req, None)
}

/// v1.8.5：批量预检（`engine = Some` 走 FFmpeg 规则；None 走内置规则）。
pub fn preflight_with(
    conn: &Connection,
    local_ids: &[i64],
    req: &TranscodeReq,
    engine: Option<&FfmpegTool>,
) -> Result<Vec<PreflightItem>> {
    req.validate()?;
    if engine.is_none() && !req.target.builtin_supported() {
        bail!("该导出格式需要 FFmpeg 转码插件，请在设置 → 插件中配置 FFmpeg");
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for id in local_ids {
        if !seen.insert(*id) {
            continue;
        }
        match crate::db::get_track_by_local_id(conn, *id)? {
            Some(t) => {
                let (action, code, reason) = match engine {
                    Some(tool) => decide_ffmpeg(&t, req, Some(&tool.info)),
                    None => decide(&t, req),
                };
                out.push(PreflightItem { id: *id, action, code, reason });
            }
            None => out.push(PreflightItem {
                id: *id,
                action: ExportAction::Reject,
                code: Some(RejectCode::TrackMissing),
                reason: "曲目记录不存在".to_string(),
            }),
        }
    }
    Ok(out)
}

// ============================================================
// 解码（symphonia，复用既有依赖）
// ============================================================

struct SourceReader {
    format: Box<dyn symphonia::core::formats::FormatReader>,
    decoder: Box<dyn symphonia::core::codecs::Decoder>,
    track_id: u32,
}

fn open_source(path: &Path, hint_ext: Option<&str>) -> Result<SourceReader> {
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;
    let file = std::fs::File::open(path)?;
    let mut hint = Hint::new();
    let ext = hint_ext
        .filter(|s| !s.is_empty())
        .or_else(|| path.extension().and_then(|e| e.to_str()));
    if let Some(ext) = ext {
        hint.with_extension(ext);
    }
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| anyhow!("无法识别源音频格式：{e}"))?;
    let format = probed.format;
    let track = format.default_track().ok_or_else(|| anyhow!("未找到音频轨"))?;
    let track_id = track.id;
    let params = track.codec_params.clone();
    let decoder = symphonia::default::get_codecs()
        .make(&params, &DecoderOptions::default())
        .map_err(|e| anyhow!("无法初始化解码器：{e}"))?;
    Ok(SourceReader {
        format,
        decoder,
        track_id,
    })
}

/// 统一解码循环：每个音频包转成 f32 交织样本后交给回调。
fn decode_all(src: &Path, hint: Option<&str>, mut on_chunk: impl FnMut(&[f32], usize, u32) -> Result<()>) -> Result<(usize, u32)> {
    use symphonia::core::audio::SampleBuffer;
    let mut s = open_source(src, hint)?;
    let mut rate = 0u32;
    let mut channels = 0usize;
    loop {
        let packet = match s.format.next_packet() {
            Ok(p) => p,
            Err(symphonia::core::errors::Error::ResetRequired) => continue,
            Err(symphonia::core::errors::Error::IoError(ref e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break
            }
            Err(e) => return Err(anyhow!("读取音频包失败：{e}")),
        };
        if packet.track_id() != s.track_id {
            continue;
        }
        let decoded = s.decoder.decode(&packet).map_err(|e| anyhow!("解码失败：{e}"))?;
        let capacity = decoded.capacity();
        let spec = decoded.spec().clone();
        let ch = spec.channels.count().max(1);
        if rate == 0 {
            rate = spec.rate;
            channels = ch;
        }
        if spec.rate != rate || ch != channels {
            return Err(anyhow!("音频流中途改变采样率或声道数，暂不支持转码"));
        }
        let mut sb = SampleBuffer::<f32>::new(capacity as u64, spec);
        sb.copy_interleaved_ref(decoded);
        on_chunk(sb.samples(), channels, rate)?;
    }
    if rate == 0 {
        return Err(anyhow!("未解码到任何音频数据"));
    }
    Ok((channels, rate))
}

fn hint_of(ext: &str) -> Option<&'static str> {
    match ext {
        "mp3" => Some("mp3"),
        "flac" => Some("flac"),
        "wav" | "wave" => Some("wav"),
        "m4a" | "mp4" => Some("m4a"),
        "aac" => Some("aac"),
        "ogg" | "oga" => Some("ogg"),
        _ => None,
    }
}

// ============================================================
// 编码
// ============================================================

fn encode_mp3(src: &Path, dst: &Path, hint: Option<&str>, bitrate_kbps: u32) -> Result<()> {
    let mut enc = rusty_mp3::Mp3Encoder::new(rusty_mp3::Mp3EncoderConfig {
        bitrate_kbps,
        vbr_quality: None,
    });
    let mut out = std::io::BufWriter::new(std::fs::File::create(dst)?);
    let drain = |enc: &mut rusty_mp3::Mp3Encoder, out: &mut std::io::BufWriter<std::fs::File>| -> Result<()> {
        loop {
            match enc.next_packet() {
                Ok(pkt) => out.write_all(&pkt)?,
                Err(rusty_mp3::Error::Again) | Err(rusty_mp3::Error::Eof) => break,
                Err(e) => return Err(anyhow!("MP3 编码失败：{e}")),
            }
        }
        Ok(())
    };
    decode_all(src, hint, |samples, channels, rate| {
        if !MP3_SAMPLE_RATES.contains(&rate) {
            bail!("源采样率 {} 无法编码为 MP3", khz(rate));
        }
        if channels > 2 {
            bail!("源为 {channels} 声道，MP3 仅支持单声道或立体声");
        }
        enc.push_pcm_f32(samples, channels as u16, rate)
            .map_err(|e| anyhow!("MP3 编码失败：{e}"))?;
        drain(&mut enc, &mut out)
    })?;
    enc.finish();
    loop {
        match enc.next_packet() {
            Ok(pkt) => out.write_all(&pkt)?,
            Err(rusty_mp3::Error::Again) | Err(rusty_mp3::Error::Eof) => break,
            Err(e) => return Err(anyhow!("MP3 编码失败：{e}")),
        }
    }
    out.flush()?;
    Ok(())
}

fn encode_wav(src: &Path, dst: &Path, hint: Option<&str>, bits_hint: Option<u32>) -> Result<()> {
    let bits: u16 = if bits_hint.map(|b| b >= 24).unwrap_or(false) { 24 } else { 16 };
    let mut file = std::fs::File::create(dst)?;
    let mut header_written = false;
    let mut data_bytes = 0u64;
    let mut channels = 2u16;
    let mut rate = 44100u32;
    let mut buf: Vec<u8> = Vec::with_capacity(64 * 1024);
    decode_all(src, hint, |samples, ch, sr| {
        if !header_written {
            channels = ch as u16;
            rate = sr;
            write_wav_header(&mut file, channels, rate, bits, 0)?;
            header_written = true;
        }
        buf.clear();
        if bits == 16 {
            buf.reserve(samples.len() * 2);
            for &v in samples {
                let s = f32_to_i16(v);
                buf.extend_from_slice(&s.to_le_bytes());
            }
        } else {
            buf.reserve(samples.len() * 3);
            for &v in samples {
                let s = f32_to_i24(v);
                buf.extend_from_slice(&s.to_le_bytes()[..3]);
            }
        }
        file.write_all(&buf)?;
        data_bytes += buf.len() as u64;
        Ok(())
    })?;
    if !header_written {
        bail!("未解码到任何音频数据");
    }
    let riff_size = 36u64.saturating_add(data_bytes).min(u32::MAX as u64) as u32;
    let data_size = data_bytes.min(u32::MAX as u64) as u32;
    file.seek(SeekFrom::Start(4))?;
    file.write_all(&riff_size.to_le_bytes())?;
    file.seek(SeekFrom::Start(40))?;
    file.write_all(&data_size.to_le_bytes())?;
    file.flush()?;
    Ok(())
}

fn write_wav_header(
    f: &mut std::fs::File,
    channels: u16,
    rate: u32,
    bits: u16,
    data_size: u32,
) -> Result<()> {
    let block_align = channels * (bits / 8);
    let byte_rate = rate * block_align as u32;
    f.write_all(b"RIFF")?;
    f.write_all(&(36u32.saturating_add(data_size)).to_le_bytes())?;
    f.write_all(b"WAVE")?;
    f.write_all(b"fmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&channels.to_le_bytes())?;
    f.write_all(&rate.to_le_bytes())?;
    f.write_all(&byte_rate.to_le_bytes())?;
    f.write_all(&block_align.to_le_bytes())?;
    f.write_all(&bits.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data_size.to_le_bytes())?;
    Ok(())
}

fn f32_to_i16(v: f32) -> i16 {
    let x = (v.clamp(-1.0, 1.0) * 32768.0).round();
    x.clamp(-32768.0, 32767.0) as i16
}

fn f32_to_i24(v: f32) -> i32 {
    let x = (v.clamp(-1.0, 1.0) * 8_388_608.0).round();
    x.clamp(-8_388_608.0, 8_388_607.0) as i32
}

fn f32_to_i_bits(v: f32, bits: usize) -> i32 {
    if bits >= 24 {
        f32_to_i24(v)
    } else {
        f32_to_i16(v) as i32
    }
}

struct SliceSource<'a> {
    samples: &'a [i32],
    channels: usize,
    bits: usize,
    rate: usize,
    pos: usize,
}

impl<'a> flacenc::source::Source for SliceSource<'a> {
    fn channels(&self) -> usize {
        self.channels
    }
    fn bits_per_sample(&self) -> usize {
        self.bits
    }
    fn sample_rate(&self) -> usize {
        self.rate
    }
    fn read_samples<F: flacenc::source::Fill>(
        &mut self,
        block_size: usize,
        dest: &mut F,
    ) -> std::result::Result<usize, flacenc::error::SourceError> {
        let total_frames = self.samples.len() / self.channels.max(1);
        let remain = total_frames.saturating_sub(self.pos);
        let n = remain.min(block_size);
        if n == 0 {
            return Ok(0);
        }
        let start = self.pos * self.channels;
        let end = start + n * self.channels;
        dest.fill_interleaved(&self.samples[start..end])?;
        self.pos += n;
        Ok(n)
    }
    fn len_hint(&self) -> Option<usize> {
        Some(self.samples.len() / self.channels.max(1))
    }
}

fn encode_flac(src: &Path, dst: &Path, hint: Option<&str>, bits_hint: Option<u32>) -> Result<()> {
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;
    let bits: usize = if bits_hint.map(|b| b >= 24).unwrap_or(false) { 24 } else { 16 };
    let mut samples: Vec<i32> = Vec::new();
    let mut rate = 0usize;
    let mut channels = 0usize;
    decode_all(src, hint, |s, ch, sr| {
        if channels == 0 {
            if ch > 8 {
                bail!("源为 {ch} 声道，FLAC 最多支持 8 声道");
            }
            channels = ch;
            rate = sr as usize;
        }
        samples.reserve(s.len());
        for &v in s {
            samples.push(f32_to_i_bits(v, bits));
        }
        Ok(())
    })?;
    if channels == 0 || samples.is_empty() {
        bail!("未解码到任何音频数据");
    }
    let cfg = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|e| anyhow!("FLAC 编码配置无效：{}", e.1))?;
    let source = SliceSource {
        samples: &samples,
        channels,
        bits,
        rate,
        pos: 0,
    };
    let stream = flacenc::encode_with_fixed_block_size(&cfg, source, cfg.block_size)
        .map_err(|e| anyhow!("FLAC 编码失败：{e}"))?;
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream.write(&mut sink).map_err(|e| anyhow!("FLAC 输出失败：{e}"))?;
    let mut out = sink.as_slice().to_vec();
    ensure_flac_vorbis_comment(&mut out)?;
    std::fs::write(dst, out)?;
    Ok(())
}

/// flacenc 只输出 STREAMINFO（无 VORBIS_COMMENT），既不符合 FLAC 规范中
/// 「VORBIS_COMMENT 应存在」的约定，也会让 lofty 写标签时在末块之后插入注释块
/// 却不清除末块标志，导致读回无标签。这里补一个空的 VORBIS_COMMENT 块。
fn ensure_flac_vorbis_comment(data: &mut Vec<u8>) -> Result<()> {
    if data.len() < 8 || &data[..4] != b"fLaC" {
        bail!("FLAC 输出头无效");
    }
    let size = ((data[5] as usize) << 16) | ((data[6] as usize) << 8) | data[7] as usize;
    let insert_at = 8 + size;
    let mut off = 4usize;
    loop {
        if off + 4 > data.len() {
            break;
        }
        let h = data[off];
        let s = ((data[off + 1] as usize) << 16) | ((data[off + 2] as usize) << 8) | data[off + 3] as usize;
        if h & 0x7F == 4 {
            return Ok(());
        }
        off += 4 + s;
        if h & 0x80 != 0 {
            break;
        }
    }
    let streaminfo_is_last = data[4] & 0x80 != 0;
    let mut blocks = Vec::with_capacity(16);
    // 空 VORBIS_COMMENT（vendor 长度 0 + 注释条数 0）
    blocks.push(0x04u8);
    blocks.extend_from_slice(&[0, 0, 8]);
    blocks.extend_from_slice(&[0u8; 8]);
    // 末尾补空 PADDING 并作为末块：lofty 重写 VORBIS_COMMENT 时会把注释块写成非末块，
    // 若注释块本身是末块会丢失 last 标志；保留一个末位 PADDING 即可规避。
    blocks.push(if streaminfo_is_last { 0x81 } else { 0x01 });
    blocks.extend_from_slice(&[0, 0, 0]);
    if streaminfo_is_last {
        data[4] &= 0x7F;
    }
    data.splice(insert_at..insert_at, blocks);
    Ok(())
}

// ============================================================
// 标签与封面（lofty）
// ============================================================

fn sniff_image(data: &[u8]) -> Option<lofty::picture::MimeType> {
    if data.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some(lofty::picture::MimeType::Png)
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(lofty::picture::MimeType::Jpeg)
    } else {
        None
    }
}

/// v1.8.5：输出位深（WAV / AIFF / ALAC 用；≤23 bit 按 16，≥24 bit 按 24）。
pub(crate) fn output_bits(target: TranscodeTarget, track: &TrackView) -> u16 {
    if !matches!(target, TranscodeTarget::Wav | TranscodeTarget::Aiff | TranscodeTarget::Alac) {
        return 0;
    }
    if track.bit_depth.map(|b| b >= 24).unwrap_or(false) { 24 } else { 16 }
}

/// 写输出文件标签（含 v1.8.5 的内嵌歌词）。Err 仅表示标签写入本身失败；调用方决定是否降级为「音频成功 + 备注」。
pub(crate) fn write_output_tags(
    path: &Path,
    target: TranscodeTarget,
    track: &TrackView,
    keep_cover: bool,
    src: &Path,
    lyrics: Option<&str>,
) -> Result<Option<String>> {
    use lofty::config::WriteOptions;
    use lofty::picture::{Picture, PictureType};
    use lofty::prelude::*;
    use lofty::tag::{ItemKey, Tag};
    let mut note: Option<String> = None;
    // 沿用 tags.rs 已验证的写路径：读 TaggedFile → 插入主标签 → save_to_path → 格式专属修补。
    use lofty::file::{AudioFile, FileType, TaggedFileExt};
    let (mut tagged, degraded) = crate::audio_meta::read_tagged_lenient(path)?;
    if degraded {
        bail!("标签解析失败，已跳过写入");
    }
    let primary = tagged.primary_tag_type();
    let mut tag = Tag::new(primary);
    if !track.name.trim().is_empty() {
        tag.insert_text(ItemKey::TrackTitle, track.name.trim().to_string());
    }
    if let Some(a) = track.artist.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        tag.insert_text(ItemKey::TrackArtist, a.to_string());
    }
    if let Some(a) = track.album.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        tag.insert_text(ItemKey::AlbumTitle, a.to_string());
    }
    if let Some(g) = track.genre.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        tag.insert_text(ItemKey::Genre, g.to_string());
    }
    if let Some(y) = track.year {
        if y > 0 && y <= 9999 {
            tag.set_year(y as u32);
        }
    }
    if let Some(text) = lyrics.map(str::trim).filter(|s| !s.is_empty()) {
        tag.insert_text(ItemKey::Lyrics, text.to_string());
    }
    // v1.8.5：WAV / AIFF 无封面能力（同既有 WAV 口径）；OPUS 封面试测支持，写入失败不影响音频。
    if keep_cover
        && !matches!(target, TranscodeTarget::Wav | TranscodeTarget::Aiff | TranscodeTarget::Wma)
    {
        if let Some(data) = crate::audio_meta::extract_cover(src) {
            match sniff_image(&data) {
                Some(mime) => {
                    tag.push_picture(Picture::new_unchecked(
                        PictureType::CoverFront,
                        Some(mime),
                        Some("cover".to_string()),
                        data,
                    ));
                }
                None => {
                    note = Some("封面格式非 PNG/JPEG，已跳过".to_string());
                }
            }
        }
    }
    tagged.insert_tag(tag);
    let opts = if tagged.file_type() == FileType::Flac {
        WriteOptions::new().preferred_padding(0)
    } else {
        WriteOptions::default()
    };
    tagged
        .save_to_path(path, opts)
        .map_err(|e| anyhow!("写入标签失败：{e}"))?;
    match tagged.file_type() {
        FileType::Flac => crate::tags::fix_flac_last_block(path)?,
        FileType::Mpeg => crate::tags::strip_id3v1(path)?,
        _ => {}
    }
    Ok(note)
}

/// 转码单曲到 `dst`（含写标签）。返回 `Ok(Some(note))` 表示音频成功但有非致命备注。
pub fn transcode_file(
    src: &Path,
    dst: &Path,
    req: &TranscodeReq,
    track: &TrackView,
) -> Result<Option<String>> {
    req.validate()?;
    if !req.target.builtin_supported() {
        bail!("该导出格式需要 FFmpeg 转码插件");
    }
    let fmt = fmt_of(track);
    let hint = hint_of(&fmt);
    let bits_hint = track.bit_depth.map(|b| b as u32);
    match req.target {
        TranscodeTarget::Mp3 => encode_mp3(src, dst, hint, req.bitrate_kbps)?,
        TranscodeTarget::Wav => encode_wav(src, dst, hint, bits_hint)?,
        TranscodeTarget::Flac => encode_flac(src, dst, hint, bits_hint)?,
        _ => unreachable!("builtin_supported 已拦截"),
    }
    // v1.8.5：转码输出带上歌词（源内嵌歌词优先，源无内嵌时用同名 .lrc 文本）。
    let lyrics = crate::lyrics::get_lyrics(src).map(|l| l.text);
    // 标签写入失败不推翻已成功的音频文件，只返回备注。
    match std::panic::catch_unwind(|| {
        write_output_tags(dst, req.target, track, req.keep_cover, src, lyrics.as_deref())
    }) {
        Ok(Ok(note)) => Ok(note),
        Ok(Err(e)) => Ok(Some(format!("标签写入失败：{e}"))),
        Err(_) => Ok(Some("标签写入异常，已跳过标签".to_string())),
    }
}

/// 读取文件头给预检兜底：当 DB 缺采样率/位深/声道时用于判定。
/// （一期 DB 字段齐全，此函数仅供极端兜底与测试使用。）
#[allow(dead_code)]
pub fn probe_file_params(path: &Path) -> Option<(Option<u32>, Option<u32>, Option<usize>)> {
    use lofty::file::AudioFile;
    use lofty::probe::Probe;
    let tagged = Probe::open(path).ok()?.read().ok()?;
    let p = tagged.properties();
    Some((p.sample_rate(), p.bit_depth().map(|b| b as u32), p.channels().map(|c| c as usize)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(fmt: &str, sr: Option<i64>, bd: Option<i64>, br: Option<i64>, ch: Option<i64>, dur: Option<i64>) -> TrackView {
        TrackView {
            local_id: 1,
            song_id: None,
            name: "测试曲".into(),
            artist: Some("艺人".into()),
            album: Some("专辑".into()),
            format: Some(fmt.into()),
            sample_rate: sr,
            bit_depth: bd,
            bitrate: br,
            channels: ch,
            duration_ms: dur,
            quality_tier: None,
            file_size: 0,
            file_path: format!("D:/lib/a.{fmt}"),
            imported_at: None,
            created_at: None,
            favorite: false,
            genre: None,
            year: None,
            has_lyrics: false,
            unavailable: false,
        }
    }

    fn req(target: TranscodeTarget) -> TranscodeReq {
        TranscodeReq {
            target,
            bitrate_kbps: 192,
            keep_cover: false,
            copy_low_bitrate_mp3: true,
        }
    }

    #[test]
    fn mp3_target_rejects_hi_res_and_lossy_to_lossless() {
        let flac96 = track("flac", Some(96000), Some(24), None, Some(2), Some(300000));
        let (a, code, r) = decide(&flac96, &req(TranscodeTarget::Mp3));
        assert_eq!(a, ExportAction::Reject);
        assert_eq!(code, Some(RejectCode::Mp3SampleRate));
        assert!(r.contains("96 kHz"), "{r}");
        // 44.1 kHz FLAC 转 MP3 放行
        let flac44 = track("flac", Some(44100), Some(16), None, Some(2), Some(300000));
        assert_eq!(decide(&flac44, &req(TranscodeTarget::Mp3)).0, ExportAction::Transcode);
        // 22.05 kHz MP3 合法
        let mp3_22 = track("mp3", Some(22050), None, Some(96), Some(2), Some(180000));
        assert_eq!(decide(&mp3_22, &req(TranscodeTarget::Mp3)).0, ExportAction::Copy);
        // 有损源转 FLAC/WAV 拒绝
        let mp3 = track("mp3", Some(44100), None, Some(320), Some(2), Some(180000));
        let (a, code, _) = decide(&mp3, &req(TranscodeTarget::Flac));
        assert_eq!(a, ExportAction::Reject);
        assert_eq!(code, Some(RejectCode::LossyToLossless));
        assert_eq!(decide(&mp3, &req(TranscodeTarget::Wav)).0, ExportAction::Reject);
    }

    #[test]
    fn mp3_same_format_bitrate_rules() {
        let low = track("mp3", Some(44100), None, Some(128), Some(2), Some(180000));
        let mut r192 = req(TranscodeTarget::Mp3);
        r192.bitrate_kbps = 192;
        r192.copy_low_bitrate_mp3 = false;
        let (a, code, _) = decide(&low, &r192);
        assert_eq!(a, ExportAction::Reject);
        assert_eq!(code, Some(RejectCode::LowBitrate));
        r192.copy_low_bitrate_mp3 = true;
        assert_eq!(decide(&low, &r192).0, ExportAction::Copy);
        // 320 源选 192 档 → 降码率重编码；选 320 档 → 直接复制
        let high = track("mp3", Some(44100), None, Some(320), Some(2), Some(180000));
        assert_eq!(decide(&high, &r192).0, ExportAction::Transcode);
        let mut r320 = req(TranscodeTarget::Mp3);
        r320.bitrate_kbps = 320;
        assert_eq!(decide(&high, &r320).0, ExportAction::Copy);
        // 码率缺失按重编码处理
        let unknown = track("mp3", Some(44100), None, None, Some(2), Some(180000));
        assert_eq!(decide(&unknown, &r320).0, ExportAction::Transcode);
    }

    #[test]
    fn flac_target_guards_and_same_format_copy() {
        let flac = track("flac", Some(44100), Some(16), None, Some(2), Some(180000));
        assert_eq!(decide(&flac, &req(TranscodeTarget::Flac)).0, ExportAction::Copy);
        let wav = track("wav", Some(48000), Some(16), None, Some(2), Some(180000));
        assert_eq!(decide(&wav, &req(TranscodeTarget::Flac)).0, ExportAction::Transcode);
        let long = track("wav", Some(96000), Some(24), None, Some(2), Some(3_600_000));
        let (a, code, r) = decide(&long, &req(TranscodeTarget::Flac));
        assert_eq!(a, ExportAction::Reject);
        assert_eq!(code, Some(RejectCode::FlacPcmLimit));
        assert!(r.contains("400 MB"), "{r}");
        let unsupported = track("ape", Some(44100), None, None, Some(2), Some(180000));
        let (a, code, _) = decide(&unsupported, &req(TranscodeTarget::Mp3));
        assert_eq!(a, ExportAction::Reject);
        assert_eq!(code, Some(RejectCode::UnsupportedFormat));
    }

    fn write_test_wav(path: &Path, sr: u32, channels: u16, secs: f32) {
        let n = (sr as f32 * secs) as usize;
        let data_len = (n * channels as usize * 2) as u32;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&sr.to_le_bytes());
        out.extend_from_slice(&(sr * channels as u32 * 2).to_le_bytes());
        out.extend_from_slice(&(channels * 2).to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for i in 0..n {
            let t = i as f32 / sr as f32;
            let v = (t * 440.0 * std::f32::consts::TAU).sin() * 0.3;
            let sm = (v * 32767.0) as i16;
            for _ in 0..channels {
                out.extend_from_slice(&sm.to_le_bytes());
            }
        }
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn end_to_end_make_mp3_flac_wav_and_tags() {
        let dir = std::env::temp_dir().join(format!("mt-transcode-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src_wav = dir.join("tone.wav");
        write_test_wav(&src_wav, 44100, 2, 0.25);
        let mut tr = track("wav", Some(44100), Some(16), None, Some(2), Some(250));
        tr.name = "测试曲名".into();
        tr.artist = Some("歌手".into());
        tr.album = Some("专辑".into());
        tr.year = Some(2020);
        tr.file_path = src_wav.to_string_lossy().to_string();

        let mp3 = dir.join("out.mp3");
        transcode_file(&src_wav, &mp3, &req(TranscodeTarget::Mp3), &tr).unwrap();
        assert!(std::fs::metadata(&mp3).unwrap().len() > 1000);
        let info = crate::tags::read_tags(&mp3).unwrap();
        assert_eq!(info.title, "测试曲名");
        assert_eq!(info.artist, "歌手");
        let tags = crate::audio_meta::extract(&mp3).unwrap();
        assert_eq!(tags.sample_rate, Some(44100));

        let flac = dir.join("out.flac");
        let flac_note = transcode_file(&src_wav, &flac, &req(TranscodeTarget::Flac), &tr).unwrap();
        assert!(flac_note.is_none(), "{flac_note:?}");
        assert!(std::fs::metadata(&flac).unwrap().len() > 1000);
        let info = crate::tags::read_tags(&flac).unwrap();
        assert_eq!(info.title, "测试曲名");
        assert_eq!(info.album, "专辑");
        let tags = crate::audio_meta::extract(&flac).unwrap();
        assert_eq!(tags.sample_rate, Some(44100));

        let wav = dir.join("out.wav");
        transcode_file(&src_wav, &wav, &req(TranscodeTarget::Wav), &tr).unwrap();
        let out = std::fs::read(&wav).unwrap();
        assert_eq!(&out[..4], b"RIFF");
        assert_eq!(&out[8..12], b"WAVE");
        let info = crate::tags::read_tags(&wav).unwrap();
        assert_eq!(info.title, "测试曲名");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ffmpeg_engine_rules_cover_all_targets() {
        use crate::ffmpeg::FfmpegInfo;
        let all_enc: HashSet<String> = [
            "libmp3lame", "flac", "pcm_s16le", "pcm_s24le", "aac", "libopus", "alac", "wmav2",
            "pcm_s16be", "pcm_s24be",
        ].iter().map(|s| s.to_string()).collect();
        let mut info = FfmpegInfo { version: "7.1".into(), encoders: all_enc };
        info.encoders.remove("libopus");

        let mut hi = track("flac", Some(96000), Some(24), None, Some(6), Some(300000));
        hi.file_path = "D:/lib/hi.flac".into();
        // 真实文件存在性检查：用测试自身文件中转一个临时路径
        let tmp = std::env::temp_dir().join(format!("mt-ffmpeg-decide-{}.flac", std::process::id()));
        std::fs::write(&tmp, b"x").unwrap();
        hi.file_path = tmp.to_string_lossy().to_string();
        // v1.8.5：FFmpeg 不限制高采样率/多声道（重采样 + 混缩）
        assert_eq!(decide_ffmpeg(&hi, &req(TranscodeTarget::Mp3), Some(&info)).0, ExportAction::Transcode);
        // 有损源转任意无损目标均拒绝
        let mut lossy = track("mp3", Some(44100), None, Some(320), Some(2), Some(180000));
        lossy.file_path = tmp.to_string_lossy().to_string();
        for t in [TranscodeTarget::Flac, TranscodeTarget::Wav, TranscodeTarget::Alac, TranscodeTarget::Aiff] {
            let (a, code, _) = decide_ffmpeg(&lossy, &req(t), Some(&info));
            assert_eq!(a, ExportAction::Reject, "{t:?}");
            assert_eq!(code, Some(RejectCode::LossyToLossless), "{t:?}");
        }
        // 无损同格式 → 直接复制
        let mut flac = track("flac", Some(44100), Some(16), None, Some(2), Some(180000));
        flac.file_path = tmp.to_string_lossy().to_string();
        assert_eq!(decide_ffmpeg(&flac, &req(TranscodeTarget::Flac), Some(&info)).0, ExportAction::Copy);
        let mut aiff = track("aiff", Some(44100), Some(16), None, Some(2), Some(180000));
        aiff.file_path = tmp.to_string_lossy().to_string();
        assert_eq!(decide_ffmpeg(&aiff, &req(TranscodeTarget::Aiff), Some(&info)).0, ExportAction::Copy);
        // 有损同格式低码率：关开关拒绝（通用 low_bitrate）、开开关复制
        let mut low = track("mp3", Some(44100), None, Some(128), Some(2), Some(180000));
        low.file_path = tmp.to_string_lossy().to_string();
        let mut r = req(TranscodeTarget::Mp3);
        r.bitrate_kbps = 192;
        r.copy_low_bitrate_mp3 = false;
        let (a, code, _) = decide_ffmpeg(&low, &r, Some(&info));
        assert_eq!(a, ExportAction::Reject);
        assert_eq!(code, Some(RejectCode::LowBitrate));
        assert_eq!(serde_json::to_string(&RejectCode::LowBitrate).unwrap(), "\"low_bitrate\"");
        r.copy_low_bitrate_mp3 = true;
        assert_eq!(decide_ffmpeg(&low, &r, Some(&info)).0, ExportAction::Copy);
        let mut wma = track("wma", Some(44100), None, Some(128), Some(2), Some(180000));
        wma.file_path = tmp.to_string_lossy().to_string();
        let mut rw = req(TranscodeTarget::Wma);
        rw.bitrate_kbps = 192;
        rw.copy_low_bitrate_mp3 = false;
        assert_eq!(decide_ffmpeg(&wma, &rw, Some(&info)).1, Some(RejectCode::LowBitrate));
        // 编码器缺失 → encoder_missing
        let (a, code, _) = decide_ffmpeg(&flac, &req(TranscodeTarget::Opus), Some(&info));
        assert_eq!(a, ExportAction::Reject);
        assert_eq!(code, Some(RejectCode::EncoderMissing));
        // 源文件不存在 → track_missing
        let mut ghost = flac.clone();
        ghost.file_path = "D:/no/such/file.flac".into();
        let (a, code, _) = decide_ffmpeg(&ghost, &req(TranscodeTarget::Mp3), Some(&info));
        assert_eq!(a, ExportAction::Reject);
        assert_eq!(code, Some(RejectCode::TrackMissing));
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn transcode_embeds_lyrics_from_sidecar() {
        let dir = std::env::temp_dir().join(format!("mt-transcode-lyrics-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("tone.wav");
        write_test_wav(&src, 44100, 2, 0.2);
        std::fs::write(dir.join("tone.lrc"), "[00:01.00]测试歌词文本").unwrap();
        let mut tr = track("wav", Some(44100), Some(16), None, Some(2), Some(200));
        tr.file_path = src.to_string_lossy().to_string();
        let flac = dir.join("out.flac");
        transcode_file(&src, &flac, &req(TranscodeTarget::Flac), &tr).unwrap();
        let text = crate::lyrics::extract_embedded(&flac).unwrap_or_default();
        assert!(text.contains("测试歌词文本"), "FLAC 应内嵌歌词，实得：{text:?}");
        let mp3 = dir.join("out.mp3");
        transcode_file(&src, &mp3, &req(TranscodeTarget::Mp3), &tr).unwrap();
        let text = crate::lyrics::extract_embedded(&mp3).unwrap_or_default();
        assert!(text.contains("测试歌词文本"), "MP3 应内嵌 USLT 歌词，实得：{text:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sample_conversions_are_clamped() {
        assert_eq!(f32_to_i16(2.0), 32767);
        assert_eq!(f32_to_i16(-2.0), -32768);
        assert_eq!(f32_to_i24(2.0), 8_388_607);
        assert_eq!(f32_to_i24(-2.0), -8_388_608);
    }
}
