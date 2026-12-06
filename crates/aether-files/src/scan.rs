//! Directory enumeration for the file manager.
//!
//! Listing 100k entries must not allocate 100k rows before the first paint, so the
//! scanner reads in batches and the view asks for pages. Sorting is done once per
//! directory, not per frame.

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub hidden: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Size,
    Modified,
    Kind,
}

#[derive(Clone, Debug)]
pub struct ScanOptions {
    pub show_hidden: bool,
    pub sort: SortKey,
    pub descending: bool,
    pub folders_first: bool,
    /// Hard cap; 0 means unlimited.
    pub max_entries: usize,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            show_hidden: false,
            sort: SortKey::Name,
            descending: false,
            folders_first: true,
            max_entries: 0,
        }
    }
}

fn is_hidden_name(name: &str) -> bool {
    name.starts_with('.')
        || name.starts_with('$')
        || matches!(name, "System Volume Information" | "__pycache__")
}

/// Read one directory. Symlinks are reported but never followed, so a junction loop
/// cannot hang the UI.
pub fn read_dir(path: &Path, opts: &ScanOptions) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(path)? {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().to_string();
        let hidden = is_hidden_name(&name);
        if hidden && !opts.show_hidden {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        out.push(Entry {
            name,
            path: entry.path(),
            is_dir: meta.is_dir(),
            size: if meta.is_dir() { 0 } else { meta.len() },
            modified: meta.modified().ok(),
            hidden,
        });
        if opts.max_entries > 0 && out.len() >= opts.max_entries {
            break;
        }
    }
    sort_entries(&mut out, opts);
    Ok(out)
}

pub fn sort_entries(entries: &mut [Entry], opts: &ScanOptions) {
    let cmp = |a: &Entry, b: &Entry| -> std::cmp::Ordering {
        if opts.folders_first && a.is_dir != b.is_dir {
            return if a.is_dir {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            };
        }
        let base = match opts.sort {
            SortKey::Name => natural_cmp(&a.name, &b.name),
            SortKey::Size => a.size.cmp(&b.size),
            SortKey::Modified => a.modified.cmp(&b.modified),
            SortKey::Kind => a
                .path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .cmp(
                    &b.path
                        .extension()
                        .map(|e| e.to_string_lossy().to_lowercase()),
                ),
        };
        if opts.descending {
            base.reverse()
        } else {
            base
        }
    };
    entries.sort_by(cmp);
}

/// Natural ordering so `file2` sorts before `file10`.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(ca), Some(cb)) => {
                if ca.is_ascii_digit() && cb.is_ascii_digit() {
                    let mut na = String::new();
                    while let Some(c) = ai.peek().copied().filter(|c| c.is_ascii_digit()) {
                        na.push(c);
                        ai.next();
                    }
                    let mut nb = String::new();
                    while let Some(c) = bi.peek().copied().filter(|c| c.is_ascii_digit()) {
                        nb.push(c);
                        bi.next();
                    }
                    let va: u128 = na.parse().unwrap_or(0);
                    let vb: u128 = nb.parse().unwrap_or(0);
                    match va.cmp(&vb) {
                        std::cmp::Ordering::Equal => continue,
                        other => return other,
                    }
                }
                let la = ca.to_lowercase().next().unwrap_or(ca);
                let lb = cb.to_lowercase().next().unwrap_or(cb);
                match la.cmp(&lb) {
                    std::cmp::Ordering::Equal => {
                        ai.next();
                        bi.next();
                    }
                    other => return other,
                }
            }
        }
    }
}

/// One page of a sorted listing. `count` of 0 means "to the end".
pub fn page(entries: &[Entry], offset: usize, count: usize) -> &[Entry] {
    if offset >= entries.len() {
        return &[];
    }
    let end = if count == 0 {
        entries.len()
    } else {
        (offset + count).min(entries.len())
    };
    &entries[offset..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("aether-scan-{}-{tag}", std::process::id()));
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

    #[test]
    fn natural_sort_orders_numbers_numerically() {
        assert_eq!(natural_cmp("file2", "file10"), std::cmp::Ordering::Less);
        assert_eq!(natural_cmp("a", "A"), std::cmp::Ordering::Equal);
        assert_eq!(natural_cmp("b", "a"), std::cmp::Ordering::Greater);
        assert_eq!(natural_cmp("img002", "img002"), std::cmp::Ordering::Equal);
    }

    #[test]
    fn listing_puts_folders_first_and_hides_dotfiles() {
        let t = TempDir::new("list");
        std::fs::create_dir_all(t.0.join("folder")).unwrap();
        std::fs::write(t.0.join("a.txt"), b"x").unwrap();
        std::fs::write(t.0.join(".hidden"), b"x").unwrap();
        std::fs::write(t.0.join("file10.txt"), b"x").unwrap();
        std::fs::write(t.0.join("file2.txt"), b"x").unwrap();

        let entries = read_dir(&t.0, &ScanOptions::default()).unwrap();
        assert_eq!(entries.len(), 4);
        assert!(entries[0].is_dir);
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["folder", "a.txt", "file2.txt", "file10.txt"]);
    }

    #[test]
    fn hidden_entries_can_be_shown() {
        let t = TempDir::new("hidden");
        std::fs::write(t.0.join(".gitignore"), b"x").unwrap();
        assert_eq!(read_dir(&t.0, &ScanOptions::default()).unwrap().len(), 0);
        let opts = ScanOptions {
            show_hidden: true,
            ..Default::default()
        };
        let entries = read_dir(&t.0, &opts).unwrap();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].hidden);
    }

    #[test]
    fn paging_is_bounded() {
        let t = TempDir::new("paging");
        for i in 0..50 {
            std::fs::write(t.0.join(format!("f{i:03}.txt")), b"x").unwrap();
        }
        let entries = read_dir(&t.0, &ScanOptions::default()).unwrap();
        assert_eq!(page(&entries, 0, 10).len(), 10);
        assert_eq!(page(&entries, 45, 10).len(), 5);
        assert_eq!(page(&entries, 50, 10).len(), 0);
        assert_eq!(page(&entries, 10, 0).len(), 40);
    }

    #[test]
    fn max_entries_caps_enumeration() {
        let t = TempDir::new("cap");
        for i in 0..100 {
            std::fs::write(t.0.join(format!("f{i}.txt")), b"x").unwrap();
        }
        let opts = ScanOptions {
            max_entries: 7,
            ..Default::default()
        };
        assert_eq!(read_dir(&t.0, &opts).unwrap().len(), 7);
    }

    #[test]
    fn sort_by_size_descending() {
        let t = TempDir::new("sizes");
        std::fs::write(t.0.join("small"), b"1").unwrap();
        std::fs::write(t.0.join("large"), b"123456").unwrap();
        let opts = ScanOptions {
            sort: SortKey::Size,
            descending: true,
            folders_first: false,
            ..Default::default()
        };
        let entries = read_dir(&t.0, &opts).unwrap();
        assert_eq!(entries[0].name, "large");
        assert_eq!(entries[0].size, 6);
    }
}
