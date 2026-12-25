// SPDX-License-Identifier: GPL-3.0-or-later
//
// This file is part of TeleMatrix, licensed under the GNU GPL version 3
// or later, with an OpenSSL linking exception. See the LICENSE and LEGAL
// files in the project root for full terms.

use anyhow::{anyhow, Result};
use rusqlite::{params, Connection};
use std::path::Path;
use std::sync::{Arc, Mutex};
use tracing::warn;

/// FTS5 search index for E2EE room messages.
///
/// The index is always persisted through SQLCipher. If SQLCipher is not linked,
/// opening the index fails instead of falling back to plaintext or memory-only
/// storage.
pub struct SearchIndex {
    conn: Connection,
    pub(crate) writer: IndexWriter,
}

#[derive(Clone)]
pub(crate) struct IndexWriter(Arc<Mutex<Option<Connection>>>);

impl Drop for SearchIndex {
    fn drop(&mut self) {
        // Revoke queued writers and close both handles before a wipe or logout.
        self.writer
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
    }
}

pub struct SearchHit {
    pub event_id: String,
    pub room_id: String,
    pub sender_id: String,
    pub sender_name: String,
    pub body: String,
    pub timestamp: i64,
}

type IndexRow = (String, String, String, String, String, i64);

pub(crate) fn media_search_text(filename: &str, caption: Option<&str>) -> String {
    match caption.filter(|s| !s.trim().is_empty() && *s != filename) {
        Some(text) if !filename.is_empty() => format!("{text} · {filename}"),
        Some(text) => text.to_owned(),
        None => filename.to_owned(),
    }
}

impl SearchIndex {
    /// Open or create the SQLCipher-encrypted search index database.
    pub fn open(data_dir: &Path, key_material: Option<&str>) -> Result<Self> {
        std::fs::create_dir_all(data_dir)?;
        let db_path = data_dir.join("search_index.db");
        let key_material = key_material
            .filter(|value| !value.is_empty())
            .ok_or_else(|| anyhow!("missing E2EE search index key material"))?;

        let connect =
            || crate::encrypted_sqlite::open(&db_path, b"telematrix-search-index-v1", key_material);
        let init = || -> Result<Connection> {
            let conn = connect()?;
            let mode: String = conn.query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))?;
            anyhow::ensure!(
                mode.eq_ignore_ascii_case("wal"),
                "Search database requires WAL"
            );
            conn.execute_batch("PRAGMA synchronous=FULL; PRAGMA temp_store=MEMORY;")?;
            Self::init_schema(&conn)?;
            Ok(conn)
        };
        let writer = match init() {
            Ok(conn) => conn,
            Err(e)
                if matches!(
                    e.downcast_ref::<rusqlite::Error>()
                        .and_then(|e| e.sqlite_error_code()),
                    Some(rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt)
                ) =>
            {
                warn!("Rebuilding unreadable search index");
                crate::encrypted_sqlite::delete_database_files(&db_path)?;
                init()?
            }
            Err(e) => return Err(e),
        };
        let conn = connect()?;
        conn.execute_batch("PRAGMA query_only=ON; PRAGMA temp_store=MEMORY;")?;
        Ok(Self {
            conn,
            writer: IndexWriter(Arc::new(Mutex::new(Some(writer)))),
        })
    }

    fn init_schema(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS redactions (
                room_id TEXT NOT NULL,
                event_id TEXT NOT NULL,
                PRIMARY KEY(room_id, event_id)
            ) WITHOUT ROWID;
            CREATE TABLE IF NOT EXISTS messages (
                event_id TEXT PRIMARY KEY,
                room_id TEXT NOT NULL,
                sender_id TEXT NOT NULL,
                sender_name TEXT NOT NULL,
                body TEXT NOT NULL,
                timestamp INTEGER NOT NULL
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
                body,
                content='messages',
                content_rowid='rowid'
            );

            -- Triggers to keep FTS index in sync.
            CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
                INSERT INTO messages_fts(rowid, body) VALUES (new.rowid, new.body);
            END;
            CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
                INSERT INTO messages_fts(messages_fts, rowid, body) VALUES('delete', old.rowid, old.body);
            END;
            CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE ON messages BEGIN
                INSERT INTO messages_fts(messages_fts, rowid, body) VALUES('delete', old.rowid, old.body);
                INSERT INTO messages_fts(rowid, body) VALUES (new.rowid, new.body);
            END;

            CREATE INDEX IF NOT EXISTS idx_messages_room ON messages(room_id);

            CREATE TABLE IF NOT EXISTS backfill_checkpoints (
                room_id TEXT PRIMARY KEY,
                prev_batch TEXT,
                is_done INTEGER NOT NULL DEFAULT 0
            );
        ",
        )?;
        // Older indexes contain transaction IDs and stale redacted bodies.
        let version = conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))?;
        if version == 0 {
            conn.execute_batch(
                "BEGIN IMMEDIATE;
                DELETE FROM messages;
                DELETE FROM backfill_checkpoints;
                INSERT INTO messages_fts(messages_fts) VALUES('rebuild');
                PRAGMA user_version=2;
                COMMIT;",
            )?;
        } else if version == 1 {
            // Revisit old pages once for media. Keep indexed edits and redaction markers.
            conn.execute_batch(
                "BEGIN IMMEDIATE;
                DELETE FROM backfill_checkpoints;
                PRAGMA user_version=2;
                COMMIT;",
            )?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn index_batch(&self, messages: &[IndexRow]) -> Result<()> {
        self.apply(messages, &[], false)
    }

    #[cfg(test)]
    fn apply(&self, rows: &[IndexRow], removed: &[(String, String)], history: bool) -> Result<()> {
        self.writer.apply(rows, removed, history, None)
    }

    pub(crate) async fn redact(
        index: std::sync::Arc<std::sync::Mutex<Option<Self>>>,
        room: String,
        id: String,
    ) -> Result<()> {
        tokio::task::spawn_blocking(move || {
            let writer = index
                .lock()
                .map_err(|_| anyhow!("search index unavailable"))?
                .as_ref()
                .map(|idx| idx.writer.clone());
            if let Some(writer) = writer {
                writer.apply(&[], &[(room, id)], false, None)?;
            }
            Ok(())
        })
        .await?
    }

    pub fn search_global(
        &self,
        query: &str,
        sender_id: Option<&str>,
        before: Option<(i64, &str)>,
        limit: usize,
    ) -> Result<Vec<SearchHit>> {
        self.search_recent(query, None, sender_id, before, limit)
    }

    pub(crate) fn search_room(
        &self,
        query: &str,
        room_id: &str,
        sender_id: Option<&str>,
        before: Option<(i64, &str)>,
        limit: usize,
    ) -> Result<(Vec<SearchHit>, u32)> {
        let hits = self.search_recent(query, Some(room_id), sender_id, before, limit)?;
        let total = if query.trim().is_empty() {
            0
        } else {
            self.count_matches(&Self::build_fts_query(query), Some(room_id), sender_id)?
        };
        Ok((hits, total))
    }

    /// `before` is an exclusive upper bound `(timestamp, event_id)` for keyset
    /// pagination: pass `None` for the first page, then the last returned hit's
    /// `(timestamp, event_id)` for each subsequent page. Keyset (rather than
    /// LIMIT/OFFSET) means newly indexed messages can't shift rows across page
    /// boundaries and cause drops or duplicates.
    fn search_recent(
        &self,
        query: &str,
        room_id: Option<&str>,
        sender_id: Option<&str>,
        before: Option<(i64, &str)>,
        limit: usize,
    ) -> Result<Vec<SearchHit>> {
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }

        let fts_query = Self::build_fts_query(query);

        let mut sql = String::from(
            "SELECT m.event_id, m.room_id, m.sender_id, m.sender_name, m.body, m.timestamp
             FROM messages m
             JOIN messages_fts ON messages_fts.rowid = m.rowid
             WHERE messages_fts MATCH ?1",
        );
        let mut param_values: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
        param_values.push(Box::new(fts_query.clone()));

        if let Some(rid) = room_id {
            sql += " AND m.room_id = ?2";
            param_values.push(Box::new(rid.to_string()));
        }
        if let Some(sid) = sender_id {
            let idx = param_values.len() + 1;
            sql.push_str(&format!(" AND m.sender_id = ?{idx}"));
            param_values.push(Box::new(sid.to_string()));
        }
        if let Some((ts, ev)) = before {
            // Keyset upper bound (exclusive): rows strictly older than (ts, ev) in
            // (timestamp DESC, event_id DESC) order. ?ts is referenced twice.
            let ts_idx = param_values.len() + 1;
            let ev_idx = param_values.len() + 2;
            sql.push_str(&format!(
                " AND (m.timestamp < ?{ts_idx} \
                   OR (m.timestamp = ?{ts_idx} AND m.event_id < ?{ev_idx}))"
            ));
            param_values.push(Box::new(ts));
            param_values.push(Box::new(ev.to_string()));
        }

        sql += " ORDER BY m.timestamp DESC, m.event_id DESC";
        sql.push_str(&format!(" LIMIT {limit}"));

        let mut stmt = self.conn.prepare(&sql)?;
        let params_ref: Vec<&dyn rusqlite::types::ToSql> =
            param_values.iter().map(|p| p.as_ref()).collect();
        let hits = stmt
            .query_map(params_ref.as_slice(), |row| {
                Ok(SearchHit {
                    event_id: row.get(0)?,
                    room_id: row.get(1)?,
                    sender_id: row.get(2)?,
                    sender_name: row.get(3)?,
                    body: row.get(4)?,
                    timestamp: row.get(5)?,
                })
            })?
            .filter_map(|r| r.ok())
            .collect();

        Ok(hits)
    }

    /// Total number of matches across all rooms (for `total_approx` reporting).
    pub fn count_global(&self, query: &str, sender_id: Option<&str>) -> Result<u32> {
        if query.trim().is_empty() {
            return Ok(0);
        }
        let fts_query = Self::build_fts_query(query);
        self.count_matches(&fts_query, None, sender_id)
    }

    fn count_matches(
        &self,
        fts_query: &str,
        room_id: Option<&str>,
        sender_id: Option<&str>,
    ) -> Result<u32> {
        let mut sql = String::from(
            "SELECT COUNT(*) FROM messages m
             JOIN messages_fts ON messages_fts.rowid = m.rowid
             WHERE messages_fts MATCH ?1",
        );
        let mut param_values: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
        param_values.push(Box::new(fts_query.to_string()));

        if let Some(rid) = room_id {
            sql += " AND m.room_id = ?2";
            param_values.push(Box::new(rid.to_string()));
        }
        if let Some(sid) = sender_id {
            let idx = param_values.len() + 1;
            sql.push_str(&format!(" AND m.sender_id = ?{idx}"));
            param_values.push(Box::new(sid.to_string()));
        }

        let params_ref: Vec<&dyn rusqlite::types::ToSql> =
            param_values.iter().map(|p| p.as_ref()).collect();
        let count: u32 = self
            .conn
            .query_row(&sql, params_ref.as_slice(), |row| row.get(0))?;
        Ok(count)
    }

    /// Build FTS5-compatible query from user input.
    /// Wraps each word in quotes for exact token matching with prefix support.
    fn build_fts_query(query: &str) -> String {
        query
            .split_whitespace()
            .map(|word| {
                // Escape double quotes in the word.
                let escaped = word.replace('"', "\"\"");
                format!("\"{escaped}\"*")
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Get the pagination token for backfill in a room (None = start from latest).
    pub fn get_backfill_checkpoint(&self, room_id: &str) -> Result<Option<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT prev_batch FROM backfill_checkpoints WHERE room_id = ?1 AND is_done = 0",
        )?;
        let token = stmt
            .query_row(params![room_id], |row| row.get::<_, String>(0))
            .ok();
        Ok(token)
    }

    #[cfg(test)]
    fn mark_backfill_done(&self, room: &str) -> Result<()> {
        self.writer.apply(&[], &[], true, Some((room, None)))
    }

    /// Check if backfill is already complete for a room.
    pub fn is_backfill_done(&self, room_id: &str) -> Result<bool> {
        let done: bool = self
            .conn
            .query_row(
                "SELECT is_done FROM backfill_checkpoints WHERE room_id = ?1",
                params![room_id],
                |row| row.get(0),
            )
            .unwrap_or(false);
        Ok(done)
    }

    pub fn clear_all(&self) -> Result<()> {
        let guard = self
            .writer
            .0
            .lock()
            .map_err(|_| anyhow!("Index writer unavailable"))?;
        guard
            .as_ref()
            .ok_or_else(|| anyhow!("Index closed"))?
            .execute_batch(
                "BEGIN IMMEDIATE; DELETE FROM messages; DELETE FROM backfill_checkpoints;
             INSERT INTO messages_fts(messages_fts) VALUES('rebuild'); COMMIT;",
            )?;
        Ok(())
    }
}

impl IndexWriter {
    pub(crate) fn apply(
        &self,
        messages: &[IndexRow],
        removed: &[(String, String)],
        history: bool,
        checkpoint: Option<(&str, Option<&str>)>,
    ) -> Result<()> {
        let guard = self
            .0
            .lock()
            .map_err(|_| anyhow!("Index writer unavailable"))?;
        let conn = guard.as_ref().ok_or_else(|| anyhow!("Index closed"))?;
        let tx = conn.unchecked_transaction()?;
        {
            let mut mark = tx.prepare_cached("INSERT OR IGNORE INTO redactions VALUES (?1, ?2)")?;
            let mut delete =
                tx.prepare_cached("DELETE FROM messages WHERE room_id=?1 AND event_id=?2")?;
            for (room, id) in removed {
                mark.execute(params![room, id])?;
                delete.execute(params![room, id])?;
            }
            // Never replace live edits with older pages or resurrect redactions.
            let mut write = tx.prepare_cached(
                "INSERT INTO messages
                (event_id,room_id,sender_id,sender_name,body,timestamp)
                SELECT ?1,?2,?3,?4,?5,?6 WHERE NOT EXISTS
                (SELECT 1 FROM redactions WHERE room_id=?2 AND event_id=?1)
                ON CONFLICT(event_id) DO UPDATE SET body=excluded.body,
                    sender_name=excluded.sender_name, timestamp=excluded.timestamp
                WHERE NOT ?7 AND messages.room_id=excluded.room_id
                    AND messages.sender_id=excluded.sender_id",
            )?;
            for (id, room, sender, name, body, ts) in messages {
                if id.starts_with('$') && !id.starts_with("$tm-") {
                    write.execute(params![id, room, sender, name, body, ts, history])?;
                }
            }
        }
        if let Some((room, next)) = checkpoint {
            tx.execute("INSERT OR REPLACE INTO backfill_checkpoints (room_id, prev_batch, is_done) VALUES (?1, ?2, ?3)",
                params![room, next.unwrap_or_default(), next.is_none()])?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn linked_sqlite_has_sqlcipher() {
        crate::encrypted_sqlite::require_sqlcipher_available()
            .expect("E2EE search persistence requires rusqlite bundled-sqlcipher support");
    }

    fn test_index(name: &str) -> (SearchIndex, PathBuf) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "telematrix-search-index-{name}-{}-{nanos}",
            std::process::id()
        ));
        let idx = SearchIndex::open(&dir, Some("test-key-material")).expect("open index");
        (idx, dir)
    }

    /// (event_id, room_id, sender_id, sender_name, body, timestamp)
    fn msg(
        event_id: &str,
        room_id: &str,
        sender: &str,
        ts: i64,
    ) -> (String, String, String, String, String, i64) {
        (
            event_id.to_string(),
            room_id.to_string(),
            sender.to_string(),
            sender.to_string(),
            "hello world".to_string(),
            ts,
        )
    }

    #[test]
    fn search_reads_committed_rows_while_writer_is_busy() {
        let (idx, _dir) = test_index("busy");
        idx.index_batch(&[msg("$a", "!r:s", "@me:s", 1)]).unwrap();
        let writer = idx.writer.clone();
        let guard = writer.0.lock().unwrap();
        let tx = guard.as_ref().unwrap().unchecked_transaction().unwrap();
        tx.execute("DELETE FROM messages", []).unwrap();
        let now = std::time::Instant::now();
        assert_eq!(
            idx.search_room("hello", "!r:s", None, None, 50)
                .unwrap()
                .0
                .len(),
            1
        );
        assert_eq!(idx.search_global("hello", None, None, 50).unwrap().len(), 1);
        eprintln!("WAL search pair {:?}", now.elapsed());
        tx.commit().unwrap();
        drop(guard);
        assert_eq!(idx.count_global("hello", None).unwrap(), 0);
        drop(idx);
        assert!(writer.apply(&[], &[], true, Some(("!r:s", None))).is_err());
    }

    #[test]
    fn failed_batch_does_not_advance_history() {
        let (idx, _dir) = test_index("atomic");
        idx.writer
            .apply(&[], &[], true, Some(("!r:s", Some("next"))))
            .unwrap();
        idx.writer.0.lock().unwrap().as_ref().unwrap().execute_batch(
            "CREATE TRIGGER reject_insert BEFORE INSERT ON messages BEGIN SELECT RAISE(ABORT, 'fail'); END;").unwrap();
        assert!(idx
            .writer
            .apply(
                &[msg("$a", "!r:s", "@me:s", 1)],
                &[],
                true,
                Some(("!r:s", None))
            )
            .is_err());
        assert_eq!(
            idx.get_backfill_checkpoint("!r:s").unwrap().as_deref(),
            Some("next")
        );
    }

    #[test]
    fn deleted_text_stays_hidden_after_restart_and_stale_backfill() {
        let (idx, dir) = test_index("redact");
        let row = msg("$event", "!r:s", "@me:s", 100);
        idx.index_batch(&[
            row.clone(),
            msg("tx1", "!r:s", "@me:s", 100),
            msg("$tm-1", "!r:s", "@me:s", 100),
        ])
        .unwrap();
        assert_eq!(idx.count_global("hello", None).unwrap(), 1);
        idx.apply(&[], &[("!other:s".into(), "$event".into())], false)
            .unwrap();
        assert_eq!(idx.count_global("hello", None).unwrap(), 1);
        idx.apply(&[], &[("!r:s".into(), "$event".into())], false)
            .unwrap();
        drop(idx);
        let idx = SearchIndex::open(&dir, Some("test-key-material")).unwrap();
        idx.apply(std::slice::from_ref(&row), &[], true).unwrap();
        idx.index_batch(&[row]).unwrap();
        assert_eq!(idx.count_global("hello", None).unwrap(), 0);
    }

    #[test]
    fn history_cannot_overwrite_edit_and_legacy_index_is_reset_once() {
        let (idx, dir) = test_index("legacy");
        let row = msg("$event", "!r:s", "@me:s", 100);
        let mut edit = row.clone();
        edit.4 = "changed".into();
        idx.index_batch(std::slice::from_ref(&row)).unwrap();
        idx.index_batch(&[edit]).unwrap();
        idx.apply(&[row], &[], true).unwrap();
        assert_eq!(idx.count_global("hello", None).unwrap(), 0);
        assert_eq!(idx.count_global("changed", None).unwrap(), 1);
        idx.mark_backfill_done("!r:s").unwrap();
        idx.writer
            .0
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .execute_batch("PRAGMA user_version=0")
            .unwrap();
        drop(idx);
        let idx = SearchIndex::open(&dir, Some("test-key-material")).unwrap();
        assert_eq!(idx.count_global("changed", None).unwrap(), 0);
        assert!(!idx.is_backfill_done("!r:s").unwrap());
    }

    #[test]
    fn media_search_preserves_text_and_revisits_old_history_once() {
        let (idx, dir) = test_index("media");
        let mut row = msg("$media", "!r:s", "@me:s", 100);
        row.4 = media_search_text("qa25.txt", Some("Поездка в горы"));
        idx.index_batch(&[row]).unwrap();
        idx.mark_backfill_done("!r:s").unwrap();
        idx.writer
            .0
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .execute_batch("PRAGMA user_version=1")
            .unwrap();
        drop(idx);
        let idx = SearchIndex::open(&dir, Some("test-key-material")).unwrap();
        assert!(!idx.is_backfill_done("!r:s").unwrap());
        assert_eq!(idx.count_global("поезд", None).unwrap(), 1);
        assert_eq!(idx.count_global("qa25", None).unwrap(), 1);
        assert_eq!(media_search_text("qa25.txt", Some("qa25.txt")), "qa25.txt");
        idx.mark_backfill_done("!r:s").unwrap();
        drop(idx);
        let idx = SearchIndex::open(&dir, Some("test-key-material")).unwrap();
        assert!(idx.is_backfill_done("!r:s").unwrap());
    }

    #[test]
    fn encrypted_room_pages_are_scoped_stable_and_search_russian_prefixes() {
        let (idx, _dir) = test_index("room-pages");
        let mut rows: Vec<_> = (0..103)
            .map(|i| msg(&format!("$id{i:03}"), "!room:s", "@me:s", i / 3))
            .collect();
        rows.push(msg("$other", "!other:s", "@me:s", 120));
        rows.push(msg("$sender", "!room:s", "@other:s", 120));
        for row in &mut rows {
            row.4 = "Проверка поиска".into();
        }
        idx.index_batch(&rows).unwrap();
        let mut cursor: Option<(i64, String)> = None;
        let mut ids = Vec::new();
        loop {
            let (page, total) = idx
                .search_room(
                    "пров пои",
                    "!room:s",
                    Some("@me:s"),
                    cursor.as_ref().map(|(ts, id)| (*ts, id.as_str())),
                    50,
                )
                .unwrap();
            assert_eq!(total, 103);
            let Some(last) = page.last() else {
                break;
            };
            cursor = Some((last.timestamp, last.event_id.clone()));
            ids.extend(page.into_iter().map(|hit| hit.event_id));
            assert!(ids.len() <= 103);
        }
        assert_eq!(
            ids,
            (0..103)
                .rev()
                .map(|i| format!("$id{i:03}"))
                .collect::<Vec<_>>()
        );
        assert_eq!(idx.count_global("пров", None).unwrap(), 105);
    }

    #[test]
    fn search_global_orders_by_recency_desc() {
        let (idx, dir) = test_index("recency");
        idx.index_batch(&[
            msg("$e1", "!r:s", "@a:s", 100),
            msg("$e3", "!r:s", "@a:s", 300),
            msg("$e2", "!r:s", "@a:s", 200),
        ])
        .unwrap();

        let hits = idx.search_global("hello", None, None, 10).unwrap();
        let ids: Vec<&str> = hits.iter().map(|h| h.event_id.as_str()).collect();
        assert_eq!(ids, vec!["$e3", "$e2", "$e1"]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_global_keyset_pagination_has_no_gaps_or_overlap() {
        let (idx, dir) = test_index("keyset");
        idx.index_batch(&[
            msg("$e1", "!r:s", "@a:s", 100),
            msg("$e2", "!r:s", "@a:s", 200),
            msg("$e3", "!r:s", "@a:s", 300),
        ])
        .unwrap();

        let page1 = idx.search_global("hello", None, None, 2).unwrap();
        let ids1: Vec<&str> = page1.iter().map(|h| h.event_id.as_str()).collect();
        assert_eq!(ids1, vec!["$e3", "$e2"]);

        let last = page1.last().unwrap();
        let page2 = idx
            .search_global("hello", None, Some((last.timestamp, &last.event_id)), 2)
            .unwrap();
        let ids2: Vec<&str> = page2.iter().map(|h| h.event_id.as_str()).collect();
        assert_eq!(ids2, vec!["$e1"]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_global_breaks_timestamp_ties_by_event_id() {
        let (idx, dir) = test_index("ties");
        // Two messages share a timestamp; keyset must page through both exactly once.
        idx.index_batch(&[
            msg("$a", "!r:s", "@a:s", 500),
            msg("$b", "!r:s", "@a:s", 500),
        ])
        .unwrap();

        let page1 = idx.search_global("hello", None, None, 1).unwrap();
        assert_eq!(page1.len(), 1);
        // event_id DESC tie-break => "$b" before "$a".
        assert_eq!(page1[0].event_id, "$b");

        let last = &page1[0];
        let page2 = idx
            .search_global("hello", None, Some((last.timestamp, &last.event_id)), 1)
            .unwrap();
        assert_eq!(page2.len(), 1);
        assert_eq!(page2[0].event_id, "$a");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_global_filters_by_sender() {
        let (idx, dir) = test_index("sender");
        idx.index_batch(&[
            msg("$e1", "!r:s", "@a:s", 100),
            msg("$e2", "!r:s", "@b:s", 200),
        ])
        .unwrap();

        let hits = idx.search_global("hello", Some("@a:s"), None, 10).unwrap();
        let ids: Vec<&str> = hits.iter().map(|h| h.event_id.as_str()).collect();
        assert_eq!(ids, vec!["$e1"]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_global_empty_query_returns_nothing() {
        let (idx, dir) = test_index("empty");
        idx.index_batch(&[msg("$e1", "!r:s", "@a:s", 100)]).unwrap();
        assert!(idx.search_global("   ", None, None, 10).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_database_files_removes_index_and_wal_shm() {
        // The contract the E2EE-search disable path relies on: after dropping the
        // connection, delete_database_files removes the .db + WAL/SHM so disabling
        // search reclaims disk (matrix.rs::set_e2ee_search_enabled(false)).
        let (idx, dir) = test_index("delete");
        let db = dir.join("search_index.db");
        idx.index_batch(&[msg("$e1", "!r:s", "@a:s", 100)]).unwrap();
        assert!(db.exists(), "db exists after open+index");
        drop(idx); // release the SQLite connection, as `*guard = None` does
        crate::encrypted_sqlite::delete_database_files(&db).unwrap();
        assert!(!db.exists(), "db removed");
        assert!(!dir.join("search_index.db-wal").exists(), "wal removed");
        assert!(!dir.join("search_index.db-shm").exists(), "shm removed");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
