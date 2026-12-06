//! Polling scheduler.
//!
//! Idle cost is the difference between a desktop suite and a space heater. The rules:
//! hidden widgets are not polled at all, unconfigured/unavailable ones are not polled,
//! failures back off exponentially, and no widget may poll faster than the configured
//! floor. The UI asks `due()` once per tick instead of owning timers per widget.

use std::collections::BTreeMap;

use aether_sysinfo::{Availability, Capabilities, Capability};

use crate::registry::{self, WidgetDef};

#[derive(Clone, Debug, PartialEq)]
pub enum WidgetValue {
    /// No value yet (first poll pending).
    Loading,
    Text(String),
    Number(f64),
    Series(Vec<f32>),
    /// The honest state: this widget cannot show real data and says why.
    Unavailable(String),
}

impl WidgetValue {
    pub fn unavailable_reason(&self) -> Option<&str> {
        match self {
            WidgetValue::Unavailable(r) => Some(r),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct WidgetState {
    pub id: &'static str,
    pub enabled: bool,
    pub visible: bool,
    pub last_poll_ms: u64,
    pub failures: u32,
    pub value: WidgetValue,
}

impl WidgetState {
    fn new(def: &WidgetDef) -> Self {
        Self {
            id: def.id,
            enabled: false,
            visible: false,
            last_poll_ms: 0,
            failures: 0,
            value: WidgetValue::Loading,
        }
    }
}

pub struct Scheduler {
    states: BTreeMap<&'static str, WidgetState>,
    pub suspend_when_hidden: bool,
    pub min_poll_ms: u64,
    pub max_backoff_ms: u64,
}

impl Scheduler {
    pub fn new(suspend_when_hidden: bool, min_poll_ms: u64) -> Self {
        let states = registry::WIDGETS
            .iter()
            .map(|def| (def.id, WidgetState::new(def)))
            .collect();
        Self {
            states,
            suspend_when_hidden,
            min_poll_ms: min_poll_ms.max(16),
            max_backoff_ms: 15 * 60 * 1000,
        }
    }

    pub fn state(&self, id: &str) -> Option<&WidgetState> {
        self.states.get(id)
    }

    pub fn states(&self) -> impl Iterator<Item = &WidgetState> {
        self.states.values()
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) {
        if let Some(s) = self.states.get_mut(id) {
            s.enabled = enabled;
            if enabled {
                // Poll immediately on enable so the widget does not look broken.
                s.last_poll_ms = 0;
            } else {
                s.value = WidgetValue::Loading;
            }
        }
    }

    pub fn set_visible(&mut self, id: &str, visible: bool) {
        if let Some(s) = self.states.get_mut(id) {
            s.visible = visible;
        }
    }

    /// Mark every widget of a surface visible/hidden at once (e.g. the notch collapses).
    pub fn set_surface_visible(&mut self, surface: crate::registry::Surface, visible: bool) {
        for def in registry::WIDGETS {
            if def.surfaces.contains(&surface) {
                if let Some(s) = self.states.get_mut(def.id) {
                    s.visible = visible;
                }
            }
        }
    }

    /// The interval this widget should use right now, including backoff.
    pub fn interval_for(&self, id: &str) -> Option<u64> {
        let def = registry::get(id)?;
        let state = self.states.get(id)?;
        let base = def.poll_ms.max(self.min_poll_ms);
        if state.failures == 0 {
            return Some(base);
        }
        // Cap the exponent so a long outage lands on max_backoff_ms rather than
        // overflowing the shift.
        let factor = 1u64 << state.failures.min(9);
        Some(base.saturating_mul(factor).min(self.max_backoff_ms))
    }

    /// Should this widget poll at `now_ms`?
    pub fn due(&self, id: &str, now_ms: u64, caps: &Capabilities) -> bool {
        let def = match registry::get(id) {
            Some(d) => d,
            None => return false,
        };
        let state = match self.states.get(id) {
            Some(s) => s,
            None => return false,
        };
        if !state.enabled {
            return false;
        }
        if self.suspend_when_hidden && !state.visible {
            return false;
        }
        if needs_unavailable(def, caps).is_some() {
            return false;
        }
        let interval = self.interval_for(id).unwrap_or(def.poll_ms);
        now_ms.saturating_sub(state.last_poll_ms) >= interval
    }

    /// Record a successful poll.
    pub fn record_poll(&mut self, id: &str, now_ms: u64, value: WidgetValue) {
        if let Some(s) = self.states.get_mut(id) {
            s.last_poll_ms = now_ms;
            s.failures = 0;
            s.value = value;
        }
    }

    /// Record a failed poll; the interval backs off so a broken provider is not hammered.
    pub fn record_failure(&mut self, id: &str, now_ms: u64, reason: impl Into<String>) {
        if let Some(s) = self.states.get_mut(id) {
            s.last_poll_ms = now_ms;
            s.failures = s.failures.saturating_add(1);
            s.value = WidgetValue::Unavailable(reason.into());
        }
    }

    /// Set the unavailable state from capability reporting, without a poll.
    pub fn report_capabilities(&mut self, caps: &Capabilities) {
        for def in registry::WIDGETS {
            if let Some(reason) = needs_unavailable(def, caps) {
                if let Some(s) = self.states.get_mut(def.id) {
                    s.value = WidgetValue::Unavailable(reason);
                    s.failures = 0;
                }
            }
        }
    }

    /// Widgets that should be polled this tick, in stable order.
    pub fn due_widgets(&self, now_ms: u64, caps: &Capabilities) -> Vec<&'static str> {
        registry::WIDGETS
            .iter()
            .filter(|d| self.due(d.id, now_ms, caps))
            .map(|d| d.id)
            .collect()
    }
}

fn needs_unavailable(def: &WidgetDef, caps: &Capabilities) -> Option<String> {
    for cap in def.requires {
        if let Availability::Unavailable(reason) = caps.get(*cap) {
            return Some(format!("{} unavailable: {reason}", Capability::label(*cap)));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps_with(available: &[Capability]) -> Capabilities {
        let mut caps = Capabilities::new();
        for c in available {
            caps.allow(*c);
        }
        caps
    }

    #[test]
    fn nothing_polls_until_enabled_and_visible() {
        let caps = caps_with(&[Capability::CpuUtilization]);
        let mut s = Scheduler::new(true, 250);
        assert!(!s.due("cpu-utilization", 10_000, &caps));
        s.set_enabled("cpu-utilization", true);
        assert!(
            !s.due("cpu-utilization", 10_000, &caps),
            "hidden widgets are suspended"
        );
        s.set_visible("cpu-utilization", true);
        assert!(s.due("cpu-utilization", 5_000, &caps));
    }

    #[test]
    fn hidden_widgets_stop_polling_when_suspension_is_on() {
        let caps = caps_with(&[Capability::NetworkThroughput]);
        let mut s = Scheduler::new(true, 250);
        s.set_enabled("download-speed", true);
        s.set_visible("download-speed", true);
        s.record_poll("download-speed", 1_000, WidgetValue::Number(1.0));
        s.set_visible("download-speed", false);
        assert!(!s.due("download-speed", 10_000_000, &caps));
        // With suspension disabled (developer setting) it keeps polling.
        let mut s2 = Scheduler::new(false, 250);
        s2.set_enabled("download-speed", true);
        s2.record_poll("download-speed", 1_000, WidgetValue::Number(1.0));
        assert!(s2.due("download-speed", 10_000_000, &caps));
    }

    #[test]
    fn unavailable_capability_blocks_polling_and_explains_why() {
        let caps = caps_with(&[Capability::CpuUtilization]);
        let mut s = Scheduler::new(true, 250);
        s.set_enabled("cpu-temperature", true);
        s.set_visible("cpu-temperature", true);
        assert!(!s.due("cpu-temperature", 10_000_000, &caps));
        s.report_capabilities(&caps);
        let reason = s
            .state("cpu-temperature")
            .unwrap()
            .value
            .unavailable_reason()
            .unwrap();
        assert!(reason.contains("not reported"), "{reason}");
    }

    #[test]
    fn failures_back_off_exponentially_and_cap() {
        let _caps = caps_with(&[Capability::NetworkLatency]);
        let mut s = Scheduler::new(true, 250);
        s.set_enabled("network-latency", true);
        s.set_visible("network-latency", true);
        let base = s.interval_for("network-latency").unwrap();
        assert_eq!(base, 5000);
        s.record_failure("network-latency", 0, "provider error");
        assert_eq!(s.interval_for("network-latency").unwrap(), base * 2);
        s.record_failure("network-latency", 0, "provider error");
        assert_eq!(s.interval_for("network-latency").unwrap(), base * 4);
        for _ in 0..20 {
            s.record_failure("network-latency", 0, "provider error");
        }
        assert_eq!(s.interval_for("network-latency").unwrap(), s.max_backoff_ms);
        // A success resets the backoff.
        s.record_poll("network-latency", 0, WidgetValue::Number(12.0));
        assert_eq!(s.interval_for("network-latency").unwrap(), base);
        assert_eq!(s.state("network-latency").unwrap().failures, 0);
    }

    #[test]
    fn minimum_poll_floor_is_respected() {
        let s = Scheduler::new(true, 100);
        // audio-visualizer asks for 33 ms but the floor is 100 ms.
        assert_eq!(s.interval_for("audio-visualizer"), Some(100));
        let s = Scheduler::new(true, 16);
        assert_eq!(s.interval_for("audio-visualizer"), Some(33));
    }

    #[test]
    fn due_widgets_are_stable_and_bounded() {
        let caps = caps_with(&[]);
        let mut s = Scheduler::new(true, 250);
        for id in ["clock", "cpu-utilization", "now-playing"] {
            s.set_enabled(id, true);
            s.set_visible(id, true);
        }
        let due = s.due_widgets(100_000, &caps);
        // clock and now-playing need no capabilities; cpu-utilization does.
        assert_eq!(due, vec!["clock", "now-playing"]);
        for id in &due {
            s.record_poll(id, 100_000, WidgetValue::Text("x".into()));
        }
        assert!(s.due_widgets(100_100, &caps).is_empty());
    }

    #[test]
    fn surface_visibility_toggles_at_once() {
        let mut s = Scheduler::new(true, 250);
        s.set_surface_visible(crate::registry::Surface::Notch, true);
        let visible: Vec<_> = s.states().filter(|st| st.visible).map(|st| st.id).collect();
        assert!(visible.contains(&"now-playing"));
        s.set_surface_visible(crate::registry::Surface::Notch, false);
        assert!(s.states().all(|st| !st.visible));
    }
}
