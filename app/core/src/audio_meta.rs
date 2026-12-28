// SPDX-License-Identifier: GPL-3.0
//! 音频元数据采集（lofty，纯 Rust）。对应 docs/03 §5。
//! 抽取采样率/位深/码率/声道/时长，并尽力提取内嵌专辑封面。
use crate::Result;
use lofty::config::ParseOptions;
use lofty::file::{FileType, TaggedFile};
use lofty::prelude::*;
use lofty::probe::Probe;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct AudioMeta {
    /// 入库登记的格式：优先取 lofty 探测到的真实容器类型（见 `real_format`），
    /// 仅当探测不到时回退到文件扩展名。解决「MP3 内容改名 .flac 被错标无损」。
    pub format: String,
    /// lofty 按内容探测到的真实容器类型映射的扩展名；与文件后缀可能不同。
    /// Copy/Move 归位时用它拼目标文件名，避免沿用错误的扩展名。
    pub real_format: Option<String>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub bitrate: Option<u32>,
    pub channels: Option<u8>,
    pub duration_ms: Option<u64>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// #28：曲级流派 / 发行年份（来自音频标签）。`genre` 为 None 表示「标签无此字段」；
    /// 入库时统一写成空串以标记「已尝试抽取」，供扫描增量门控区分从未抽取的旧记录。
    pub genre: Option<String>,
    pub year: Option<i64>,
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// 把 lofty 按内容探测到的容器类型映射为规范扩展名。
/// FileType 无 Display，且是 `#[non_exhaustive]`，必须带 `_` 兜底；
/// Custom（自定义 resolver）沿用调用方传入的文件后缀。
fn file_type_ext(ft: &FileType, fallback_ext: &str) -> String {
    let ext = match ft {
        FileType::Aac => "aac",
        FileType::Aiff => "aiff",
        FileType::Ape => "ape",
        FileType::Flac => "flac",
        FileType::Mpeg => "mp3",
        FileType::Mp4 => "m4a",
        FileType::Mpc => "mpc",
        FileType::Opus => "opus",
        FileType::Vorbis => "ogg",
        FileType::Speex => "spx",
        FileType::Wav => "wav",
        FileType::WavPack => "wv",
        FileType::Custom(_) => fallback_ext,
        _ => fallback_ext,
    };
    ext.to_ascii_lowercase()
}

/// 读取音频容器与标签；按文件内容识别真实容器，坏标签不阻断整首歌。
///
/// `Probe::open` 只按扩展名猜容器类型，遇到「后缀是 .mp3、内容其实是 FLAC」的文件
/// 会拿 MPEG 解析器读 FLAC，报 `Mpeg: File contains an invalid frame`。
/// 因此两次探测都先 `guess_file_type()` 按魔数识别（识别不出时仍回退扩展名）。
///
/// lofty 0.21 解析 ID3v2 文本帧时不按终止符截断，标签里奇数长度的 UTF-16 帧
/// （FFmpeg 写入的 `Lavf…` 尾部多一个 00 即属此类）会让整次 `read()` 失败，
/// 但音频本体完好。此时降级为只读属性并用 ID3v1 兜底身份字段，仍缺失时再由
/// `derive_names` 从文件名解析身份（不把目录名当歌手）。
pub(crate) fn read_tagged_lenient(path: &Path) -> Result<(TaggedFile, bool)> {
    let first_err = match Probe::open(path)
        .map_err(|e| anyhow::anyhow!("lofty open: {e}"))?
        .guess_file_type()
        .map_err(|e| anyhow::anyhow!("lofty guess: {e}"))?
        .read()
    {
        Ok(tagged) => return Ok((tagged, false)),
        Err(e) => e,
    };
    let props_only = Probe::open(path)
        .map_err(|e| anyhow::anyhow!("lofty open: {e}"))?
        .guess_file_type()
        .map_err(|e| anyhow::anyhow!("lofty guess: {e}"))?
        .options(ParseOptions::new().read_tags(false))
        .read()
        .map_err(|e| anyhow::anyhow!("lofty read (properties only): {e}"))?;
    // 只在降级成功时打诊断：彻底坏掉的文件由调用方报一条「导入失败」即可，
    // 否则会先误报「标签解析失败，仅读取音频属性」再报失败，误导排查方向。
    eprintln!("标签解析失败，仅读取音频属性 {}：{first_err}", path.display());
    Ok((props_only, true))
}

/// 降级读取时 lofty 不再返回任何 tag；MP3 尾部 128 字节 ID3v1 仍可兜底身份字段。
/// 只取标题/歌手/专辑（流派索引与年份常为默认值，不据此写库）。
fn id3v1_fallback(path: &Path) -> Option<(String, String, String)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    if f.metadata().ok()?.len() < 128 {
        return None;
    }
    f.seek(SeekFrom::End(-128)).ok()?;
    let mut buf = [0u8; 128];
    f.read_exact(&mut buf).ok()?;
    if &buf[..3] != b"TAG" {
        return None;
    }
    let dec = |range: std::ops::Range<usize>| -> String {
        buf[range]
            .iter()
            .take_while(|&&b| b != 0)
            .map(|&b| b as char)
            .collect()
    };
    let (title, artist, album) = (dec(3..33), dec(33..63), dec(63..93));
    if title.is_empty() && artist.is_empty() && album.is_empty() {
        None
    } else {
        Some((title, artist, album))
    }
}

/// 抽取文件音质元数据与基础标签。
pub fn extract(path: &Path) -> Result<AudioMeta> {
    let mut meta = AudioMeta {
        format: ext_of(path),
        ..Default::default()
    };
    let (tagged, degraded) = read_tagged_lenient(path)?;
    // 按内容探测真实容器类型：修正「扩展名与内容不符」导致的格式/质量档误判。
    // 探测失败或未知容器时沿用扩展名（meta.format 初始值），保持向后兼容。
    let detected = file_type_ext(&tagged.file_type(), &meta.format);
    if !detected.is_empty() {
        meta.real_format = Some(detected.clone());
        meta.format = detected;
    }
    let props = tagged.properties();
    meta.sample_rate = props.sample_rate();
    meta.channels = props.channels();
    meta.duration_ms = Some(props.duration().as_millis() as u64);
    meta.bit_depth = props.bit_depth().map(|v| v as u8);
    meta.bitrate = props.audio_bitrate().map(|v| v as u32);

    for tag in tagged.tags() {
        if meta.title.is_none() {
            meta.title = tag.get_string(&ItemKey::TrackTitle).map(str::to_string);
        }
        if meta.artist.is_none() {
            meta.artist = tag.get_string(&ItemKey::TrackArtist).map(str::to_string);
        }
        if meta.album.is_none() {
            meta.album = tag.get_string(&ItemKey::AlbumTitle).map(str::to_string);
        }
        // #28：流派 / 年份。年份优先用 lofty 的 year()（数值），再回退 Year /
        // RecordingDate 文本的前四位（ID3v2 TDRC 常形如 "2021-05-01"）。
        if meta.genre.is_none() {
            meta.genre = tag
                .get_string(&ItemKey::Genre)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
        }
        if meta.year.is_none() {
            meta.year = tag.year().map(|v| v as i64).or_else(|| {
                tag.get_string(&ItemKey::Year)
                    .or_else(|| tag.get_string(&ItemKey::RecordingDate))
                    .and_then(|s| {
                        let head: String = s.trim().chars().take(4).collect();
                        head.parse::<i64>().ok()
                    })
            });
        }
        if meta.title.is_some()
            && meta.artist.is_some()
            && meta.album.is_some()
            && meta.genre.is_some()
            && meta.year.is_some()
        {
            break;
        }
    }
    if degraded {
        if let Some((title, artist, album)) = id3v1_fallback(path) {
            if meta.title.is_none() {
                meta.title = Some(title);
            }
            if meta.artist.is_none() {
                meta.artist = Some(artist);
            }
            if meta.album.is_none() {
                meta.album = Some(album);
            }
        }
    }
    Ok(meta)
}

/// 提取内嵌专辑封面（APIC）。失败/无封面返回 None。
pub fn extract_cover(path: &Path) -> Option<Vec<u8>> {
    let tagged = Probe::open(path).ok()?.read().ok()?;
    for tag in tagged.tags() {
        if let Some(pic) = tag.pictures().first() {
            return Some(pic.data().to_vec());
        }
    }
    None
}

/// 质量层级启发式（用于升级判定 / 展示）：无损容器优先，高解析需 24bit 且 ≥96kHz；
/// 有损格式只按码率分档，封顶 exhigh，不再冒充无损。
pub fn quality_tier_of(meta: &AudioMeta) -> String {
    quality_tier_from_parts(&meta.format, meta.sample_rate, meta.bit_depth, meta.bitrate)
}

/// 纯函数版：供存量回填（只有 DB 列、无 AudioMeta 对象）复用，口径与 quality_tier_of 完全一致。
/// 码率单位是 kbps（lofty audio_bitrate 的口径），采样率 Hz，位深 bit。
pub fn quality_tier_from_parts(
    format: &str,
    sample_rate: Option<u32>,
    bit_depth: Option<u8>,
    bitrate: Option<u32>,
) -> String {
    let fmt = format.trim().to_ascii_lowercase();
    let lossless_container = matches!(
        fmt.as_str(),
        "flac" | "alac" | "ape" | "wav" | "wave" | "aiff" | "aif" | "wv" | "wavpack"
    );
    // MP3/AAC/OGG 等 lofty 不给位深；有位深即视为无损（含 MP4 容器里的 ALAC）。
    if lossless_container || bit_depth.is_some() {
        // JAS Hi-Res Audio（PCM）口径：≥96kHz/24bit；24bit/44.1kHz 仍只算无损。
        if bit_depth.unwrap_or(0) >= 24 && sample_rate.unwrap_or(0) >= 96_000 {
            return "hires".to_string();
        }
        return "lossless".to_string();
    }
    match bitrate {
        Some(br) if br < 128 => "standard".to_string(),
        Some(br) if br < 192 => "higher".to_string(),
        Some(_) => "exhigh".to_string(),
        None => "standard".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::file_type_ext;
    use super::quality_tier_from_parts as tier;
    use lofty::file::FileType;

    #[test]
    fn file_type_maps_to_canonical_extension() {
        assert_eq!(file_type_ext(&FileType::Mpeg, "flac"), "mp3");
        assert_eq!(file_type_ext(&FileType::Flac, "mp3"), "flac");
        assert_eq!(file_type_ext(&FileType::Mp4, "aac"), "m4a");
        assert_eq!(file_type_ext(&FileType::Vorbis, "mp3"), "ogg");
        assert_eq!(file_type_ext(&FileType::Opus, "ogg"), "opus");
        assert_eq!(file_type_ext(&FileType::Wav, "flac"), "wav");
        assert_eq!(file_type_ext(&FileType::WavPack, "wav"), "wv");
        assert_eq!(file_type_ext(&FileType::Aiff, "wav"), "aiff");
        // Custom / 未知回退到传入后缀，不凭空造扩展名。
        assert_eq!(file_type_ext(&FileType::Custom("wat"), "xyz"), "xyz");
        assert_eq!(file_type_ext(&FileType::Mpeg, ""), "mp3");
    }

    #[test]
    fn quality_tier_uses_strict_hires_and_lossless_containers() {
        assert_eq!(tier("flac", Some(96000), Some(24), Some(1411)), "hires");
        assert_eq!(tier("flac", Some(192000), Some(24), None), "hires");
        assert_eq!(tier("flac", Some(44100), Some(24), Some(1411)), "lossless");
        assert_eq!(tier("flac", Some(44100), Some(16), None), "lossless");
        assert_eq!(tier("m4a", Some(44100), Some(16), None), "lossless");
    }

    #[test]
    fn quality_tier_never_labels_lossy_as_lossless() {
        assert_eq!(tier("mp3", Some(44100), None, Some(320)), "exhigh");
        assert_eq!(tier("mp3", Some(44100), None, Some(192)), "exhigh");
        assert_eq!(tier("mp3", Some(44100), None, Some(128)), "higher");
        assert_eq!(tier("mp3", Some(44100), None, Some(96)), "standard");
        assert_eq!(tier("ogg", Some(44100), None, None), "standard");
    }

    #[test]
    fn flac_content_with_mp3_extension_is_detected_by_magic() {
        // 复现「后缀 .mp3、内容 fLaC」：Probe::open 按扩展名会当 MPEG 解析并报
        // "Mpeg: File contains an invalid frame"，按魔数探测后应正常识别为 FLAC。
        let mut bytes = b"fLaC".to_vec();
        bytes.extend_from_slice(&[0x00, 0x00, 0x00, 0x22]); // STREAMINFO, 34 字节
        let mut si = [0u8; 34];
        si[0..2].copy_from_slice(&4096u16.to_be_bytes());
        si[2..4].copy_from_slice(&4096u16.to_be_bytes());
        // 44.1kHz / 2ch / 16bit / 总采样数 0
        let packed = (44100u64 << 44) | (1u64 << 41) | (15u64 << 36);
        si[10..18].copy_from_slice(&packed.to_be_bytes());
        bytes.extend_from_slice(&si);
        let mut vc = Vec::new();
        vc.extend_from_slice(&4u32.to_le_bytes());
        vc.extend_from_slice(b"test");
        vc.extend_from_slice(&1u32.to_le_bytes());
        let comment = "TITLE=飞行日记".as_bytes();
        vc.extend_from_slice(&(comment.len() as u32).to_le_bytes());
        vc.extend_from_slice(comment);
        bytes.push(0x84); // VORBIS_COMMENT，最后一块
        bytes.extend_from_slice(&(vc.len() as u32).to_be_bytes()[1..4]);
        bytes.extend_from_slice(&vc);

        let dir = std::env::temp_dir().join(format!("mt-flac-as-mp3-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("mislabeled.mp3");
        std::fs::write(&path, &bytes).unwrap();
        let meta = super::extract(&path).expect("FLAC 内容不应因 .mp3 后缀失败");
        assert_eq!(meta.format, "flac");
        assert_eq!(meta.real_format.as_deref(), Some("flac"));
        assert_eq!(meta.sample_rate, Some(44100));
        assert_eq!(meta.title.as_deref(), Some("飞行日记"));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn odd_length_utf16_tag_degrades_but_keeps_audio_and_id3v1() {
        // 复现 FFmpeg 写入的坏 ID3v2 TSSE 帧：尾部多一个 00 → 31 字节 UTF-16（奇数）。
        let text: [u8; 32] = [
            0x01, 0xFE, 0xFF, 0x00, 0x4C, 0x00, 0x61, 0x00, 0x76, 0x00, 0x66, 0x00, 0x35,
            0x00, 0x38, 0x00, 0x2E, 0x00, 0x37, 0x00, 0x36, 0x00, 0x2E, 0x00, 0x31, 0x00,
            0x30, 0x00, 0x30, 0x00, 0x00, 0x00,
        ];
        let mut bytes = b"ID3\x03\x00\x00".to_vec();
        let tag_size = 10 + text.len();
        bytes.extend_from_slice(&[
            ((tag_size >> 21) & 0x7F) as u8,
            ((tag_size >> 14) & 0x7F) as u8,
            ((tag_size >> 7) & 0x7F) as u8,
            (tag_size & 0x7F) as u8,
        ]);
        bytes.extend_from_slice(b"TSSE");
        bytes.extend_from_slice(&(text.len() as u32).to_be_bytes());
        bytes.extend_from_slice(&[0, 0]);
        bytes.extend_from_slice(&text);
        // MPEG1 Layer III 128kbps 44.1kHz joint stereo，每帧 417 字节。
        for _ in 0..4 {
            bytes.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x64]);
            bytes.extend(std::iter::repeat(0u8).take(413));
        }
        let mut v1 = [0u8; 128];
        v1[..3].copy_from_slice(b"TAG");
        v1[3..8].copy_from_slice(b"TITLE");
        v1[33..39].copy_from_slice(b"ARTIST");
        v1[63..68].copy_from_slice(b"ALBUM");
        bytes.extend_from_slice(&v1);

        let dir = std::env::temp_dir().join(format!("mt-badtag-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("bad-tag.mp3");
        std::fs::write(&path, &bytes).unwrap();
        let meta = super::extract(&path).expect("坏标签不应阻断元数据抽取");
        assert_eq!(meta.format, "mp3");
        assert!(meta.duration_ms.is_some(), "音频属性应保留");
        assert_eq!(meta.title.as_deref(), Some("TITLE"));
        assert_eq!(meta.artist.as_deref(), Some("ARTIST"));
        assert_eq!(meta.album.as_deref(), Some("ALBUM"));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
    }
}
