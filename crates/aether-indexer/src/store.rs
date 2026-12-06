//! SQLite persistence for the file index and usage statistics.
//!
//! One database holds both the file index and launcher frecency so the app keeps a
//! single writer and a single WAL. Prefix search uses an index on the lowercased
//! name; fuzzy refinement happens in memory on the (bounded) prefix result set.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRow {
    pub path: String,
    pub name: String,
    pub parent: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexStats {
    pub entries: u64,
    pub last_indexed_unix: u64,
    pub roots: Vec<String>,
}

#[derive(Debug)]
pub enum StoreError {
    Sqlite(rusqlite::Error),
    Io(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Sqlite(e) => write!(f, "sqlite error: {e}"),
            StoreError::Io(e) => write!(f, "index io error: {e}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError::Sqlite(e)
    }
}

pub struct IndexStore {
    conn: Connection,
}

impl IndexStore {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| StoreError::Io(e.to_string()))?;
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self, StoreError> {
        // WAL keeps indexing from blocking launcher reads.
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        let _ = conn.pragma_update(None, "synchronous", "NORMAL");
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS entries (
                id         INTEGER PRIMARY KEY,
                path       TEXT NOT NULL UNIQUE,
                name       TEXT NOT NULL,
                name_lower TEXT NOT NULL,
                parent     TEXT NOT NULL,
                is_dir     INTEGER NOT NULL,
                size       INTEGER NOT NULL,
                mtime      INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_entries_name  ON entries(name_lower);
            CREATE INDEX IF NOT EXISTS idx_entries_depth ON entries(is_dir, name_lower);
            CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS usage (
                id          TEXT PRIMARY KEY,
                launch_count INTEGER NOT NULL DEFAULT 0,
                last_used   INTEGER NOT NULL DEFAULT 0
            );
            "#,
        )?;
        Ok(Self { conn })
    }

    pub fn clear(&self) -> Result<(), StoreError> {
        self.conn.execute("DELETE FROM entries", [])?;
        Ok(())
    }

    pub fn upsert_batch(&mut self, rows: &[FileRow]) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO entries (path, name, name_lower, parent, is_dir, size, mtime)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(path) DO UPDATE SET
                   name=excluded.name,
                   name_lower=excluded.name_lower,
                   parent=excluded.parent,
                   is_dir=excluded.is_dir,
                   size=excluded.size,
                   mtime=excluded.mtime",
            )?;
            for r in rows {
                stmt.execute(params![
                    r.path,
                    r.name,
                    r.name.to_lowercase(),
                    r.parent,
                    r.is_dir as i64,
                    r.size as i64,
                    r.mtime
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Remove entries that no longer exist on disk. Returns how many were pruned.
    pub fn prune_missing(&self, root: &str) -> Result<usize, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT path FROM entries WHERE path LIKE ?1")?;
        let pattern = format!("{root}%");
        let paths: Vec<String> = stmt
            .query_map(params![pattern], |r| r.get::<_, String>(0))?
            .filter_map(Result::ok)
            .collect();
        drop(stmt);
        let mut removed = 0;
        for p in paths {
            if !Path::new(&p).exists() {
                self.conn
                    .execute("DELETE FROM entries WHERE path = ?1", params![p])?;
                removed += 1;
            }
        }
        Ok(removed)
    }

    pub fn prefix_search(
        &self,
        query: &str,
        limit: usize,
        folders_only: bool,
    ) -> Result<Vec<FileRow>, StoreError> {
        let q = query.to_lowercase();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let pattern = format!("{q}%");
        // Prefix hits first (uses the index), then substring hits to fill the page.
        let sql = if folders_only {
            "SELECT path, name, parent, is_dir, size, mtime FROM entries
             WHERE is_dir = 1 AND name_lower LIKE ?1 ORDER BY length(name_lower), name_lower LIMIT ?2"
        } else {
            "SELECT path, name, parent, is_dir, size, mtime FROM entries
             WHERE name_lower LIKE ?1 ORDER BY is_dir DESC, length(name_lower), name_lower LIMIT ?2"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let mut rows: Vec<FileRow> = stmt
            .query_map(params![pattern, limit as i64], |r| {
                Ok(FileRow {
                    path: r.get(0)?,
                    name: r.get(1)?,
                    parent: r.get(2)?,
                    is_dir: r.get::<_, i64>(3)? != 0,
                    size: r.get::<_, i64>(4)? as u64,
                    mtime: r.get(5)?,
                })
            })?
            .filter_map(Result::ok)
            .collect();
        if rows.len() < limit {
            let contains_pattern = format!("%{q}%");
            let sql2 = if folders_only {
                "SELECT path, name, parent, is_dir, size, mtime FROM entries
                 WHERE is_dir = 1 AND name_lower LIKE ?1 ORDER BY length(name_lower) LIMIT ?2"
            } else {
                "SELECT path, name, parent, is_dir, size, mtime FROM entries
                 WHERE name_lower LIKE ?1 ORDER BY is_dir DESC, length(name_lower) LIMIT ?2"
            };
            let mut stmt2 = self.conn.prepare(sql2)?;
            let more = stmt2
                .query_map(
                    params![contains_pattern, (limit - rows.len()) as i64],
                    |r| {
                        Ok(FileRow {
                            path: r.get(0)?,
                            name: r.get(1)?,
                            parent: r.get(2)?,
                            is_dir: r.get::<_, i64>(3)? != 0,
                            size: r.get::<_, i64>(4)? as u64,
                            mtime: r.get(5)?,
                        })
                    },
                )?
                .filter_map(Result::ok);
            for row in more {
                if !rows.iter().any(|r| r.path == row.path) {
                    rows.push(row);
                }
            }
        }
        Ok(rows)
    }

    pub fn stats(&self) -> Result<IndexStats, StoreError> {
        let entries: u64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM entries", [], |r| r.get(0))?;
        let last: Option<String> = self
            .conn
            .query_row("SELECT v FROM meta WHERE k = 'last_indexed'", [], |r| {
                r.get(0)
            })
            .optional()?;
        let roots: Option<String> = self
            .conn
            .query_row("SELECT v FROM meta WHERE k = 'roots'", [], |r| r.get(0))
            .optional()?;
        Ok(IndexStats {
            entries,
            last_indexed_unix: last.and_then(|v| v.parse().ok()).unwrap_or(0),
            roots: roots
                .map(|r| {
                    r.split('\u{1f}')
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO meta (k, v) VALUES (?1, ?2) ON CONFLICT(k) DO UPDATE SET v = excluded.v",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn record_usage(&self, id: &str, now_unix: u64) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO usage (id, launch_count, last_used) VALUES (?1, 1, ?2)
             ON CONFLICT(id) DO UPDATE SET launch_count = launch_count + 1, last_used = ?2",
            params![id, now_unix as i64],
        )?;
        Ok(())
    }

    pub fn usage(&self, id: &str) -> Result<Option<(u32, u64)>, StoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT launch_count, last_used FROM usage WHERE id = ?1",
                params![id],
                |r| Ok((r.get::<_, i64>(0)? as u32, r.get::<_, i64>(1)? as u64)),
            )
            .optional()?;
        Ok(row)
    }

    pub fn top_usage(&self, limit: usize) -> Result<Vec<(String, u32, u64)>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, launch_count, last_used FROM usage ORDER BY launch_count DESC, last_used DESC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)? as u32,
                    r.get::<_, i64>(2)? as u64,
                ))
            })?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(path: &str, name: &str) -> FileRow {
        FileRow {
            path: path.into(),
            name: name.into(),
            parent: path
                .rsplit_once('/')
                .map(|(p, _)| p.to_string())
                .unwrap_or_default(),
            is_dir: false,
            size: 10,
            mtime: 1,
        }
    }

    #[test]
    fn upsert_updates_instead_of_duplicating() {
        let mut store = IndexStore::open_in_memory().unwrap();
        store
            .upsert_batch(&[row("/a/report.txt", "report.txt")])
            .unwrap();
        let mut changed = row("/a/report.txt", "report.txt");
        changed.size = 999;
        store.upsert_batch(&[changed]).unwrap();
        assert_eq!(store.stats().unwrap().entries, 1);
        let hits = store.prefix_search("report", 10, false).unwrap();
        assert_eq!(hits[0].size, 999);
    }

    #[test]
    fn prefix_search_orders_folders_and_shorter_names_first() {
        let mut store = IndexStore::open_in_memory().unwrap();
        let mut dir = row("/a/photos", "photos");
        dir.is_dir = true;
        store
            .upsert_batch(&[
                row("/a/photosynthesis.txt", "photosynthesis.txt"),
                dir,
                row("/a/photos.txt", "photos.txt"),
            ])
            .unwrap();
        let hits = store.prefix_search("photo", 10, false).unwrap();
        assert!(hits[0].is_dir);
        assert_eq!(hits[1].name, "photos.txt");
        assert_eq!(hits[1].name.len(), "photos.txt".len());
    }

    #[test]
    fn substring_search_fills_the_page() {
        let mut store = IndexStore::open_in_memory().unwrap();
        store
            .upsert_batch(&[row("/a/my-report.txt", "my-report.txt")])
            .unwrap();
        assert_eq!(store.prefix_search("report", 10, false).unwrap().len(), 1);
        assert!(store.prefix_search("nope", 10, false).unwrap().is_empty());
    }

    #[test]
    fn folders_only_filter_works() {
        let mut store = IndexStore::open_in_memory().unwrap();
        let mut d = row("/a/docs", "docs");
        d.is_dir = true;
        store
            .upsert_batch(&[d, row("/a/docs.txt", "docs.txt")])
            .unwrap();
        let hits = store.prefix_search("docs", 10, true).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].is_dir);
    }

    #[test]
    fn usage_accumulates_and_orders() {
        let store = IndexStore::open_in_memory().unwrap();
        store.record_usage("firefox", 100).unwrap();
        store.record_usage("firefox", 200).unwrap();
        store.record_usage("code", 150).unwrap();
        assert_eq!(store.usage("firefox").unwrap(), Some((2, 200)));
        let top = store.top_usage(5).unwrap();
        assert_eq!(top[0].0, "firefox");
        assert_eq!(top[1].0, "code");
        assert_eq!(store.usage("missing").unwrap(), None);
    }

    #[test]
    fn meta_round_trips() {
        let store = IndexStore::open_in_memory().unwrap();
        store.set_meta("last_indexed", "1700000000").unwrap();
        store.set_meta("last_indexed", "1700000123").unwrap();
        store.set_meta("roots", "/a\u{1f}/b").unwrap();
        let stats = store.stats().unwrap();
        assert_eq!(stats.last_indexed_unix, 1_700_000_123);
        assert_eq!(stats.roots, vec!["/a".to_string(), "/b".to_string()]);
    }
}
