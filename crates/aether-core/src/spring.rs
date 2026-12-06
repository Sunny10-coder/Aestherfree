//! Spring-based animation used for every morph, hover and state transition.
//!
//! The integrator is sub-stepped at a fixed 1/480 s and is unconditionally stable
//! for the stiffness range the UI uses, so a dropped frame can never make a spring
//! explode. Animation is a pure function of elapsed time, which keeps it testable
//! without a display.

use crate::RefreshClass;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    /// Angular frequency, in "springiness" units. 120..=520 covers the UI range.
    pub stiffness: f32,
    /// Damping ratio: 1.0 is critically damped, <1 overshoots slightly.
    pub damping: f32,
}

impl Default for Spring {
    fn default() -> Self {
        // Slight overshoot: the "liquid" feel without wobble.
        Self {
            stiffness: 280.0,
            damping: 0.82,
        }
    }
}

impl Spring {
    pub const fn new(stiffness: f32, damping: f32) -> Self {
        Self { stiffness, damping }
    }

    /// Fast, tight spring for hover and press feedback.
    pub const fn snappy() -> Self {
        Self {
            stiffness: 520.0,
            damping: 0.9,
        }
    }

    /// Slow, soft spring for the notch's expanded morph.
    pub const fn gentle() -> Self {
        Self {
            stiffness: 150.0,
            damping: 0.95,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpringState {
    pub value: f32,
    pub velocity: f32,
}

impl SpringState {
    pub const fn at(value: f32) -> Self {
        Self {
            value,
            velocity: 0.0,
        }
    }

    pub fn is_settled(&self, target: f32, eps: f32) -> bool {
        (self.value - target).abs() < eps && self.velocity.abs() < eps
    }

    /// Advance the simulation by `dt` seconds toward `target`.
    ///
    /// `reduced_motion` collapses the animation to an instant snap, which is what
    /// the Windows "Show animations" preference is expected to do.
    pub fn step(&mut self, spring: Spring, target: f32, dt: f32, reduced_motion: bool) -> f32 {
        if reduced_motion || dt <= 0.0 {
            if reduced_motion {
                self.value = target;
                self.velocity = 0.0;
            }
            return self.value;
        }
        // Clamp the frame delta so a sleep/resume stall cannot integrate a huge step.
        let dt = dt.min(0.1);
        const SUBSTEP: f32 = 1.0 / 480.0;
        let mut remaining = dt;
        // `stiffness` is a spring constant k for a unit mass, so the angular
        // frequency is sqrt(k). Treating k as omega directly makes omega*h exceed
        // the stability limit of the integrator at 144 Hz and the spring explodes.
        let omega = spring.stiffness.max(0.01).sqrt();
        // Damping coefficient for the unit-mass form: c = 2 * zeta * omega.
        let c = 2.0 * spring.damping.max(0.01) * omega;
        while remaining > 0.0 {
            let h = remaining.min(SUBSTEP);
            let accel = -omega * omega * (self.value - target) - c * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
            remaining -= h;
        }
        if self.is_settled(target, 0.0005) {
            self.value = target;
            self.velocity = 0.0;
        }
        self.value
    }
}

/// Frame pacing helper. Converts a monotonic clock into "should I draw now?" so the
/// render loop can idle at 0% CPU when nothing is animating.
#[derive(Clone, Copy, Debug)]
pub struct FrameClock {
    pub refresh: RefreshClass,
    last_present_us: u64,
}

impl FrameClock {
    pub fn new(refresh: RefreshClass) -> Self {
        Self {
            refresh,
            last_present_us: 0,
        }
    }

    /// Returns true when a frame is due at `now_us`. An animation forces every frame.
    pub fn due(&mut self, now_us: u64, animating: bool) -> bool {
        let budget = self.refresh.frame_micros();
        // A fresh clock (before its first present) always owes a frame.
        let elapsed = if self.last_present_us == 0 {
            u64::MAX
        } else {
            now_us.saturating_sub(self.last_present_us)
        };
        if animating || elapsed >= budget {
            // 0 is reserved for "never presented", so the very first tick at t=0
            // still records a present.
            self.last_present_us = now_us.max(1);
            true
        } else {
            false
        }
    }

    /// Whether the surface can be fully idle: no animation and no queued input.
    pub fn can_idle(&self, animating: bool, dirty: bool) -> bool {
        !animating && !dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simulate(spring: Spring, target: f32, max_frames: usize) -> (SpringState, usize) {
        let mut s = SpringState::at(0.0);
        for i in 0..max_frames {
            s.step(spring, target, 1.0 / 144.0, false);
            if s.is_settled(target, 0.001) {
                return (s, i);
            }
        }
        (s, max_frames)
    }

    #[test]
    fn spring_converges_on_target() {
        let (state, frames) = simulate(Spring::default(), 1.0, 2000);
        assert!((state.value - 1.0).abs() < 0.002, "value={}", state.value);
        assert!(frames < 120, "took {frames} frames");
    }

    #[test]
    fn snappy_settles_faster_than_gentle() {
        let (_, fast) = simulate(Spring::snappy(), 100.0, 5000);
        let (_, slow) = simulate(Spring::gentle(), 100.0, 5000);
        assert!(fast < slow, "snappy={fast} gentle={slow}");
    }

    #[test]
    fn reduced_motion_snaps_immediately() {
        let mut s = SpringState::at(0.0);
        s.step(Spring::gentle(), 42.0, 1.0 / 60.0, true);
        assert_eq!(s.value, 42.0);
        assert_eq!(s.velocity, 0.0);
    }

    #[test]
    fn huge_delta_cannot_destabilise_spring() {
        let mut s = SpringState::at(0.0);
        s.step(Spring::default(), 1.0, 5.0, false);
        assert!(s.value.is_finite());
        assert!(
            s.value <= 1.5,
            "overshoot must stay bounded, got {}",
            s.value
        );
    }

    #[test]
    fn frame_clock_idles_without_animation() {
        let mut clock = FrameClock::new(RefreshClass::Smooth);
        assert!(clock.due(0, false));
        assert!(!clock.due(8_000, false));
        assert!(clock.due(20_000, false));
        assert!(clock.can_idle(false, false));
        assert!(!clock.can_idle(true, false));
        assert!(clock.due(20_001, true));
    }
}
