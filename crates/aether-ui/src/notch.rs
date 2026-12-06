//! The dynamic top notch.
//!
//! The notch is a small state machine with priority arbitration and spring-driven
//! geometry. Content changes (media, transfers, timers, warnings) request a state;
//! the notch decides what is actually shown, morphs its rectangle between states at
//! the display refresh rate, and reports a hit-test region. It never reserves desktop
//! work area — the caller keeps `reserve_space` false unless the user asks.

use aether_core::geom::{Corners, Rect, Size};
use aether_core::spring::{Spring, SpringState};
use aether_core::tokens;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activity {
    Media,
    Transfer,
    Timer,
    Calendar,
    Microphone,
    Recording,
    Clipboard,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotchState {
    Idle,
    Compact(Activity),
    Expanded,
    /// Two simultaneous activities, e.g. music + a file transfer.
    Dual(Activity, Activity),
    Notification,
    MediaExpanded,
    TransferExpanded,
    TimerExpanded,
    /// Something needs attention: low battery, thermal warning, failed operation.
    Warning(String),
    /// An extension or app is driving the notch.
    App(String),
}

impl NotchState {
    /// Higher wins when several states compete.
    pub fn priority(&self) -> u8 {
        match self {
            NotchState::Idle => 0,
            NotchState::Compact(_) => 10,
            NotchState::Dual(..) => 20,
            NotchState::MediaExpanded
            | NotchState::TransferExpanded
            | NotchState::TimerExpanded => 30,
            NotchState::Expanded => 40,
            NotchState::Notification => 50,
            NotchState::App(_) => 55,
            NotchState::Warning(_) => 90,
        }
    }

    pub fn is_expanded(&self) -> bool {
        matches!(
            self,
            NotchState::Expanded
                | NotchState::MediaExpanded
                | NotchState::TransferExpanded
                | NotchState::TimerExpanded
                | NotchState::Notification
                | NotchState::App(_)
        )
    }

    pub fn label(&self) -> String {
        match self {
            NotchState::Idle => "idle".into(),
            NotchState::Compact(a) => format!("compact:{a:?}"),
            NotchState::Expanded => "expanded".into(),
            NotchState::Dual(a, b) => format!("dual:{a:?}+{b:?}"),
            NotchState::Notification => "notification".into(),
            NotchState::MediaExpanded => "media".into(),
            NotchState::TransferExpanded => "transfer".into(),
            NotchState::TimerExpanded => "timer".into(),
            NotchState::Warning(w) => format!("warning:{w}"),
            NotchState::App(a) => format!("app:{a}"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct NotchGeometry {
    pub size: Size,
    pub corners: Corners,
}

impl NotchGeometry {
    /// Geometry for a state at an idle width. Width grows with content; height grows
    /// only for expanded states so the notch never covers a strip of the desktop.
    pub fn for_state(state: &NotchState, idle_width: f32, ui_scale: f32) -> NotchGeometry {
        let w = idle_width.max(80.0);
        let (width, height, radius) = match state {
            NotchState::Idle => (
                w * 0.55,
                tokens::NOTCH_IDLE_HEIGHT,
                tokens::NOTCH_IDLE_HEIGHT * 0.5,
            ),
            NotchState::Compact(_) => (
                w,
                tokens::NOTCH_COMPACT_HEIGHT,
                tokens::NOTCH_COMPACT_HEIGHT * 0.5,
            ),
            NotchState::Dual(..) => (
                w * 1.25,
                tokens::NOTCH_COMPACT_HEIGHT,
                tokens::NOTCH_COMPACT_HEIGHT * 0.5,
            ),
            NotchState::Expanded => (
                w * 2.0,
                tokens::NOTCH_EXPANDED_HEIGHT,
                tokens::RADIUS_WINDOW,
            ),
            NotchState::Notification => (w * 1.9, 120.0, tokens::RADIUS_XL),
            NotchState::MediaExpanded => (w * 1.9, 168.0, tokens::RADIUS_XL),
            NotchState::TransferExpanded => (w * 1.9, 140.0, tokens::RADIUS_XL),
            NotchState::TimerExpanded => (w * 1.4, 132.0, tokens::RADIUS_XL),
            NotchState::Warning(_) => (w * 1.6, 92.0, tokens::RADIUS_XL),
            NotchState::App(_) => (w * 1.9, 220.0, tokens::RADIUS_XL),
        };
        let scale = ui_scale.clamp(0.75, 2.5);
        NotchGeometry {
            size: Size::new(width * scale, height * scale),
            corners: Corners::uniform(radius * scale),
        }
    }
}

/// The live notch: target state, animated geometry and interaction.
pub struct Notch {
    current: NotchState,
    target: NotchState,
    pub width: SpringState,
    pub height: SpringState,
    pub corner: SpringState,
    spring: Spring,
    pub idle_width: f32,
    pub ui_scale: f32,
    pub hovered: bool,
    /// Set when the user explicitly collapsed; suppresses auto-expansion until a
    /// higher-priority event arrives.
    dismissed: Option<u8>,
}

impl Notch {
    pub fn new(idle_width: f32, ui_scale: f32) -> Self {
        let geo = NotchGeometry::for_state(&NotchState::Idle, idle_width, ui_scale);
        Self {
            current: NotchState::Idle,
            target: NotchState::Idle,
            width: SpringState::at(geo.size.w),
            height: SpringState::at(geo.size.h),
            corner: SpringState::at(geo.corners.tl),
            spring: Spring::gentle(),
            idle_width,
            ui_scale,
            hovered: false,
            dismissed: None,
        }
    }

    pub fn state(&self) -> &NotchState {
        &self.current
    }

    pub fn target(&self) -> &NotchState {
        &self.target
    }

    /// Ask for a state. A lower-priority request is ignored unless nothing better is
    /// showing, which is what stops a notification from being replaced by a
    /// now-playing update one frame later.
    pub fn request(&mut self, state: NotchState) -> bool {
        // Urgent states always break through, even after a dismissal.
        if matches!(
            state,
            NotchState::Warning(_) | NotchState::Notification | NotchState::App(_)
        ) {
            self.dismissed = None;
            self.target = state;
            return true;
        }
        if self
            .dismissed
            .map(|p| state.priority() <= p)
            .unwrap_or(false)
        {
            return false;
        }
        if state == NotchState::Idle {
            self.dismissed = None;
            self.target = NotchState::Idle;
            return true;
        }
        if state.priority() >= self.target.priority() {
            // A notification (or warning) expands itself; compact content does not.
            self.target = state;
            return true;
        }
        false
    }

    /// Click behaviour: expand the current activity, or collapse if already open.
    pub fn click(&mut self) {
        if self.target.is_expanded() {
            // Collapsing dismisses compact re-opening until something urgent happens.
            self.dismissed = Some(10);
            self.target = NotchState::Idle;
            return;
        }
        self.dismissed = None;
        self.target = match self.target.clone() {
            NotchState::Idle => NotchState::Expanded,
            NotchState::Compact(Activity::Media) => NotchState::MediaExpanded,
            NotchState::Compact(Activity::Transfer) => NotchState::TransferExpanded,
            NotchState::Compact(Activity::Timer) => NotchState::TimerExpanded,
            NotchState::Dual(..) => NotchState::Expanded,
            other => other,
        };
    }

    /// Scroll on the notch cycles activities without expanding into a panel.
    pub fn scroll(&mut self, delta: i32) {
        if delta == 0 {
            return;
        }
        let order = [
            Activity::Media,
            Activity::Transfer,
            Activity::Timer,
            Activity::Calendar,
            Activity::Clipboard,
        ];
        let current = match &self.target {
            NotchState::Compact(a) | NotchState::Dual(a, _) => a.clone(),
            _ => Activity::Media,
        };
        let idx = order.iter().position(|a| *a == current).unwrap_or(0);
        let next = ((idx as i32 + delta.signum()).rem_euclid(order.len() as i32)) as usize;
        self.target = NotchState::Compact(order[next].clone());
        self.dismissed = None;
    }

    /// Advance the morph animation. Returns true while still animating.
    pub fn advance(&mut self, dt: f32, reduced_motion: bool) -> bool {
        let geo = NotchGeometry::for_state(&self.target, self.idle_width, self.ui_scale);
        let animating = {
            let w = self.width.step(self.spring, geo.size.w, dt, reduced_motion);
            let h = self
                .height
                .step(self.spring, geo.size.h, dt, reduced_motion);
            let c = self
                .corner
                .step(self.spring, geo.corners.tl, dt, reduced_motion);
            let settled = (w - geo.size.w).abs() < 0.25
                && (h - geo.size.h).abs() < 0.25
                && (c - geo.corners.tl).abs() < 0.25;
            if settled {
                self.current = self.target.clone();
            }
            !settled
        };
        animating
    }

    pub fn size(&self) -> Size {
        Size::new(self.width.value.max(0.0), self.height.value.max(0.0))
    }

    /// Rectangle centred on the top edge of a monitor.
    pub fn rect(&self, monitor: Rect) -> Rect {
        let size = self.size();
        Rect::new(
            monitor.x + (monitor.w - size.w) * 0.5,
            monitor.y,
            size.w,
            size.h,
        )
    }

    pub fn hit_test(&self, monitor: Rect, point: aether_core::geom::Point) -> bool {
        // A small margin makes the idle notch comfortable to click without growing the
        // visible surface.
        self.rect(monitor).inset(-4.0).contains(point)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(n: &mut Notch) {
        for _ in 0..600 {
            if !n.advance(1.0 / 144.0, false) {
                break;
            }
        }
    }

    #[test]
    fn geometry_grows_from_idle_to_expanded() {
        let idle = NotchGeometry::for_state(&NotchState::Idle, 180.0, 1.0);
        let compact = NotchGeometry::for_state(&NotchState::Compact(Activity::Media), 180.0, 1.0);
        let expanded = NotchGeometry::for_state(&NotchState::Expanded, 180.0, 1.0);
        assert!(idle.size.w < compact.size.w);
        assert!(compact.size.w <= expanded.size.w);
        assert!(idle.size.h < expanded.size.h);
        assert!(expanded.corners.tl > idle.corners.tl);
        // Never full screen height.
        assert!(expanded.size.h < 600.0);
    }

    #[test]
    fn idle_notch_stays_small() {
        let idle = NotchGeometry::for_state(&NotchState::Idle, 180.0, 1.0);
        assert!(idle.size.h <= 20.0);
        assert!(idle.size.w < 180.0);
    }

    #[test]
    fn dpi_scaling_applies_to_geometry() {
        let a = NotchGeometry::for_state(&NotchState::Expanded, 180.0, 1.0);
        let b = NotchGeometry::for_state(&NotchState::Expanded, 180.0, 2.0);
        assert!((b.size.h - a.size.h * 2.0).abs() < 0.01);
    }

    #[test]
    fn higher_priority_state_wins() {
        let mut n = Notch::new(180.0, 1.0);
        assert!(n.request(NotchState::Compact(Activity::Media)));
        assert!(n.request(NotchState::Warning("GPU 95C".into())));
        assert_eq!(n.target(), &NotchState::Warning("GPU 95C".into()));
        // Media cannot displace a warning.
        assert!(!n.request(NotchState::Compact(Activity::Transfer)));
        assert!(n.target().priority() >= 90);
    }

    #[test]
    fn click_expands_then_collapses_and_blocks_same_priority() {
        let mut n = Notch::new(180.0, 1.0);
        n.request(NotchState::Compact(Activity::Media));
        n.click();
        assert_eq!(n.target(), &NotchState::MediaExpanded);
        n.click();
        assert_eq!(n.target(), &NotchState::Idle);
        // While dismissed, the same compact activity may not reopen the notch.
        assert!(!n.request(NotchState::Compact(Activity::Media)));
        // A warning still may.
        assert!(n.request(NotchState::Warning("disk full".into())));
    }

    #[test]
    fn scroll_cycles_activities() {
        let mut n = Notch::new(180.0, 1.0);
        n.request(NotchState::Compact(Activity::Media));
        n.scroll(1);
        assert_eq!(n.target(), &NotchState::Compact(Activity::Transfer));
        n.scroll(-1);
        assert_eq!(n.target(), &NotchState::Compact(Activity::Media));
        n.scroll(-1);
        assert_eq!(n.target(), &NotchState::Compact(Activity::Clipboard));
    }

    #[test]
    fn morph_converges_and_settles_on_target() {
        let mut n = Notch::new(180.0, 1.0);
        n.request(NotchState::Expanded);
        settle(&mut n);
        let target = NotchGeometry::for_state(&NotchState::Expanded, 180.0, 1.0);
        assert!(
            (n.size().h - target.size.h).abs() < 0.5,
            "height {}",
            n.size().h
        );
        assert_eq!(n.state(), &NotchState::Expanded);
    }

    #[test]
    fn reduced_motion_snaps_geometry() {
        let mut n = Notch::new(180.0, 1.0);
        n.request(NotchState::MediaExpanded);
        n.advance(1.0 / 60.0, true);
        let target = NotchGeometry::for_state(&NotchState::MediaExpanded, 180.0, 1.0);
        assert_eq!(n.size().h, target.size.h);
    }

    #[test]
    fn hit_testing_is_centred_on_top_edge() {
        let n = Notch::new(180.0, 1.0);
        let monitor = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let r = n.rect(monitor);
        assert!((r.center().x - 960.0).abs() < 0.6);
        assert_eq!(r.y, 0.0);
        assert!(n.hit_test(monitor, aether_core::geom::Point::new(960.0, 2.0)));
        assert!(!n.hit_test(monitor, aether_core::geom::Point::new(20.0, 400.0)));
    }
}
