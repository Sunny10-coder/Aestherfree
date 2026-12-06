//! Filesystem locations for configuration, data and caches.
//!
//! Windows uses `%LOCALAPPDATA%\AetherOS`; other hosts use the XDG data dir so the
//! same code path is exercised by the test suite. Portable mode wins over both.

use std::path::{Path, PathBuf};

pub const DATA_FOLDER: &str = "AetherOS";
pub const PORTABLE_MARKER: &str = "aether.portable";

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Root directory for mutable application data.
pub fn data_root() -> PathBuf {
    if let Some(local) = env_path("LOCALAPPDATA") {
        return local.join(DATA_FOLDER);
    }
    if let Some(xdg) = env_path("XDG_DATA_HOME") {
        return xdg.join("aether-os");
    }
    env_path("HOME")
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".local/share/aether-os")
}

/// Portable mode keeps everything next to the executable.
pub fn portable_root(exe_dir: &Path) -> Option<PathBuf> {
    if exe_dir.join(PORTABLE_MARKER).exists() {
        Some(exe_dir.join("AetherData"))
    } else {
        None
    }
}

pub fn config_file(root: &Path) -> PathBuf {
    root.join("aether.json")
}

pub fn index_db(root: &Path) -> PathBuf {
    root.join("index.sqlite3")
}

pub fn logs_dir(root: &Path) -> PathBuf {
    root.join("logs")
}

pub fn extensions_dir(root: &Path) -> PathBuf {
    root.join("extensions")
}

pub fn themes_dir(root: &Path) -> PathBuf {
    root.join("themes")
}

pub fn vault_dir(root: &Path) -> PathBuf {
    root.join("vault")
}

pub fn cache_root(root: &Path) -> PathBuf {
    root.join("cache")
}

pub fn backups_dir(root: &Path) -> PathBuf {
    root.join("backups")
}

/// Ensure the standard tree exists. Idempotent.
pub fn ensure_layout(root: &Path) -> std::io::Result<()> {
    for dir in [
        root.to_path_buf(),
        logs_dir(root),
        extensions_dir(root),
        themes_dir(root),
        cache_root(root),
        backups_dir(root),
    ] {
        std::fs::create_dir_all(dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_root_requires_marker() {
        let dir = std::env::temp_dir().join(format!("aether-portable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(portable_root(&dir), None);
        std::fs::write(dir.join(PORTABLE_MARKER), b"").unwrap();
        assert_eq!(portable_root(&dir), Some(dir.join("AetherData")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn layout_creation_is_idempotent() {
        let dir = std::env::temp_dir().join(format!("aether-layout-{}", std::process::id()));
        ensure_layout(&dir).unwrap();
        ensure_layout(&dir).unwrap();
        assert!(logs_dir(&dir).is_dir());
        assert!(extensions_dir(&dir).is_dir());
        assert!(themes_dir(&dir).is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
