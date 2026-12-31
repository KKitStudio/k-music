// SPDX-License-Identifier: GPL-3.0
//! v1.4.0 b 级「歌曲黑名单」：曲库级规则，键为归一化「歌名 + 歌手 + 专辑」。
//!
//! - 数据落盘 <曲库>/.mt/blacklist.json，与 trash/manifest.json、playstate.json 同级，
//!   随曲库切换而切换；**不随回收站 30 天自动清理 / 清空失效**。
//! - 规则键 = trim + to_lowercase 后的 (歌名, 歌手, 专辑)，NULL 与空串等价；
//!   与 duplicates::identity_key 独立，不牵动判重与自动替换口径。
//! - 右键「加入黑名单」= 建规则 + 把曲目移入回收站（reason=blacklist）；
//!   从回收站还原时无条件解除同键规则，实现「还原即放行」。
//! - 入库总闸 duplicates::finalize_with_hook_inner 与重复决策 apply_decisions*
//!   按此键静默拦截，保证「永不入库」。
//! - 主播放器侧 /api/audio/:id 与 playstate::validate 同样按此键拒绝；
//!   回收站 / 重复处理的私有试听走独立端点，不受影响。

use crate::config::Config;
use crate::Result;
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// 单条黑名单规则（展示快照 + 归一化键）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlacklistEntry {
    pub key: String,
    pub name: String,
    pub artist: String,
    pub album: String,
    /// 加入 / 最近一次重复加入的时刻（UNIX 毫秒）。
    pub created_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Store {
    #[serde(default)]
    entries: Vec<BlacklistEntry>,
}

fn store_path(cfg: &Config) -> PathBuf {
    cfg.paths.app_data.join("blacklist.json")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// 与 trash::MANIFEST_LOCK 同风格：所有 read-modify-write 在业务函数内短持锁。
static STORE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
fn store_lock() -> &'static Mutex<()> {
    STORE_LOCK.get_or_init(|| Mutex::new(()))
}

fn read_store(cfg: &Config) -> Store {
    match std::fs::read_to_string(store_path(cfg)) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => Store::default(),
    }
}

fn write_store(cfg: &Config, s: &Store) -> Result<()> {
    let p = store_path(cfg);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_string_pretty(s).context("序列化黑名单失败")?;
    std::fs::write(&p, body).context("写黑名单失败")?;
    Ok(())
}

fn norm(s: &str) -> String {
    s.trim().to_lowercase()
}

/// 归一化黑名单键：歌名 + 歌手 + 专辑（NULL 与空串等价）。
pub fn key(name: &str, artist: Option<&str>, album: Option<&str>) -> String {
    format!(
        "{}\u{1f}{}\u{1f}{}",
        norm(name),
        norm(artist.unwrap_or("")),
        norm(album.unwrap_or("")),
    )
}

/// 列出全部规则，按加入时间倒序。
pub fn list(cfg: &Config) -> Vec<BlacklistEntry> {
    let mut s = read_store(cfg);
    s.entries.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    s.entries
}

/// 按三元组判断是否在黑名单内。
pub fn contains(cfg: &Config, name: &str, artist: Option<&str>, album: Option<&str>) -> bool {
    contains_key(cfg, &key(name, artist, album))
}

/// 按归一化键判断是否在黑名单内。
pub fn contains_key(cfg: &Config, k: &str) -> bool {
    if k.is_empty() {
        return false;
    }
    read_store(cfg).entries.iter().any(|e| e.key == k)
}

/// 一次加载全部归一化规则键，供批量校验 / 导入在循环外取快照，
/// 避免对每个候选重复读盘并解析 `blacklist.json`。
/// 空键按 `contains_key` 口径过滤；坏文件沿用 `read_store` 的空黑名单兜底。
pub fn load_keys(cfg: &Config) -> HashSet<String> {
    read_store(cfg)
        .entries
        .into_iter()
        .map(|e| e.key)
        .filter(|k| !k.is_empty())
        .collect()
}

/// 幂等加入：同键不新增，只刷新加入时间与展示快照。
pub fn add(cfg: &Config, name: &str, artist: Option<&str>, album: Option<&str>) -> Result<BlacklistEntry> {
    let _guard = store_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut s = read_store(cfg);
    let k = key(name, artist, album);
    let entry = BlacklistEntry {
        key: k.clone(),
        name: name.trim().to_string(),
        artist: artist.unwrap_or("").trim().to_string(),
        album: album.unwrap_or("").trim().to_string(),
        created_at: now_ms(),
    };
    if let Some(existing) = s.entries.iter_mut().find(|e| e.key == k) {
        *existing = entry.clone();
    } else {
        s.entries.push(entry.clone());
    }
    write_store(cfg, &s)?;
    Ok(entry)
}

/// 解除单条规则，返回是否确实移除了一条。
pub fn remove(cfg: &Config, k: &str) -> Result<bool> {
    let _guard = store_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut s = read_store(cfg);
    let Some(pos) = s.entries.iter().position(|e| e.key == k) else {
        return Ok(false);
    };
    s.entries.remove(pos);
    write_store(cfg, &s)?;
    Ok(true)
}

/// 清空全部规则，返回移除条数。
pub fn clear(cfg: &Config) -> Result<usize> {
    let _guard = store_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut s = read_store(cfg);
    let n = s.entries.len();
    if n == 0 {
        return Ok(0);
    }
    s.entries.clear();
    write_store(cfg, &s)?;
    Ok(n)
}

/// 按回收站条目解除对应规则（还原回收站歌曲时无条件调用）。
pub fn remove_for_trash(cfg: &Config, entry: &crate::trash::TrashEntry) -> Result<bool> {
    remove(cfg, &key(&entry.name, entry.artist.as_deref(), entry.album.as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{self, LibrarySettings};

    fn test_cfg(tag: &str) -> (Config, std::path::PathBuf) {
        let base = std::env::temp_dir().join(format!("kqk-blacklist-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let lib: LibrarySettings = config::default_library_settings(&base);
        let app: config::AppSettings = toml::from_str("").unwrap();
        (Config::merge(&app, &lib), base)
    }

    #[test]
    fn key_normalizes_case_whitespace_and_null() {
        assert_eq!(key(" Faded ", Some(" Alan Walker "), Some(" Different World ")),
                   key("faded", Some("alan walker"), Some("different world")));
        assert_eq!(key("Song", None, None), key("song", Some(""), Some("")));
        assert_ne!(key("Song", Some("A"), Some("Album1")), key("Song", Some("A"), Some("Album2")));
        assert_ne!(key("Song", Some("A"), None), key("Song", Some("A"), Some("Album1")));
    }

    #[test]
    fn add_is_idempotent_and_refreshes_time() {
        let (cfg, base) = test_cfg("add");
        let e1 = add(&cfg, " Song ", Some("Artist"), Some("Album")).unwrap();
        let e2 = add(&cfg, "song", Some("ARTIST"), Some("album")).unwrap();
        assert_eq!(e1.key, e2.key);
        assert_eq!(list(&cfg).len(), 1, "同键重复加入不新增");
        assert!(e2.created_at >= e1.created_at);
        assert_eq!(e2.name, "song");
        assert!(contains(&cfg, "SONG", Some("artist"), Some("ALBUM")));
        assert!(!contains(&cfg, "SONG", Some("artist"), Some("OtherAlbum")));
        assert!(remove(&cfg, &e1.key).unwrap());
        assert!(!remove(&cfg, &e1.key).unwrap());
        assert!(!contains_key(&cfg, &e1.key));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn clear_removes_all_rules() {
        let (cfg, base) = test_cfg("clear");
        add(&cfg, "A", None, None).unwrap();
        add(&cfg, "B", Some("X"), Some("Y")).unwrap();
        assert_eq!(clear(&cfg).unwrap(), 2);
        assert_eq!(clear(&cfg).unwrap(), 0);
        assert!(list(&cfg).is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn load_keys_matches_contains_and_tolerates_bad_file() {
        let (cfg, base) = test_cfg("load_keys");
        let k1 = add(&cfg, "Banned", Some("Artist"), Some("Album")).unwrap().key;
        let k2 = add(&cfg, "Other", None, None).unwrap().key;
        let keys = load_keys(&cfg);
        assert_eq!(keys.len(), 2);
        assert!(keys.contains(&k1) && keys.contains(&k2));
        assert!(!keys.contains(&key("Allowed", Some("Artist"), None)));
        assert_eq!(keys.contains(&k1), contains_key(&cfg, &k1));
        // 空键与 contains_key 口径一致（恒不命中）。
        assert!(!keys.contains(""));
        // 坏 JSON 沿用空黑名单兜底，不 panic。
        std::fs::write(store_path(&cfg), "{not valid json").unwrap();
        assert!(load_keys(&cfg).is_empty());
        assert!(!contains_key(&cfg, &k1));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rules_are_library_level() {
        let (cfg1, base1) = test_cfg("lib1");
        let (cfg2, base2) = test_cfg("lib2");
        add(&cfg1, "OnlyInLib1", Some("A"), None).unwrap();
        assert!(!contains(&cfg2, "OnlyInLib1", Some("A"), None));
        let _ = std::fs::remove_dir_all(&base1);
        let _ = std::fs::remove_dir_all(&base2);
    }
}
