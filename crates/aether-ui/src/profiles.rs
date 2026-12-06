//! Desktop profiles: six built-ins plus user-defined ones, with rule-based
//! auto-activation.
//!
//! A profile is a set of deltas applied to the live configuration, so switching is
//! instant and reversible rather than rewriting the user's settings file.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Profile {
    Productivity,
    Developer,
    Gaming,
    Creator,
    Minimal,
    PowerUser,
    Custom(String),
}

impl Profile {
    pub const BUILTINS: [Profile; 6] = [
        Profile::Productivity,
        Profile::Developer,
        Profile::Gaming,
        Profile::Creator,
        Profile::Minimal,
        Profile::PowerUser,
    ];

    pub fn label(&self) -> String {
        match self {
            Profile::Productivity => "Productivity".into(),
            Profile::Developer => "Developer".into(),
            Profile::Gaming => "Gaming".into(),
            Profile::Creator => "Creator".into(),
            Profile::Minimal => "Minimal".into(),
            Profile::PowerUser => "Power User".into(),
            Profile::Custom(name) => name.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotchMode {
    Hidden,
    Compact,
    Full,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProfileSpec {
    pub profile: Profile,
    pub dock_visible: bool,
    pub dock_icon_size: f32,
    pub dock_auto_hide: bool,
    pub notch: NotchMode,
    /// Widget ids shown on the desktop for this profile.
    pub widgets: &'static [&'static str],
    pub focus_mode: bool,
    pub reduce_animations: bool,
    /// Capture the backdrop for real refraction (false saves GPU while gaming).
    pub glass_capture: bool,
}

impl ProfileSpec {
    pub fn builtin(profile: &Profile) -> ProfileSpec {
        let base = ProfileSpec {
            profile: profile.clone(),
            dock_visible: true,
            dock_icon_size: 44.0,
            dock_auto_hide: true,
            notch: NotchMode::Full,
            widgets: &["clock", "cpu-utilization", "ram-usage", "now-playing"],
            focus_mode: false,
            reduce_animations: false,
            glass_capture: true,
        };
        match profile {
            Profile::Productivity => ProfileSpec {
                widgets: &[
                    "clock",
                    "calendar",
                    "appointments",
                    "todo",
                    "cpu-utilization",
                ],
                focus_mode: true,
                ..base
            },
            Profile::Developer => ProfileSpec {
                widgets: &[
                    "clock",
                    "cpu-utilization",
                    "ram-usage",
                    "gpu-utilization",
                    "terminal",
                    "repo-status",
                    "ai-agent",
                    "network-latency",
                ],
                dock_icon_size: 42.0,
                ..base
            },
            Profile::Gaming => ProfileSpec {
                dock_visible: false,
                notch: NotchMode::Compact,
                widgets: &["gpu-utilization", "gpu-temperature", "cpu-utilization"],
                // Full-screen games must not pay for backdrop capture.
                glass_capture: false,
                dock_auto_hide: true,
                ..base
            },
            Profile::Creator => ProfileSpec {
                widgets: &[
                    "now-playing",
                    "album-art",
                    "recent-files",
                    "file-transfer-monitor",
                    "screen-recording",
                    "cpu-utilization",
                ],
                dock_icon_size: 48.0,
                ..base
            },
            Profile::Minimal => ProfileSpec {
                dock_visible: true,
                dock_icon_size: 38.0,
                notch: NotchMode::Compact,
                widgets: &["clock"],
                reduce_animations: true,
                ..base
            },
            Profile::PowerUser => ProfileSpec {
                widgets: &[
                    "cpu-utilization",
                    "gpu-utilization",
                    "gpu-vram",
                    "ram-usage",
                    "disk-activity",
                    "network-history",
                    "upload-speed",
                    "download-speed",
                    "system-alerts",
                ],
                dock_icon_size: 46.0,
                ..base
            },
            Profile::Custom(_) => base,
        }
    }
}

/// Context evaluated by auto-activation rules.
#[derive(Clone, Debug, Default)]
pub struct RuleContext {
    pub hour: u8,
    pub minute: u8,
    pub weekday: u8,
    pub monitor_count: u8,
    pub active_app: Option<String>,
    pub on_battery: bool,
    pub fullscreen_app: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "kebab-case")]
pub enum RuleKind {
    /// Hours in `HH:MM-HH:MM`, overnight ranges supported.
    TimeWindow(String),
    /// Substring match against the foreground executable name (case-insensitive).
    ActiveApp(String),
    /// Exact monitor count.
    MonitorCount(u8),
    /// Runs on battery.
    OnBattery,
    /// A fullscreen app is in the foreground.
    Fullscreen,
    /// Weekday list, e.g. "1,2,3,4,5".
    Weekdays(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutoRule {
    pub profile: Profile,
    pub rule: RuleKind,
}

fn parse_time(s: &str) -> Option<u16> {
    let (h, m) = s.split_once(':')?;
    Some(h.trim().parse::<u16>().ok()? * 60 + m.trim().parse::<u16>().ok()?)
}

pub fn matches(rule: &RuleKind, ctx: &RuleContext) -> bool {
    match rule {
        RuleKind::TimeWindow(spec) => {
            let (from, to) = match spec.split_once('-') {
                Some(p) => p,
                None => return false,
            };
            let (Some(from), Some(to)) = (parse_time(from), parse_time(to)) else {
                return false;
            };
            let now = ctx.hour as u16 * 60 + ctx.minute as u16;
            if from <= to {
                now >= from && now < to
            } else {
                // Overnight window, e.g. 22:00-06:00.
                now >= from || now < to
            }
        }
        RuleKind::ActiveApp(name) => ctx
            .active_app
            .as_ref()
            .map(|a| a.to_lowercase().contains(&name.to_lowercase()))
            .unwrap_or(false),
        RuleKind::MonitorCount(n) => ctx.monitor_count == *n,
        RuleKind::OnBattery => ctx.on_battery,
        RuleKind::Fullscreen => ctx.fullscreen_app,
        RuleKind::Weekdays(list) => list
            .split(',')
            .filter_map(|d| d.trim().parse::<u8>().ok())
            .any(|d| d == ctx.weekday),
    }
}

/// First matching rule wins; no match leaves the current profile alone.
pub fn select(rules: &[AutoRule], ctx: &RuleContext) -> Option<Profile> {
    rules
        .iter()
        .find(|r| matches(&r.rule, ctx))
        .map(|r| r.profile.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_builtins_with_sane_deltas() {
        assert_eq!(Profile::BUILTINS.len(), 6);
        for p in Profile::BUILTINS {
            let spec = ProfileSpec::builtin(&p);
            assert!(!spec.widgets.is_empty(), "{} has no widgets", p.label());
            assert!(spec.dock_icon_size >= 32.0 && spec.dock_icon_size <= 64.0);
        }
    }

    #[test]
    fn gaming_profile_is_the_quiet_one() {
        let gaming = ProfileSpec::builtin(&Profile::Gaming);
        assert!(!gaming.dock_visible);
        assert!(!gaming.glass_capture, "gaming must not capture the desktop");
        assert_eq!(gaming.notch, NotchMode::Compact);
        let power = ProfileSpec::builtin(&Profile::PowerUser);
        assert!(power.widgets.len() > gaming.widgets.len());
    }

    #[test]
    fn minimal_profile_reduces_motion() {
        let minimal = ProfileSpec::builtin(&Profile::Minimal);
        assert!(minimal.reduce_animations);
        assert_eq!(minimal.notch, NotchMode::Compact);
        assert_eq!(minimal.widgets.len(), 1);
    }

    #[test]
    fn time_windows_handle_daytime_and_overnight() {
        let noon = RuleContext {
            hour: 12,
            minute: 30,
            ..Default::default()
        };
        assert!(matches(&RuleKind::TimeWindow("09:00-17:00".into()), &noon));
        assert!(!matches(&RuleKind::TimeWindow("18:00-23:00".into()), &noon));
        let late = RuleContext {
            hour: 23,
            minute: 15,
            ..Default::default()
        };
        assert!(matches(&RuleKind::TimeWindow("22:00-06:00".into()), &late));
        let early = RuleContext {
            hour: 5,
            minute: 0,
            ..Default::default()
        };
        assert!(matches(&RuleKind::TimeWindow("22:00-06:00".into()), &early));
        assert!(!matches(&RuleKind::TimeWindow("garbage".into()), &late));
    }

    #[test]
    fn other_rule_kinds_match_context() {
        let ctx = RuleContext {
            hour: 9,
            minute: 0,
            weekday: 3,
            monitor_count: 2,
            active_app: Some("C:\\Games\\game.exe".into()),
            on_battery: true,
            fullscreen_app: true,
        };
        assert!(matches(&RuleKind::ActiveApp("game.exe".into()), &ctx));
        assert!(!matches(&RuleKind::ActiveApp("notepad".into()), &ctx));
        assert!(matches(&RuleKind::MonitorCount(2), &ctx));
        assert!(!matches(&RuleKind::MonitorCount(1), &ctx));
        assert!(matches(&RuleKind::OnBattery, &ctx));
        assert!(matches(&RuleKind::Fullscreen, &ctx));
        assert!(matches(&RuleKind::Weekdays("1,3,5".into()), &ctx));
        assert!(!matches(&RuleKind::Weekdays("2,4".into()), &ctx));
    }

    #[test]
    fn first_matching_rule_wins_and_no_match_returns_none() {
        let rules = vec![
            AutoRule {
                profile: Profile::Gaming,
                rule: RuleKind::ActiveApp("game.exe".into()),
            },
            AutoRule {
                profile: Profile::Developer,
                rule: RuleKind::ActiveApp("code".into()),
            },
        ];
        let gaming = RuleContext {
            active_app: Some("game.exe".into()),
            ..Default::default()
        };
        assert_eq!(select(&rules, &gaming), Some(Profile::Gaming));
        let dev = RuleContext {
            active_app: Some("code.exe".into()),
            ..Default::default()
        };
        assert_eq!(select(&rules, &dev), Some(Profile::Developer));
        assert_eq!(select(&rules, &RuleContext::default()), None);
    }

    #[test]
    fn custom_profiles_get_their_name() {
        let custom = ProfileSpec::builtin(&Profile::Custom("Streaming".into()));
        assert_eq!(custom.profile.label(), "Streaming");
        assert!(custom.dock_visible);
    }
}
