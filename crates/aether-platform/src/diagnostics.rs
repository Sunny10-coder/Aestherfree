//! Persistent diagnostics.
//!
//! Every launch appends a redacted line to `logs/aether.log` and rewrites a small
//! `diagnostics.txt` next to the config. The snapshot answers the questions a bug
//! report actually needs — which renderer ran, whether capture worked, which hotkey
//! registered, why the glass pipeline failed — without a debugger or a debug build.
//!
//! All text goes through `aether_core::logging::Redactor` first, so a path or a
//! token can never leak into a file the user is asked to share.

use std::io;
use std::path::{Path, PathBuf};

use aether_core::logging::Redactor;

/// Append-only log plus a rewritten state snapshot.
pub struct Diagnostics {
    log_path: PathBuf,
    snapshot_path: PathBuf,
    redactor: Redactor,
}

impl Diagnostics {
    /// Create the sink under an existing data root (`%LOCALAPPDATA%\AetherOS`).
    pub fn new(root: &Path) -> io::Result<Self> {
        let logs = aether_core::paths::logs_dir(root);
        std::fs::create_dir_all(&logs)?;
        Ok(Self {
            log_path: logs.join("aether.log"),
            snapshot_path: root.join("diagnostics.txt"),
            redactor: Redactor::new(true),
        })
    }

    pub fn log_path(&self) -> &Path {
        &self.log_path
    }

    pub fn snapshot_path(&self) -> &Path {
        &self.snapshot_path
    }

    /// Append one redacted, timestamped line. Failures are non-fatal: diagnostics
    /// must never be the reason the launcher does not start.
    pub fn log(&self, level: &str, message: &str) {
        let line = format!(
            "[{}] {} {}\n",
            timestamp(),
            level.to_ascii_uppercase(),
            self.redactor.redact(message)
        );
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log_path)
        {
            let _ = file.write_all(line.as_bytes());
        }
    }

    /// Rewrite `diagnostics.txt` with the current state. Called at startup and after
    /// a renderer rebuild, so the file always describes the session that is running.
    pub fn snapshot(&self, fields: &[(&str, String)]) -> io::Result<()> {
        let mut out = String::with_capacity(512);
        out.push_str("AETHER diagnostics\n");
        out.push_str(&format!("generated: {}\n", timestamp()));
        out.push_str(&format!(
            "version: {} ({})\n",
            env!("CARGO_PKG_VERSION"),
            crate::target_triple()
        ));
        for (key, value) in fields {
            out.push_str(&format!("{key}: {}\n", self.redactor.redact(value)));
        }
        if let Some(parent) = self.snapshot_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&self.snapshot_path, out)
    }
}

fn timestamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix:{secs}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aether-diag-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn log_and_snapshot_are_written() {
        let root = temp_root("write");
        let diag = Diagnostics::new(&root).unwrap();
        diag.log("info", "launcher started");
        diag.snapshot(&[("renderer", "hardware".into()), ("frames", "42".into())])
            .unwrap();

        let log = std::fs::read_to_string(diag.log_path()).unwrap();
        assert!(log.contains("launcher started"));
        assert!(log.contains("INFO"));
        let snap = std::fs::read_to_string(diag.snapshot_path()).unwrap();
        assert!(snap.contains("renderer: hardware"));
        assert!(snap.contains("frames: 42"));
        assert!(snap.contains("version:"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn appends_instead_of_truncating() {
        let root = temp_root("append");
        let diag = Diagnostics::new(&root).unwrap();
        diag.log("info", "first");
        diag.log("warn", "second");
        let log = std::fs::read_to_string(diag.log_path()).unwrap();
        assert!(log.contains("first") && log.contains("second"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn credentials_never_reach_disk() {
        let root = temp_root("redact");
        let diag = Diagnostics::new(&root).unwrap();
        diag.log("error", "token ghp_abcdefghijklmnop rejected");
        diag.snapshot(&[("api_key", "sk-live-1234567890".into())])
            .unwrap();
        let all = format!(
            "{}{}",
            std::fs::read_to_string(diag.log_path()).unwrap(),
            std::fs::read_to_string(diag.snapshot_path()).unwrap()
        );
        assert!(!all.contains("ghp_abcdefghijklmnop"));
        assert!(!all.contains("sk-live-1234567890"));
        assert!(all.contains("redacted"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
