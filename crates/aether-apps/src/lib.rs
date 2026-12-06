//! # AETHER Apps
//!
//! Installed-application model, merge rules, Settings-page catalog and
//! injection-safe launching. Platform discovery fills `Discovered` records; this
//! crate turns them into a stable, de-duplicated catalog the launcher can rank.

pub mod catalog;
pub mod launch;

pub use catalog::{merge, AppEntry, AppSource, Discovered, SETTINGS_PAGES};
pub use launch::{
    build_command_line, quote_arg, validate, LaunchError, LaunchRequest, LaunchVerb, ShellCommand,
};

/// A launcher candidate for an application, ready for `aether_search::Ranker`.
pub fn to_candidate(
    entry: &AppEntry,
    launch_count: u32,
    last_used_unix: u64,
) -> aether_search::Candidate {
    aether_search::Candidate {
        id: entry.id.clone(),
        title: entry.name.clone(),
        subtitle: Some(entry.executable.to_string_lossy().to_string()),
        kind: aether_search::Kind::App,
        keywords: entry.aliases.clone(),
        launch_count,
        last_used_unix,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_become_rankable_candidates() {
        let entry = AppEntry::new(
            "Firefox",
            r"C:\Program Files\Mozilla Firefox\firefox.exe",
            AppSource::StartMenu,
        );
        let c = to_candidate(&entry, 12, 1_700_000_000);
        assert_eq!(c.kind, aether_search::Kind::App);
        assert_eq!(c.launch_count, 12);
        assert!(c.subtitle.unwrap().contains("firefox.exe"));
    }
}
