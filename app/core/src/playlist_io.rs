// SPDX-License-Identifier: GPL-3.0
//! 播放列表导入导出（FR-20，格式方案 A）。
//!
//! **DB 是运行时唯一权威**，文件只在导入 / 导出时存在，不做双写：
//! - `.json`：内部无损备份（含 local_id / file_path / position / 时间字段），**可回读**；
//! - `.m3u8`：UTF-8 Extended M3U（`#EXTM3U` / `#EXTINF`，**不是 HLS 清单**），
//!   单向投影、**不回读**，仅给外部播放器 / 网易云本地导出文件做交换。
//!
//! 导入侧：外部文件没有 local_id，按「相对路径 → 绝对路径 → 文件名+艺人 → 标签」匹配；
//! 去重 ① `local_id` 级、② 内容级「文件名 + 艺人 + 时长」，**都发生在写 DB 之前**，
//! DB 主键 `(playlist_id, local_id)` + `INSERT OR IGNORE` 是最后一道兜底。

use crate::Result;
use crate::db::PlaylistItemView;
use anyhow::bail;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const BACKUP_FORMAT: &str = "kqk-playlist";
pub const BACKUP_VERSION: u32 = 1;

// ============================================================
// 导出：DB → JSON 备份 + M3U8 投影
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupTrack {
    pub position: i64,
    pub local_id: i64,
    pub name: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<i64>,
    pub format: Option<String>,
    pub quality_tier: Option<String>,
    pub file_size: i64,
    /// 相对曲库根的路径（换机器后仍可凭文件名 + 艺人重匹配）。
    pub file_path: String,
    pub imported_at: Option<i64>,
    pub created_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaylistBackup {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub library_name: String,
    /// 导出时刻（UNIX 毫秒）。
    pub exported_at: i64,
    pub tracks: Vec<BackupTrack>,
}

/// 把绝对路径转成相对曲库根、统一用 `/` 分隔；不在曲库根下时退化为绝对路径。
pub fn relative_path(root: &Path, full: &Path) -> String {
    let f = full.to_string_lossy().replace('\\', "/");
    let r = root.to_string_lossy().replace('\\', "/");
    let r = r.trim_end_matches('/');
    if !r.is_empty() && f.to_ascii_lowercase().starts_with(&r.to_ascii_lowercase()) {
        let rest = f[r.len()..].trim_start_matches('/');
        if !rest.is_empty() {
            return rest.to_string();
        }
    }
    f
}

/// 文件名安全化：去掉路径分隔符与 Windows 非法字符，避免导出时路径穿越。
pub fn safe_file_stem(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    // Windows 会规整路径组件尾部的句点与空格，与 config::sanitize_component 同口径。
    let s = s.trim().trim_end_matches(['.', ' ']).to_string();
    if s.is_empty() {
        "playlist".to_string()
    } else {
        s
    }
}

pub fn build_backup(
    name: &str,
    library_name: &str,
    root: &Path,
    tracks: &[PlaylistItemView],
) -> PlaylistBackup {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    PlaylistBackup {
        format: BACKUP_FORMAT.to_string(),
        version: BACKUP_VERSION,
        name: name.to_string(),
        library_name: library_name.to_string(),
        exported_at: now,
        tracks: tracks
            .iter()
            .map(|t| BackupTrack {
                position: t.position,
                local_id: t.local_id,
                name: t.name.clone(),
                artist: t.artist.clone(),
                album: t.album.clone(),
                duration_ms: t.duration_ms,
                format: t.format.clone(),
                quality_tier: t.quality_tier.clone(),
                file_size: t.file_size,
                file_path: relative_path(root, Path::new(&t.file_path)),
                imported_at: t.imported_at,
                created_at: t.created_at,
            })
            .collect(),
    }
}

/// M3U8 单向投影：只有 `#EXTINF` 与相对路径行，元数据有损、绝不回读。
pub fn build_m3u8(name: &str, tracks: &[PlaylistItemView], root: &Path) -> String {
    let mut out = String::from("#EXTM3U\n");
    if !name.trim().is_empty() {
        out.push_str("#PLAYLIST:");
        out.push_str(&name.replace(['\r', '\n'], " "));
        out.push('\n');
    }
    for t in tracks {
        let secs = t.duration_ms.unwrap_or(0) / 1000;
        let artist = t.artist.clone().unwrap_or_default();
        let title = if artist.trim().is_empty() {
            t.name.clone()
        } else {
            format!("{artist} - {}", t.name)
        };
        out.push_str(&format!(
            "#EXTINF:{},{}\n{}\n",
            secs.max(0),
            title.replace(['\r', '\n'], " "),
            relative_path(root, Path::new(&t.file_path)),
        ));
    }
    out
}

// ============================================================
// 导入：外部文件 → 条目 → 匹配 → 去重 → local_id[]
// ============================================================

#[derive(Debug, Clone, Default)]
pub struct ImportEntry {
    pub path: Option<String>,
    pub name: Option<String>,
    pub artist: Option<String>,
    pub duration_ms: Option<i64>,
}

impl ImportEntry {
    fn label(&self) -> String {
        let n = self.name.clone().unwrap_or_default();
        let a = self.artist.clone().unwrap_or_default();
        if n.is_empty() {
            self.path.clone().unwrap_or_else(|| "(空条目)".into())
        } else if a.is_empty() {
            n
        } else {
            format!("{a} - {n}")
        }
    }
}

#[derive(Debug, Default)]
pub struct ParsedPlaylist {
    pub name: Option<String>,
    pub entries: Vec<ImportEntry>,
}

/// 播放列表文本解码：优先 UTF-8（含 BOM），失败回退 GB18030（Windows 记事本另存常见）。
fn decode_text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::GB18030.decode(bytes).0.into_owned(),
    }
}

/// 按扩展名分派解析：M3U8 / JSON / CSV / TXT（`歌名 - 歌手`，网易云歌单导出站格式）。
pub fn parse_file(path: &Path) -> Result<ParsedPlaylist> {
    let bytes = std::fs::read(path)?;
    let text = decode_text(&bytes);
    let text = text.trim_start_matches('\u{feff}'); // UTF-8 BOM 容错
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut parsed = match ext.as_str() {
        "m3u" | "m3u8" => parse_m3u(text),
        "json" => parse_json(text)?,
        "csv" => parse_csv(text),
        "txt" => parse_txt(text),
        _ => bail!("不支持的播放列表格式：.{ext}（支持 .txt / .m3u / .m3u8 / .json / .csv）"),
    };
    if parsed.name.as_deref().unwrap_or("").trim().is_empty() {
        parsed.name = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .filter(|s| !s.trim().is_empty());
    }
    if parsed.entries.is_empty() {
        bail!("播放列表文件里没有可导入的曲目");
    }
    Ok(parsed)
}

/// 按「艺人 - 曲名」切分一次；亦供 `library::derive_names` 解析文件名复用。
pub(crate) fn split_extinf_title(s: &str) -> (Option<String>, Option<String>) {
    // 常见写法「艺人 - 曲名」；没有分隔符时整体当曲名。
    for sep in [" - ", " – ", " — "] {
        if let Some(i) = s.find(sep) {
            return (
                Some(s[..i].trim().to_string()),
                Some(s[i + sep.len()..].trim().to_string()),
            );
        }
    }
    (None, Some(s.trim().to_string()))
}

fn parse_m3u(text: &str) -> ParsedPlaylist {
    let mut out = ParsedPlaylist::default();
    let mut pending: Option<ImportEntry> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#PLAYLIST:") {
            out.name = Some(rest.trim().to_string());
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let mut e = ImportEntry::default();
            if let Some((dur, title)) = rest.split_once(',') {
                if let Ok(secs) = dur.trim().parse::<f64>() {
                    e.duration_ms = Some((secs * 1000.0).round() as i64);
                }
                let (artist, name) = split_extinf_title(title.trim());
                e.artist = artist;
                e.name = name;
            }
            pending = Some(e);
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let mut e = pending.take().unwrap_or_default();
        e.path = Some(line.to_string());
        out.entries.push(e);
    }
    out
}

fn str_field(v: &serde_json::Value, keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Some(s) = v.get(k).and_then(|x| x.as_str()) {
            if !s.trim().is_empty() {
                return Some(s.trim().to_string());
            }
        }
    }
    None
}

fn num_field(v: &serde_json::Value, keys: &[&str]) -> Option<i64> {
    for k in keys {
        if let Some(x) = v.get(k) {
            let n = match x {
                serde_json::Value::Number(n) => n.as_f64(),
                serde_json::Value::String(s) => s.trim().parse::<f64>().ok(),
                _ => None,
            };
            if let Some(n) = n {
                // > 10000 视为毫秒（3 小时的歌才 10800 秒，不会误判）。
                return Some(if n > 10000.0 { n.round() as i64 } else { (n * 1000.0).round() as i64 });
            }
        }
    }
    None
}

fn entry_from_json(v: &serde_json::Value) -> ImportEntry {
    ImportEntry {
        path: str_field(v, &["file_path", "path", "file", "relative_path"]),
        name: str_field(v, &["name", "title", "song", "song_name"]),
        artist: str_field(v, &["artist", "artists", "artist_name", "singer"]),
        duration_ms: num_field(v, &["duration_ms", "duration", "dt"]),
    }
}

fn parse_json(text: &str) -> Result<ParsedPlaylist> {
    let v: serde_json::Value = serde_json::from_str(text)?;
    let mut out = ParsedPlaylist::default();
    if v.is_object() {
        out.name = str_field(&v, &["name", "playlist_name", "title"]);
    }
    let arr = v
        .get("tracks")
        .or_else(|| v.get("songs"))
        .or_else(|| v.get("items"))
        .and_then(|x| x.as_array())
        .or_else(|| v.as_array());
    match arr {
        Some(list) => out.entries = list.iter().map(entry_from_json).collect(),
        None => bail!("JSON 里找不到曲目数组（tracks / songs / items）"),
    }
    Ok(out)
}

/// TXT 歌单（网易云歌单导出站格式）：每行 `歌名 - 歌手`，多歌手用 ` / ` 分隔。
/// 列表名不写在文件里，由 `parse_file` 回退为文件名主名。
fn parse_txt(text: &str) -> ParsedPlaylist {
    let mut out = ParsedPlaylist::default();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let (name, artist) = split_txt_line(line);
        out.entries.push(ImportEntry {
            path: None,
            name: if name.is_empty() { None } else { Some(name) },
            artist,
            duration_ms: None,
        });
    }
    out
}

/// TXT 行按第一个破折号分隔符拆成「歌名」「歌手」；无分隔符时整行当歌名。
fn split_txt_line(s: &str) -> (String, Option<String>) {
    for sep in [" - ", " – ", " — "] {
        if let Some(i) = s.find(sep) {
            let name = s[..i].trim();
            let artist = s[i + sep.len()..].trim();
            return (
                name.to_string(),
                if artist.is_empty() { None } else { Some(artist.to_string()) },
            );
        }
    }
    (s.trim().to_string(), None)
}

fn parse_csv(text: &str) -> ParsedPlaylist {
    let mut out = ParsedPlaylist::default();
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let head = match lines.next() {
        Some(h) => h.split(',').map(|s| s.trim().trim_matches('"').to_ascii_lowercase()).collect::<Vec<_>>(),
        None => return out,
    };
    let col = |names: &[&str]| -> Option<usize> {
        names.iter().find_map(|n| head.iter().position(|h| h == n))
    };
    let i_name = col(&["name", "title", "song", "曲名"]);
    let i_artist = col(&["artist", "artists", "艺人", "歌手"]);
    let i_path = col(&["path", "file", "file_path", "路径"]);
    let i_dur = col(&["duration", "duration_ms", "时长"]);
    for line in lines {
        let cells = line.split(',').map(|s| s.trim().trim_matches('"')).collect::<Vec<_>>();
        out.entries.push(ImportEntry {
            name: i_name.and_then(|i| cells.get(i)).map(|s| s.to_string()).filter(|s| !s.is_empty()),
            artist: i_artist.and_then(|i| cells.get(i)).map(|s| s.to_string()).filter(|s| !s.is_empty()),
            path: i_path.and_then(|i| cells.get(i)).map(|s| s.to_string()).filter(|s| !s.is_empty()),
            duration_ms: i_dur
                .and_then(|i| cells.get(i))
                .and_then(|s| s.parse::<f64>().ok())
                .map(|n| if n > 10000.0 { n as i64 } else { (n * 1000.0) as i64 }),
        });
    }
    out
}

#[derive(Debug, Default, Serialize)]
pub struct ImportReport {
    /// 实际写入列表的曲目数。
    pub matched: usize,
    pub unmatched: Vec<String>,
    /// ① local_id 级重复（保留首次出现位置）。
    pub duplicate_ids: Vec<String>,
    /// ② 内容级重复（文件名 + 艺人 + 时长），逐条列出，不静默丢弃。
    pub content_duplicates: Vec<String>,
    /// 命中多个本地副本：取第一个并报告歧义。
    pub ambiguous: Vec<String>,
}

#[derive(Debug)]
pub struct Resolved {
    pub local_ids: Vec<i64>,
    pub report: ImportReport,
}

#[derive(Debug, Clone)]
struct Candidate {
    local_id: i64,
    name: String,
    artist: String,
    duration_ms: i64,
    file_path: String,
}

fn norm_path(p: &str) -> String {
    p.replace('\\', "/").to_ascii_lowercase()
}

fn basename_stem(p: &str) -> String {
    let name = p.rsplit(['/', '\\']).next().unwrap_or(p);
    let stem = name.rsplit_once('.').map(|(a, _)| a).unwrap_or(name);
    stem.trim().to_ascii_lowercase()
}

fn key2(a: &str, b: &str) -> (String, String) {
    (a.trim().to_ascii_lowercase(), b.trim().to_ascii_lowercase())
}

/// 文本归一化：全角 ASCII → 半角、小写、合并空白（`小美满（童声版）` 与 `小美满(童声版)` 等价）。
fn norm_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for ch in s.chars() {
        let c = match ch {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(ch as u32 - 0xFEE0).unwrap_or(ch),
            '\u{3000}' => ' ',
            _ => ch,
        };
        for lc in c.to_lowercase() {
            if lc.is_whitespace() {
                if !prev_space && !out.is_empty() {
                    out.push(' ');
                    prev_space = true;
                }
            } else {
                out.push(lc);
                prev_space = false;
            }
        }
    }
    out.trim().to_string()
}

/// 歌手拆分为归一化 token 集合：按 `/ 、 , & ; |` 等常见多艺人分隔符拆分；
/// 带括号别名的 token 额外登记括号前的名字（如「好好（张轩睿）」→ 也登记「好好」）。
fn artist_tokens(s: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for part in s.split(|c: char| {
        matches!(c, '/' | '／' | '、' | ',' | '，' | ';' | '；' | '&' | '＆' | '|' | '｜')
    }) {
        let n = norm_text(part);
        if n.is_empty() {
            continue;
        }
        if let Some(base) = n.split('(').next().map(str::trim) {
            if !base.is_empty() {
                out.insert(base.to_string());
            }
        }
        out.insert(n);
    }
    out
}

/// 标签匹配的艺人亲密度：4 集合完全一致 > 3 有交集（交集数越高越前）> 2 本地无艺人或包含关系 > 1 无关。
fn artist_rank(entry_tokens: &HashSet<String>, entry_norm: &str, local: &Candidate) -> (u8, usize) {
    let local_tokens = artist_tokens(&local.artist);
    if local_tokens.is_empty() {
        return (2, 0);
    }
    if !entry_tokens.is_empty() && local_tokens == *entry_tokens {
        return (4, entry_tokens.len());
    }
    let overlap = entry_tokens.iter().filter(|t| local_tokens.contains(*t)).count();
    if overlap > 0 {
        return (3, overlap);
    }
    let ln = norm_text(&local.artist);
    if !entry_norm.is_empty() && !ln.is_empty() && (ln.contains(entry_norm) || entry_norm.contains(&ln)) {
        return (2, 0);
    }
    (1, 0)
}

/// 把外部条目匹配成本地 `local_id[]`，并在**写 DB 之前**完成两级去重。
pub fn resolve(conn: &Connection, root: &Path, parsed: &ParsedPlaylist) -> Result<Resolved> {
    let mut stmt = conn.prepare(
        "SELECT local_id, COALESCE(name,''), COALESCE(artist,''),
                COALESCE(duration_ms,0), file_path
         FROM download_records
         WHERE status='downloaded' AND file_path IS NOT NULL",
    )?;
    let candidates: Vec<Candidate> = stmt
        .query_map([], |r| {
            Ok(Candidate {
                local_id: r.get(0)?,
                name: r.get(1)?,
                artist: r.get(2)?,
                duration_ms: r.get(3)?,
                file_path: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);

    let mut by_path: HashMap<String, Vec<usize>> = HashMap::new();
    let mut by_basename_artist: HashMap<(String, String), Vec<usize>> = HashMap::new();
    let mut by_title: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, c) in candidates.iter().enumerate() {
        by_path.entry(norm_path(&c.file_path)).or_default().push(i);
        by_basename_artist
            .entry(key2(&basename_stem(&c.file_path), &c.artist))
            .or_default()
            .push(i);
        by_title.entry(norm_text(&c.name)).or_default().push(i);
    }

    let root_abs = root.to_string_lossy().replace('\\', "/");
    let mut report = ImportReport::default();
    let mut seen_ids: HashSet<i64> = HashSet::new();
    let mut seen_content: HashMap<String, String> = HashMap::new();
    let mut local_ids: Vec<i64> = Vec::new();

    for e in &parsed.entries {
        let mut hits: Vec<usize> = Vec::new();
        // ① 相对路径 → ② 绝对路径（两者都归一成 DB 里的绝对路径再查）。
        if let Some(p) = e.path.as_deref() {
            let p = p.trim();
            let is_abs = Path::new(p).is_absolute() || p.contains(':');
            let abs = if is_abs {
                p.replace('\\', "/")
            } else {
                format!("{}/{}", root_abs.trim_end_matches('/'), p.replace('\\', "/"))
            };
            if let Some(v) = by_path.get(&norm_path(&abs)) {
                hits = v.clone();
            }
        }
        // ③ 文件名 + 艺人
        if hits.is_empty() {
            if let (Some(p), Some(a)) = (e.path.as_deref(), e.artist.as_deref()) {
                if let Some(v) = by_basename_artist.get(&key2(&basename_stem(p), a)) {
                    hits = v.clone();
                }
            }
        }
        // ④ 标签：曲名归一化相等；有歌手时按艺人集合亲疏排序（完全一致 > 有交集 > 本地无艺人/包含 > 无关），
        //    无歌手或都不相关时退回仅曲名。网易云 TXT 多歌手以「 / 」分隔，本地标签可能只存其中一位。
        if hits.is_empty() {
            if let Some(n) = e.name.as_deref() {
                let nt = norm_text(n);
                if let Some(v) = by_title.get(&nt) {
                    if let Some(a) = e.artist.as_deref() {
                        let entry_tokens = artist_tokens(a);
                        let a_norm = norm_text(a);
                        let mut ranked: Vec<(usize, (u8, usize))> = v
                            .iter()
                            .map(|&i| (i, artist_rank(&entry_tokens, &a_norm, &candidates[i])))
                            .collect();
                        ranked.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
                        hits = ranked.into_iter().map(|(i, _)| i).collect();
                    } else {
                        hits = v.clone();
                    }
                }
            }
        }
        if hits.is_empty() {
            report.unmatched.push(format!("未匹配：「{}」", e.label()));
            continue;
        }
        if hits.len() > 1 {
            report.ambiguous.push(format!(
                "「{}」匹配到 {} 个本地副本，取第一个：{}",
                e.label(),
                hits.len(),
                candidates[hits[0]].file_path
            ));
        }
        let c = &candidates[hits[0]];
        if !seen_ids.insert(c.local_id) {
            report
                .duplicate_ids
                .push(format!("跳过重复曲目「{}」（local_id={}）", e.label(), c.local_id));
            continue;
        }
        // 内容级去重：文件名（去扩展名）+ 艺人 + 时长（秒）。
        let ckey = format!(
            "{}|{}|{}",
            basename_stem(&c.file_path),
            c.artist.trim().to_ascii_lowercase(),
            c.duration_ms / 1000
        );
        if let Some(first) = seen_content.get(&ckey) {
            report.content_duplicates.push(format!(
                "跳过「{}」：与「{}」内容重复（文件名+艺人+时长）；若属不同录音版本请手动加回",
                e.label(),
                first
            ));
            continue;
        }
        seen_content.insert(ckey, e.label());
        local_ids.push(c.local_id);
    }
    report.matched = local_ids.len();
    Ok(Resolved { local_ids, report })
}

/// 供 handler 生成不与现有列表重名的名称：重名时依次追加 ` (2)`、` (3)`…，超长截断主名保住后缀。
pub fn unique_name(conn: &Connection, base: &str) -> Result<String> {
    let base = base.trim().chars().take(crate::db::MAX_PLAYLIST_NAME_CHARS).collect::<String>();
    let base = base.trim();
    if base.is_empty() {
        bail!("导入的播放列表名称为空");
    }
    let exists = |n: &str| -> Result<bool> {
        Ok(conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM playlists WHERE lower(name)=lower(?1))",
            rusqlite::params![n],
            |r| r.get::<_, bool>(0),
        )?)
    };
    if !exists(base)? {
        return Ok(base.to_string());
    }
    let fit = |suffix: &str| -> String {
        let keep = crate::db::MAX_PLAYLIST_NAME_CHARS.saturating_sub(suffix.chars().count());
        let head: String = base.chars().take(keep).collect();
        format!("{}{suffix}", head.trim_end())
    };
    for i in 2..1000 {
        let cand = fit(&format!(" ({i})"));
        if !exists(&cand)? {
            return Ok(cand);
        }
    }
    bail!("无法生成唯一播放列表名称")
}

/// 导出目录 + 文件名：`<dir>/<stem>.json` 与 `<dir>/<stem>.m3u8`。
pub fn export_paths(dir: &Path, name: &str) -> (PathBuf, PathBuf) {
    let stem = safe_file_stem(name);
    (dir.join(format!("{stem}.json")), dir.join(format!("{stem}.m3u8")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_stem_is_safe() {
        assert_eq!(safe_file_stem("我的/歌单:?"), "我的_歌单__");
        assert_eq!(safe_file_stem("..."), "playlist");
        assert_eq!(safe_file_stem("  A B  "), "A B");
        assert_eq!(safe_file_stem("A Tribute. "), "A Tribute");
        assert_eq!(safe_file_stem(" . . "), "playlist");
    }

    #[test]
    fn m3u8_parse_and_backup_projection() {
        let txt = "#EXTM3U\n#PLAYLIST:测试列表\n#EXTINF:183,Alan Walker - Faded\nAlan Walker/Different World/Faded.flac\n#EXTINF:60,Solo\nsolo.mp3\n";
        let p = parse_m3u(txt);
        assert_eq!(p.name.as_deref(), Some("测试列表"));
        assert_eq!(p.entries.len(), 2);
        assert_eq!(p.entries[0].artist.as_deref(), Some("Alan Walker"));
        assert_eq!(p.entries[0].name.as_deref(), Some("Faded"));
        assert_eq!(p.entries[0].duration_ms, Some(183000));
        assert_eq!(p.entries[1].name.as_deref(), Some("Solo"));
    }

    #[test]
    fn json_backup_roundtrip_shape() {
        let backup: PlaylistBackup = serde_json::from_str(
            r#"{"format":"kqk-playlist","version":1,"name":"L","library_name":"K","exported_at":1,
                "tracks":[{"position":1,"local_id":9,"name":"曲","artist":"人","album":null,
                           "duration_ms":1000,"format":"flac","quality_tier":null,"file_size":10,
                           "file_path":"人/辑/曲.flac","imported_at":null,"created_at":null}]}"#,
        )
        .unwrap();
        assert_eq!(backup.tracks[0].local_id, 9);
        let p = parse_json(&serde_json::to_string(&backup).unwrap()).unwrap();
        assert_eq!(p.name.as_deref(), Some("L"));
        assert_eq!(p.entries.len(), 1);
        assert_eq!(p.entries[0].path.as_deref(), Some("人/辑/曲.flac"));
    }

    #[test]
    fn resolve_matches_by_four_keys_and_dedups_before_db() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE download_records(local_id INTEGER PRIMARY KEY, name TEXT, artist TEXT,
             duration_ms INTEGER, file_path TEXT, status TEXT);",
        )
        .unwrap();
        let ins = |id: i64, n: &str, a: &str, d: i64, p: &str| {
            c.execute(
                "INSERT INTO download_records VALUES(?1,?2,?3,?4,?5,'downloaded')",
                rusqlite::params![id, n, a, d, p],
            )
            .unwrap();
        };
        ins(1, "Faded", "Alan Walker", 180000, "D:/music/Alan/Faded.flac");
        // 同一首歌的 flac / mp3 两个副本：内容级去重应把它判为重复并写进报告。
        ins(2, "Faded", "Alan Walker", 180000, "D:/music/Copy/Faded.mp3");
        ins(3, "Spectre", "Iselin", 200000, "D:/music/I/Spectre.flac");

        let ent = |path: Option<&str>, name: Option<&str>, artist: Option<&str>| ImportEntry {
            path: path.map(str::to_string),
            name: name.map(str::to_string),
            artist: artist.map(str::to_string),
            duration_ms: None,
        };
        let parsed = ParsedPlaylist {
            name: None,
            entries: vec![
                ent(Some("Alan/Faded.flac"), None, None),        // ① 相对路径 → id 1
                ent(Some("Copy/Faded.mp3"), None, None),         // ② 内容级重复 → 报告
                ent(Some("Alan/Faded.flac"), None, None),        // ① local_id 重复 → 报告
                ent(None, Some("不存在"), Some("无人")),          // 未匹配 → 报告
                ent(None, Some("Spectre"), Some("Iselin")),      // ④ 标签 → id 3
            ],
        };
        let r = resolve(&c, Path::new("D:/music"), &parsed).unwrap();
        assert_eq!(r.local_ids, vec![1, 3], "去重后才写 DB 的 id 序列");
        assert_eq!(r.report.matched, 2);
        assert_eq!(r.report.unmatched.len(), 1);
        assert_eq!(r.report.duplicate_ids.len(), 1);
        assert_eq!(r.report.content_duplicates.len(), 1, "内容级重复必须逐条列出");

        // 一对多：取第一个并报告歧义。
        let p2 = ParsedPlaylist {
            name: None,
            entries: vec![ent(None, Some("Faded"), Some("Alan Walker"))],
        };
        let r2 = resolve(&c, Path::new("D:/music"), &p2).unwrap();
        assert_eq!(r2.local_ids.len(), 1);
        assert_eq!(r2.report.ambiguous.len(), 1, "多副本命中必须报告歧义");
    }

    #[test]
    fn relative_path_uses_library_root() {
        assert_eq!(
            relative_path(Path::new("D:/music"), Path::new("D:/music/A/B.flac")),
            "A/B.flac"
        );
        assert_eq!(
            relative_path(Path::new("D:\\music"), Path::new("D:\\music\\A\\B.flac")),
            "A/B.flac"
        );
        assert_eq!(
            relative_path(Path::new("D:/music"), Path::new("E:/other/A.flac")),
            "E:/other/A.flac"
        );
    }

    #[test]
    fn txt_playlist_parses_title_dash_artist_with_multi_artists() {
        let txt = "\u{feff}给我一个拥抱 - 李昕融\n小了白了兔 - 南偿 / Minto薄荷糖\n小美满(童声版) - 慕凡声乐工作室 / 石梓宸\n好好（张轩睿） - 好好\n没有分隔符的歌\n";
        let p = parse_txt(txt.trim_start_matches('\u{feff}'));
        assert_eq!(p.entries.len(), 5);
        assert_eq!(p.entries[0].name.as_deref(), Some("给我一个拥抱"));
        assert_eq!(p.entries[0].artist.as_deref(), Some("李昕融"));
        assert_eq!(p.entries[1].name.as_deref(), Some("小了白了兔"));
        assert_eq!(p.entries[1].artist.as_deref(), Some("南偿 / Minto薄荷糖"));
        assert_eq!(p.entries[4].name.as_deref(), Some("没有分隔符的歌"));
        assert_eq!(p.entries[4].artist, None);
    }

    #[test]
    fn decode_text_falls_back_to_gb18030() {
        let (bytes, _, _) = encoding_rs::GB18030.encode("晴天 - 周杰伦");
        assert_eq!(decode_text(&bytes), "晴天 - 周杰伦");
        assert_eq!(decode_text("晴天 - 周杰伦".as_bytes()), "晴天 - 周杰伦");
    }

    #[test]
    fn resolve_matches_multi_artist_and_fullwidth_normalized() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE download_records(local_id INTEGER PRIMARY KEY, name TEXT, artist TEXT,
             duration_ms INTEGER, file_path TEXT, status TEXT);",
        )
        .unwrap();
        let ins = |id: i64, n: &str, a: &str, p: &str| {
            c.execute(
                "INSERT INTO download_records VALUES(?1,?2,?3,?4,?5,'downloaded')",
                rusqlite::params![id, n, a, 180000, p],
            )
            .unwrap();
        };
        ins(1, "小了白了兔", "南偿/Minto薄荷糖", "D:/music/a.flac");
        ins(2, "小美满(童声版)", "慕凡声乐工作室", "D:/music/b.flac");
        // 同名不同歌手：按艺人集合亲疏排序，应优先命中 ZARD 而非仅靠 DB 顺序。
        ins(3, "突然", "某人", "D:/music/c.flac");
        ins(4, "突然", "ZARD", "D:/music/d.flac");
        let p = parse_txt(
            "小了白了兔 - 南偿 / Minto薄荷糖\n小美满（童声版） - 慕凡声乐工作室 / 石梓宸\n突然 - ZARD\n",
        );
        let r = resolve(&c, Path::new("D:/music"), &p).unwrap();
        assert_eq!(r.local_ids, vec![1, 2, 4]);
        assert_eq!(r.report.unmatched.len(), 0);
        assert_eq!(r.report.ambiguous.len(), 1, "同名多候选仍按既有口径报告歧义");
    }

    #[test]
    fn unique_name_uses_numbered_suffix_and_respects_max_len() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE playlists(id INTEGER PRIMARY KEY, name TEXT);").unwrap();
        c.execute("INSERT INTO playlists(name) VALUES('丫丫')", []).unwrap();
        assert_eq!(unique_name(&c, "丫丫").unwrap(), "丫丫 (2)");
        c.execute("INSERT INTO playlists(name) VALUES('丫丫 (2)')", []).unwrap();
        assert_eq!(unique_name(&c, "丫丫").unwrap(), "丫丫 (3)");

        let long = "歌".repeat(70);
        let c2 = Connection::open_in_memory().unwrap();
        c2.execute_batch("CREATE TABLE playlists(id INTEGER PRIMARY KEY, name TEXT);").unwrap();
        let first = unique_name(&c2, &long).unwrap();
        assert_eq!(first.chars().count(), 60, "首次导入也须截断到 60 字上限");
        c2.execute("INSERT INTO playlists(name) VALUES(?1)", rusqlite::params![first]).unwrap();
        let second = unique_name(&c2, &long).unwrap();
        assert_eq!(second.chars().count(), 60);
        assert!(second.ends_with(" (2)"), "超长重名截断主名、保留后缀");
    }

    #[test]
    fn artist_tokens_splits_fullwidth_slash() {
        let toks = artist_tokens("甲／乙");
        assert!(toks.contains("甲") && toks.contains("乙"), "全角斜杠与半角同等拆分：{toks:?}");
        let toks2 = artist_tokens("甲/乙");
        assert_eq!(toks, toks2, "全角与半角写法拆分结果一致");
    }
}
