//! The application catalog: what is installed, how it is launched, and how it is
//! ranked.
//!
//! Discovery itself is platform work (Start Menu shortcuts, uninstall registry keys,
//! Store packages, Steam libraries) and lives in `aether-platform`. This module owns
//! the data model, de-duplication and the merge rules, so the platform layer only has
//! to produce raw `Discovered` records.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppSource {
    /// A `.lnk` in a Start Menu folder.
    StartMenu,
    /// An uninstall registry entry with a display icon.
    Registry,
    /// A packaged Microsoft Store application (AUMID).
    Store,
    /// A game library manifest (Steam/Epic style).
    GameLibrary,
    /// Discovered by scanning a portable-tools folder.
    Portable,
    /// Added by the user.
    UserDefined,
}

impl AppSource {
    /// Sorting weight: user additions beat automatic discovery.
    pub const fn trust(self) -> u8 {
        match self {
            AppSource::UserDefined => 5,
            AppSource::StartMenu => 4,
            AppSource::Registry => 3,
            AppSource::Store => 3,
            AppSource::GameLibrary => 2,
            AppSource::Portable => 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppEntry {
    /// Stable identity: the AUMID for Store apps, otherwise the lowercased path.
    pub id: String,
    pub name: String,
    pub executable: PathBuf,
    #[serde(default)]
    pub args: Vec<String>,
    pub source: AppSource,
    #[serde(default)]
    pub icon: Option<PathBuf>,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub hidden: bool,
}

impl AppEntry {
    pub fn new(name: impl Into<String>, executable: impl Into<PathBuf>, source: AppSource) -> Self {
        let executable = executable.into();
        let name = name.into();
        let id = make_id(&name, &executable);
        Self {
            id,
            name,
            executable,
            args: Vec::new(),
            source,
            icon: None,
            aliases: Vec::new(),
            hidden: false,
        }
    }

    /// A short, stable id derived from the name and path, not from a hash, so it
    /// survives across restarts and stays readable in the config file.
    pub fn inferred_id(&self) -> String {
        make_id(&self.name, &self.executable)
    }
}

fn make_id(name: &str, exe: &PathBuf) -> String {
    let stem = exe
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    if stem.is_empty() {
        slug
    } else {
        format!("{slug}#{stem}")
    }
}

/// Merge discovered applications, preferring the higher-trust source and keeping
/// the richer metadata (icon, aliases) from whichever record has it.
pub fn merge(discovered: Vec<AppEntry>) -> Vec<AppEntry> {
    let mut by_id: BTreeMap<String, AppEntry> = BTreeMap::new();
    for entry in discovered {
        match by_id.get_mut(&entry.id) {
            None => {
                by_id.insert(entry.id.clone(), entry);
            }
            Some(existing) => {
                let better = entry.source.trust() > existing.source.trust();
                let (mut winner, loser) = if better {
                    (entry, existing.clone())
                } else {
                    (existing.clone(), entry)
                };
                if winner.icon.is_none() {
                    winner.icon = loser.icon;
                }
                for alias in loser.aliases {
                    if !winner.aliases.contains(&alias) {
                        winner.aliases.push(alias);
                    }
                }
                if winner.args.is_empty() {
                    winner.args = loser.args;
                }
                *existing = winner;
            }
        }
    }
    let mut out: Vec<AppEntry> = by_id.into_values().filter(|e| !e.hidden).collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// A raw record produced by the platform discovery layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Discovered {
    pub name: String,
    pub target: PathBuf,
    pub args: Vec<String>,
    pub source: AppSource,
    pub icon: Option<PathBuf>,
    pub aumid: Option<String>,
}

impl Discovered {
    pub fn into_entry(self) -> AppEntry {
        let AppEntry { mut id, .. } = AppEntry::new(&self.name, &self.target, self.source);
        if let Some(aumid) = &self.aumid {
            id = format!("store:{}", aumid.to_lowercase());
        }
        AppEntry {
            id,
            name: self.name,
            executable: self.target,
            args: self.args,
            source: self.source,
            icon: self.icon,
            aliases: Vec::new(),
            hidden: false,
        }
    }
}

/// Windows Settings pages exposed through the launcher's Settings provider.
/// `ms-settings:` URIs are documented public entry points.
pub const SETTINGS_PAGES: &[(&str, &str)] = &[
    ("Display", "ms-settings:display"),
    ("Night light", "ms-settings:nightlight"),
    ("Sound", "ms-settings:sound"),
    ("Bluetooth & devices", "ms-settings:bluetooth"),
    ("Network & internet", "ms-settings:network"),
    ("Wi-Fi", "ms-settings:network-wifi"),
    ("Power & battery", "ms-settings:batterysaver"),
    ("Apps & features", "ms-settings:appsfeatures"),
    ("Startup apps", "ms-settings:startupapps"),
    ("Windows Update", "ms-settings:windowsupdate"),
    ("Storage sense", "ms-settings:storagesense"),
    ("Focus assist", "ms-settings:quiethours"),
    ("Clipboard", "ms-settings:clipboard"),
    ("About this PC", "ms-settings:about"),
    ("Accessibility", "ms-settings:easeofaccess"),
    ("Privacy", "ms-settings:privacy"),
    ("Default apps", "ms-settings:defaultapps"),
    ("Multitasking", "ms-settings:multitasking"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, path: &str, source: AppSource) -> AppEntry {
        AppEntry::new(name, path, source)
    }

    #[test]
    fn ids_are_stable_and_readable() {
        let a = app(
            "Visual Studio Code",
            r"C:\Apps\Code.exe",
            AppSource::StartMenu,
        );
        let b = app(
            "Visual Studio Code",
            r"C:\Apps\Code.exe",
            AppSource::Registry,
        );
        assert_eq!(a.id, b.id);
        assert!(a.id.contains("code"));
        assert_eq!(a.inferred_id(), a.id);
        let c = app(
            "Notepad++",
            r"C:\Windows\notepad++.exe",
            AppSource::StartMenu,
        );
        assert_ne!(a.id, c.id);
    }

    #[test]
    fn merge_prefers_higher_trust_and_keeps_metadata() {
        let registry = AppEntry {
            icon: Some(PathBuf::from(r"C:\icons\a.ico")),
            ..app("App", r"C:\A\app.exe", AppSource::Registry)
        };
        let start = app("App", r"C:\A\app.exe", AppSource::StartMenu);
        let merged = merge(vec![registry, start]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].source, AppSource::StartMenu);
        assert!(
            merged[0].icon.is_some(),
            "icon from the losing record is kept"
        );
    }

    #[test]
    fn user_defined_entries_win() {
        let merged = merge(vec![
            app("Tool", r"C:\Tools\t.exe", AppSource::StartMenu),
            app("Tool", r"C:\Tools\t.exe", AppSource::UserDefined),
        ]);
        assert_eq!(merged[0].source, AppSource::UserDefined);
    }

    #[test]
    fn hidden_and_sorted_output() {
        let mut hidden = app("Zeta", r"C:\z.exe", AppSource::StartMenu);
        hidden.hidden = true;
        let merged = merge(vec![
            hidden,
            app("beta", r"C:\b.exe", AppSource::StartMenu),
            app("Alpha", r"C:\a.exe", AppSource::StartMenu),
        ]);
        let names: Vec<_> = merged.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["Alpha", "beta"]);
    }

    #[test]
    fn store_entries_use_aumid_identity() {
        let d = Discovered {
            name: "Spotify".into(),
            target: PathBuf::from(r"C:\Program Files\WindowsApps\Spotify"),
            args: vec![],
            source: AppSource::Store,
            icon: None,
            aumid: Some("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into()),
        };
        let entry = d.into_entry();
        assert_eq!(
            entry.id,
            "store:spotifyab.spotifymusic_zpdnekdrzrea0!spotify"
        );
    }

    #[test]
    fn settings_pages_use_documented_uris() {
        assert!(SETTINGS_PAGES.len() >= 15);
        for (_, uri) in SETTINGS_PAGES {
            assert!(uri.starts_with("ms-settings:"), "{uri}");
        }
    }
}
