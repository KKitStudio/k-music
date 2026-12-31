// SPDX-License-Identifier: GPL-3.0
//! 加密音乐格式单一真源与转换插件能力表。
//!
//! 全库（导入 / 探测 / 散落扫描 / 拖入 / CLI）对加密文件的识别、平台归类与
//! 转换器选择统一走本模块，避免各处散落扩展名字符串导致口径不一致。
//!
//! 约定：加密源文件**一律 Copy 留源**，与用户的 Copy / Move 选择无关；
//! 用户的模式选择只作用于普通音频。
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 离线音乐平台（仅用于探测展示与统计，不参与导入准入）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    Netease,
    Qq,
    Kugou,
    Kuwo,
}

impl Platform {
    pub fn as_str(self) -> &'static str {
        match self {
            Platform::Netease => "netease",
            Platform::Qq => "qq",
            Platform::Kugou => "kugou",
            Platform::Kuwo => "kuwo",
        }
    }

    /// 界面展示用平台短名（不出现任何具体插件/工具名）。
    pub fn label(self) -> &'static str {
        match self {
            Platform::Netease => "网易云",
            Platform::Qq => "QQ 音乐",
            Platform::Kugou => "酷狗",
            Platform::Kuwo => "酷我",
        }
    }
}

/// 一种加密格式（后缀含前导点，按匹配优先级从长到短排列）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub suffix: &'static str,
    pub platform: Platform,
}

/// 全库唯一加密格式表。多段后缀（如 `.kgm.flac`）必须排在前缀更短的规则之前。
pub const ENCRYPTED_FORMATS: &[Format] = &[
    // 酷狗多段后缀（优先于任何单段后缀判定）
    Format { suffix: ".kgm.flac", platform: Platform::Kugou },
    Format { suffix: ".vpr.flac", platform: Platform::Kugou },
    // 网易云
    Format { suffix: ".ncm", platform: Platform::Netease },
    // QQ 音乐（v1 / v2）
    Format { suffix: ".qmcflac", platform: Platform::Qq },
    Format { suffix: ".qmcogg", platform: Platform::Qq },
    Format { suffix: ".qmc0", platform: Platform::Qq },
    Format { suffix: ".qmc2", platform: Platform::Qq },
    Format { suffix: ".qmc3", platform: Platform::Qq },
    Format { suffix: ".qmc4", platform: Platform::Qq },
    Format { suffix: ".qmc6", platform: Platform::Qq },
    Format { suffix: ".qmc8", platform: Platform::Qq },
    Format { suffix: ".mflac", platform: Platform::Qq },
    Format { suffix: ".mflac0", platform: Platform::Qq },
    Format { suffix: ".mgg", platform: Platform::Qq },
    Format { suffix: ".mgg0", platform: Platform::Qq },
    Format { suffix: ".mgg1", platform: Platform::Qq },
    Format { suffix: ".mggl", platform: Platform::Qq },
    Format { suffix: ".mmp4", platform: Platform::Qq },
    Format { suffix: ".tkm", platform: Platform::Qq },
    Format { suffix: ".bkcmp3", platform: Platform::Qq },
    Format { suffix: ".bkcm4a", platform: Platform::Qq },
    Format { suffix: ".bkcflac", platform: Platform::Qq },
    Format { suffix: ".bkcwav", platform: Platform::Qq },
    Format { suffix: ".bkcape", platform: Platform::Qq },
    Format { suffix: ".bkcogg", platform: Platform::Qq },
    Format { suffix: ".bkcwma", platform: Platform::Qq },
    // 酷狗
    Format { suffix: ".kgm", platform: Platform::Kugou },
    Format { suffix: ".kgma", platform: Platform::Kugou },
    Format { suffix: ".vpr", platform: Platform::Kugou },
    // 酷我
    Format { suffix: ".kwm", platform: Platform::Kuwo },
];

/// 按文件名识别加密格式（大小写不敏感，优先匹配最长后缀）。
pub fn format_of(path: &Path) -> Option<&'static Format> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    ENCRYPTED_FORMATS.iter().find(|f| name.ends_with(f.suffix))
}

/// 是否为受支持的加密文件。
pub fn is_encrypted(path: &Path) -> bool {
    format_of(path).is_some()
}

/// 加密文件所属平台。
pub fn platform_of(path: &Path) -> Option<Platform> {
    format_of(path).map(|f| f.platform)
}

/// 导入分流：加密文件与普通音频的唯一判定入口。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Audio,
    Encrypted,
}

pub fn kind_of(path: &Path) -> SourceKind {
    if is_encrypted(path) {
        SourceKind::Encrypted
    } else {
        SourceKind::Audio
    }
}

/// 探测 / 导入结果中的平台计数。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformCounts {
    #[serde(default)]
    pub netease: usize,
    #[serde(default)]
    pub qq: usize,
    #[serde(default)]
    pub kugou: usize,
    #[serde(default)]
    pub kuwo: usize,
}

impl PlatformCounts {
    pub fn add(&mut self, platform: Platform) {
        match platform {
            Platform::Netease => self.netease += 1,
            Platform::Qq => self.qq += 1,
            Platform::Kugou => self.kugou += 1,
            Platform::Kuwo => self.kuwo += 1,
        }
    }

    pub fn merge(&mut self, other: &PlatformCounts) {
        self.netease += other.netease;
        self.qq += other.qq;
        self.kugou += other.kugou;
        self.kuwo += other.kuwo;
    }

    pub fn total(&self) -> usize {
        self.netease + self.qq + self.kugou + self.kuwo
    }

    pub fn kinds(&self) -> usize {
        [self.netease, self.qq, self.kugou, self.kuwo]
            .iter()
            .filter(|n| **n > 0)
            .count()
    }

    pub fn primary(&self) -> Option<Platform> {
        if self.kinds() != 1 {
            return None;
        }
        if self.netease > 0 {
            Some(Platform::Netease)
        } else if self.qq > 0 {
            Some(Platform::Qq)
        } else if self.kugou > 0 {
            Some(Platform::Kugou)
        } else if self.kuwo > 0 {
            Some(Platform::Kuwo)
        } else {
            None
        }
    }

    /// API 用的平台标识：unknown / netease / qq / kugou / kuwo / mixed。
    pub fn detected_platform(&self) -> &'static str {
        match self.primary() {
            Some(p) => p.as_str(),
            None if self.total() > 0 => "mixed",
            None => "unknown",
        }
    }

    /// 界面展示用平台短名；多平台时精简为「多平台」。
    pub fn label(&self) -> String {
        match self.primary() {
            Some(p) => p.label().to_string(),
            None if self.total() > 0 => "多平台".to_string(),
            None => String::new(),
        }
    }
}

/// 统一汇总一组路径里的加密平台分布（探测 / 散落扫描 / 导入结果共用）。
pub fn summarize_paths(paths: &[PathBuf]) -> PlatformCounts {
    let mut counts = PlatformCounts::default();
    for p in paths {
        if let Some(platform) = platform_of(p) {
            counts.add(platform);
        }
    }
    counts
}

/// 转换插件能力声明（静态能力表；后续多插件配置化时接口不变）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConverterSpec {
    pub id: &'static str,
    /// 插件文件名候选（小写，不含路径）。
    pub tool_names: &'static [&'static str],
    /// 能力覆盖的加密后缀。
    pub formats: &'static [&'static str],
    pub priority: u8,
    /// 默认命令模板，支持 {tool} / {input} / {input_dir} 三个占位符。
    pub template: &'static str,
    /// 本轮是否已实现实际调用。false 的规格只参与能力展示，不参与路由。
    pub callable: bool,
}

const ALL_ENCRYPTED_SUFFIXES: &[&str] = &[
    ".ncm", ".qmcflac", ".qmcogg", ".qmc0", ".qmc2", ".qmc3", ".qmc4", ".qmc6", ".qmc8",
    ".mflac", ".mflac0", ".mgg", ".mgg0", ".mgg1", ".mggl", ".mmp4", ".tkm",
    ".bkcmp3", ".bkcm4a", ".bkcflac", ".bkcwav", ".bkcape", ".bkcogg", ".bkcwma",
    ".kgm", ".kgma", ".vpr", ".kgm.flac", ".vpr.flac", ".kwm",
];

/// 已登记的转换插件，按优先级从高到低排列。
/// `tool_names` 同时登记带 `.exe` 与无后缀名，兼容 Windows 与 Unix（Linux / macOS）；
/// 各平台实际探测时按存在且可执行判定，名称顺序只决定同目录多份并存时的优先级。
pub const CONVERTERS: &[ConverterSpec] = &[
    ConverterSpec {
        id: "ncmdump",
        tool_names: &["ncmdump.exe", "ncmdump", "ncmpy.exe", "ncmpy"],
        formats: &[".ncm"],
        priority: 100,
        template: r#""{tool}" "{input}""#,
        callable: true,
    },
    ConverterSpec {
        id: "musickey",
        tool_names: &["musickey-cli.exe", "musickey-cli", "musickey.exe", "musickey"],
        formats: ALL_ENCRYPTED_SUFFIXES,
        priority: 50,
        template: r#""{tool}" "{input}" -o "{input_dir}" --force --no-embed-cover -q"#,
        callable: false,
    },
];

/// 旧版默认模板（`{tool}` 未加引号）：升级前的配置仍按默认模板处理，
/// 避免含空格路径在 Unix 下被 `shell_split` 拆错（见 `library::convert_encrypted`）。
pub const LEGACY_DEFAULT_TEMPLATE: &str = r#"{tool} "{input}""#;

impl ConverterSpec {
    pub fn supports(&self, suffix: &str) -> bool {
        self.formats.contains(&suffix)
    }

    pub fn matches_tool_name(&self, name_lower: &str) -> bool {
        self.tool_names.contains(&name_lower)
    }
}

/// 已安装插件路径对应的能力规格。
pub fn spec_for_tool(tool: &Path) -> Option<&'static ConverterSpec> {
    let name = tool.file_name()?.to_str()?.to_ascii_lowercase();
    CONVERTERS.iter().find(|s| s.matches_tool_name(&name))
}

/// 最高优先级的已实现调用规格（显式配置的工具路径继承其能力声明）。
pub fn configured_spec() -> &'static ConverterSpec {
    CONVERTERS.iter().find(|s| s.callable).unwrap_or(&CONVERTERS[0])
}

/// 按文件后缀、显式配置工具与探测到的工具选择转换器。
/// 显式配置路径（文件名可能任意）继承 `configured_spec()` 的能力；
/// 具名工具按 `spec_for_tool` 与 priority 取优；只取 callable=true 的规格。
pub fn pick_converter_for_config(
    path: &Path,
    configured: &Path,
    detected: &[PathBuf],
) -> Option<(&'static ConverterSpec, PathBuf)> {
    let fmt = format_of(path)?;
    let mut best: Option<(&'static ConverterSpec, PathBuf)> = None;
    if crate::is_executable_file(configured) {
        let spec = configured_spec();
        if spec.supports(fmt.suffix) {
            best = Some((spec, configured.to_path_buf()));
        }
    }
    for tool in detected {
        if !crate::is_executable_file(tool) {
            continue;
        }
        let Some(spec) = spec_for_tool(tool) else { continue };
        if !spec.callable || !spec.supports(fmt.suffix) {
            continue;
        }
        let better = best
            .as_ref()
            .map(|(cur, _)| spec.priority > cur.priority)
            .unwrap_or(true);
        if better {
            best = Some((spec, tool.clone()));
        }
    }
    best
}

/// 按文件后缀与已安装工具选择转换器（纯具名工具场景）。
pub fn pick_converter(path: &Path, tools: &[PathBuf]) -> Option<(&'static ConverterSpec, PathBuf)> {
    let fmt = format_of(path)?;
    let mut best: Option<(&'static ConverterSpec, PathBuf)> = None;
    for tool in tools {
        let Some(spec) = spec_for_tool(tool) else { continue };
        if !spec.callable || !spec.supports(fmt.suffix) {
            continue;
        }
        let better = best
            .as_ref()
            .map(|(cur, _)| spec.priority > cur.priority)
            .unwrap_or(true);
        if better {
            best = Some((spec, tool.clone()));
        }
    }
    best
}

/// 展开命令模板，支持 {tool} / {input} / {input_dir}。
pub fn expand_template(template: &str, tool: &Path, input: &Path) -> String {
    let tool_s = tool.to_string_lossy();
    let input_s = input.to_string_lossy();
    let input_dir = input
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".to_string());
    template
        .replace("{tool}", &tool_s)
        .replace("{input}", &input_s)
        .replace("{input_dir}", &input_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_of_recognizes_all_platforms_and_multi_suffix() {
        assert_eq!(platform_of(Path::new("a.ncm")), Some(Platform::Netease));
        assert_eq!(platform_of(Path::new("a.QMCFLAC")), Some(Platform::Qq));
        assert_eq!(platform_of(Path::new("a.mflac0")), Some(Platform::Qq));
        assert_eq!(platform_of(Path::new("a.kgm.flac")), Some(Platform::Kugou));
        assert_eq!(platform_of(Path::new("a.VPR.FLAC")), Some(Platform::Kugou));
        assert_eq!(platform_of(Path::new("a.kwm")), Some(Platform::Kuwo));
        assert_eq!(platform_of(Path::new("a.mp3")), None);
        assert!(!crate::is_playable_audio(Path::new("a.kgm.flac")));
        assert!(crate::is_playable_audio(Path::new("a.flac")));
    }

    #[test]
    fn platform_counts_summarizes_mixed() {
        let paths = vec![
            PathBuf::from("a.ncm"),
            PathBuf::from("b.qmcflac"),
            PathBuf::from("c.kgm.flac"),
            PathBuf::from("d.mp3"),
        ];
        let counts = summarize_paths(&paths);
        assert_eq!(counts.total(), 3);
        assert_eq!(counts.kinds(), 3);
        assert_eq!(counts.detected_platform(), "mixed");
        assert_eq!(counts.label(), "多平台");
    }

    #[test]
    fn pick_converter_respects_callable_and_priority() {
        let ncmdump = PathBuf::from("plugin/ncmdump.exe");
        let musickey = PathBuf::from("plugin/MusicKey-CLI.exe");
        assert_eq!(
            pick_converter(Path::new("a.ncm"), &[ncmdump.clone(), musickey.clone()])
                .map(|(s, _)| s.id),
            Some("ncmdump")
        );
        assert_eq!(
            pick_converter(Path::new("a.ncm"), &[ncmdump.clone()]).map(|(s, _)| s.id),
            Some("ncmdump")
        );
        // musickey 本轮 callable=false，不产生假就绪。
        assert!(pick_converter(Path::new("a.qmcflac"), &[ncmdump, musickey]).is_none());
    }

    #[test]
    fn expand_template_supports_all_placeholders() {
        let s = expand_template(
            r#"{tool} "{input}" -o "{input_dir}""#,
            Path::new("C:/app/plugin/tool.exe"),
            Path::new("D:/lib/.mt/convert/a.ncm"),
        );
        assert_eq!(
            s,
            r#"C:/app/plugin/tool.exe "D:/lib/.mt/convert/a.ncm" -o "D:/lib/.mt/convert""#
        );
    }

    #[test]
    fn default_template_quotes_tool_and_is_style_stable() {
        // 默认模板必须给 {tool} 加引号，含空格路径才能被 shell_split 正确还原。
        assert_eq!(CONVERTERS[0].template, r#""{tool}" "{input}""#);
        assert_ne!(LEGACY_DEFAULT_TEMPLATE, CONVERTERS[0].template);
    }

    #[test]
    fn tool_names_cover_windows_and_unix_binaries() {
        let ncm = &CONVERTERS[0];
        for name in ["ncmdump.exe", "ncmdump", "ncmpy.exe", "ncmpy"] {
            assert!(ncm.matches_tool_name(name), "{name} 应被识别为 ncmdump 插件");
        }
        assert_eq!(spec_for_tool(Path::new("/app/plugin/ncmdump")).map(|s| s.id), Some("ncmdump"));
        assert_eq!(spec_for_tool(Path::new("/app/plugin/ncmpy")).map(|s| s.id), Some("ncmdump"));
        assert_eq!(spec_for_tool(Path::new("/app/plugin/ncmdump.exe")).map(|s| s.id), Some("ncmdump"));
    }

    #[cfg(unix)]
    #[test]
    fn pick_converter_for_config_requires_executable_bit_on_unix() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("mt_enc_exec_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let tool = dir.join("ncmdump");
        std::fs::write(&tool, b"#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!crate::is_executable_file(&tool));
        assert!(pick_converter_for_config(Path::new("a.ncm"), &tool, &[]).is_none());
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(crate::is_executable_file(&tool));
        assert_eq!(
            pick_converter_for_config(Path::new("a.ncm"), &tool, &[]).map(|(s, p)| (s.id, p)),
            Some(("ncmdump", tool.clone()))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
