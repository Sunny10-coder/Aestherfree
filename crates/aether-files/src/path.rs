//! Path handling: long paths, safe joins and display normalisation.
//!
//! Windows caps legacy paths at 260 characters unless the extended `\\?\` prefix is
//! used. Explorer-compatible long path support therefore means every operation must
//! go through this module rather than `Path::join`.

use std::path::{Component, Path, PathBuf};

/// Longest path a non-extended Win32 API reliably accepts.
pub const LEGACY_MAX_PATH: usize = 260;

/// Add the extended-length prefix on Windows when the path needs it.
///
/// Only absolute paths can be extended; relative paths are left alone because
/// `\\?\` disables normalisation and would change their meaning.
pub fn extended(path: &Path) -> PathBuf {
    if !cfg!(windows) {
        return path.to_path_buf();
    }
    extend_for_windows(path, std::path::MAIN_SEPARATOR)
}

fn extend_for_windows(path: &Path, sep: char) -> PathBuf {
    let s = path.to_string_lossy();
    if s.starts_with(r"\\?\") || s.starts_with(r"\\.\") {
        return path.to_path_buf();
    }
    let is_absolute = s.starts_with(sep) || (s.len() > 1 && s.as_bytes()[1] == b':');
    // Only long absolute paths need extending; `\\?\` on a short or relative path
    // changes its meaning.
    if !is_absolute || s.len() < LEGACY_MAX_PATH - 12 {
        return path.to_path_buf();
    }
    if let Some(rest) = s.strip_prefix(r"\\") {
        // UNC: \\server\share -> \\?\UNC\server\share
        return PathBuf::from(format!(r"\\?\UNC\{rest}"));
    }
    if s.len() >= 2 && s.as_bytes()[1] == b':' {
        return PathBuf::from(format!(r"\\?\{s}"));
    }
    path.to_path_buf()
}

/// Remove the extended prefix so paths display the way users expect.
pub fn display_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    let stripped = s
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| s.strip_prefix(r"\\?\").map(|rest| rest.to_string()))
        .unwrap_or_else(|| s.to_string());
    stripped
}

/// Join a user-supplied name onto a directory, refusing anything that escapes it.
///
/// This is the guard used by archive extraction, drop targets and rename: `..`,
/// absolute components and root prefixes are rejected outright rather than
/// silently normalised.
pub fn safe_join(base: &Path, name: &str) -> Result<PathBuf, PathError> {
    if name.is_empty() {
        return Err(PathError::EmptyName);
    }
    if name.contains('\0') {
        return Err(PathError::InvalidName(name.to_string()));
    }
    let candidate = Path::new(name);
    for comp in candidate.components() {
        match comp {
            Component::Normal(_) => {}
            Component::CurDir => {}
            Component::ParentDir => return Err(PathError::Traversal(name.to_string())),
            Component::RootDir | Component::Prefix(_) => {
                return Err(PathError::Absolute(name.to_string()))
            }
        }
    }
    Ok(base.join(candidate))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathError {
    EmptyName,
    Traversal(String),
    Absolute(String),
    InvalidName(String),
}

impl std::fmt::Display for PathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PathError::EmptyName => write!(f, "empty name"),
            PathError::Traversal(n) => write!(f, "path traversal rejected: {n}"),
            PathError::Absolute(n) => write!(f, "absolute path rejected: {n}"),
            PathError::InvalidName(n) => write!(f, "invalid name: {n}"),
        }
    }
}

impl std::error::Error for PathError {}

/// Characters Windows forbids in a file name, plus reserved device names.
const RESERVED_CHARS: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
const RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Validate a single path component the way Windows will see it.
pub fn validate_file_name(name: &str) -> Result<(), PathError> {
    if name.is_empty() {
        return Err(PathError::EmptyName);
    }
    if name == "." || name == ".." {
        return Err(PathError::InvalidName(name.to_string()));
    }
    if name
        .chars()
        .any(|c| RESERVED_CHARS.contains(&c) || (c as u32) < 0x20)
    {
        return Err(PathError::InvalidName(name.to_string()));
    }
    // Windows strips trailing dots and spaces, which silently breaks dedupe.
    if name.ends_with(' ') || name.ends_with('.') {
        return Err(PathError::InvalidName(name.to_string()));
    }
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    if RESERVED_NAMES.contains(&stem.as_str()) {
        return Err(PathError::InvalidName(name.to_string()));
    }
    Ok(())
}

/// Build a non-colliding sibling name: `report.txt` -> `report (2).txt`.
pub fn unique_path(candidate: &Path) -> PathBuf {
    if !candidate.exists() {
        return candidate.to_path_buf();
    }
    let parent = candidate
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let stem = candidate
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".into());
    let ext = candidate
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()));
    for n in 2..10_000u32 {
        let name = match &ext {
            Some(e) => format!("{stem} ({n}){e}"),
            None => format!("{stem} ({n})"),
        };
        let p = parent.join(name);
        if !p.exists() {
            return p;
        }
    }
    candidate.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traversal_is_rejected() {
        let base = Path::new("/tmp/base");
        assert!(matches!(
            safe_join(base, "../etc/passwd"),
            Err(PathError::Traversal(_))
        ));
        assert!(matches!(
            safe_join(base, "a/../../b"),
            Err(PathError::Traversal(_))
        ));
        assert!(matches!(
            safe_join(base, "/etc/passwd"),
            Err(PathError::Absolute(_))
        ));
        assert!(matches!(safe_join(base, ""), Err(PathError::EmptyName)));
        assert_eq!(
            safe_join(base, "sub/file.txt").unwrap(),
            base.join("sub/file.txt")
        );
        assert_eq!(safe_join(base, "./file").unwrap(), base.join("./file"));
    }

    #[test]
    fn invalid_names_are_rejected_on_windows_rules() {
        for bad in [
            "a<b", "a>b", "a:b", "a\"b", "a|b", "a?b", "a*b", "CON", "nul.txt", "trail.", "trail ",
        ] {
            assert!(validate_file_name(bad).is_err(), "{bad} should be rejected");
        }
        for good in [
            "report.txt",
            "a b",
            "ünïcode.txt",
            "CONSOLE.txt",
            "a.tar.gz",
        ] {
            assert!(
                validate_file_name(good).is_ok(),
                "{good} should be accepted"
            );
        }
    }

    #[test]
    fn unique_path_numbers_collisions() {
        let dir = std::env::temp_dir().join(format!("aether-unique-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("report.txt");
        assert_eq!(unique_path(&first), first);
        std::fs::write(&first, b"x").unwrap();
        let second = unique_path(&first);
        assert_eq!(second.file_name().unwrap(), "report (2).txt");
        std::fs::write(&second, b"x").unwrap();
        let third = unique_path(&first);
        assert_eq!(third.file_name().unwrap(), "report (3).txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extended_prefix_round_trips() {
        let long: String = format!(r"C:\{}.txt", "a".repeat(300));
        let p = extend_for_windows(Path::new(&long), '\\');
        assert!(p.to_string_lossy().starts_with(r"\\?\C:\"));
        assert_eq!(display_path(&p), long);
        // A short UNC path needs no prefix and must be left alone.
        let short_unc = extend_for_windows(Path::new(r"\\server\share\file"), '\\');
        assert_eq!(short_unc, PathBuf::from(r"\\server\share\file"));
        let long_unc_str = format!(r"\\server\share\{}.txt", "b".repeat(300));
        let unc = extend_for_windows(Path::new(&long_unc_str), '\\');
        assert!(unc.to_string_lossy().starts_with(r"\\?\UNC\server"));
        assert_eq!(display_path(&unc), long_unc_str);
    }

    #[test]
    fn short_paths_are_left_untouched() {
        let p = extend_for_windows(Path::new(r"C:\Temp\a.txt"), '\\');
        assert_eq!(p, PathBuf::from(r"C:\Temp\a.txt"));
    }
}
