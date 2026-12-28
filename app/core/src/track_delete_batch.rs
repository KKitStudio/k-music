//! v1.6.1：多选歌曲批量删除进回收站（逐条复用 `library::trash_track`）。
//! 不做不可逆删除；单条失败/不存在只记明细并跳过，不中断整批。

use rusqlite::Connection;
use serde::Serialize;

use crate::{config::Config, library, Result};

#[derive(Debug, Clone, Serialize)]
pub struct BatchDeleteReport {
    pub requested: usize,
    pub deleted: usize,
    pub skipped: usize,
    pub failed: usize,
    pub playlists_affected: u32,
    pub notes: Vec<String>,
}

/// 按 `local_ids[]` 去重后逐条移入曲库回收站。返回删除/跳过/失败统计与逐条明细。
pub fn delete_tracks_batch(
    cfg: &Config,
    conn: &Connection,
    local_ids: &[i64],
) -> Result<BatchDeleteReport> {
    let mut seen = std::collections::HashSet::new();
    let ids: Vec<i64> = local_ids
        .iter()
        .copied()
        .filter(|id| *id > 0 && seen.insert(*id))
        .collect();
    let mut rep = BatchDeleteReport {
        requested: ids.len(),
        deleted: 0,
        skipped: 0,
        failed: 0,
        playlists_affected: 0,
        notes: Vec::new(),
    };
    for id in ids {
        match library::trash_track(cfg, conn, id) {
            Ok(o) => {
                rep.deleted += 1;
                rep.playlists_affected += o.playlists_affected;
                let tail = if o.playlists_affected > 0 {
                    format!("，并从 {} 个播放列表移除", o.playlists_affected)
                } else {
                    String::new()
                };
                rep.notes.push(format!("已移入回收站「{}」{}", o.name, tail));
            }
            Err(e) => {
                let msg = e.to_string();
                if msg.contains("曲目不存在或已被删除") {
                    rep.skipped += 1;
                    rep.notes.push(format!("跳过 #{}：曲目不存在或已被删除", id));
                } else {
                    rep.failed += 1;
                    rep.notes.push(format!("删除「#{}」失败：{}", id, msg));
                }
            }
        }
    }
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_delete_reports_nonexistent_and_dedup() {
        let cfg = crate::config::default_config();
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE download_records (local_id INTEGER PRIMARY KEY, name TEXT, file_path TEXT);").unwrap();
        let rep = delete_tracks_batch(&cfg, &conn, &[999, 999, 0, -1, 1000]).unwrap();
        assert_eq!(rep.requested, 2);
        assert_eq!(rep.deleted, 0);
        assert_eq!(rep.skipped, 2);
        assert_eq!(rep.failed, 0);
        assert_eq!(rep.notes.len(), 2);
    }
}
