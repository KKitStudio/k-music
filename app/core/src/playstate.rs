// SPDX-License-Identifier: GPL-3.0
//! 播放状态持久化（FR-18）：`<曲库根>/.mt/playstate.json`。
//!
//! - 普通 JSON 文件，**非 TOML、非关系表**；换曲库即换文件，队列不跨曲库串味。
//! - DB（`download_records`）仍是曲目唯一权威源。读取时逐个校验队列里的 `local_id`，
//!   任一失效即丢弃整份队列并删除文件（规格：id 失效则丢弃队列）。
//! - 只在切歌 / 暂停 / 退出时写盘，不做定时落盘；写盘用「临时文件 + rename」保证不写坏。

use crate::Result;
use crate::blacklist;
use crate::config::Config;
use anyhow::bail;
use rusqlite::{Connection, params, params_from_iter};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

const FILE_NAME: &str = "playstate.json";
// v1.0.0：播放态写串行化 + 唯一 tmp——快速切歌/暂停时多个 POST 不得争用同一 .tmp 互踩。
static WRITE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
fn write_lock() -> &'static Mutex<()> { WRITE_LOCK.get_or_init(|| Mutex::new(())) }
/// 队列最大长度（v1.7.10 起 auto_playlist_count 上限 99，仍被 5000 覆盖；有名列表全量可能更长）。
const MAX_QUEUE_LEN: usize = 5000;
// v1.7.6：批量校验 SQL 每批参数数（远低于 SQLite 默认 32766 上限）。
const VALIDATE_SQL_BATCH: usize = 500;
const VALIDATE_SQL_PREFIX: &str = "SELECT local_id, name, artist, album FROM download_records \
     WHERE COALESCE(unavailable,0)=0 AND local_id IN (";

pub fn state_path(cfg: &Config) -> PathBuf {
    cfg.paths.app_data.join(FILE_NAME)
}

/// 校验播放状态：queue 必须是正整数 id 数组、index 落在范围内，且每个 id 仍在曲库里、
/// 且未被标记为不可访问（v0.17.7：失效曲目不恢复进播放队列，避免一开机就播不动）。
pub fn validate(cfg: &Config, conn: &Connection, state: &Value) -> bool {
    let queue = match state.get("queue").and_then(|v| v.as_array()) {
        Some(q) => q,
        None => return false,
    };
    if queue.is_empty() || queue.len() > MAX_QUEUE_LEN {
        return false;
    }
    let mut ids = Vec::with_capacity(queue.len());
    for v in queue {
        match v.as_i64() {
            Some(i) if i > 0 => ids.push(i),
            _ => return false,
        }
    }
    // v1.7.6：分批批量查回有效曲目元数据 + 黑名单键一次加载，
    // 替代逐 id 单行 SQL 与逐条读 blacklist.json（原为 O(N) 次读盘）。
    let unique: Vec<i64> = ids.iter().copied().collect::<HashSet<_>>().into_iter().collect();
    let mut valid: HashMap<i64, (Option<String>, Option<String>, Option<String>)> = HashMap::new();
    let mut sql = String::with_capacity(VALIDATE_SQL_PREFIX.len() + VALIDATE_SQL_BATCH * 3);
    for chunk in unique.chunks(VALIDATE_SQL_BATCH) {
        sql.clear();
        sql.push_str(VALIDATE_SQL_PREFIX);
        sql.push_str(&vec!["?"; chunk.len()].join(","));
        sql.push(')');
        let mut stmt = match conn.prepare(&sql) {
            Ok(s) => s,
            Err(_) => return false,
        };
        let rows = match stmt.query_map(params_from_iter(chunk.iter()), |r| {
            Ok((r.get::<_, i64>(0)?, (r.get(1)?, r.get(2)?, r.get(3)?)))
        }) {
            Ok(it) => it,
            Err(_) => return false,
        };
        for row in rows {
            match row {
                Ok((id, meta)) => { valid.insert(id, meta); }
                Err(_) => return false,
            }
        }
    }
    // v1.4.0：黑名单曲目不恢复进播放队列（任一失效 id 仍按既有语义丢弃整份队列）。
    let keys = blacklist::load_keys(cfg);
    for id in &ids {
        let Some((name, artist, album)) = valid.get(id) else {
            return false;
        };
        let k = blacklist::key(name.as_deref().unwrap_or(""), artist.as_deref(), album.as_deref());
        if keys.contains(&k) {
            return false;
        }
    }
    let idx = match state.get("index").and_then(|v| v.as_u64()) {
        Some(i) => i as usize,
        None => return false,
    };
    idx < queue.len()
}

fn save_to(path: &Path, cfg: &Config, conn: &Connection, state: &Value) -> Result<()> {
    if !validate(cfg, conn, state) {
        bail!("播放状态无效（队列为空、id 失效或 index 越界）");
    }
    let _guard = write_lock().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("json.{}.{}.tmp", std::process::id(), seq));
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(serde_json::to_string_pretty(state)?.as_bytes())?;
        f.sync_all()?;
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

fn load_from(path: &Path, cfg: &Config, conn: &Connection) -> Option<Value> {
    let _guard = write_lock().lock().unwrap_or_else(|e| e.into_inner());
    let text = std::fs::read_to_string(path).ok()?;
    let state: Value = serde_json::from_str(&text).ok()?;
    if !validate(cfg, conn, &state) {
        // 曲目已被清理 / 换过曲库 → 丢弃，避免恢复出一个播不动的队列。
        let _ = std::fs::remove_file(path);
        return None;
    }
    Some(state)
}

pub fn save(cfg: &Config, conn: &Connection, state: &Value) -> Result<()> {
    save_to(&state_path(cfg), cfg, conn, state)
}

pub fn load(cfg: &Config, conn: &Connection) -> Option<Value> {
    load_from(&state_path(cfg), cfg, conn)
}

/// 清空播放状态（用户点「清空队列」或队列被丢弃时）。
pub fn clear(cfg: &Config) -> Result<()> {
    let _guard = write_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = state_path(cfg);
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_cfg() -> Config {
        // v1.4.3：黑名单规则按曲库落盘，两个测试并行跑时不能共用临时曲库目录。
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!("mt_playstate_bl_{}_{}", std::process::id(), seq));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let lib: crate::config::LibrarySettings = crate::config::default_library_settings(&base);
        let app: crate::config::AppSettings = toml::from_str("").unwrap();
        Config::merge(&app, &lib)
    }

    fn conn_with(ids: &[i64]) -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE download_records(local_id INTEGER PRIMARY KEY, status TEXT, file_path TEXT,
             name TEXT, artist TEXT, album TEXT, unavailable INTEGER DEFAULT 0);",
        )
        .unwrap();
        for id in ids {
            c.execute(
                "INSERT INTO download_records(local_id,status,file_path,name,artist,album,unavailable) \
                 VALUES(?1,'downloaded','x','Song','Artist','Album',0)",
                params![id],
            )
            .unwrap();
        }
        c
    }

    #[test]
    fn validate_rejects_missing_ids_and_bad_shape() {
        let cfg = test_cfg();
        let c = conn_with(&[1, 2, 3]);
        assert!(validate(&cfg, &c, &json!({ "queue": [1, 2, 3], "index": 1 })));
        assert!(!validate(&cfg, &c, &json!({ "queue": [1, 99], "index": 0 })), "失效 id 应拒绝");
        assert!(!validate(&cfg, &c, &json!({ "queue": [], "index": 0 })), "空队列应拒绝");
        assert!(!validate(&cfg, &c, &json!({ "queue": [1, 2], "index": 5 })), "越界 index 应拒绝");
        assert!(!validate(&cfg, &c, &json!({ "queue": "oops", "index": 0 })), "坏结构应拒绝");
        assert!(!validate(&cfg, &c, &json!({ "queue": [0], "index": 0 })), "非正 id 应拒绝");
        blacklist::add(&cfg, "Song", Some("Artist"), Some("Album")).unwrap();
        assert!(!validate(&cfg, &c, &json!({ "queue": [1, 2], "index": 0 })), "黑名单曲目应拒绝");
        let _ = std::fs::remove_dir_all(&cfg.paths.app_data);
    }

    #[test]
    fn validate_batches_over_sql_limit_and_checks_blacklist_once() {
        let cfg = test_cfg();
        let all: Vec<i64> = (1..=1051).collect();
        let c = conn_with(&all);
        let queue: Vec<Value> = all.iter().map(|&i| json!(i)).collect();
        let st = json!({ "queue": queue, "index": 700 });
        assert!(validate(&cfg, &c, &st), "跨 3 批均应校验通过");
        c.execute("UPDATE download_records SET unavailable=1 WHERE local_id=750", [])
            .unwrap();
        assert!(!validate(&cfg, &c, &st), "跨批不可访问曲目应拒绝整份队列");
        c.execute("UPDATE download_records SET unavailable=0 WHERE local_id=750", [])
            .unwrap();
        blacklist::add(&cfg, "Song", Some("Artist"), Some("Album")).unwrap();
        assert!(!validate(&cfg, &c, &st), "黑名单批量命中应拒绝整份队列");
        let _ = std::fs::remove_dir_all(&cfg.paths.app_data);
    }

    #[test]
    fn save_load_roundtrip_and_invalidation() {
        let dir = std::env::temp_dir().join(format!("mt_playstate_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("playstate.json");
        let _ = std::fs::remove_file(&path);
        let c = conn_with(&[1, 2, 3]);
        let st = json!({
            "queue": [1, 2, 3], "index": 1, "n": 20,
            "source": "library", "title": "全部曲库", "shuffle": false, "repeat": true,
        });
        let cfg = test_cfg();
        save_to(&path, &cfg, &c, &st).unwrap();
        let back = load_from(&path, &cfg, &c).unwrap();
        assert_eq!(back["index"], 1);
        assert_eq!(back["queue"], json!([1, 2, 3]));

        // 曲目 2 从曲库消失 → 整份队列丢弃且文件被删。
        let c2 = conn_with(&[1, 3]);
        assert!(load_from(&path, &cfg, &c2).is_none(), "失效 id 应导致队列被丢弃");
        assert!(!path.exists(), "失效状态文件应被清理");
        assert!(save_to(&path, &cfg, &c2, &st).is_err(), "不允许写入含失效 id 的状态");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&cfg.paths.app_data);
    }
}
