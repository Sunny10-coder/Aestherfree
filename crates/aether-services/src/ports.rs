//! The interfaces a host depends on, and a bounded event log to observe them.
//!
//! The launcher is only one consumer of the engine. A companion app, a command-line
//! tool, an extension runner or a test double all want the same capabilities without
//! linking the concrete types, so each one sits behind a small trait here. `Host` bundles
//! them; `Services::host()` returns the real implementations.
//!
//! The traits are deliberately narrow: one method per operation a host actually needs,
//! taking and returning plain data. That keeps a fake trivial to write and means the
//! engine crates can change internally without breaking a host.

use std::path::Path;

use aether_extensions::InstalledExtension;
use aether_indexer::FileRow;

use aether_files::ConflictPolicy;

use crate::{RuleImport, ServiceError, Services};

/// What a copy produced, so a host can show a size and verify the transfer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyOutcome {
    pub bytes: u64,
    /// SHA-256 of the destination file.
    pub sha256: String,
}

/// Copy a file, refusing to overwrite an existing destination.
pub trait FilePort {
    fn copy(&self, from: &Path, to: &Path) -> Result<CopyOutcome, ServiceError>;
    /// SHA-256 of a file's contents, lowercase hex.
    fn hash(&self, path: &Path) -> Result<String, ServiceError>;
}

/// Seal and open secrets with the user's passphrase.
pub trait VaultPort {
    fn seal(&self, passphrase: &str, plaintext: &[u8]) -> Result<Vec<u8>, ServiceError>;
    fn open(&self, passphrase: &str, sealed: &[u8]) -> Result<Vec<u8>, ServiceError>;
}

/// Query the file index the launcher searches.
pub trait IndexPort {
    fn search(&self, term: &str, limit: usize) -> Result<Vec<FileRow>, ServiceError>;
}

/// The automation rules the user configured, already parsed.
pub trait AutomationPort {
    fn rules(&self) -> RuleImport;
}

/// Extensions discovered under the data root, with their per-extension problems.
pub trait ExtensionPort {
    fn installed(&self) -> Vec<InstalledExtension>;
}

impl FilePort for Services {
    fn copy(&self, from: &Path, to: &Path) -> Result<CopyOutcome, ServiceError> {
        let sha256 = Services::copy_file(self, from, to, ConflictPolicy::Fail)?;
        let bytes = std::fs::metadata(to)
            .map_err(|e| ServiceError::Files(e.to_string()))?
            .len();
        Ok(CopyOutcome { bytes, sha256 })
    }

    fn hash(&self, path: &Path) -> Result<String, ServiceError> {
        Services::hash(self, path)
    }
}

impl VaultPort for Services {
    fn seal(&self, passphrase: &str, plaintext: &[u8]) -> Result<Vec<u8>, ServiceError> {
        Services::seal_secret(self, passphrase, plaintext)
    }

    fn open(&self, passphrase: &str, sealed: &[u8]) -> Result<Vec<u8>, ServiceError> {
        Services::open_secret(self, passphrase, sealed)
    }
}

impl IndexPort for Services {
    fn search(&self, term: &str, limit: usize) -> Result<Vec<FileRow>, ServiceError> {
        Services::search_files(self, term, limit)
    }
}

impl AutomationPort for Services {
    fn rules(&self) -> RuleImport {
        self.import_rules()
    }
}

impl ExtensionPort for Services {
    fn installed(&self) -> Vec<InstalledExtension> {
        self.extensions()
    }
}

/// Something worth telling the rest of the application about.
///
/// Events are facts that already happened, not commands: the launcher records them and
/// anything that cares (the tray, the notch, a future companion app) can read the log
/// without the producer knowing who is listening.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceEvent {
    ConfigSaved,
    FileCopied { bytes: u64 },
    VaultSealed { bytes: usize },
    SearchRun { term: String, hits: usize },
    RulesImported { rules: usize, problems: usize },
    ExtensionsScanned { installed: usize, broken: usize },
    DiagnosticsWritten,
    LaunchFailed { target: String },
}

impl ServiceEvent {
    /// Short stable label, used by the diagnostics snapshot.
    pub const fn kind(&self) -> &'static str {
        match self {
            ServiceEvent::ConfigSaved => "config-saved",
            ServiceEvent::FileCopied { .. } => "file-copied",
            ServiceEvent::VaultSealed { .. } => "vault-sealed",
            ServiceEvent::SearchRun { .. } => "search-run",
            ServiceEvent::RulesImported { .. } => "rules-imported",
            ServiceEvent::ExtensionsScanned { .. } => "extensions-scanned",
            ServiceEvent::DiagnosticsWritten => "diagnostics-written",
            ServiceEvent::LaunchFailed { .. } => "launch-failed",
        }
    }
}

/// Bounded history of service events.
///
/// Bounded on purpose: a long-running launcher must not accumulate events forever, and
/// the oldest are the least interesting when something goes wrong.
#[derive(Clone, Debug)]
pub struct EventLog {
    capacity: usize,
    next_seq: u64,
    events: Vec<(u64, ServiceEvent)>,
}

impl EventLog {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            next_seq: 1,
            events: Vec::new(),
        }
    }

    pub fn push(&mut self, event: ServiceEvent) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.events.push((seq, event));
        if self.events.len() > self.capacity {
            let excess = self.events.len() - self.capacity;
            self.events.drain(0..excess);
        }
        seq
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Most recent `limit` events, oldest first.
    pub fn recent(&self, limit: usize) -> Vec<(u64, ServiceEvent)> {
        let start = self.events.len().saturating_sub(limit);
        self.events[start..].to_vec()
    }

    /// Events recorded after `seq`, so a consumer can advance a cursor.
    pub fn since(&self, seq: u64) -> Vec<(u64, ServiceEvent)> {
        self.events
            .iter()
            .filter(|(s, _)| *s > seq)
            .cloned()
            .collect()
    }

    /// Highest sequence number handed out so far (0 when nothing was recorded).
    pub fn last_seq(&self) -> u64 {
        self.next_seq - 1
    }
}

/// Everything a host needs, with each capability replaceable in tests.
pub struct Host {
    pub files: Box<dyn FilePort>,
    pub vault: Box<dyn VaultPort>,
    pub index: Box<dyn IndexPort>,
    pub automation: Box<dyn AutomationPort>,
    pub extensions: Box<dyn ExtensionPort>,
    pub events: EventLog,
}

impl Host {
    /// A host backed by the real services on disk.
    pub fn from_services(services: Services) -> Self {
        Self {
            files: Box::new(services.clone()),
            vault: Box::new(services.clone()),
            index: Box::new(services.clone()),
            automation: Box::new(services.clone()),
            extensions: Box::new(services.clone()),
            events: EventLog::new(256),
        }
    }

    /// Copy a file and record the event, so the caller gets one call instead of two.
    pub fn copy_and_log(&mut self, from: &Path, to: &Path) -> Result<CopyOutcome, ServiceError> {
        let outcome = self.files.copy(from, to)?;
        self.events.push(ServiceEvent::FileCopied {
            bytes: outcome.bytes,
        });
        Ok(outcome)
    }

    /// Search the index and record how many hits the user was shown.
    pub fn search_and_log(
        &mut self,
        term: &str,
        limit: usize,
    ) -> Result<Vec<FileRow>, ServiceError> {
        let hits = self.index.search(term, limit)?;
        self.events.push(ServiceEvent::SearchRun {
            term: term.to_string(),
            hits: hits.len(),
        });
        Ok(hits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse_action, parse_trigger, Rule};
    use aether_automation::{Action, Trigger};
    use std::sync::{Arc, Mutex};

    struct FakeFiles {
        copied: Arc<Mutex<Vec<(String, String)>>>,
    }

    impl FilePort for FakeFiles {
        fn copy(&self, from: &Path, to: &Path) -> Result<CopyOutcome, ServiceError> {
            self.copied.lock().unwrap().push((
                from.to_string_lossy().to_string(),
                to.to_string_lossy().to_string(),
            ));
            Ok(CopyOutcome {
                bytes: 42,
                sha256: "deadbeef".into(),
            })
        }

        fn hash(&self, _path: &Path) -> Result<String, ServiceError> {
            Ok("deadbeef".to_string())
        }
    }

    struct FakeVault;

    impl VaultPort for FakeVault {
        fn seal(&self, passphrase: &str, plaintext: &[u8]) -> Result<Vec<u8>, ServiceError> {
            if passphrase.is_empty() {
                return Err(ServiceError::Vault("empty passphrase".into()));
            }
            Ok(plaintext.to_vec())
        }

        fn open(&self, passphrase: &str, sealed: &[u8]) -> Result<Vec<u8>, ServiceError> {
            if passphrase.is_empty() {
                return Err(ServiceError::Vault("empty passphrase".into()));
            }
            Ok(sealed.to_vec())
        }
    }

    struct FakeIndex {
        rows: Vec<FileRow>,
    }

    impl IndexPort for FakeIndex {
        fn search(&self, term: &str, limit: usize) -> Result<Vec<FileRow>, ServiceError> {
            Ok(self
                .rows
                .iter()
                .filter(|row| row.name.contains(term))
                .take(limit)
                .cloned()
                .collect())
        }
    }

    struct FakeAutomation;

    impl AutomationPort for FakeAutomation {
        fn rules(&self) -> RuleImport {
            RuleImport {
                rules: vec![Rule {
                    id: "r1".into(),
                    name: "hot".into(),
                    enabled: true,
                    trigger: Trigger::CpuAbove(90),
                    actions: vec![Action::Notify("hot".into())],
                    cooldown_secs: 0,
                    requires_confirmation: false,
                }],
                problems: Vec::new(),
            }
        }
    }

    struct FakeExtensions;

    impl ExtensionPort for FakeExtensions {
        fn installed(&self) -> Vec<InstalledExtension> {
            Vec::new()
        }
    }

    fn fake_host(copied: Arc<Mutex<Vec<(String, String)>>>) -> Host {
        Host {
            files: Box::new(FakeFiles { copied }),
            vault: Box::new(FakeVault),
            index: Box::new(FakeIndex {
                rows: vec![FileRow {
                    path: "/tmp/notes.md".into(),
                    name: "notes.md".into(),
                    parent: "/tmp".into(),
                    is_dir: false,
                    size: 1,
                    mtime: 0,
                }],
            }),
            automation: Box::new(FakeAutomation),
            extensions: Box::new(FakeExtensions),
            events: EventLog::new(4),
        }
    }

    #[test]
    fn a_host_is_assembled_from_any_implementation() {
        let copied = Arc::new(Mutex::new(Vec::new()));
        let mut host = fake_host(copied.clone());
        let outcome = host
            .copy_and_log(Path::new("/a/b.txt"), Path::new("/c/d.txt"))
            .expect("copy");
        assert_eq!(outcome.bytes, 42);
        assert_eq!(outcome.sha256, "deadbeef");
        assert_eq!(copied.lock().unwrap().len(), 1);
        assert_eq!(host.events.len(), 1);
        assert_eq!(host.events.recent(1)[0].1.kind(), "file-copied");

        let hits = host.search_and_log("notes", 5).expect("search");
        assert_eq!(hits.len(), 1);
        assert_eq!(
            host.events.recent(1)[0].1,
            ServiceEvent::SearchRun {
                term: "notes".into(),
                hits: 1
            }
        );

        // A fake vault rejects what the real one would reject: the trait is the contract.
        assert!(host.vault.seal("", b"x").is_err());
        assert_eq!(host.vault.seal("pw", b"x").unwrap(), b"x");
        assert_eq!(host.automation.rules().rules.len(), 1);
        assert!(host.extensions.installed().is_empty());
    }

    #[test]
    fn the_event_log_is_bounded_and_ordered() {
        let mut log = EventLog::new(3);
        for i in 0..10u64 {
            let seq = log.push(ServiceEvent::FileCopied { bytes: i });
            assert_eq!(seq, i + 1);
        }
        assert_eq!(log.len(), 3, "capacity is enforced");
        assert_eq!(log.capacity(), 3);
        assert_eq!(log.last_seq(), 10);
        let recent = log.recent(3);
        assert_eq!(
            recent.iter().map(|(s, _)| *s).collect::<Vec<_>>(),
            vec![8, 9, 10],
            "oldest events are dropped first"
        );
        assert_eq!(log.since(8).len(), 2);
        assert!(log.since(10).is_empty());
        assert_eq!(log.recent(100).len(), 3);

        let mut single = EventLog::new(0);
        single.push(ServiceEvent::ConfigSaved);
        assert_eq!(
            single.capacity(),
            1,
            "a zero capacity still keeps the last event"
        );
        assert!(!single.is_empty());
    }

    #[test]
    fn every_event_has_a_stable_label() {
        let events = [
            (ServiceEvent::ConfigSaved, "config-saved"),
            (ServiceEvent::FileCopied { bytes: 1 }, "file-copied"),
            (ServiceEvent::VaultSealed { bytes: 1 }, "vault-sealed"),
            (
                ServiceEvent::SearchRun {
                    term: "x".into(),
                    hits: 0,
                },
                "search-run",
            ),
            (
                ServiceEvent::RulesImported {
                    rules: 1,
                    problems: 0,
                },
                "rules-imported",
            ),
            (
                ServiceEvent::ExtensionsScanned {
                    installed: 2,
                    broken: 0,
                },
                "extensions-scanned",
            ),
            (ServiceEvent::DiagnosticsWritten, "diagnostics-written"),
            (
                ServiceEvent::LaunchFailed {
                    target: "slack".into(),
                },
                "launch-failed",
            ),
        ];
        for (event, label) in events {
            assert_eq!(event.kind(), label);
        }
    }

    #[test]
    fn trigger_and_action_parsers_are_usable_from_a_host() {
        // The automation port returns already-parsed rules; the parsers are public so a
        // host can validate user input without touching the engine.
        assert_eq!(
            parse_trigger("cpu-above:90").unwrap(),
            Trigger::CpuAbove(90)
        );
        assert!(parse_trigger("nonsense").is_err());
        assert_eq!(
            parse_action("notify", "too hot").unwrap(),
            Action::Notify("too hot".into())
        );
        assert!(parse_action("nope", "").is_err());
    }
}
