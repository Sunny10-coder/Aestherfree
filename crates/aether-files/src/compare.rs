//! Directory comparison and folder synchronisation planning.
//!
//! Comparison and sync are separate: `compare_dirs` reports differences, and
//! `plan_sync` turns them into an explicit list of actions the user can review
//! before anything runs. Nothing is ever deleted automatically.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use crate::hash::files_equal;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirDiff {
    /// Present on the left, missing on the right.
    pub only_in_left: Vec<String>,
    /// Present on the right, missing on the left.
    pub only_in_right: Vec<String>,
    /// Present in both but with different content.
    pub differing: Vec<String>,
    pub identical: usize,
}

impl DirDiff {
    pub fn is_identical(&self) -> bool {
        self.only_in_left.is_empty() && self.only_in_right.is_empty() && self.differing.is_empty()
    }

    pub fn total_differences(&self) -> usize {
        self.only_in_left.len() + self.only_in_right.len() + self.differing.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncMode {
    /// Make the right side match the left, including deletions.
    Mirror,
    /// Only add or update on the right; never delete.
    Additive,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncPlan {
    /// (source, destination) pairs, in a stable order.
    pub copies: Vec<(PathBuf, PathBuf)>,
    /// Right-side paths that `Mirror` would remove.
    pub deletes: Vec<PathBuf>,
    /// Paths that exist on both sides with different content.
    pub updates: Vec<PathBuf>,
}

impl SyncPlan {
    pub fn is_empty(&self) -> bool {
        self.copies.is_empty() && self.deletes.is_empty()
    }
}

fn walk(root: &Path, prefix: &Path, out: &mut BTreeMap<String, PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(root.join(prefix))? {
        let entry = entry?;
        let name = entry.file_name();
        let rel = if prefix.as_os_str().is_empty() {
            PathBuf::from(&name)
        } else {
            prefix.join(&name)
        };
        let meta = entry.metadata()?;
        if meta.is_dir() {
            out.insert(rel.to_string_lossy().replace('\\', "/"), rel.clone());
            walk(root, &rel, out)?;
        } else {
            out.insert(rel.to_string_lossy().replace('\\', "/"), rel);
        }
    }
    Ok(())
}

/// Compare two directory trees, optionally by content.
pub fn compare_dirs(left: &Path, right: &Path, deep: bool) -> io::Result<DirDiff> {
    let mut lmap = BTreeMap::new();
    let mut rmap = BTreeMap::new();
    walk(left, Path::new(""), &mut lmap)?;
    walk(right, Path::new(""), &mut rmap)?;

    let mut diff = DirDiff::default();
    for (rel, lpath) in &lmap {
        match rmap.get(rel) {
            None => diff.only_in_left.push(rel.clone()),
            Some(rpath) => {
                let lm = std::fs::metadata(left.join(lpath))?;
                let rm = std::fs::metadata(right.join(rpath))?;
                if lm.is_dir() && rm.is_dir() {
                    diff.identical += 1;
                    continue;
                }
                let same = if deep {
                    files_equal(&left.join(lpath), &right.join(rpath))?
                } else {
                    lm.len() == rm.len()
                };
                if same {
                    diff.identical += 1;
                } else {
                    diff.differing.push(rel.clone());
                }
            }
        }
    }
    for rel in rmap.keys() {
        if !lmap.contains_key(rel) {
            diff.only_in_right.push(rel.clone());
        }
    }
    Ok(diff)
}

/// Build a reviewable synchronisation plan from `left` to `right`.
pub fn plan_sync(left: &Path, right: &Path, mode: SyncMode) -> io::Result<SyncPlan> {
    let diff = compare_dirs(left, right, true)?;
    let mut plan = SyncPlan::default();
    for rel in diff.only_in_left {
        plan.copies.push((left.join(&rel), right.join(&rel)));
    }
    for rel in diff.differing {
        plan.updates.push(right.join(&rel));
        plan.copies.push((left.join(&rel), right.join(&rel)));
    }
    if mode == SyncMode::Mirror {
        for rel in diff.only_in_right {
            plan.deletes.push(right.join(&rel));
        }
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("aether-cmp-{}-{tag}", std::process::id()));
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

    fn write(root: &Path, rel: &str, data: &[u8]) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    }

    #[test]
    fn detects_missing_and_differing_files() {
        let t = TempDir::new("diff");
        let (l, r) = (t.0.join("l"), t.0.join("r"));
        write(&l, "same.txt", b"same");
        write(&r, "same.txt", b"same");
        write(&l, "only-left.txt", b"L");
        write(&r, "only-right.txt", b"R");
        write(&l, "changed.txt", b"version 1");
        write(&r, "changed.txt", b"version 2");

        let d = compare_dirs(&l, &r, true).unwrap();
        assert_eq!(d.only_in_left, vec!["only-left.txt".to_string()]);
        assert_eq!(d.only_in_right, vec!["only-right.txt".to_string()]);
        assert_eq!(d.differing, vec!["changed.txt".to_string()]);
        assert_eq!(d.identical, 1);
        assert!(!d.is_identical());
        assert_eq!(d.total_differences(), 3);
    }

    #[test]
    fn shallow_compare_uses_size_only() {
        let t = TempDir::new("shallow");
        let (l, r) = (t.0.join("l"), t.0.join("r"));
        write(&l, "a.txt", b"aaaa");
        write(&r, "a.txt", b"bbbb");
        assert_eq!(compare_dirs(&l, &r, false).unwrap().differing.len(), 0);
        assert_eq!(compare_dirs(&l, &r, true).unwrap().differing.len(), 1);
    }

    #[test]
    fn sync_plan_mirrors_or_adds_only() {
        let t = TempDir::new("sync");
        let (l, r) = (t.0.join("l"), t.0.join("r"));
        write(&l, "keep.txt", b"k");
        write(&r, "extra.txt", b"e");
        write(&l, "new.txt", b"n");

        let additive = plan_sync(&l, &r, SyncMode::Additive).unwrap();
        assert_eq!(additive.copies.len(), 2);
        assert!(additive.deletes.is_empty());

        let mirror = plan_sync(&l, &r, SyncMode::Mirror).unwrap();
        assert_eq!(mirror.deletes, vec![r.join("extra.txt")]);
        assert!(!mirror.is_empty());
    }

    #[test]
    fn identical_trees_report_no_differences() {
        let t = TempDir::new("identical");
        let (l, r) = (t.0.join("l"), t.0.join("r"));
        for root in [&l, &r] {
            write(root, "dir/a.txt", b"1");
            write(root, "b.txt", b"2");
        }
        let d = compare_dirs(&l, &r, true).unwrap();
        assert!(d.is_identical(), "{d:?}");
        assert_eq!(d.total_differences(), 0);
    }
}
