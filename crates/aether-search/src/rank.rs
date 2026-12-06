//! Result ranking.
//!
//! A launcher's perceived speed is really its ordering quality. Scores fuse four
//! independent signals: textual match quality, item kind, frecency (how often and
//! how recently the user chose it) and explicit overrides (pins, aliases).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::fuzzy::{match_score, FuzzyMatch};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    App,
    File,
    Folder,
    Command,
    Setting,
    Clipboard,
    Web,
    Math,
    Plugin,
    Workflow,
}

impl Kind {
    /// Intent weights: when the user types a word, an installed application is the
    /// most likely target, then a command, then a setting, then file content.
    pub const fn weight(self) -> f64 {
        match self {
            Kind::App => 120.0,
            Kind::Plugin => 100.0,
            Kind::Command => 90.0,
            Kind::Workflow => 85.0,
            Kind::Setting => 80.0,
            Kind::Folder => 70.0,
            Kind::File => 65.0,
            Kind::Clipboard => 45.0,
            Kind::Math => 40.0,
            Kind::Web => 25.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub kind: Kind,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub launch_count: u32,
    #[serde(default)]
    pub last_used_unix: u64,
}

impl Candidate {
    pub fn new(id: impl Into<String>, title: impl Into<String>, kind: Kind) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            kind,
            keywords: Vec::new(),
            launch_count: 0,
            last_used_unix: 0,
        }
    }

    pub fn with_subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn with_keywords(mut self, keywords: &[&str]) -> Self {
        self.keywords = keywords.iter().map(|s| s.to_string()).collect();
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scored {
    pub candidate: Candidate,
    pub score: f64,
    pub matched: Option<FuzzyMatch>,
    /// Which signal produced the winning text match, for diagnostics/UI.
    pub via: MatchVia,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchVia {
    Title,
    Keyword,
    Alias,
    Frecency,
}

pub struct Ranker {
    pub now_unix: u64,
    pub pinned: BTreeSet<String>,
    pub aliases: BTreeMap<String, String>,
    /// Half-life in days for the recency curve.
    pub recency_half_life: f64,
}

impl Ranker {
    pub fn new(now_unix: u64) -> Self {
        Self {
            now_unix,
            pinned: BTreeSet::new(),
            aliases: BTreeMap::new(),
            recency_half_life: 14.0,
        }
    }

    pub fn pin(&mut self, id: impl Into<String>) {
        self.pinned.insert(id.into());
    }

    pub fn alias(&mut self, alias: impl Into<String>, target: impl Into<String>) {
        self.aliases
            .insert(alias.into().to_lowercase(), target.into());
    }

    /// Frecency: usage count on a log curve plus exponential recency decay. This is
    /// what makes "chrome" put the app the user actually opens first.
    pub fn frecency(&self, c: &Candidate) -> f64 {
        let frequency = ((c.launch_count as f64) + 1.0).ln() * 90.0;
        if c.last_used_unix == 0 || self.now_unix == 0 {
            return frequency;
        }
        let age_days = (self.now_unix.saturating_sub(c.last_used_unix)) as f64 / 86_400.0;
        let recency = 260.0 * 0.5f64.powf(age_days / self.recency_half_life.max(1.0));
        frequency + recency
    }

    fn resolve_alias(&self, query: &str) -> Option<&String> {
        self.aliases.get(&query.to_lowercase())
    }

    pub fn rank(&self, query: &str, items: &[Candidate]) -> Vec<Scored> {
        let query = query.trim();
        let alias_target = self.resolve_alias(query);
        let mut out = Vec::with_capacity(items.len());

        for item in items {
            if query.is_empty() {
                out.push(Scored {
                    candidate: item.clone(),
                    score: self.frecency(item)
                        + if self.pinned.contains(&item.id) {
                            5_000.0
                        } else {
                            0.0
                        },
                    matched: None,
                    via: MatchVia::Frecency,
                });
                continue;
            }

            let mut best: Option<(f64, FuzzyMatch, MatchVia)> = None;
            if let Some(m) = match_score(query, &item.title) {
                best = Some((m.score as f64, m, MatchVia::Title));
            }
            for kw in &item.keywords {
                if let Some(m) = match_score(query, kw) {
                    // Keywords are an alternate path to the same item, slightly
                    // discounted so a title hit still wins ties.
                    let s = m.score as f64 * 0.96;
                    if best.as_ref().map(|(bs, _, _)| s > *bs).unwrap_or(true) {
                        best = Some((s, m, MatchVia::Keyword));
                    }
                }
            }
            if let Some(target) = alias_target {
                if item.id == *target || item.title.eq_ignore_ascii_case(target) {
                    let m = best
                        .as_ref()
                        .map(|(_, m, _)| m.clone())
                        .unwrap_or(FuzzyMatch {
                            score: 90_000,
                            kind: crate::fuzzy::MatchKind::Exact,
                            positions: vec![],
                        });
                    best = Some((90_000.0, m, MatchVia::Alias));
                }
            }

            if let Some((text_score, m, via)) = best {
                let pin_bonus = if self.pinned.contains(&item.id) {
                    5_000.0
                } else {
                    0.0
                };
                let alias_bonus = if via == MatchVia::Alias { 9_000.0 } else { 0.0 };
                out.push(Scored {
                    score: text_score
                        + item.kind.weight()
                        + self.frecency(item)
                        + pin_bonus
                        + alias_bonus,
                    candidate: item.clone(),
                    matched: Some(m),
                    via,
                });
            }
        }

        out.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                // Stable, deterministic tie-break so results never flicker.
                .then_with(|| a.candidate.title.cmp(&b.candidate.title))
                .then_with(|| a.candidate.id.cmp(&b.candidate.id))
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> Candidate {
        Candidate::new(name, name, Kind::App)
    }

    fn file(name: &str) -> Candidate {
        Candidate::new(format!("f:{name}"), name, Kind::File)
    }

    #[test]
    fn apps_outrank_files_for_identical_text() {
        let r = Ranker::new(0);
        let items = vec![file("report.pdf"), app("report.pdf")];
        let ranked = r.rank("report", &items);
        assert_eq!(ranked[0].candidate.kind, Kind::App);
    }

    #[test]
    fn pinned_items_come_first() {
        let mut r = Ranker::new(1_700_000_000);
        r.pin("Terminal");
        let mut terminal = app("Terminal");
        terminal.launch_count = 1;
        let items = vec![app("Terraria"), terminal];
        let ranked = r.rank("ter", &items);
        assert_eq!(ranked[0].candidate.title, "Terminal");
    }

    #[test]
    fn alias_resolves_to_target() {
        let mut r = Ranker::new(0);
        r.alias("browser", "Firefox");
        let items = vec![app("Firefox"), app("Files")];
        let ranked = r.rank("browser", &items);
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].candidate.title, "Firefox");
        assert_eq!(ranked[0].via, MatchVia::Alias);
    }

    #[test]
    fn frecency_prefers_frequent_recent_app() {
        let now = 1_700_000_000u64;
        let r = Ranker::new(now);
        let mut frequent = app("Visual Studio Code");
        frequent.launch_count = 120;
        frequent.last_used_unix = now - 3_600;
        let mut stale = app("Visual Studio Installer");
        stale.launch_count = 2;
        stale.last_used_unix = now - 86_400 * 120;
        let ranked = r.rank("visual studio", &[stale, frequent]);
        assert_eq!(ranked[0].candidate.title, "Visual Studio Code");
    }

    #[test]
    fn empty_query_lists_pins_then_frecency() {
        let now = 1_700_000_000u64;
        let mut r = Ranker::new(now);
        r.pin("pinned-app");
        let mut used = app("used-app");
        used.id = "pinned-app".into();
        used.launch_count = 9;
        used.last_used_unix = now;
        let cold = app("cold-app");
        let ranked = r.rank("", &[cold, used]);
        assert_eq!(ranked[0].candidate.id, "pinned-app");
    }

    #[test]
    fn ranking_is_deterministic_for_equal_scores() {
        let r = Ranker::new(0);
        let items = vec![app("Alpha"), app("Alpha")];
        let a = r.rank("alpha", &items);
        let b = r.rank("alpha", &items.clone());
        assert_eq!(
            a.iter().map(|s| s.candidate.id.clone()).collect::<Vec<_>>(),
            b.iter().map(|s| s.candidate.id.clone()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn keyword_match_finds_item_without_title_hit() {
        let r = Ranker::new(0);
        let items = vec![Candidate::new("wm", "Windows Terminal", Kind::App)
            .with_keywords(&["shell", "console"])];
        let ranked = r.rank("console", &items);
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].via, MatchVia::Keyword);
    }

    #[test]
    fn typos_still_surface_apps() {
        let r = Ranker::new(0);
        let ranked = r.rank("setings", &[app("Settings")]);
        assert_eq!(ranked.len(), 1, "typo should still match a short app name");
    }

    #[test]
    fn unrelated_query_returns_nothing() {
        let r = Ranker::new(0);
        assert!(r
            .rank("qqqqzzzz", &[app("Settings"), file("notes.txt")])
            .is_empty());
    }
}
