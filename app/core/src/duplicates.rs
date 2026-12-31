// SPDX-License-Identifier: GPL-3.0
//! FR-22：重复文件挂起与批量对比决策。
//!
//! 设计（见 `docs/01-需求分析.md` FR-22）：
//! - **判重口径 C2** = 歌手 + 歌曲 + 格式（格式是小写扩展名，flac / mp3 不算重复）。
//! - **W3-A′ 两阶段**：批次内先只收集候选（不写 DB / 不归位 / 不弹窗），批次结束统一按桶判定。
//! - **P2 按来源分流**：周期性同步（`netease-sync` / `ncm-backfill`）保留「同大小静默跳过」快速通道，
//!   手工导入与扫描一律挂起对比。
//! - 挂起单位是「重复组 cluster」，落在 `<曲库>/.mt/pending-duplicates.json`；
//!   scan / NCM 临时产物的挂起文件搬进 `<曲库>/.mt/pending-duplicates/`。
//! - **独立同步 / 导入日志** `<曲库>/.mt/sync-import.jsonl`（不是 `app.log`），
//!   记录全部 origin 的同步 / 导入 / 跳过 / 挂起 / 决策 / 失败事件；
//!   v1.3.23 起 decision 事件还记录「应用后仍留在原位的候选 (source, size)」，
//!   供下次更新自动跳过已处理的重复文件；清除历史即清空该记忆。
use crate::audio_meta::{extract, quality_tier_of};
use crate::blacklist;
use crate::config::Config;
use crate::db;
use crate::library::{derive_names, file_created_ms, target_path, unique_destination};
use crate::{is_playable_audio, Result};
use anyhow::{anyhow, Context};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

// ============================================================
// 基础枚举与键
// ============================================================

/// 一次文件的来源（FR-22 22.3）。**必须沿调用链显式传递**，不能由 ImportMode / 源目录推断。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Origin {
    /// GUI `/api/import-netease` + CLI `import-netease`：整目录 Copy 增量合并。
    #[serde(rename = "netease-sync", alias = "protected-sync")]
    ProtectedSync,
    /// 散落加密文件整理 / 历史回补（原件不删不挪，有工具转换入库、无工具跳过）。
    #[serde(rename = "ncm-backfill", alias = "encrypted-backfill")]
    EncryptedBackfill,
    /// GUI `/api/import` + CLI `import`（Copy / Move 均算）。
    Manual,
    /// boot scan / 手动「扫描曲库」。
    Scan,
}

impl Origin {
    /// 周期性同步：保留「同大小静默跳过」快速通道（P2）。
    pub fn is_periodic(self) -> bool {
        matches!(self, Origin::ProtectedSync | Origin::EncryptedBackfill)
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::ProtectedSync => "netease-sync",
            Origin::EncryptedBackfill => "ncm-backfill",
            Origin::Manual => "manual",
            Origin::Scan => "scan",
        }
    }
}

/// 候选文件的搬运语义。Scan = 文件本来就在曲库里（不需要归位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileMode {
    Copy,
    Move,
    Scan,
}

impl From<crate::import::ImportMode> for FileMode {
    fn from(m: crate::import::ImportMode) -> Self {
        match m {
            crate::import::ImportMode::Copy => FileMode::Copy,
            crate::import::ImportMode::Move => FileMode::Move,
        }
    }
}

/// 判重三元组（历史 C2：歌手+歌曲+格式）。`key()` 统一小写。
/// v0.14.0 起判重身份改为 `identity_key()`（歌手+歌曲+时长秒级桶，与曲源/格式无关），
/// Triple 仅保留供旧决策历史兼容与 UI 展示，不再作为分组/查库键。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Triple {
    pub artist: String,
    pub title: String,
    pub format: String,
}

/// 时长秒级桶：同一首歌的不同编码容器时长接近，用秒取整作为身份消歧项。
/// 时长缺失（None）返回 -1，作为独立桶，避免所有无时长歌曲互相撞。
pub fn duration_bucket(duration_ms: Option<i64>) -> i64 {
    match duration_ms {
        Some(ms) if ms >= 0 => ms / 1000,
        _ => -1,
    }
}

/// v0.14.0 统一身份键：lower(artist) + lower(title) + 时长秒级桶。
/// 与曲源、格式、码率无关，用于全来源（scan/manual/netease-sync/ncm-backfill）共用判重。
pub fn identity_key(artist: &str, title: &str, duration_ms: Option<i64>) -> String {
    format!(
        "{}\u{1f}{}\u{1f}{}",
        artist.to_lowercase(),
        title.to_lowercase(),
        duration_bucket(duration_ms)
    )
}

impl Triple {
    pub fn new(artist: &str, title: &str, format: &str) -> Self {
        Triple {
            artist: artist.to_string(),
            title: title.to_string(),
            format: format.to_ascii_lowercase(),
        }
    }
    pub fn key(&self) -> String {
        format!(
            "{}\u{1f}{}\u{1f}{}",
            self.artist.to_lowercase(),
            self.title.to_lowercase(),
            self.format.to_lowercase()
        )
    }
}

/// v1.5.6 统一质量指标视图：供 quality_direction / quality_equivalent 共用同一真源。
/// 格式不再作为「能否比较」的硬闸门，仅用于同码率档内的编码效率 tie-breaker。
#[derive(Debug, Clone, Copy)]
pub struct QualityMetrics<'a> {
    pub format: &'a str,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub bitrate: Option<i64>,
    pub tier: &'a str,
}

impl<'a> From<&'a Candidate> for QualityMetrics<'a> {
    fn from(c: &'a Candidate) -> Self {
        Self {
            format: &c.format,
            sample_rate: c.sample_rate,
            bit_depth: c.bit_depth,
            bitrate: c.bitrate,
            tier: &c.quality_tier,
        }
    }
}

impl<'a> From<&'a Existing> for QualityMetrics<'a> {
    fn from(e: &'a Existing) -> Self {
        Self {
            format: e.format.as_deref().unwrap_or(""),
            sample_rate: e.sample_rate,
            bit_depth: e.bit_depth,
            bitrate: e.bitrate,
            tier: e.quality_tier.as_deref().unwrap_or(""),
        }
    }
}

/// v1.5.6 同码率有损编码效率：Opus > OGG Vorbis > AAC > MP3。
/// m4a 无位深时按 AAC 处理；有位深/无损容器已由 quality_tier 归入无损档，不参与有损排序。
fn codec_rank(format: &str) -> u8 {
    match format.trim().to_ascii_lowercase().as_str() {
        "opus" => 4,
        "ogg" | "oga" | "vorbis" => 3,
        "aac" | "m4a" => 2,
        "mp3" => 1,
        _ => 0,
    }
}

fn quality_tier_rank(tier: &str) -> u8 {
    match tier {
        "hires" => 5,
        "lossless" => 4,
        "exhigh" => 3,
        "higher" => 2,
        "standard" => 1,
        _ => 0,
    }
}

/// 老库 tier 缺失时用 audio_meta 的单一真源按物理指标回推档位；
/// 格式/码率/位深全缺则保持 Unknown，交 Hold 不让自动逻辑盲猜。
fn effective_tier_rank(m: QualityMetrics<'_>) -> u8 {
    let r = quality_tier_rank(m.tier);
    if r != 0 {
        return r;
    }
    if m.format.trim().is_empty() && m.bit_depth.is_none() && m.bitrate.is_none() {
        return 0;
    }
    let inferred = crate::audio_meta::quality_tier_from_parts(
        m.format,
        m.sample_rate.and_then(|v| u32::try_from(v).ok()),
        m.bit_depth.and_then(|v| u8::try_from(v).ok()),
        m.bitrate.and_then(|v| u32::try_from(v).ok()),
    );
    quality_tier_rank(&inferred)
}

/// v0.16.19：有方向的质量比较。保守判定：只有能明确分出好坏时才给方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityDirection {
    Better,
    Equivalent,
    Worse,
    Unknown,
}

/// v1.5.6 统一指标比较：
/// 档位（hires > lossless > exhigh > higher > standard）→ 无损比位深/采样率 →
/// 有损比码率（相对差 >12% 才算明确不同）→ 同码率容差内比编码效率（Opus > OGG > AAC > MP3）。
/// `codec_tie_break=false` 供同源等价选优准入使用：忽略编码效率差异，交由选优键自动挑更优编码。
fn quality_compare_inner(
    a: QualityMetrics<'_>,
    b: QualityMetrics<'_>,
    codec_tie_break: bool,
) -> QualityDirection {
    let ar = effective_tier_rank(a);
    let br = effective_tier_rank(b);
    if ar == 0 || br == 0 {
        return QualityDirection::Unknown;
    }
    if ar != br {
        return if ar > br {
            QualityDirection::Better
        } else {
            QualityDirection::Worse
        };
    }
    // 无损档：PCM 位深 / 采样率决定音质，码率仅反映压缩率，不作升级依据。
    if ar >= 4 {
        let ab = a.bit_depth.unwrap_or(0);
        let bb = b.bit_depth.unwrap_or(0);
        if ab != bb {
            return if ab > bb {
                QualityDirection::Better
            } else {
                QualityDirection::Worse
            };
        }
        let asr = a.sample_rate.unwrap_or(0);
        let bsr = b.sample_rate.unwrap_or(0);
        if asr != bsr {
            return if asr > bsr {
                QualityDirection::Better
            } else {
                QualityDirection::Worse
            };
        }
        return QualityDirection::Equivalent;
    }
    // 有损档：码率相对差 >12% 直接分高低；容差内才按编码效率决胜。
    if let (Some(x), Some(y)) = (a.bitrate, b.bitrate) {
        if x > 0 && y > 0 {
            let hi = x.max(y);
            let lo = x.min(y);
            if (hi - lo) as f64 / hi as f64 > 0.12 {
                return if x > y {
                    QualityDirection::Better
                } else {
                    QualityDirection::Worse
                };
            }
        }
    }
    if codec_tie_break {
        let ac = codec_rank(a.format);
        let bc = codec_rank(b.format);
        if ac != bc {
            return if ac > bc {
                QualityDirection::Better
            } else {
                QualityDirection::Worse
            };
        }
    }
    QualityDirection::Equivalent
}

/// v1.5.6 质量等价：同一身份下指标等价（格式不同不构成不等价，但编码效率不同仍判不等价）。
pub fn quality_equivalent(a: QualityMetrics<'_>, b: QualityMetrics<'_>) -> bool {
    quality_compare_inner(a, b, true) == QualityDirection::Equivalent
}

/// v1.5.6 有方向的质量比较（跨格式可比，只在能明确分出好坏时给方向）。
pub fn quality_direction(c: &Candidate, e: &Existing) -> QualityDirection {
    quality_compare_inner(QualityMetrics::from(c), QualityMetrics::from(e), true)
}

/// 源内自身重复：同批 + 同 `source_id` + 同身份 + 质量参数等价（忽略编码效率）时自动选优。
/// 选优键 `tier → bit_depth → sample_rate → bitrate → codec_rank → size`，最后以路径字典序兜底，
/// 保证同码率 aac/mp3 自动选 aac 不弹窗；质量不同返回 None，保留 Hold 让用户对比决策。
pub fn plan_intra_source_winner(candidates: &[Candidate], idxs: &[usize]) -> Option<usize> {
    if idxs.len() < 2 {
        return None;
    }
    let first = &candidates[idxs[0]];
    let Some(sid) = first.source_id.as_deref() else { return None };
    if sid.is_empty() {
        return None;
    }
    if !idxs
        .iter()
        .all(|&i| candidates[i].source_id.as_deref() == Some(sid))
    {
        return None;
    }
    let first_m = QualityMetrics::from(first);
    if !idxs.iter().all(|&i| {
        quality_compare_inner(first_m, QualityMetrics::from(&candidates[i]), false)
            == QualityDirection::Equivalent
    }) {
        return None;
    }
    let key = |c: &Candidate| {
        (
            effective_tier_rank(QualityMetrics::from(c)),
            c.bit_depth.unwrap_or(0),
            c.sample_rate.unwrap_or(0),
            c.bitrate.unwrap_or(0),
            codec_rank(&c.format),
            c.size,
        )
    };
    idxs.iter()
        .min_by(|&&a, &&b| {
            key(&candidates[b])
                .cmp(&key(&candidates[a]))
                .then_with(|| candidates[a].source.cmp(&candidates[b].source))
        })
        .copied()
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn mtime_secs(md: &std::fs::Metadata) -> i64 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 稳定哈希（用于 candidate id / group key）。同一「路径 + 大小」跨批次得到同一个 id，
/// 决策历史才能按 id 命中（C 语义默认预选）。
fn stable_hash(s: &str) -> String {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    format!("{:016x}", h.finish())
}

pub fn candidate_id(source: &Path, size: i64) -> String {
    stable_hash(&format!("{}\u{1f}{}", source.to_string_lossy().to_lowercase(), size))
}

// ============================================================
// 候选 / 组 / 持久化
// ============================================================

/// 阶段① 收集到的一个待入库文件。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candidate {
    pub id: String,
    /// 音频文件当前所在路径。scan / NCM 临时产物在挂起后会被改写为 pending 目录内的路径。
    pub source: String,
    /// 同名 .lrc（W14 跟随被采用的一方）。
    #[serde(default)]
    pub source_lrc: Option<String>,
    /// 归位目标路径；Scan 时为文件原本的曲库路径。
    pub target: String,
    pub name: String,
    pub artist: String,
    pub album: Option<String>,
    pub format: String,
    pub size: i64,
    pub mtime: i64,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub bitrate: Option<i64>,
    pub channels: Option<i64>,
    pub duration_ms: Option<i64>,
    pub quality_tier: String,
    /// #28：音频标签流派 / 年份，随候选一并带到入库阶段（不参与三元组判重）。
    /// `#[serde(default)]` 保证旧 pending JSON 反序列化兼容。
    #[serde(default)]
    pub genre: Option<String>,
    #[serde(default)]
    pub year: Option<i64>,
    pub mode: FileMode,
    pub origin: Origin,
    /// NCM 转换产物是临时文件；挂起时必须搬进 pending 目录，否则会被下次 scan 重新入库。
    #[serde(default)]
    pub is_temp: bool,
    /// 曲源 id（app 级 `[[sources]]` 的稳定 id）。`None` = 未指定来源（扫描 /
    /// NCM 回填 / 库内文件）。落库写入 `download_records.source_kind`；替换决策
    /// 时以新文件的归属覆盖旧行，实现「从原曲源列表移到新曲源列表」。
    /// `serde(default)` 保证旧 `pending-duplicates.json` 反序列化兼容。
    #[serde(default)]
    pub source_id: Option<String>,
    /// v0.14.0：NCM 转换产物的来源信息 `(曲源 id, 原始 .ncm 文件名)`。
    /// 落库写入 download_records.ncm_origin_id / ncm_original_name，供转换前短路判重。
    /// 仅 NCM 转换候选携带 Some，其它来源为 None。serde(default) 兼容旧 pending JSON。
    #[serde(default)]
    pub ncm_origin: Option<(String, String)>,
    /// v0.17.5：原始 .ncm 源文件大小（字节），与 ncm_origin 共同构成短路三元组。
    /// 落库写入 download_records.ncm_original_size。同名高清版覆盖时 size 变大 →
    /// 短路不命中 → 重新转换入库。serde(default) 兼容旧 pending JSON。
    #[serde(default)]
    pub ncm_source_size: Option<i64>,
}

impl Candidate {
    pub fn triple(&self) -> Triple {
        Triple::new(&self.artist, &self.name, &self.format)
    }
    /// v0.14.0 统一身份键（歌手+歌曲+时长秒级桶），与曲源/格式无关。
    pub fn identity(&self) -> String {
        identity_key(&self.artist, &self.name, self.duration_ms)
    }
    /// 挂起时是否需要把文件搬进 `.mt/pending-duplicates/`。
    /// manual 的 Copy / Move 源文件**原位不动**（W1①），只有曲库内文件 / NCM 临时产物才搬。
    pub fn stage_on_hold(&self) -> bool {
        self.origin == Origin::Scan || self.is_temp
    }
}

/// 库内已有的那份（按三元组命中，排除批次自身路径）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Existing {
    pub local_id: i64,
    pub file_path: String,
    pub name: String,
    pub artist: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    pub format: Option<String>,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub bitrate: Option<i64>,
    pub channels: Option<i64>,
    pub duration_ms: Option<i64>,
    pub quality_tier: Option<String>,
    pub file_size: i64,
    pub file_mtime: Option<i64>,
    /// v0.17.7：该记录当前是否不可访问（曲源重导时走原位恢复分支）。
    #[serde(default)]
    pub unavailable: bool,
}

/// v0.19.4：批次内复用的库内身份索引。只在导入路径启用，避免每首歌一次 SQL；
/// 每次 DB 写入后按身份重载，保证同批次内后续候选能看到刚入库/升级的记录。
pub struct IdentityIndex {
    map: HashMap<(String, String, i64), Vec<Existing>>,
}

impl IdentityIndex {
    fn key(artist: &str, title: &str, bucket: i64) -> (String, String, i64) {
        (
            artist.to_lowercase(),
            title.to_lowercase(),
            bucket,
        )
    }

    /// 一次性读入所有 downloaded 记录，按 `unavailable DESC, local_id ASC` 排序，
    /// 每个身份最多保留 32 条（与原 `existing_for` 的 LIMIT 语义一致）。
    pub fn load(conn: &Connection) -> Result<Self> {
        let mut stmt = conn.prepare(
            "SELECT local_id, name, artist, format, sample_rate, bit_depth, bitrate, channels,
                    duration_ms, quality_tier, file_size, file_path, file_mtime, unavailable, album
             FROM download_records
             WHERE status='downloaded' AND file_path IS NOT NULL
             ORDER BY unavailable DESC, local_id ASC",
        )?;
        let rows = stmt.query_map([], |r| -> rusqlite::Result<Existing> {
            Ok(Existing {
                local_id: r.get(0)?,
                name: r.get(1)?,
                artist: r.get(2)?,
                format: r.get(3)?,
                sample_rate: r.get(4)?,
                bit_depth: r.get(5)?,
                bitrate: r.get(6)?,
                channels: r.get(7)?,
                duration_ms: r.get(8)?,
                quality_tier: r.get(9)?,
                file_size: r.get(10)?,
                file_path: r.get(11)?,
                file_mtime: r.get(12)?,
                unavailable: r.get::<_, i64>(13)? != 0,
                album: r.get(14)?,
            })
        })?;
        let mut map: HashMap<(String, String, i64), Vec<Existing>> = HashMap::new();
        for row in rows {
            let e = row?;
            if e.file_path.contains("pending-duplicates") || e.file_path.contains(".mt") {
                continue;
            }
            let key = Self::key(
                e.artist.as_deref().unwrap_or(""),
                &e.name,
                duration_bucket(e.duration_ms),
            );
            let v = map.entry(key).or_default();
            if v.len() < 32 {
                v.push(e);
            }
        }
        Ok(Self { map })
    }

    /// 与 `existing_for` 等价：按身份找第一条未被本批次排除的记录。
    pub fn get(&self, artist: &str, title: &str, bucket: i64, exclude: &[String]) -> Option<Existing> {
        self.map
            .get(&Self::key(artist, title, bucket))
            .and_then(|rows| {
                rows.iter()
                    .find(|e| !exclude.iter().any(|p| p == &e.file_path))
                    .cloned()
            })
    }

    /// DB 变更后按身份重载，避免同批次内重复曲目漏判。
    pub fn reload_identity(
        &mut self,
        conn: &Connection,
        artist: &str,
        title: &str,
        bucket: i64,
    ) -> Result<()> {
        let rows = existing_all_for(conn, artist, title, bucket)?;
        self.map.insert(Self::key(artist, title, bucket), rows);
        Ok(())
    }
}

/// 一个未决重复组（P4 的 cluster）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub id: String,
    /// 幂等登记键：三元组 + 所有候选 (源路径, 大小)。
    pub key: String,
    pub artist: String,
    pub title: String,
    pub format: String,
    pub origin: Origin,
    pub created_at: i64,
    pub existing: Option<Existing>,
    pub candidates: Vec<Candidate>,
    /// C 语义：上次决策作为**默认预选**（仍挂起、仍弹窗，不静默处置）。
    #[serde(default)]
    pub suggested: Option<String>,
    /// 「上次你选了…」的展示文案。
    #[serde(default)]
    pub last_choice: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PendingStore {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub groups: Vec<DuplicateGroup>,
}

pub fn pending_dir(cfg: &Config) -> PathBuf {
    cfg.paths.app_data.join("pending-duplicates")
}
pub fn pending_file(cfg: &Config) -> PathBuf {
    cfg.paths.app_data.join("pending-duplicates.json")
}
pub fn sync_log_file(cfg: &Config) -> PathBuf {
    cfg.paths.app_data.join("sync-import.jsonl")
}

pub fn read_store(cfg: &Config) -> PendingStore {
    let Ok(text) = std::fs::read_to_string(pending_file(cfg)) else {
        return PendingStore::default();
    };
    // 文件损坏 / 旧版本结构不兼容时降级为空，绝不因挂起文件阻断扫描与导入。
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn write_store(cfg: &Config, store: &PendingStore) -> Result<()> {
    let path = pending_file(cfg);
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = path.with_extension("json.tmp");
    let body = serde_json::to_string_pretty(store)?;
    std::fs::write(&tmp, body)?;
    std::fs::rename(&tmp, &path)
        .with_context(|| format!("写入挂起组失败：{}", path.display()))?;
    Ok(())
}

/// 身份键随标签修正变化时，丢弃仍引用该路径的未决组；
/// 决策历史按组 key 匹配，key 变化后自然失效，无需改写 JSONL。
pub fn forget_pending_groups_for_path(cfg: &Config, path: &str) -> Result<()> {
    let mut store = read_store(cfg);
    let before = store.groups.len();
    store.groups.retain(|g| {
        let hit_candidate = g.candidates.iter().any(|c| c.source == path);
        let hit_existing = g
            .existing
            .as_ref()
            .is_some_and(|e| e.file_path == path);
        !hit_candidate && !hit_existing
    });
    if store.groups.len() != before {
        write_store(cfg, &store)?;
    }
    Ok(())
}

/// W15 角标口径：只统计当前曲库、按未决组数。
pub fn pending_count(cfg: &Config) -> usize {
    read_store(cfg).groups.len()
}

pub fn pending_groups(cfg: &Config) -> Vec<DuplicateGroup> {
    read_store(cfg).groups
}

// ============================================================
// 独立同步 / 导入日志（不复用 app.log）
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub ts: i64,
    pub origin: String,
    /// sync / import / skip / hold / decision / failed
    pub action: String,
    pub result: String,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub group_key: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub size: Option<i64>,
    #[serde(default)]
    pub note: Option<String>,
    /// decision 事件：采用 `"existing"` 或某个 candidate id。
    #[serde(default)]
    pub choice: Option<String>,
    /// decision 事件：失效校验快照。
    #[serde(default)]
    pub existing_size: Option<i64>,
    #[serde(default)]
    pub existing_mtime: Option<i64>,
    #[serde(default)]
    pub candidate_sizes: Vec<i64>,
    /// decision 事件：应用决策后仍留在原位、下次更新会重新扫到的候选 (source, size)。
    #[serde(default)]
    pub decided_sources: Vec<(String, i64)>,
    /// v1.5.7：决策口径版本；无字段（0）或低于当前配置版本的历史决策自动作废。
    #[serde(default)]
    pub decision_version: u32,
}

// v1.0.0：JSONL append/clear 串行化——清历史不得插在 append 的 open 与 write 之间。
static SYNC_LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
fn sync_log_lock() -> &'static Mutex<()> { SYNC_LOG_LOCK.get_or_init(|| Mutex::new(())) }

/// append-only JSONL。日志不是业务判定依据（除决策预选），写失败不阻断主流程。
pub fn append_log(cfg: &Config, entry: LogEntry) {
    let _guard = sync_log_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = sync_log_file(cfg);
    let Some(parent) = path.parent().map(|p| p.to_path_buf()) else {
        return;
    };
    if std::fs::create_dir_all(&parent).is_err() {
        return;
    }
    let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    else {
        return;
    };
    if let Ok(line) = serde_json::to_string(&entry) {
        let _ = writeln!(f, "{line}");
    }
}

/// v0.19.4：批次结束一次性写盘，避免每首歌 open/close 同步日志。
pub fn append_log_batch(cfg: &Config, entries: &[LogEntry]) {
    if entries.is_empty() {
        return;
    }
    let _guard = sync_log_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = sync_log_file(cfg);
    let Some(parent) = path.parent().map(|p| p.to_path_buf()) else {
        return;
    };
    if std::fs::create_dir_all(&parent).is_err() {
        return;
    }
    let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    else {
        return;
    };
    for entry in entries {
        if let Ok(line) = serde_json::to_string(entry) {
            let _ = writeln!(f, "{line}");
        }
    }
}

fn log_for_candidate(
    buf: &mut Vec<LogEntry>,
    action: &str,
    c: &Candidate,
    result: &str,
    note: Option<&str>,
) {
    buf.push(LogEntry {
        ts: now_ms(),
        origin: c.origin.as_str().to_string(),
        action: action.to_string(),
        result: result.to_string(),
        group_id: None,
        group_key: None,
        source: Some(c.source.clone()),
        target: Some(c.target.clone()),
        artist: Some(c.artist.clone()),
        title: Some(c.name.clone()),
        format: Some(c.format.clone()),
        size: Some(c.size),
        note: note.map(str::to_string),
        choice: None,
        existing_size: None,
        existing_mtime: None,
        candidate_sizes: Vec::new(),
        decided_sources: Vec::new(),
        decision_version: 0,
    });
}

fn log_lines(cfg: &Config) -> Vec<LogEntry> {
    let Ok(text) = std::fs::read_to_string(sync_log_file(cfg)) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|l| serde_json::from_str::<LogEntry>(l).ok())
        .collect()
}

/// 取某个组键的最后一条决策（读时取最后一条，写入永远 append）。
fn last_decision(cfg: &Config, key: &str) -> Option<LogEntry> {
    log_lines(cfg)
        .into_iter()
        .rev()
        .find(|e| e.action == "decision" && e.group_key.as_deref() == Some(key))
}

/// v1.3.23：应用决策后仍留在原位、下次更新会被重新扫到的候选 (source, size)。
/// 已搬进 pending 目录 / 回收站、或已被 rename 走的源不计入；排序去重保证记忆稳定。
fn retained_candidate_sources(cfg: &Config, group: &DuplicateGroup) -> Vec<(String, i64)> {
    let pending = pending_dir(cfg);
    let mut out = Vec::new();
    for c in &group.candidates {
        let src = Path::new(&c.source);
        if !src.is_file() || src.starts_with(&pending) {
            continue;
        }
        out.push((c.source.clone(), c.size));
    }
    out.sort();
    out.dedup();
    out
}

/// v1.3.23：从同步/导入日志的 decision 事件重建「已决策候选」短路记忆。
/// 清除历史会清空 JSONL，因此这份记忆随之清空，等于给用户一个主动重来入口。
fn decided_source_keys(cfg: &Config) -> HashSet<(String, i64)> {
    let dv = cfg.import.decision_version;
    log_lines(cfg)
        .into_iter()
        .filter(|e| e.action == "decision" && e.result == "ok" && e.decision_version == dv)
        .flat_map(|e| e.decided_sources)
        .map(|(s, sz)| (s.to_lowercase(), sz))
        .collect()
}

/// 失效校验：决策口径版本过旧/缺失、库内那份 (size, mtime) 或任一候选大小变化 →
/// 历史决策作废，按当前口径重新判定。
fn decision_still_valid(entry: &LogEntry, group: &DuplicateGroup, cfg: &Config) -> bool {
    if entry.decision_version != cfg.import.decision_version {
        return false;
    }
    match (&group.existing, entry.existing_size) {
        (Some(ex), Some(sz)) => {
            if sz != ex.file_size || entry.existing_mtime != ex.file_mtime {
                return false;
            }
        }
        (None, None) => {}
        _ => return false,
    }
    let mut a: Vec<i64> = group.candidates.iter().map(|c| c.size).collect();
    let mut b = entry.candidate_sizes.clone();
    a.sort_unstable();
    b.sort_unstable();
    a == b
}

/// C 语义：命中历史决策时只给出默认预选 + 「上次你选了…」文案，不静默处置。
fn decision_hint(cfg: &Config, group: &DuplicateGroup) -> (Option<String>, Option<String>) {
    let Some(entry) = last_decision(cfg, &group.key) else {
        return (None, None);
    };
    if !decision_still_valid(&entry, group, cfg) {
        return (None, None);
    }
    let Some(choice) = entry.choice.clone() else {
        return (None, None);
    };
    let label = if choice == "existing" {
        if group.existing.is_none() {
            return (None, None);
        }
        "上次你选择了：保留曲库内的版本".to_string()
    } else {
        let Some(c) = group.candidates.iter().find(|c| c.id == choice) else {
            return (None, None);
        };
        format!("上次你选择了：{}（{}）", file_name_of(&c.source), c.format)
    };
    (Some(choice), Some(label))
}

/// 设置面板「清除同步/导入历史」：清空整份独立日志（决策预选随之失效）。
pub fn clear_history(cfg: &Config) -> Result<()> {
    let _guard = sync_log_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = sync_log_file(cfg);
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(&path, "")?;
    Ok(())
}

fn file_name_of(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| p.to_string())
}

// ============================================================
// 阶段①：候选收集 / 库内命中查询
// ============================================================

/// 从音频文件抽取标签、音质、归位目标，构造候选。**只读，不写 DB、不搬文件**。
pub fn candidate_from_audio(
    cfg: &Config,
    audio: &Path,
    mode: FileMode,
    origin: Origin,
) -> Result<Candidate> {
    let meta = extract(audio)?;
    let (name, artist, album) = derive_names(audio, &meta);
    let artist = artist.unwrap_or_default();
    // v0.23.17：format 取 lofty 探测到的真实容器（extract 已写入 meta.format），
    // 不再盲目信文件后缀。Copy/Move 归位文件名用真实格式，避免「MP3 改名 .flac
    // 被错标无损、还按 .flac 归位」；探测不到时 extract 已回退到扩展名。
    let format = meta.format.clone();
    let target = if mode == FileMode::Scan {
        audio.to_path_buf()
    } else {
        target_path(
            cfg,
            &artist,
            &album.clone().unwrap_or_default(),
            &name,
            &format,
        )
    };
    let md = std::fs::metadata(audio)?;
    let size = md.len() as i64;
    Ok(Candidate {
        id: candidate_id(audio, size),
        source: audio.to_string_lossy().to_string(),
        source_lrc: crate::lyrics::find_sidecar(audio)
            .map(|p| p.to_string_lossy().to_string()),
        target: target.to_string_lossy().to_string(),
        name,
        artist,
        album,
        format,
        size,
        mtime: mtime_secs(&md),
        sample_rate: meta.sample_rate.map(|v| v as i64),
        bit_depth: meta.bit_depth.map(|v| v as i64),
        bitrate: meta.bitrate.map(|v| v as i64),
        channels: meta.channels.map(|v| v as i64),
        duration_ms: meta.duration_ms.map(|v| v as i64),
        quality_tier: quality_tier_of(&meta),
        genre: meta.genre.clone(),
        year: meta.year,
        mode,
        origin,
        is_temp: false,
        // 曲源归属由 import.rs 阶段①按入口显式覆盖；扫描 / NCM 回填保持 None。
        source_id: None,
        // NCM 来源由 import.rs 转换后在候选上显式覆盖；其它来源保持 None。
        ncm_origin: None,
        ncm_source_size: None,
    })
}

/// v0.14.0：按统一身份（artist + title + 时长秒级桶）查库内已有记录；
/// `exclude` 用于排除批次自身路径（scan 兜底：否则每个变更文件都跟自己撞）。
/// 时长用 `(duration_ms/1000)` 精确匹配；NULL 时长用 `duration_ms IS NULL` 归入 -1 桶。
/// v0.19.4：按身份取库内全部候选（最多 32 条，保持原 SQL 的 LIMIT 与排序），
/// 已过滤挂起 / `.mt` 路径；`existing_for` 与内存索引共用同一套过滤口径。
pub fn existing_all_for(
    conn: &Connection,
    artist: &str,
    title: &str,
    dur_bucket: i64,
) -> Result<Vec<Existing>> {
    let dur_sql = if dur_bucket < 0 {
        "duration_ms IS NULL"
    } else {
        "duration_ms/1000 = ?3"
    };
    let sql = format!(
        "SELECT local_id, name, artist, format, sample_rate, bit_depth, bitrate, channels,
                duration_ms, quality_tier, file_size, file_path, file_mtime, unavailable, album
         FROM download_records
         WHERE status='downloaded' AND file_path IS NOT NULL
           AND lower(COALESCE(artist,''))=lower(?1)
           AND lower(COALESCE(name,''))=lower(?2)
           AND {dur_sql}
         ORDER BY unavailable DESC, local_id ASC LIMIT 32"
    );
    let mut stmt = conn.prepare(&sql)?;
    let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<Existing> {
        Ok(Existing {
            local_id: r.get(0)?,
            name: r.get(1)?,
            artist: r.get(2)?,
            format: r.get(3)?,
            sample_rate: r.get(4)?,
            bit_depth: r.get(5)?,
            bitrate: r.get(6)?,
            channels: r.get(7)?,
            duration_ms: r.get(8)?,
            quality_tier: r.get(9)?,
            file_size: r.get(10)?,
            file_path: r.get(11)?,
            file_mtime: r.get(12)?,
            unavailable: r.get::<_, i64>(13)? != 0,
            album: r.get(14)?,
        })
    };
    let rows: Vec<Existing> = if dur_bucket < 0 {
        stmt.query_map(params![artist, title], map_row)?.collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        stmt.query_map(params![artist, title, dur_bucket], map_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    Ok(rows
        .into_iter()
        .filter(|e| !e.file_path.contains("pending-duplicates") && !e.file_path.contains(".mt"))
        .collect())
}

/// v0.14.0：按统一身份查库内已有记录；`exclude` 用于排除批次自身路径。
pub fn existing_for(
    conn: &Connection,
    artist: &str,
    title: &str,
    dur_bucket: i64,
    exclude: &[String],
) -> Result<Option<Existing>> {
    Ok(existing_all_for(conn, artist, title, dur_bucket)?
        .into_iter()
        .find(|e| !exclude.iter().any(|p| p == &e.file_path)))
}

// ============================================================
// W3-A′ 判定表（纯函数，便于单测）
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BucketPlan {
    Hold,
    Skip,
    Import,
}

/// v0.14.0 全来源统一判定树：同一「身份」下按质量决定自动跳过或挂起让用户选。
/// - `bucket_count >= 2`：同批多个同身份文件 → Hold（不让 readdir 顺序决定，交用户选版本）
/// - 库内命中 + 质量等价 → Skip（自动跳过，同一首歌从不同曲源导入也走这里）
/// - 库内命中 + 质量不同 → Hold（列出不同质量版本让用户选留哪个）
/// - 库内未命中 → Import
/// `target_same_size` 保留参数但仅作为「无法取元数据时的质量等价兜底」（归位目标已存在且同大小）。
pub fn plan_bucket(
    bucket_count: usize,
    has_existing: bool,
    quality_equiv: bool,
    target_same_size: bool,
) -> BucketPlan {
    if bucket_count >= 2 {
        return BucketPlan::Hold;
    }
    if !has_existing {
        return BucketPlan::Import;
    }
    if quality_equiv || target_same_size {
        BucketPlan::Skip
    } else {
        BucketPlan::Hold
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disposition {
    Imported,
    Updated,
    Skipped,
    /// v1.4.1：命中曲库级黑名单，永不入库（计入 skipped，同时单独计数供前端提示）。
    Blacklisted,
    /// 同源质量等价的自身重复：已确定性选优，其余静默跳过（不建待决策组）。
    IntraSourceSkipped,
    /// 新文件质量明确更好：已自动替换库内旧版本（旧文件进回收站）。
    Upgraded,
    /// 新文件质量明确更差：静默忽略，不建组、不提示、源文件保留。
    LowerQualityIgnored,
    /// v1.3.23：命中已应用决策的候选短路记忆，自动跳过且日志可见，不再重复挂起。
    AlreadyDecided,
    /// v0.17.7：曲源重导命中不可访问记录，原位写回新文件路径并清标（保留 local_id）。
    Restored,
    Held,
    Failed(String),
}

#[derive(Debug, Default)]
pub struct BatchOutcome {
    pub dispositions: Vec<Disposition>,
    pub imported: u32,
    pub updated: u32,
    pub skipped: u32,
    pub blacklist_skipped: u32,
    pub intra_source_skipped: u32,
    pub upgraded: u32,
    pub lower_quality_ignored: u32,
    /// v1.3.23：命中已决策候选短路记忆而自动跳过的数量（计入 skipped）。
    pub already_decided: u32,
    /// v0.17.7：原位恢复（曲源重导命中不可访问记录）的曲目数。
    pub restored: u32,
    pub held: u32,
    pub failed: u32,
}

// ============================================================
// 阶段②：批次结束统一判定 + 落地
// ============================================================

/// 为自动升级构造一个内存中的单候选重复组，复用 `apply_one()` 的成熟替换流程：
/// 旧文件与 .lrc 进回收站、新文件归位、DB 原地 UPDATE 保留播放列表引用。
fn auto_upgrade_group(c: &Candidate, e: &Existing) -> DuplicateGroup {
    let now = now_ms();
    DuplicateGroup {
        id: format!("auto-upgrade-{}-{now}", c.id),
        key: format!("auto-upgrade|{}|{}|{}", e.local_id, c.source, c.size),
        artist: c.artist.clone(),
        title: c.name.clone(),
        format: c.format.clone(),
        origin: c.origin,
        created_at: now,
        existing: Some(e.clone()),
        candidates: vec![c.clone()],
        suggested: None,
        last_choice: None,
    }
}

/// 批次钩子：让调用方在「每首开始归位 / 每首结果落定」时实时上报进度，
/// 并在分桶循环之间协作式检查停止请求。
///
/// 约束：`finalize_with_hook` 对每个候选索引**恰好**触发一次 `on_begin` +
/// `on_settled`（含 Hold 桶的多个索引与取消后未处理的剩余索引），否则
/// `ProgressTracker` 的 `processed` 无法收敛到 `total`。
pub trait BatchHook {
    fn on_begin(&self, index: usize, c: &Candidate);
    fn on_settled(&self, index: usize, c: &Candidate, disposition: &Disposition);
    fn is_cancelled(&self) -> bool;
    /// v0.24.0：判重命中库内曲目时回传其 local_id，供拖入导入「跳过即播放对应歌曲」联动。
    /// 默认空实现，既有 hook（RecordingHook / 启动扫描）零改动。
    fn on_existing(&self, _index: usize, _existing: &Existing) {}
}

/// 把候选按三元组分桶，批次结束统一判定；只在这一步写 DB / 搬文件 / 登记挂起组。
/// 保留原签名作为薄包装，启动扫描（`library.rs`）与其它调用方零改动。
pub fn finalize(
    cfg: &Config,
    conn: &Connection,
    candidates: &[Candidate],
) -> Result<BatchOutcome> {
    finalize_with_hook(cfg, conn, candidates, None)
}

/// 带可选钩子的批次实现。`hook=None` 时与原 `finalize` 行为逐字等价。
///
/// 停止语义：分桶循环开始前检查取消标志，命中则**跳过剩余桶**，已入库结果不回滚；
/// 剩余索引在补结算循环里按预填的 `Skipped` 结算，保证进度收敛到总数。
pub fn finalize_with_hook(
    cfg: &Config,
    conn: &Connection,
    candidates: &[Candidate],
    hook: Option<&dyn BatchHook>,
) -> Result<BatchOutcome> {
    finalize_with_hook_inner(cfg, conn, candidates, hook, None)
}

/// v0.19.4：导入路径专用——一次性把库内身份索引读入内存，避免每首歌一次 SQL；
/// 每次写库后按身份重载，判重结果与 `finalize_with_hook` 一致。
pub fn finalize_with_hook_indexed(
    cfg: &Config,
    conn: &Connection,
    candidates: &[Candidate],
    hook: Option<&dyn BatchHook>,
    index: &mut IdentityIndex,
) -> Result<BatchOutcome> {
    finalize_with_hook_inner(cfg, conn, candidates, hook, Some(index))
}

fn finalize_with_hook_inner(
    cfg: &Config,
    conn: &Connection,
    candidates: &[Candidate],
    hook: Option<&dyn BatchHook>,
    mut identity_index: Option<&mut IdentityIndex>,
) -> Result<BatchOutcome> {
    let n = candidates.len();
    let mut out = BatchOutcome {
        dispositions: vec![Disposition::Skipped; n],
        ..Default::default()
    };
    let mut settled = vec![false; n];
    let mut buckets: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut store = read_store(cfg);
    let mut dirty = false;
    let mut log_buf: Vec<LogEntry> = Vec::new();
    // v1.3.23：已决策候选短路记忆按需加载（仅在库内身份命中且有待决策候选时读一次 JSONL）。
    let mut decided_memory: Option<HashSet<(String, i64)>> = None;
    // v1.4.0：黑名单按「歌名+歌手+专辑」在分桶前拦截，永不入库、不建重复组、不触发自动替换。
    // v1.7.6：规则键在循环外一次加载，避免逐候选反复读盘 / 解析 blacklist.json。
    // 逐首结算 on_begin/on_settled，保证 hook 契约「每个候选恰好一次」。
    let blacklist_keys = blacklist::load_keys(cfg);
    let mut blacklisted = vec![false; n];
    for (i, c) in candidates.iter().enumerate() {
        if blacklist_keys.contains(&blacklist::key(&c.name, Some(&c.artist), c.album.as_deref())) {
            blacklisted[i] = true;
            if let Some(h) = hook { h.on_begin(i, c); }
            out.skipped += 1;
            out.blacklist_skipped += 1;
            out.dispositions[i] = Disposition::Blacklisted;
            log_for_candidate(&mut log_buf, "blacklist", c, "ok", Some("黑名单拦截，不入库"));
            if let Some(h) = hook { h.on_settled(i, c, &out.dispositions[i]); }
            settled[i] = true;
        }
    }
    for (i, c) in candidates.iter().enumerate() {
        if blacklisted[i] {
            continue;
        }
        // v0.14.0：按统一身份（artist+title+时长桶）分桶，跨曲源同歌同身份。
        buckets.entry(c.identity()).or_default().push(i);
    }

    for (_key, idxs) in buckets {
        if hook.is_some_and(|h| h.is_cancelled()) {
            break;
        }
        let exclude: Vec<String> = idxs.iter().map(|&i| candidates[i].source.clone()).collect();
        // 源内自身重复且质量等价：确定性选优，其余仅静默结算，不进查重判定树。
        let winner = plan_intra_source_winner(candidates, &idxs);
        let (mut effective, intra_skipped): (Vec<usize>, Vec<usize>) = match winner {
            Some(w) => (
                vec![w],
                idxs.iter().copied().filter(|&i| i != w).collect(),
            ),
            None => (idxs.clone(), Vec::new()),
        };
        let mut first = &candidates[effective[0]];
        let mut bucket = duration_bucket(first.duration_ms);
        let mut existing = match identity_index.as_deref_mut() {
            Some(index) => index.get(&first.artist, &first.name, bucket, &exclude),
            None => existing_for(conn, &first.artist, &first.name, bucket, &exclude)?,
        };
        // v0.24.1：拖入的文件就是库内那条记录本身时，exclude 会把「自己」排除，
        // existing 落空 → 判成 Import 并在落库时把 source_kind 覆盖成新曲源。
        // 按同路径找回自身（身份/时长桶已由 buckets 保证一致），标记为同路径跳过。
        let mut self_path_skip = false;
        if existing.is_none() {
            if let Some(e) = existing_all_for(conn, &first.artist, &first.name, bucket)?
                .into_iter()
                .find(|e| e.file_path == first.source && !e.unavailable)
            {
                existing = Some(e);
                self_path_skip = true;
            }
        }
        // v0.24.0：把命中的库内曲目 local_id 回传给 hook（跳过/升级时前端要播放对应歌曲）。
        if let (Some(h), Some(e)) = (hook, existing.as_ref()) {
            for &i in &effective {
                h.on_existing(i, e);
            }
        }
        // v0.24.1：同一文件已在库 → 直接跳过，不动文件、不改 source_kind / local_id。
        if self_path_skip {
            for &i in &effective {
                if let Some(h) = hook { h.on_begin(i, &candidates[i]); }
                out.skipped += 1;
                out.dispositions[i] = Disposition::Skipped;
                log_for_candidate(&mut log_buf, "skip", &candidates[i], "ok", Some("已在曲库中（同一文件）"));
                if let Some(h) = hook { h.on_settled(i, &candidates[i], &out.dispositions[i]); }
                settled[i] = true;
            }
            continue;
        }
        // v1.3.23：已应用决策且仍留在原位的候选，若路径/大小未变、库内身份仍在 → 自动跳过，
        // 不再重复挂起同一组；命中项逐首写 skipped 日志，进度面板可见「已决策，自动跳过」。
        // 必须早于 quality_direction（否则被放弃的高质量副本又会触发自动升级循环）。
        if existing.is_some() {
            let memory = decided_memory.get_or_insert_with(|| decided_source_keys(cfg));
            let mut kept = Vec::new();
            for &i in &effective {
                let c = &candidates[i];
                if memory.contains(&(c.source.to_lowercase(), c.size)) {
                    if let Some(h) = hook { h.on_begin(i, c); }
                    out.skipped += 1;
                    out.already_decided += 1;
                    out.dispositions[i] = Disposition::AlreadyDecided;
                    log_for_candidate(&mut log_buf, "decided_skip", c, "ok", Some("已决策，自动跳过"));
                    if let Some(h) = hook { h.on_settled(i, c, &out.dispositions[i]); }
                    settled[i] = true;
                } else {
                    kept.push(i);
                }
            }
            if kept.is_empty() {
                for i in intra_skipped {
                    if let Some(h) = hook { h.on_begin(i, &candidates[i]); }
                    out.intra_source_skipped += 1;
                    out.dispositions[i] = Disposition::IntraSourceSkipped;
                    if let Some(h) = hook { h.on_settled(i, &candidates[i], &out.dispositions[i]); }
                    settled[i] = true;
                }
                continue;
            }
            effective = kept;
            first = &candidates[effective[0]];
            bucket = duration_bucket(first.duration_ms);
        }
        // v0.17.7：曲源重导命中不可访问记录 → 原位恢复（保留 local_id、清标），
        // 跳过质量判定（旧文件已不在，无从比较）。Scan 路径不在此处理 —— 文件放回原路径
        // 由 scan_library 的 reconcile_unavailable 清标；这里只认非 Scan 的新文件导入。
        let mut restored = false;
        if effective.len() == 1
            && first.mode != FileMode::Scan
            && existing.as_ref().is_some_and(|e| e.unavailable)
            && Path::new(&first.source).is_file()
        {
            let i = effective[0];
            if let Some(h) = hook { h.on_begin(i, &candidates[i]); }
            let e = existing.as_ref().unwrap();
            match restore_candidate(conn, &candidates[i], e) {
                Ok(_) => {
                    out.restored += 1;
                    out.dispositions[i] = Disposition::Restored;
                    if let Some(index) = identity_index.as_deref_mut() {
                        index.reload_identity(conn, &candidates[i].artist, &candidates[i].name, duration_bucket(candidates[i].duration_ms))?;
                    }
                    log_for_candidate(&mut log_buf,"restore", &candidates[i], "ok", Some("曲源重导：已原位恢复不可访问曲目"));
                }
                Err(err) => {
                    out.failed += 1;
                    out.dispositions[i] = Disposition::Failed(err.to_string());
                    log_for_candidate(&mut log_buf,"failed", &candidates[i], "error", Some(&err.to_string()));
                }
            }
            if let Some(h) = hook { h.on_settled(i, &candidates[i], &out.dispositions[i]); }
            settled[i] = true;
            restored = true;
        }
        if restored {
            // 恢复分支跳过主判定，但同源落选副本仍需结算，保证进度/计数收敛。
            for i in intra_skipped {
                if let Some(h) = hook { h.on_begin(i, &candidates[i]); }
                out.intra_source_skipped += 1;
                out.dispositions[i] = Disposition::IntraSourceSkipped;
                if let Some(h) = hook { h.on_settled(i, &candidates[i], &out.dispositions[i]); }
                settled[i] = true;
            }
            continue;
        }
        let target_same_size = Path::new(&first.target)
            .metadata()
            .map(|m| m.len() as i64 == first.size)
            .unwrap_or(false);
        // v1.5.6 统一质量判定：身份命中前提下按物理指标比较，跨格式可比。
        let quality_equiv = existing
            .as_ref()
            .is_some_and(|e| quality_equivalent(QualityMetrics::from(first), QualityMetrics::from(e)));
        let plan = plan_bucket(
            effective.len(),
            existing.is_some(),
            quality_equiv,
            target_same_size,
        );
        // v0.16.19：有方向的质量处置，只在「批次内单候选 + 命中库内版本」时启用。
        let direction = existing
            .as_ref()
            .map(|e| quality_direction(&candidates[effective[0]], e));
        let mut auto_handled = false;
        if effective.len() == 1 && existing.is_some() {
            let i = effective[0];
            match direction {
                Some(QualityDirection::Better) => {
                    if let Some(h) = hook { h.on_begin(i, &candidates[i]); }
                    let group = auto_upgrade_group(&candidates[i], existing.as_ref().unwrap());
                    match apply_one(cfg, conn, &group, &candidates[i].id) {
                        Ok(()) => {
                            out.upgraded += 1;
                            out.dispositions[i] = Disposition::Upgraded;
                            if let Some(index) = identity_index.as_deref_mut() {
                                index.reload_identity(conn, &candidates[i].artist, &candidates[i].name, duration_bucket(candidates[i].duration_ms))?;
                            }
                            log_for_candidate(&mut log_buf,"upgrade", &candidates[i], "ok", Some("质量更好，已自动替换旧版本"));
                        }
                        Err(e) => {
                            out.failed += 1;
                            out.dispositions[i] = Disposition::Failed(e.to_string());
                            log_for_candidate(&mut log_buf,"failed", &candidates[i], "error", Some(&e.to_string()));
                        }
                    }
                    if let Some(h) = hook { h.on_settled(i, &candidates[i], &out.dispositions[i]); }
                    settled[i] = true;
                    auto_handled = true;
                }
                Some(QualityDirection::Worse) => {
                    if let Some(h) = hook { h.on_begin(i, &candidates[i]); }
                    out.lower_quality_ignored += 1;
                    out.dispositions[i] = Disposition::LowerQualityIgnored;
                    log_for_candidate(&mut log_buf,"lower_quality", &candidates[i], "ok", Some("质量低于库内版本，静默忽略"));
                    if let Some(h) = hook { h.on_settled(i, &candidates[i], &out.dispositions[i]); }
                    settled[i] = true;
                    auto_handled = true;
                }
                _ => {}
            }
        }
        if !auto_handled {
        match plan {
            BucketPlan::Import => {
                let i = effective[0];
                if let Some(h) = hook {
                    h.on_begin(i, &candidates[i]);
                }
                match import_candidate(cfg, conn, &candidates[i]) {
                    Ok(inserted) => {
                        out.dispositions[i] = if inserted {
                            out.imported += 1;
                            Disposition::Imported
                        } else {
                            out.updated += 1;
                            Disposition::Updated
                        };
                        if let Some(index) = identity_index.as_deref_mut() {
                            index.reload_identity(conn, &candidates[i].artist, &candidates[i].name, duration_bucket(candidates[i].duration_ms))?;
                        }
                        log_for_candidate(&mut log_buf,"import", &candidates[i], "ok", None);
                    }
                    Err(e) => {
                        out.failed += 1;
                        out.dispositions[i] = Disposition::Failed(e.to_string());
                        log_for_candidate(&mut log_buf,"failed", &candidates[i], "error", Some(&e.to_string()));
                    }
                }
                if let Some(h) = hook {
                    h.on_settled(i, &candidates[i], &out.dispositions[i]);
                }
                settled[i] = true;
            }
            BucketPlan::Skip => {
                let i = effective[0];
                if let Some(h) = hook {
                    h.on_begin(i, &candidates[i]);
                }
                out.skipped += 1;
                out.dispositions[i] = Disposition::Skipped;
                log_for_candidate(&mut log_buf,"skip", &candidates[i], "ok", Some("同大小，静默跳过"));
                if let Some(h) = hook {
                    h.on_settled(i, &candidates[i], &out.dispositions[i]);
                }
                settled[i] = true;
            }
            BucketPlan::Hold => {
                for &i in &effective {
                    if let Some(h) = hook {
                        h.on_begin(i, &candidates[i]);
                    }
                }
                match register_group(cfg, &candidates, &effective, existing, &mut store) {
                    Ok(_) => {
                        for &i in &effective {
                            out.held += 1;
                            out.dispositions[i] = Disposition::Held;
                            log_for_candidate(&mut log_buf,"hold", &candidates[i], "ok", Some("重复组待决策"));
                        }
                        dirty = true;
                    }
                    Err(e) => {
                        for &i in &effective {
                            out.failed += 1;
                            out.dispositions[i] = Disposition::Failed(e.to_string());
                            log_for_candidate(&mut log_buf,"failed", &candidates[i], "error", Some(&e.to_string()));
                        }
                    }
                }
                for &i in &effective {
                    if let Some(h) = hook {
                        h.on_settled(i, &candidates[i], &out.dispositions[i]);
                    }
                    settled[i] = true;
                }
            }
        }
        }
        // 同源质量等价的落选副本：逐首结算进度，但不建组、不 toast、不搬文件。
        for i in intra_skipped {
            if let Some(h) = hook {
                h.on_begin(i, &candidates[i]);
            }
            out.intra_source_skipped += 1;
            out.dispositions[i] = Disposition::IntraSourceSkipped;
            log_for_candidate(&mut log_buf,"intra_skip", &candidates[i], "ok", Some("同源质量等价重复，已自动选优"));
            if let Some(h) = hook {
                h.on_settled(i, &candidates[i], &out.dispositions[i]);
            }
            settled[i] = true;
        }
    }
    // 补结算：取消跳过的桶 / 任何未被上面覆盖的索引，按预填的 Skipped 收敛。
    for i in 0..n {
        if settled[i] {
            continue;
        }
        if let Some(h) = hook {
            h.on_begin(i, &candidates[i]);
            h.on_settled(i, &candidates[i], &out.dispositions[i]);
        }
    }
    // 先落日志再写挂起 store：即使 store 写失败，已发生的判重事件也不丢。
    append_log_batch(cfg, &log_buf);
    if dirty {
        write_store(cfg, &store)?;
    }
    Ok(out)
}

/// 幂等登记（未决期）：同一 (三元组 + 源路径 + 大小) 组已存在时不重复追加。
fn register_group(
    cfg: &Config,
    candidates: &[Candidate],
    idxs: &[usize],
    existing: Option<Existing>,
    store: &mut PendingStore,
) -> Result<()> {
    let first = &candidates[idxs[0]];
    let mut parts: Vec<String> = idxs
        .iter()
        .map(|&i| format!("{}\u{1f}{}", candidates[i].source.to_lowercase(), candidates[i].size))
        .collect();
    parts.sort();
    let key = stable_hash(&format!("{}\u{1f}{}", first.triple().key(), parts.join("\u{1e}")));
    if store.groups.iter().any(|g| g.key == key) {
        return Ok(()); // 幂等：不重复追加
    }

    let mut staged: Vec<Candidate> = Vec::new();
    for &i in idxs {
        let mut c = candidates[i].clone();
        if c.stage_on_hold() {
            stage_candidate_into_pending(cfg, &mut c)?;
        }
        staged.push(c);
    }
    let group = DuplicateGroup {
        id: stable_hash(&format!("{key}\u{1f}{}", now_ms())),
        key,
        artist: first.artist.clone(),
        title: first.name.clone(),
        format: first.format.clone(),
        origin: first.origin,
        created_at: now_ms(),
        existing: existing.clone(),
        candidates: staged,
        suggested: None,
        last_choice: None,
    };
    let (suggested, last_choice) = decision_hint(cfg, &group);
    let mut group = group;
    group.suggested = suggested;
    group.last_choice = last_choice;
    store.groups.push(group);
    Ok(())
}

/// 把曲库内文件 / NCM 临时产物 rename 进 `.mt/pending-duplicates/`（S1），同名 .lrc 一并搬走（W14）。
fn stage_candidate_into_pending(cfg: &Config, c: &mut Candidate) -> Result<()> {
    let dir = pending_dir(cfg);
    std::fs::create_dir_all(&dir)?;
    let src = PathBuf::from(&c.source);
    if !src.is_file() {
        return Ok(()); // 文件已不在（外部删掉）：只登记，不阻断整组
    }
    let dest = unique_destination(&dir, src.file_name().unwrap_or_default());
    std::fs::rename(&src, &dest)
        .with_context(|| format!("无法挂起重复文件：{}", src.display()))?;
    let mut lrc = None;
    if let Some(p) = c.source_lrc.clone() {
        let lp = PathBuf::from(&p);
        if lp.is_file() {
            let ld = unique_destination(&dir, lp.file_name().unwrap_or_default());
            std::fs::rename(&lp, &ld)?;
            lrc = Some(ld.to_string_lossy().to_string());
        }
    }
    c.source_lrc = lrc;
    c.source = dest.to_string_lossy().to_string();
    Ok(())
}

/// 正常入库：ImportMode 决定 copy / move，Scan 原地不动只刷新元数据；随后 upsert（幂等键 = file_path）。
/// v0.17.7：曲源重导的原位恢复 —— 把新文件搬到旧记录路径并清标写回元数据，
/// 保留原 local_id → 播放列表 / 收藏引用全保留。返回旧记录的 local_id。
fn restore_candidate(conn: &Connection, c: &Candidate, e: &Existing) -> Result<i64> {
    let src = Path::new(&c.source);
    let target = PathBuf::from(&e.file_path);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if c.mode != FileMode::Scan && src != target.as_path() {
        match c.mode {
            FileMode::Copy => { std::fs::copy(src, &target)?; }
            FileMode::Move => { std::fs::rename(src, &target)?; }
            FileMode::Scan => {}
        }
    }
    if let Some(lrc) = &c.source_lrc {
        let lp = PathBuf::from(lrc);
        if lp.is_file() && c.mode != FileMode::Scan {
            let dst = target.with_extension("lrc");
            if c.mode == FileMode::Move {
                if std::fs::rename(&lp, &dst).is_err() { let _ = std::fs::copy(&lp, &dst); }
            } else {
                let _ = std::fs::copy(&lp, &dst);
            }
        }
    }
    let md = std::fs::metadata(&target)?;
    db::restore_unavailable_record(
        conn,
        e.local_id,
        &target.to_string_lossy(),
        md.len() as i64,
        mtime_secs(&md),
        Some(&c.format),
        c.sample_rate,
        c.bit_depth,
        c.bitrate,
        c.channels,
        c.duration_ms,
        Some(&c.quality_tier),
        c.genre.as_deref(),
        c.year,
    )?;
    Ok(e.local_id)
}

fn import_candidate(_cfg: &Config, conn: &Connection, c: &Candidate) -> Result<bool> {
    let src = Path::new(&c.source);
    let target = PathBuf::from(&c.target);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if c.mode != FileMode::Scan && src != target.as_path() {
        match c.mode {
            FileMode::Copy => {
                std::fs::copy(src, &target)?;
            }
            FileMode::Move => {
                std::fs::rename(src, &target)?;
            }
            FileMode::Scan => {}
        }
    }
    // W14：同名 .lrc 随被采用的音频一起归位。
    if let Some(lrc) = &c.source_lrc {
        let lp = PathBuf::from(lrc);
        if lp.is_file() && c.mode != FileMode::Scan {
            let dst = target.with_extension("lrc");
            let moved = if c.mode == FileMode::Move {
                std::fs::rename(&lp, &dst).is_ok()
            } else {
                false
            };
            if !moved {
                let _ = std::fs::copy(&lp, &dst);
            }
        }
    }
    let md = std::fs::metadata(&target)?;
    let inserted = db::upsert_local_record_with_source(
        conn,
        &target.to_string_lossy(),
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
        md.len() as i64,
        mtime_secs(&md),
        file_created_ms(&target),
        c.genre.as_deref(),
        c.year,
        c.source_id.as_deref(),
        c.ncm_origin.as_ref().map(|(id, name)| (id.as_str(), name.as_str())),
        c.ncm_source_size,
    )?;
    Ok(inserted)
}

// ============================================================
// 批量决策
// ============================================================

#[derive(Debug, Clone, Deserialize)]
pub struct DecisionInput {
    pub group_id: String,
    /// `"existing"` = 保留库内那份；否则为某个 candidate.id = 采用新文件。
    pub choice: String,
}

#[derive(Debug, Default)]
pub struct DecisionSummary {
    pub applied: u32,
    pub failed: Vec<String>,
}

/// 提交决策：只处理传入的组，未列出的组保持挂起（「稍后处理」/关弹窗 = 不调此接口）。
pub fn apply_decisions(
    cfg: &Config,
    conn: &Connection,
    inputs: &[DecisionInput],
) -> Result<DecisionSummary> {
    let mut store = read_store(cfg);
    let mut out = DecisionSummary::default();
    for input in inputs {
        let Some(pos) = store.groups.iter().position(|g| g.id == input.group_id) else {
            out.failed.push(format!("{}：重复组不存在或已处理", input.group_id));
            continue;
        };
        let group = store.groups[pos].clone();
        if group_blacklisted(cfg, &group) {
            for c in &group.candidates {
                if c.stage_on_hold() {
                    let _ = discard_candidate(cfg, c);
                }
            }
            store.groups.remove(pos);
            out.applied += 1;
            append_log(cfg, LogEntry {
                ts: now_ms(),
                origin: group.origin.as_str().to_string(),
                action: "blacklist".to_string(),
                result: "ok".to_string(),
                group_id: Some(group.id.clone()),
                group_key: Some(group.key.clone()),
                source: None,
                target: None,
                artist: Some(group.artist.clone()),
                title: Some(group.title.clone()),
                format: Some(group.format.clone()),
                size: None,
                note: Some("黑名单拦截，挂起组已跳过".to_string()),
                choice: None,
                existing_size: None,
                existing_mtime: None,
                candidate_sizes: group.candidates.iter().map(|c| c.size).collect(),
                decided_sources: Vec::new(),
                decision_version: 0,
            });
            continue;
        }
        match apply_one(cfg, conn, &group, &input.choice) {
            Ok(()) => {
                store.groups.remove(pos);
                out.applied += 1;
                append_log(
                    cfg,
                    LogEntry {
                        ts: now_ms(),
                        origin: group.origin.as_str().to_string(),
                        action: "decision".to_string(),
                        result: "ok".to_string(),
                        group_id: Some(group.id.clone()),
                        group_key: Some(group.key.clone()),
                        source: None,
                        target: group.existing.as_ref().map(|e| e.file_path.clone()),
                        artist: Some(group.artist.clone()),
                        title: Some(group.title.clone()),
                        format: Some(group.format.clone()),
                        size: None,
                        note: None,
                        choice: Some(input.choice.clone()),
                        existing_size: group.existing.as_ref().map(|e| e.file_size),
                        existing_mtime: group.existing.as_ref().and_then(|e| e.file_mtime),
                        candidate_sizes: group.candidates.iter().map(|c| c.size).collect(),
                        decided_sources: retained_candidate_sources(cfg, &group),
                        decision_version: cfg.import.decision_version,
                    },
                );
            }
            Err(e) => out.failed.push(format!("{}：{e}", input.group_id)),
        }
    }
    write_store(cfg, &store)?;
    Ok(out)
}

/// v1.3.13：带进度的决策提交（GUI 批量应用入口）。
/// 与 `apply_decisions` 同语义（只处理传入组），但：
/// - 每组 `begin_file` / `advance` / `end_file` 上报 `ProgressTracker`，前端复用统一进度面板；
/// - 写连接 `conn` 只在最终 `upsert_chosen` 的一小段短暂持有，大文件复制/移动/回收站不堵其它写请求；
/// - 每组写库前校验收藏代次，切库后不继续写旧库。
pub fn apply_decisions_with_progress(
    cfg: &Config,
    conn: &Arc<Mutex<Connection>>,
    inputs: &[DecisionInput],
    tracker: &crate::progress::ProgressTracker,
    epoch: &Arc<std::sync::atomic::AtomicU64>,
    expected_epoch: u64,
) -> Result<DecisionSummary> {
    use crate::progress::{EntryStatus, ImportAction};
    use std::sync::atomic::Ordering;

    let mut store = read_store(cfg);
    let mut out = DecisionSummary::default();
    tracker.set_total(inputs.len() as u32);
    for input in inputs {
        let Some(pos) = store.groups.iter().position(|g| g.id == input.group_id) else {
            tracker.begin_file(&input.group_id);
            out.failed.push(format!("{}：重复组不存在或已处理", input.group_id));
            tracker.advance();
            tracker.end_file(EntryStatus::Failed);
            continue;
        };
        let group = store.groups[pos].clone();
        let label = format!("{} - {}", group.artist, group.title);
        tracker.begin_file(&label);
        if group_blacklisted(cfg, &group) {
            for c in &group.candidates {
                if c.stage_on_hold() {
                    let _ = discard_candidate(cfg, c);
                }
            }
            store.groups.remove(pos);
            out.applied += 1;
            append_log(cfg, LogEntry {
                ts: now_ms(),
                origin: group.origin.as_str().to_string(),
                action: "blacklist".to_string(),
                result: "ok".to_string(),
                group_id: Some(group.id.clone()),
                group_key: Some(group.key.clone()),
                source: None,
                target: None,
                artist: Some(group.artist.clone()),
                title: Some(group.title.clone()),
                format: Some(group.format.clone()),
                size: None,
                note: Some("黑名单拦截，挂起组已跳过".to_string()),
                choice: None,
                existing_size: None,
                existing_mtime: None,
                candidate_sizes: group.candidates.iter().map(|c| c.size).collect(),
                decided_sources: Vec::new(),
                decision_version: 0,
            });
            tracker.advance();
            tracker.end_file(EntryStatus::Skipped);
            continue;
        }
        let res = apply_one_files(cfg, &group, &input.choice).and_then(|maybe| {
            if let Some((target, chosen)) = maybe {
                if epoch.load(Ordering::Acquire) != expected_epoch {
                    anyhow::bail!("曲库已切换，请重试当前操作");
                }
                let c = conn.lock().unwrap();
                upsert_chosen(&c, &target, &chosen)?;
            }
            Ok(())
        });
        match res {
            Ok(()) => {
                store.groups.remove(pos);
                out.applied += 1;
                append_log(
                    cfg,
                    LogEntry {
                        ts: now_ms(),
                        origin: group.origin.as_str().to_string(),
                        action: "decision".to_string(),
                        result: "ok".to_string(),
                        group_id: Some(group.id.clone()),
                        group_key: Some(group.key.clone()),
                        source: None,
                        target: group.existing.as_ref().map(|e| e.file_path.clone()),
                        artist: Some(group.artist.clone()),
                        title: Some(group.title.clone()),
                        format: Some(group.format.clone()),
                        size: None,
                        note: None,
                        choice: Some(input.choice.clone()),
                        existing_size: group.existing.as_ref().map(|e| e.file_size),
                        existing_mtime: group.existing.as_ref().and_then(|e| e.file_mtime),
                        candidate_sizes: group.candidates.iter().map(|c| c.size).collect(),
                        decided_sources: retained_candidate_sources(cfg, &group),
                        decision_version: cfg.import.decision_version,
                    },
                );
                tracker.advance();
                tracker.end_file(EntryStatus::Imported);
            }
            Err(e) => {
                out.failed.push(format!("{}：{e}", input.group_id));
                tracker.log(ImportAction::Move, &label, EntryStatus::Failed, &e.to_string());
                tracker.advance();
                tracker.end_file(EntryStatus::Failed);
            }
        }
    }
    write_store(cfg, &store)?;
    Ok(out)
}

/// v1.4.0：挂起组内任一候选或库内版本命中黑名单，则整组不得入库。
fn group_blacklisted(cfg: &Config, group: &DuplicateGroup) -> bool {
    let keys = blacklist::load_keys(cfg);
    if let Some(e) = &group.existing {
        if keys.contains(&blacklist::key(&e.name, e.artist.as_deref(), e.album.as_deref())) {
            return true;
        }
    }
    group.candidates.iter().any(|c| {
        keys.contains(&blacklist::key(&c.name, Some(&c.artist), c.album.as_deref()))
    })
}

fn apply_one(cfg: &Config, conn: &Connection, group: &DuplicateGroup, choice: &str) -> Result<()> {
    match apply_one_files(cfg, group, choice)? {
        Some((target, chosen)) => upsert_chosen(conn, &target, &chosen),
        None => Ok(()),
    }
}

/// 文件阶段：替换 / 归位 / 回收站 / .lrc，全部不碰 DB 连接。
fn apply_one_files(
    cfg: &Config,
    group: &DuplicateGroup,
    choice: &str,
) -> Result<Option<(PathBuf, Candidate)>> {
    if choice == "existing" {
        // W1① / P3：manual 的 Copy / Move 源文件原位不动；scan / NCM 临时产物进 `.mt/trash/`。
        for c in &group.candidates {
            if c.stage_on_hold() {
                discard_candidate(cfg, c)?;
            }
        }
        return Ok(None);
    }
    let chosen = group
        .candidates
        .iter()
        .find(|c| c.id == choice)
        .ok_or_else(|| anyhow!("所选文件不在该重复组内"))?;

    // C3①：库内已有记录 → 原地替换其 file_path，保留 local_id 与全部播放列表引用。
    // W2①：组内全是新文件 → 选中的按正常归位路径新建 local_id。
    let target = crate::library::ensure_within_library(
        cfg,
        Path::new(
            &group
                .existing
                .as_ref()
                .map(|e| e.file_path.clone())
                .unwrap_or_else(|| chosen.target.clone()),
        ),
    )?;
    let src = PathBuf::from(&chosen.source);
    if !src.is_file() {
        return Err(anyhow!("所选文件已不在磁盘：{}", src.display()));
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // 被替换的旧文件 + 它的 .lrc 一起进回收站（不做不可逆删除）。
    if target.exists() && target != src {
        // v0.25.0：登记为「自动替换」条目（只可彻底删除）。旧版本元数据取库内 existing。
        let old_meta = group.existing.as_ref();
        if let Some(dest) = move_to_trash(cfg, &target)? {
            let old_stored = dest.file_name().unwrap_or_default().to_string_lossy().to_string();
            let _ = crate::trash::register_auto(cfg, &target, old_stored, crate::trash::AutoMeta {
                name: old_meta.map(|e| e.name.clone()).unwrap_or_default(),
                artist: old_meta.and_then(|e| e.artist.clone()),
                album: old_meta.and_then(|e| e.album.clone()),
                duration_ms: old_meta.and_then(|e| e.duration_ms),
                format: old_meta.and_then(|e| e.format.clone()),
                sample_rate: old_meta.and_then(|e| e.sample_rate),
                bit_depth: old_meta.and_then(|e| e.bit_depth),
                bitrate: old_meta.and_then(|e| e.bitrate),
                channels: old_meta.and_then(|e| e.channels),
                quality_tier: old_meta.and_then(|e| e.quality_tier.clone()),
                file_size: old_meta.map(|e| e.file_size).unwrap_or(0),
                source_kind: db::UNSPECIFIED_SOURCE.to_string(),
            });
        }
        let old_lrc = target.with_extension("lrc");
        if old_lrc.is_file() {
            move_to_trash(cfg, &old_lrc)?;
        }
    }
    match chosen.mode {
        FileMode::Copy => {
            std::fs::copy(&src, &target)?;
        }
        _ => {
            std::fs::rename(&src, &target)?;
        }
    }
    // W14：采用新的 → 同名 .lrc 随新文件归位；Copy 模式下源 .lrc 留在原处。
    if let Some(lrc) = &chosen.source_lrc {
        let lp = PathBuf::from(lrc);
        if lp.is_file() {
            let dst = target.with_extension("lrc");
            let moved = if chosen.mode == FileMode::Copy {
                false
            } else {
                std::fs::rename(&lp, &dst).is_ok()
            };
            if !moved {
                let _ = std::fs::copy(&lp, &dst);
            }
        }
    }
    // 未采用方：scan / NCM 临时产物连同 .lrc 进 trash；manual 源文件保持原位。
    for c in &group.candidates {
        if c.id != chosen.id && c.stage_on_hold() {
            discard_candidate(cfg, c)?;
        }
    }
    Ok(Some((target, chosen.clone())))
}

/// DB 阶段：复用旧 file_path 走 UPDATE，保留 local_id 与播放列表引用；同时把归属
/// 改成新文件的曲源，前端重新分组即「从原列表删除、在新列表添加」。
/// 旧 pending JSON 无来源信息时显式归「未指定来源」（不能传 None，那会保留旧归属）。
fn upsert_chosen(conn: &Connection, target: &Path, chosen: &Candidate) -> Result<()> {
    let md = std::fs::metadata(target)?;
    let source_id = chosen
        .source_id
        .as_deref()
        .unwrap_or(db::UNSPECIFIED_SOURCE);
    db::upsert_local_record_with_source(
        conn,
        &target.to_string_lossy(),
        &chosen.name,
        Some(&chosen.artist),
        chosen.album.as_deref(),
        chosen.duration_ms,
        Some(&chosen.format),
        chosen.sample_rate,
        chosen.bit_depth,
        chosen.bitrate,
        chosen.channels,
        Some(&chosen.quality_tier),
        md.len() as i64,
        mtime_secs(&md),
        file_created_ms(&target),
        chosen.genre.as_deref(),
        chosen.year,
        Some(source_id),
        chosen.ncm_origin.as_ref().map(|(id, name)| (id.as_str(), name.as_str())),
        chosen.ncm_source_size,
    )?;
    Ok(())
}

fn discard_candidate(cfg: &Config, c: &Candidate) -> Result<()> {
    move_to_trash(cfg, Path::new(&c.source))?;
    if let Some(lrc) = &c.source_lrc {
        let p = Path::new(lrc);
        if p.is_file() {
            move_to_trash(cfg, p)?;
        }
    }
    Ok(())
}

/// 把文件移入回收站，返回实际落地的目标路径（同名会加 _1/_2 后缀）。
fn move_to_trash(cfg: &Config, path: &Path) -> Result<Option<PathBuf>> {
    if !path.exists() {
        return Ok(None);
    }
    let dir = cfg.paths.app_data.join("trash");
    std::fs::create_dir_all(&dir)?;
    let dest = unique_destination(&dir, path.file_name().unwrap_or_default());
    std::fs::rename(path, &dest)
        .with_context(|| format!("无法移入回收站：{}", path.display()))?;
    Ok(Some(dest))
}

/// 试听寻址：只按 candidate id 从挂起组里取路径，不接受请求方传入任意路径。
pub fn preview_path(cfg: &Config, candidate_id: &str) -> Option<PathBuf> {
    let groups = pending_groups(cfg);
    let c = groups
        .iter()
        .flat_map(|g| g.candidates.iter())
        .find(|c| c.id == candidate_id)?;
    let p = PathBuf::from(&c.source);
    if p.is_file() && is_playable_audio(&p) {
        Some(p)
    } else {
        None
    }
}

// ============================================================
// 单测
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_periodic_channel_is_only_for_sync_sources() {
        assert!(Origin::ProtectedSync.is_periodic());
        assert!(Origin::EncryptedBackfill.is_periodic());
        assert!(!Origin::Manual.is_periodic());
        assert!(!Origin::Scan.is_periodic());
        assert_eq!(Origin::ProtectedSync.as_str(), "netease-sync");
        assert_eq!(Origin::Manual.as_str(), "manual");
    }

    #[test]
    fn triple_key_ignores_case_but_distinguishes_format() {
        let a = Triple::new("Alan Walker", "Faded", "FLAC").key();
        let b = Triple::new("alan walker", "FADED", "flac").key();
        let c = Triple::new("Alan Walker", "Faded", "mp3").key();
        assert_eq!(a, b, "大小写不应产生不同重复组");
        assert_ne!(a, c, "flac / mp3 不算重复（C2）");
    }

    #[test]
    fn plan_bucket_unified_identity_quality_table() {
        use BucketPlan::*;
        // A：同批 ≥2 个同身份文件 → Hold（不区分曲源，不让 readdir 顺序决定版本）
        assert_eq!(plan_bucket(2, false, false, false), Hold);
        assert_eq!(plan_bucket(2, true, true, false), Hold);
        assert_eq!(plan_bucket(3, true, false, true), Hold);
        // B：库内命中 + 质量等价 → Skip（同一首歌从不同曲源导入自动跳过）
        assert_eq!(plan_bucket(1, true, true, false), Skip);
        assert_eq!(plan_bucket(1, true, true, true), Skip);
        // 元数据不足时：归位目标已存在且同大小 → 兜底 Skip
        assert_eq!(plan_bucket(1, true, false, true), Skip);
        // C：库内命中但质量不同 → Hold（列出不同质量版本让用户选留哪个）
        assert_eq!(plan_bucket(1, true, false, false), Hold);
        // D：库内未命中 → Import
        assert_eq!(plan_bucket(1, false, false, false), Import);
        assert_eq!(plan_bucket(1, false, false, true), Import);
    }

    #[test]
    fn identity_key_unifies_sources_and_formats() {
        // 身份 = lower(artist) + lower(title) + 时长秒桶，与曲源 / 格式 / 码率无关
        assert_eq!(
            identity_key("Alan Walker", "Faded", Some(210_400)),
            identity_key("alan walker", "FADED", Some(210_999)),
        );
        // 不同秒桶 → 不同身份
        assert_ne!(
            identity_key("Alan Walker", "Faded", Some(210_000)),
            identity_key("Alan Walker", "Faded", Some(212_000)),
        );
        // 时长缺失独立桶 -1，不与 0 秒冲突
        assert_eq!(identity_key("A", "T", None), identity_key("a", "t", None));
        assert_ne!(identity_key("A", "T", None), identity_key("A", "T", Some(0)));
        assert_eq!(duration_bucket(Some(1_999)), 1);
        assert_eq!(duration_bucket(None), -1);
    }

    #[test]
    fn quality_equivalent_distinguishes_tier_bitrate_and_codec() {
        fn m<'a>(format: &'a str, tier: &'a str, bitrate: Option<i64>) -> QualityMetrics<'a> {
            QualityMetrics { format, sample_rate: None, bit_depth: None, bitrate, tier }
        }
        // 同档 + 码率相对差 ≤12% → 同一质量版本
        assert!(quality_equivalent(
            m("flac", "lossless", Some(1000)),
            m("FLAC", "lossless", Some(1050)),
        ));
        // 同格式但码率档差明显 → 不同质量版本
        assert!(!quality_equivalent(
            m("mp3", "exhigh", Some(128)),
            m("mp3", "exhigh", Some(320)),
        ));
        // 跨格式档位不同 → 不同质量版本
        assert!(!quality_equivalent(
            m("flac", "lossless", Some(1000)),
            m("mp3", "exhigh", Some(320)),
        ));
        // 码率未知时以 quality_tier 兜底
        assert!(quality_equivalent(m("flac", "lossless", None), m("flac", "lossless", None)));
        assert!(quality_equivalent(m("flac", "lossless", None), m("flac", "", None)));
        assert!(!quality_equivalent(m("flac", "lossless", None), m("", "", None)));
        // 两侧指标全缺失 → 不等价（保守）
        assert!(!quality_equivalent(m("", "", None), m("", "", None)));
        // v1.5.6 同码率编码效率阶梯：Opus > OGG Vorbis > AAC > MP3
        assert!(!quality_equivalent(m("opus", "higher", Some(128)), m("ogg", "higher", Some(128))));
        assert!(!quality_equivalent(m("ogg", "higher", Some(128)), m("aac", "higher", Some(128))));
        assert!(!quality_equivalent(m("aac", "higher", Some(128)), m("mp3", "higher", Some(128))));
        assert!(!quality_equivalent(m("m4a", "exhigh", Some(320)), m("mp3", "exhigh", Some(320))));
        assert!(quality_equivalent(m("aac", "exhigh", Some(320)), m("m4a", "exhigh", Some(320))));
        // 码率差超过容差时编码效率不介入
        assert!(!quality_equivalent(m("aac", "higher", Some(128)), m("mp3", "exhigh", Some(320))));
    }

    #[test]
    fn quality_direction_distinguishes_better_worse_and_unknown() {
        fn c(bitrate: Option<i64>, tier: &str, format: &str) -> Candidate {
            Candidate {
                id: "c".into(), source: "s".into(), source_lrc: None, target: "t".into(),
                name: "T".into(), artist: "A".into(), album: None, format: format.into(),
                size: 100, mtime: 0, sample_rate: None, bit_depth: None, bitrate,
                channels: None, duration_ms: None, quality_tier: tier.into(), genre: None,
                year: None, mode: FileMode::Copy, origin: Origin::Manual, is_temp: false,
                source_id: None, ncm_origin: None, ncm_source_size: None,
            }
        }
        fn e(bitrate: Option<i64>, tier: &str, format: &str) -> Existing {
            Existing {
                local_id: 1, file_path: "lib".into(), name: "T".into(),
                artist: Some("A".into()), album: None, format: Some(format.into()), sample_rate: None,
                bit_depth: None, bitrate, channels: None, duration_ms: None,
                quality_tier: Some(tier.into()), file_size: 100, file_mtime: None,
                unavailable: false,
            }
        }
        assert_eq!(quality_direction(&c(Some(320), "exhigh", "mp3"), &e(Some(128), "standard", "mp3")), QualityDirection::Better);
        assert_eq!(quality_direction(&c(Some(128), "standard", "mp3"), &e(Some(320), "exhigh", "mp3")), QualityDirection::Worse);
        assert_eq!(quality_direction(&c(Some(320), "exhigh", "mp3"), &e(Some(330), "exhigh", "mp3")), QualityDirection::Equivalent);
        assert_eq!(quality_direction(&c(None, "lossless", "flac"), &e(None, "standard", "flac")), QualityDirection::Better);
        // v1.5.6 跨格式按指标可比：flac 无损 > mp3 有损，不受容器后缀限制
        assert_eq!(quality_direction(&c(Some(320), "exhigh", "mp3"), &e(Some(1000), "lossless", "flac")), QualityDirection::Worse);
        assert_eq!(quality_direction(&c(Some(1000), "lossless", "flac"), &e(Some(320), "exhigh", "mp3")), QualityDirection::Better);
        assert_eq!(quality_direction(&c(None, "", ""), &e(None, "", "")), QualityDirection::Unknown);
        // v1.5.6 同码率编码效率方向与码率优先
        assert_eq!(quality_direction(&c(Some(320), "exhigh", "opus"), &e(Some(320), "exhigh", "mp3")), QualityDirection::Better);
        assert_eq!(quality_direction(&c(Some(128), "higher", "ogg"), &e(Some(128), "higher", "aac")), QualityDirection::Better);
        assert_eq!(quality_direction(&c(Some(320), "exhigh", "aac"), &e(Some(320), "exhigh", "mp3")), QualityDirection::Better);
        assert_eq!(quality_direction(&c(Some(128), "higher", "aac"), &e(Some(320), "exhigh", "mp3")), QualityDirection::Worse);
    }

    #[test]
    fn candidate_id_is_stable_and_distinguishes_size() {
        let p = Path::new("D:/music/Faded.flac");
        assert_eq!(candidate_id(p, 100), candidate_id(p, 100));
        assert_ne!(candidate_id(p, 100), candidate_id(p, 200));
    }

    #[test]
    fn store_roundtrip_and_corrupt_fallback() {
        let dir = std::env::temp_dir().join(format!("kqk-dup-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".mt")).unwrap();
        let cfg = crate::config::build_library_config(&dir, "artist_album", "");
        let mut store = PendingStore::default();
        store.groups.push(DuplicateGroup {
            id: "g1".into(),
            key: "k1".into(),
            artist: "A".into(),
            title: "T".into(),
            format: "flac".into(),
            origin: Origin::Manual,
            created_at: 1,
            existing: None,
            candidates: Vec::new(),
            suggested: Some("existing".into()),
            last_choice: None,
        });
        write_store(&cfg, &store).unwrap();
        let back = read_store(&cfg);
        assert_eq!(back.groups.len(), 1);
        assert_eq!(back.groups[0].suggested.as_deref(), Some("existing"));
        std::fs::write(pending_file(&cfg), "{ broken").unwrap();
        assert!(read_store(&cfg).groups.is_empty(), "损坏文件必须降级为空");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decision_history_is_last_one_and_invalidates_on_size_change() {
        let dir = std::env::temp_dir().join(format!("kqk-dup-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".mt")).unwrap();
        let cfg = crate::config::build_library_config(&dir, "artist_album", "");
        let base = LogEntry {
            ts: 1,
            origin: "manual".into(),
            action: "decision".into(),
            result: "ok".into(),
            group_id: Some("g".into()),
            group_key: Some("k".into()),
            source: None,
            target: None,
            artist: None,
            title: None,
            format: None,
            size: None,
            note: None,
            choice: Some("existing".into()),
            existing_size: Some(100),
            existing_mtime: Some(7),
            candidate_sizes: vec![100, 200],
            decided_sources: Vec::new(),
            decision_version: cfg.import.decision_version,
        };
        append_log(&cfg, base.clone());
        let mut later = base.clone();
        later.ts = 2;
        later.choice = Some("cand-2".into());
        append_log(&cfg, later);
        let last = last_decision(&cfg, "k").unwrap();
        assert_eq!(last.choice.as_deref(), Some("cand-2"), "必须取最后一条决策");

        let group = DuplicateGroup {
            id: "g".into(),
            key: "k".into(),
            artist: "A".into(),
            title: "T".into(),
            format: "flac".into(),
            origin: Origin::Manual,
            created_at: 1,
            existing: Some(Existing {
                local_id: 1,
                file_path: "D:/lib/A/T.flac".into(),
                name: "T".into(),
                artist: Some("A".into()),
                album: None,
                format: Some("flac".into()),
                sample_rate: None,
                bit_depth: None,
                bitrate: None,
                channels: None,
                duration_ms: None,
                quality_tier: None,
                file_size: 100,
                file_mtime: Some(7),
                unavailable: false,
            }),
            candidates: vec![
                Candidate {
                    id: "cand-2".into(), source: "x".into(), source_lrc: None, target: "t".into(),
                    name: "T".into(), artist: "A".into(), album: None, format: "flac".into(),
                    size: 100, mtime: 0, sample_rate: None, bit_depth: None, bitrate: None,
                    channels: None, duration_ms: None, quality_tier: "lossless".into(),
                    genre: None, year: None,
                    mode: FileMode::Copy, origin: Origin::Manual, is_temp: false, source_id: None,
                    ncm_origin: None, ncm_source_size: None,
                },
                Candidate {
                    id: "cand-3".into(), source: "y".into(), source_lrc: None, target: "t".into(),
                    name: "T".into(), artist: "A".into(), album: None, format: "flac".into(),
                    size: 200, mtime: 0, sample_rate: None, bit_depth: None, bitrate: None,
                    channels: None, duration_ms: None, quality_tier: "lossless".into(),
                    genre: None, year: None,
                    mode: FileMode::Copy, origin: Origin::Manual, is_temp: false, source_id: None,
                    ncm_origin: None, ncm_source_size: None,
                },
            ],
            suggested: None,
            last_choice: None,
        };
        assert!(decision_still_valid(&last, &group, &cfg));
        let hint = decision_hint(&cfg, &group);
        assert_eq!(hint.0.as_deref(), Some("cand-2"));
        assert!(hint.1.unwrap().contains("上次你选择了"));

        let mut changed = group.clone();
        changed.existing.as_mut().unwrap().file_size = 999;
        assert!(!decision_still_valid(&last, &changed, &cfg), "库内那份大小变化应作废");
        let mut old_ver = last.clone();
        old_ver.decision_version = 0;
        assert!(!decision_still_valid(&old_ver, &group, &cfg), "无决策版本号的历史决策应作废");
        let mut stale_ver = last.clone();
        stale_ver.decision_version = cfg.import.decision_version - 1;
        assert!(!decision_still_valid(&stale_ver, &group, &cfg), "旧决策版本号应作废");
        assert_eq!(decision_hint(&cfg, &group).0.as_deref(), Some("cand-2"));
        assert_eq!(decision_hint(&cfg, &changed).0, None);

        clear_history(&cfg).unwrap();
        assert!(last_decision(&cfg, "k").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 造一个不落磁盘的候选：Manual + Copy，`stage_on_hold()` 为 false，
    /// 因此 Hold 桶只登记 pending 组，不会搬文件，适合纯逻辑单测。
    fn hook_candidate(name: &str, source: &str) -> Candidate {
        Candidate {
            id: format!("cand-{source}"),
            source: source.into(),
            source_lrc: None,
            target: format!("/lib/{name}.flac"),
            name: name.into(),
            artist: "A".into(),
            album: None,
            format: "flac".into(),
            size: 100,
            mtime: 0,
            sample_rate: None,
            bit_depth: None,
            bitrate: None,
            channels: None,
            duration_ms: None,
            quality_tier: "lossless".into(),
            genre: None,
            year: None,
            mode: FileMode::Copy,
            origin: Origin::Manual,
            is_temp: false,
            source_id: None,
            ncm_origin: None,
            ncm_source_size: None,
        }
    }

    #[test]
    fn intra_source_winner_requires_same_source_and_equivalent_quality() {
        let mut a = hook_candidate("T", "a.flac");
        let mut b = hook_candidate("T", "b.flac");
        a.source_id = Some("src-a".into());
        b.source_id = Some("src-a".into());
        b.size = 200;
        assert_eq!(plan_intra_source_winner(&[a.clone(), b.clone()], &[0, 1]), Some(1));

        b.source_id = Some("src-b".into());
        assert_eq!(plan_intra_source_winner(&[a.clone(), b.clone()], &[0, 1]), None);

        b.source_id = a.source_id.clone();
        b.quality_tier = "standard".into();
        assert_eq!(plan_intra_source_winner(&[a.clone(), b.clone()], &[0, 1]), None);

        a.bit_depth = Some(16);
        a.sample_rate = Some(44100);
        b.bit_depth = Some(24);
        b.sample_rate = Some(96000);
        assert_eq!(plan_intra_source_winner(&[a, b], &[0, 1]), None);
    }

    #[test]
    fn intra_source_winner_prefers_better_codec_at_same_bitrate() {
        let mut a = hook_candidate("T", "a.mp3");
        let mut b = hook_candidate("T", "b.aac");
        a.source_id = Some("src-a".into());
        b.source_id = Some("src-a".into());
        a.format = "mp3".into();
        b.format = "aac".into();
        a.quality_tier = "exhigh".into();
        b.quality_tier = "exhigh".into();
        a.bitrate = Some(320);
        b.bitrate = Some(320);
        a.size = 200;
        b.size = 100;
        // 同码率下 aac 优于 mp3，且不受 size 干扰（codec_rank 在 size 之前）
        assert_eq!(plan_intra_source_winner(&[a.clone(), b.clone()], &[0, 1]), Some(1));
        assert_eq!(plan_intra_source_winner(&[b, a], &[0, 1]), Some(0));
    }

    struct RecordingHook {
        /// 第几次 `is_cancelled()` 起返回 true；`None` = 永不取消。
        cancel_at: Option<usize>,
        checks: std::cell::Cell<usize>,
        begun: std::cell::RefCell<Vec<usize>>,
        settled: std::cell::RefCell<Vec<usize>>,
    }

    impl RecordingHook {
        fn new(cancel_at: Option<usize>) -> Self {
            RecordingHook {
                cancel_at,
                checks: std::cell::Cell::new(0),
                begun: std::cell::RefCell::new(Vec::new()),
                settled: std::cell::RefCell::new(Vec::new()),
            }
        }
    }

    impl BatchHook for RecordingHook {
        fn on_begin(&self, index: usize, _c: &Candidate) {
            self.begun.borrow_mut().push(index);
        }
        fn on_settled(&self, index: usize, _c: &Candidate, _d: &Disposition) {
            self.settled.borrow_mut().push(index);
        }
        fn is_cancelled(&self) -> bool {
            let n = self.checks.get() + 1;
            self.checks.set(n);
            self.cancel_at.is_some_and(|k| n >= k)
        }
    }

    #[test]
    fn finalize_hook_settles_every_index_once_when_cancelled_upfront() {
        use crate::db;
        let dir = std::env::temp_dir().join(format!("kqk-hook-cancel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".mt")).unwrap();
        let cfg = crate::config::build_library_config(&dir, "artist_album", "");
        let conn = db::open(&cfg).unwrap();
        let candidates: Vec<Candidate> = (0..5)
            .map(|i| hook_candidate(&format!("T{i}"), &format!("/src/{i}.flac")))
            .collect();
        let hook = RecordingHook::new(Some(1));
        let out = finalize_with_hook(&cfg, &conn, &candidates, Some(&hook)).unwrap();

        // 分桶循环立即 break，5 个索引全部走补结算：一个不漏、一个不重。
        let mut settled = hook.settled.borrow().clone();
        settled.sort_unstable();
        assert_eq!(settled, vec![0, 1, 2, 3, 4]);
        let mut begun = hook.begun.borrow().clone();
        begun.sort_unstable();
        assert_eq!(begun, vec![0, 1, 2, 3, 4]);
        assert_eq!(out.dispositions.len(), 5);
        assert!(out
            .dispositions
            .iter()
            .all(|d| *d == Disposition::Skipped));
        assert_eq!(out.imported, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finalize_hook_hold_bucket_settles_all_members_and_cancel_keeps_done() {
        use crate::db;
        let dir = std::env::temp_dir().join(format!("kqk-hook-hold-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".mt")).unwrap();
        let cfg = crate::config::build_library_config(&dir, "artist_album", "");
        let conn = db::open(&cfg).unwrap();
        // 两个三元组不同的桶，各 2 个候选 → 都判 Hold；第二次检查时请求停止。
        let candidates = vec![
            hook_candidate("T1", "/src/1.flac"),
            hook_candidate("T1", "/src/2.flac"),
            hook_candidate("T2", "/src/3.flac"),
            hook_candidate("T2", "/src/4.flac"),
        ];
        let hook = RecordingHook::new(Some(2));
        let out = finalize_with_hook(&cfg, &conn, &candidates, Some(&hook)).unwrap();

        let mut settled = hook.settled.borrow().clone();
        settled.sort_unstable();
        assert_eq!(settled, vec![0, 1, 2, 3], "Hold 桶的每个成员都要结算");
        // 第一个桶已登记（held=2）不回滚；第二个桶跳过，仍结算为 Skipped。
        assert_eq!(out.held, 2);
        assert_eq!(out.dispositions.len(), 4);
        assert_eq!(
            out.dispositions.iter().filter(|d| **d == Disposition::Held).count(),
            2
        );
        assert_eq!(
            out.dispositions
                .iter()
                .filter(|d| **d == Disposition::Skipped)
                .count(),
            2
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finalize_same_source_path_skips_and_keeps_source_kind() {
        use crate::db;
        let dir = std::env::temp_dir().join(format!("kqk-selfpath-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".mt")).unwrap();
        let cfg = crate::config::build_library_config(&dir, "artist_album", "");
        cfg.ensure_dirs().unwrap();
        let conn = db::open(&cfg).unwrap();
        // 库内已有记录：file_path 与候选 source 完全相同，归属 src-a。
        let path = "/lib/same.flac";
        db::upsert_local_record_with_source(
            &conn, path, "Same", Some("A"), None, Some(228093),
            Some("flac"), Some(44100), Some(16), Some(954), Some(2), Some("lossless"),
            1000, 0, None, None, None, Some("src-a"), None, None,
        ).unwrap();
        let kind: String = conn.query_row("SELECT source_kind FROM download_records WHERE file_path=?1", params![path], |r| r.get(0)).unwrap();
        assert_eq!(kind, "src-a");

        // 拖入同一个文件：source == 库内 file_path，source_id 为 drop_inbox。
        let mut c = hook_candidate("Same", path);
        c.target = path.into();
        c.duration_ms = Some(228093);
        c.source_id = Some(crate::db::DROP_SOURCE_ID.to_string());
        let out = finalize_with_hook(&cfg, &conn, std::slice::from_ref(&c), None).unwrap();

        assert_eq!(out.imported, 0, "同一文件不得当新文件入库");
        assert_eq!(out.skipped, 1, "应判 Skipped");
        assert_eq!(out.dispositions[0], Disposition::Skipped);
        let kind: String = conn.query_row("SELECT source_kind FROM download_records WHERE file_path=?1", params![path], |r| r.get(0)).unwrap();
        assert_eq!(kind, "src-a", "source_kind 必须不变");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finalize_blacklist_blocks_import_and_pending_group() {
        use crate::db;
        let dir = std::env::temp_dir().join(format!("kqk-blk-finalize-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".mt")).unwrap();
        let cfg = crate::config::build_library_config(&dir, "artist_album", "");
        cfg.ensure_dirs().unwrap();
        let conn = db::open(&cfg).unwrap();
        crate::blacklist::add(&cfg, "Banned", Some("A"), None).unwrap();
        let c = hook_candidate("Banned", "/src/banned.flac");
        let hook = RecordingHook::new(None);
        let out = finalize_with_hook(&cfg, &conn, std::slice::from_ref(&c), Some(&hook)).unwrap();
        assert_eq!(out.imported, 0);
        assert_eq!(out.held, 0, "黑名单不得生成挂起重复组");
        assert_eq!(out.skipped, 1);
        assert_eq!(out.dispositions[0], Disposition::Blacklisted);
        assert_eq!(out.blacklist_skipped, 1);
        assert_eq!(*hook.begun.borrow(), vec![0]);
        assert_eq!(*hook.settled.borrow(), vec![0]);
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM download_records", [], |r| r.get(0)).unwrap();
        assert_eq!(count, 0, "黑名单曲目永不入库");
        assert_eq!(pending_count(&cfg), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decided_source_memory_auto_skips_repeated_group_and_clear_history_resets() {
        use crate::db;
        let dir = std::env::temp_dir().join(format!("kqk-decided-skip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".mt")).unwrap();
        let cfg = crate::config::build_library_config(&dir, "artist_album", "");
        cfg.ensure_dirs().unwrap();
        let conn = db::open(&cfg).unwrap();
        db::upsert_local_record_with_source(
            &conn, "/lib/T.flac", "T", Some("A"), None, Some(228093),
            Some("flac"), Some(44100), Some(16), Some(954), Some(2), Some("lossless"),
            100, 0, None, None, None, Some("src-a"), None, None,
        ).unwrap();
        let mk = |source: &str, size: i64| {
            let mut c = hook_candidate("T", source);
            c.duration_ms = Some(228093);
            c.size = size;
            c
        };
        let cands = vec![mk("/src/1.flac", 100), mk("/src/2.flac", 200)];

        // 首次更新：两个 manual 候选同身份 → Hold 挂起重复组。
        let out1 = finalize_with_hook(&cfg, &conn, &cands, None).unwrap();
        assert_eq!(out1.held, 2);
        assert_eq!(pending_count(&cfg), 1);

        // 用户应用决策：采用 c1，c2 仍留在原位 → 写入 decided_sources 记忆。
        append_log(&cfg, LogEntry {
            ts: 2, origin: "manual".into(), action: "decision".into(), result: "ok".into(),
            group_id: Some("g".into()), group_key: Some("k".into()),
            source: None, target: None, artist: Some("A".into()), title: Some("T".into()),
            format: Some("flac".into()), size: None, note: None,
            choice: Some("cand-/src/1.flac".into()),
            existing_size: Some(100), existing_mtime: Some(0),
            candidate_sizes: vec![100, 200],
            decided_sources: vec![("/src/2.flac".into(), 200)],
            decision_version: cfg.import.decision_version,
        });
        // apply_decisions 成功后会把该组从挂起 store 移除，此处按真实落盘状态同步。
        let mut store = read_store(&cfg);
        store.groups.clear();
        write_store(&cfg, &store).unwrap();

        // 再次更新：c2 命中记忆自动跳过并写可见日志，不再重建重复组。
        let out2 = finalize_with_hook(&cfg, &conn, &cands, None).unwrap();
        assert_eq!(out2.already_decided, 1);
        assert_eq!(out2.dispositions[1], Disposition::AlreadyDecided);
        assert_eq!(out2.held, 0);
        assert_eq!(pending_count(&cfg), 0, "已决策组不得再次挂起");
        assert!(log_lines(&cfg).iter().any(|e| e.action == "decided_skip"
            && e.note.as_deref() == Some("已决策，自动跳过")));

        // 文件大小变化 → 记忆失效，重新参与判重。
        let mut changed = cands.clone();
        changed[1].size = 201;
        let out3 = finalize_with_hook(&cfg, &conn, &changed, None).unwrap();
        assert_eq!(out3.already_decided, 0, "候选大小变化应使决策记忆失效");
        assert_eq!(out3.held, 2);

        // 清除历史 → 决策记忆清空，原组可重新决策。
        clear_history(&cfg).unwrap();
        assert!(decided_source_keys(&cfg).is_empty());
        let out4 = finalize_with_hook(&cfg, &conn, &cands, None).unwrap();
        assert_eq!(out4.already_decided, 0);
        assert_eq!(out4.held, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn retained_candidate_sources_skips_staged_pending_files() {
        let dir = std::env::temp_dir().join(format!("kqk-retained-src-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".mt")).unwrap();
        let cfg = crate::config::build_library_config(&dir, "artist_album", "");
        cfg.ensure_dirs().unwrap();
        let kept = dir.join("manual.flac");
        std::fs::write(&kept, b"audio").unwrap();
        let staged = pending_dir(&cfg).join("pending.flac");
        std::fs::create_dir_all(pending_dir(&cfg)).unwrap();
        std::fs::write(&staged, b"audio").unwrap();
        let mut c1 = hook_candidate("T", &kept.to_string_lossy());
        c1.size = 77;
        let mut c2 = hook_candidate("T", &staged.to_string_lossy());
        c2.size = 99;
        let mut c3 = hook_candidate("T", "/src/already-gone.flac");
        c3.size = 123;
        let group = DuplicateGroup {
            id: "g".into(), key: "k".into(), artist: "A".into(), title: "T".into(),
            format: "flac".into(), origin: Origin::Manual, created_at: 1,
            existing: None, candidates: vec![c1, c2, c3], suggested: None, last_choice: None,
        };
        let retained = retained_candidate_sources(&cfg, &group);
        assert_eq!(retained, vec![(kept.to_string_lossy().to_string(), 77)],
            "只记仍留在原位、下次更新会重新扫到的候选");
        append_log(&cfg, LogEntry {
            ts: 1, origin: "manual".into(), action: "decision".into(), result: "ok".into(),
            group_id: Some("g".into()), group_key: Some("k".into()),
            source: None, target: None, artist: None, title: None, format: None,
            size: None, note: None, choice: Some("existing".into()),
            existing_size: None, existing_mtime: None, candidate_sizes: vec![77],
            decided_sources: retained.clone(),
            decision_version: cfg.import.decision_version,
        });
        assert!(decided_source_keys(&cfg).contains(&(kept.to_string_lossy().to_lowercase(), 77)));
        // v1.5.7：无版本号或版本过旧的决策记忆一律作废，按新口径重判。
        clear_history(&cfg).unwrap();
        for ver in [0, cfg.import.decision_version - 1] {
            append_log(&cfg, LogEntry {
                ts: 1, origin: "manual".into(), action: "decision".into(), result: "ok".into(),
                group_id: Some("g".into()), group_key: Some("k".into()),
                source: None, target: None, artist: None, title: None, format: None,
                size: None, note: None, choice: Some("existing".into()),
                existing_size: None, existing_mtime: None, candidate_sizes: vec![77],
                decided_sources: retained.clone(),
                decision_version: ver,
            });
        }
        assert!(decided_source_keys(&cfg).is_empty(),
            "无版本号或旧决策版本不得进入短路记忆");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
