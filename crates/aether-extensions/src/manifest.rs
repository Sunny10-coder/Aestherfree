//! Extension manifests and validation.
//!
//! A manifest is the complete security surface of an extension: what it may do, which
//! API it targets, and whether it needs an out-of-process host at all. Validation is
//! strict and happens before anything is loaded or executed.

use serde::{Deserialize, Serialize};

pub const HOST_API_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PluginKind {
    Command,
    SearchProvider,
    ConversionProvider,
    PreviewProvider,
    Widget,
    Theme,
    IconPack,
    CloudStorage,
    AutomationAction,
    /// Flow Launcher / PowerToys Run style external command plugin.
    LauncherCompat,
    SensorProvider,
}

impl PluginKind {
    /// Kinds that ship code and therefore run out of process.
    pub fn is_executable(self) -> bool {
        matches!(
            self,
            PluginKind::Command
                | PluginKind::SearchProvider
                | PluginKind::ConversionProvider
                | PluginKind::PreviewProvider
                | PluginKind::CloudStorage
                | PluginKind::AutomationAction
                | PluginKind::LauncherCompat
                | PluginKind::SensorProvider
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Permission {
    FilesystemRead { paths: Vec<String> },
    FilesystemWrite { paths: Vec<String> },
    Network { hosts: Vec<String> },
    Clipboard,
    ProcessSpawn { executables: Vec<String> },
    WindowControl,
    Notifications,
    Sensors,
}

impl Permission {
    pub fn summary(&self) -> String {
        match self {
            Permission::FilesystemRead { paths } => format!("read files: {}", paths.join(", ")),
            Permission::FilesystemWrite { paths } => format!("write files: {}", paths.join(", ")),
            Permission::Network { hosts } => format!("network: {}", hosts.join(", ")),
            Permission::Clipboard => "clipboard".into(),
            Permission::ProcessSpawn { executables } => {
                format!("spawn: {}", executables.join(", "))
            }
            Permission::WindowControl => "control windows".into(),
            Permission::Notifications => "notifications".into(),
            Permission::Sensors => "hardware sensors".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandDef {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub keywords: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    pub kind: PluginKind,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// Relative path to the executable host; required for executable kinds.
    #[serde(default)]
    pub entry: Option<String>,
    #[serde(default)]
    pub commands: Vec<CommandDef>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    BadId(String),
    BadVersion(String),
    ApiMismatch { found: u32, supported: u32 },
    MissingEntry,
    MissingPermissions(String),
    WildcardPermission(String),
    DuplicateCommand(String),
    EntryEscapesPackage(String),
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ManifestError::BadId(id) => write!(f, "invalid extension id '{id}'"),
            ManifestError::BadVersion(v) => write!(f, "invalid version '{v}'"),
            ManifestError::ApiMismatch { found, supported } => {
                write!(f, "targets API {found}, this build supports {supported}")
            }
            ManifestError::MissingEntry => write!(f, "executable extension has no entry point"),
            ManifestError::MissingPermissions(p) => write!(f, "missing permission: {p}"),
            ManifestError::WildcardPermission(p) => {
                write!(f, "wildcard permissions are not allowed: {p}")
            }
            ManifestError::DuplicateCommand(c) => write!(f, "duplicate command id '{c}'"),
            ManifestError::EntryEscapesPackage(p) => {
                write!(f, "entry point escapes the extension folder: {p}")
            }
        }
    }
}

impl std::error::Error for ManifestError {}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
        && id
            .chars()
            .next()
            .map(|c| c.is_ascii_lowercase())
            .unwrap_or(false)
}

fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let mut it = v.split('.');
    let major = it.next()?.parse().ok()?;
    let minor = it.next()?.parse().ok()?;
    let patch = it.next()?.parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

impl Manifest {
    /// Validate against this build's host API.
    pub fn validate(&self) -> Result<(), ManifestError> {
        if !valid_id(&self.id) {
            return Err(ManifestError::BadId(self.id.clone()));
        }
        if parse_version(&self.version).is_none() {
            return Err(ManifestError::BadVersion(self.version.clone()));
        }
        if self.api_version != HOST_API_VERSION {
            return Err(ManifestError::ApiMismatch {
                found: self.api_version,
                supported: HOST_API_VERSION,
            });
        }
        if self.kind.is_executable() && self.entry.is_none() {
            return Err(ManifestError::MissingEntry);
        }
        if let Some(entry) = &self.entry {
            if entry.contains("..")
                || entry.starts_with('/')
                || entry.starts_with('\\')
                || entry.contains(':')
            {
                return Err(ManifestError::EntryEscapesPackage(entry.clone()));
            }
        }
        for perm in &self.permissions {
            match perm {
                Permission::FilesystemRead { paths } | Permission::FilesystemWrite { paths } => {
                    if paths.is_empty() {
                        return Err(ManifestError::MissingPermissions("filesystem paths".into()));
                    }
                    if paths
                        .iter()
                        .any(|p| p.contains('*') || p == "/" || p == "\\")
                    {
                        return Err(ManifestError::WildcardPermission(perm.summary()));
                    }
                }
                Permission::Network { hosts } => {
                    if hosts.is_empty() {
                        return Err(ManifestError::MissingPermissions("network hosts".into()));
                    }
                    if hosts.iter().any(|h| h.contains('*')) {
                        return Err(ManifestError::WildcardPermission(perm.summary()));
                    }
                }
                Permission::ProcessSpawn { executables } => {
                    if executables.is_empty() {
                        return Err(ManifestError::MissingPermissions("executables".into()));
                    }
                }
                _ => {}
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        for command in &self.commands {
            if !valid_id(&command.id) {
                return Err(ManifestError::BadId(command.id.clone()));
            }
            if !seen.insert(command.id.clone()) {
                return Err(ManifestError::DuplicateCommand(command.id.clone()));
            }
        }
        Ok(())
    }

    pub fn declares(&self, kind: PermissionKind) -> bool {
        self.permissions
            .iter()
            .any(|p| PermissionKind::of(p) == kind)
    }

    pub fn compatible_with(&self, host_version: &str) -> bool {
        let (Some(a), Some(h)) = (parse_version(&self.version), parse_version(host_version)) else {
            return false;
        };
        // Extensions may target the host's major.minor or older, never newer.
        a.0 < h.0 || (a.0 == h.0 && a.1 <= h.1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PermissionKind {
    Filesystem,
    Network,
    Clipboard,
    ProcessSpawn,
    WindowControl,
    Notifications,
    Sensors,
}

impl PermissionKind {
    pub fn of(p: &Permission) -> PermissionKind {
        match p {
            Permission::FilesystemRead { .. } | Permission::FilesystemWrite { .. } => {
                PermissionKind::Filesystem
            }
            Permission::Network { .. } => PermissionKind::Network,
            Permission::Clipboard => PermissionKind::Clipboard,
            Permission::ProcessSpawn { .. } => PermissionKind::ProcessSpawn,
            Permission::WindowControl => PermissionKind::WindowControl,
            Permission::Notifications => PermissionKind::Notifications,
            Permission::Sensors => PermissionKind::Sensors,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PermissionKind::Filesystem => "filesystem",
            PermissionKind::Network => "network",
            PermissionKind::Clipboard => "clipboard",
            PermissionKind::ProcessSpawn => "process spawn",
            PermissionKind::WindowControl => "window control",
            PermissionKind::Notifications => "notifications",
            PermissionKind::Sensors => "sensors",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Manifest {
        Manifest {
            id: "acme.notes".into(),
            name: "Acme Notes".into(),
            version: "1.2.3".into(),
            api_version: HOST_API_VERSION,
            kind: PluginKind::Command,
            description: String::new(),
            permissions: vec![],
            entry: Some("bin/notes.exe".into()),
            commands: vec![CommandDef {
                id: "new-note".into(),
                title: "New note".into(),
                keywords: vec![],
            }],
        }
    }

    #[test]
    fn valid_manifest_passes() {
        assert_eq!(base().validate(), Ok(()));
    }

    #[test]
    fn ids_versions_and_api_are_checked() {
        let mut m = base();
        m.id = "Acme Notes!".into();
        assert!(matches!(m.validate(), Err(ManifestError::BadId(_))));

        let mut m = base();
        m.version = "1.2".into();
        assert!(matches!(m.validate(), Err(ManifestError::BadVersion(_))));

        let mut m = base();
        m.api_version = 99;
        assert!(matches!(
            m.validate(),
            Err(ManifestError::ApiMismatch { .. })
        ));
    }

    #[test]
    fn executable_kinds_need_an_entry_inside_the_package() {
        let mut m = base();
        m.entry = None;
        assert_eq!(m.validate(), Err(ManifestError::MissingEntry));

        let mut m = base();
        m.entry = Some("../../windows/system32/cmd.exe".into());
        assert!(matches!(
            m.validate(),
            Err(ManifestError::EntryEscapesPackage(_))
        ));

        // Theme packs are data-only and need no entry.
        let mut theme = base();
        theme.kind = PluginKind::Theme;
        theme.entry = None;
        assert_eq!(theme.validate(), Ok(()));
    }

    #[test]
    fn wildcard_permissions_are_refused() {
        let mut m = base();
        m.permissions = vec![Permission::Network {
            hosts: vec!["*".into()],
        }];
        assert!(matches!(
            m.validate(),
            Err(ManifestError::WildcardPermission(_))
        ));

        let mut m = base();
        m.permissions = vec![Permission::FilesystemRead {
            paths: vec!["C:\\**".into()],
        }];
        assert!(matches!(
            m.validate(),
            Err(ManifestError::WildcardPermission(_))
        ));

        let mut ok = base();
        ok.permissions = vec![
            Permission::Network {
                hosts: vec!["api.github.com".into()],
            },
            Permission::FilesystemRead {
                paths: vec!["C:\\Users\\me\\Notes".into()],
            },
        ];
        assert_eq!(ok.validate(), Ok(()));
    }

    #[test]
    fn empty_permission_payloads_are_errors() {
        let mut m = base();
        m.permissions = vec![Permission::Network { hosts: vec![] }];
        assert!(matches!(
            m.validate(),
            Err(ManifestError::MissingPermissions(_))
        ));
    }

    #[test]
    fn duplicate_command_ids_are_rejected() {
        let mut m = base();
        m.commands.push(CommandDef {
            id: "new-note".into(),
            title: "Again".into(),
            keywords: vec![],
        });
        assert!(matches!(
            m.validate(),
            Err(ManifestError::DuplicateCommand(_))
        ));
    }

    #[test]
    fn permission_queries_and_compatibility() {
        let m = base();
        assert!(!m.declares(PermissionKind::Network));
        assert!(m.compatible_with("1.5.0"));
        assert!(!m.compatible_with("1.0.0"));
        // An older extension runs on a newer host; a newer one does not run on an
        // older host.
        assert!(m.compatible_with("2.0.0"));
        assert!(!m.compatible_with("garbage"));
    }
}
