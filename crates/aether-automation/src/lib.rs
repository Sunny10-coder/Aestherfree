//! # AETHER Automation
//!
//! A small, auditable trigger/action engine. The important design choices:
//!
//! * Actions are an enum, not arbitrary scripts. A rule cannot name a command line;
//!   it can only invoke a pre-approved command by id, and only when the user has
//!   enabled shell commands in settings.
//! * Thresholds are edge-triggered (with hysteresis) so a CPU at 80% does not fire
//!   sixty times a second.
//! * Every run is recorded with its outcome, and a single emergency switch disables
//!   the whole engine.

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "kebab-case")]
pub enum Trigger {
    /// Fires when an executable starts.
    AppLaunched(String),
    AppClosed(String),
    /// A path matching a glob-ish suffix is created / modified.
    FileCreated(String),
    FileModified(String),
    DeviceConnected(String),
    MonitorConnected(u8),
    /// `HH:MM` local time.
    Schedule(String),
    /// A registered global hotkey id.
    Hotkey(String),
    CpuAbove(u8),
    GpuAbove(u8),
    BatteryBelow(u8),
    NetworkConnected(String),
    WorkspaceChanged(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "kebab-case")]
pub enum Action {
    OpenApp(String),
    /// Approved command id from the user's command list, never a raw command line.
    RunApprovedCommand(String),
    SwitchProfile(String),
    Notify(String),
    LaunchWorkspace(String),
    /// Must be a documented, reversible setting key.
    SetSetting {
        key: String,
        value: String,
    },
    /// Organise files matching `suffix` from `from` into `to`.
    MoveFiles {
        from: String,
        to: String,
        suffix: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub trigger: Trigger,
    pub actions: Vec<Action>,
    pub cooldown_secs: u64,
    /// Destructive actions ask first, even when the engine is enabled.
    pub requires_confirmation: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionCategory {
    Safe,
    ShellCommand,
    Destructive,
}

impl Action {
    pub fn category(&self) -> ActionCategory {
        match self {
            Action::RunApprovedCommand(_) => ActionCategory::ShellCommand,
            Action::MoveFiles { .. } => ActionCategory::Destructive,
            _ => ActionCategory::Safe,
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Action::OpenApp(a) => format!("open {a}"),
            Action::RunApprovedCommand(c) => format!("run approved command {c}"),
            Action::SwitchProfile(p) => format!("switch to the {p} profile"),
            Action::Notify(m) => format!("notify: {m}"),
            Action::LaunchWorkspace(w) => format!("launch workspace {w}"),
            Action::SetSetting { key, value } => format!("set {key} = {value}"),
            Action::MoveFiles { from, to, suffix } => format!("move *{suffix} from {from} to {to}"),
        }
    }
}

/// An event delivered to the engine by the platform layer.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    AppLaunched(String),
    AppClosed(String),
    FileCreated(String),
    FileModified(String),
    DeviceConnected(String),
    MonitorConnected(u8),
    Clock { hour: u8, minute: u8 },
    Hotkey(String),
    Cpu(u8),
    Gpu(u8),
    Battery(u8),
    Network(String),
    Workspace(String),
}

impl Event {
    fn matches(&self, trigger: &Trigger) -> bool {
        match (self, trigger) {
            (Event::AppLaunched(e), Trigger::AppLaunched(t)) => eq_name(e, t),
            (Event::AppClosed(e), Trigger::AppClosed(t)) => eq_name(e, t),
            (Event::FileCreated(e), Trigger::FileCreated(t)) => eq_name(e, t),
            (Event::FileModified(e), Trigger::FileModified(t)) => eq_name(e, t),
            (Event::DeviceConnected(e), Trigger::DeviceConnected(t)) => eq_name(e, t),
            (Event::MonitorConnected(n), Trigger::MonitorConnected(t)) => n == t,
            (Event::Clock { hour, minute }, Trigger::Schedule(t)) => {
                let now = format!("{hour:02}:{minute:02}");
                now == *t
            }
            (Event::Hotkey(e), Trigger::Hotkey(t)) => e == t,
            (Event::Cpu(v), Trigger::CpuAbove(t)) => v >= t,
            (Event::Gpu(v), Trigger::GpuAbove(t)) => v >= t,
            (Event::Battery(v), Trigger::BatteryBelow(t)) => v <= t,
            (Event::Network(e), Trigger::NetworkConnected(t)) => eq_name(e, t),
            (Event::Workspace(e), Trigger::WorkspaceChanged(t)) => eq_name(e, t),
            _ => false,
        }
    }
}

fn eq_name(event_value: &str, pattern: &str) -> bool {
    event_value.to_lowercase().contains(&pattern.to_lowercase())
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedAction {
    pub rule_id: String,
    pub rule_name: String,
    pub action: Action,
    pub needs_confirmation: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RunRecord {
    pub rule_id: String,
    pub action: String,
    pub at_unix: u64,
    pub ok: bool,
    pub note: String,
}

#[derive(Clone, Debug)]
pub struct Engine {
    pub enabled: bool,
    pub emergency_disabled: bool,
    pub allow_shell_commands: bool,
    pub max_runs_per_minute: u32,
    rules: Vec<Rule>,
    last_run: BTreeMap<String, u64>,
    recent: VecDeque<u64>,
    pub history: VecDeque<RunRecord>,
    /// Yellow/red hysteresis state per threshold rule, so the action fires on the
    /// crossing edge rather than on every sample above the line.
    armed: BTreeMap<String, bool>,
}

impl Default for Engine {
    fn default() -> Self {
        Self {
            enabled: false,
            emergency_disabled: false,
            allow_shell_commands: false,
            max_runs_per_minute: 30,
            rules: Vec::new(),
            last_run: BTreeMap::new(),
            recent: VecDeque::new(),
            history: VecDeque::new(),
            armed: BTreeMap::new(),
        }
    }
}

impl Engine {
    pub fn with_rules(rules: Vec<Rule>) -> Self {
        Self {
            rules,
            ..Default::default()
        }
    }

    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    pub fn set_rules(&mut self, rules: Vec<Rule>) {
        self.rules = rules;
        self.armed.clear();
    }

    fn rate_limited(&self, now: u64) -> bool {
        self.recent
            .iter()
            .filter(|t| now.saturating_sub(**t) < 60)
            .count()
            >= self.max_runs_per_minute as usize
    }

    /// Evaluate one event. Returns the actions the caller should perform (or ask the
    /// user to confirm).
    pub fn on_event(&mut self, event: &Event, now_unix: u64) -> Vec<PlannedAction> {
        if self.emergency_disabled || !self.enabled {
            return Vec::new();
        }
        let mut planned = Vec::new();
        // Rules are cloned so the engine can record history and cooldowns while
        // iterating; rule counts are small and this keeps the borrow checker honest.
        let rules = self.rules.clone();
        for rule in &rules {
            if !rule.enabled || !event.matches(&rule.trigger) {
                continue;
            }
            // Edge-triggered thresholds: only fire when crossing the line.
            if matches!(
                rule.trigger,
                Trigger::CpuAbove(_) | Trigger::GpuAbove(_) | Trigger::BatteryBelow(_)
            ) {
                let armed = self.armed.entry(rule.id.clone()).or_insert(true);
                if !*armed {
                    continue;
                }
                *armed = false;
            }
            let last = self.last_run.get(&rule.id).copied().unwrap_or(0);
            if now_unix.saturating_sub(last) < rule.cooldown_secs {
                continue;
            }
            if self.rate_limited(now_unix) {
                self.note(rule, "rate limited", now_unix, false);
                continue;
            }
            self.last_run.insert(rule.id.clone(), now_unix);
            self.recent.push_back(now_unix);
            while self.recent.len() > 256 {
                self.recent.pop_front();
            }
            for action in &rule.actions {
                if action.category() == ActionCategory::ShellCommand && !self.allow_shell_commands {
                    self.note(
                        rule,
                        "shell commands are disabled in settings",
                        now_unix,
                        false,
                    );
                    continue;
                }
                planned.push(PlannedAction {
                    rule_id: rule.id.clone(),
                    rule_name: rule.name.clone(),
                    action: action.clone(),
                    needs_confirmation: rule.requires_confirmation
                        || action.category() == ActionCategory::Destructive,
                });
            }
        }
        planned
    }

    /// Re-arm threshold rules after the value recovers (called by the telemetry loop).
    pub fn on_threshold_recovered(&mut self, rule_id: &str) {
        self.armed.insert(rule_id.to_string(), true);
    }

    fn note(&mut self, rule: &Rule, action: &str, now: u64, ok: bool) {
        self.history.push_back(RunRecord {
            rule_id: rule.id.clone(),
            action: action.to_string(),
            at_unix: now,
            ok,
            note: String::new(),
        });
        while self.history.len() > 200 {
            self.history.pop_front();
        }
    }

    pub fn record_outcome(&mut self, rule_id: &str, action: &str, now: u64, ok: bool, note: &str) {
        self.history.push_back(RunRecord {
            rule_id: rule_id.to_string(),
            action: action.to_string(),
            at_unix: now,
            ok,
            note: note.to_string(),
        });
        while self.history.len() > 200 {
            self.history.pop_front();
        }
    }

    pub fn emergency_stop(&mut self) {
        self.emergency_disabled = true;
    }

    pub fn resume(&mut self) {
        self.emergency_disabled = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(id: &str, trigger: Trigger, action: Action) -> Rule {
        Rule {
            id: id.into(),
            name: id.into(),
            enabled: true,
            trigger,
            actions: vec![action],
            cooldown_secs: 0,
            requires_confirmation: false,
        }
    }

    fn engine(rules: Vec<Rule>) -> Engine {
        let mut e = Engine::with_rules(rules);
        e.enabled = true;
        e
    }

    #[test]
    fn disabled_engine_does_nothing() {
        let mut e = Engine::with_rules(vec![rule(
            "r",
            Trigger::Hotkey("x".into()),
            Action::Notify("hi".into()),
        )]);
        assert!(e.on_event(&Event::Hotkey("x".into()), 0).is_empty());
        e.enabled = true;
        assert_eq!(e.on_event(&Event::Hotkey("x".into()), 0).len(), 1);
    }

    #[test]
    fn emergency_stop_blocks_everything_until_resumed() {
        let mut e = engine(vec![rule(
            "r",
            Trigger::Hotkey("x".into()),
            Action::Notify("hi".into()),
        )]);
        e.emergency_stop();
        assert!(e.on_event(&Event::Hotkey("x".into()), 0).is_empty());
        e.resume();
        assert_eq!(e.on_event(&Event::Hotkey("x".into()), 0).len(), 1);
    }

    #[test]
    fn shell_actions_are_gated_by_settings() {
        let mut e = engine(vec![rule(
            "r",
            Trigger::AppClosed("setup.exe".into()),
            Action::RunApprovedCommand("cleanup".into()),
        )]);
        assert!(e
            .on_event(&Event::AppClosed("setup.exe".into()), 100)
            .is_empty());
        e.allow_shell_commands = true;
        assert_eq!(
            e.on_event(&Event::AppClosed("setup.exe".into()), 200).len(),
            1
        );
    }

    #[test]
    fn destructive_actions_need_confirmation() {
        let mut e = engine(vec![rule(
            "r",
            Trigger::FileModified(".png".into()),
            Action::MoveFiles {
                from: "C:\\inbox".into(),
                to: "C:\\art".into(),
                suffix: ".png".into(),
            },
        )]);
        let planned = e.on_event(&Event::FileModified("C:\\inbox\\a.png".into()), 10);
        assert_eq!(planned.len(), 1);
        assert!(planned[0].needs_confirmation);
    }

    #[test]
    fn cooldown_prevents_repeat_firing() {
        let mut r = rule(
            "r",
            Trigger::Hotkey("x".into()),
            Action::Notify("hi".into()),
        );
        r.cooldown_secs = 60;
        let mut e = engine(vec![r]);
        assert_eq!(e.on_event(&Event::Hotkey("x".into()), 100).len(), 1);
        assert!(e.on_event(&Event::Hotkey("x".into()), 130).is_empty());
        assert_eq!(e.on_event(&Event::Hotkey("x".into()), 200).len(), 1);
    }

    #[test]
    fn rate_limit_stops_a_runaway_loop() {
        let mut e = engine(vec![rule(
            "r",
            Trigger::Hotkey("x".into()),
            Action::Notify("hi".into()),
        )]);
        e.max_runs_per_minute = 3;
        for i in 0..10 {
            e.on_event(&Event::Hotkey("x".into()), 1_000 + i);
        }
        assert!(e.history.iter().any(|r| !r.ok && r.action.contains("rate")));
    }

    #[test]
    fn threshold_triggers_fire_once_per_crossing() {
        let mut e = engine(vec![
            rule("cpu", Trigger::CpuAbove(90), Action::Notify("hot".into())),
            rule(
                "bat",
                Trigger::BatteryBelow(15),
                Action::Notify("low".into()),
            ),
        ]);
        assert_eq!(e.on_event(&Event::Cpu(95), 10).len(), 1);
        assert!(
            e.on_event(&Event::Cpu(97), 20).is_empty(),
            "still above the line"
        );
        e.on_threshold_recovered("cpu");
        assert_eq!(e.on_event(&Event::Cpu(96), 30).len(), 1);
        assert_eq!(e.on_event(&Event::Battery(9), 40).len(), 1);
        assert!(e.on_event(&Event::Battery(7), 50).is_empty());
    }

    #[test]
    fn trigger_matching_is_case_insensitive_and_substring() {
        let mut e = engine(vec![rule(
            "r",
            Trigger::AppLaunched("code.exe".into()),
            Action::SwitchProfile("developer".into()),
        )]);
        assert_eq!(
            e.on_event(&Event::AppLaunched(r"C:\Apps\Code.exe".into()), 0)
                .len(),
            1
        );
        assert!(e
            .on_event(&Event::AppLaunched(r"C:\Apps\notepad.exe".into()), 0)
            .is_empty());
    }

    #[test]
    fn schedule_and_monitor_triggers() {
        let mut e = engine(vec![
            rule(
                "sched",
                Trigger::Schedule("09:30".into()),
                Action::Notify("standup".into()),
            ),
            rule(
                "mon",
                Trigger::MonitorConnected(3),
                Action::Notify("triple".into()),
            ),
        ]);
        assert_eq!(
            e.on_event(
                &Event::Clock {
                    hour: 9,
                    minute: 30
                },
                0
            )
            .len(),
            1
        );
        assert!(e
            .on_event(
                &Event::Clock {
                    hour: 9,
                    minute: 31
                },
                0
            )
            .is_empty());
        assert_eq!(e.on_event(&Event::MonitorConnected(3), 0).len(), 1);
        assert!(e.on_event(&Event::MonitorConnected(2), 0).is_empty());
    }

    #[test]
    fn disabled_rules_are_skipped() {
        let mut r = rule(
            "r",
            Trigger::Hotkey("x".into()),
            Action::Notify("hi".into()),
        );
        r.enabled = false;
        let mut e = engine(vec![r]);
        assert!(e.on_event(&Event::Hotkey("x".into()), 0).is_empty());
    }

    #[test]
    fn history_is_bounded() {
        let mut e = engine(vec![rule(
            "r",
            Trigger::Hotkey("x".into()),
            Action::Notify("hi".into()),
        )]);
        for i in 0..500 {
            e.record_outcome("r", "notify", i, true, "");
        }
        assert_eq!(e.history.len(), 200);
        assert_eq!(e.history.back().unwrap().at_unix, 499);
    }
}
