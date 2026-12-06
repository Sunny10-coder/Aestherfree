//! Incremental indexing and ranked file search.
//!
//! The indexer walks only user-relevant roots, skips build/output directories that
//! would flood results (node_modules, .git, target, caches) and batches inserts so a
//! 100k-entry library indexes in seconds. Everything Search is preferred when it is
//! installed, because it is already an up-to-date index maintained by the OS.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use aether_files::CancelToken;
use aether_search::fuzzy::match_score;

use crate::store::{FileRow, IndexStats, IndexStore, StoreError};

/// Directories that are never worth indexing for a launcher.
pub const DEFAULT_SKIPS: &[&str] = &[
    "node_modules",
    ".git",
    ".svn",
    "target",
    "obj",
    "bin",
    "dist",
    "build",
    "$Recycle.Bin",
    "System Volume Information",
    "Windows",
    "WinSxS",
    "Installer",
    "Temp",
    "tmp",
    "__pycache__",
    ".cache",
    ".venv",
    "venv",
];

#[derive(Clone, Debug)]
pub struct IndexerConfig {
    pub roots: Vec<PathBuf>,
    pub max_depth: usize,
    pub skips: Vec<String>,
    pub batch_size: usize,
    /// Hard cap on indexed entries, to bound disk and memory use.
    pub max_entries: usize,
}

impl IndexerConfig {
    pub fn new(roots: Vec<PathBuf>) -> Self {
        Self {
            roots,
            max_depth: 12,
            skips: DEFAULT_SKIPS.iter().map(|s| s.to_string()).collect(),
            batch_size: 512,
            max_entries: 750_000,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexProgress {
    pub scanned: u64,
    pub inserted: u64,
    pub current_dir: String,
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    pub path: String,
    pub name: String,
    pub parent: String,
    pub is_dir: bool,
    pub size: u64,
    pub score: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileSearchBackend {
    /// Everything Search is installed and running.
    Everything,
    /// AETHER's own SQLite index.
    LocalIndex,
    /// No index available yet.
    None,
}

pub struct Indexer {
    store: IndexStore,
    pub config: IndexerConfig,
}

fn modified_unix(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Indexer {
    pub fn open(db_path: &Path, config: IndexerConfig) -> Result<Self, StoreError> {
        Ok(Self {
            store: IndexStore::open(db_path)?,
            config,
        })
    }

    pub fn in_memory(config: IndexerConfig) -> Result<Self, StoreError> {
        Ok(Self {
            store: IndexStore::open_in_memory()?,
            config,
        })
    }

    pub fn stats(&self) -> Result<IndexStats, StoreError> {
        self.store.stats()
    }

    pub fn store(&self) -> &IndexStore {
        &self.store
    }

    /// Rebuild the index from scratch. Cancellation leaves whatever was indexed so
    /// far, which is still searchable.
    pub fn rebuild(
        &mut self,
        cancel: &CancelToken,
        mut progress: impl FnMut(&IndexProgress),
    ) -> Result<IndexStats, StoreError> {
        self.store.clear()?;
        let mut state = IndexProgress::default();
        let mut batch: Vec<FileRow> = Vec::with_capacity(self.config.batch_size);
        let skips: Vec<String> = self.config.skips.iter().map(|s| s.to_lowercase()).collect();

        for root in self.config.roots.clone() {
            if !root.exists() {
                continue;
            }
            let mut stack: Vec<(PathBuf, usize)> = vec![(root, 0)];
            while let Some((dir, depth)) = stack.pop() {
                if cancel.is_cancelled() || state.inserted as usize >= self.config.max_entries {
                    break;
                }
                state.current_dir = dir.to_string_lossy().to_string();
                let entries = match std::fs::read_dir(&dir) {
                    Ok(e) => e,
                    Err(_) => continue, // permission denied: skip silently
                };
                for entry in entries.flatten() {
                    if cancel.is_cancelled() {
                        break;
                    }
                    let name = entry.file_name().to_string_lossy().to_string();
                    let lower = name.to_lowercase();
                    if skips.iter().any(|s| lower == *s) {
                        continue;
                    }
                    let meta = match entry.metadata() {
                        Ok(m) => m,
                        Err(_) => continue,
                    };
                    let path = entry.path();
                    let is_dir = meta.is_dir();
                    state.scanned += 1;
                    batch.push(FileRow {
                        path: path.to_string_lossy().to_string(),
                        name,
                        parent: dir.to_string_lossy().to_string(),
                        is_dir,
                        size: if is_dir { 0 } else { meta.len() },
                        mtime: modified_unix(&meta),
                    });
                    if is_dir && depth + 1 <= self.config.max_depth {
                        stack.push((path, depth + 1));
                    }
                    if batch.len() >= self.config.batch_size {
                        self.store.upsert_batch(&batch)?;
                        state.inserted += batch.len() as u64;
                        batch.clear();
                    }
                }
                // Report per directory: batching progress by count alone leaves the
                // UI silent (and cancellation unresponsive) on flat trees.
                progress(&state);
            }
        }
        if !batch.is_empty() {
            self.store.upsert_batch(&batch)?;
            state.inserted += batch.len() as u64;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.store.set_meta("last_indexed", &now.to_string())?;
        let roots = self
            .config
            .roots
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join("\u{1f}");
        self.store.set_meta("roots", &roots)?;
        state.done = !cancel.is_cancelled();
        progress(&state);
        self.store.stats()
    }

    /// Drop index rows whose files have since been deleted.
    pub fn refresh(&self) -> Result<usize, StoreError> {
        let mut removed = 0;
        for root in &self.config.roots {
            removed += self.store.prune_missing(&root.to_string_lossy())?;
        }
        Ok(removed)
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>, StoreError> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        // Fetch a wider candidate window, then re-rank with the shared fuzzy scorer.
        let candidates = self
            .store
            .prefix_search(q, limit.saturating_mul(6).max(30), false)?;
        let mut hits: Vec<SearchHit> = candidates
            .into_iter()
            .filter_map(|row| {
                let title = row.name.clone();
                let m = match_score(q, &title)?;
                // Favour short names and shallow paths: they are the likely targets.
                let depth_penalty = row.path.matches(['/', '\\']).count() as f64 * 3.0;
                Some(SearchHit {
                    score: m.score as f64 - depth_penalty + if row.is_dir { 40.0 } else { 0.0 },
                    path: row.path,
                    name: row.name,
                    parent: row.parent,
                    is_dir: row.is_dir,
                    size: row.size,
                })
            })
            .collect();
        hits.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.path.cmp(&b.path))
        });
        hits.truncate(limit);
        Ok(hits)
    }

    pub fn record_usage(&self, id: &str) -> Result<(), StoreError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.store.record_usage(id, now)
    }
}

/// Where file results come from, decided by the shell layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendStatus {
    pub backend: FileSearchBackend,
    /// Human readable reason shown in Settings > Launcher.
    pub detail: String,
}

impl BackendStatus {
    pub fn choose(everything_installed: bool, local_entries: u64) -> Self {
        if everything_installed {
            Self {
                backend: FileSearchBackend::Everything,
                detail: "Everything Search is installed; using its live index".into(),
            }
        } else if local_entries > 0 {
            Self {
                backend: FileSearchBackend::LocalIndex,
                detail: format!("using the AETHER index ({local_entries} entries)"),
            }
        } else {
            Self {
                backend: FileSearchBackend::None,
                detail: "no file index yet; run Settings > Launcher > Rebuild index".into(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("aether-index-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            TempDir(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write(root: &Path, rel: &str) -> PathBuf {
        let p = root.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&p, b"data").unwrap();
        p
    }

    #[test]
    fn indexes_a_tree_and_finds_files() {
        let t = TempDir::new("basic");
        let target = write(&t.0, "docs/quarterly-report.pdf");
        write(&t.0, "docs/notes.txt");
        write(&t.0, "pictures/cat.png");
        let mut ix = Indexer::in_memory(IndexerConfig::new(vec![t.0.clone()])).unwrap();
        let stats = ix.rebuild(&CancelToken::new(), |_| {}).unwrap();
        assert!(stats.entries >= 5, "entries={}", stats.entries);

        let hits = ix.search("quarterly", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(PathBuf::from(&hits[0].path), target);
        assert!(hits[0].parent.ends_with("docs"));

        assert_eq!(ix.search("cat", 10).unwrap().len(), 1);
        assert!(ix.search("nonexistent-xyz", 10).unwrap().is_empty());
        assert!(ix.search("   ", 10).unwrap().is_empty());
    }

    #[test]
    fn skips_heavy_directories() {
        let t = TempDir::new("skips");
        write(&t.0, "app/src/main.rs");
        write(&t.0, "app/node_modules/pkg/index.js");
        write(&t.0, "app/target/debug/binary");
        let mut ix = Indexer::in_memory(IndexerConfig::new(vec![t.0.clone()])).unwrap();
        ix.rebuild(&CancelToken::new(), |_| {}).unwrap();
        assert_eq!(ix.search("index", 10).unwrap().len(), 0);
        assert_eq!(ix.search("binary", 10).unwrap().len(), 0);
        assert_eq!(ix.search("main", 10).unwrap().len(), 1);
    }

    #[test]
    fn cancellation_stops_indexing() {
        let t = TempDir::new("cancel");
        for i in 0..100 {
            write(&t.0, &format!("dir{i}/file{i}.txt"));
        }
        let mut ix = Indexer::in_memory(IndexerConfig::new(vec![t.0.clone()])).unwrap();
        let token = CancelToken::new();
        let mut saw_progress = false;
        ix.rebuild(&token, |p| {
            if p.scanned >= 5 {
                saw_progress = true;
                token.cancel();
            }
        })
        .unwrap();
        // Whatever got indexed remains queryable.
        let stats = ix.stats().unwrap();
        assert!(saw_progress);
        assert!(stats.entries < 200, "should not have indexed everything");
    }

    #[test]
    fn refresh_removes_deleted_files() {
        let t = TempDir::new("refresh");
        let doomed = write(&t.0, "a/doomed.txt");
        let kept = write(&t.0, "a/kept.txt");
        let mut ix = Indexer::in_memory(IndexerConfig::new(vec![t.0.clone()])).unwrap();
        ix.rebuild(&CancelToken::new(), |_| {}).unwrap();
        std::fs::remove_file(&doomed).unwrap();
        let removed = ix.refresh().unwrap();
        assert!(removed >= 1);
        assert_eq!(ix.search("doomed", 10).unwrap().len(), 0);
        assert_eq!(PathBuf::from(&ix.search("kept", 10).unwrap()[0].path), kept);
    }

    #[test]
    fn results_prefer_shallower_paths() {
        let t = TempDir::new("depth");
        write(&t.0, "readme.md");
        write(&t.0, "a/b/c/d/e/readme.md");
        let mut ix = Indexer::in_memory(IndexerConfig::new(vec![t.0.clone()])).unwrap();
        ix.rebuild(&CancelToken::new(), |_| {}).unwrap();
        let hits = ix.search("readme", 10).unwrap();
        assert_eq!(hits.len(), 2);
        assert!(
            hits[0].path.matches(['/', '\\']).count() < hits[1].path.matches(['/', '\\']).count()
        );
    }

    #[test]
    fn backend_selection_is_honest() {
        assert_eq!(
            BackendStatus::choose(true, 0).backend,
            FileSearchBackend::Everything
        );
        assert_eq!(
            BackendStatus::choose(false, 500).backend,
            FileSearchBackend::LocalIndex
        );
        let none = BackendStatus::choose(false, 0);
        assert_eq!(none.backend, FileSearchBackend::None);
        assert!(none.detail.contains("Rebuild index"));
    }
}
