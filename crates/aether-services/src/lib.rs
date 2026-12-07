//! # AETHER Services
//!
//! One reusable interface over the engine crates, for anything that is not the
//! launcher binary: the Android/desktop companion app, a CLI, tests, or an extension
//! host. It owns the data root (`%LOCALAPPDATA%\AetherOS` or a portable folder) and
//! exposes the real implementations rather than re-wrapping them in new semantics:
//!
//! * **files** — a conflict-aware copy and content hashing, from `aether-files`;
//! * **vault** — AES-256-GCM sealing with an Argon2id-derived key;
//! * **index** — the SQLite file index used by launcher search;
//! * **automation** — rule parsing from the free-text config and a live engine;
//! * **extensions** — strict manifest discovery with per-extension problems;
//! * **widgets** — the polling scheduler configured from user settings.
//!
//! Nothing here reaches the network or writes telemetry. `Services::open` is the only
//! entry point, so a caller cannot end up using two different data roots.

use std::path::{Path, PathBuf};

use aether_automation::{Action, Engine, Rule, Trigger};
use aether_core::AetherConfig;
use aether_extensions::InstalledExtension;
use aether_files::{hash_file, ConflictPolicy, FileOps};
use aether_indexer::{FileRow, IndexStore};
use aether_security::{Vault, VaultParams};
use aether_widgets::Scheduler;

mod ports;

pub use ports::{
    AutomationPort, EventLog, ExtensionPort, FilePort, Host, IndexPort, ServiceEvent, VaultPort,
};

/// Anything a service call can fail with, with the failing stage named.
#[derive(Debug)]
pub enum ServiceError {
    Config(String),
    Io(String),
    Index(String),
    Vault(String),
    Files(String),
}

impl std::fmt::Display for ServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ServiceError::Config(e) => write!(f, "config: {e}"),
            ServiceError::Io(e) => write!(f, "io: {e}"),
            ServiceError::Index(e) => write!(f, "index: {e}"),
            ServiceError::Vault(e) => write!(f, "vault: {e}"),
            ServiceError::Files(e) => write!(f, "files: {e}"),
        }
    }
}

impl std::error::Error for ServiceError {}

/// A rule parsed from the free-text automation section of `aether.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedRule {
    pub rule: Rule,
}

/// Outcome of turning `config.automation.rules` into engine rules.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuleImport {
    pub rules: Vec<Rule>,
    /// One message per rejected rule, so the UI can explain instead of dropping it.
    pub problems: Vec<String>,
}

/// The host service facade.
///
/// `Clone` is cheap (a path plus the parsed configuration) and lets `Host` hand each
/// capability its own handle instead of forcing shared mutable state.
#[derive(Clone)]
pub struct Services {
    root: PathBuf,
    config_path: PathBuf,
    config: AetherConfig,
}

impl Services {
    /// Open (creating when needed) the data root and load the configuration.
    pub fn open(root: &Path) -> Result<Self, ServiceError> {
        aether_core::paths::ensure_layout(root).map_err(|e| ServiceError::Io(e.to_string()))?;
        let config_path = aether_core::paths::config_file(root);
        let (config, warning) = match AetherConfig::load(&config_path) {
            Ok(loaded) => (loaded.config, loaded.warning),
            Err(error) => {
                return Err(ServiceError::Config(format!(
                    "{}: {error}",
                    config_path.display()
                )))
            }
        };
        if let Some(warning) = warning {
            // The config layer already backed up the broken file; keep the reason.
            eprintln!("aether: {warning}");
        }
        Ok(Self {
            root: root.to_path_buf(),
            config_path,
            config,
        })
    }

    /// Open the default root: portable mode if marked, otherwise LOCALAPPDATA.
    pub fn open_default() -> Result<Self, ServiceError> {
        let root = aether_platform::data_root();
        Self::open(&root)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn config(&self) -> &AetherConfig {
        &self.config
    }

    pub fn config_mut(&mut self) -> &mut AetherConfig {
        &mut self.config
    }

    /// Persist the configuration atomically.
    pub fn save_config(&self) -> Result<(), ServiceError> {
        self.config
            .save(&self.config_path)
            .map_err(|e| ServiceError::Config(e.to_string()))
    }

    // ---------------------------------------------------------------- files

    /// Copy a file with an explicit conflict policy. Returns the SHA-256 of the copy.
    pub fn copy_file(
        &self,
        from: &Path,
        to: &Path,
        policy: ConflictPolicy,
    ) -> Result<String, ServiceError> {
        FileOps::new(policy)
            .copy(from, to, &mut |_| {})
            .map_err(|e| ServiceError::Files(e.to_string()))?;
        self.hash(to)
    }

    /// SHA-256 of a file, used for transfer verification and duplicate detection.
    pub fn hash(&self, path: &Path) -> Result<String, ServiceError> {
        hash_file(path)
            .map(|hash| hash.sha256)
            .map_err(|e| ServiceError::Files(e.to_string()))
    }

    // ---------------------------------------------------------------- index

    /// Open the persistent file index for this data root.
    pub fn index(&self) -> Result<IndexStore, ServiceError> {
        IndexStore::open(&aether_core::paths::index_db(&self.root))
            .map_err(|e| ServiceError::Index(e.to_string()))
    }

    /// Prefix search over the index, newest-first ignored: the caller decides order.
    pub fn search_files(&self, term: &str, limit: usize) -> Result<Vec<FileRow>, ServiceError> {
        let store = self.index()?;
        store
            .prefix_search(term, limit, false)
            .map_err(|e| ServiceError::Index(e.to_string()))
    }

    // ---------------------------------------------------------------- vault

    /// Production vault parameters: 64 MiB of Argon2id memory, 3 passes.
    fn vault(&self) -> Vault {
        Vault::new(VaultParams {
            memory_kib: 64 * 1024,
            iterations: 3,
            parallelism: 2,
        })
    }

    /// Encrypt `plaintext` under `passphrase`. The output is self-describing and
    /// authenticated; a wrong passphrase or a modified blob is rejected, not garbled.
    pub fn seal_secret(&self, passphrase: &str, plaintext: &[u8]) -> Result<Vec<u8>, ServiceError> {
        self.vault()
            .seal(passphrase, plaintext)
            .map_err(|e| ServiceError::Vault(e.to_string()))
    }

    pub fn open_secret(&self, passphrase: &str, sealed: &[u8]) -> Result<Vec<u8>, ServiceError> {
        self.vault()
            .open(passphrase, sealed)
            .map_err(|e| ServiceError::Vault(e.to_string()))
    }

    // ------------------------------------------------------------ automation

    /// The live automation engine, seeded from the configured rules.
    pub fn automation(&self) -> (Engine, Vec<String>) {
        let import = self.import_rules();
        (Engine::with_rules(import.rules), import.problems)
    }

    /// Parse `config.automation.rules` into engine rules.
    ///
    /// The config stores rules as four strings so they survive hand editing. Unknown
    /// triggers or actions are reported and skipped: silently changing a user's rule
    /// into something else is worse than refusing it.
    pub fn import_rules(&self) -> RuleImport {
        let mut import = RuleImport::default();
        for (index, rule) in self.config.automation.rules.iter().enumerate() {
            if !rule.enabled {
                continue;
            }
            let id = if rule.name.trim().is_empty() {
                format!("config-rule-{index}")
            } else {
                rule.name.trim().to_lowercase().replace(' ', "-")
            };
            match (
                parse_trigger(&rule.trigger),
                parse_action(&rule.action, &rule.argument),
            ) {
                (Ok(trigger), Ok(action)) => import.rules.push(Rule {
                    id,
                    name: rule.name.clone(),
                    enabled: true,
                    trigger,
                    actions: vec![action],
                    // A hand-written rule starts paused for destructive actions.
                    cooldown_secs: 30,
                    requires_confirmation: true,
                }),
                (Err(problem), _) | (_, Err(problem)) => {
                    import.problems.push(format!("{}: {problem}", rule.name))
                }
            }
        }
        import
    }

    // ------------------------------------------------------------ extensions

    /// Discover installed extensions, including the ones that were rejected and why.
    pub fn extensions(&self) -> Vec<InstalledExtension> {
        aether_extensions::discover(&aether_core::paths::extensions_dir(&self.root))
    }

    // --------------------------------------------------------------- widgets

    /// Build the polling scheduler from the user's enabled widget ids.
    pub fn widgets(&self) -> Scheduler {
        let mut scheduler = Scheduler::new(
            self.config.widgets.suspend_when_hidden,
            self.config.widgets.min_poll_ms,
        );
        for id in &self.config.widgets.enabled {
            scheduler.set_enabled(id, true);
            scheduler.set_visible(id, true);
        }
        scheduler
    }

    /// Diagnostics sink for this root, or `None` if the logs directory cannot be made.
    pub fn diagnostics(&self) -> Option<aether_platform::diagnostics::Diagnostics> {
        aether_platform::diagnostics::Diagnostics::new(&self.root).ok()
    }
}

/// `trigger` syntax: `kind` or `kind:value`.
pub fn parse_trigger(text: &str) -> Result<Trigger, String> {
    let text = text.trim();
    let (kind, value) = match text.split_once(':') {
        Some((kind, value)) => (kind.trim(), value.trim()),
        None => (text, ""),
    };
    let need = |value: &str| -> Result<String, String> {
        if value.is_empty() {
            Err(format!("{kind} needs a value (kind:value)"))
        } else {
            Ok(value.to_string())
        }
    };
    let number = |value: &str| -> Result<u8, String> {
        value
            .parse::<u8>()
            .map_err(|_| format!("{kind} needs a number from 0 to 100, got {value:?}"))
    };
    match kind.to_ascii_lowercase().replace(' ', "-").as_str() {
        "app-launched" | "app-open" => Ok(Trigger::AppLaunched(need(value)?)),
        "app-closed" | "app-close" => Ok(Trigger::AppClosed(need(value)?)),
        "file-created" => Ok(Trigger::FileCreated(need(value)?)),
        "file-modified" => Ok(Trigger::FileModified(need(value)?)),
        "device-connected" => Ok(Trigger::DeviceConnected(need(value)?)),
        "monitor-connected" => Ok(Trigger::MonitorConnected(number(value)?)),
        "schedule" => {
            let value = need(value)?;
            let valid = value.split_once(':').is_some_and(|(h, m)| {
                h.parse::<u8>().map(|h| h < 24).unwrap_or(false)
                    && m.parse::<u8>().map(|m| m < 60).unwrap_or(false)
            });
            if valid {
                Ok(Trigger::Schedule(value))
            } else {
                Err(format!("schedule needs HH:MM, got {value:?}"))
            }
        }
        "hotkey" | "global-hotkey" => Ok(Trigger::Hotkey(need(value)?)),
        "cpu-above" => Ok(Trigger::CpuAbove(number(value)?)),
        "gpu-above" => Ok(Trigger::GpuAbove(number(value)?)),
        "battery-below" => Ok(Trigger::BatteryBelow(number(value)?)),
        "network-connected" => Ok(Trigger::NetworkConnected(need(value)?)),
        "workspace-changed" | "workspace" => Ok(Trigger::WorkspaceChanged(need(value)?)),
        other => Err(format!(
            "unknown trigger {other:?} (try app-launched, cpu-above, schedule, hotkey)"
        )),
    }
}

/// `action` syntax, with `argument` supplying the value.
pub fn parse_action(action: &str, argument: &str) -> Result<Action, String> {
    let action = action.trim();
    let argument = argument.trim();
    let need = || -> Result<String, String> {
        if argument.is_empty() {
            Err(format!("{action} needs an argument"))
        } else {
            Ok(argument.to_string())
        }
    };
    match action.to_ascii_lowercase().replace(' ', "-").as_str() {
        "open-app" | "open" | "launch" => Ok(Action::OpenApp(need()?)),
        "run-command" | "run-approved-command" => Ok(Action::RunApprovedCommand(need()?)),
        "switch-profile" | "profile" => Ok(Action::SwitchProfile(need()?)),
        "notify" | "notification" => Ok(Action::Notify(need()?)),
        "launch-workspace" | "workspace" => Ok(Action::LaunchWorkspace(need()?)),
        "set-setting" | "setting" => {
            let value = need()?;
            match value.split_once('=') {
                Some((key, value)) if !key.trim().is_empty() => Ok(Action::SetSetting {
                    key: key.trim().to_string(),
                    value: value.trim().to_string(),
                }),
                _ => Err(format!("set-setting needs key=value, got {value:?}")),
            }
        }
        "move-files" => {
            // argument format: `from|to|suffix`
            let raw = need()?;
            let parts: Vec<String> = raw.split('|').map(|part| part.trim().to_string()).collect();
            match parts.as_slice() {
                [from, to, suffix] if !from.is_empty() && !to.is_empty() => Ok(Action::MoveFiles {
                    from: from.clone(),
                    to: to.clone(),
                    suffix: suffix.clone(),
                }),
                _ => Err("move-files needs from|to|suffix".into()),
            }
        }
        other => Err(format!(
            "unknown action {other:?} (try open-app, notify, set-setting)"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aether_core::config::AutomationRule;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aether-svc-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn opens_and_persists_configuration() {
        let root = temp_root("config");
        let mut services = Services::open(&root).unwrap();
        assert!(services.config().appearance.material == "liquid-glass");
        services.config_mut().launcher.hotkey = "Ctrl+Shift+Space".into();
        services.save_config().unwrap();
        drop(services);
        let reopened = Services::open(&root).unwrap();
        assert_eq!(reopened.config().launcher.hotkey, "Ctrl+Shift+Space");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn copy_verifies_by_hash_and_refuses_a_conflict() {
        let root = temp_root("copy");
        let services = Services::open(&root).unwrap();
        let src = root.join("source.txt");
        std::fs::write(&src, b"hello services\n").unwrap();
        let dst = root.join("copy.txt");
        let digest = services
            .copy_file(&src, &dst, ConflictPolicy::Fail)
            .unwrap();
        assert_eq!(digest, services.hash(&dst).unwrap());
        assert!(services
            .copy_file(&src, &dst, ConflictPolicy::Fail)
            .is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn index_round_trip_finds_the_file() {
        let root = temp_root("index");
        let services = Services::open(&root).unwrap();
        {
            let mut store = services.index().unwrap();
            store
                .upsert_batch(&[FileRow {
                    path: "/tmp/notes.md".into(),
                    name: "notes.md".into(),
                    parent: "/tmp".into(),
                    is_dir: false,
                    size: 10,
                    mtime: 1,
                }])
                .unwrap();
        }
        let hits = services.search_files("notes", 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "notes.md");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn vault_round_trip_and_wrong_passphrase() {
        let root = temp_root("vault");
        let services = Services::open(&root).unwrap();
        let sealed = services
            .seal_secret("correct horse battery staple", b"api key")
            .unwrap();
        assert_eq!(
            services
                .open_secret("correct horse battery staple", &sealed)
                .unwrap(),
            b"api key"
        );
        assert!(services.open_secret("wrong", &sealed).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn configured_rules_are_imported_and_bad_ones_reported() {
        let root = temp_root("rules");
        let mut services = Services::open(&root).unwrap();
        services.config_mut().automation.rules = vec![
            AutomationRule {
                name: "Focus on slack".into(),
                enabled: true,
                trigger: "app-launched:slack.exe".into(),
                action: "switch-profile".into(),
                argument: "work".into(),
            },
            AutomationRule {
                name: "Broken".into(),
                enabled: true,
                trigger: "whenever".into(),
                action: "notify".into(),
                argument: "hi".into(),
            },
            AutomationRule {
                name: "Disabled".into(),
                enabled: false,
                trigger: "cpu-above:90".into(),
                action: "notify".into(),
                argument: "hot".into(),
            },
        ];
        let import = services.import_rules();
        assert_eq!(import.rules.len(), 1, "{import:?}");
        assert_eq!(import.rules[0].id, "focus-on-slack");
        assert_eq!(
            import.rules[0].trigger,
            Trigger::AppLaunched("slack.exe".into())
        );
        assert_eq!(
            import.rules[0].actions,
            vec![Action::SwitchProfile("work".into())]
        );
        assert!(import.rules[0].requires_confirmation);
        assert_eq!(import.problems.len(), 1);
        assert!(import.problems[0].contains("Broken"));
        let (engine, problems) = services.automation();
        assert_eq!(engine.rules().len(), 1);
        assert_eq!(problems.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn trigger_and_action_grammar() {
        assert_eq!(
            parse_trigger("cpu-above:85").unwrap(),
            Trigger::CpuAbove(85)
        );
        assert_eq!(
            parse_trigger("Schedule:09:30").unwrap(),
            Trigger::Schedule("09:30".into())
        );
        assert!(parse_trigger("schedule:99:00").is_err());
        assert!(parse_trigger("cpu-above:hot").is_err());
        assert!(parse_trigger("moon-phase").is_err());
        assert!(parse_trigger("hotkey").is_err());

        assert_eq!(
            parse_action("set-setting", "theme=dark").unwrap(),
            Action::SetSetting {
                key: "theme".into(),
                value: "dark".into()
            }
        );
        assert_eq!(
            parse_action("move-files", "C:\\In|C:\\Out|.pdf").unwrap(),
            Action::MoveFiles {
                from: "C:\\In".into(),
                to: "C:\\Out".into(),
                suffix: ".pdf".into()
            }
        );
        assert!(parse_action("move-files", "only-one").is_err());
        assert!(parse_action("notify", "").is_err());
        assert!(parse_action("explode", "now").is_err());
    }

    #[test]
    fn extensions_and_widgets_reflect_the_data_root() {
        let root = temp_root("ext");
        let mut services = Services::open(&root).unwrap();
        let dir = aether_core::paths::extensions_dir(&root).join("acme.theme");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("manifest.json"),
            r#"{"id":"acme.theme","name":"Theme","version":"1.0.0","api_version":1,"kind":"theme"}"#,
        )
        .unwrap();
        let found = services.extensions();
        assert_eq!(found.len(), 1);
        assert!(found[0].enabled, "{:?}", found[0].problem);

        services.config_mut().widgets.enabled = vec!["cpu-utilization".into()];
        let scheduler = services.widgets();
        let mut caps = aether_sysinfo::Capabilities::new();
        caps.allow(aether_sysinfo::Capability::CpuUtilization);
        assert_eq!(
            scheduler.due_widgets(10_000, &caps),
            vec!["cpu-utilization"]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn diagnostics_sink_is_created_in_the_data_root() {
        let root = temp_root("diag");
        let services = Services::open(&root).unwrap();
        let diag = services.diagnostics().unwrap();
        diag.log("info", "services opened");
        assert!(diag.log_path().exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
