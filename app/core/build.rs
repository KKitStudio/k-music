// SPDX-License-Identifier: GPL-3.0-or-later
fn main() {
    // 编译期读取当前 git 短 hash，注入到 /api/about 的 commit 字段（与 exe 二进制绑定）。
    // 改了源码但没重编 exe 时 hash 仍是旧值，便于用户辨认「跑的是不是刚重建的那版」。
    // 失败（无 git / 非仓库 / git 不可用）回退 unknown，绝不让构建失败。
    let hash = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=KQK_GIT_HASH={}", hash);

    // HEAD 变化时重跑本脚本，保证下次构建拿到新 hash（git rev-parse --short 默认 7 位）。
    // 本文件位于 app/core，仓库根在 ../../，cargo 的 rerun-if-changed 相对 crate 根解析。
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=build.rs");
}
