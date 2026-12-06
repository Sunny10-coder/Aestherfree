//! Real filesystem operations: copy, move, delete, create, rename.
//!
//! Everything here works on actual `std::fs` calls. The design points that matter:
//! cancellation is checked between chunks so a multi-gigabyte copy stops promptly,
//! conflicts are resolved by explicit policy rather than silently overwriting, and
//! batch renames are two-phase so `a -> b, b -> a` cannot destroy data.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use crate::path::unique_path;
use crate::rename::RenamePair;

/// How to behave when the destination already exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictPolicy {
    /// Replace the existing item.
    Overwrite,
    /// Leave the existing item alone and report the source as skipped.
    Skip,
    /// Keep both, by generating `name (2).ext`.
    Rename,
    /// Abort with `Conflict`.
    Fail,
}

#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current: PathBuf,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        if self.bytes_total > 0 {
            (self.bytes_done as f64 / self.bytes_total as f64).clamp(0.0, 1.0) as f32
        } else if self.files_total > 0 {
            (self.files_done as f64 / self.files_total as f64).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }
}

/// Cooperative cancellation shared between a worker and the UI.
#[derive(Clone, Debug)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub fn check(&self) -> Result<(), FileOpError> {
        if self.is_cancelled() {
            Err(FileOpError::Cancelled)
        } else {
            Ok(())
        }
    }
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug)]
pub enum FileOpError {
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Cancelled,
    Conflict(PathBuf),
    DestinationInsideSource(PathBuf),
    SourceMissing(PathBuf),
    Partial {
        completed: usize,
        error: Box<FileOpError>,
    },
}

impl std::fmt::Display for FileOpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FileOpError::Io { path, source } => write!(f, "{}: {source}", path.display()),
            FileOpError::Cancelled => write!(f, "operation cancelled"),
            FileOpError::Conflict(p) => write!(f, "destination exists: {}", p.display()),
            FileOpError::DestinationInsideSource(p) => {
                write!(f, "cannot copy a folder into itself: {}", p.display())
            }
            FileOpError::SourceMissing(p) => write!(f, "source does not exist: {}", p.display()),
            FileOpError::Partial { completed, error } => {
                write!(f, "stopped after {completed} item(s): {error}")
            }
        }
    }
}

impl std::error::Error for FileOpError {}

fn io_err(path: &Path, source: io::Error) -> FileOpError {
    FileOpError::Io {
        path: path.to_path_buf(),
        source,
    }
}

#[derive(Clone, Debug, Default)]
pub struct OpResult {
    pub completed: Vec<PathBuf>,
    pub skipped: Vec<PathBuf>,
    pub bytes: u64,
}

/// Anything that can move a file to a recoverable place.
pub trait Recycler {
    /// Returns the location the item was moved to.
    fn recycle(&self, path: &Path) -> io::Result<PathBuf>;
}

/// Portable "recycle bin": moves items into a quarantine folder with a sidecar
/// recording where they came from. Used when the Windows shell recycler is not
/// available (and by the test suite).
pub struct QuarantineRecycler {
    pub root: PathBuf,
}

impl QuarantineRecycler {
    pub fn new(root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        std::fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    /// Move a quarantined item back to its original path.
    pub fn restore(&self, quarantined: &Path) -> io::Result<PathBuf> {
        let meta = quarantined.with_extension("origin");
        let original = std::fs::read_to_string(&meta)?;
        let original = PathBuf::from(original.trim());
        if let Some(parent) = original.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let target = if original.exists() {
            unique_path(&original)
        } else {
            original
        };
        std::fs::rename(quarantined, &target)?;
        let _ = std::fs::remove_file(&meta);
        Ok(target)
    }
}

impl Recycler for QuarantineRecycler {
    fn recycle(&self, path: &Path) -> io::Result<PathBuf> {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "item".into());
        let target = unique_path(&self.root.join(name));
        std::fs::rename(path, &target)?;
        std::fs::write(
            target.with_extension("origin"),
            path.to_string_lossy().as_bytes(),
        )?;
        Ok(target)
    }
}

pub struct FileOps {
    pub conflict: ConflictPolicy,
    pub cancel: CancelToken,
    /// Emit progress at most this often, to avoid flooding the UI thread.
    pub progress_interval_ms: u128,
}

impl FileOps {
    pub fn new(conflict: ConflictPolicy) -> Self {
        Self {
            conflict,
            cancel: CancelToken::new(),
            progress_interval_ms: 80,
        }
    }

    pub fn with_cancel(mut self, token: CancelToken) -> Self {
        self.cancel = token;
        self
    }

    fn measure(path: &Path) -> (u64, u64) {
        match std::fs::symlink_metadata(path) {
            Ok(m) if m.is_dir() => {
                let mut bytes = 0;
                let mut files = 0;
                if let Ok(rd) = std::fs::read_dir(path) {
                    for e in rd.flatten() {
                        let (b, f) = Self::measure(&e.path());
                        bytes += b;
                        files += f;
                    }
                }
                (bytes, files)
            }
            Ok(m) => (m.len(), 1),
            Err(_) => (0, 0),
        }
    }

    fn remove_existing(path: &Path) -> Result<(), FileOpError> {
        let meta = std::fs::symlink_metadata(path).map_err(|e| io_err(path, e))?;
        if meta.is_dir() {
            std::fs::remove_dir_all(path).map_err(|e| io_err(path, e))
        } else {
            std::fs::remove_file(path).map_err(|e| io_err(path, e))
        }
    }

    /// Decide the final destination for `src` given the existing `dst`.
    fn resolve(&self, dst: &Path) -> Result<Option<PathBuf>, FileOpError> {
        if !dst.exists() {
            return Ok(Some(dst.to_path_buf()));
        }
        match self.conflict {
            ConflictPolicy::Overwrite => {
                Self::remove_existing(dst)?;
                Ok(Some(dst.to_path_buf()))
            }
            ConflictPolicy::Skip => Ok(None),
            ConflictPolicy::Rename => Ok(Some(unique_path(dst))),
            ConflictPolicy::Fail => Err(FileOpError::Conflict(dst.to_path_buf())),
        }
    }

    /// Copy a file or directory tree.
    pub fn copy(
        &self,
        src: &Path,
        dst: &Path,
        progress: &mut dyn FnMut(&Progress),
    ) -> Result<OpResult, FileOpError> {
        if !src.exists() {
            return Err(FileOpError::SourceMissing(src.to_path_buf()));
        }
        if dst.starts_with(src) && src.is_dir() {
            return Err(FileOpError::DestinationInsideSource(dst.to_path_buf()));
        }
        let (bytes_total, files_total) = Self::measure(src);
        let mut state = Progress {
            bytes_total,
            files_total,
            ..Default::default()
        };
        let mut result = OpResult::default();
        let deadline = Instant::now();
        let mut last_emit = deadline;
        let mut emit = |state: &Progress, force: bool| {
            if force || last_emit.elapsed().as_millis() >= self.progress_interval_ms {
                progress(state);
                last_emit = Instant::now();
            }
        };

        let dest = match self.resolve(dst)? {
            Some(d) => d,
            None => {
                result.skipped.push(src.to_path_buf());
                return Ok(result);
            }
        };
        emit(&state, true);
        self.copy_recursive(src, &dest, &mut state, &mut result, &mut emit)?;
        emit(&state, true);
        Ok(result)
    }

    fn copy_recursive(
        &self,
        src: &Path,
        dst: &Path,
        state: &mut Progress,
        result: &mut OpResult,
        emit: &mut dyn FnMut(&Progress, bool),
    ) -> Result<(), FileOpError> {
        self.cancel.check()?;
        let meta = std::fs::symlink_metadata(src).map_err(|e| io_err(src, e))?;
        if meta.is_dir() {
            std::fs::create_dir_all(dst).map_err(|e| io_err(dst, e))?;
            let mut entries: Vec<_> = std::fs::read_dir(src)
                .map_err(|e| io_err(src, e))?
                .filter_map(Result::ok)
                .collect();
            // Deterministic ordering keeps progress and logs reproducible.
            entries.sort_by_key(|e| e.file_name());
            for entry in entries {
                let child_dst = dst.join(entry.file_name());
                self.copy_recursive(&entry.path(), &child_dst, state, result, emit)?;
            }
        } else {
            if meta.is_symlink() {
                // Copy the link itself, not the target: silently promoting a symlink
                // to its contents is how users lose data.
                #[cfg(unix)]
                {
                    let target = std::fs::read_link(src).map_err(|e| io_err(src, e))?;
                    let _ = std::fs::remove_file(dst);
                    std::os::unix::fs::symlink(target, dst).map_err(|e| io_err(dst, e))?;
                }
                #[cfg(not(unix))]
                {
                    std::fs::copy(src, dst).map_err(|e| io_err(dst, e))?;
                }
            } else {
                if let Some(parent) = dst.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
                }
                result.bytes += self.copy_file(src, dst, state, emit)?;
            }
            state.files_done += 1;
            result.completed.push(dst.to_path_buf());
        }
        Ok(())
    }

    fn copy_file(
        &self,
        src: &Path,
        dst: &Path,
        state: &mut Progress,
        emit: &mut dyn FnMut(&Progress, bool),
    ) -> Result<u64, FileOpError> {
        use std::io::{Read, Write};
        let mut input = std::fs::File::open(src).map_err(|e| io_err(src, e))?;
        let mut output = std::fs::File::create(dst).map_err(|e| io_err(dst, e))?;
        let mut buf = vec![0u8; 256 * 1024];
        let mut written = 0u64;
        loop {
            self.cancel.check()?;
            let n = input.read(&mut buf).map_err(|e| io_err(src, e))?;
            if n == 0 {
                break;
            }
            output.write_all(&buf[..n]).map_err(|e| io_err(dst, e))?;
            written += n as u64;
            state.bytes_done += n as u64;
            state.current = src.to_path_buf();
            emit(state, false);
        }
        output.flush().map_err(|e| io_err(dst, e))?;
        Ok(written)
    }

    /// Move a file or directory, falling back to copy+delete across volumes.
    pub fn move_path(
        &self,
        src: &Path,
        dst: &Path,
        progress: &mut dyn FnMut(&Progress),
    ) -> Result<OpResult, FileOpError> {
        if !src.exists() {
            return Err(FileOpError::SourceMissing(src.to_path_buf()));
        }
        if dst.starts_with(src) && src.is_dir() {
            return Err(FileOpError::DestinationInsideSource(dst.to_path_buf()));
        }
        let dest = match self.resolve(dst)? {
            Some(d) => d,
            None => {
                return Ok(OpResult {
                    skipped: vec![src.to_path_buf()],
                    ..Default::default()
                })
            }
        };
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
        }
        match std::fs::rename(src, &dest) {
            Ok(()) => {
                let (bytes, _) = Self::measure(&dest);
                Ok(OpResult {
                    completed: vec![dest],
                    bytes,
                    ..Default::default()
                })
            }
            Err(_) => {
                // Cross-volume or a locked file: copy then remove.
                let mut copied = self.copy(src, &dest, progress)?;
                if dest.exists() {
                    Self::remove_existing(src)?;
                    copied.completed = vec![dest];
                }
                Ok(copied)
            }
        }
    }

    pub fn delete(
        &self,
        path: &Path,
        recycler: Option<&dyn Recycler>,
    ) -> Result<PathBuf, FileOpError> {
        if !path.exists() {
            return Err(FileOpError::SourceMissing(path.to_path_buf()));
        }
        match recycler {
            Some(r) => r.recycle(path).map_err(|e| io_err(path, e)),
            None => {
                Self::remove_existing(path)?;
                Ok(path.to_path_buf())
            }
        }
    }

    pub fn rename(&self, from: &Path, to: &Path) -> Result<(), FileOpError> {
        if !from.exists() {
            return Err(FileOpError::SourceMissing(from.to_path_buf()));
        }
        if to.exists() && from != to {
            match self.conflict {
                ConflictPolicy::Overwrite => Self::remove_existing(to)?,
                ConflictPolicy::Fail => return Err(FileOpError::Conflict(to.to_path_buf())),
                ConflictPolicy::Skip => return Ok(()),
                ConflictPolicy::Rename => return self.rename(from, &unique_path(to)),
            }
        }
        std::fs::rename(from, to).map_err(|e| io_err(to, e))
    }

    /// Execute a batch rename as two phases so cycles and chains are safe.
    ///
    /// Phase 1 moves every source to a unique temporary name; phase 2 moves the
    /// temporaries onto their targets. If phase 2 fails, both phases are undone in
    /// reverse, restoring the original names exactly.
    pub fn apply_renames(&self, pairs: &[RenamePair]) -> Result<usize, FileOpError> {
        let mut staged: Vec<(usize, PathBuf)> = Vec::with_capacity(pairs.len());
        for (idx, pair) in pairs.iter().enumerate() {
            if pair.from == pair.to {
                continue;
            }
            let temp = unique_path(&pair.from.with_extension("aetherrenaming"));
            if let Err(e) = std::fs::rename(&pair.from, &temp) {
                for (rollback_idx, temp) in staged.iter().rev() {
                    let _ = std::fs::rename(temp, &pairs[*rollback_idx].from);
                }
                return Err(FileOpError::Partial {
                    completed: staged.len(),
                    error: Box::new(io_err(&pair.from, e)),
                });
            }
            staged.push((idx, temp));
        }

        let mut placed: Vec<(usize, PathBuf)> = Vec::with_capacity(staged.len());
        for (idx, temp) in &staged {
            let target = &pairs[*idx].to;
            if let Err(e) = std::fs::rename(temp, target) {
                // Undo phase 2, then phase 1.
                for (placed_idx, placed_target) in placed.iter().rev() {
                    if let Some((_, temp)) = staged.iter().find(|(i, _)| i == placed_idx) {
                        let _ = std::fs::rename(placed_target, temp);
                    }
                }
                for (staged_idx, temp) in staged.iter().rev() {
                    let _ = std::fs::rename(temp, &pairs[*staged_idx].from);
                }
                return Err(FileOpError::Partial {
                    completed: placed.len(),
                    error: Box::new(io_err(target, e)),
                });
            }
            placed.push((*idx, target.clone()));
        }
        Ok(staged.len())
    }

    pub fn create_dir(&self, path: &Path) -> Result<(), FileOpError> {
        std::fs::create_dir_all(path).map_err(|e| io_err(path, e))
    }

    pub fn create_file(&self, path: &Path) -> Result<(), FileOpError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
        }
        std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)
            .map(|_| ())
            .map_err(|e| io_err(path, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!(
                "aether-ops-{}-{tag}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            fs::create_dir_all(&p).unwrap();
            TempDir(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write(path: &Path, data: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    #[test]
    fn copies_a_directory_tree_with_progress() {
        let t = TempDir::new("copy-tree");
        let src = t.path().join("src");
        write(&src.join("a.txt"), b"alpha");
        write(&src.join("nested/b.bin"), &vec![9u8; 5000]);
        let dst = t.path().join("dst");
        let ops = FileOps::new(ConflictPolicy::Fail);
        let mut progress_calls = 0;
        let res = ops
            .copy(&src, &dst, &mut |p| {
                progress_calls += 1;
                assert!(p.bytes_done <= p.bytes_total);
            })
            .unwrap();
        assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"alpha");
        assert_eq!(fs::read(dst.join("nested/b.bin")).unwrap().len(), 5000);
        assert_eq!(res.bytes, 5005);
        assert_eq!(res.completed.len(), 2);
        assert!(progress_calls >= 1);
    }

    #[test]
    fn conflict_policies_behave_as_documented() {
        let t = TempDir::new("conflict");
        let src = t.path().join("f.txt");
        write(&src, b"new");
        let dst = t.path().join("dest/f.txt");
        write(&dst, b"old");

        let skip = FileOps::new(ConflictPolicy::Skip);
        let r = skip.copy(&src, &dst, &mut |_| {}).unwrap();
        assert_eq!(r.skipped.len(), 1);
        assert_eq!(fs::read(&dst).unwrap(), b"old");

        let fail = FileOps::new(ConflictPolicy::Fail);
        assert!(matches!(
            fail.copy(&src, &dst, &mut |_| {}),
            Err(FileOpError::Conflict(_))
        ));

        let overwrite = FileOps::new(ConflictPolicy::Overwrite);
        overwrite.copy(&src, &dst, &mut |_| {}).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"new");

        write(&dst, b"old again");
        let rename = FileOps::new(ConflictPolicy::Rename);
        rename.copy(&src, &dst, &mut |_| {}).unwrap();
        assert_eq!(fs::read(dst.with_file_name("f (2).txt")).unwrap(), b"new");
    }

    #[test]
    fn refuses_to_copy_a_folder_into_itself() {
        let t = TempDir::new("self");
        let src = t.path().join("box");
        write(&src.join("a.txt"), b"x");
        let ops = FileOps::new(ConflictPolicy::Fail);
        assert!(matches!(
            ops.copy(&src, &src.join("inner"), &mut |_| {}),
            Err(FileOpError::DestinationInsideSource(_))
        ));
    }

    #[test]
    fn cancellation_stops_a_large_copy() {
        let t = TempDir::new("cancel");
        let src = t.path().join("big.bin");
        write(&src, &vec![1u8; 4 * 1024 * 1024]);
        let dst = t.path().join("out.bin");
        let mut ops = FileOps::new(ConflictPolicy::Overwrite);
        // Emit on every chunk so the test can cancel deterministically.
        ops.progress_interval_ms = 0;
        let token = ops.cancel.clone();
        let mut seen = 0;
        let err = ops
            .copy(&src, &dst, &mut |_| {
                seen += 1;
                if seen == 2 {
                    token.cancel();
                }
            })
            .unwrap_err();
        assert!(matches!(err, FileOpError::Cancelled), "{err}");
    }

    #[test]
    fn moves_and_renames_on_disk() {
        let t = TempDir::new("move");
        let src = t.path().join("x.txt");
        write(&src, b"data");
        let ops = FileOps::new(ConflictPolicy::Fail);
        let dst = t.path().join("sub/y.txt");
        ops.move_path(&src, &dst, &mut |_| {}).unwrap();
        assert!(!src.exists());
        assert_eq!(fs::read(&dst).unwrap(), b"data");

        let renamed = t.path().join("sub/z.txt");
        ops.rename(&dst, &renamed).unwrap();
        assert!(renamed.exists() && !dst.exists());
    }

    #[test]
    fn deletes_to_quarantine_and_restores() {
        let t = TempDir::new("trash");
        let file = t.path().join("notes.txt");
        write(&file, b"important");
        let recycler = QuarantineRecycler::new(t.path().join(".trash")).unwrap();
        let ops = FileOps::new(ConflictPolicy::Fail);
        let stored = ops.delete(&file, Some(&recycler)).unwrap();
        assert!(!file.exists());
        assert!(stored.exists());
        let restored = recycler.restore(&stored).unwrap();
        assert_eq!(fs::read(&restored).unwrap(), b"important");
    }

    #[test]
    fn permanent_delete_removes_directories() {
        let t = TempDir::new("purge");
        let dir = t.path().join("doomed");
        write(&dir.join("a/b.txt"), b"x");
        let ops = FileOps::new(ConflictPolicy::Fail);
        ops.delete(&dir, None).unwrap();
        assert!(!dir.exists());
    }

    #[test]
    fn batch_rename_handles_a_swap_cycle() {
        let t = TempDir::new("cycle");
        let a = t.path().join("a.txt");
        let b = t.path().join("b.txt");
        write(&a, b"A");
        write(&b, b"B");
        let ops = FileOps::new(ConflictPolicy::Overwrite);
        let pairs = vec![
            RenamePair {
                from: a.clone(),
                to: b.clone(),
            },
            RenamePair {
                from: b.clone(),
                to: a.clone(),
            },
        ];
        ops.apply_renames(&pairs).unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"B");
        assert_eq!(fs::read(&b).unwrap(), b"A");
    }

    #[test]
    fn create_file_and_dir_are_real() {
        let t = TempDir::new("create");
        let ops = FileOps::new(ConflictPolicy::Fail);
        let dir = t.path().join("new/deep");
        ops.create_dir(&dir).unwrap();
        let file = dir.join("hello.txt");
        ops.create_file(&file).unwrap();
        assert!(file.exists());
        // create_new semantics: a second create must fail rather than truncate.
        assert!(ops.create_file(&file).is_err());
    }
}
