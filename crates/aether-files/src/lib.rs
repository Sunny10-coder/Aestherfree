//! # AETHER Files
//!
//! The filesystem engine behind the file manager: real copy/move/rename/delete with
//! explicit conflict policies, cancellation, batch rename with rollback, hashing,
//! directory comparison, sync planning and paged enumeration.
//!
//! Everything here is safe on a standard user token. Operations that need elevation
//! are performed by `aether-platform` as a single elevated child process, never by
//! running the whole UI as administrator.

pub mod compare;
pub mod hash;
pub mod ops;
pub mod path;
pub mod rename;
pub mod scan;

pub use compare::{compare_dirs, plan_sync, DirDiff, SyncMode, SyncPlan};
pub use hash::{files_equal, hash_file, FileHash};
pub use ops::{CancelToken, ConflictPolicy, FileOpError, FileOps, OpResult, Progress, Recycler};
pub use path::{display_path, safe_join, unique_path, validate_file_name};
pub use rename::{plan as plan_rename, BatchRenameSpec, RenameError, RenamePair};
pub use scan::{page, read_dir, Entry, ScanOptions, SortKey};

/// Human readable file size, as the file manager renders it.
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else if value >= 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::format_size;

    #[test]
    fn sizes_are_formatted_for_display() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(999), "999 B");
        assert_eq!(format_size(1024), "1.00 KB");
        assert_eq!(format_size(1536), "1.50 KB");
        assert_eq!(format_size(10 * 1024 * 1024), "10.0 MB");
        assert_eq!(format_size(150 * 1024 * 1024 * 1024), "150 GB");
    }
}
