// SPDX-License-Identifier: GPL-3.0
//! 应用元信息：名称、版本、作者与联系方式等。
//!
//! 这是**版本号与「关于」面板的唯一数据源**：窗口标题、顶栏品牌徽标、设置面板「关于」分区、
//! `mt-cli --version` 均从此处取值，三处显示永远一致。
//!
//! 版本号取自 Cargo 包版本（`env!("CARGO_PKG_VERSION")`），而 workspace 三个成员
//! （`mt-core`/`mt-cli`/`mt-gui`）统一继承根 `Cargo.toml` 的 `[workspace.package] version`，
//! 因此升级只需改该处一处版本号即可全局同步。

/// 产品名称（窗口标题 / 顶栏品牌 / 关于面板）。
pub const APP_NAME: &str = "空谷 · Kmusic";
/// 英文完整品牌名（与 `APP_NAME` 同层，用于英文界面 / 窗口标题 / 关于面板）。
pub const APP_NAME_EN: &str = "KongGu · Kmusic";
/// 顶栏常驻简称：中文「空谷」/ 英文「KongGu」；完整品牌名走悬停 / 聚焦气泡。
pub const APP_SHORT_CN: &str = "空谷";
pub const APP_SHORT_EN: &str = "KongGu";
/// 历史代号（2026-11-02 改名前为 musicMT；保留以便识别旧安装与旧文档）。
pub const APP_LEGACY_NAME: &str = "musicMT";
/// 版本号：取自 Cargo 包版本，与 `Cargo.toml` 的 `[workspace.package] version` 一致。
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// 构建时 git 短 hash（由 build.rs 注入，与 exe 二进制绑定）：用于「关于」面板辨认当前跑的是哪次构建。
/// 仅展示用，不参与版本比较 / 更新检测（后者走 APP_VERSION + /api/status）。
pub const APP_GIT_HASH: &str = env!("KQK_GIT_HASH");
/// **最低可运行版本**：当前版本能正确解析的配置文件格式下限。
///
/// 写入配置文件时会记下两个版本号：
/// - `config_version`：生成该配置文件的构建版本（通常是 `APP_VERSION`）；
/// - `min_compatible_version`：能够正常解析该配置的最低应用版本（即本常量）。
///
/// 读取时用 `version_cmp` 比较二者判断兼容性：配置文件由更高版本生成（结构可能已变），
/// 或其最低兼容版本高于当前程序版本（当前程序太老）时判为**冲突**，需要重建配置。
pub const MIN_COMPATIBLE_VERSION: &str = "0.2.0";
/// 作者。
pub const APP_AUTHOR: &str = "KKitStudio";
/// 项目主页（GitHub 仓库）。
/// 仓库 slug 有意沿用历史名 `k-music`，以保持更新检查与下载链接稳定（不随品牌改名）。
pub const APP_HOMEPAGE: &str = "https://github.com/KKitStudio/k-music";
/// 开源许可证（GPL-3.0）。
pub const APP_LICENSE: &str = "GPL-3.0";
/// 一句话简介。
pub const APP_DESCRIPTION: &str = "本地曲库管理 + 桌面播放器";
/// 英文一句话简介（「关于」面板英文态）。
pub const APP_DESCRIPTION_EN: &str = "Local library manager + desktop player";
/// 技术栈摘要（关于面板展示用）。
pub const APP_TECH: &str = "Rust · Tauri 2 · SQLite(rusqlite) · lofty · axum";

// 系统显示语言解析：Win32 `GetUserDefaultUILanguage()` 的主语言 id（低 10 位）。
// 所有 `zh-*`（0x04，含简中 / 繁中 / 香港 / 新加坡）按项目口径统一落简体中文，其余落 English。
// 非 Windows 平台（Linux CI / demo 夹具）固定 zh-CN，避免测试机差异。
#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

pub fn system_locale() -> &'static str {
    #[cfg(windows)]
    {
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        if (lang_id & 0x3ff) == 0x04 { "zh-CN" } else { "en" }
    }
    #[cfg(not(windows))]
    {
        "zh-CN"
    }
}

/// 语言档位（zh-CN / system / en）→ 实际生效 locale。
pub fn effective_locale(language: &str) -> &'static str {
    match language {
        "en" => "en",
        "zh-CN" => "zh-CN",
        _ => system_locale(),
    }
}

/// 按生效 locale 取完整品牌名。
pub fn name_for(locale: &str) -> &'static str {
    if locale == "en" { APP_NAME_EN } else { APP_NAME }
}

/// 按生效 locale 取顶栏简称。
pub fn short_name_for(locale: &str) -> &'static str {
    if locale == "en" { APP_SHORT_EN } else { APP_SHORT_CN }
}

/// 按生效 locale 取一句话简介。
pub fn description_for(locale: &str) -> &'static str {
    if locale == "en" { APP_DESCRIPTION_EN } else { APP_DESCRIPTION }
}

/// 带版本号的窗口标题（例：`空谷 · Kmusic v0.2.0`）。
pub fn title() -> String {
    format!("{APP_NAME} v{APP_VERSION}")
}

/// 按生效 locale 取带版本号的窗口标题。
pub fn title_for(locale: &str) -> String {
    format!("{} v{APP_VERSION}", name_for(locale))
}

/// 带版本号的应用标识（例：`空谷 · Kmusic v0.2.0`），供 CLI / 日志等场景复用。
pub fn full_name() -> String {
    title()
}

/// 比较两个语义化版本号：`a < b` → `Ordering::Less`，相等 → `Equal`，`a > b` → `Greater`。
///
/// 解析规则：按 `.` 拆分取前 3 段（major/minor/patch），逐段按数字比较；
/// 缺失的段按 0 处理；非数字段按 0 处理（不因格式怪异而 panic）。
pub fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> (u32, u32, u32) {
        let mut it = s.split('.').map(|p| p.trim().parse::<u32>().unwrap_or(0));
        (
            it.next().unwrap_or(0),
            it.next().unwrap_or(0),
            it.next().unwrap_or(0),
        )
    };
    parse(a).cmp(&parse(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_contains_name_and_version() {
        let t = title();
        assert!(t.starts_with(APP_NAME));
        assert!(t.contains(APP_VERSION));
        assert!(t.contains('v'));
    }

    #[test]
    fn version_matches_cargo_package() {
        // 防止常量与 Cargo.toml 脱节：两者必须同为语义化版本号。
        let parts: Vec<&str> = APP_VERSION.split('.').collect();
        assert_eq!(parts.len(), 3, "版本号应为 MAJOR.MINOR.PATCH：{APP_VERSION}");
        for p in parts {
            assert!(p.chars().all(|c| c.is_ascii_digit()), "非法版本号：{APP_VERSION}");
        }
    }

    #[test]
    fn version_cmp_orders_semver() {
        use std::cmp::Ordering::*;
        assert_eq!(version_cmp("0.2.0", "0.2.0"), Equal);
        assert_eq!(version_cmp("0.2.0", "0.2.1"), Less);
        assert_eq!(version_cmp("0.3.0", "0.2.9"), Greater);
        assert_eq!(version_cmp("1.0.0", "0.99.99"), Greater);
        // 缺失/非法段按 0 处理，不 panic。
        assert_eq!(version_cmp("0.2", "0.2.0"), Equal);
        assert_eq!(version_cmp("0.2.x", "0.2.0"), Equal);
        assert_eq!(version_cmp("", "0.0.0"), Equal);
    }

    #[test]
    fn min_compatible_version_is_valid_and_not_above_current() {
        let parts: Vec<&str> = MIN_COMPATIBLE_VERSION.split('.').collect();
        assert_eq!(parts.len(), 3, "最低兼容版本应为 MAJOR.MINOR.PATCH：{MIN_COMPATIBLE_VERSION}");
        assert!(
            version_cmp(MIN_COMPATIBLE_VERSION, APP_VERSION) != std::cmp::Ordering::Greater,
            "最低兼容版本不应高于当前版本 {APP_VERSION}"
        );
    }
}
