//! # AETHER UI behaviour
//!
//! Pure behaviour for the three surfaces that define the desktop experience: the
//! dynamic notch, the dock, and profiles. No GPU types here — the renderer asks these
//! modules what to draw, so the same rules apply on every monitor and every DPI.

pub mod dock;
pub mod notch;
pub mod profiles;

pub use dock::{DockEdge, DockItem, DockLayout, HideReason, HideRules};
pub use notch::{Activity, Notch, NotchGeometry, NotchState};
pub use profiles::{AutoRule, NotchMode, Profile, ProfileSpec, RuleContext, RuleKind};

/// Multi-monitor work area bookkeeping: which monitor a surface belongs to, and
/// whether it should be mirrored to every display.
#[derive(Clone, Debug, PartialEq)]
pub struct MonitorLayout {
    /// Named monitors with their DIP work areas.
    pub monitors: Vec<(String, aether_core::geom::Rect)>,
    pub primary: String,
    pub mirror_all: bool,
}

impl MonitorLayout {
    pub fn primary_rect(&self) -> Option<aether_core::geom::Rect> {
        self.monitors
            .iter()
            .find(|(n, _)| *n == self.primary)
            .map(|(_, r)| *r)
    }

    /// Monitors a surface should be drawn on.
    pub fn targets(&self, surface_monitor: &str) -> Vec<&(String, aether_core::geom::Rect)> {
        if self.mirror_all {
            self.monitors.iter().collect()
        } else if surface_monitor == "primary" {
            self.monitors
                .iter()
                .filter(|(n, _)| *n == self.primary)
                .collect()
        } else if surface_monitor == "all" {
            self.monitors.iter().collect()
        } else {
            let exact: Vec<_> = self
                .monitors
                .iter()
                .filter(|(n, _)| n == surface_monitor)
                .collect();
            if exact.is_empty() {
                self.monitors
                    .iter()
                    .filter(|(n, _)| *n == self.primary)
                    .collect()
            } else {
                exact
            }
        }
    }

    /// Identify the monitor containing a point (for "open the dock on the display
    /// where the cursor is").
    pub fn monitor_at(&self, point: aether_core::geom::Point) -> Option<&str> {
        self.monitors
            .iter()
            .find(|(_, r)| r.contains(point))
            .map(|(n, _)| n.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aether_core::geom::{Point, Rect};

    fn layout() -> MonitorLayout {
        MonitorLayout {
            monitors: vec![
                ("primary".into(), Rect::new(0.0, 0.0, 2560.0, 1440.0)),
                ("secondary".into(), Rect::new(2560.0, 0.0, 1920.0, 1080.0)),
            ],
            primary: "primary".into(),
            mirror_all: false,
        }
    }

    #[test]
    fn primary_and_named_monitor_targeting() {
        let l = layout();
        assert_eq!(l.targets("primary").len(), 1);
        assert_eq!(l.targets("secondary")[0].0, "secondary");
        // Unknown names fall back to primary rather than disappearing.
        assert_eq!(l.targets("ghost")[0].0, "primary");
        assert_eq!(l.primary_rect().unwrap().w, 2560.0);
    }

    #[test]
    fn mirroring_draws_on_every_display() {
        let mut l = layout();
        l.mirror_all = true;
        assert_eq!(l.targets("primary").len(), 2);
        assert_eq!(l.targets("all").len(), 2);
    }

    #[test]
    fn monitor_lookup_by_point() {
        let l = layout();
        assert_eq!(l.monitor_at(Point::new(100.0, 100.0)), Some("primary"));
        assert_eq!(l.monitor_at(Point::new(2600.0, 500.0)), Some("secondary"));
        assert_eq!(l.monitor_at(Point::new(-10.0, -10.0)), None);
    }
}
