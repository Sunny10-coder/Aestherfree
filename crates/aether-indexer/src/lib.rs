//! # AETHER Indexer
//!
//! A single SQLite database for the file index and launcher frecency, an incremental
//! scanner that skips the directories nobody wants in a launcher, and ranked search
//! that reuses `aether-search`'s fuzzy scorer.
//!
//! Everything Search, when installed, is preferred over this index; the launcher asks
//! `BackendStatus` which path to use instead of guessing.

pub mod index;
pub mod store;

pub use index::{
    BackendStatus, FileSearchBackend, IndexProgress, Indexer, IndexerConfig, SearchHit,
    DEFAULT_SKIPS,
};
pub use store::{FileRow, IndexStats, IndexStore, StoreError};
