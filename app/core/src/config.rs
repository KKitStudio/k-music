// SPDX-License-Identifier: GPL-3.0
//! 配置加载（TOML）。**双配置文件**（2026-11-04 拆分，docs/03 §3）。
//!
//! - **app 级** → `<exe 目录>/kqk-app.toml`：应用自身设置（NCM 工具、本地网易云导入源、扫描/导入策略、
//!   服务器、界面偏好等），**外加「当前曲库路径」**（`last_library_dir`）——这是唯一放在 app 目录的
//!   「曲库相关」项，因为应用必须先知道当前曲库才能找到它的配置。
//! - **曲库级** → `<曲库>/.mt/config.toml`：只存与**该曲库**相关的设置：曲库名称、文件结构方案、
//!   目录布局（download 体系、app_data）。
//!
//! 运行期使用 `Config`（两份配置的合并视图），调用方（serve / library / import / db / log）无感知。
//! 持久化时按 `split()` 拆回两份分别写盘；`save_app()` 写 app 目录，`save_library()` 写 `.mt/`。
use crate::db;
use crate::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// app 级配置文件名（位于 exe 所在目录）。
pub const APP_CONFIG_FILE: &str = "kqk-app.toml";
/// 旧版 launcher 文件名（仅用于一次性迁移到 app 配置的 `last_library_dir`）。
const LEGACY_LAUNCHER_FILE: &str = "musicmt-launcher.toml";
/// 曲库级配置文件名（位于 `<曲库>/.mt/`）。
pub const LIBRARY_CONFIG_FILE: &str = "config.toml";

// ============================================================
// 运行期合并视图
// ============================================================

/// 运行期有效配置 = app 级 + 曲库级的合并结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// 当前曲库路径（app 级特例；app 配置文件中唯一与曲库相关的字段）。
    #[serde(default)]
    pub last_library_dir: Option<PathBuf>,
    pub paths: PathsConfig,
    pub netease: NeteaseConfig,
    #[serde(rename = "ncm")]
    pub converter: ConverterConfig,
    /// v1.8.5：FFmpeg 转码插件（只记录路径，不复制文件）。
    #[serde(default)]
    pub transcode: TranscodeConfig,
    pub scanner: ScannerConfig,
    pub import: ImportConfig,
    pub library: LibraryConfig,
    pub server: ServerConfig,
    pub logging: LoggingConfig,
    /// 界面偏好（歌曲列表显示列等）。缺失时回退默认，向后兼容旧配置。
    #[serde(default)]
    pub ui: UiConfig,
    /// v0.16.18 拆出的非界面偏好；运行期与 `ui` 中同名键保持同步。
    #[serde(default)]
    pub playback: PlaybackConfig,
    #[serde(default)]
    pub network: NetworkConfig,
    #[serde(default)]
    pub window: WindowConfig,
    /// 曲库来源（歌曲更新源）数组。运行期视图；**曲库级**，由 `<曲库>/.mt/config.toml` 持久化。
    /// 切库时随目标库加载，切回旧库自动恢复。
    #[serde(default)]
    pub sources: Vec<SourceEntry>,
    /// v0.19.7：最近使用的曲库（app 级入口记录，跨库共享；不随曲源走）。
    #[serde(default)]
    pub recent_libraries: Vec<LibraryHistoryEntry>,
}

/// 最近曲库条目。仅存入口信息；曲库文件夹本体永不被本功能删除。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LibraryHistoryEntry {
    pub path: PathBuf,
    #[serde(default)]
    pub name: String,
    /// Unix 秒；仅用于排序展示，缺失时按 0 处理。
    #[serde(default)]
    pub last_used: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PathsConfig {
    #[serde(default)]
    pub app_data: PathBuf,
    /// 曲库根 = .mt 的父目录（扫描根）。运行时由 app_data.parent() 推导，不持久化绝对路径。
    #[serde(default)]
    pub download_root: PathBuf,
    /// NCM 转换中转目录（= <曲库根>/.mt/convert）：只放转换用临时副本，用完即清。
    /// 位于 .mt 内，扫描天然跳过；原始 .ncm 一律留在源曲源，不在此归档、不暂存。
    /// v0.17.3 起取代旧 download_dir / download_ing_dir / ncm_raw_dir / pendingNcm。
    #[serde(default)]
    pub convert_dir: PathBuf,
}

/// 网易云音乐（本地导入源）。2026-10-29 起不再含登录/下载能力：
/// 本工具不联网、不登录；仅通过该目录把用户在官方 APP 内维护的曲库增量合并进来。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct NeteaseConfig {
    /// 本地网易云音乐曲库目录（导入源）。指向用户在网易云官方 APP 内下载/维护的目录。
    /// 空 = 未设置；`从本地网易云音乐曲库更新` 按钮会提示先设置。
    #[serde(default)]
    pub library_dir: PathBuf,
}

/// 曲库来源（歌曲更新源）的一条记录，持久化于曲库级配置的 `[[sources]]` 数组（随库切换，存 <库>/.mt/config.toml）。
///
/// `protected_source` 由选定目录后的只读探测自动得出，允许用户在界面上覆盖误判；
/// 命中加密曲库时整源强制走 `Copy`（只加不删），`mode` 仅作为该来源的展示回退值。
/// 落盘键名保留 `is_netease` 以兼容旧配置文件（serde rename）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SourceEntry {
    /// 稳定标识（新增时由后端生成，改名 / 改路径不变）。
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// 来源目录（字符串存储，便于 API 与 TOML 双向传递）。
    #[serde(default)]
    pub path: String,
    #[serde(default, rename = "is_netease", alias = "is_protected")]
    pub protected_source: bool,
    /// `copy` / `move`；受保护曲源强制 `copy`。
    #[serde(default = "default_source_mode")]
    pub mode: String,
    #[serde(default = "default_source_enabled")]
    pub enabled: bool,
    /// 「持续监听」开关：仅在应用启动 / 打开曲源总览 / 手动「检查」时只读扫描一次，
    /// 发现新歌只提示，不自动导入、不建后台线程。`serde(default)` 兼容旧 TOML。
    #[serde(default)]
    pub watch: bool,
}

fn default_source_mode() -> String {
    "copy".to_string()
}

fn default_source_enabled() -> bool {
    true
}

/// 旧版单值 `[netease].library_dir` 迁移成来源时使用的固定 id。
pub const LEGACY_NETEASE_SOURCE_ID: &str = "legacy-netease";

/// 规范化一条来源：限制长度、修掉非法导入方式、受保护曲源强制复制。
/// 前后端写入前统一调用，避免「受保护曲源 + 移动」这种危险组合落盘。
pub fn normalize_source(s: &mut SourceEntry) {
    s.id = s.id.trim().to_string();
    s.name = s.name.trim().chars().take(120).collect();
    s.path = s.path.trim().to_string();
    if s.mode != "move" {
        s.mode = "copy".to_string();
    }
    if s.protected_source {
        s.mode = "copy".to_string();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConverterConfig {
    /// NCM 插件启用开关。禁用时工具文件保留在 plugin 目录，随时可再开启。
    /// `#[serde(default = "default_enabled")]`：老配置无此键时默认启用，升级不静默失效。
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// NCM 解密工具路径（安装后指向 `<exe目录>/plugin/` 下的文件）。
    /// 置空或指向不存在的文件 = 未安装。
    #[serde(default)]
    pub tool_path: PathBuf,
    #[serde(default = "default_command_template")]
    pub command_template: String,
}

fn default_enabled() -> bool {
    true
}

/// NCM 命令模板默认值（`{tool}` 加引号，路径含空格时各平台均可正确拆词）。
fn default_command_template() -> String {
    crate::encrypted::CONVERTERS[0].template.to_string()
}

impl Default for ConverterConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            tool_path: PathBuf::new(),
            command_template: default_command_template(),
        }
    }
}

impl ConverterConfig {
    /// 转换工具就绪：插件启用、工具文件存在且可执行（Unix 校验权限位）、对应规格式已实现调用。
    pub fn tool_ready(&self) -> bool {
        self.enabled
            && crate::is_executable_file(&self.tool_path)
            && crate::encrypted::spec_for_tool(&self.tool_path)
                .map(|s| s.callable)
                .unwrap_or(true)
    }

    /// 参与转换路由的全部可用工具（配置路径 + plugin 目录探测，去重）。
    pub fn installed_tools(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if self.enabled && crate::is_executable_file(&self.tool_path) {
            out.push(self.tool_path.clone());
        }
        for p in detect_all_converter_tools() {
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }
}

/// v1.8.5：FFmpeg 转码插件配置（app 级 `[transcode]`）。
/// 工具不复制、不随包分发：`tool_path` 仅记录用户所选 ffmpeg 可执行文件的绝对路径。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscodeConfig {
    /// 转码插件启用开关。禁用/未配置时导出回退内置编码器（MP3/FLAC/WAV）。
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// ffmpeg 可执行文件路径；空或指向不存在文件 = 未配置。
    #[serde(default)]
    pub tool_path: PathBuf,
}

impl Default for TranscodeConfig {
    fn default() -> Self {
        Self { enabled: true, tool_path: PathBuf::new() }
    }
}

impl TranscodeConfig {
    /// 插件就绪：已启用且所记录路径的可执行文件存在（Unix 校验权限位）。
    pub fn ready(&self) -> bool {
        self.enabled && crate::is_executable_file(&self.tool_path)
    }
}

/// 扫描配置：旧配置中的 `audio_meta` / `match_strategy` 已无读取者（实际抽取固定走 lofty），
/// 字段已删除；保留空段仅为兼容旧配置读取（未知键由 serde 忽略）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ScannerConfig {}

// ---- 歌曲筛选设置（app 级 [import]）：0 表示该维度不启用 ----
pub const MIN_IMPORT_SIZE_KB_DEFAULT: u32 = 500;
pub const MIN_IMPORT_SIZE_KB_MAX: u32 = 102400;
pub const MIN_IMPORT_DURATION_SEC_DEFAULT: u32 = 30;
pub const MIN_IMPORT_DURATION_SEC_MAX: u32 = 3600;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportConfig {
    #[serde(default = "default_import_mode")]
    pub default_mode: String,
    /// 最小文件大小（KB）。0 = 不启用。
    #[serde(default = "default_min_size_kb", deserialize_with = "de_min_size_kb")]
    pub min_size_kb: u32,
    /// 最短时长（秒）。0 = 不启用。
    #[serde(default = "default_min_duration_sec", deserialize_with = "de_min_duration_sec")]
    pub min_duration_sec: u32,
    /// 启动扫描完成后是否自动更新所有启用的曲源。默认关闭，避免每次启动都产生 I/O。
    #[serde(default)]
    pub auto_update_sources_on_start: bool,
    /// v0.18.11：曲库快速扫描（目录 mtime + 子项数指纹快筛）。
    /// v0.18.12 起默认开启：未变目录整棵跳过；原地内容改写只在「立即全量」/ `?force=true` 时发现，
    /// 关闭后恢复每次全量枚举、内容改写即时发现。
    #[serde(default)]
    pub fast_scan: bool,
    /// v1.5.7：决策口径版本。仅在判重/质量口径实质变化时手动递增；
    /// 无该字段或版本过旧的历史决策自动作废，按新口径重新判定。
    #[serde(default = "current_decision_version")]
    pub decision_version: u32,
}
/// v1.5.7 决策口径版本（单一真源）：v1.5.6 起跨格式按物理指标比较并引入同码率编码效率阶梯，
/// 因此升为 2，使旧口径下「已决策，自动跳过」的记忆一次性作废重判。
pub const CURRENT_DECISION_VERSION: u32 = 2;
pub fn current_decision_version() -> u32 { CURRENT_DECISION_VERSION }

impl Default for ImportConfig {
    fn default() -> Self {
        Self {
            default_mode: default_import_mode(),
            min_size_kb: default_min_size_kb(),
            min_duration_sec: default_min_duration_sec(),
            auto_update_sources_on_start: false,
            fast_scan: true,
            decision_version: current_decision_version(),
        }
    }
}

impl ImportConfig {
    /// 越界值回退默认；0 是合法的「不启用」值，不参与钳制。
    pub fn sanitize(&mut self) {
        if self.min_size_kb > MIN_IMPORT_SIZE_KB_MAX {
            self.min_size_kb = default_min_size_kb();
        }
        if self.min_duration_sec > MIN_IMPORT_DURATION_SEC_MAX {
            self.min_duration_sec = default_min_duration_sec();
        }
    }

    /// 两个已启用条件同时满足才允许入库（AND）。时长未知时无法证明「够长」，按不达标处理。
    pub fn passes_filter(&self, size_bytes: i64, duration_ms: Option<i64>) -> bool {
        if self.min_size_kb > 0 && size_bytes < self.min_size_kb as i64 * 1024 {
            return false;
        }
        if self.min_duration_sec > 0 {
            let Some(ms) = duration_ms else { return false };
            if ms / 1000 < self.min_duration_sec as i64 {
                return false;
            }
        }
        true
    }
}

/// 导入方式默认值（copy / move）。
fn default_import_mode() -> String {
    "copy".to_string()
}
fn default_min_size_kb() -> u32 { MIN_IMPORT_SIZE_KB_DEFAULT }
fn default_min_duration_sec() -> u32 { MIN_IMPORT_DURATION_SEC_DEFAULT }

/// 坏值（非数字 / 负数 / NaN / 越界）回退默认。
pub fn clamp_min_size_kb(v: f64) -> u32 {
    if !v.is_finite() || v < 0.0 || v > MIN_IMPORT_SIZE_KB_MAX as f64 {
        default_min_size_kb()
    } else {
        v.round() as u32
    }
}
pub fn clamp_min_duration_sec(v: f64) -> u32 {
    if !v.is_finite() || v < 0.0 || v > MIN_IMPORT_DURATION_SEC_MAX as f64 {
        default_min_duration_sec()
    } else {
        v.round() as u32
    }
}

fn de_min_size_kb<'de, D>(de: D) -> std::result::Result<u32, D::Error>
where D: serde::Deserializer<'de> { de_import_u32(de, default_min_size_kb(), clamp_min_size_kb) }
fn de_min_duration_sec<'de, D>(de: D) -> std::result::Result<u32, D::Error>
where D: serde::Deserializer<'de> { de_import_u32(de, default_min_duration_sec(), clamp_min_duration_sec) }

fn de_import_u32<'de, D>(
    de: D,
    fallback: u32,
    clamp: fn(f64) -> u32,
) -> std::result::Result<u32, D::Error>
where D: serde::Deserializer<'de> {
    use serde::de::{Error, Visitor};
    use std::fmt;
    struct U32Visitor(u32, fn(f64) -> u32);
    impl<'de> Visitor<'de> for U32Visitor {
        type Value = u32;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("非负整数（也接受数字字符串）") }
        fn visit_i64<E: Error>(self, v: i64) -> std::result::Result<u32, E> { Ok((self.1)(v as f64)) }
        fn visit_u64<E: Error>(self, v: u64) -> std::result::Result<u32, E> { Ok((self.1)(v as f64)) }
        fn visit_f64<E: Error>(self, v: f64) -> std::result::Result<u32, E> { Ok((self.1)(v)) }
        fn visit_str<E: Error>(self, v: &str) -> std::result::Result<u32, E> {
            Ok((self.1)(v.trim().parse::<f64>().unwrap_or(f64::NAN)))
        }
        fn visit_bool<E: Error>(self, _v: bool) -> std::result::Result<u32, E> { Ok(self.0) }
        fn visit_none<E: Error>(self) -> std::result::Result<u32, E> { Ok(self.0) }
        fn visit_unit<E: Error>(self) -> std::result::Result<u32, E> { Ok(self.0) }
    }
    de.deserialize_any(U32Visitor(fallback, clamp))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryConfig {
    /// 文件结构方案（决定歌曲在曲库根下的归位方式）。
    /// artist_album | album | artist | flat（默认 artist_album）。
    #[serde(default = "default_file_scheme")]
    pub file_scheme: String,
    /// 曲库名称（用户自定义，便于在多曲库 / 多用户场景下区分）。
    /// 持久化于本曲库 .mt/config.toml；缺省时回退到曲库目录名。
    /// `#[serde(default)]` 保证旧配置（无该字段）仍能正常加载。
    #[serde(default)]
    pub name: String,
}

/// 文件结构方案默认值。
fn default_file_scheme() -> String {
    "artist_album".to_string()
}

impl Default for LibraryConfig {
    fn default() -> Self {
        Self { file_scheme: default_file_scheme(), name: String::new() }
    }
}

impl LibraryConfig {
    /// 合法方案集合（docs/05 §4a）。
    pub fn is_valid_scheme(scheme: &str) -> bool {
        matches!(scheme, "artist_album" | "album" | "artist" | "flat")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_server_host")]
    pub host: String,
    #[serde(default)]
    pub port: u16,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self { host: default_server_host(), port: 0 }
    }
}

/// 本地服务监听地址默认值（仅监听回环，避免暴露到局域网）。
fn default_server_host() -> String {
    "127.0.0.1".to_string()
}

/// 日志配置（app 级）。日志文件路径由曲库位置推导（`<曲库>/.mt/app.log`），故不持久化。
/// 旧配置中的 `level` 已无读取者（log.rs 仅按 tag 追加写），字段已删除；
/// 保留空段仅为兼容旧配置读取（未知键由 serde 忽略）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LoggingConfig {}

// ---- FR-24：侧栏宽度 / 收缩 / 音量（app 级 [ui]，不随曲库切换）----
pub const SIDEBAR_WIDTH_MIN: u32 = 96;
pub const SIDEBAR_WIDTH_MAX: u32 = 320;
pub const SIDEBAR_WIDTH_DEFAULT: u32 = 144;
pub const GROUP_WIDTH_MIN: u32 = 160;
pub const GROUP_WIDTH_MAX: u32 = 480;
pub const GROUP_WIDTH_DEFAULT: u32 = 230;
pub const VOLUME_DEFAULT: u32 = 100;

// ---- FR-29：歌词面板不透明度 / 皮肤背景模糊（app 级 [ui]，不随曲库切换）----
/// 歌词面板不透明度（%）：下限 40（低于此值文字不可读）、上限 100（完全不透明）、默认 80。
/// v0.20.13：默认落在 4 档（100/80/60/40）上，与分段控件一致。
pub const LYRICS_OPACITY_MIN: u32 = 40;
pub const LYRICS_OPACITY_MAX: u32 = 100;
pub const LYRICS_OPACITY_DEFAULT: u32 = 80;
/// 皮肤背景图模糊半径（px）：0 = 不模糊、上限 40（再大已无视觉收益且徒增 GPU 开销）、默认 18。
pub const SKIN_BLUR_MIN: u32 = 0;
pub const SKIN_BLUR_MAX: u32 = 40;
pub const SKIN_BLUR_DEFAULT: u32 = 18;

// ---- v0.20.8：主题风格（app 级 [ui]）----
/// 主题风格枚举（sanitize 只认这三种，非法值回退 scifi（VISUAL_THEME_DEFAULT））。
/// v0.20.16：毛玻璃改名「液态」；旧配置里的 glass 在 sanitize 里映射为 liquid。
pub const VISUAL_THEMES: [&str; 3] = ["solid", "liquid", "scifi"];
pub const VISUAL_THEME_DEFAULT: &str = "scifi";

// ---- FR-30：联网总闸 / 远程版本检测（app 级 [ui]，默认全部关闭）----
/// 允许的更新源（目前只有 GitHub；新增源时在此登记并在前端 UPDATE_SOURCES 同步）。
pub const UPDATE_SOURCES: [&str; 1] = ["github"];
pub const UPDATE_SOURCE_DEFAULT: &str = "github";
/// 检查频率：daily = 24h / weekly = 7d / monthly = 滚动 30 天。均为「启动触发 + 间隔节流」。
pub const UPDATE_INTERVALS: [&str; 3] = ["daily", "weekly", "monthly"];
pub const UPDATE_INTERVAL_DEFAULT: &str = "daily";

fn default_sidebar_width() -> u32 { SIDEBAR_WIDTH_DEFAULT }
fn default_group_width() -> u32 { GROUP_WIDTH_DEFAULT }
fn default_volume() -> u32 { VOLUME_DEFAULT }
/// 音量接口写入的宽容钳制：坏值回默认，合法值四舍五入到 [0, 100]。
pub fn clamp_volume(n: f64) -> u32 {
    if !n.is_finite() { return VOLUME_DEFAULT; }
    (n.round() as u64).min(100) as u32
}
fn default_lyrics_opacity() -> u32 { LYRICS_OPACITY_DEFAULT }
fn default_skin_blur() -> u32 { SKIN_BLUR_DEFAULT }
fn default_visual_theme() -> String { VISUAL_THEME_DEFAULT.to_string() }
fn default_update_source() -> String { UPDATE_SOURCE_DEFAULT.to_string() }
fn default_update_interval() -> String { UPDATE_INTERVAL_DEFAULT.to_string() }
/// v0.25.0：回收站 30 天自动清理开关，默认开启（老配置缺键回退 true）。
fn default_trash_auto_clean() -> bool { true }
/// v1.1.2：左侧栏「分类浏览」分组展开态，默认展开（老配置缺键回退 true）。
fn default_browse_group_expanded() -> bool { true }
/// 布局皮肤：v0.15.0 起唯一 modern。字段保留仅为兼容旧配置（classic 等值读时自动回退 modern）。
/// 与 `skin_type`/`skin_preset`（底层背景皮肤）正交：前者换「界面布局皮肤」，后者换「背景图」。
fn default_layout_skin() -> String { "modern".to_string() }

/// 枚举型字符串钳制：非法值一律回退默认，避免前端拿到未登记源 / 频率而拼出意外 URL。
pub fn clamp_update_source(v: &str) -> String {
    if UPDATE_SOURCES.contains(&v) { v.to_string() } else { default_update_source() }
}
pub fn clamp_update_interval(v: &str) -> String {
    if UPDATE_INTERVALS.contains(&v) { v.to_string() } else { default_update_interval() }
}

/// FR-29：把前端滑块 / 接口的数值钳到合法区间；非有限值回退默认。
pub fn clamp_lyrics_opacity(v: f64) -> u32 {
    if !v.is_finite() { return LYRICS_OPACITY_DEFAULT; }
    (v.round() as i64).clamp(LYRICS_OPACITY_MIN as i64, LYRICS_OPACITY_MAX as i64) as u32
}
pub fn clamp_skin_blur(v: f64) -> u32 {
    if !v.is_finite() { return SKIN_BLUR_DEFAULT; }
    (v.round() as i64).clamp(SKIN_BLUR_MIN as i64, SKIN_BLUR_MAX as i64) as u32
}

/// u32 字段宽容反序列化：配置文件手写坏值（负数 / 字符串 / 布尔）不会让整份配置加载失败；
/// 越界值统一交给 `UiConfig::sanitize()` 回退到各字段默认值。
fn de_ui_u32<'de, D>(de: D) -> std::result::Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::{Error, Visitor};
    use std::fmt;
    struct U32Visitor;
    impl<'de> Visitor<'de> for U32Visitor {
        type Value = u32;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("非负整数") }
        fn visit_i64<E: Error>(self, v: i64) -> std::result::Result<u32, E> {
            Ok(if v <= 0 { 0 } else { v.min(u32::MAX as i64) as u32 })
        }
        fn visit_u64<E: Error>(self, v: u64) -> std::result::Result<u32, E> {
            Ok(v.min(u32::MAX as u64) as u32)
        }
        fn visit_f64<E: Error>(self, v: f64) -> std::result::Result<u32, E> {
            Ok(if v.is_finite() && v > 0.0 { v.round().min(u32::MAX as f64) as u32 } else { 0 })
        }
        fn visit_str<E: Error>(self, v: &str) -> std::result::Result<u32, E> {
            Ok(v.trim().parse::<f64>().map(|n| if n.is_finite() && n > 0.0 { n.round().min(u32::MAX as f64) as u32 } else { 0 }).unwrap_or(0))
        }
        fn visit_bool<E: Error>(self, _v: bool) -> std::result::Result<u32, E> { Ok(0) }
        fn visit_none<E: Error>(self) -> std::result::Result<u32, E> { Ok(0) }
        fn visit_unit<E: Error>(self) -> std::result::Result<u32, E> { Ok(0) }
    }
    de.deserialize_any(U32Visitor)
}

/// FR-30：枚举型字符串字段的宽容反序列化。配置文件里手写的数字 / 布尔不会让整份配置加载失败，
/// 统一转成字符串后由 `UiConfig::sanitize()` 用 `clamp_update_*()` 回退到已登记枚举值。
fn de_ui_enum_string<'de, D>(de: D) -> std::result::Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::{Error, Visitor};
    use std::fmt;
    struct StrVisitor;
    impl<'de> Visitor<'de> for StrVisitor {
        type Value = String;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("字符串枚举值") }
        fn visit_str<E: Error>(self, v: &str) -> std::result::Result<String, E> { Ok(v.to_string()) }
        fn visit_string<E: Error>(self, v: String) -> std::result::Result<String, E> { Ok(v) }
        fn visit_i64<E: Error>(self, v: i64) -> std::result::Result<String, E> { Ok(v.to_string()) }
        fn visit_u64<E: Error>(self, v: u64) -> std::result::Result<String, E> { Ok(v.to_string()) }
        fn visit_f64<E: Error>(self, v: f64) -> std::result::Result<String, E> { Ok(v.to_string()) }
        fn visit_bool<E: Error>(self, v: bool) -> std::result::Result<String, E> { Ok(v.to_string()) }
        fn visit_none<E: Error>(self) -> std::result::Result<String, E> { Ok(String::new()) }
        fn visit_unit<E: Error>(self) -> std::result::Result<String, E> { Ok(String::new()) }
    }
    de.deserialize_any(StrVisitor)
}

// ---- 自动播放列表（无名播放列表）生成上限 n（FR-17，属应用设置，不随曲库切换）----
pub const AUTO_PLAYLIST_COUNT_UNLIMITED: u32 = 0;
pub const AUTO_PLAYLIST_COUNT_MIN: u32 = 20;
// v0.21.31：上限 200→999；v1.7.10：999→99（与 0=无限制 拉开梯度）；设置→列表三档 seg（20 / 99 / 无限制）。
pub const AUTO_PLAYLIST_COUNT_MAX: u32 = 99;
pub const AUTO_PLAYLIST_COUNT_DEFAULT: u32 = 20;

fn default_auto_playlist_count() -> u32 {
    AUTO_PLAYLIST_COUNT_DEFAULT
}

/// n 的宽容归一化：0 表示无限制；负数 / 非数字 / NaN / 无穷回退默认，其余四舍五入并钳制到 [20, 99]。
pub fn clamp_auto_playlist_count(n: f64) -> u32 {
    if !n.is_finite() {
        return AUTO_PLAYLIST_COUNT_DEFAULT;
    }
    if n == AUTO_PLAYLIST_COUNT_UNLIMITED as f64 {
        return AUTO_PLAYLIST_COUNT_UNLIMITED;
    }
    if n < AUTO_PLAYLIST_COUNT_MIN as f64 {
        return AUTO_PLAYLIST_COUNT_DEFAULT;
    }
    (n.round() as u32)
        .min(AUTO_PLAYLIST_COUNT_MAX)
        .max(AUTO_PLAYLIST_COUNT_MIN)
}

/// 配置文件里手写的 n 可能是数字、数字字符串甚至缺值，全部宽容接住，避免整份配置加载失败。
fn de_auto_playlist_count<'de, D>(de: D) -> std::result::Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::{Error, Visitor};
    use std::fmt;
    struct CountVisitor;
    impl<'de> Visitor<'de> for CountVisitor {
        type Value = u32;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("0 或 20..=99 的整数（0 表示无限制，也接受数字字符串）")
        }
        fn visit_i64<E: Error>(self, v: i64) -> std::result::Result<u32, E> {
            Ok(clamp_auto_playlist_count(v as f64))
        }
        fn visit_u64<E: Error>(self, v: u64) -> std::result::Result<u32, E> {
            Ok(clamp_auto_playlist_count(v as f64))
        }
        fn visit_f64<E: Error>(self, v: f64) -> std::result::Result<u32, E> {
            Ok(clamp_auto_playlist_count(v))
        }
        fn visit_str<E: Error>(self, v: &str) -> std::result::Result<u32, E> {
            Ok(clamp_auto_playlist_count(
                v.trim().parse::<f64>().unwrap_or(f64::NAN),
            ))
        }
        fn visit_bool<E: Error>(self, _v: bool) -> std::result::Result<u32, E> {
            Ok(default_auto_playlist_count())
        }
        fn visit_none<E: Error>(self) -> std::result::Result<u32, E> {
            Ok(default_auto_playlist_count())
        }
        fn visit_unit<E: Error>(self) -> std::result::Result<u32, E> {
            Ok(default_auto_playlist_count())
        }
    }
    de.deserialize_any(CountVisitor)
}

/// 界面偏好配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiConfig {
    /// 歌曲列表显示列：有序的**可见**列 key 列表（顺序即显示顺序）。
    /// 可选 key：name(曲名) / artist(艺人) / album(专辑) / quality_tier(音质)
    ///          / duration_ms(时长) / file_size(文件大小)
    ///          / imported_at(导入时间) / created_at(创建时间)。
    /// 缺失时回退 `default_track_columns()`：文件大小 / 导入时间 / 创建时间默认隐藏，
    /// 三者仍是可选项，只能由「设置 → 列表 → 歌曲列表显示项」勾选后经 `/api/columns` 打开。
    #[serde(default = "default_track_columns")]
    pub track_columns: Vec<String>,
    /// 是否曾由「设置 → 列表」显式保存过显示列。
    /// 用于区分「旧版本从未保存过（此时按新默认迁移：剔除文件大小 / 导入时间 / 创建时间，
    /// 不补任何默认隐藏列）」与「用户刻意开启过这些列」——两者在 `track_columns` 的值上
    /// 可能完全一样，必须靠这个标志判别，否则会反复覆盖用户主动的选择。
    #[serde(default)]
    pub track_columns_saved: bool,
    /// 「曲名」列宽度占比（%）。八列占比之和恒为 100。
    #[serde(default = "default_width_name")]
    pub width_name: f64,
    /// 「艺人」列宽度占比（%）。
    #[serde(default = "default_width_artist")]
    pub width_artist: f64,
    /// 「专辑」列宽度占比（%）。
    #[serde(default = "default_width_album")]
    pub width_album: f64,
    /// 「音质」列宽度占比（%）。
    #[serde(default = "default_width_quality_tier")]
    pub width_quality_tier: f64,
    /// 「时长」列宽度占比（%）。
    #[serde(default = "default_width_duration_ms")]
    pub width_duration_ms: f64,
    /// 「文件大小」列宽度占比（%）。
    #[serde(default = "default_width_file_size")]
    pub width_file_size: f64,
    /// 「导入时间」列宽度占比（%）。
    #[serde(default = "default_width_imported_at")]
    pub width_imported_at: f64,
    /// 「创建时间」列宽度占比（%）。
    #[serde(default = "default_width_created_at")]
    pub width_created_at: f64,
    // ---- 外观 / 主题方案（app 级偏好，与布局、列宽同落在 [ui] 段）----
    // 说明：自定义皮肤的图片本体是 base64 data URL（可达数百 KB～数 MB），**不写入 TOML**，
    // 仍由前端 localStorage 兜底；配置文件只存能复现「主题方案」的轻量字段。
    // 一律用 String（空串 = 未设置），避免 Option::None 在 TOML 序列化时被跳过，
    // 导致「清除皮肤 / 恢复默认」时旧值无法被就地覆盖。
    /// 主题模式：light(浅色) / system(跟随系统) / dark(暗色)。默认 light（v0.11.4 起，用户要求首屏浅色）。
    #[serde(default = "default_theme")]
    pub theme: String,
    /// 界面语言：zh-CN(中文) / system(跟随 Windows 显示语言，默认) / en(English)。
    /// v1.7.0 b 级：与主题模式正交，落 app 级 `[ui]`，非法值回退 system。
    #[serde(default = "default_language")]
    pub language: String,
    /// 手动主题色（#RRGGBB，空串 = 无主题色：侧栏走出厂纯深底 #222/#191919，按钮用 CSS 默认蓝）。
    /// #37 起恢复消费：前端写 `--primary` / `--primary-dark`，并同步原生标题栏颜色。
    /// v0.20.6 起出厂默认改为空串（= README 界面预览同款深底侧栏）；选色后走 has-accent 染色。
    #[serde(default = "default_accent")]
    pub accent: String,
    /// 皮肤类型：""(无皮肤) / preset(预设渐变) / custom(自定义图片)。v0.20.6 起出厂默认 ""（无皮肤，与界面预览一致）。
    #[serde(default = "default_skin_type")]
    pub skin_type: String,
    /// 预设皮肤 id（仅 skin_type=preset 有效，如 aurora / sakura / mint / purple / ocean）。默认 ocean。
    #[serde(default = "default_skin_preset")]
    pub skin_preset: String,
    /// 皮肤背景自动提取的强调色（#RRGGBB）。#37 起恢复消费：选图片时 64×64 canvas 取色，
    /// 落盘后首屏脚本可提前预设，重启无需重新解码图片；无皮肤时应为空串。
    /// 默认 Radix blue 9 #0090ff（与出厂强调色一致，深海背景的自动强调色）。
    #[serde(default = "default_skin_accent")]
    pub skin_accent: String,
    /// 布局皮肤：v0.15.0 起唯一 modern；字段保留兼容旧配置，读时归一。
    /// 与 `skin_type`/`skin_preset`（底层背景皮肤）正交：前者换「界面布局皮肤」，后者换「背景图」。
    #[serde(default = "default_layout_skin")]
    pub layout_skin: String,
    /// 是否曾由前端显式保存过外观方案。
    /// 用于区分「旧版本从未写入外观（此时应把 localStorage 里的老偏好迁移进配置）」与
    /// 「用户显式把主题设成默认值」——两者在字段值上完全一样，必须靠这个标志判别。
    /// v0.6 起默认 true：出厂即携带 modern + 深海蓝背景 + 图标蓝强调色这一完整外观方案，
    /// 首跑须走 `if (cfg.saved)` 分支保留该默认，而非被 `!saved` 迁移分支清空皮肤。
    #[serde(default = "default_appearance_saved")]
    pub appearance_saved: bool,
    /// 自动（无名）播放列表最多列入的歌曲数 n（默认 20 / 三档 seg 20·99·无限制 / 手改区间 20..=99，0=无限制）。
    /// **只约束队列生成器**：不读不改任何列表的 DB 内容、UI 行数、导出内容；
    /// 有名播放列表的队列恒为列表全量，不受 n 影响（FR-17 已拍板）。
    /// 属应用设置，落在 app 级 `kqk-app.toml`，切换曲库不随之变化。
    #[serde(
        default = "default_auto_playlist_count",
        deserialize_with = "de_auto_playlist_count"
    )]
    pub auto_playlist_count: u32,
    // ---- FR-24：侧栏宽度 / 收缩态 / 播放器音量（app 级偏好，与布局列宽同落 [ui]）----
    /// 一级 tab 栏宽度（px），默认 144，允许 [96, 320]。
    #[serde(default = "default_sidebar_width", deserialize_with = "de_ui_u32")]
    pub sidebar_width: u32,
    /// 二级分组栏宽度（px），默认 230，允许 [160, 480]。
    #[serde(default = "default_group_width", deserialize_with = "de_ui_u32")]
    pub group_width: u32,
    /// 一级栏收起态（收起后保留小图标窄条 + 常驻展开把手）。
    #[serde(default)]
    pub sidebar_collapsed: bool,
    /// 二级栏收起态。
    #[serde(default)]
    pub group_collapsed: bool,
    /// 播放音量 0–100（app 级，跨重启、换曲库不变；不写 playstate.json）。
    #[serde(default = "default_volume", deserialize_with = "de_ui_u32")]
    pub volume: u32,
    /// 静音开关（静音时保留 volume，恢复时回到该音量）。
    #[serde(default)]
    pub muted: bool,
    // ---- FR-29：歌词半透明 + 皮肤底层模糊（两项均可在「设置 → 外观」拖动滑块）----
    /// 歌词面板背景不透明度（%），[40, 100]，默认 80（4 档之一）。只影响底色，不影响文字。
    #[serde(default = "default_lyrics_opacity", deserialize_with = "de_ui_u32")]
    pub lyrics_opacity: u32,
    /// 皮肤背景图模糊半径（px），[0, 40]，默认 18。0 = 原图直出。
    /// v0.20.8 起皮肤背景 UI 已删除，字段保留只为兼容旧配置读取（不再写入）。
    #[serde(default = "default_skin_blur", deserialize_with = "de_ui_u32")]
    pub skin_blur: u32,
    // ---- v0.20.8：主题风格系统（风格 × 明暗正交；背景通透度全局滑块）----
    /// 主题风格：solid(实心) / liquid(液态，透出桌面 + 系统 Acrylic + 玻璃光泽) / scifi(伪 3D 渐变)。默认/非法回退 scifi（VISUAL_THEME_DEFAULT）。
    /// v0.20.16：旧值 glass 读时映射为 liquid。
    #[serde(default = "default_visual_theme")]
    pub visual_theme: String,
    // ---- FR-30：联网总闸 / 远程版本检测（默认全部关闭，零遥测、不下载任何文件）----
    /// 联网总闸。**false 时前端不得发起任何非本机请求**；关闭只灰显子项、不清零其值，
    /// 并立即隐藏更新提示条与两个红点（A3）。目前唯一联网点是 GitHub Releases 版本查询。
    #[serde(default)]
    pub network_enabled: bool,
    /// 是否允许启动后远程检测新版本（子项，受 `network_enabled` 约束）。总闸开启不自动打开本项。
    #[serde(default)]
    pub update_check_enabled: bool,
    /// 更新源，当前仅 `github`（前端 `UPDATE_SOURCES` 映射预留扩展）。
    #[serde(default = "default_update_source", deserialize_with = "de_ui_enum_string")]
    pub update_source: String,
    /// 检查频率 `daily`(24h) / `weekly`(7d) / `monthly`(30d)：启动触发 + 间隔节流，无后台定时器。
    #[serde(default = "default_update_interval", deserialize_with = "de_ui_enum_string")]
    pub update_check_interval: String,
    // ---- v0.25.0：回收站自动清理（app 级 [ui]，默认 true）----
    /// 回收站超过 30 天的条目自动彻底删除，默认开启。
    #[serde(default = "default_trash_auto_clean")]
    pub trash_auto_clean: bool,
    // ---- v1.1.2：左侧栏分组展开态（app 级 [ui]，默认 true = 展开）----
    /// 「分类浏览」分组（专辑/歌手/曲源）是否展开，默认展开。
    #[serde(default = "default_browse_group_expanded")]
    pub browse_group_expanded: bool,
    // ---- 交互增强（b 级）：托盘最小化 / 关闭行为（app 级 [ui]，默认 false = 不进托盘）----
    /// 关闭主窗口（× / Alt+F4 / 任务栏右键关闭）时最小化到托盘而非退出。默认 false。
    #[serde(default)]
    pub close_to_tray: bool,
    /// 最小化主窗口时隐藏到托盘（任务栏按钮消失）而非仅最小化。默认 false。
    #[serde(default)]
    pub minimize_to_tray: bool,
    // ---- v1.3.24：歌曲回收站列宽占比（%），与曲库 width_* 同口径、同归一化规则 ----
    #[serde(default = "default_trash_width_name")]
    pub trash_width_name: f64,
    #[serde(default = "default_trash_width_artist")]
    pub trash_width_artist: f64,
    #[serde(default = "default_trash_width_source")]
    pub trash_width_source: f64,
    #[serde(default = "default_trash_width_reason")]
    pub trash_width_reason: f64,
    #[serde(default = "default_trash_width_time")]
    pub trash_width_time: f64,
    #[serde(default = "default_trash_width_op")]
    pub trash_width_op: f64,
    // ---- v1.7.9：搜索历史 / 最近导出目录（app 级 [ui]）----
    // GUI 后端使用随机端口，localStorage 按 origin 隔离导致每次重启读不到旧值，
    // 因此这两项与外观/列宽一样以 kqk-app.toml 的 [ui] 段为权威源。
    /// 最近搜索词（最多 5 条，最新在前；空数组 = 无历史）。
    #[serde(default)]
    pub search_history: Vec<String>,
    /// 最近一次成功导出的目标目录（空串 = 未设置）。
    #[serde(default)]
    pub last_export_dir: String,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            track_columns: default_track_columns(),
            track_columns_saved: false,
            width_name: default_width_name(),
            width_artist: default_width_artist(),
            width_album: default_width_album(),
            width_quality_tier: default_width_quality_tier(),
            width_duration_ms: default_width_duration_ms(),
            width_file_size: default_width_file_size(),
            width_imported_at: default_width_imported_at(),
            width_created_at: default_width_created_at(),
            theme: default_theme(),
            language: default_language(),
            accent: default_accent(),
            skin_type: default_skin_type(),
            skin_preset: default_skin_preset(),
            skin_accent: default_skin_accent(),
            layout_skin: default_layout_skin(),
            appearance_saved: default_appearance_saved(),
            auto_playlist_count: default_auto_playlist_count(),
            sidebar_width: default_sidebar_width(),
            group_width: default_group_width(),
            sidebar_collapsed: false,
            group_collapsed: false,
            volume: default_volume(),
            muted: false,
            lyrics_opacity: default_lyrics_opacity(),
            skin_blur: default_skin_blur(),
            visual_theme: default_visual_theme(),
            network_enabled: false,
            update_check_enabled: false,
            update_source: default_update_source(),
            update_check_interval: default_update_interval(),
            close_to_tray: false,
            minimize_to_tray: false,
            trash_auto_clean: true,
            browse_group_expanded: true,
            trash_width_name: default_trash_width_name(),
            trash_width_artist: default_trash_width_artist(),
            trash_width_source: default_trash_width_source(),
            trash_width_reason: default_trash_width_reason(),
            trash_width_time: default_trash_width_time(),
            trash_width_op: default_trash_width_op(),
            search_history: Vec::new(),
            last_export_dir: String::new(),
        }
    }
}

impl UiConfig {
    /// 取某个列 key 的宽度占比（%）；未知列返回 0。
    pub fn width_for(&self, key: &str) -> f64 {
        match key {
            "name" => self.width_name,
            "artist" => self.width_artist,
            "album" => self.width_album,
            "quality_tier" => self.width_quality_tier,
            "duration_ms" => self.width_duration_ms,
            "file_size" => self.width_file_size,
            "imported_at" => self.width_imported_at,
            "created_at" => self.width_created_at,
            _ => 0.0,
        }
    }

    /// 设置某个列 key 的宽度占比（%）；非法值忽略。
    pub fn set_width(&mut self, key: &str, value: f64) -> bool {
        if !value.is_finite() || value <= 0.0 {
            return false;
        }
        match key {
            "name" => self.width_name = value,
            "artist" => self.width_artist = value,
            "album" => self.width_album = value,
            "quality_tier" => self.width_quality_tier = value,
            "duration_ms" => self.width_duration_ms = value,
            "file_size" => self.width_file_size = value,
            "imported_at" => self.width_imported_at = value,
            "created_at" => self.width_created_at = value,
            _ => return false,
        }
        true
    }

    /// 全部列的宽度占比（key → %），供接口返回。
    pub fn widths_map(&self) -> std::collections::BTreeMap<String, f64> {
        let mut m = std::collections::BTreeMap::new();
        for k in all_track_column_keys() {
            let w = self.width_for(&k);
            m.insert(k, w);
        }
        m
    }

    /// 回收站列宽占比（%）；与曲库 width_for 同口径，未知列返回 0。
    pub fn trash_width_for(&self, key: &str) -> f64 {
        match key {
            "name" => self.trash_width_name,
            "artist" => self.trash_width_artist,
            "source" => self.trash_width_source,
            "reason" => self.trash_width_reason,
            "time" => self.trash_width_time,
            "op" => self.trash_width_op,
            _ => 0.0,
        }
    }
    pub fn set_trash_width(&mut self, key: &str, w: f64) -> bool {
        if !w.is_finite() || w <= 0.0 {
            return false;
        }
        match key {
            "name" => self.trash_width_name = w,
            "artist" => self.trash_width_artist = w,
            "source" => self.trash_width_source = w,
            "reason" => self.trash_width_reason = w,
            "time" => self.trash_width_time = w,
            "op" => self.trash_width_op = w,
            _ => return false,
        }
        true
    }
    pub fn trash_widths_map(&self) -> std::collections::BTreeMap<String, f64> {
        let mut m = std::collections::BTreeMap::new();
        for k in all_trash_column_keys() {
            let w = self.trash_width_for(&k);
            m.insert(k, w);
        }
        m
    }

    /// 列宽占比归一化：单列 ≥ MIN_COLUMN_WIDTH_PCT 且总和 = 100（曲库 / 回收站共用）。
    fn normalize_widths(
        &mut self,
        keys: &[String],
        get: fn(&UiConfig, &str) -> f64,
        set: fn(&mut UiConfig, &str, f64) -> bool,
        default_for: fn(&str) -> f64,
    ) {
        for k in keys {
            let v = get(self, k);
            if !v.is_finite() || v < MIN_COLUMN_WIDTH_PCT {
                let _ = set(self, k, default_for(k));
            }
        }
        let sum: f64 = keys.iter().map(|k| get(self, k)).sum();
        if sum > 0.0 && (sum - 100.0).abs() > 0.01 {
            let scale = 100.0 / sum;
            for k in keys {
                set(self, k, get(self, k) * scale);
            }
        }
        // 二次校正：缩放后贴近下限的列抬回下限，再从富余列按占比扣回。
        let min = MIN_COLUMN_WIDTH_PCT;
        let mut deficit = 0.0;
        for k in keys {
            let v = get(self, k);
            if v < min {
                deficit += min - v;
                set(self, k, min);
            }
        }
        if deficit > 0.0 {
            let headroom: f64 = keys.iter().map(|k| (get(self, k) - min).max(0.0)).sum();
            if headroom > 0.0 {
                let factor = ((headroom - deficit) / headroom).max(0.0);
                for k in keys {
                    set(self, k, min + (get(self, k) - min).max(0.0) * factor);
                }
            }
        }
    }

    /// 归一化：列宽占比限定在 [MIN, MAX] 且总和归一到 100。
    ///
    /// 用户手改配置文件可能写出越界值（如占比和为 0 或 500），这里统一修正，
    /// 保证前端拿到的比例始终可用。
    pub fn sanitize(&mut self) {
        // 显示列：先过滤非法 / 重复的 key，空列表回退默认。
        let allowed = all_track_column_keys();
        let mut seen = std::collections::HashSet::new();
        self.track_columns
            .retain(|k| allowed.contains(k) && seen.insert(k.clone()));
        if self.track_columns.is_empty() {
            self.track_columns = default_track_columns();
        }
        // v0.21.6 旧配置迁移：track_columns_saved=false 表示「从未在设置面板里显式保存过显示项」。
        // 保留用户原有的列顺序与子集，但剔除新的默认隐藏列（文件大小 / 导入时间 / 创建时间）；
        // 绝不补任何默认隐藏列。显式保存过之后就完全尊重用户选择，不再自动改写。
        if !self.track_columns_saved {
            self.track_columns.retain(|k| k != "created_at"
                && k != "imported_at" && k != "file_size");
        }
        self.normalize_widths(&all_track_column_keys(), UiConfig::width_for, UiConfig::set_width, default_width_for);
        self.normalize_widths(&all_trash_column_keys(), UiConfig::trash_width_for, UiConfig::set_trash_width, default_trash_width_for);
        // 外观偏好：非法主题回退 light（default_theme）；颜色必须是 #RGB / #RRGGBB；
        // 皮肤类型只认 ""/preset/custom，且非预设皮肤不留 preset id、无皮肤不留派生色。
        if !THEME_MODES.contains(&self.theme.as_str()) {
            self.theme = default_theme();
        }
        if !LANGUAGE_MODES.contains(&self.language.as_str()) {
            self.language = default_language();
        }
        if !self.accent.is_empty() && !is_hex_color(&self.accent) {
            self.accent.clear();
        }
        if !self.skin_accent.is_empty() && !is_hex_color(&self.skin_accent) {
            self.skin_accent.clear();
        }
        if !matches!(self.skin_type.as_str(), "" | "preset" | "custom") {
            self.skin_type.clear();
        }
        if self.skin_type != "preset" {
            self.skin_preset.clear();
        }
        if self.skin_type.is_empty() {
            self.skin_accent.clear();
        }
        // 布局皮肤：v0.15.0 起唯一 modern；旧配置里的 classic 与任何非法值一律回退默认 modern。
        if self.layout_skin != "modern" {
            self.layout_skin = default_layout_skin();
        }
        // v0.20.16 主题风格：旧值 glass → liquid（无感迁移）；只认 solid / liquid / scifi，非法值回退 scifi（VISUAL_THEME_DEFAULT）。
        if self.visual_theme == "glass" {
            self.visual_theme = "liquid".to_string();
        }
        if !VISUAL_THEMES.contains(&self.visual_theme.as_str()) {
            self.visual_theme = default_visual_theme();
        }
        // 自动播放列表上限：双保险（反序列化已归一化，这里防止运行期被直接赋值越界；0=无限制）。
        self.auto_playlist_count = self.auto_playlist_count.min(AUTO_PLAYLIST_COUNT_MAX);
        // FR-24：侧栏宽度 / 音量。独立 px 与 0–100 音量，**不参与 8 列占比守恒归一化**。
        if !(SIDEBAR_WIDTH_MIN..=SIDEBAR_WIDTH_MAX).contains(&self.sidebar_width) {
            self.sidebar_width = default_sidebar_width();
        }
        if !(GROUP_WIDTH_MIN..=GROUP_WIDTH_MAX).contains(&self.group_width) {
            self.group_width = default_group_width();
        }
        self.volume = self.volume.min(100);
        // FR-29：两个滑块值越界（含配置文件手写的坏值）一律回退默认，
        // 与侧栏宽度的宽容策略一致；运行期接口写入则由 clamp_* 先钳制，不会走到这里。
        if !(LYRICS_OPACITY_MIN..=LYRICS_OPACITY_MAX).contains(&self.lyrics_opacity) {
            self.lyrics_opacity = LYRICS_OPACITY_DEFAULT;
        }
        if !(SKIN_BLUR_MIN..=SKIN_BLUR_MAX).contains(&self.skin_blur) {
            self.skin_blur = SKIN_BLUR_DEFAULT;
        }
        // FR-30：两个枚举型字符串只接受已登记值（配置文件手写坏值 / 接口脏数据都一样回退默认）。
        // 布尔总闸与子项不做强制联动——A3 要求关闭总闸时子项值保留、只灰显禁用。
        self.update_source = clamp_update_source(&self.update_source);
        self.update_check_interval = clamp_update_interval(&self.update_check_interval);
        // v1.7.9：搜索历史去重 / 去空 / 限长 5 条；导出目录去空白并限制合理长度。
        let mut seen = std::collections::HashSet::new();
        self.search_history = self.search_history.iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty() && s.len() <= 200)
            .filter(|s| seen.insert(s.to_string()))
            .take(5)
            .map(|s| s.to_string())
            .collect();
        self.last_export_dir = self.last_export_dir.trim().to_string();
        if self.last_export_dir.len() > 1024 {
            self.last_export_dir.clear();
        }
    }
}

// ---- v0.16.18：从 [ui] 拆出的非界面偏好（双读兼容：新段优先，旧 [ui] 键兜底）----

/// v0.18.0 b 级：图示均衡器偏好（app 级 `[playback].eq`）。
/// 10 段增益单位 dB；`gains` 恒为 10 项，`preset` 为内置预设 id（未知值回退 flat）。
/// v0.18.2：删除冗余的 `enabled` 开关 —— 全 0dB 即平坦 = 关闭；老配置里的键由 serde 忽略。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EqConfig {
    #[serde(default)]
    pub auto_by_genre: bool,
    /// v0.19.0 b 级：允许后台低优先级分析音频特征以适配智能均衡器；老配置默认开启。
    /// v0.21.32 起不参与判定，保留仅为兼容旧配置/旧前端读写。
    #[serde(default = "default_auto_analyze_features")]
    pub auto_analyze_features: bool,
    #[serde(default = "default_eq_preset")]
    pub preset: String,
    #[serde(default)]
    pub preamp: f64,
    #[serde(default = "default_eq_gains")]
    pub gains: Vec<f64>,
}

pub const EQ_BAND_COUNT: usize = 10;
pub const EQ_GAIN_MIN: f64 = -12.0;
pub const EQ_GAIN_MAX: f64 = 12.0;
pub const EQ_PREAMP_MIN: f64 = -6.0;
pub const EQ_PREAMP_MAX: f64 = 6.0;
/// v0.19.5：EQ 数值统一落在前端滑块的 0.5dB 网格，非有限值回 0。
fn quantize_eq_db(v: f64, min: f64, max: f64) -> f64 {
    if !v.is_finite() { return 0.0; }
    (v.clamp(min, max) * 2.0).round() / 2.0
}
/// 与前端 `EQ_PRESETS` 的 key 对齐；未知 id 一律回退 flat。
pub const EQ_PRESET_IDS: [&str; 9] = [
    "flat", "pop", "rock", "jazz", "classical", "electronic", "vocal", "bass", "treble",
];

fn default_eq_preset() -> String { "flat".to_string() }
fn default_eq_gains() -> Vec<f64> { vec![0.0; EQ_BAND_COUNT] }
fn default_auto_analyze_features() -> bool { true }

impl Default for EqConfig {
    fn default() -> Self {
        Self {
            auto_by_genre: false,
            auto_analyze_features: true,
            preset: default_eq_preset(),
            preamp: 0.0,
            gains: default_eq_gains(),
        }
    }
}

impl EqConfig {
    /// 宽容归一化：坏值（NaN / 无穷 / 长度错误 / 未知预设）一律回退默认或钳制，
    /// 避免手改配置或脏接口数据让前端 Web Audio 节点收到非法 gain。
    pub fn sanitize(&mut self) {
        if !EQ_PRESET_IDS.contains(&self.preset.as_str()) {
            self.preset = default_eq_preset();
        }
        self.preamp = quantize_eq_db(self.preamp, EQ_PREAMP_MIN, EQ_PREAMP_MAX);
        if self.gains.len() != EQ_BAND_COUNT {
            self.gains = default_eq_gains();
        }
        for g in &mut self.gains {
            *g = quantize_eq_db(*g, EQ_GAIN_MIN, EQ_GAIN_MAX);
        }
    }
}

// v1.2.12：播放模式是应用级偏好，与当前队列相互独立（清空队列 / 队列失效 / 重启都不重置）。
// 与前端 PLAY_MODES 同口径；老配置无 play_mode 键时回退 sequential。
pub const PLAY_MODES: [&str; 4] = ["sequential", "loop-all", "loop-one", "shuffle"];
pub const PLAY_MODE_DEFAULT: &str = "sequential";
pub fn clamp_play_mode(s: &str) -> String {
    let v = s.trim();
    if PLAY_MODES.contains(&v) { v.to_string() } else { PLAY_MODE_DEFAULT.to_string() }
}

/// 播放行为偏好（app 级 `[playback]`）：自动队列上限 + 音量 / 静音 + v0.18.0 均衡器 + v0.18.10 启动自动播放 + v1.2.12 播放模式。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybackConfig {
    #[serde(default = "default_auto_playlist_count", deserialize_with = "de_auto_playlist_count")]
    pub auto_playlist_count: u32,
    #[serde(default = "default_volume", deserialize_with = "de_ui_u32")]
    pub volume: u32,
    #[serde(default)]
    pub muted: bool,
    /// v0.18.0：老配置无 `eq` 键时回退全平坦 / 全关，无需迁移。
    #[serde(default)]
    pub eq: EqConfig,
    /// v0.18.10：启动后自动播放恢复的上次歌曲（默认关，老配置无键回退 false）。
    #[serde(default)]
    pub auto_play_on_start: bool,
    /// v1.2.12：播放模式（sequential / loop-all / loop-one / shuffle，坏值回退 sequential）。
    #[serde(default = "default_play_mode", deserialize_with = "de_ui_enum_string")]
    pub play_mode: String,
}

fn default_play_mode() -> String {
    PLAY_MODE_DEFAULT.to_string()
}

impl Default for PlaybackConfig {
    fn default() -> Self {
        Self {
            auto_playlist_count: default_auto_playlist_count(),
            volume: default_volume(),
            muted: false,
            eq: EqConfig::default(),
            auto_play_on_start: false,
            play_mode: default_play_mode(),
        }
    }
}

impl PlaybackConfig {
    pub fn from_ui(ui: &UiConfig) -> Self {
        // EQ 无旧 `[ui]` 同名键可继承，老配置首次读取即出厂平坦。
        Self {
            auto_playlist_count: ui.auto_playlist_count,
            volume: ui.volume,
            muted: ui.muted,
            eq: EqConfig::default(),
            auto_play_on_start: false,
            play_mode: default_play_mode(),
        }
    }
    /// 与 `UiConfig::sanitize()` 对这三项的规则保持一致；EQ 独立钳制。
    pub fn sanitize(&mut self) {
        self.auto_playlist_count = self.auto_playlist_count.min(AUTO_PLAYLIST_COUNT_MAX);
        self.volume = self.volume.min(100);
        self.play_mode = clamp_play_mode(&self.play_mode);
        self.eq.sanitize();
    }
    pub fn apply_to_ui(&self, ui: &mut UiConfig) {
        ui.auto_playlist_count = self.auto_playlist_count;
        ui.volume = self.volume;
        ui.muted = self.muted;
        // EQ / play_mode 只存 `[playback]`，不回写 `[ui]`（保持 UI_FIELD_ORDER 35 项不变）。
    }
}

/// 联网偏好（app 级 `[network]`）：总闸 + 版本检测子项，默认全关。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkConfig {
    #[serde(default)]
    pub network_enabled: bool,
    #[serde(default)]
    pub update_check_enabled: bool,
    #[serde(default = "default_update_source", deserialize_with = "de_ui_enum_string")]
    pub update_source: String,
    #[serde(default = "default_update_interval", deserialize_with = "de_ui_enum_string")]
    pub update_check_interval: String,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            network_enabled: false,
            update_check_enabled: false,
            update_source: default_update_source(),
            update_check_interval: default_update_interval(),
        }
    }
}

impl NetworkConfig {
    pub fn from_ui(ui: &UiConfig) -> Self {
        Self {
            network_enabled: ui.network_enabled,
            update_check_enabled: ui.update_check_enabled,
            update_source: ui.update_source.clone(),
            update_check_interval: ui.update_check_interval.clone(),
        }
    }
    pub fn sanitize(&mut self) {
        self.update_source = clamp_update_source(&self.update_source);
        self.update_check_interval = clamp_update_interval(&self.update_check_interval);
    }
    pub fn apply_to_ui(&self, ui: &mut UiConfig) {
        ui.network_enabled = self.network_enabled;
        ui.update_check_enabled = self.update_check_enabled;
        ui.update_source = self.update_source.clone();
        ui.update_check_interval = self.update_check_interval.clone();
    }
}

/// 窗口行为偏好（app 级 `[window]`）：关闭 / 最小化到托盘，默认关闭。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowConfig {
    #[serde(default)]
    pub close_to_tray: bool,
    #[serde(default)]
    pub minimize_to_tray: bool,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self { close_to_tray: false, minimize_to_tray: false }
    }
}

impl WindowConfig {
    pub fn from_ui(ui: &UiConfig) -> Self {
        Self { close_to_tray: ui.close_to_tray, minimize_to_tray: ui.minimize_to_tray }
    }
    pub fn apply_to_ui(&self, ui: &mut UiConfig) {
        ui.close_to_tray = self.close_to_tray;
        ui.minimize_to_tray = self.minimize_to_tray;
    }
}

/// 合法的主题模式（与前端 #ap-theme-seg 的三个分段按钮一致）。
pub const THEME_MODES: [&str; 3] = ["light", "system", "dark"];

/// 合法的界面语言档位（与前端 #ap-language-seg 的三个分段按钮一致）。
/// `system` = 跟随 Windows 显示语言（zh-* → 简体中文，其余 → English）。
pub const LANGUAGE_MODES: [&str; 3] = ["zh-CN", "system", "en"];

fn default_theme() -> String {
    "light".to_string()
}
fn default_language() -> String {
    "system".to_string()
}
/// 手动主题色出厂默认：空串 = 无主题色（v0.20.6 起，出厂深底侧栏 + CSS 默认蓝按钮，即界面预览同款）。
/// 选色后走 has-accent 染色；色板「默认」项即写回空串。
fn default_accent() -> String {
    String::new()
}
/// 背景皮肤类型出厂默认：空串 = 无皮肤（v0.20.6 起，深海蓝仍为预设渐变首项，用户可随时开启）。
fn default_skin_type() -> String {
    String::new()
}
/// 背景皮肤预设 id 出厂默认：ocean（深海蓝）。
fn default_skin_preset() -> String {
    "ocean".to_string()
}
/// 背景皮肤自动强调色出厂默认：Radix blue 9 #0090ff（与出厂强调色一致）。
fn default_skin_accent() -> String {
    "#0090ff".to_string()
}
/// 出厂外观方案 v0.20.6 起 = modern + 无皮肤 + 无主题色（深底侧栏），首跑须保留默认而非清空。
fn default_appearance_saved() -> bool {
    true
}

/// 是否为 #RGB / #RRGGBB 形式的颜色（配置文件里手写的颜色必须过这道校验）。
pub fn is_hex_color(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 4 && b.len() != 7 {
        return false;
    }
    b[0] == b'#' && b[1..].iter().all(|c| c.is_ascii_hexdigit())
}

/// 列宽占比下限（%）：防止某列被拖到几乎不可见。
pub const MIN_COLUMN_WIDTH_PCT: f64 = 4.0;

fn default_width_name() -> f64 {
    24.0
}
fn default_width_artist() -> f64 {
    16.0
}
fn default_width_album() -> f64 {
    18.0
}
fn default_width_quality_tier() -> f64 {
    6.0
}
fn default_width_duration_ms() -> f64 {
    6.0
}
fn default_width_file_size() -> f64 {
    8.0
}
fn default_width_imported_at() -> f64 {
    11.0
}
fn default_width_created_at() -> f64 {
    11.0
}

/// 某列的默认宽度占比（%）。
fn default_width_for(key: &str) -> f64 {
    match key {
        "name" => default_width_name(),
        "artist" => default_width_artist(),
        "album" => default_width_album(),
        "quality_tier" => default_width_quality_tier(),
        "duration_ms" => default_width_duration_ms(),
        "file_size" => default_width_file_size(),
        "imported_at" => default_width_imported_at(),
        "created_at" => default_width_created_at(),
        _ => 10.0,
    }
}

fn default_trash_width_name() -> f64 { 45.05 }
fn default_trash_width_artist() -> f64 { 12.09 }
fn default_trash_width_source() -> f64 { 8.79 }
fn default_trash_width_reason() -> f64 { 9.89 }
fn default_trash_width_time() -> f64 { 14.29 }
fn default_trash_width_op() -> f64 { 9.89 }
fn default_trash_width_for(key: &str) -> f64 {
    match key {
        "name" => default_trash_width_name(),
        "artist" => default_trash_width_artist(),
        "source" => default_trash_width_source(),
        "reason" => default_trash_width_reason(),
        "time" => default_trash_width_time(),
        "op" => default_trash_width_op(),
        _ => 10.0,
    }
}
/// 回收站可持久化的全部列 key（勾选列固定 32px，不参与百分比）。
pub fn all_trash_column_keys() -> Vec<String> {
    vec![
        "name".into(), "artist".into(), "source".into(),
        "reason".into(), "time".into(), "op".into(),
    ]
}

/// 歌曲列表可用的全部列 key（顺序即默认显示顺序）。
pub fn all_track_column_keys() -> Vec<String> {
    vec![
        "name".into(),
        "artist".into(),
        "album".into(),
        "quality_tier".into(),
        "duration_ms".into(),
        "file_size".into(),
        "imported_at".into(),
        "created_at".into(),
    ]
}

/// 默认可见列（按 all_track_column_keys 顺序）：曲名 / 艺人 / 专辑 / 音质 / 时长。
///
/// 文件大小 / 导入时间 / 创建时间**默认不显示**——三者仍是合法列，
/// 只能由「设置 → 列表 → 歌曲列表显示项」勾选后经 `/api/columns` 显式打开。
/// 这样既保留数据完整性，又不让默认曲目列表被额外列挤占宽度。
fn default_track_columns() -> Vec<String> {
    all_track_column_keys()
        .into_iter()
        .filter(|k| k != "created_at" && k != "imported_at" && k != "file_size")
        .collect()
}

// ============================================================
// 两份持久化文件
// ============================================================

/// 配置文件版本元信息（写入配置文件顶层的 `[meta]` 段）。
///
/// 两个字段的含义：
/// - `config_version`：**生成该配置文件时的构建版本号**（写入时取当前 `APP_VERSION`）；
/// - `min_compatible_version`：**可正常解析该配置的最低应用版本号**（当前为 `MIN_COMPATIBLE_VERSION`）。
///
/// 读取配置时据此判断兼容性（见 `assess_compat`）：兼容则**沿用现有内容**，仅按需更新这两个字段；
/// 不兼容才允许重建，并必须说明冲突原因（见 `ConfigCompat::Conflict`）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ConfigMeta {
    /// 生成该配置文件的构建版本号。
    #[serde(default)]
    pub config_version: String,
    /// 能够正常解析该配置文件的最低应用版本号。
    #[serde(default)]
    pub min_compatible_version: String,
}

impl ConfigMeta {
    /// 当前构建版本对应的元信息（写盘时使用）。
    pub fn current() -> Self {
        ConfigMeta {
            config_version: crate::app::APP_VERSION.to_string(),
            min_compatible_version: crate::app::MIN_COMPATIBLE_VERSION.to_string(),
        }
    }

    /// 是否为「无版本信息」的旧配置（缺 `[meta]` 段或字段为空）。
    pub fn is_empty(&self) -> bool {
        self.config_version.is_empty() && self.min_compatible_version.is_empty()
    }
}

/// 配置文件与当前程序的**兼容判定结果**。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigCompat {
    /// 兼容：沿用现有配置内容，仅按需更新版本信息，**不删除、不重写**。
    Compatible,
    /// 旧格式（无 `[meta]` 版本信息）：内容沿用，并补写版本信息。
    Legacy,
    /// 逻辑冲突（结构或字段不兼容）：允许重建配置，`reason` 明确说明冲突原因。
    Conflict { reason: String },
}

impl ConfigCompat {
    /// 是否需要重建配置（仅冲突时为真）。
    pub fn is_conflict(&self) -> bool {
        matches!(self, ConfigCompat::Conflict { .. })
    }

    /// 冲突原因（非冲突时为空串）。
    pub fn reason(&self) -> &str {
        match self {
            ConfigCompat::Conflict { reason } => reason,
            _ => "",
        }
    }

    /// 供接口/日志使用的短标签。
    pub fn label(&self) -> &'static str {
        match self {
            ConfigCompat::Compatible => "compatible",
            ConfigCompat::Legacy => "legacy",
            ConfigCompat::Conflict { .. } => "conflict",
        }
    }
}

/// **app 级配置**：存放到 app 自身文件夹（exe 目录）的 `kqk-app.toml`。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    /// 当前曲库路径（app 级特例）。
    #[serde(default)]
    pub last_library_dir: Option<PathBuf>,
    /// v0.19.7：最近曲库列表（app 级入口记录）。旧配置缺失时回退空数组。
    #[serde(default)]
    pub recent_libraries: Vec<LibraryHistoryEntry>,
    /// 版本元信息（`[meta]` 段）。旧配置没有该段时回退为空（判为 Legacy，内容仍沿用）。
    #[serde(default)]
    pub meta: ConfigMeta,
    #[serde(default)]
    pub netease: NeteaseConfig,
    #[serde(default, rename = "ncm")]
    pub converter: ConverterConfig,
    /// v1.8.5：FFmpeg 转码插件配置（`[transcode]`）；缺段时默认启用 + 空路径。
    #[serde(default)]
    pub transcode: TranscodeConfig,
    #[serde(default)]
    pub scanner: ScannerConfig,
    #[serde(default)]
    pub import: ImportConfig,
    #[serde(default)]
    pub server: ServerConfig,
    #[serde(default)]
    pub logging: LoggingConfig,
    #[serde(default)]
    pub ui: UiConfig,
    /// v0.16.18 起非 UI 偏好拆到独立段；`None` = 老配置未写新段，回退读 `[ui]` 同名键。
    #[serde(default)]
    pub playback: Option<PlaybackConfig>,
    #[serde(default)]
    pub network: Option<NetworkConfig>,
    #[serde(default)]
    pub window: Option<WindowConfig>,
}

/// **曲库级配置**：存放到 `<曲库>/.mt/config.toml`。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibrarySettings {
    #[serde(default)]
    pub paths: PathsConfig,
    #[serde(default)]
    pub library: LibraryConfig,
    /// 曲库来源数组（`[[sources]]`），**随曲库走**：切库换清单，切回自动恢复。
    ///
    /// 空数组时**不写出**该键：`toml::to_string_pretty` 对空 Vec 会生成顶层
    /// `sources = []`，若之后又经 `save_sources_in_place` 追加 `[[sources]]`，
    /// 同一键出现两次会让整份 TOML 解析失败（历史 bug：重启后误回首跑向导）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<SourceEntry>,
    /// 版本元信息（`[meta]` 段）。
    #[serde(default)]
    pub meta: ConfigMeta,
}

/// 配置文件版本状态（供接口 / 界面展示版本信息与冲突原因）。
#[derive(Debug, Clone, Default)]
pub struct ConfigStatus {
    /// app 级配置（`kqk-app.toml`）记录的生成版本号。
    pub app_config_version: String,
    /// app 级配置要求的最低兼容版本号。
    pub app_min_compatible_version: String,
    /// app 级配置兼容判定：`compatible` / `legacy` / `conflict`。
    pub app_compat: String,
    /// app 级配置冲突原因（无冲突为空串）。
    pub app_conflict_reason: String,
    /// 曲库级配置（`.mt/config.toml`）记录的生成版本号。
    pub library_config_version: String,
    /// 曲库级配置要求的最低兼容版本号。
    pub library_min_compatible_version: String,
    /// 曲库级配置兼容判定。
    pub library_compat: String,
    /// 曲库级配置冲突原因（无冲突为空串）。
    pub library_conflict_reason: String,
}

impl ConfigStatus {
    /// 由启动加载结果构造。
    pub fn from_loaded(l: &LoadedConfig) -> Self {
        ConfigStatus {
            app_config_version: l.app_meta.config_version.clone(),
            app_min_compatible_version: l.app_meta.min_compatible_version.clone(),
            app_compat: l.app_compat.label().to_string(),
            app_conflict_reason: l.app_compat.reason().to_string(),
            library_config_version: l.library_meta.config_version.clone(),
            library_min_compatible_version: l.library_meta.min_compatible_version.clone(),
            library_compat: l.library_compat.label().to_string(),
            library_conflict_reason: l.library_compat.reason().to_string(),
        }
    }

    /// 切库后按**目标库**配置重算曲库侧状态（app 侧字段不变）。
    pub fn refresh_library_side(status: &mut Self, lib_path: &Path, library_dir: &Path) {
        let (lib, compat, _) = load_library_settings_with_compat(lib_path, library_dir);
        status.library_config_version = lib.meta.config_version;
        status.library_min_compatible_version = lib.meta.min_compatible_version;
        status.library_compat = compat.label().to_string();
        status.library_conflict_reason = compat.reason().to_string();
    }
}

/// 启动时加载到的两份配置及其路径。
#[derive(Debug, Clone)]
pub struct LoadedConfig {
    /// 运行期有效配置（合并视图）。
    pub cfg: Config,
    /// app 配置文件路径（`kqk-app.toml`）。
    pub app_path: PathBuf,
    /// 曲库配置文件路径（`<曲库>/.mt/config.toml`；未配置曲库时为 guest 路径）。
    pub library_path: PathBuf,
    /// 当前曲库是否已初始化。
    pub library_configured: bool,
    /// app 级配置的版本元信息（磁盘上实际记录的）。
    pub app_meta: ConfigMeta,
    /// app 级配置的兼容判定结果。
    pub app_compat: ConfigCompat,
    /// 曲库级配置的版本元信息（磁盘上实际记录的）。
    pub library_meta: ConfigMeta,
    /// 曲库级配置的兼容判定结果。
    pub library_compat: ConfigCompat,
}

// ============================================================
// 默认值
// ============================================================

/// app 级默认设置。
pub fn default_app_settings() -> AppSettings {
    AppSettings {
        last_library_dir: None,
        recent_libraries: Vec::new(),
        meta: ConfigMeta::current(),
        netease: NeteaseConfig {
            library_dir: PathBuf::new(), // 未设置（向导或设置页指定后才写入）
        },
        converter: ConverterConfig {
            enabled: true,
            tool_path: PathBuf::new(), // 未安装（安装后写入 <exe目录>/plugin/ 下工具路径）
            command_template: default_command_template(),
        },
        transcode: TranscodeConfig::default(),
        scanner: ScannerConfig::default(),
        import: ImportConfig {
            default_mode: "copy".into(),
            min_size_kb: default_min_size_kb(),
            min_duration_sec: default_min_duration_sec(),
            auto_update_sources_on_start: false,
            fast_scan: true,
            decision_version: current_decision_version(),
        },
        server: ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
        },
        logging: LoggingConfig::default(),
        ui: UiConfig::default(),
        playback: Some(PlaybackConfig::default()),
        network: Some(NetworkConfig::default()),
        window: Some(WindowConfig::default()),
    }
}

/// 曲库级默认设置（路径相对曲库根）。
pub fn default_library_settings(library_dir: &Path) -> LibrarySettings {
    let mt = library_dir.join(".mt");
    LibrarySettings {
        meta: ConfigMeta::current(),
        paths: PathsConfig {
            app_data: mt.clone(),
            download_root: library_dir.to_path_buf(),
            convert_dir: mt.join("convert"),
        },
        library: LibraryConfig {
            file_scheme: "artist_album".into(),
            name: String::new(),
        },
        sources: Vec::new(),
    }
}

/// 默认配置（与 docs/03 §3 对应）。仅用于 guest 态（未指定曲库）承载前端。
pub fn default_config() -> Config {
    let app = default_app_settings();
    let lib = default_library_settings(Path::new("./musiclibrary"));
    Config::merge(&app, &lib)
}

// ============================================================
// 路径解析
// ============================================================

/// app 配置文件路径：exe 所在目录下的 `kqk-app.toml`（不依赖运行时 CWD）。
pub fn app_config_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(APP_CONFIG_FILE)))
        .unwrap_or_else(|| PathBuf::from(APP_CONFIG_FILE))
}

/// 旧版 launcher 文件路径（仅用于迁移）。
fn legacy_launcher_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(LEGACY_LAUNCHER_FILE)))
        .unwrap_or_else(|| PathBuf::from(LEGACY_LAUNCHER_FILE))
}

/// 曲库配置文件路径：`<曲库>/.mt/config.toml`。
pub fn library_config_path(library_dir: &Path) -> PathBuf {
    library_dir.join(".mt").join(LIBRARY_CONFIG_FILE)
}

/// app 自身文件夹（exe 所在目录）。
pub fn app_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 插件目录（app 级，跨曲库共享）：`<exe目录>/plugin/`。
/// 目录本身只由程序创建；插件二进制由用户自行放入，不随程序分发。
pub fn plugin_dir() -> PathBuf {
    app_dir().join("plugin")
}

// ============================================================
// 合并 / 拆分
// ============================================================

impl Config {
    /// 由 app 级 + 曲库级两份配置合并出运行期有效配置。
    pub fn merge(app: &AppSettings, lib: &LibrarySettings) -> Config {
        // 界面偏好统一归一化（列宽占比限定范围且总和为 100），
        // 防止用户手改配置写出越界值导致前端渲染异常。
        let mut ui = app.ui.clone();
        // v0.16.18 双读兼容：新段存在时优先，未写新段的老配置沿用 [ui] 同名键。
        let mut playback = app.playback.clone().unwrap_or_else(|| PlaybackConfig::from_ui(&ui));
        playback.sanitize();
        playback.apply_to_ui(&mut ui);
        let mut network = app.network.clone().unwrap_or_else(|| NetworkConfig::from_ui(&ui));
        network.sanitize();
        network.apply_to_ui(&mut ui);
        let window = app.window.clone().unwrap_or_else(|| WindowConfig::from_ui(&ui));
        window.apply_to_ui(&mut ui);
        ui.sanitize();
        // 归一化后再回写一次，保证 Config.ui 与三组新段在内存里始终一致。
        playback.apply_to_ui(&mut ui);
        network.apply_to_ui(&mut ui);
        window.apply_to_ui(&mut ui);
        let mut import = app.import.clone();
        import.sanitize();
        // v0.17.3：老配置无 convert_dir 键（serde default 为空）时，从曲库根推导
        // `<曲库根>/.mt/convert`；app_data 同理兜底。这样老库加载后中转目录自动归位，
        // 无需物理迁移（用户内测阶段已清空曲库）。
        let mut paths = lib.paths.clone();
        if paths.convert_dir.as_os_str().is_empty() && !paths.download_root.as_os_str().is_empty() {
            paths.convert_dir = paths.app_data.join("convert");
            if paths.convert_dir.as_os_str().is_empty() {
                paths.convert_dir = paths.download_root.join(".mt").join("convert");
            }
        }
        Config {
            last_library_dir: app.last_library_dir.clone(),
            recent_libraries: app.recent_libraries.clone(),
            paths,
            netease: app.netease.clone(),
            converter: app.converter.clone(),
            transcode: app.transcode.clone(),
            scanner: app.scanner.clone(),
            import,
            library: lib.library.clone(),
            server: app.server.clone(),
            logging: app.logging.clone(),
            ui,
            playback,
            network,
            window,
            sources: lib.sources.clone(),
        }
    }

    /// 拆分为可分别持久化的两份（app 级 / 曲库级）。
    ///
    /// 注：`[meta]` 版本信息不由运行期视图承载（写盘时统一盖当前构建版本），
    /// 故此处产出空 `ConfigMeta`，由 `save_app` / `save_library` 填充。
    pub fn split(&self) -> (AppSettings, LibrarySettings) {
        (
            AppSettings {
                last_library_dir: self.last_library_dir.clone(),
                recent_libraries: self.recent_libraries.clone(),
                meta: ConfigMeta::default(),
                netease: self.netease.clone(),
                converter: self.converter.clone(),
                transcode: self.transcode.clone(),
                scanner: self.scanner.clone(),
                import: self.import.clone(),
                server: self.server.clone(),
                logging: self.logging.clone(),
                ui: self.ui.clone(),
                playback: Some(self.playback.clone()),
                network: Some(self.network.clone()),
                window: Some(self.window.clone()),
            },
            LibrarySettings {
                paths: self.paths.clone(),
                library: self.library.clone(),
                sources: self.sources.clone(),
                meta: ConfigMeta::default(),
            },
        )
    }

    /// 日志文件路径：由曲库位置推导（`<曲库>/.mt/app.log`），不持久化绝对路径。
    pub fn log_path(&self) -> PathBuf {
        self.paths.app_data.join("app.log")
    }

    /// 确保运行时目录（app_data / 曲库根 / .mt/convert 转换中转 / plugin）存在。
    /// v0.17.3 起不再创建 download / download/ing / ncm 归档 / pendingNcm（中间态收敛到 convert_dir）。
    pub fn ensure_dirs(&self) -> Result<()> {
        let plugin = plugin_dir();
        for d in [&self.paths.app_data,
                  &self.paths.download_root,
                  &self.paths.convert_dir,
                  &plugin] {
            std::fs::create_dir_all(d)?;
        }
        Ok(())
    }

    /// 保存 **app 级**配置到 app 自身文件夹（含当前曲库路径）。
    ///
    /// 写入时自动盖上当前构建版本的 `[meta]` 段（生成版本 + 最低兼容版本）。
    pub fn save_app(&self, path: &Path) -> Result<()> {
        let (mut app, _) = self.split();
        app.meta = ConfigMeta::current();
        write_toml(path, &app)
    }

    /// 保存 **曲库级**配置到 `<曲库>/.mt/config.toml`。
    ///
    /// 写入时自动盖上当前构建版本的 `[meta]` 段（生成版本 + 最低兼容版本）。
    pub fn save_library(&self, path: &Path) -> Result<()> {
        let (_, mut lib) = self.split();
        lib.meta = ConfigMeta::current();
        write_toml(path, &lib)
    }
}

/// 通用 TOML 写盘（自动建父目录）。
fn write_toml<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = toml::to_string_pretty(value)?;
    atomic_write_text(path, &text)
}

/// 读取既有 TOML 以就地更新：仅「文件不存在」视为空文本（合法首次创建），
/// 其他 IO 错误一律上抛，绝不拿空串覆盖已有文件。
fn read_toml_for_in_place(path: &Path) -> Result<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e.into()),
    }
}

/// 原子写文本：同目录唯一临时文件 → write_all/flush/sync_all → rename 替换；失败清理临时文件。
fn atomic_write_text(path: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let name = format!(
        ".{}.{}.{}.tmp",
        path.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    );
    let tmp = path.with_file_name(name);
    let result = (|| -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.flush()?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(result?)
}

// ============================================================
// 版本兼容判定与「保留式」配置维护
// ============================================================
//
// 设计目标（用户需求 2026-11-04）：
//   ① 既有配置文件**不得**在每次构建/启动时被删除或覆盖——只要新旧版本之间
//      不存在逻辑冲突，就必须**保留现有配置文件及其内容**；
//   ② 配置文件中记录两个版本号：生成时的构建版本 + 可正常运行的最低版本；
//   ③ 版本兼容时**跳过删除与重写**，直接沿用并按需更新版本信息；
//      出现逻辑冲突（结构或字段不兼容）时才允许替换，并**明确说明冲突原因**。
//
// 实现要点：
//   - 兼容性判定见 `assess_compat`；
//   - 版本信息用 `inject_meta` / `update_meta_in_place` **就地更新**，
//     只改 `[meta]` 段，其余内容（注释、未知字段、键序）逐行原样保留；
//   - 冲突时先 `backup_conflict` 备份原文件，再重建，并保留冲突原因供界面/日志展示。

/// 判定配置文件的版本兼容性。
///
/// 规则（docs/03 §3.4）：
/// 1. 文件解析失败 → **冲突**（结构不兼容）；
/// 2. 无 `[meta]` 版本信息 → **旧格式**：内容沿用，仅补写版本信息；
/// 3. `min_compatible_version` 高于当前程序版本 → **冲突**（当前程序过旧，读不懂）；
/// 4. `config_version` 高于当前程序版本 → **冲突**（配置由更高版本生成，结构可能已变）；
/// 5. 其余 → **兼容**：沿用现有内容，仅按需更新版本信息。
pub fn assess_compat(meta: &ConfigMeta, parse_error: Option<&str>) -> ConfigCompat {
    if let Some(e) = parse_error {
        return ConfigCompat::Conflict {
            reason: format!("配置文件解析失败（结构或字段不兼容）：{e}"),
        };
    }
    if meta.is_empty() {
        return ConfigCompat::Legacy;
    }
    let cur = crate::app::APP_VERSION;
    if !meta.min_compatible_version.is_empty()
        && crate::app::version_cmp(&meta.min_compatible_version, cur) == std::cmp::Ordering::Greater
    {
        return ConfigCompat::Conflict {
            reason: format!(
                "配置要求的最低兼容版本 v{} 高于当前程序版本 v{}，当前程序过旧，无法正确解析该配置",
                meta.min_compatible_version, cur
            ),
        };
    }
    if !meta.config_version.is_empty()
        && crate::app::version_cmp(&meta.config_version, cur) == std::cmp::Ordering::Greater
    {
        return ConfigCompat::Conflict {
            reason: format!(
                "配置由更高版本生成（配置 v{}，当前程序 v{}），结构可能已不兼容",
                meta.config_version, cur
            ),
        };
    }
    ConfigCompat::Compatible
}

/// 在 TOML 文本中就地写入/更新 `[meta]` 段的两个版本字段。
///
/// **只改 `[meta]` 段**：其余内容逐行原样保留（含注释、未知字段、键序），
/// 因此可安全地对既有配置「按需更新版本信息」而不破坏用户内容。
/// 若原文没有 `[meta]` 段，则在文件末尾追加一段。
pub fn inject_meta(text: &str, meta: &ConfigMeta) -> String {
    let cv = format!("config_version = \"{}\"", meta.config_version);
    let mv = format!("min_compatible_version = \"{}\"", meta.min_compatible_version);
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 4);
    let mut i = 0usize;
    let mut found = false;
    while i < lines.len() {
        let line = lines[i];
        if line.trim() == "[meta]" {
            found = true;
            out.push(line.to_string());
            i += 1;
            // 复制 [meta] 段内的其余行，同时替换/补齐两个版本键。
            let mut wrote_cv = false;
            let mut wrote_mv = false;
            while i < lines.len() {
                let l = lines[i];
                if l.trim_start().starts_with('[') {
                    break; // 下一个表头 → [meta] 段结束
                }
                let key = l.split('=').next().unwrap_or("").trim();
                if key == "config_version" {
                    out.push(cv.clone());
                    wrote_cv = true;
                } else if key == "min_compatible_version" {
                    out.push(mv.clone());
                    wrote_mv = true;
                } else {
                    out.push(l.to_string());
                }
                i += 1;
            }
            if !wrote_cv {
                out.push(cv.clone());
            }
            if !wrote_mv {
                out.push(mv.clone());
            }
            continue;
        }
        out.push(line.to_string());
        i += 1;
    }
    if !found {
        if !out.is_empty() && !out.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
            out.push(String::new());
        }
        out.push("[meta]".to_string());
        out.push(cv);
        out.push(mv);
    }
    let mut s = out.join("\n");
    if !s.ends_with('\n') {
        s.push('\n');
    }
    s
}

/// 就地更新配置文件中的 `[meta]` 版本信息（**其余内容原样保留**）。
pub fn update_meta_in_place(path: &Path, meta: &ConfigMeta) -> Result<()> {
    let text = std::fs::read_to_string(path)?;
    let new_text = inject_meta(&text, meta);
    if new_text == text {
        return Ok(()); // 无变化 → 不触碰文件（连时间戳都不动）
    }
    atomic_write_text(path, &new_text)?;
    Ok(())
}

/// `[ui]` 段的字段顺序（新增键按此顺序追加，保证输出稳定可读）。
pub const UI_FIELD_ORDER: [&str; 44] = [
    "track_columns",
    "track_columns_saved",
    "width_name",
    "width_artist",
    "width_album",
    "width_quality_tier",
    "width_duration_ms",
    "width_file_size",
    "width_imported_at",
    "width_created_at",
    "theme",
    "accent",
    "skin_type",
    "skin_preset",
    "skin_accent",
    "appearance_saved",
    "auto_playlist_count",
    "sidebar_width",
    "group_width",
    "sidebar_collapsed",
    "group_collapsed",
    "volume",
    "muted",
    "lyrics_opacity",
    "skin_blur",
    // FR-30：联网总闸 / 版本检测（新增键一律追加到段尾，保持既有键序不变）。
    "network_enabled",
    "update_check_enabled",
    "update_source",
    "update_check_interval",
    // 布局皮肤：部分更新语义，追加到段尾（保持 FR-30 四键位置不变）。
    // 此前 layout_skin 漏挂 UI_FIELD_ORDER，导致落盘时被 upsert_ui_section 丢弃、重启即回退 classic；
    // 此处一并补挂，使该偏好真正持久化。
    "layout_skin",
    // 交互增强 b 级：托盘最小化 / 关闭行为（追加到段尾，保持既有键序不变）。
    "close_to_tray",
    "minimize_to_tray",
    // v0.20.8：主题风格（追加到段尾，保持上方既有键序不变；v1.2.8 删除 bg_alpha）。
    "visual_theme",
    // v0.25.0：回收站自动清理开关（追加到段尾，保持既有键序不变）。
    "trash_auto_clean",
    // v1.1.2：左侧栏「分类浏览」分组展开态（追加到段尾，保持既有键序不变）。
    "browse_group_expanded",
    // v1.3.24：歌曲回收站列宽占比（追加到段尾，保持既有键序不变）。
    "trash_width_name", "trash_width_artist", "trash_width_source",
    "trash_width_reason", "trash_width_time", "trash_width_op",
    // v1.7.0：界面语言档位（追加到段尾，保持既有键序不变）。
    "language",
    // v1.7.9：搜索历史 / 最近导出目录（追加到段尾，保持既有键序不变）。
    "search_history", "last_export_dir",
];

/// 已下线但仍可能残留在旧配置文件中的键（按段分组）。
///
/// 兼容：serde 默认忽略未知键，含这些键的老配置照常解析、不判冲突、其它字段不受影响；
/// 清理：启动（`load_startup`）与任意 `upsert_section` 写盘都会按本表剥离这些无效项，
///       用户注释、有效键与真正的自定义未知键原样保留。
const RETIRED_CONFIG_KEYS: &[(&str, &[&str])] = &[(
    "ui",
    &[
        "list_density",   // v1.7.13：精简列表密度设置，固定舒适档
        "bg_alpha",       // v1.2.8 下线
        "layout_library", // v0.21.3 下线
        "layout_playlists",
        "layout_albums",
        "layout_artists",
        "detail_collapsed", // v0.21.3 下线
    ],
)];

fn retired_keys_for(section: &str) -> &'static [&'static str] {
    RETIRED_CONFIG_KEYS
        .iter()
        .find(|(s, _)| *s == section)
        .map(|(_, keys)| *keys)
        .unwrap_or(&[])
}

/// 剥离配置文件里已下线的无效键；保留注释、有效键与自定义未知键，重复调用幂等。
pub fn cleanup_retired_keys(text: &str) -> String {
    let mut out: Vec<String> = Vec::with_capacity(text.lines().count());
    let mut current_section = String::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if let Some(header) = trimmed.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            // 子表（如 [ui.sub]）不属于父段直属键，切换段名避免误删。
            current_section = header.trim().trim_start_matches('[').to_string();
            out.push(line.to_string());
            continue;
        }
        let retired = retired_keys_for(&current_section);
        let key = line.split('=').next().unwrap_or("").trim();
        if !retired.is_empty() && retired.contains(&key) {
            // 多行值（数组 / 内联表）的续行一并剥离，避免残留语法碎片。
            let mut depth = toml_bracket_depth(line);
            while depth > 0 {
                match lines.peek() {
                    Some(nl) if !nl.trim_start().starts_with('[') => {
                        let nl = lines.next().unwrap();
                        depth += toml_bracket_depth(nl);
                    }
                    _ => break,
                }
            }
            continue;
        }
        out.push(line.to_string());
    }
    let mut s = out.join("\n");
    if !s.is_empty() && !s.ends_with('\n') {
        s.push('\n');
    }
    s
}

/// 就地清理配置文件中的已下线无效键；无变化时连文件时间戳都不触碰。
pub fn cleanup_retired_config_file(path: &Path) -> Result<bool> {
    let text = std::fs::read_to_string(path)?;
    let cleaned = cleanup_retired_keys(&text);
    if cleaned == text {
        return Ok(false);
    }
    atomic_write_text(path, &cleaned)?;
    Ok(true)
}

/// 仅读取 `[ui]` 段中的托盘开关（供关闭 / 最小化时实时决策）。
/// 轻量解析，避免触发 `load_startup` 的冲突备份逻辑；键缺失或文件不存在时回退 false。
pub fn read_ui_tray_flags(path: &Path) -> (bool, bool) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return (false, false);
    };
    fn scan_section(text: &str, header: &str) -> Option<(bool, bool)> {
        let mut close = false;
        let mut minimize = false;
        let mut in_section = false;
        let mut seen = false;
        for line in text.lines() {
            let t = line.trim();
            if t == header {
                in_section = true;
                continue;
            }
            if in_section && t.starts_with('[') {
                break;
            }
            if !in_section {
                continue;
            }
            let Some((k, v)) = t.split_once('=') else { continue };
            match k.trim() {
                "close_to_tray" => { close = v.trim() == "true"; seen = true; }
                "minimize_to_tray" => { minimize = v.trim() == "true"; seen = true; }
                _ => {}
            }
        }
        if seen { Some((close, minimize)) } else { None }
    }
    // v0.16.18：新 [window] 段优先；老配置仍留在 [ui] 段时兜底。
    scan_section(&text, "[window]")
        .or_else(|| scan_section(&text, "[ui]"))
        .unwrap_or((false, false))
}

/// 计算一行 TOML 中未闭合的括号深度（忽略字符串字面量与行注释内的括号）。
///
/// 用于识别多行数组 / 内联表的值：深度 > 0 表示该值还没结束，
/// 后续行属于它的续行，不能当作独立的「键 = 值」处理。
fn toml_bracket_depth(line: &str) -> i32 {
    let mut depth = 0i32;
    let mut in_str = false;
    let mut quote = '"';
    let mut escaped = false;
    for ch in line.chars() {
        if in_str {
            if escaped {
                escaped = false;
                continue;
            }
            match ch {
                '\\' => escaped = true,
                c if c == quote => in_str = false,
                _ => {}
            }
            continue;
        }
        match ch {
            '"' | '\'' => {
                in_str = true;
                quote = ch;
            }
            '[' | '{' => depth += 1,
            ']' | '}' => depth -= 1,
            '#' => break, // 行注释之后的都不是值
            _ => {}
        }
    }
    depth
}

/// 通用就地更新：只改指定段内的已知键，注释 / 未知键 / 键序原样保留；缺段则在末尾追加。
pub fn upsert_section(text: &str, section: &str, field_order: &[&str], table: &toml::Table) -> String {
    // v0.19.6：若配置已有 `[<section>.<field>]` 子表（如 `[playback.eq]`），
    // 同名字段就只能用子表表示；再写内联 `eq = {...}` 会让 TOML 出现重复键、
    // 下次启动被判冲突重建。子表存在时跳过内联键，并清掉历史遗留的内联行。
    let nested: std::collections::BTreeSet<String> = text
        .lines()
        .map(|l| l.trim())
        .filter_map(|l| l.strip_prefix('[').and_then(|r| r.strip_suffix(']')))
        .filter_map(|h| h.strip_prefix(&format!("{section}.")))
        .map(|s| s.to_string())
        .collect();
    let mut new_line_for: std::collections::BTreeMap<String, String> = Default::default();
    for f in field_order {
        if nested.contains(*f) {
            continue;
        }
        if let Some(v) = table.get(*f) {
            new_line_for.insert(f.to_string(), format!("{} = {}", f, v.to_string()));
        }
    }
    let header = format!("[{section}]");
    let retired = retired_keys_for(section);
    let mut out: Vec<String> = Vec::new();
    let mut lines = text.lines().peekable();
    let mut found = false;
    let mut written: std::collections::BTreeSet<String> = Default::default();
    while let Some(line) = lines.next() {
        if line.trim() == header {
            found = true;
            out.push(header.clone());
            while let Some(l) = lines.peek() {
                if l.trim_start().starts_with('[') {
                    break;
                }
                let l = lines.next().unwrap();
                let key = l.split('=').next().unwrap_or("").trim().to_string();
                // 已下线键视同跳过：写盘时顺带清理旧配置里的无效项，不回写、不保留。
                let skip = nested.contains(&key) || retired.contains(&key.as_str());
                let known = !skip && !key.is_empty() && new_line_for.contains_key(&key);
                if known {
                    out.push(new_line_for[&key].clone());
                    written.insert(key);
                } else if !skip {
                    out.push(l.to_string());
                }
                let mut depth = toml_bracket_depth(&l);
                while depth > 0 {
                    let nl = match lines.peek() {
                        Some(x) if !x.trim_start().starts_with('[') => lines.next().unwrap(),
                        _ => break,
                    };
                    if !known && !skip {
                        out.push(nl.to_string());
                    }
                    depth += toml_bracket_depth(&nl);
                }
            }
            for f in field_order {
                if !written.contains(*f) {
                    if let Some(line) = new_line_for.get(*f) {
                        out.push(line.clone());
                    }
                }
            }
            continue;
        }
        out.push(line.to_string());
    }
    if !found {
        if !out.is_empty() && !out.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
            out.push(String::new());
        }
        out.push(header);
        for f in field_order {
            if let Some(line) = new_line_for.get(*f) {
                out.push(line.clone());
            }
        }
    }
    let mut s = out.join("\n");
    if !s.ends_with('\n') {
        s.push('\n');
    }
    s
}

fn table_of<T: serde::Serialize>(value: &T) -> toml::Table {
    toml::Value::try_from(value)
        .ok()
        .and_then(|v| v.as_table().cloned())
        .unwrap_or_default()
}

/// 就地更新配置文件中的 `[ui]` 段（显示列 / 列宽比例 / 外观与交互偏好）。
pub fn upsert_ui_section(text: &str, ui: &UiConfig) -> String {
    upsert_section(text, "ui", &UI_FIELD_ORDER, &table_of(ui))
}

/// 把界面偏好写回 app 配置文件（就地更新 `[ui]` 段，并同步 `[meta]` 版本信息）。
pub fn save_ui_in_place(path: &Path, ui: &UiConfig) -> Result<()> {
    let mut normalized = ui.clone();
    normalized.sanitize();
    let text = read_toml_for_in_place(path)?;
    let new_text = inject_meta(&upsert_ui_section(&text, &normalized), &ConfigMeta::current());
    atomic_write_text(path, &new_text)?;
    Ok(())
}

const IMPORT_FIELD_ORDER: [&str; 6] = [
    "default_mode",
    "min_size_kb",
    "min_duration_sec",
    "auto_update_sources_on_start",
    "fast_scan",
    "decision_version",
];

/// 就地更新配置文件中的 `[import]` 段（歌曲筛选设置）。
/// 与 `[ui]` 段同策略：只替换已知键，注释 / 未知键 / 键序原样保留；缺段则在末尾追加。
pub fn upsert_import_section(text: &str, import: &ImportConfig) -> String {
    upsert_section(text, "import", &IMPORT_FIELD_ORDER, &table_of(import))
}

/// v0.18.0 起 `eq` 追加到段尾；v0.18.10 再追加 `auto_play_on_start`，保持既有键位置不变。
const PLAYBACK_FIELD_ORDER: [&str; 6] = ["auto_playlist_count", "volume", "muted", "eq", "auto_play_on_start", "play_mode"];
const NETWORK_FIELD_ORDER: [&str; 4] = [
    "network_enabled",
    "update_check_enabled",
    "update_source",
    "update_check_interval",
];
const WINDOW_FIELD_ORDER: [&str; 2] = ["close_to_tray", "minimize_to_tray"];

pub fn upsert_playback_section(text: &str, pref: &PlaybackConfig) -> String {
    upsert_section(text, "playback", &PLAYBACK_FIELD_ORDER, &table_of(pref))
}

fn write_section_pref(
    path: &Path,
    section: &str,
    order: &[&str],
    table: toml::Table,
) -> Result<()> {
    let text = read_toml_for_in_place(path)?;
    let new_text = inject_meta(&upsert_section(&text, section, order, &table), &ConfigMeta::current());
    atomic_write_text(path, &new_text)?;
    Ok(())
}

pub fn save_playback_in_place(path: &Path, pref: &PlaybackConfig) -> Result<()> {
    let mut normalized = pref.clone();
    normalized.sanitize();
    write_section_pref(path, "playback", &PLAYBACK_FIELD_ORDER, table_of(&normalized))
}

pub fn save_network_in_place(path: &Path, pref: &NetworkConfig) -> Result<()> {
    let mut normalized = pref.clone();
    normalized.sanitize();
    write_section_pref(path, "network", &NETWORK_FIELD_ORDER, table_of(&normalized))
}

pub fn save_window_in_place(path: &Path, pref: &WindowConfig) -> Result<()> {
    write_section_pref(path, "window", &WINDOW_FIELD_ORDER, table_of(pref))
}

/// 把歌曲筛选设置写回 app 配置文件（就地更新 `[import]` 段 + 盖 `[meta]` 版本）。
pub fn save_import_in_place(path: &Path, import: &ImportConfig) -> Result<()> {
    let mut normalized = import.clone();
    normalized.sanitize();
    let text = read_toml_for_in_place(path)?;
    let new_text = inject_meta(&upsert_import_section(&text, &normalized), &ConfigMeta::current());
    atomic_write_text(path, &new_text)?;
    Ok(())
}

/// v1.8.17：曲库级 `[library]` / app 级 `[netease]` 与插件 `[ncm]` / `[transcode]` 段就地更新。
/// 与 `save_ui_in_place` 同策略：只替换已知键，注释 / 未知键 / 键序原样保留；缺段在末尾追加。
/// 替代此前少数 handler 用 `save_app` / `save_library` 整份重写导致手写注释与未知键被抹掉的写法。
const LIBRARY_FIELD_ORDER: [&str; 2] = ["file_scheme", "name"];
const NETEASE_FIELD_ORDER: [&str; 1] = ["library_dir"];
const NCM_FIELD_ORDER: [&str; 3] = ["enabled", "tool_path", "command_template"];
const TRANSCODE_FIELD_ORDER: [&str; 2] = ["enabled", "tool_path"];

pub fn upsert_library_section(text: &str, library: &LibraryConfig) -> String {
    upsert_section(text, "library", &LIBRARY_FIELD_ORDER, &table_of(library))
}

pub fn save_library_in_place(path: &Path, library: &LibraryConfig) -> Result<()> {
    let text = read_toml_for_in_place(path)?;
    let new_text = inject_meta(&upsert_library_section(&text, library), &ConfigMeta::current());
    atomic_write_text(path, &new_text)?;
    Ok(())
}

pub fn upsert_netease_section(text: &str, netease: &NeteaseConfig) -> String {
    upsert_section(text, "netease", &NETEASE_FIELD_ORDER, &table_of(netease))
}

pub fn save_netease_in_place(path: &Path, netease: &NeteaseConfig) -> Result<()> {
    write_section_pref(path, "netease", &NETEASE_FIELD_ORDER, table_of(netease))
}

pub fn upsert_plugin_sections(
    text: &str,
    converter: &ConverterConfig,
    transcode: &TranscodeConfig,
) -> String {
    let t = upsert_section(text, "ncm", &NCM_FIELD_ORDER, &table_of(converter));
    upsert_section(&t, "transcode", &TRANSCODE_FIELD_ORDER, &table_of(transcode))
}

pub fn save_plugin_in_place(
    path: &Path,
    converter: &ConverterConfig,
    transcode: &TranscodeConfig,
) -> Result<()> {
    let text = read_toml_for_in_place(path)?;
    let new_text = inject_meta(
        &upsert_plugin_sections(&text, converter, transcode),
        &ConfigMeta::current(),
    );
    atomic_write_text(path, &new_text)?;
    Ok(())
}

/// 迁移标记段：区分「从未迁移」与「用户已删空来源」，避免旧单值每次启动复活。
const SOURCES_META_HEADER: &str = "[sources_meta]";

/// 配置文件里是否已有来源管理写入痕迹（`[[sources]]` 或迁移标记段）。
fn has_sources_section(text: &str) -> bool {
    text.lines().any(|l| {
        let t = l.trim();
        t == "[[sources]]" || t == SOURCES_META_HEADER
    })
}

/// 是否为顶层的 inline 数组赋值 `sources = [...]`（含空数组 `sources = []`）。
///
/// toml crate 把空 `Vec<SourceEntry>` 序列化为该形态；它与后续写入的 `[[sources]]`
/// 表数组是同一键的两种 TOML 表示，共存即非法。判断依据：无前导空白的行，
/// 以 `sources` 开头紧跟 `=`（排除 `sources_meta` 等），值以 `[` 起，且不在表头内。
fn is_top_level_inline_sources(trimmed_line: &str) -> bool {
    if trimmed_line.starts_with(char::is_whitespace) {
        return false;
    }
    let Some(rest) = trimmed_line.strip_prefix("sources") else {
        return false;
    };
    let Some(value) = rest.trim_start().strip_prefix('=') else {
        return false;
    };
    value.trim_start().starts_with('[')
}

/// 就地更新 app 配置文件中的来源数组。
///
/// 只重写 `[[sources]]` 与 `[sources_meta]` 两段，其余段、注释、未知键与键序原样保留
/// （与 `upsert_ui_section` 同一策略）；**不使用 `save_app()` 整份重写**。
/// 来源数组为空时仍写出迁移标记段，保证「用户已删空」这一状态可持久化。
pub fn upsert_sources_section(text: &str, sources: &[SourceEntry]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed == "[[sources]]" || trimmed == SOURCES_META_HEADER {
            // 丢弃旧段内容，但把段内用户手写的注释行留下来。
            while let Some(next) = lines.peek() {
                if next.trim_start().starts_with('[') {
                    break;
                }
                let l = lines.next().unwrap();
                if l.trim_start().starts_with('#') {
                    out.push(l.to_string());
                }
            }
            continue;
        }
        // 顶层 inline 空数组 `sources = []`（toml 对空 Vec 的序列化形态，或用户手改遗留）。
        // 若与下面追加的 `[[sources]]` 共存，同一键既是内联数组又是表数组 → TOML 解析失败，
        // 下次启动判为冲突并重建为 guest（表现为「又提示设置曲库」）。必须一并剥离。
        // 仅匹配无缩进的顶层键，避免误伤子表内的同名键 / 注释。
        if is_top_level_inline_sources(trimmed) {
            continue;
        }
        out.push(line.to_string());
    }
    // 去掉尾部累积空行，再统一追加一段，避免每次写入都让段落漂移。
    while out.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
        out.pop();
    }
    if !out.is_empty() {
        out.push(String::new());
    }
    out.push("# 曲库来源（由「来源管理」维护；仅本段由程序就地重写）".to_string());
    out.push(SOURCES_META_HEADER.to_string());
    out.push("migrated = true".to_string());
    for s in sources {
        out.push(String::new());
        out.push("[[sources]]".to_string());
        out.push(format!("id = {}", toml::Value::String(s.id.clone())));
        out.push(format!("name = {}", toml::Value::String(s.name.clone())));
        out.push(format!("path = {}", toml::Value::String(s.path.clone())));
        out.push(format!("is_netease = {}", s.protected_source));
        out.push(format!("mode = {}", toml::Value::String(s.mode.clone())));
        out.push(format!("enabled = {}", s.enabled));
        out.push(format!("watch = {}", s.watch));
    }
    let mut result = out.join("\n");
    if !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

/// 写回来源数组（就地更新 + 盖 `[meta]` 版本信息）。运行期配置的同步由调用方负责。
pub fn save_sources_in_place(path: &Path, sources: &[SourceEntry]) -> Result<()> {
    let mut normalized: Vec<SourceEntry> = sources.to_vec();
    for s in &mut normalized {
        normalize_source(s);
    }
    let text = read_toml_for_in_place(path)?;
    let new_text = inject_meta(&upsert_sources_section(&text, &normalized), &ConfigMeta::current());
    atomic_write_text(path, &new_text)?;
    Ok(())
}

/// v0.19.7：把一次切库涉及的**旧库 + 新库**记入最近曲库（去重、最新在前）。
/// v1.4.4：上限 2→4——当前库 + 最近 3 条历史，弹窗与设置页同口径展示，更久以前的自动移除。
fn record_recent_library(
    mut list: Vec<LibraryHistoryEntry>,
    dir: &Path,
    name: &str,
) -> Vec<LibraryHistoryEntry> {
    if dir.as_os_str().is_empty() {
        return list;
    }
    let key = dir.to_string_lossy().into_owned();
    list.retain(|e| e.path.to_string_lossy() != key);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    list.insert(
        0,
        LibraryHistoryEntry {
            path: dir.to_path_buf(),
            name: name.to_string(),
            last_used: now,
        },
    );
    list.truncate(4);
    list
}

/// 曲库名称为空时的统一回退：取曲库目录末段，再兜底「我的曲库」。
/// v1.2.16：启动加载 / init_library / 历史条目展示名共用此口径。
pub fn fallback_library_name(library_dir: &Path) -> String {
    library_dir
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "我的曲库".to_string())
}

/// 配置字段回填作用域：app 级 / 曲库级，各自按自己的 `[meta]` 判定版本。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackfillScope {
    App,
    Library,
}

/// 按 `config_version` 递增的保留式字段回填条目。
/// `since` = 该回填规则自本版本起生效；磁盘版本低于它（或无版本信息）时才检查。
/// 表整体引入时所有规则统一用引入版本作 since，保证已盖章但尚未启动过的旧配置也能回填。
/// 只补「键缺失 / 字符串为空」的字段，非空值一律保留；写入复用 `upsert_section`，
/// 注释 / 未知键 / 键序原样不动。新增字段时只在表尾追加一条，不改既有条目。
struct BackfillRule {
    since: &'static str,
    scope: BackfillScope,
    section: &'static str,
    field: &'static str,
    default: fn(&Path) -> toml::Value,
}

fn toml_str(s: &str) -> toml::Value {
    toml::Value::String(s.to_string())
}

fn toml_path(p: &Path) -> toml::Value {
    toml_str(&p.to_string_lossy().to_string())
}

/// 配置字段回填表（按版本递增，app / 曲库共用一张表，靠 scope 分流）。
const CONFIG_BACKFILL_RULES: &[BackfillRule] = &[
    // 基础运行字段：旧配置缺失时按运行目录补（不覆盖用户已有值）。
    BackfillRule { since: "1.2.17", scope: BackfillScope::App, section: "server", field: "host", default: |_| toml_str("127.0.0.1") },
    BackfillRule { since: "1.2.17", scope: BackfillScope::App, section: "server", field: "port", default: |_| toml::Value::Integer(0) },
    BackfillRule { since: "1.2.17", scope: BackfillScope::App, section: "logging", field: "level", default: |_| toml_str("info") },
    BackfillRule { since: "1.2.17", scope: BackfillScope::Library, section: "library", field: "file_scheme", default: |_| toml_str("artist_album") },
    BackfillRule { since: "1.2.17", scope: BackfillScope::Library, section: "paths", field: "download_root", default: |dir| toml_path(dir) },
    BackfillRule { since: "1.2.17", scope: BackfillScope::Library, section: "paths", field: "app_data", default: |dir| toml_path(&dir.join(".mt")) },
    BackfillRule { since: "1.2.17", scope: BackfillScope::Library, section: "paths", field: "convert_dir", default: |dir| toml_path(&dir.join(".mt").join("convert")) },
    // v1.2.17：本表引入时一并回填旧库空名（含 v1.2.16 已盖章但尚未启动回填的配置）。
    BackfillRule { since: "1.2.17", scope: BackfillScope::Library, section: "library", field: "name", default: |dir| toml_str(&fallback_library_name(dir)) },
];

/// 磁盘版本低于字段引入版本（或无版本信息）时才检查该条回填规则。
fn backfill_needed(meta: &ConfigMeta, since: &str) -> bool {
    meta.config_version.is_empty()
        || crate::app::version_cmp(&meta.config_version, since) == std::cmp::Ordering::Less
}

fn backfill_value_missing(value: Option<&toml::Value>) -> bool {
    match value {
        None => true,
        Some(toml::Value::String(s)) => s.trim().is_empty(),
        Some(_) => false, // 数字 / 布尔 / 数组等只要存在就算用户已设置，不覆盖
    }
}

/// 按回填表就地补齐配置中缺失 / 空值的字段，返回是否实际写入。
/// 解析失败（冲突）不回填，交给调用方按既有冲突策略备份重建。
pub fn backfill_config_file(
    path: &Path,
    scope: BackfillScope,
    meta: &ConfigMeta,
    ctx_dir: &Path,
) -> Result<bool> {
    let text = std::fs::read_to_string(path)?;
    let parsed: toml::Value = match toml::from_str(&text) {
        Ok(v) => v,
        Err(_) => return Ok(false),
    };
    let mut out = text.clone();
    for rule in CONFIG_BACKFILL_RULES
        .iter()
        .filter(|r| r.scope == scope && backfill_needed(meta, r.since))
    {
        let current = parsed.get(rule.section).and_then(|s| s.get(rule.field));
        if !backfill_value_missing(current) {
            continue;
        }
        let mut table = toml::Table::new();
        table.insert(rule.field.to_string(), (rule.default)(ctx_dir));
        out = upsert_section(&out, rule.section, &[rule.field], &table);
    }
    if out == text {
        return Ok(false); // 无变化 → 不触碰文件（连时间戳都不动）
    }
    atomic_write_text(path, &out)?;
    Ok(true)
}

/// 历史条目的展示名：优先曲库配置里的名称，其次目录名。
pub fn library_display_name(dir: &Path) -> String {
    if dir.as_os_str().is_empty() {
        return String::new();
    }
    let p = library_config_path(dir);
    if p.is_file() {
        let (lib, _, _) = load_library_settings_with_compat(&p, dir);
        if !lib.library.name.trim().is_empty() {
            return lib.library.name;
        }
    }
    fallback_library_name(dir)
}

/// 就地替换 app 配置中的 `[[recent_libraries]]` 段；其余段 / 注释 / 未知键原样保留。
/// 空清单时不写任何数组项，但保留段落注释，便于维护者识别该段由程序接管。
pub fn upsert_recent_libraries_section(text: &str, entries: &[LibraryHistoryEntry]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed == "[[recent_libraries]]" {
            while let Some(next) = lines.peek() {
                if next.trim_start().starts_with('[') {
                    break;
                }
                lines.next();
            }
            continue;
        }
        // 顶层空数组（serde 对空 Vec 的序列化形态）必须一并剥离，否则与表数组共存会解析失败。
        if trimmed.starts_with("recent_libraries =") {
            continue;
        }
        out.push(line.to_string());
    }
    while out.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
        out.pop();
    }
    if !out.is_empty() {
        out.push(String::new());
    }
    out.push("# 最近曲库（由「更改曲库」维护；仅本段由程序就地重写）".to_string());
    for e in entries {
        out.push("[[recent_libraries]]".to_string());
        out.push(format!(
            "path = {}",
            toml::Value::String(e.path.to_string_lossy().into_owned())
        ));
        out.push(format!("name = {}", toml::Value::String(e.name.clone())));
        out.push(format!("last_used = {}", e.last_used));
        out.push(String::new());
    }
    let mut result = out.join("\n");
    if !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

/// 从最近曲库移除一条。**只改 app 配置，绝不删除 / 移动曲库文件夹。**
pub fn remove_recent_library(app_path: &Path, path: &Path) -> Result<Vec<LibraryHistoryEntry>> {
    let text = read_toml_for_in_place(app_path)?;
    let (mut app, _, _) = load_app_settings_with_compat(app_path);
    let key = path.to_string_lossy();
    app.recent_libraries.retain(|e| e.path.to_string_lossy() != key);
    let new_text = upsert_recent_libraries_section(&text, &app.recent_libraries);
    if let Some(parent) = app_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    atomic_write_text(app_path, &new_text)?;
    Ok(app.recent_libraries)
}

/// 一次性迁移：旧 app 级 `[[sources]]` → 当前曲库级 `<库>/.mt/config.toml`。
///
/// v0.19.6 起曲源随库走。旧版本把清单写在 `kqk-app.toml`；升级后首次启动把
/// **当前库的那份**搬进曲库配置，并从 app 配置就地清掉该段（留下 `[sources_meta]`
/// 标记防重跑）。其它曲库的 config.toml 本来就没有这段，切过去自然是空清单。
#[derive(Deserialize)]
struct LegacyAppSources {
    #[serde(default)]
    sources: Vec<SourceEntry>,
}

pub fn migrate_app_sources_to_library(
    app_path: &Path,
    lib: &mut LibrarySettings,
    lib_path: &Path,
) {
    if !lib.sources.is_empty() || !app_path.is_file() {
        return;
    }
    let app_text = match read_toml_for_in_place(app_path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("[config] 读取 app 配置失败，跳过曲源迁移：{e}");
            return;
        }
    };
    let legacy: LegacyAppSources = match toml::from_str(&app_text) {
        Ok(v) => v,
        Err(_) => return,
    };
    if legacy.sources.is_empty() {
        return;
    }
    lib.sources = legacy.sources;
    if let Err(e) = save_sources_in_place(lib_path, &lib.sources) {
        eprintln!("[config] 迁移曲源到曲库配置失败：{e}");
        return;
    }
    // 清掉 app 级旧段；upsert 会保留 `[sources_meta]` 标记，避免下次再迁移。
    let cleared = upsert_sources_section(&app_text, &[]);
    if let Err(e) = atomic_write_text(app_path, &cleared) {
        eprintln!("[config] 清理 app 级旧曲源段失败：{e}");
    }
}

/// 旧版单值 `[netease].library_dir` → 来源数组的一次性兼容迁移（内存 + 就地写盘一次）。
///
/// 仅在「当前库来源数组为空、曲库配置尚无来源段痕迹、旧单值非空」时执行；旧字段本身保留，
/// 供旧 `/api/import-netease` 与 `mt-cli import-netease` 继续兜底。写盘一次是为了让
/// 「用户已删空来源」持久化，避免重启后旧来源复活。
pub fn migrate_legacy_netease_source(app: &AppSettings, lib: &mut LibrarySettings, lib_path: &Path) {
    if !lib.sources.is_empty() || app.netease.library_dir.as_os_str().is_empty() {
        return;
    }
    let raw = match read_toml_for_in_place(lib_path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("[config] 读取曲库配置失败，跳过来源迁移：{e}");
            return;
        }
    };
    if has_sources_section(&raw) {
        return;
    }
    lib.sources.push(SourceEntry {
        id: LEGACY_NETEASE_SOURCE_ID.to_string(),
        name: "本地网易云音乐曲库".to_string(),
        path: app.netease.library_dir.to_string_lossy().to_string(),
        protected_source: true,
        mode: "copy".to_string(),
        enabled: true,
        watch: false,
    });
    if let Err(e) = save_sources_in_place(lib_path, &lib.sources) {
        eprintln!("[config] 迁移本地网易云曲库来源失败：{e}");
    }
}

/// 冲突时备份原配置文件，返回备份路径（保留用户内容，便于事后追溯）。
///
/// 备份名：`<原文件名>.conflict-<当前版本>.bak`，同版本重复冲突不覆盖上一份。
pub fn backup_conflict(path: &Path) -> Option<PathBuf> {
    let stem = path.file_name()?.to_string_lossy().to_string();
    let bak = path.with_file_name(format!(
        "{stem}.conflict-{}.bak",
        crate::app::APP_VERSION
    ));
    std::fs::copy(path, &bak).ok().map(|_| bak)
}

// ============================================================
// 加载
// ============================================================

/// 从任意 TOML 文本中**抢救**语义稳定的标量字段（路径类），用于配置冲突时的重建。
///
/// 抢救这些字段的理由：它们是跨版本稳定的路径字符串，即使配置结构发生变化，
/// 其含义也不会变。抢救后用户无需重新指定曲库 / NCM 工具 / 导入源，
/// 避免「每次构建都要重新指定」的困扰。语义可能变化的复杂结构则不抢救。
fn salvage_app_settings(text: &str) -> AppSettings {
    let mut app = default_app_settings();
    match text.parse::<toml::Value>() {
        Ok(v) => {
            if let Some(p) = v.get("last_library_dir").and_then(|x| x.as_str()) {
                if !p.is_empty() {
                    app.last_library_dir = Some(PathBuf::from(p));
                }
            }
            if let Some(p) = v
                .get("netease")
                .and_then(|n| n.get("library_dir"))
                .and_then(|x| x.as_str())
            {
                if !p.is_empty() {
                    app.netease.library_dir = PathBuf::from(p);
                }
            }
            if let Some(p) = v
                .get("ncm")
                .and_then(|n| n.get("tool_path"))
                .and_then(|x| x.as_str())
            {
                if !p.is_empty() {
                    app.converter.tool_path = PathBuf::from(p);
                }
            }
        }
        Err(_) => {
            // 整份 TOML 解析失败（如 `sources = []` 与 `[[sources]]` 重复键）时，
            // toml::Value 同样救不回任何字段。逐行文本兜底抢救路径类标量，
            // 避免退化成全默认配置 → 被当成新用户、又进入曲库向导。
            if let Some(p) = salvage_text_scalar(text, None, "last_library_dir") {
                if !p.is_empty() {
                    app.last_library_dir = Some(PathBuf::from(p));
                }
            }
            if let Some(p) = salvage_text_scalar(text, Some("netease"), "library_dir") {
                if !p.is_empty() {
                    app.netease.library_dir = PathBuf::from(p);
                }
            }
            if let Some(p) = salvage_text_scalar(text, Some("ncm"), "tool_path") {
                if !p.is_empty() {
                    app.converter.tool_path = PathBuf::from(p);
                }
            }
        }
    }
    app
}

/// 从 TOML 文本中按 `[section]` + key 逐行提取字符串标量，作为整份解析失败时的兜底。
/// `section=None` 表示顶层（第一个表头之前）。只认无缩进的直属键；取 `=` 右侧值，
/// 支持单引号 / 双引号字面量与行内注释。
fn salvage_text_scalar(text: &str, section: Option<&str>, key: &str) -> Option<String> {
    let wanted = section.unwrap_or("");
    let mut current = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if t.starts_with('[') && t.ends_with(']') && !t.starts_with("[[") {
            current = t[1..t.len() - 1].trim().to_string();
            continue;
        }
        if current != wanted || t.starts_with(char::is_whitespace) {
            continue;
        }
        let Some((k, v)) = t.split_once('=') else {
            continue;
        };
        if k.trim() != key {
            continue;
        }
        let raw = v.trim();
        let value = if raw.starts_with('\'') || raw.starts_with('"') {
            let quote = raw.as_bytes()[0] as char;
            raw[1..]
                .find(quote)
                .map(|i| &raw[1..1 + i])
                .unwrap_or(raw)
        } else {
            raw.split('#').next().unwrap_or(raw).trim()
        };
        return Some(value.to_string());
    }
    None
}

/// 读取 app 级配置 + 兼容判定。返回 `(配置, 判定, 文件是否原本存在)`。
///
/// - 文件不存在 → 默认配置 + `Compatible`（首次生成，由调用方写盘）；
/// - 解析失败 / 版本冲突 → 默认配置 + `Conflict{reason}`（调用方备份后重建）；
/// - 解析成功 → **原样沿用** + `Compatible` / `Legacy`。
fn load_app_settings_with_compat(path: &Path) -> (AppSettings, ConfigCompat, bool) {
    if !path.exists() {
        return (default_app_settings(), ConfigCompat::Compatible, false);
    }
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            return (
                default_app_settings(),
                ConfigCompat::Conflict { reason: format!("读取配置文件失败：{e}") },
                true,
            )
        }
    };
    match toml::from_str::<AppSettings>(&text) {
        Ok(s) => {
            let compat = assess_compat(&s.meta, None);
            if compat.is_conflict() {
                // 冲突：仍抢救路径类稳定字段，避免用户重新指定曲库。
                (salvage_app_settings(&text), compat, true)
            } else {
                (s, compat, true)
            }
        }
        Err(e) => (
            salvage_app_settings(&text),
            ConfigCompat::Conflict {
                reason: format!("配置文件解析失败（结构或字段不兼容）：{e}"),
            },
            true,
        ),
    }
}

/// 读取曲库级配置 + 兼容判定。返回 `(配置, 判定, 文件是否原本存在)`。
fn load_library_settings_with_compat(
    path: &Path,
    library_dir: &Path,
) -> (LibrarySettings, ConfigCompat, bool) {
    if !path.exists() {
        return (
            default_library_settings(library_dir),
            ConfigCompat::Compatible,
            false,
        );
    }
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            return (
                default_library_settings(library_dir),
                ConfigCompat::Conflict { reason: format!("读取配置文件失败：{e}") },
                true,
            )
        }
    };
    match toml::from_str::<LibrarySettings>(&text) {
        Ok(s) => {
            let compat = assess_compat(&s.meta, None);
            if compat.is_conflict() {
                (default_library_settings(library_dir), compat, true)
            } else {
                (s, compat, true)
            }
        }
        Err(e) => {
            // 解析失败：尽量抢救 `[library]` 段（曲库名称 / 结构方案是用户可见的设置），
            // 其余（paths）按曲库目录重新推导。
            let mut lib = default_library_settings(library_dir);
            if let Ok(v) = text.parse::<toml::Value>() {
                if let Some(l) = v.get("library") {
                    if let Ok(parsed) = l.clone().try_into::<LibraryConfig>() {
                        lib.library = parsed;
                    }
                }
            }
            (
                lib,
                ConfigCompat::Conflict {
                    reason: format!("配置文件解析失败（结构或字段不兼容）：{e}"),
                },
                true,
            )
        }
    }
}

/// 读取曲库级配置（文件不存在 → 写入默认配置后返回）。
pub fn load_library_settings(path: &Path) -> Result<LibrarySettings> {
    if path.exists() {
        let text = std::fs::read_to_string(path)?;
        // 旧版曲库配置含 app 级段落（netease/ncm/…），此处按未知字段忽略。
        Ok(toml::from_str(&text).unwrap_or_else(|_| {
            default_library_settings(path.parent().and_then(|p| p.parent()).unwrap_or(Path::new(".")))
        }))
    } else {
        let lib = default_library_settings(path.parent().and_then(|p| p.parent()).unwrap_or(Path::new(".")));
        write_toml(path, &lib)?;
        Ok(lib)
    }
}

/// 读取旧版 launcher 中的曲库路径（仅迁移用）。
fn load_legacy_last_library() -> Option<PathBuf> {
    let text = std::fs::read_to_string(legacy_launcher_path()).ok()?;
    let val: std::collections::HashMap<String, String> = toml::from_str(&text).ok()?;
    let dir = val.get("last_library_dir")?;
    let pb = PathBuf::from(dir);
    if pb.is_dir() {
        Some(pb)
    } else {
        None
    }
}

/// 旧版曲库配置（app 级与曲库级混在一份文件里）——迁移来源。
#[derive(Debug, Clone, Deserialize)]
struct LegacyFullConfig {
    #[serde(default)]
    netease: Option<NeteaseConfig>,
    #[serde(default)]
    #[serde(rename = "ncm")]
    converter: Option<ConverterConfig>,
    #[serde(default)]
    scanner: Option<ScannerConfig>,
    #[serde(default)]
    import: Option<ImportConfig>,
    #[serde(default)]
    server: Option<ServerConfig>,
    #[serde(default)]
    logging: Option<LoggingConfig>,
    #[serde(default)]
    ui: Option<UiConfig>,
}

/// 读取旧版曲库配置中的 app 级段落（迁移用）。
fn read_legacy_app_sections(library_dir: &Path) -> Option<LegacyFullConfig> {
    let p = library_config_path(library_dir);
    let text = std::fs::read_to_string(p).ok()?;
    toml::from_str(&text).ok()
}

/// 在 TOML 文本中就地写入/更新某个**顶层键**（键必须位于首个表头之前）。
///
/// 用于在不重写整份文件的前提下补写个别字段（如迁移来的 `last_library_dir`），
/// 保留其余内容（含注释与未知字段）原样。
pub fn upsert_top_level(text: &str, key: &str, value_literal: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 1);
    let mut replaced = false;
    let mut inserted = false;
    for line in lines.iter() {
        let t = line.trim();
        // 遇到首个表头 → 顶层键区结束；若目标键还没写，就插在表头之前。
        if t.starts_with('[') && !inserted && !replaced {
            out.push(format!("{key} = {value_literal}"));
            inserted = true;
        }
        if !replaced && !t.starts_with('[') {
            let k = t.split('=').next().unwrap_or("").trim();
            if k == key {
                out.push(format!("{key} = {value_literal}"));
                replaced = true;
                continue;
            }
        }
        out.push(line.to_string());
    }
    if !replaced && !inserted {
        // 全文无表头 → 追加到末尾；否则已在表头前插入。
        out.push(format!("{key} = {value_literal}"));
    }
    let mut s = out.join("\n");
    if !s.ends_with('\n') {
        s.push('\n');
    }
    s
}

/// 启动加载：读 app 配置 + 当前曲库配置，合并为运行期配置。
///
/// **配置保留策略（2026-11-04）**：
/// - 版本兼容（`Compatible`）→ **沿用现有配置文件及其内容**，仅当 `[meta]` 版本信息
///   需要更新时才**就地**改写该段，其余内容（注释/未知字段/键序）逐字保留；
/// - 旧格式无版本信息（`Legacy`）→ 同样沿用内容，仅补写 `[meta]` 段；
/// - 逻辑冲突（`Conflict`）→ 才允许替换：先把原文件备份为
///   `*.conflict-<版本>.bak`，再重建配置，并保留冲突原因供界面与日志展示。
///
/// 迁移策略（仅首次生成 app 配置时生效）：
/// 1. 旧 `musicmt-launcher.toml` 的 `last_library_dir` → app 配置的 `last_library_dir`；
/// 2. 旧曲库 `config.toml` 里混放的 app 级段落（NCM 工具、导入源、界面偏好等）→ app 配置。
pub fn load_startup() -> Result<LoadedConfig> {
    let app_path = app_config_path();
    let (mut app, app_compat, app_existed) = load_app_settings_with_compat(&app_path);

    // 迁移 1：旧 launcher → app 配置的当前曲库路径（已有值则不覆盖）。
    let had_last = app.last_library_dir.is_some();
    if !had_last {
        app.last_library_dir = load_legacy_last_library();
    }
    // 迁移 2：旧曲库配置里混放的 app 级段落 → app 配置（仅当 app 配置是首次生成的）。
    if !app_existed {
        if let Some(dir) = app.last_library_dir.clone() {
            if let Some(legacy) = read_legacy_app_sections(&dir) {
                if let Some(v) = legacy.netease {
                    app.netease = v;
                }
                if let Some(v) = legacy.converter {
                    app.converter = v;
                }
                if let Some(v) = legacy.scanner {
                    app.scanner = v;
                }
                if let Some(v) = legacy.import {
                    app.import = v;
                }
                if let Some(v) = legacy.server {
                    app.server = v;
                }
                if let Some(v) = legacy.logging {
                    app.logging = v;
                }
                if let Some(v) = legacy.ui {
                    app.ui = v;
                }
            }
        }
    }

    // ---- app 配置的版本信息落盘（保留式）----
    let cur_meta = ConfigMeta::current();
    let app_meta_on_disk = app.meta.clone();
    // v1.2.16：按 config_version 回填缺失 / 空值字段（只补该补的，不覆盖用户值）。
    if app_existed && !app_compat.is_conflict() {
        match backfill_config_file(&app_path, BackfillScope::App, &app_meta_on_disk, &app_dir()) {
            Ok(true) => {
                // 回填只写缺失字段，内存里的迁移值（曲库路径等）保持不动，只同步表覆盖的段。
                if let Ok(text) = std::fs::read_to_string(&app_path) {
                    if let Ok(fresh) = toml::from_str::<AppSettings>(&text) {
                        app.server = fresh.server;
                        app.logging = fresh.logging;
                    }
                }
            }
            Ok(false) => {}
            Err(e) => eprintln!("[config] app 配置字段回填失败：{e}"),
        }
    }
    if !app_existed {
        // 首次生成：整份写出（含当前版本信息）。
        app.meta = cur_meta.clone();
        write_toml(&app_path, &app)?;
    } else {
        match &app_compat {
            ConfigCompat::Conflict { reason } => {
                // 逻辑冲突：备份原文件后重建，用户内容保留在 .bak 中。
                let bak = backup_conflict(&app_path);
                let kept = if app.last_library_dir.is_some() {
                    "（当前曲库路径等稳定字段已保留）"
                } else {
                    ""
                };
                eprintln!(
                    "[config] app 配置存在逻辑冲突，已备份并重建。原因：{reason}{kept}{}",
                    bak.map(|b| format!("（备份：{}）", b.display())).unwrap_or_default()
                );
                app.meta = cur_meta.clone();
                write_toml(&app_path, &app)?;
            }
            ConfigCompat::Legacy => {
                // 旧格式：内容沿用，仅补写版本信息。
                app.meta = cur_meta.clone();
                if let Err(e) = update_meta_in_place(&app_path, &app.meta) {
                    eprintln!("[config] 写入 app 配置版本信息失败：{e}");
                }
            }
            ConfigCompat::Compatible => {
                // 兼容：版本信息已是最新 → 完全不触碰文件（保留用户内容）。
                if app_meta_on_disk != cur_meta {
                    app.meta = cur_meta.clone();
                    if let Err(e) = update_meta_in_place(&app_path, &app.meta) {
                        eprintln!("[config] 更新 app 配置版本信息失败：{e}");
                    }
                }
            }
        }
    }
    // 迁移 1 补齐的曲库路径：就地写入顶层键，不重写整份文件。
    if app_existed && !had_last {
        if let Some(dir) = app.last_library_dir.clone() {
            let text = read_toml_for_in_place(&app_path)?;
            let lit = toml::Value::String(dir.to_string_lossy().to_string()).to_string();
            let new_text = upsert_top_level(&text, "last_library_dir", &lit);
            if let Err(e) = atomic_write_text(&app_path, &new_text) {
                eprintln!("[config] 写入当前曲库路径失败：{e}");
            }
        }
    }

    // v1.7.13：启动自动清理旧配置里已下线的无效键（如 list_density / bg_alpha / 旧 layout_*）。
    // 兼容阶段 serde 已忽略未知键；这里只做就地剥离，注释与有效键原样保留、无残留则不触碰文件。
    if app_existed {
        match cleanup_retired_config_file(&app_path) {
            Ok(true) => eprintln!("[config] 已清理 app 配置中的失效项"),
            Ok(false) => {}
            Err(e) => eprintln!("[config] 清理 app 配置失效项失败：{e}"),
        }
    }

    // 当前曲库：路径存在且已初始化 .mt/config.toml 才算已配置。
    let current = app
        .last_library_dir
        .clone()
        .filter(|d| d.is_dir() && library_config_path(d).exists());

    match current {
        Some(dir) => {
            let lib_path = library_config_path(&dir);
            let (mut lib, library_compat, lib_existed) =
                load_library_settings_with_compat(&lib_path, &dir);
            // v0.19.6：曲源随库走。先把旧 app 级 [[sources]] 搬到当前库，
            // 再把旧单值 [netease].library_dir 兜底迁移到**曲库配置**（不是 app 配置）。
            migrate_app_sources_to_library(&app_path, &mut lib, &lib_path);
            migrate_legacy_netease_source(&app, &mut lib, &lib_path);
            // v1.2.16：按同一张回填表补齐曲库配置（含旧库缺 [library].name 的目录名回退）。
            let lib_meta_on_disk = lib.meta.clone();
            if lib_existed && !library_compat.is_conflict() {
                match backfill_config_file(&lib_path, BackfillScope::Library, &lib_meta_on_disk, &dir) {
                    Ok(true) => {
                        if let Ok(text) = std::fs::read_to_string(&lib_path) {
                            if let Ok(fresh) = toml::from_str::<LibrarySettings>(&text) {
                                lib.library = fresh.library;
                                lib.paths = fresh.paths;
                            }
                        }
                    }
                    Ok(false) => {}
                    Err(e) => eprintln!("[config] 曲库配置字段回填失败：{e}"),
                }
            }
            let mut cfg = Config::merge(&app, &lib);
            cfg.last_library_dir = Some(dir.clone());

            // ---- 曲库配置的版本信息落盘（保留式，与 app 配置同一策略）----
            if !lib_existed {
                cfg.save_library(&lib_path)?;
            } else {
                match &library_compat {
                    ConfigCompat::Conflict { reason } => {
                        let bak = backup_conflict(&lib_path);
                        eprintln!(
                            "[config] 曲库配置存在逻辑冲突，已备份并重建。原因：{reason}{}",
                            bak.map(|b| format!("（备份：{}）", b.display())).unwrap_or_default()
                        );
                        cfg.save_library(&lib_path)?;
                    }
                    ConfigCompat::Legacy => {
                        let mut m = lib_meta_on_disk.clone();
                        m.config_version = cur_meta.config_version.clone();
                        m.min_compatible_version = cur_meta.min_compatible_version.clone();
                        if let Err(e) = update_meta_in_place(&lib_path, &m) {
                            eprintln!("[config] 写入曲库配置版本信息失败：{e}");
                        }
                    }
                    ConfigCompat::Compatible => {
                        // 版本信息已是最新 → 不触碰文件，保留用户内容与注释。
                        if lib_meta_on_disk != cur_meta {
                            if let Err(e) = update_meta_in_place(&lib_path, &cur_meta) {
                                eprintln!("[config] 更新曲库配置版本信息失败：{e}");
                            }
                        }
                    }
                }
            }
            // 曲库 meta 已就地升级到当前版本，运行态展示同步为新值。
            lib.meta = cur_meta.clone();

            Ok(LoadedConfig {
                cfg,
                app_path,
                library_path: lib_path,
                library_configured: true,
                // 返回的 meta 是本次启动写盘后的版本（兼容判定仍按写盘前旧值），
                // 避免设置页刚自动升级完仍显示上一版号。
                app_meta: app.meta.clone(),
                app_compat,
                library_meta: lib.meta.clone(),
                library_compat,
            })
        }
        None => {
            // Guest 态：未指定曲库，仅承载前端与 status。用 app 目录下的占位路径（不污染发布目录）。
            let guest = app_dir().join(".guest");
            let lib = LibrarySettings {
                paths: PathsConfig {
                    app_data: guest.clone(),
                    download_root: guest.clone(),
                    convert_dir: guest.join("convert"),
                },
                library: LibraryConfig {
                    file_scheme: "artist_album".into(),
                    name: String::new(),
                },
                sources: Vec::new(),
                meta: cur_meta.clone(),
            };
            let mut cfg = Config::merge(&app, &lib);
            cfg.last_library_dir = None;
            Ok(LoadedConfig {
                cfg,
                app_path,
                library_path: guest.join(".mt").join(LIBRARY_CONFIG_FILE),
                library_configured: false,
                app_meta: app.meta.clone(),
                app_compat,
                library_meta: cur_meta.clone(),
                library_compat: ConfigCompat::Compatible,
            })
        }
    }
}

/// 初始化（或加载已有）曲库：建 .mt、config.toml、library.db、README、download 体系。
/// 同时把该曲库记为「当前曲库」（写入 app 配置的 last_library_dir）。
/// 返回合并后的运行期配置（CLI / GUI 共用，docs/05 §4a/§5）。`name` 为空时回退到曲库目录名。
pub fn init_library(library_dir: &Path, scheme: &str, name: &str) -> Result<Config> {
    let mt = library_dir.join(".mt");
    std::fs::create_dir_all(&mt)?;
    let _ = set_hidden(&mt);

    // 曲库级设置：已有库**原样保留**（曲源、名称、结构方案都跟着库走）；新建库才用默认 + 参数。
    let lib_path = library_config_path(library_dir);
    let mut lib = if lib_path.is_file() {
        let (existing, compat, _) = load_library_settings_with_compat(&lib_path, library_dir);
        if compat.is_conflict() {
            let _ = backup_conflict(&lib_path);
            default_library_settings(library_dir)
        } else {
            existing
        }
    } else {
        let mut fresh = default_library_settings(library_dir);
        if LibraryConfig::is_valid_scheme(scheme) {
            fresh.library.file_scheme = scheme.to_string();
        }
        let trimmed = name.trim();
        fresh.library.name = if trimmed.is_empty() {
            fallback_library_name(library_dir)
        } else {
            trimmed.chars().take(120).collect()
        };
        fresh
    };
    // v1.2.16：空名一律回退目录名（含已有旧库），非空自定义名原样保留。
    if lib.library.name.trim().is_empty() {
        lib.library.name = fallback_library_name(library_dir);
    }
    // NCM 开关 = tool_ready()：plugin/ 下检测到工具则用其路径；否则置空（未安装，.ncm 跳过留源目录）。
    let detected = detect_converter_tool().unwrap_or_else(PathBuf::new);

    // 合并：app 级沿用当前 app 配置（保留 NCM 工具 / 界面偏好等），曲级沿用目标库配置（含曲源）。
    // 用兼容感知加载：坏配置不再静默清空，而是先备份原文件再重建。
    let app_path = app_config_path();
    let (mut app, app_compat, _) = load_app_settings_with_compat(&app_path);
    if app_compat.is_conflict() {
        let bak = backup_conflict(&app_path);
        eprintln!(
            "[config] app 配置存在逻辑冲突，已备份并重建。原因：{}{}",
            app_compat.reason(),
            bak.map(|b| format!("（备份：{}）", b.display())).unwrap_or_default()
        );
    }
    if !detected.as_os_str().is_empty() && !app.converter.tool_ready() {
        app.converter.tool_path = detected;
    }
    // v0.19.7：切库时把旧库与目标库都记入最近曲库（旧库在前，目标库置顶）。
    // 历史只是 app 级入口记录；曲库文件夹与曲库级配置均不改动。
    let old_dir = app.last_library_dir.clone().unwrap_or_default();
    if !old_dir.as_os_str().is_empty() {
        let old_name = library_display_name(&old_dir);
        app.recent_libraries = record_recent_library(
            std::mem::take(&mut app.recent_libraries),
            &old_dir,
            &old_name,
        );
    }
    app.recent_libraries = record_recent_library(
        std::mem::take(&mut app.recent_libraries),
        library_dir,
        &lib.library.name,
    );
    app.last_library_dir = Some(library_dir.to_path_buf());

    let cfg = Config::merge(&app, &lib);
    cfg.ensure_dirs()?; // 建 app_data / 曲库根 / .mt/convert 转换中转 / plugin
    cfg.save_library(&library_config_path(library_dir))?;
    cfg.save_app(&app_path)?;
    atomic_write_text(&mt.join("README.txt"), README_TEXT)?;
    // 建库（建表）。
    db::open(&cfg)?;
    Ok(cfg)
}

/// 构建指定曲库对应的曲库级配置（绝对路径，不依赖 CWD，docs/05 §3/§5）。
/// `name` 为空时回退到曲库目录名，保证每个曲库都有可读名称。
pub fn build_library_config(library_dir: &Path, scheme: &str, name: &str) -> Config {
    let mut cfg = default_config();
    let mt = library_dir.join(".mt");
    cfg.paths.app_data = mt.clone();
    cfg.paths.download_root = library_dir.to_path_buf();
    cfg.paths.convert_dir = mt.join("convert");
    if LibraryConfig::is_valid_scheme(scheme) {
        cfg.library.file_scheme = scheme.to_string();
    }
    let trimmed = name.trim();
    cfg.library.name = if trimmed.is_empty() {
        fallback_library_name(library_dir)
    } else {
        trimmed.chars().take(120).collect()
    };
    cfg.converter.tool_path = detect_converter_tool().unwrap_or_else(PathBuf::new);
    cfg
}

/// 在 `<exe目录>/plugin/` 下检测全部已登记的转换工具（按能力表优先级排列）。
/// 须存在且可执行（类 Unix 无执行位时不视为可用，避免「探测到但启动失败」）。
pub fn detect_all_converter_tools() -> Vec<PathBuf> {
    let dir = plugin_dir();
    let mut found = Vec::new();
    for spec in crate::encrypted::CONVERTERS {
        for name in spec.tool_names {
            let p = dir.join(name);
            if crate::is_executable_file(&p) {
                found.push(p);
                break;
            }
        }
    }
    found
}

/// 检测最高优先级的已实现调用工具（单一路径配置兼容入口）。
pub fn detect_converter_tool() -> Option<PathBuf> {
    detect_all_converter_tools()
        .into_iter()
        .find(|p| crate::encrypted::spec_for_tool(p).map(|s| s.callable).unwrap_or(false))
}

/// 把 .mt 设为隐藏目录（Windows 用 attrib；其他平台忽略）。best-effort。
#[cfg(windows)]
fn set_hidden(path: &Path) -> std::io::Result<()> {
    // 用 silent_command 避免 GUI 进程调用 attrib 时弹出控制台窗口。
    let _ = crate::silent_command("attrib")
        .arg("+h")
        .arg(path)
        .output();
    Ok(())
}
#[cfg(not(windows))]
fn set_hidden(_path: &Path) {}

const README_TEXT: &str = r#"空谷 · Kmusic 曲库数据目录
=======================

本目录（.mt）由 空谷 · Kmusic 自动创建并维护，是该曲库的隐藏数据目录。

存放内容：
- config.toml   本曲库的配置文件（曲库名称、文件结构方案、目录布局）
- library.db    本曲库的音频索引数据库（扫描抽取的音质元数据）
- app.log       运行日志（仅 GUI 运行诊断）
- tools/        NCM 解密工具（ncmdump）存放处，应用会自动检测并使用
- trash/        待删除区（右键「删除歌曲」移入，可手动取回）
- pending-duplicates.json / pending-duplicates/
                重复文件的未决组与挂起文件（FR-22）
- sync-import.jsonl
                独立的同步 / 导入操作流水（不复用 app.log，FR-22）
- playstate.json
                播放队列跨重启状态

说明：
- 本目录与音乐文件相互独立。删除本目录【不会】删除你的音乐文件。
- 当你不再需要该曲库、或要移除/迁移曲库时，可以【安全删除整个 .mt 文件夹】，
  这只会清除该曲库的索引与配置，音乐文件不受影响。
- 应用自身的设置（主题、NCM 工具、导入源等）不在本目录，而在程序所在目录的 kqk-app.toml。
- 如需使用 NCM 解密功能，请把 ncmdump（Windows 下为 ncmdump.exe）放入 tools/ 目录
  （或在应用内「指定 NCM 工具」，应用会自动复制到此目录）。
"#;

/// Windows 保留设备名（大小写不敏感，含带扩展名形式如 CON.txt）。
fn is_windows_reserved_name(s: &str) -> bool {
    let stem = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (["COM", "LPT"].iter().any(|p| stem.starts_with(p))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit())
}

/// 清洗文件名组件：去除路径分隔符、控制字符，压缩空白，避免越界或空名。
/// Windows 会规整路径组件尾部的句点与空格（并保留 CON/PRN/AUX/NUL/COM1-9/LPT1-9 为设备名）：
/// 若生成路径仍带尾部点/空格，`create_dir_all` 建出的目录名与随后 `copy`/`rename` 用的路径不一致，
/// 会报 `系统找不到指定的路径。(os error 3)`（如专辑名 `A Tribute...`）。
fn sanitize_component(s: &str) -> String {
    let out: String = s
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect();
    // 限制单段长度，避免 Windows MAX_PATH 问题；截断后再去尾部点/空格，防止截出新的非法尾部。
    let capped: String = out.trim().trim_end_matches(['.', ' ']).chars().take(80).collect();
    let trimmed = capped.trim_end_matches(['.', ' ']).to_string();
    if trimmed.is_empty() {
        "Unknown".to_string()
    } else if is_windows_reserved_name(&trimmed) {
        format!("_{}", trimmed)
    } else {
        trimmed
    }
}

/// 按 file_scheme 计算文件在曲库根下的相对目录（不含扩展名）。
/// 方案：
/// - artist_album: <artist>/<album>/<title>
/// - album:        <album>/<title>
/// - artist:       <artist>/<title>
/// - flat:         <title> - <artist>
/// 缺失元数据以 Unknown 兜底；调用方负责拼接扩展名与最终落点。
pub fn target_path(scheme: &str, artist: &str, album: &str, title: &str) -> PathBuf {
    let a = sanitize_component(artist);
    let al = sanitize_component(album);
    let t = sanitize_component(title);
    match scheme {
        "album" => PathBuf::from(&al).join(&t),
        "artist" => PathBuf::from(&a).join(&t),
        "flat" => PathBuf::from(format!("{} - {}", t, a)),
        _ => PathBuf::from(&a).join(&al).join(&t), // artist_album（默认）
    }
}

#[cfg(test)]
mod config_tests {
    use super::*;

    #[test]
    fn target_path_trims_windows_trailing_dots_and_reserved_names() {
        // 真实回归：专辑名 `A Tribute...` 在 Windows 上 create_dir_all 建出 `A Tribute`，
        // 随后 copy/rename 用带尾点的路径报 os error 3。
        assert_eq!(
            target_path("artist_album", "Francis Goya", "A Tribute...", "Goodbye Moscow"),
            PathBuf::from("Francis Goya").join("A Tribute").join("Goodbye Moscow")
        );
        assert_eq!(sanitize_component("  A Tribute . .  "), "A Tribute");
        assert_eq!(sanitize_component("..."), "Unknown");
        assert_eq!(sanitize_component("CON"), "_CON");
        assert_eq!(sanitize_component("aux.txt"), "_aux.txt");
        assert_eq!(sanitize_component("com9"), "_com9");
        assert_eq!(sanitize_component("COM10"), "COM10");
    }

    #[test]
    fn build_library_config_name_falls_back_to_dir_stem() {
        // 名称为空时回退到曲库目录名，保证每个曲库都有可读名称。
        let dir = Path::new("/music/My Cool Library");
        let cfg = build_library_config(dir, "artist_album", "");
        assert_eq!(cfg.library.name, "My Cool Library");
    }

    #[test]
    fn build_library_config_name_uses_explicit_and_scheme() {
        let dir = Path::new("/music/foo");
        let cfg = build_library_config(dir, "flat", "我的古典曲库");
        assert_eq!(cfg.library.name, "我的古典曲库");
        assert_eq!(cfg.library.file_scheme, "flat");
    }

    #[test]
    fn library_name_is_backward_compatible() {
        // 旧配置（无 library.name 字段）用 serde(default) 解析不应失败，且回退为空串。
        let toml = r#"
            [paths]
            app_data = "./app/data"
            download_root = "./musiclibrary"
            download_dir = "./musiclibrary/download"
            download_ing_dir = "./musiclibrary/download/ing"
            ncm_raw_dir = "./musiclibrary/download/ncm"
            [netease]
            library_dir = ""
            [ncm]
            tool_path = ""
            command_template = "{tool} \"{input}\""
            [scanner]
            audio_meta = "lofty"
            match_strategy = "clean_name_db"
            [import]
            default_mode = "copy"
            [library]
            file_scheme = "artist_album"
            [server]
            host = "127.0.0.1"
            port = 0
            [logging]
            level = "info"
            path = "./app/data/app.log"
        "#;
        let cfg: LibrarySettings = toml::from_str(toml).expect("旧配置应能正常解析");
        assert_eq!(cfg.library.name, "");
        assert_eq!(cfg.library.file_scheme, "artist_album");
    }

    #[test]
    fn fallback_library_name_uses_dir_stem() {
        assert_eq!(fallback_library_name(Path::new("/music/My Cool Library")), "My Cool Library");
        assert_eq!(fallback_library_name(Path::new("")), "我的曲库");
    }

    #[test]
    fn transcode_config_defaults_and_serde() {
        let d = TranscodeConfig::default();
        assert!(d.enabled);
        assert!(d.tool_path.as_os_str().is_empty());
        // 老配置缺 [transcode] 段 → 默认启用 + 空路径
        let app: AppSettings = toml::from_str("[meta]\nconfig_version = \"1.8.4\"\n").expect("解析当前配置");
        assert!(app.transcode.enabled);
        assert!(app.transcode.tool_path.as_os_str().is_empty());
        let app: AppSettings = toml::from_str("[transcode]\nenabled = false\ntool_path = \"D:/bin/ffmpeg.exe\"\n").unwrap();
        assert!(!app.transcode.enabled);
        assert_eq!(app.transcode.tool_path, PathBuf::from("D:/bin/ffmpeg.exe"));
    }

    #[test]
    fn default_converter_template_matches_registry_and_quotes_tool() {
        assert_eq!(default_command_template(), crate::encrypted::CONVERTERS[0].template);
        assert_eq!(default_command_template(), r#""{tool}" "{input}""#);
        assert_ne!(default_command_template(), crate::encrypted::LEGACY_DEFAULT_TEMPLATE);
        assert_eq!(ConverterConfig::default().command_template, default_command_template());
        assert_eq!(default_app_settings().converter.command_template, default_command_template());
    }

    #[test]
    fn config_backfill_preserves_comments_and_respects_version() {
        let dir = std::env::temp_dir().join(format!("kqk_libname_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let legacy_meta = ConfigMeta::default(); // 无 [meta] → 所有规则生效
        let current_meta = ConfigMeta::current();
        let fallback = fallback_library_name(&dir);
        // 旧库配置：注释 + 未知键 + 缺 name / paths
        std::fs::write(&path, "# 用户注释\n[library]\nfile_scheme = \"artist_album\"\ncustom_key = 1\n").unwrap();
        assert!(backfill_config_file(&path, BackfillScope::Library, &legacy_meta, &dir).unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# 用户注释"), "注释必须保留");
        assert!(text.contains("custom_key = 1"), "未知键必须保留");
        assert!(text.contains(&format!("name = \"{fallback}\"")), "缺失名称按目录名补写");
        assert!(text.contains("download_root ="), "缺失路径补写");
        assert_eq!(load_library_settings(&path).unwrap().library.name, fallback);
        // 已是当前版本 → 全表跳过，连时间戳都不碰
        let before = text.clone();
        assert!(!backfill_config_file(&path, BackfillScope::Library, &current_meta, &dir).unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        // 空名键：老版本回填；新版本因版本闸门不回填
        std::fs::write(&path, "[library]\nname = \"\"\n").unwrap();
        assert!(!backfill_config_file(&path, BackfillScope::Library, &current_meta, &dir).unwrap());
        assert!(backfill_config_file(&path, BackfillScope::Library, &legacy_meta, &dir).unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches("name =").count(), 1, "不得重复写 name 键");
        assert!(text.contains(&format!("name = \"{fallback}\"")));
        // app 级：缺 host 补写，用户已有 port 不覆盖
        let app_path = dir.join("kqk-app.toml");
        std::fs::write(&app_path, "[server]\nport = 18765\n").unwrap();
        assert!(backfill_config_file(&app_path, BackfillScope::App, &legacy_meta, &dir).unwrap());
        let app_text = std::fs::read_to_string(&app_path).unwrap();
        assert!(app_text.contains("host = \"127.0.0.1\""));
        assert!(app_text.contains("port = 18765") && !app_text.contains("port = 0"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn split_and_merge_roundtrip_preserves_sections() {
        // 合并 → 拆分 → 合并应完全等价，且 app/曲库两段各自独立。
        let mut cfg = default_config();
        cfg.library.name = "曲库A".into();
        cfg.converter.tool_path = PathBuf::from("C:/tools/ncmdump.exe");
        cfg.netease.library_dir = PathBuf::from("D:/Music");
        cfg.last_library_dir = Some(PathBuf::from("E:/Lib"));

        let (app, lib) = cfg.split();
        assert_eq!(app.converter.tool_path, PathBuf::from("C:/tools/ncmdump.exe"));
        assert_eq!(app.netease.library_dir, PathBuf::from("D:/Music"));
        assert_eq!(app.last_library_dir, Some(PathBuf::from("E:/Lib")));
        assert_eq!(lib.library.name, "曲库A");
        // 曲库级不应携带 app 级字段（NCM 工具路径属 app 级，见上方断言）。

        let merged = Config::merge(&app, &lib);
        assert_eq!(merged.library.name, "曲库A");
        assert_eq!(merged.converter.tool_path, PathBuf::from("C:/tools/ncmdump.exe"));
        assert_eq!(merged.last_library_dir, Some(PathBuf::from("E:/Lib")));
    }

    #[test]
    fn app_settings_file_keeps_library_path_and_excludes_library_sections() {
        // app 配置文件含当前曲库路径，且不含曲库级段落（paths/library）。
        let mut cfg = default_config();
        cfg.last_library_dir = Some(PathBuf::from("E:/Lib"));
        let (app, _) = cfg.split();
        let text = toml::to_string_pretty(&app).unwrap();
        assert!(text.contains("last_library_dir"));
        assert!(!text.contains("[paths]"));
        assert!(!text.contains("[library]"));

        // 曲库级配置文件只含 paths/library。
        let (_, lib) = cfg.split();
        let text = toml::to_string_pretty(&lib).unwrap();
        assert!(text.contains("[paths]"));
        assert!(text.contains("[library]"));
        assert!(!text.contains("last_library_dir"));
    }

    #[test]
    fn legacy_full_config_yields_app_sections() {
        // 旧版曲库配置里混放的 app 级段落可被迁移逻辑读出。
        let toml = r#"
            [paths]
            app_data = "./app/data"
            download_root = "./musiclibrary"
            download_dir = "./musiclibrary/download"
            download_ing_dir = "./musiclibrary/download/ing"
            ncm_raw_dir = "./musiclibrary/download/ncm"
            [netease]
            library_dir = "D:/Music"
            [ncm]
            tool_path = "C:/tools/ncmdump.exe"
            command_template = "{tool} \"{input}\""
            [ui]
            track_columns = ["name", "artist"]
        "#;
        let legacy: LegacyFullConfig = toml::from_str(toml).expect("旧配置应能解析出 app 级段落");
        assert_eq!(legacy.netease.unwrap().library_dir, PathBuf::from("D:/Music"));
        assert_eq!(legacy.converter.unwrap().tool_path, PathBuf::from("C:/tools/ncmdump.exe"));
        assert_eq!(legacy.ui.unwrap().track_columns, vec!["name", "artist"]);
    }

    // ========================================================
    // 版本兼容判定与「保留式」配置维护（2026-11-04）
    // ========================================================

    fn meta(cv: &str, min: &str) -> ConfigMeta {
        ConfigMeta {
            config_version: cv.to_string(),
            min_compatible_version: min.to_string(),
        }
    }

    #[test]
    fn compat_same_version_is_compatible() {
        let m = meta(crate::app::APP_VERSION, crate::app::MIN_COMPATIBLE_VERSION);
        assert_eq!(assess_compat(&m, None), ConfigCompat::Compatible);
    }

    #[test]
    fn compat_older_config_is_compatible_and_content_preserved() {
        // 旧版本生成的配置 → 兼容（内容沿用，仅更新版本信息）。
        let m = meta("0.1.0", "0.1.0");
        assert_eq!(assess_compat(&m, None), ConfigCompat::Compatible);
    }

    #[test]
    fn compat_missing_meta_is_legacy() {
        // 无 [meta] 段 → 旧格式：内容沿用并补写版本信息。
        assert_eq!(assess_compat(&ConfigMeta::default(), None), ConfigCompat::Legacy);
    }

    #[test]
    fn compat_newer_config_is_conflict_with_reason() {
        let m = meta("99.0.0", "0.2.0");
        let c = assess_compat(&m, None);
        assert!(c.is_conflict());
        assert!(c.reason().contains("99.0.0"), "冲突原因应含配置版本号：{}", c.reason());
    }

    #[test]
    fn compat_min_version_above_current_is_conflict_with_reason() {
        let m = meta(crate::app::APP_VERSION, "99.0.0");
        let c = assess_compat(&m, None);
        assert!(c.is_conflict());
        assert!(c.reason().contains("99.0.0"), "冲突原因应含最低兼容版本：{}", c.reason());
    }

    #[test]
    fn compat_parse_error_is_conflict_with_reason() {
        let c = assess_compat(&ConfigMeta::default(), Some("expected `=`"));
        assert!(c.is_conflict());
        assert!(c.reason().contains("解析失败"), "冲突原因应说明解析失败：{}", c.reason());
    }

    #[test]
    fn inject_meta_preserves_comments_and_unknown_keys() {
        let orig = r#"# 用户自备配置，请勿删除
last_library_dir = 'D:\music'

[netease]
library_dir = "D:/NetEase/music"

# 手工加的未知键，必须原样保留
my_custom = "keep me"
"#;
        let m = meta("0.2.0", "0.2.0");
        let out = inject_meta(orig, &m);
        // 注释、未知键、既有内容全部保留
        assert!(out.contains("# 用户自备配置，请勿删除"), "注释应保留");
        assert!(out.contains("# 手工加的未知键，必须原样保留"), "注释应保留");
        assert!(out.contains("my_custom = \"keep me\""), "未知键应保留");
        assert!(out.contains("last_library_dir = 'D:\\music'"), "既有内容应保留");
        assert!(out.contains("library_dir = \"D:/NetEase/music\""), "既有内容应保留");
        // 版本信息已补写
        assert!(out.contains("[meta]"), "应追加 [meta] 段");
        assert!(out.contains("config_version = \"0.2.0\""), "应写入生成版本");
        assert!(out.contains("min_compatible_version = \"0.2.0\""), "应写入最低兼容版本");
        // 结果仍是合法 TOML，且解析得到同样的业务字段
        let parsed: AppSettings = toml::from_str(&out).expect("注入后应仍是合法 TOML");
        assert_eq!(parsed.netease.library_dir, PathBuf::from("D:/NetEase/music"));
        assert_eq!(parsed.meta.config_version, "0.2.0");
    }

    #[test]
    fn inject_meta_updates_existing_meta_section_in_place() {
        let orig = r#"[meta]
config_version = "0.1.0"
min_compatible_version = "0.1.0"

[netease]
library_dir = ""
"#;
        let out = inject_meta(orig, &meta("0.2.0", "0.2.0"));
        assert!(out.contains("config_version = \"0.2.0\""));
        assert!(out.contains("min_compatible_version = \"0.2.0\""));
        assert!(!out.contains("0.1.0"), "旧版本号应被替换");
        assert_eq!(out.matches("[meta]").count(), 1, "不应重复追加 [meta] 段");
    }

    #[test]
    fn upsert_top_level_keeps_rest_and_inserts_before_first_table() {
        let orig = r#"[netease]
library_dir = "D:/x"
"#;
        let out = upsert_top_level(orig, "last_library_dir", "\"D:/lib\"");
        assert!(out.starts_with("last_library_dir = \"D:/lib\""), "应插入到首个表头之前");
        assert!(out.contains("library_dir = \"D:/x\""), "其余内容应保留");
        let parsed: AppSettings = toml::from_str(&out).expect("应为合法 TOML");
        assert_eq!(parsed.last_library_dir, Some(PathBuf::from("D:/lib")));
    }

    #[test]
    fn partial_config_is_tolerated_and_keeps_present_values() {
        // 缺字段的残缺配置不应整份作废：能解析出的字段必须保留。
        let txt = r#"
[netease]
library_dir = "D:/NetEase/music"
[logging]
level = "info"
"#;
        let parsed: AppSettings = toml::from_str(txt).expect("残缺配置应能容错解析");
        assert_eq!(parsed.netease.library_dir, PathBuf::from("D:/NetEase/music"));
        // 缺失的段回退默认
        assert_eq!(parsed.converter.command_template, default_command_template());
        assert_eq!(parsed.import.default_mode, "copy");
        assert_eq!(parsed.server.host, "127.0.0.1");
        // 旧 [logging] level 仍能容错解析（level 字段已删除，未知键由 serde 忽略）
        assert_eq!(parsed.ui.track_columns, default_track_columns());
    }

    #[test]
    fn app_settings_roundtrip_keeps_meta_section() {        let mut app = default_app_settings();
        app.netease.library_dir = PathBuf::from("D:/NetEase/music");
        app.meta = ConfigMeta::current();
        let text = toml::to_string_pretty(&app).expect("应能序列化");
        assert!(text.contains("[meta]"), "序列化结果应含 [meta] 段");
        let back: AppSettings = toml::from_str(&text).expect("应能反序列化");
        assert_eq!(back.meta.config_version, crate::app::APP_VERSION);
        assert_eq!(back.meta.min_compatible_version, crate::app::MIN_COMPATIBLE_VERSION);
        assert_eq!(back.netease.library_dir, PathBuf::from("D:/NetEase/music"));
    }

    #[test]
    fn salvage_keeps_stable_path_fields_on_conflict() {
        // 冲突重建时仍应抢救路径类稳定字段，避免用户重新指定曲库 / NCM 工具 / 导入源。
        let txt = r#"
last_library_dir = 'D:\music\lib'

[meta]
config_version = "99.0.0"

[netease]
library_dir = "D:/NetEase/music"

[ncm]
tool_path = "C:/tools/ncmdump.exe"
command_template = "{tool} \"{input}\""

[ui]
track_columns = ["name", "artist"]
"#;
        let s = salvage_app_settings(txt);
        assert_eq!(s.last_library_dir, Some(PathBuf::from("D:\\music\\lib")));
        assert_eq!(s.netease.library_dir, PathBuf::from("D:/NetEase/music"));
        assert_eq!(s.converter.tool_path, PathBuf::from("C:/tools/ncmdump.exe"));
        // 语义可能变化的复杂结构不抢救（回到默认）。
        assert_eq!(s.ui.track_columns, default_track_columns());
    }

    // ---------- 界面偏好（列宽比例 + 外观与交互）----------

    #[test]
    fn ui_defaults_follow_spec() {
        // v0.21.3：布局风格字段已下线；这里只守列宽占比之和恒为 100。
        let ui = UiConfig::default();
        // 八列占比之和恒为 100。
        let sum: f64 = all_track_column_keys().iter().map(|k| ui.width_for(k)).sum();
        assert!((sum - 100.0).abs() < 0.01, "默认列宽占比之和应为 100，实为 {sum}");
    }

    #[test]
    fn time_and_size_columns_are_hidden_by_default() {
        let def = default_track_columns();
        for key in ["created_at", "imported_at", "file_size"] {
            assert!(all_track_column_keys().contains(&key.to_string()),
                    "{key} 必须仍是可选列（设置面板里能勾到）");
            assert!(!def.contains(&key.to_string()), "{key} 默认不显示");
        }
        assert_eq!(def, vec!["name".to_string(), "artist".to_string(), "album".to_string(),
                             "quality_tier".to_string(), "duration_ms".to_string()]);
        assert_eq!(def.len(), all_track_column_keys().len() - 3);
    }

    #[test]
    fn ui_sanitize_migrates_legacy_track_columns() {
        // 旧配置（未显式保存过）：保留用户自定义的列顺序 / 子集，
        // 但不补任何默认隐藏列（文件大小 / 导入时间 / 创建时间）。且迁移必须幂等。
        let mut ui = UiConfig::default();
        ui.track_columns = vec!["name".into(), "album".into()];
        ui.track_columns_saved = false;
        ui.sanitize();
        assert_eq!(ui.track_columns,
                   vec!["name".to_string(), "album".to_string()]);
        ui.sanitize();
        assert_eq!(ui.track_columns,
                   vec!["name".to_string(), "album".to_string()]);
    }

    #[test]
    fn ui_sanitize_strips_default_hidden_columns_from_unsaved_config() {
        // 早期版本曾把 8 列全部写进配置；未显式保存过 → 剔除新的 3 个默认隐藏列。
        let mut ui = UiConfig::default();
        ui.track_columns = all_track_column_keys();
        ui.track_columns_saved = false;
        ui.sanitize();
        for key in ["created_at", "imported_at", "file_size"] {
            assert!(!ui.track_columns.contains(&key.to_string()));
        }
        assert_eq!(ui.track_columns, default_track_columns());
    }

    #[test]
    fn ui_sanitize_respects_explicitly_saved_columns() {
        // 用户通过「应用显示设置」显式保存过 → 打开创建时间 / 关掉导入时间都要被尊重。
        let mut ui = UiConfig::default();
        ui.track_columns = vec!["name".into(), "created_at".into()];
        ui.track_columns_saved = true;
        ui.sanitize();
        assert_eq!(ui.track_columns, vec!["name".to_string(), "created_at".to_string()]);
        // 显式保存过也要过滤非法 key 与重复 key。
        ui.track_columns = vec!["name".into(), "bogus".into(), "name".into(), "album".into()];
        ui.sanitize();
        assert_eq!(ui.track_columns, vec!["name".to_string(), "album".to_string()]);
    }

    #[test]
    fn play_mode_defaults_tolerates_and_persists() {
        assert_eq!(PlaybackConfig::default().play_mode, "sequential");
        assert_eq!(clamp_play_mode("shuffle"), "shuffle");
        assert_eq!(clamp_play_mode("loop-one"), "loop-one");
        assert_eq!(clamp_play_mode("  loop-all "), "loop-all");
        assert_eq!(clamp_play_mode("bogus"), "sequential");
        for v in ["play_mode = \"shuffle\"", "play_mode = 42", "play_mode = true"] {
            let mut pb: PlaybackConfig = toml::from_str(v).unwrap();
            pb.sanitize();
            assert_eq!(pb.play_mode, if v.contains("shuffle") { "shuffle" } else { "sequential" });
        }
        let dir = std::env::temp_dir().join(format!("kqk_play_mode_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("kqk-app.toml");
        let _ = std::fs::remove_file(&path);
        std::fs::write(&path, "[ui]\ntheme = \"dark\"\n").unwrap();
        let mut pref = PlaybackConfig::default();
        pref.play_mode = "shuffle".to_string();
        save_playback_in_place(&path, &pref).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("play_mode = \"shuffle\""), "[playback] 应写入 play_mode：\n{text}");
        let back: PlaybackConfig = toml::from_str::<toml::Table>(&text).unwrap()["playback"]
            .clone().try_into().unwrap();
        assert_eq!(back.play_mode, "shuffle");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_playlist_count_defaults_and_clamps() {
        assert_eq!(AUTO_PLAYLIST_COUNT_DEFAULT, 20);
        assert_eq!(AUTO_PLAYLIST_COUNT_MAX, 99);
        assert_eq!(AUTO_PLAYLIST_COUNT_MIN, 20);
        assert_eq!(AUTO_PLAYLIST_COUNT_UNLIMITED, 0);
        assert_eq!(UiConfig::default().auto_playlist_count, 20);
        assert_eq!(clamp_auto_playlist_count(20.4), 20);
        assert_eq!(clamp_auto_playlist_count(20.6), 21);
        assert_eq!(clamp_auto_playlist_count(1.0), 20, "低于下限收敛到默认 20，杜绝单曲队列");
        assert_eq!(clamp_auto_playlist_count(99.0), 99);
        assert_eq!(clamp_auto_playlist_count(9999.0), 99);
        assert_eq!(clamp_auto_playlist_count(-5.0), 20);
        assert_eq!(clamp_auto_playlist_count(0.0), 0, "0 表示无限制");
        assert_eq!(clamp_auto_playlist_count(f64::NAN), 20);
        assert_eq!(clamp_auto_playlist_count(f64::INFINITY), 20);
        let mut ui = UiConfig::default();
        ui.auto_playlist_count = 0;
        ui.sanitize();
        assert_eq!(ui.auto_playlist_count, 0, "sanitize 保留 0（无限制）");
        ui.auto_playlist_count = 9999;
        ui.sanitize();
        assert_eq!(ui.auto_playlist_count, 99, "sanitize 把越界值钳到上限");
    }

    #[test]
    fn auto_playlist_count_tolerates_handwritten_values() {
        // 缺失 → 默认；数字字符串 / 越界 / 坏类型都不得让整份配置加载失败。
        let ui: UiConfig = toml::from_str("track_columns = [\"name\"]").unwrap();
        assert_eq!(ui.auto_playlist_count, 20);
        let ui: UiConfig = toml::from_str("auto_playlist_count = 42").unwrap();
        assert_eq!(ui.auto_playlist_count, 42);
        let ui: UiConfig = toml::from_str("auto_playlist_count = \"37\"").unwrap();
        assert_eq!(ui.auto_playlist_count, 37);
        let ui: UiConfig = toml::from_str("auto_playlist_count = \"abc\"").unwrap();
        assert_eq!(ui.auto_playlist_count, 20);
        let ui: UiConfig = toml::from_str("auto_playlist_count = 999999").unwrap();
        assert_eq!(ui.auto_playlist_count, 99);
        let ui: UiConfig = toml::from_str("auto_playlist_count = 1").unwrap();
        assert_eq!(ui.auto_playlist_count, 20, "手改 1 收敛到默认 20");
        let ui: UiConfig = toml::from_str("auto_playlist_count = 0").unwrap();
        assert_eq!(ui.auto_playlist_count, 0, "0 表示无限制");
        let ui: UiConfig = toml::from_str("auto_playlist_count = \"0\"").unwrap();
        assert_eq!(ui.auto_playlist_count, 0);
        let ui: UiConfig = toml::from_str("auto_playlist_count = true").unwrap();
        assert_eq!(ui.auto_playlist_count, 20);
    }

    #[test]
    fn auto_playlist_count_is_written_into_ui_section() {
        let mut ui = UiConfig::default();
        ui.auto_playlist_count = 33;
        let text = upsert_ui_section("# 用户注释\n[other]\nx = 1\n", &ui);
        assert!(text.contains("auto_playlist_count = 33"), "n 必须写入 [ui] 段：\n{text}");
        assert!(text.contains("# 用户注释"), "就地更新不得丢注释");
        let back: UiConfig = {
            let doc: toml::Value = toml::from_str(&text).unwrap();
            doc["ui"].clone().try_into().unwrap()
        };
        assert_eq!(back.auto_playlist_count, 33);
        // v0.21.3：删除 4 个 layout_* + detail_collapsed 后共 35 项；v0.25.0 加 trash_auto_clean → 36；
        // v1.1.2 加 browse_group_expanded → 37；v1.2.8 删除 bg_alpha → 36；v1.3.24 加 7 个 trash_width_* → 43；v1.3.26 去 trash_width_album → 42。
        // v1.7.9 加 search_history / last_export_dir → 45；v1.7.13 删 list_density → 44。
        assert_eq!(UI_FIELD_ORDER.len(), 44);
        assert_eq!(UI_FIELD_ORDER[41], "language");
        assert_eq!(UI_FIELD_ORDER[42], "search_history");
        assert_eq!(UI_FIELD_ORDER[43], "last_export_dir");
        assert_eq!(UI_FIELD_ORDER[35], "trash_width_name");
        assert_eq!(UI_FIELD_ORDER[40], "trash_width_op");
        assert_eq!(UI_FIELD_ORDER[33], "trash_auto_clean");
        assert_eq!(UI_FIELD_ORDER[34], "browse_group_expanded");
        assert_eq!(UI_FIELD_ORDER[16], "auto_playlist_count");
        assert_eq!(UI_FIELD_ORDER[22], "muted");
        assert_eq!(UI_FIELD_ORDER[23], "lyrics_opacity");
        assert_eq!(UI_FIELD_ORDER[24], "skin_blur");
        assert_eq!(UI_FIELD_ORDER[25], "network_enabled");
        assert_eq!(UI_FIELD_ORDER[26], "update_check_enabled");
        assert_eq!(UI_FIELD_ORDER[27], "update_source");
        assert_eq!(UI_FIELD_ORDER[28], "update_check_interval");
        assert_eq!(UI_FIELD_ORDER[29], "layout_skin");
        assert_eq!(UI_FIELD_ORDER[32], "visual_theme");
    }

    #[test]
    fn fr30_network_prefs_default_off_and_enum_clamp() {
        // 默认必须全部关闭：程序默认不发起任何非本机请求。
        let ui = UiConfig::default();
        assert!(!ui.network_enabled && !ui.update_check_enabled);
        assert_eq!(ui.update_source, UPDATE_SOURCE_DEFAULT);
        assert_eq!(ui.update_check_interval, UPDATE_INTERVAL_DEFAULT);

        // 枚举钳制只认已登记值。
        assert_eq!(clamp_update_source("github"), "github");
        assert_eq!(clamp_update_source("evil.example.com"), "github");
        assert_eq!(clamp_update_interval("daily"), "daily");
        assert_eq!(clamp_update_interval("weekly"), "weekly");
        assert_eq!(clamp_update_interval("monthly"), "monthly");
        assert_eq!(clamp_update_interval("hourly"), "daily");

        // 就地写入 → 读回，4 个键都在 [ui] 段；关闭总闸不清零子项值（A3）。
        let mut changed = UiConfig::default();
        changed.network_enabled = false;
        changed.update_check_enabled = true;
        changed.update_source = "github".to_string();
        changed.update_check_interval = "monthly".to_string();
        let text = upsert_ui_section("[ui]\n", &changed);
        for key in ["network_enabled", "update_check_enabled", "update_source", "update_check_interval"] {
            assert!(text.contains(key), "FR-30 字段 {key} 必须写入 [ui] 段：\n{text}");
        }
        let back: UiConfig = {
            let doc: toml::Value = toml::from_str(&text).unwrap();
            doc["ui"].clone().try_into().unwrap()
        };
        assert!(!back.network_enabled && back.update_check_enabled);
        assert_eq!(back.update_source, "github");
        assert_eq!(back.update_check_interval, "monthly");

        // 配置文件手写坏值：数字 / 非法枚举都会被宽容接住并回退默认，整份配置不失败。
        let bad: UiConfig = toml::from_str(
            "[ui]\nnetwork_enabled = true\nupdate_check_enabled = true\nupdate_source = 42\nupdate_check_interval = \"yearly\"\n",
        ).unwrap();
        assert_eq!(bad.update_source, "github");
        assert_eq!(bad.update_check_interval, "daily");
        let mut bad_s = bad.clone();
        bad_s.update_source = "not-registered".to_string();
        bad_s.update_check_interval = "hourly".to_string();
        bad_s.sanitize();
        assert_eq!(bad_s.update_source, "github");
        assert_eq!(bad_s.update_check_interval, "daily");
    }

    #[test]
    fn fr24_pane_and_volume_prefs_roundtrip_and_clamp() {
        let ui = UiConfig::default();
        assert_eq!(ui.sidebar_width, SIDEBAR_WIDTH_DEFAULT);
        assert_eq!(ui.group_width, GROUP_WIDTH_DEFAULT);
        assert_eq!(ui.volume, VOLUME_DEFAULT);
        assert_eq!(ui.lyrics_opacity, LYRICS_OPACITY_DEFAULT);
        assert_eq!(ui.skin_blur, SKIN_BLUR_DEFAULT);
        assert!(!ui.sidebar_collapsed && !ui.group_collapsed && !ui.muted);
        assert!(ui.browse_group_expanded, "v1.1.2 分组展开态默认 true");

        let mut changed = UiConfig::default();
        changed.sidebar_width = 200;
        changed.group_width = 320;
        changed.sidebar_collapsed = true;
        changed.group_collapsed = true;
        changed.browse_group_expanded = false;
        changed.volume = 37;
        changed.muted = true;
        changed.lyrics_opacity = 55;
        changed.skin_blur = 30;
        let text = upsert_ui_section("[ui]\n", &changed);
        for key in ["sidebar_width", "group_width", "sidebar_collapsed", "group_collapsed", "browse_group_expanded", "volume", "muted", "lyrics_opacity", "skin_blur"] {
            assert!(text.contains(key), "FR-24 字段 {key} 必须写入 [ui] 段：\n{text}");
        }
        let back: UiConfig = {
            let doc: toml::Value = toml::from_str(&text).unwrap();
            doc["ui"].clone().try_into().unwrap()
        };
        assert_eq!(back.sidebar_width, 200);
        assert_eq!(back.group_width, 320);
        assert!(back.sidebar_collapsed && back.group_collapsed && back.muted);
        assert!(!back.browse_group_expanded, "v1.1.2 分组展开态 false 必须可持久化回读");
        assert_eq!(back.volume, 37);
        assert_eq!(back.lyrics_opacity, 55);
        assert_eq!(back.skin_blur, 30);
        assert_eq!(clamp_lyrics_opacity(12.0), LYRICS_OPACITY_MIN);
        assert_eq!(clamp_lyrics_opacity(180.0), LYRICS_OPACITY_MAX);
        assert_eq!(clamp_skin_blur(-4.0), SKIN_BLUR_MIN);
        assert_eq!(clamp_skin_blur(99.0), SKIN_BLUR_MAX);
        assert_eq!(clamp_lyrics_opacity(f64::NAN), LYRICS_OPACITY_DEFAULT);

        // 越界回退默认、音量钳到 100，且 8 列占比守恒不受影响。
        let mut bad = UiConfig::default();
        bad.sidebar_width = 1;
        bad.group_width = 9999;
        bad.volume = 250;
        bad.lyrics_opacity = 9;
        bad.skin_blur = 999;
        bad.sanitize();
        assert_eq!(bad.sidebar_width, SIDEBAR_WIDTH_DEFAULT);
        assert_eq!(bad.group_width, GROUP_WIDTH_DEFAULT);
        assert_eq!(bad.volume, 100);
        assert_eq!(bad.lyrics_opacity, LYRICS_OPACITY_DEFAULT);
        assert_eq!(bad.skin_blur, SKIN_BLUR_DEFAULT);
        let sum: f64 = all_track_column_keys().iter().map(|k| bad.width_for(k)).sum();
        assert!((sum - 100.0).abs() < 0.01, "8 列占比和仍须为 100：{sum}");
    }

    #[test]
    fn import_filter_prefs_defaults_clamp_and_roundtrip() {
        let d = ImportConfig::default();
        assert_eq!(d.min_size_kb, MIN_IMPORT_SIZE_KB_DEFAULT);
        assert_eq!(d.min_duration_sec, MIN_IMPORT_DURATION_SEC_DEFAULT);
        assert!(!d.auto_update_sources_on_start, "启动自动更新默认必须关闭");
        assert_eq!(d.decision_version, CURRENT_DECISION_VERSION, "默认决策口径版本须与单一真源一致");
        assert!(d.passes_filter(500 * 1024, Some(30_000)));
        assert!(!d.passes_filter(500 * 1024 - 1, Some(30_000)));
        assert!(!d.passes_filter(500 * 1024, Some(29_999)));
        assert!(!d.passes_filter(500 * 1024, None));

        let mut off = ImportConfig::default();
        off.min_size_kb = 0;
        off.min_duration_sec = 0;
        assert!(off.passes_filter(1, Some(1)));

        assert_eq!(clamp_min_size_kb(f64::NAN), MIN_IMPORT_SIZE_KB_DEFAULT);
        assert_eq!(clamp_min_size_kb(-1.0), MIN_IMPORT_SIZE_KB_DEFAULT);
        assert_eq!(clamp_min_size_kb(999_999.0), MIN_IMPORT_SIZE_KB_DEFAULT);
        assert_eq!(clamp_min_duration_sec(99.0), 99);
        assert_eq!(clamp_min_duration_sec(9_999.0), MIN_IMPORT_DURATION_SEC_DEFAULT);

        let mut changed = ImportConfig::default();
        changed.min_size_kb = 700;
        changed.min_duration_sec = 45;
        changed.fast_scan = true;
        let text = upsert_import_section("# 用户注释\n[import]\ndefault_mode = \"move\"\nunknown = 1\n", &changed);
        assert!(text.contains("# 用户注释"));
        assert!(text.contains("unknown = 1"));
        assert!(text.contains("min_size_kb = 700"));
        assert!(text.contains("min_duration_sec = 45"));
        assert!(text.contains("fast_scan = true"));
        let back: ImportConfig = {
            let doc: toml::Value = toml::from_str(&text).unwrap();
            doc["import"].clone().try_into().unwrap()
        };
        // 已知键以程序状态为准：输入里的 move 被默认 copy 覆盖，未知键与注释保留。
        assert_eq!(back.default_mode, "copy");
        assert_eq!(back.min_size_kb, 700);
        assert_eq!(back.min_duration_sec, 45);
        assert!(back.fast_scan, "fast_scan 必须随 [import] 段回读");
        assert!(ImportConfig::default().fast_scan, "v0.18.12 起快速扫描默认开启");
    }

    #[test]
    fn ui_sanitize_normalizes_out_of_range_values() {
        let mut ui = UiConfig::default();
        ui.width_name = 1.0; // 低于下限 4%
        ui.width_artist = 60.0;
        ui.width_album = 60.0;
        ui.sanitize();
        // 归一化后每列 ≥ MIN_COLUMN_WIDTH_PCT，且总和为 100。
        let sum: f64 = all_track_column_keys().iter().map(|k| ui.width_for(k)).sum();
        assert!((sum - 100.0).abs() < 0.01, "归一化后总和应为 100，实为 {sum}");
        for k in all_track_column_keys() {
            assert!(
                ui.width_for(&k) >= MIN_COLUMN_WIDTH_PCT - 0.001,
                "列 {k} 归一化后仍低于下限：{}",
                ui.width_for(&k)
            );
        }
    }

    #[test]
    fn ui_legacy_config_parses_with_defaults() {
        // 旧配置文件只有 [ui] track_columns → 新字段缺失时应回退默认值而非解析失败。
        let txt = r#"
[ui]
track_columns = ["name", "album"]
layout_library = 2
detail_collapsed = true
"#;
        let doc: toml::Table = toml::from_str(txt).expect("旧配置应能解析");
        let ui: UiConfig = doc["ui"].clone().try_into().expect("[ui] 表应能转成 UiConfig");
        assert_eq!(ui.track_columns, vec!["name".to_string(), "album".to_string()]);
        // v0.21.3 清理后：失效键被 serde 静默忽略，不重建、不报错。
        let sum: f64 = all_track_column_keys().iter().map(|k| ui.width_for(k)).sum();
        assert!((sum - 100.0).abs() < 0.01);
    }

    #[test]
    fn upsert_ui_section_preserves_comments_and_unknown_keys() {
        let orig = r#"# 这是用户手写的注释
last_library_dir = 'D:\music\lib'

[meta]
config_version = "0.3.0"
min_compatible_version = "0.3.0"

[netease]
library_dir = "D:/NetEase/music"

[ui]
track_columns = ["name", "artist"]
list_density = "compact"
bg_alpha = 80
layout_library = 2
detail_collapsed = [
    true,
]
# ui 段内的注释
my_ui_extra = "keep"

[custom]
my_own_key = 42
"#;
        let mut ui = UiConfig::default();
        ui.set_width("name", 40.0);
        let out = upsert_ui_section(orig, &ui);
        // 注释与真正的自定义未知键原样保留。
        assert!(out.contains("# 这是用户手写的注释"));
        assert!(out.contains("# ui 段内的注释"));
        assert!(out.contains("my_own_key = 42"));
        assert!(out.contains("my_ui_extra = \"keep\""));
        assert!(out.contains("last_library_dir = 'D:\\music\\lib'"));
        assert!(out.contains("[netease]"));
        // [ui] 段被替换为新值；已下线键（含多行值）在写盘时一并剥离。
        assert!(out.contains("width_name = 40"));
        assert!(!out.contains("list_density"));
        assert!(!out.contains("bg_alpha"));
        assert!(!out.contains("layout_library"));
        assert!(!out.contains("detail_collapsed"));
        // 结果应能被重新解析回来。
        let doc: toml::Table = toml::from_str(&out).expect("替换后的配置应能解析");
        let back: UiConfig = doc["ui"].clone().try_into().expect("[ui] 表应能转成 UiConfig");
        assert_eq!(back.width_for("name"), 40.0);
    }

    #[test]
    fn retired_ui_keys_compat_and_cleanup() {
        // 兼容：含各种已下线键（含无效值）的旧配置照常解析，不判冲突。
        let legacy = r#"# 用户注释
last_library_dir = 'D:\music\lib'

[ui]
theme = "dark"
list_density = "compact"
bg_alpha = 80
layout_library = 2
layout_playlists = 1
layout_albums = 1
layout_artists = 1
detail_collapsed = true
my_ui_extra = "keep"

[custom]
my_own_key = 42
"#;
        let parsed: AppSettings = toml::from_str(legacy).expect("含失效键的旧配置应能解析");
        assert_eq!(parsed.ui.theme, "dark");

        // 清理：只剥离清单内失效键，注释 / 有效键 / 自定义未知键原样保留，且幂等。
        let cleaned = cleanup_retired_keys(legacy);
        assert!(cleaned.contains("# 用户注释"));
        assert!(cleaned.contains("theme = \"dark\""));
        assert!(cleaned.contains("my_ui_extra = \"keep\""));
        assert!(cleaned.contains("[custom]\nmy_own_key = 42"));
        for key in RETIRED_CONFIG_KEYS[0].1 {
            assert!(!cleaned.contains(&format!("{key} =")), "失效键 {key} 应被清理");
        }
        let doc: toml::Table = toml::from_str(&cleaned).expect("清理后仍应能解析");
        let back: UiConfig = doc["ui"].clone().try_into().expect("[ui] 表应能转成 UiConfig");
        assert_eq!(back.theme, "dark");
        assert_eq!(cleanup_retired_keys(&cleaned), cleaned, "清理应幂等");

        // 就地清理：无变化时不动文件，有变化时写盘。
        let dir = std::env::temp_dir().join("kqk_retired_keys_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("应能建临时目录");
        let path = dir.join("kqk-app.toml");
        std::fs::write(&path, legacy).expect("应能写初始文件");
        assert!(cleanup_retired_config_file(&path).expect("清理应成功"));
        assert_eq!(std::fs::read_to_string(&path).expect("应能读回"), cleaned);
        assert!(!cleanup_retired_config_file(&path).expect("再次清理应成功"));
    }

    #[test]
    fn upsert_ui_section_keeps_multiline_array_intact() {
        // 旧配置里 track_columns 写成多行数组 → 替换时不能把续行留在原地变成语法错误。
        let orig = "[ui]\ntrack_columns = [\n    \"name\",\n    \"artist\",\n]\nwidth_name = 30.0\n";
        let mut ui = UiConfig::default();
        ui.set_width("name", 42.0);
        let out = upsert_ui_section(orig, &ui);
        let doc: toml::Table = toml::from_str(&out).expect("多行数组场景仍应能解析");
        let back: UiConfig = doc["ui"].clone().try_into().expect("[ui] 表应能转成 UiConfig");
        assert_eq!(back.width_for("name"), 42.0);
        assert_eq!(
            back.track_columns.len(),
            default_track_columns().len(),
            "应写成完整的默认可见列（创建时间默认隐藏）"
        );
    }

    #[test]
    fn upsert_ui_section_appends_when_missing() {
        let orig = "last_library_dir = 'D:\\music\\lib'\n";
        let ui = UiConfig::default();
        let out = upsert_ui_section(orig, &ui);
        assert!(out.contains("[ui]"));
        assert!(out.contains("last_library_dir = 'D:\\music\\lib'"));
        let back: UiConfig = toml::from_str(&out).expect("应能解析");
        let sum: f64 = all_track_column_keys().iter().map(|k| back.width_for(k)).sum();
        assert!((sum - 100.0).abs() < 0.01);
    }

    #[test]
    fn save_ui_in_place_writes_and_reroundtrips() {
        let dir = std::env::temp_dir().join("kqk_ui_test_save");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("应能建临时目录");
        let path = dir.join("kqk-app.toml");
        std::fs::write(
            &path,
            "# 保留我\nlast_library_dir = 'D:\\music\\lib'\n\n[ui]\ntrack_columns = [\"name\"]\n",
        )
        .expect("应能写初始文件");

        let mut ui = UiConfig::default();
        ui.set_width("album", 30.0);
        save_ui_in_place(&path, &ui).expect("保存应成功");

        let text = std::fs::read_to_string(&path).expect("应能读回");
        assert!(text.contains("# 保留我"), "注释应保留");
        assert!(text.contains("[meta]"), "应写入 [meta] 段");
        let doc: toml::Table = toml::from_str(&text).expect("落盘文件应能解析");
        let back: UiConfig = doc["ui"].clone().try_into().expect("[ui] 表应能转成 UiConfig");
        // set_width 后统一归一化（总和 100），所以回读值不必恰等于 30，只需比默认 18 更宽。
        assert!(back.width_for("album") > 18.0, "专辑列应比默认更宽：{}", back.width_for("album"));
        let sum: f64 = all_track_column_keys().iter().map(|k| back.width_for(k)).sum();
        assert!((sum - 100.0).abs() < 0.01, "落盘后占比之和应为 100，实为 {sum}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_history_and_export_dir_roundtrip_survive_restart() {
        let dir = std::env::temp_dir().join(format!("kqk_history_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("应能建临时目录");
        let path = dir.join("kqk-app.toml");
        std::fs::write(&path, "[ui]\ntheme = \"light\"\n").expect("应能写初始文件");

        let mut ui = UiConfig::default();
        ui.search_history = vec![
            "  夜曲  ".into(), "夜曲".into(), "".into(), "晴天".into(), "稻香".into(),
            "七里香".into(), "告白气球".into(),
        ];
        ui.last_export_dir = "  D:\\Export\\Music  ".into();
        save_ui_in_place(&path, &ui).expect("保存应成功");

        let text = std::fs::read_to_string(&path).expect("应能读回");
        assert!(text.contains("search_history") && text.contains("last_export_dir"));
        let doc: toml::Table = toml::from_str(&text).expect("落盘文件应能解析");
        let back: UiConfig = doc["ui"].clone().try_into().expect("[ui] 表应能转成 UiConfig");
        assert_eq!(back.search_history, vec!["夜曲", "晴天", "稻香", "七里香", "告白气球"]);
        assert_eq!(back.last_export_dir, "D:\\Export\\Music");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trash_column_widths_persist_and_normalize() {
        let mut ui = UiConfig::default();
        let def: f64 = all_trash_column_keys().iter().map(|k| ui.trash_width_for(k)).sum();
        assert!((def - 100.0).abs() < 0.01, "回收站默认列宽占比和应为 100：{def}");
        assert!(ui.set_trash_width("source", 20.0));
        assert!(!ui.set_trash_width("unknown", 10.0));
        assert!(!ui.set_trash_width("album", 10.0)); // v1.3.26 回收站专辑列已下线
        ui.sanitize();
        let sum: f64 = all_trash_column_keys().iter().map(|k| ui.trash_width_for(k)).sum();
        assert!((sum - 100.0).abs() < 0.01, "归一化后总和应为 100：{sum}");
        assert!(ui.trash_width_for("source") > default_trash_width_source());
        let dir = std::env::temp_dir().join(format!("kqk_trash_widths_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("应能建临时目录");
        let path = dir.join("kqk-app.toml");
        std::fs::write(&path, "[ui]\ntheme = \"dark\"\n").expect("应能写初始文件");
        save_ui_in_place(&path, &ui).expect("保存应成功");
        let text = std::fs::read_to_string(&path).expect("应能读回");
        let doc: toml::Table = toml::from_str(&text).expect("落盘文件应能解析");
        let back: UiConfig = doc["ui"].clone().try_into().expect("[ui] 表应能转成 UiConfig");
        assert!(back.trash_width_for("source") > default_trash_width_source());
        assert!((back.trash_width_for("name") - ui.trash_width_for("name")).abs() < 0.05);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn split_prefs_new_sections_take_priority_and_legacy_fallback() {
        let lib = default_library_settings(std::path::Path::new("D:/lib"));
        let mut app = default_app_settings();
        app.ui.auto_playlist_count = 11;
        app.ui.volume = 42;
        app.ui.muted = true;
        app.ui.network_enabled = true;
        app.ui.update_check_interval = "weekly".into();
        app.ui.close_to_tray = true;
        app.playback = None;
        app.network = None;
        app.window = None;
        let cfg = Config::merge(&app, &lib);
        assert_eq!(cfg.playback.auto_playlist_count, 11);
        assert_eq!(cfg.playback.volume, 42);
        assert!(cfg.playback.muted);
        assert!(cfg.network.network_enabled);
        assert_eq!(cfg.network.update_check_interval, "weekly");
        assert!(cfg.window.close_to_tray);

        app.playback = Some(PlaybackConfig { auto_playlist_count: 33, volume: 77, muted: false, eq: EqConfig::default(), auto_play_on_start: false, play_mode: "shuffle".to_string() });
        app.network = Some(NetworkConfig { network_enabled: false, ..NetworkConfig::default() });
        app.window = Some(WindowConfig { close_to_tray: false, minimize_to_tray: true });
        let cfg = Config::merge(&app, &lib);
        assert_eq!(cfg.playback.auto_playlist_count, 33);
        assert_eq!(cfg.ui.auto_playlist_count, 33, "运行期 ui 必须与新段同步");
        assert!(!cfg.network.network_enabled);
        assert!(cfg.window.minimize_to_tray);
        assert!(cfg.ui.minimize_to_tray);
    }

    #[test]
    fn save_split_prefs_preserves_comments_and_ui_section() {
        let dir = std::env::temp_dir().join("kqk_split_prefs_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("应能建临时目录");
        let path = dir.join("kqk-app.toml");
        std::fs::write(&path, "# 用户注释\n[ui]\ntheme = \"dark\"\nvolume = 9\n").unwrap();
        save_playback_in_place(&path, &PlaybackConfig { auto_playlist_count: 55, volume: 66, muted: true, eq: EqConfig::default(), auto_play_on_start: true, play_mode: "loop-all".to_string() }).unwrap();
        save_network_in_place(&path, &NetworkConfig { network_enabled: true, update_check_enabled: true, ..NetworkConfig::default() }).unwrap();
        save_window_in_place(&path, &WindowConfig { close_to_tray: true, minimize_to_tray: false }).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# 用户注释"));
        assert!(text.contains("[ui]\ntheme = \"dark\"\nvolume = 9"), "旧 [ui] 键不应被新段写入改动");
        let doc: toml::Table = toml::from_str(&text).unwrap();
        let p: PlaybackConfig = doc["playback"].clone().try_into().unwrap();
        assert_eq!(p.auto_playlist_count, 55);
        assert_eq!(p.volume, 66);
        assert!(p.auto_play_on_start, "v0.18.10 新键应写盘并可回读");
        let n: NetworkConfig = doc["network"].clone().try_into().unwrap();
        assert!(n.network_enabled && n.update_check_enabled);
        let w: WindowConfig = doc["window"].clone().try_into().unwrap();
        assert!(w.close_to_tray && !w.minimize_to_tray);
        assert_eq!(read_ui_tray_flags(&path), (true, false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn eq_config_defaults_clamps_and_roundtrips_in_place() {
        let mut eq = EqConfig::default();
        assert!(!eq.auto_by_genre);
        assert!(eq.auto_analyze_features, "v0.19.0：后台特征分析默认开启");
        assert_eq!(eq.preset, "flat");
        assert_eq!(eq.gains.len(), EQ_BAND_COUNT);
        assert!(eq.gains.iter().all(|g| *g == 0.0));

        eq.gains = vec![99.0, -99.0, f64::NAN]; // 长度错 + 越界 + NaN
        eq.preamp = f64::INFINITY;
        eq.preset = "unknown".to_string();
        eq.auto_by_genre = true;
        eq.sanitize();
        assert_eq!(eq.gains.len(), EQ_BAND_COUNT);
        assert!(eq.gains.iter().all(|g| *g == 0.0));
        assert_eq!(eq.preamp, 0.0);
        assert_eq!(eq.preset, "flat");
        assert!(eq.auto_by_genre, "布尔开关不被归一化误关");
        // v0.18.2：老配置里的 enabled 键被 serde 忽略，不再成为独立开关。
        let legacy: EqConfig = toml::from_str("enabled = true\nauto_by_genre = true\n").unwrap();
        assert!(legacy.auto_by_genre);
        assert!(legacy.auto_analyze_features, "老配置缺键时默认开启后台分析");
        let disabled: EqConfig = toml::from_str("auto_analyze_features = false\n").unwrap();
        assert!(!disabled.auto_analyze_features, "显式关闭必须保留");

        let dir = std::env::temp_dir().join("kqk_eq_prefs_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("kqk-app.toml");
        std::fs::write(&path, "# 注释\n[playback]\nauto_playlist_count = 7\n").unwrap();
        let mut pref = PlaybackConfig::default();
        pref.eq.preset = "pop".to_string();
        pref.eq.gains[0] = 3.5;
        save_playback_in_place(&path, &pref).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# 注释"));
        let doc: toml::Table = toml::from_str(&text).unwrap();
        let back: PlaybackConfig = doc["playback"].clone().try_into().unwrap();
        assert!(!text.contains("enabled"), "v0.18.2 起不再写 enabled 冗余开关");
        assert_eq!(back.eq.preset, "pop");
        assert!((back.eq.gains[0] - 3.5).abs() < 1e-9);
        assert_eq!(back.eq.gains.len(), EQ_BAND_COUNT);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upsert_sources_section_preserves_comments_and_unknown_keys() {
        let orig = r#"# 用户自备配置，请勿删除
last_library_dir = 'D:\music\lib'

[netease]
library_dir = "D:/CloudMusic"

# 手工加的未知键，必须原样保留
my_custom = "keep me"
"#;
        let sources = vec![SourceEntry {
            id: "src-1".into(),
            name: "本地曲库".into(),
            path: "D:/CloudMusic".into(),
            protected_source: true,
            mode: "copy".into(),
            enabled: true,
            watch: true,
        }];
        let out = upsert_sources_section(orig, &sources);
        assert!(out.contains("# 用户自备配置，请勿删除"), "注释应保留");
        assert!(out.contains("# 手工加的未知键，必须原样保留"), "注释应保留");
        assert!(out.contains("my_custom = \"keep me\""), "未知键应保留");
        assert!(out.contains("[[sources]]"), "应写出来源段");
        assert!(out.contains("is_netease = true"));
        assert!(out.contains("watch = true"), "监听开关必须落盘，否则重启丢失");
        // 旧 TOML（有 [[sources]] 但无 watch 键）必须解析为 false，不报错。
        let legacy: LibrarySettings = toml::from_str(
            "[[sources]]\nid = \"old\"\nname = \"旧\"\npath = \"D:/x\"\nenabled = true\n",
        )
        .expect("旧配置应仍可解析");
        assert_eq!(legacy.sources.len(), 1);
        assert!(!legacy.sources[0].watch, "缺少 watch 键时默认关闭");
        // [sources_meta] 属未知段，serde 应忽略；结果仍是可解析的合法 TOML。
        let parsed: LibrarySettings = toml::from_str(&out).expect("应为合法 TOML");
        assert_eq!(parsed.sources.len(), 1);
        assert_eq!(parsed.sources[0].path, "D:/CloudMusic");
        assert!(parsed.sources[0].watch, "写盘后回读应保留 watch");
        let app: AppSettings = toml::from_str(&out).expect("app 段仍应独立可解析");
        assert_eq!(app.netease.library_dir, PathBuf::from("D:/CloudMusic"));
    }

    #[test]
    fn upsert_sources_section_replaces_old_array_and_keeps_empty_state() {
        let orig = r#"[sources_meta]
migrated = true

[[sources]]
id = "old"
name = "旧来源"
path = "D:/old"
is_netease = false
mode = "move"
enabled = false
"#;
        let out = upsert_sources_section(orig, &[]);
        assert!(!out.contains("id = \"old\""), "旧来源应被移除");
        assert_eq!(out.matches("[[sources]]").count(), 0, "空数组不应残留来源段");
        assert!(out.contains("[sources_meta]"), "空数组也要留下迁移标记");
        assert!(has_sources_section(&out), "空数组写入后不应再触发旧值迁移");
        let parsed: LibrarySettings = toml::from_str(&out).expect("应为合法 TOML");
        assert!(parsed.sources.is_empty());
    }

    #[test]
    fn normalize_source_forces_copy_for_netease() {
        let mut s = SourceEntry {
            id: " x ".into(),
            name: "  N  ".into(),
            path: " D:/x ".into(),
            protected_source: true,
            mode: "move".into(),
            enabled: true,
            watch: false,
        };
        normalize_source(&mut s);
        assert_eq!(s.id, "x");
        assert_eq!(s.name, "N");
        assert_eq!(s.path, "D:/x");
        assert_eq!(s.mode, "copy", "受保护曲源必须强制复制");
    }

    #[test]
    fn legacy_is_netease_toml_reads_as_protected_source_and_writes_back_compatibly() {
        let toml = r#"[[sources]]
id = "s1"
name = "QQ 曲库"
path = "D:/QQ"
is_netease = true
mode = "copy"
enabled = true
"#;
        let lib: LibrarySettings = toml::from_str(toml).unwrap();
        assert!(lib.sources[0].protected_source, "旧 is_netease 键应可读入 protected_source");
        let out = upsert_sources_section("", &lib.sources);
        assert!(out.contains("is_netease = true"), "落盘仍写旧键以兼容旧 exe");
        assert!(!out.contains("protected_source"), "不写新键避免旧配置漂移");
    }

    #[test]
    fn save_sources_in_place_writes_and_reroundtrips() {
        let dir = std::env::temp_dir().join("kqk_sources_test_save");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("应能建临时目录");
        let path = dir.join("kqk-app.toml");
        std::fs::write(&path, "# 保留我\n[netease]\nlibrary_dir = \"D:/CloudMusic\"\n")
            .expect("应能写初始文件");

        let sources = vec![SourceEntry {
            id: "src-1".into(),
            name: "测试来源".into(),
            path: "D:/CloudMusic".into(),
            protected_source: true,
            mode: "move".into(),
            enabled: false,
            watch: false,
        }];
        save_sources_in_place(&path, &sources).expect("保存应成功");
        let text = std::fs::read_to_string(&path).expect("应能读回");
        assert!(text.contains("# 保留我"), "注释应保留");
        assert!(text.contains("[meta]"), "应写入 [meta] 段");
        let back: LibrarySettings = toml::from_str(&text).expect("落盘文件应能解析");
        assert_eq!(back.sources.len(), 1);
        assert_eq!(back.sources[0].mode, "copy", "网易云来源落盘时强制复制");
        assert!(!back.sources[0].enabled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upsert_sources_section_removes_top_level_inline_empty_sources() {
        // 复现历史 bug：save_app() 写出顶层 `sources = []`，再加曲源追加 [[sources]]，
        // 两种表示共存使整份 TOML 解析失败 → 下次启动冲突重建 → 又进曲库向导。
        let orig = r#"sources = []
last_library_dir = 'D:\music\lib'

[meta]
config_version = "0.14.1"
min_compatible_version = "0.2.0"

[netease]
library_dir = "D:/CloudMusic"
"#;
        let sources = vec![SourceEntry {
            id: "src-a".into(),
            name: "来源 A".into(),
            path: "D:/A".into(),
            protected_source: false,
            mode: "copy".into(),
            enabled: true,
            watch: false,
        }];
        let out = upsert_sources_section(orig, &sources);
        let inline_count = out
            .lines()
            .filter(|l| is_top_level_inline_sources(l.trim()))
            .count();
        assert_eq!(inline_count, 0, "顶层 inline sources = [] 必须被剥离");
        assert!(out.contains("last_library_dir = 'D:\\music\\lib'"), "曲库路径应保留");
        let parsed: LibrarySettings = toml::from_str(&out).expect("修复后必须能被完整解析");
        assert_eq!(parsed.sources.len(), 1);
        let app: AppSettings = toml::from_str(&out).expect("app 段仍应可解析");
        assert_eq!(app.last_library_dir, Some(PathBuf::from("D:\\music\\lib")));
    }

    #[test]
    fn save_app_omits_empty_sources_key() {
        // 空 sources 时 skip_serializing_if 生效：整份写出不得含顶层 `sources = []`，
        // 从源头消除与 [[sources]] 的重复键冲突。
        let lib = default_library_settings(Path::new("."));
        let text = toml::to_string_pretty(&lib).expect("序列化应成功");
        assert!(
            !text.lines().any(|l| is_top_level_inline_sources(l.trim())),
            "空来源不应写出 sources = []（实得：\n{text}）"
        );
    }

    #[test]
    fn sources_split_merge_follow_library_not_app() {
        let app = default_app_settings();
        let mut lib_a = default_library_settings(Path::new("A"));
        lib_a.sources.push(SourceEntry {
            id: "src-a".into(), name: "A库源".into(), path: "D:/A".into(),
            protected_source: false, mode: "copy".into(), enabled: true, watch: false,
        });
        let lib_b = default_library_settings(Path::new("B"));
        let cfg_a = Config::merge(&app, &lib_a);
        let cfg_b = Config::merge(&app, &lib_b);
        assert_eq!(cfg_a.sources.len(), 1, "A 库应带回自己的曲源");
        assert!(cfg_b.sources.is_empty(), "B 库没有曲源就不该继承 A 库的");
        let (split_app, split_lib) = cfg_a.split();
        assert!(split_lib.sources.len() == 1, "split 后曲源必须落在曲库侧");
        assert!(toml::to_string_pretty(&split_app)
            .unwrap()
            .lines()
            .all(|l| !l.starts_with("[[sources]]")), "app 侧不得再写曲源段");
    }

    #[test]
    fn migrate_app_sources_to_library_moves_and_clears_legacy_section() {
        let dir = std::env::temp_dir().join(format!("kqk_libsource_migrate_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let app_path = dir.join("kqk-app.toml");
        let lib_path = dir.join("config.toml");
        std::fs::write(&app_path, "last_library_dir = 'D:/lib'\n\n[[sources]]\nid = 'src-1'\nname = '旧来源'\npath = 'D:/Cloud'\nis_netease = false\nmode = 'copy'\nenabled = true\n").unwrap();
        std::fs::write(&lib_path, "[library]\nname = '我的曲库'\n").unwrap();
        let mut lib = load_library_settings(&lib_path).unwrap();
        migrate_app_sources_to_library(&app_path, &mut lib, &lib_path);
        assert_eq!(lib.sources.len(), 1, "旧 app 曲源应搬到当前曲库");
        let app_text = std::fs::read_to_string(&app_path).unwrap();
        assert!(!app_text.contains("[[sources]]"), "app 侧旧段应被清掉");
        assert!(app_text.contains("[sources_meta]"), "应留标记防重跑");
        let lib_text = std::fs::read_to_string(&lib_path).unwrap();
        assert!(lib_text.contains("[[sources]]"), "曲库配置应落盘曲源");
        // 再跑一次不应重复注入
        migrate_app_sources_to_library(&app_path, &mut lib, &lib_path);
        assert_eq!(lib.sources.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_netease_migration_never_resurrects_deleted_source() {
        let dir = std::env::temp_dir().join(format!("kqk_netease_migrate_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let lib_path = dir.join("config.toml");
        // [sources_meta] 是「用户删空来源」的持久标记
        std::fs::write(&lib_path, "[sources_meta]\nmigrated = true\n").unwrap();
        let mut app = default_app_settings();
        app.netease.library_dir = PathBuf::from("D:/CloudMusic");
        let mut lib = load_library_settings(&lib_path).unwrap();
        migrate_legacy_netease_source(&app, &mut lib, &lib_path);
        assert!(lib.sources.is_empty(), "用户删空后不得因旧单值复活");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upsert_section_does_not_duplicate_existing_subtable() {
        let orig = "[playback]\nvolume = 100\neq = { preset = \"old\" }\n\n[playback.eq]\npreset = \"flat\"\n";
        let pref = PlaybackConfig {
            auto_playlist_count: 20, volume: 66, muted: false,
            eq: EqConfig::default(), auto_play_on_start: false, play_mode: "shuffle".to_string(),
        };
        let out = upsert_playback_section(orig, &pref);
        assert!(out.contains("[playback.eq]"), "子表必须保留");
        assert!(!out.lines().any(|l| l.trim_start().starts_with("eq = {")),
                "已有子表时不得再写内联 eq（实得：\n{out}）");
        let parsed: toml::Value = toml::from_str(&out).expect("不得出现重复键");
        assert_eq!(parsed["playback"]["volume"].as_integer(), Some(66));
        assert_eq!(parsed["playback"]["eq"]["preset"].as_str(), Some("flat"));
    }

    #[test]
    fn upsert_recent_libraries_preserves_comments_and_unknown_keys() {
        let orig = "# keep me\nlast_library_dir = \"D:/old\"\n[ui]\ntheme = \"dark\"\n# custom note\nunknown_key = 7\n\n[[recent_libraries]]\npath = \"D:/gone\"\nname = \"旧库\"\nlast_used = 1\n";
        let entries = vec![LibraryHistoryEntry {
            path: PathBuf::from("D:/new"),
            name: "新库".into(),
            last_used: 42,
        }];
        let out = upsert_recent_libraries_section(orig, &entries);
        assert!(out.contains("# keep me") && out.contains("unknown_key = 7"));
        assert!(!out.contains("D:/gone"));
        assert!(out.contains("[[recent_libraries]]") && out.contains("D:/new"));
        let parsed: toml::Value = toml::from_str(&out).expect("必须是合法 TOML");
        assert_eq!(parsed["ui"]["theme"].as_str(), Some("dark"));
        assert_eq!(parsed["recent_libraries"][0]["name"].as_str(), Some("新库"));
    }

    #[test]
    fn remove_recent_library_keeps_library_folder_untouched() {
        let dir = std::env::temp_dir().join(format!("kqk_lib_hist_remove_{}", std::process::id()));
        let lib = dir.join("lib-a");
        let mt = lib.join(".mt");
        std::fs::create_dir_all(&mt).unwrap();
        let marker = mt.join("config.toml");
        std::fs::write(&marker, "[library]\nname = \"A\"\n").unwrap();
        let app = dir.join("kqk-app.toml");
        let fixture = format!(
            "[ui]\ntheme = \"dark\"\n\n[[recent_libraries]]\npath = \"D:/keep\"\nname = \"保留\"\nlast_used = 2\n\n[[recent_libraries]]\npath = {}\nname = \"待移除\"\nlast_used = 1\n",
            toml::Value::String(lib.to_string_lossy().into_owned())
        );
        std::fs::write(&app, fixture).unwrap();
        let left = remove_recent_library(&app, &lib).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].name, "保留");
        let after = std::fs::read_to_string(&app).unwrap();
        assert!(!after.contains(&lib.to_string_lossy().into_owned()));
        assert!(after.contains("[ui]\ntheme = \"dark\""));
        assert!(lib.is_dir() && marker.is_file(), "移除历史绝不能删曲库文件夹");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn record_recent_library_dedups_moves_to_front_and_caps_at_four() {
        let mut list: Vec<LibraryHistoryEntry> = (0..5)
            .map(|i| LibraryHistoryEntry {
                path: PathBuf::from(format!("D:/lib{i}")),
                name: format!("库{i}"),
                last_used: i as u64,
            })
            .collect();
        // v1.4.4：上限 4 —— 命中已存在的 lib4 去重置顶后，只保留当前库 + 最近 3 条历史（lib0..lib2）。
        list = record_recent_library(list, Path::new("D:/lib4"), "库4-改");
        assert_eq!(list.len(), 4, "上限 4：更久以前的条目被移除");
        assert_eq!(list[0].path, PathBuf::from("D:/lib4"));
        assert_eq!(list[0].name, "库4-改");
        assert_eq!(list[1].path, PathBuf::from("D:/lib0"));
        assert_eq!(list[2].path, PathBuf::from("D:/lib1"));
        assert_eq!(list[3].path, PathBuf::from("D:/lib2"));
        assert_eq!(list.iter().filter(|e| e.path == PathBuf::from("D:/lib4")).count(), 1);
        let before = list.len();
        assert_eq!(record_recent_library(list, Path::new(""), "x").len(), before);
    }

    #[test]
    fn salvage_app_settings_recovers_paths_from_broken_toml_text() {
        // 整份 TOML 因重复键无法解析时，toml::Value 也失败；文本兜底必须救回曲库路径，
        // 否则会被当成新用户回到向导。
        let broken = r#"sources = []
last_library_dir = 'D:\temp\testMusicLab'
[netease]
library_dir = "D:/CloudMusic"
[ncm]
tool_path = "C:/tools/ncmdump.exe"
[[sources]]
id = "src-1"
name = "Penny"
path = "E:/Music/Penny"
"#;
        assert!(broken.parse::<toml::Value>().is_err(), "该文本本应非法");
        let saved = salvage_app_settings(broken);
        assert_eq!(
            saved.last_library_dir,
            Some(PathBuf::from("D:\\temp\\testMusicLab")),
            "坏配置也必须救回当前曲库路径"
        );
        assert_eq!(saved.netease.library_dir, PathBuf::from("D:/CloudMusic"));
        assert_eq!(saved.converter.tool_path, PathBuf::from("C:/tools/ncmdump.exe"));
    }

    #[test]
    fn eq_sanitize_quantizes_preamp_and_gains_to_half_db() {
        let mut eq = EqConfig {
            auto_by_genre: false,
            auto_analyze_features: true,
            preset: "flat".to_string(),
            preamp: 2.3,
            gains: vec![0.376, -0.24, 99.0, f64::NAN, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        };
        eq.sanitize();
        assert_eq!(eq.preamp, 2.5);
        assert_eq!(eq.gains[0], 0.5);
        assert_eq!(eq.gains[1], 0.0);
        assert_eq!(eq.gains[2], 12.0);
        assert_eq!(eq.gains[3], 0.0);
        assert!(eq.gains.iter().all(|g| ((g * 2.0) - (g * 2.0).round()).abs() < 1e-9));
    }

    #[test]
    fn read_toml_for_in_place_distinguishes_missing_from_io_error() {
        let dir = std::env::temp_dir().join(format!("kqk_read_guard_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("not-exists.toml");
        assert_eq!(read_toml_for_in_place(&missing).unwrap(), "");
        // 目录不是可读文件：除 NotFound 外的 IO 错误必须上抛，不得降级为空串。
        assert!(read_toml_for_in_place(&dir).is_err());
        assert!(save_ui_in_place(&dir, &UiConfig::default()).is_err());
        assert!(dir.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_write_text_replaces_content_without_leaving_tmp_files() {
        let dir = std::env::temp_dir().join(format!("kqk_atomic_write_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("kqk-app.toml");
        atomic_write_text(&path, "[ui]\ntheme = \"dark\"\n").unwrap();
        atomic_write_text(&path, "[ui]\ntheme = \"light\"\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "[ui]\ntheme = \"light\"\n"
        );
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "不应残留临时文件：{leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_library_in_place_preserves_comments_and_unknown_keys() {
        let dir = std::env::temp_dir().join(format!("kqk_lib_inplace_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        // 曲库级配置：注释 + 未知键 + 缺 name
        std::fs::write(&path, "# 用户注释\n[library]\nfile_scheme = \"flat\"\ncustom_key = 7\n").unwrap();
        let lib = LibraryConfig { file_scheme: "artist_album".into(), name: "新名字".into() };
        save_library_in_place(&path, &lib).unwrap();
        let after = std::fs::read_to_string(&path).unwrap();
        assert!(after.contains("# 用户注释") && after.contains("custom_key = 7"), "注释与未知键不得被抹掉：{after}");
        let parsed: toml::Value = toml::from_str(&after).expect("必须是合法 TOML");
        assert_eq!(parsed["library"]["file_scheme"].as_str(), Some("artist_album"));
        assert_eq!(parsed["library"]["name"].as_str(), Some("新名字"));
        assert!(parsed["meta"].is_table(), "应写入 [meta] 版本信息");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_netease_in_place_preserves_comments_and_unknown_keys() {
        let dir = std::env::temp_dir().join(format!("kqk_netease_inplace_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("kqk-app.toml");
        std::fs::write(&path, "# 顶层注释\n[netease]\n# 目录注释\nlibrary_dir = \"\"\ncustom_key = 9\n[ui]\ntheme = \"dark\"\n").unwrap();
        let netease = NeteaseConfig { library_dir: PathBuf::from("D:/CloudMusic") };
        save_netease_in_place(&path, &netease).unwrap();
        let after = std::fs::read_to_string(&path).unwrap();
        assert!(after.contains("# 顶层注释") && after.contains("custom_key = 9"), "注释与未知键不得被抹掉：{after}");
        let parsed: toml::Value = toml::from_str(&after).expect("必须是合法 TOML");
        assert_eq!(parsed["netease"]["library_dir"].as_str(), Some("D:/CloudMusic"));
        assert_eq!(parsed["ui"]["theme"].as_str(), Some("dark"));
        assert!(parsed["meta"].is_table(), "应写入 [meta] 版本信息");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_plugin_in_place_preserves_comments_and_unknown_keys() {
        let dir = std::env::temp_dir().join(format!("kqk_plugin_inplace_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("kqk-app.toml");
        std::fs::write(&path, "# 顶层注释\n[ncm]\nenabled = true\ntool_path = \"\"\ncustom_ncm = 1\n[transcode]\nenabled = true\ntool_path = \"\"\ncustom_tc = 2\n[ui]\ntheme = \"light\"\n").unwrap();
        let converter = ConverterConfig {
            enabled: false,
            tool_path: PathBuf::from("C:/tools/ncmdump.exe"),
            command_template: default_command_template(),
        };
        let transcode = TranscodeConfig { enabled: true, tool_path: PathBuf::from("C:/tools/ffmpeg.exe") };
        save_plugin_in_place(&path, &converter, &transcode).unwrap();
        let after = std::fs::read_to_string(&path).unwrap();
        assert!(
            after.contains("# 顶层注释") && after.contains("custom_ncm = 1") && after.contains("custom_tc = 2"),
            "注释与未知键不得被抹掉：{after}"
        );
        let parsed: toml::Value = toml::from_str(&after).expect("必须是合法 TOML");
        assert_eq!(parsed["ncm"]["enabled"].as_bool(), Some(false));
        assert_eq!(parsed["ncm"]["tool_path"].as_str(), Some("C:/tools/ncmdump.exe"));
        assert_eq!(parsed["transcode"]["tool_path"].as_str(), Some("C:/tools/ffmpeg.exe"));
        assert_eq!(parsed["ui"]["theme"].as_str(), Some("light"));
        assert!(parsed["meta"].is_table(), "应写入 [meta] 版本信息");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
