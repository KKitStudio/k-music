// SPDX-License-Identifier: GPL-3.0
//! 歌曲信息编辑（内置，lofty 通用 Tag 读-改-写，零新增依赖）。
//!
//! 权威源是音频文件标签，DB 只是同步缓存。写路径遵循：
//! 严格读兜底（坏标签拒写）→ 事务型临时备份 → 原地写 → 回读校验 → 成功即删备份，
//! 任一步失败从备份恢复原文件与原 mtime，DB 完全不动。
use crate::Result;
use anyhow::bail;
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::prelude::*;
use lofty::tag::{ItemKey, Tag, TagType};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// 单个文本字段长度上限（字符数），避免写出异常巨大的标签帧。
pub const MAX_TEXT_LEN: usize = 200;

/// 从文件真实标签读出的可编辑字段（含 DB 未落列的曲目号 / 碟号）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TagInfo {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub year: Option<u32>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
}

/// 编辑补丁。每个字段 Some 表示参与修改，Some("") 表示清空该字段；None 表示不动。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TagPatch {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub year: Option<String>,
    pub track: Option<String>,
    pub disc: Option<String>,
}

/// 写标签成功后的权威结果，供 DB 同步与下游联动使用。
pub struct TagWriteOutcome {
    pub info: TagInfo,
    pub file_size: i64,
    pub file_mtime: i64,
    pub has_lyrics: bool,
}

fn first_string(tags: &[Tag], key: &ItemKey) -> String {
    tags.iter()
        .find_map(|t| t.get_string(key))
        .unwrap_or("")
        .trim()
        .to_string()
}

fn parse_number_prefix(s: &str) -> Option<u32> {
    s.trim()
        .split('/')
        .next()
        .and_then(|x| x.trim().parse::<u32>().ok())
        .filter(|&v| v > 0)
}

fn first_number(tags: &[Tag], key: &ItemKey, getter: impl Fn(&Tag) -> Option<u32>) -> Option<u32> {
    getter(tags.first()?).or_else(|| {
        tags.iter()
            .find_map(|t| t.get_string(key).and_then(parse_number_prefix))
    })
}

/// 从 lofty Tag 列表汇总可编辑字段，读法与 audio_meta::extract 保持一致。
pub fn tag_info_from_tags(tags: &[Tag]) -> TagInfo {
    let year = tags.first().and_then(|t| {
        t.year().or_else(|| {
            t.get_string(&ItemKey::Year)
                .or_else(|| t.get_string(&ItemKey::RecordingDate))
                .and_then(|s| {
                    let head: String = s.trim().chars().take(4).collect();
                    head.parse::<u32>().ok().filter(|&v| v > 0)
                })
        })
    });
    TagInfo {
        title: first_string(tags, &ItemKey::TrackTitle),
        artist: first_string(tags, &ItemKey::TrackArtist),
        album: first_string(tags, &ItemKey::AlbumTitle),
        genre: first_string(tags, &ItemKey::Genre),
        year,
        track: first_number(tags, &ItemKey::TrackNumber, |t| t.track()),
        disc: first_number(tags, &ItemKey::DiscNumber, |t| t.disk()),
    }
}

/// 读取文件真实标签。标签损坏（lenient 降级）时拒绝，避免把半残标签展示为可编辑。
pub fn read_tags(path: &Path) -> Result<TagInfo> {
    let (tagged, degraded) = crate::audio_meta::read_tagged_lenient(path)?;
    if degraded {
        bail!("标签解析失败，为避免损坏文件已拒绝编辑");
    }
    Ok(tag_info_from_tags(tagged.tags()))
}

fn apply_text(tag: &mut Tag, key: &ItemKey, val: &Option<String>) {
    if let Some(s) = val {
        let s = s.trim();
        if s.is_empty() {
            tag.remove_key(key);
        } else {
            tag.insert_text(key.clone(), s.to_string());
        }
    }
}

fn apply_patch(tag: &mut Tag, patch: &TagPatch) {
    apply_text(tag, &ItemKey::TrackTitle, &patch.title);
    apply_text(tag, &ItemKey::TrackArtist, &patch.artist);
    apply_text(tag, &ItemKey::AlbumTitle, &patch.album);
    apply_text(tag, &ItemKey::Genre, &patch.genre);
    if let Some(s) = patch.year.as_deref() {
        let s = s.trim();
        if s.is_empty() {
            tag.remove_year();
        } else if let Ok(v) = s.parse::<u32>() {
            tag.set_year(v);
        }
    }
    if let Some(s) = patch.track.as_deref() {
        let s = s.trim();
        if s.is_empty() {
            tag.remove_track();
        } else if let Ok(v) = s.parse::<u32>() {
            tag.set_track(v);
        }
    }
    if let Some(s) = patch.disc.as_deref() {
        let s = s.trim();
        if s.is_empty() {
            tag.remove_disk();
        } else if let Ok(v) = s.parse::<u32>() {
            tag.set_disk(v);
        }
    }
}

fn validate_patch(patch: &TagPatch) -> Result<()> {
    let fields: [(&str, &Option<String>); 4] = [
        ("歌名", &patch.title),
        ("歌手", &patch.artist),
        ("专辑", &patch.album),
        ("流派", &patch.genre),
    ];
    for (label, val) in fields {
        if let Some(s) = val {
            let s = s.trim();
            if s.chars().count() > MAX_TEXT_LEN {
                bail!("{label}不能超过 {MAX_TEXT_LEN} 个字符");
            }
            if label == "歌名" && s.is_empty() {
                bail!("歌名不能为空");
            }
        }
    }
    if let Some(s) = patch.year.as_deref() {
        let s = s.trim();
        if !s.is_empty() && !(s.len() == 4 && s.chars().all(|c| c.is_ascii_digit())) {
            bail!("年份须为 4 位数字");
        }
    }
    for (label, s) in [("曲目号", &patch.track), ("碟号", &patch.disc)] {
        if let Some(s) = s.as_deref() {
            let s = s.trim();
            if !s.is_empty()
                && (!s.chars().all(|c| c.is_ascii_digit()) || s.parse::<u32>().unwrap_or(9999) > 999)
            {
                bail!("{label}须为 0~999 的整数");
            }
        }
    }
    Ok(())
}

/// lofty 0.21.1 的 FLAC 写路径（flac/write.rs:127）把「块长度」当文件偏移去改
/// last-block 标志，且 preferred_padding=0 时根本不写该标志，导致写出的 FLAC
/// 元数据链断裂、回读失败。此处只修补 FLAC 规范的 metadata 块末位，其余序列化仍由 lofty 完成。
pub(crate) fn fix_flac_last_block(path: &Path) -> Result<()> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
    let len = f.metadata()?.len();
    let mut magic = [0u8; 4];
    f.seek(SeekFrom::Start(0))?;
    f.read_exact(&mut magic)?;
    if &magic != b"fLaC" {
        bail!("不是 FLAC 文件");
    }
    let mut blocks: Vec<(u64, u8, u8)> = Vec::new();
    let mut offset = 4u64;
    for _ in 0..64 {
        if offset + 4 > len {
            break;
        }
        let mut hdr = [0u8; 4];
        f.seek(SeekFrom::Start(offset))?;
        f.read_exact(&mut hdr)?;
        let size = ((hdr[1] as u64) << 16) | ((hdr[2] as u64) << 8) | (hdr[3] as u64);
        if offset + 4 + size > len {
            bail!("FLAC metadata 块越界");
        }
        let is_last = (hdr[0] & 0x80) != 0;
        blocks.push((offset, hdr[0] & 0x7F, is_last as u8));
        offset += 4 + size;
        if is_last {
            break;
        }
    }
    if blocks.is_empty() {
        bail!("FLAC metadata 块缺失");
    }
    let last = blocks.len() - 1;
    for (i, (off, ty, _)) in blocks.iter().enumerate() {
        let byte = if i == last { *ty | 0x80 } else { *ty };
        f.seek(SeekFrom::Start(*off))?;
        f.write_all(&[byte])?;
    }
    Ok(())
}

/// lofty 的 MPEG 写路径不会截断文件尾的旧 ID3v1 块，需显式剥离，
/// 否则部分读取路径（含 audio_meta 的 ID3v1 兜底）会拿到旧身份。
pub(crate) fn strip_id3v1(path: &Path) -> Result<()> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
    let len = f.metadata()?.len();
    if len < 128 {
        return Ok(());
    }
    f.seek(SeekFrom::End(-128))?;
    let mut buf = [0u8; 128];
    f.read_exact(&mut buf)?;
    if &buf[..3] == b"TAG" {
        f.set_len(len - 128)?;
    }
    Ok(())
}

fn restore_backup(path: &Path, backup: &Path, old_mtime: i64) {
    if std::fs::copy(backup, path).is_ok() && old_mtime > 0 {
        if let Ok(f) = std::fs::File::open(path) {
            let _ = f.set_modified(UNIX_EPOCH + Duration::from_secs(old_mtime as u64));
        }
    }
}

/// 写入标签。返回写后的权威标签与新 stat；失败时原文件与 DB 均保持不变。
pub fn write_tags(path: &Path, patch: &TagPatch, backup_dir: &Path) -> Result<TagWriteOutcome> {
    validate_patch(patch)?;
    let (mut tagged, degraded) = crate::audio_meta::read_tagged_lenient(path)?;
    if degraded {
        bail!("标签解析失败，为避免损坏文件已拒绝写入");
    }
    let md = std::fs::metadata(path)?;
    let old_mtime = crate::library::metadata_mtime_secs(&md);

    // 事务型临时备份：写前留一份，成功即删；失败用于恢复原文件与原 mtime。
    std::fs::create_dir_all(backup_dir)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let backup = backup_dir.join(format!("edit-{}-{}.bak", std::process::id(), nanos));
    std::fs::copy(path, &backup)?;

    let written = (|| -> Result<TagInfo> {
        // 清理旧 ID3v1：30 字节定长帧写不下中文/长字段，留着会让部分读取路径拿到旧身份。
        tagged.remove(TagType::Id3v1);
        // 移除旧 tag 后必须保证存在主 tag，否则 TaggedFile::save_to 无 tag 可写。
        let primary = tagged.primary_tag_type();
        if tagged.tag(primary).is_none() {
            tagged.insert_tag(Tag::new(primary));
        }
        if let Some(tag) = tagged.tag_mut(primary) {
            apply_patch(tag, patch);
        }
        // lofty 0.21.1 的 FLAC 写路径在 preferred_padding 非 0 时以块长度当文件偏移
        // 修改 last-block 标志（flac/write.rs:127），对无 PADDING 的文件可能越界或写错位置；
        // 禁用新增 padding 后由 create_comment_block 正常重写 VORBIS_COMMENT 块。
        let opts = if tagged.file_type() == FileType::Flac {
            WriteOptions::new().preferred_padding(0)
        } else {
            WriteOptions::default()
        };
        tagged
            .save_to_path(path, opts)
            .map_err(|e| anyhow::anyhow!("写入标签失败：{e}"))?;
        match tagged.file_type() {
            FileType::Flac => fix_flac_last_block(path)?,
            FileType::Mpeg => strip_id3v1(path)?,
            _ => {}
        }
        // 写后回读校验：确认关键字段与期望一致，防止静默写坏。
        let info = read_tags(path)?;
        if let Some(ref s) = patch.title {
            if info.title != s.trim() {
                bail!("写后校验失败：歌名未生效（读到 {}）", info.title);
            }
        }
        if let Some(ref s) = patch.artist {
            if info.artist != s.trim() {
                bail!("写后校验失败：歌手未生效（读到 {}）", info.artist);
            }
        }
        if let Some(ref s) = patch.album {
            if info.album != s.trim() {
                bail!("写后校验失败：专辑未生效（读到 {}）", info.album);
            }
        }
        Ok(info)
    })();

    match written {
        Ok(info) => {
            let _ = std::fs::remove_file(&backup);
            let md = std::fs::metadata(path)?;
            Ok(TagWriteOutcome {
                info,
                file_size: md.len() as i64,
                file_mtime: crate::library::metadata_mtime_secs(&md),
                has_lyrics: crate::lyrics::has_lyrics_fast(path),
            })
        }
        Err(e) => {
            restore_backup(path, &backup, old_mtime);
            let _ = std::fs::remove_file(&backup);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backup_dir(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("mt-tags-test-{}-{tag}", std::process::id()))
    }

    /// 构造最小可写 FLAC（STREAMINFO + VORBIS_COMMENT），与 audio_meta 测试同口径。
    fn minimal_flac(title: &str) -> Vec<u8> {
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
        let comment = format!("TITLE={title}").into_bytes();
        vc.extend_from_slice(&(comment.len() as u32).to_le_bytes());
        vc.extend_from_slice(&comment);
        bytes.push(0x84);
        bytes.extend_from_slice(&(vc.len() as u32).to_be_bytes()[1..4]);
        bytes.extend_from_slice(&vc);
        bytes
    }

    #[test]
    fn flac_roundtrip_chinese_fields_and_clear() {
        let dir = backup_dir("flac");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.flac");
        std::fs::write(&path, minimal_flac("旧歌名")).unwrap();
        let patch = TagPatch {
            title: Some("飞行日记".into()),
            artist: Some("张三".into()),
            album: Some("夜晚".into()),
            genre: Some("民谣".into()),
            year: Some("2021".into()),
            track: Some("3".into()),
            disc: Some("1".into()),
        };
        let out = write_tags(&path, &patch, &dir.join("bak")).unwrap();
        assert_eq!(out.info.title, "飞行日记");
        assert_eq!(out.info.artist, "张三");
        assert_eq!(out.info.album, "夜晚");
        assert_eq!(out.info.genre, "民谣");
        assert_eq!(out.info.year, Some(2021));
        assert_eq!(out.info.track, Some(3));
        assert_eq!(out.info.disc, Some(1));
        assert_eq!(out.file_size, std::fs::metadata(&path).unwrap().len() as i64);
        let reread = read_tags(&path).unwrap();
        assert_eq!(reread.title, "飞行日记");
        assert_eq!(std::fs::read_dir(dir.join("bak")).unwrap().count(), 0);
        let clear = TagPatch { genre: Some(String::new()), ..Default::default() };
        let out2 = write_tags(&path, &clear, &dir.join("bak")).unwrap();
        assert_eq!(out2.info.genre, "");
        assert_eq!(out2.info.title, "飞行日记");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_empty_title_and_invalid_numbers_without_touching_file() {
        let dir = backup_dir("validate");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.flac");
        std::fs::write(&path, minimal_flac("原歌名")).unwrap();
        let before = std::fs::read(&path).unwrap();
        for patch in [
            TagPatch { title: Some("  ".into()), ..Default::default() },
            TagPatch { year: Some("20a1".into()), ..Default::default() },
            TagPatch { track: Some("1000".into()), ..Default::default() },
            TagPatch { title: Some("字".repeat(201)), ..Default::default() },
        ] {
            assert!(write_tags(&path, &patch, &dir.join("bak")).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), before, "校验失败不得改动文件");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn degraded_bad_tag_is_refused_for_write() {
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
        for _ in 0..4 {
            bytes.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x64]);
            bytes.extend(std::iter::repeat(0u8).take(413));
        }
        let mut v1 = [0u8; 128];
        v1[..3].copy_from_slice(b"TAG");
        v1[3..8].copy_from_slice(b"TITLE");
        bytes.extend_from_slice(&v1);

        let dir = backup_dir("degraded");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bad.mp3");
        std::fs::write(&path, &bytes).unwrap();
        let patch = TagPatch { title: Some("新歌名".into()), ..Default::default() };
        assert!(write_tags(&path, &patch, &dir.join("bak")).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes, "坏标签文件必须原样不动");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mp3_writes_id3v2_and_removes_stale_id3v1() {
        let mut bytes = Vec::new();
        for _ in 0..4 {
            bytes.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x64]);
            bytes.extend(std::iter::repeat(0u8).take(413));
        }
        let mut v1 = [0u8; 128];
        v1[..3].copy_from_slice(b"TAG");
        v1[3..6].copy_from_slice(b"OLD");
        v1[33..36].copy_from_slice(b"OLD");
        bytes.extend_from_slice(&v1);

        let dir = backup_dir("mp3");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.mp3");
        std::fs::write(&path, &bytes).unwrap();
        let patch = TagPatch {
            title: Some("新歌名".into()),
            artist: Some("新歌手".into()),
            year: Some("2024".into()),
            track: Some("7".into()),
            ..Default::default()
        };
        let out = write_tags(&path, &patch, &dir.join("bak")).unwrap();
        assert_eq!(out.info.title, "新歌名");
        assert_eq!(out.info.artist, "新歌手");
        assert_eq!(out.info.year, Some(2024));
        assert_eq!(out.info.track, Some(7));
        let after = std::fs::read(&path).unwrap();
        assert!(after.starts_with(b"ID3"), "MP3 应写 ID3v2");
        let tail = &after[after.len().saturating_sub(128)..];
        assert!(&tail[..3] != b"TAG", "旧 ID3v1 应被清理");
        assert_eq!(crate::audio_meta::extract(&path).unwrap().title.as_deref(), Some("新歌名"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
