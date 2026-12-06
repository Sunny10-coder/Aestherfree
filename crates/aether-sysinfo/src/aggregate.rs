//! Delta maths and smoothing.
//!
//! Windows exposes cumulative counters for CPU, disk and network. Turning those into
//! rates is where most telemetry UIs go wrong: unsigned subtraction of a counter that
//! wrapped, or dividing by a zero interval, produces absurd values. The helpers here
//! handle wrap, zero-delta and re-sampling explicitly.

use std::collections::VecDeque;

use crate::model::CpuTimes;

/// CPU utilisation percentage between two cumulative samples.
///
/// Returns 0.0 for an unchanged counter, and clamps to 0..=100 so a driver glitch
/// cannot paint a 900% graph.
pub fn cpu_percent(prev: CpuTimes, cur: CpuTimes) -> f32 {
    let prev_total = prev.total();
    let cur_total = cur.total();
    // Counters are 64-bit and monotonic in practice; wrapping_sub keeps a bogus
    // sample from producing a huge negative.
    let total_delta = cur_total.wrapping_sub(prev_total);
    let idle_delta = cur.idle.wrapping_sub(prev.idle);
    if total_delta == 0 || idle_delta > total_delta {
        return 0.0;
    }
    let busy = total_delta - idle_delta;
    ((busy as f64 / total_delta as f64) * 100.0).clamp(0.0, 100.0) as f32
}

/// Per-core utilisation from paired samples.
pub fn per_core_percent(prev: &[CpuTimes], cur: &[CpuTimes]) -> Vec<f32> {
    prev.iter()
        .zip(cur.iter())
        .map(|(a, b)| cpu_percent(*a, *b))
        .collect()
}

/// Bytes-per-second from two cumulative byte counters over `dt_secs`.
pub fn rate_per_sec(prev: u64, cur: u64, dt_secs: f64) -> f64 {
    if dt_secs <= 0.0 {
        return 0.0;
    }
    if cur < prev {
        // Counter reset (device reconnect, adapter change): treat as no traffic this
        // interval rather than reporting a nonsense spike.
        return 0.0;
    }
    ((cur - prev) as f64 / dt_secs).max(0.0)
}

/// Exponential moving average used to keep widget numbers readable.
#[derive(Clone, Debug)]
pub struct Ema {
    alpha: f32,
    value: Option<f32>,
}

impl Default for Ema {
    fn default() -> Self {
        Self::new(0.3)
    }
}

impl Ema {
    pub fn new(alpha: f32) -> Self {
        Self {
            alpha: alpha.clamp(0.001, 1.0),
            value: None,
        }
    }

    pub fn update(&mut self, sample: f32) -> f32 {
        let v = match self.value {
            None => sample,
            Some(prev) => prev + self.alpha * (sample - prev),
        };
        self.value = Some(v);
        v
    }

    pub fn value(&self) -> Option<f32> {
        self.value
    }

    pub fn reset(&mut self) {
        self.value = None;
    }
}

/// Fixed-window history for sparklines and graphs.
#[derive(Clone, Debug)]
pub struct History {
    capacity: usize,
    data: VecDeque<f32>,
}

impl Default for History {
    fn default() -> Self {
        Self::new(120)
    }
}

impl History {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            data: VecDeque::with_capacity(capacity.max(1)),
        }
    }

    pub fn push(&mut self, v: f32) {
        if self.data.len() == self.capacity {
            self.data.pop_front();
        }
        self.data.push_back(if v.is_finite() { v } else { 0.0 });
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn latest(&self) -> Option<f32> {
        self.data.back().copied()
    }

    pub fn average(&self) -> f32 {
        if self.data.is_empty() {
            return 0.0;
        }
        self.data.iter().sum::<f32>() / self.data.len() as f32
    }

    pub fn maximum(&self) -> f32 {
        self.data.iter().copied().fold(0.0_f32, f32::max)
    }

    pub fn series(&self) -> Vec<f32> {
        self.data.iter().copied().collect()
    }
}

/// Combined tracker for a CPU sample stream, with smoothing and history.
#[derive(Clone, Debug, Default)]
pub struct CpuTracker {
    prev: Option<CpuTimes>,
    pub history: History,
    pub ema: Ema,
}

impl CpuTracker {
    pub fn new(history_len: usize, alpha: f32) -> Self {
        Self {
            prev: None,
            history: History::new(history_len),
            ema: Ema::new(alpha),
        }
    }

    /// Feed a cumulative sample; returns the smoothed percentage.
    pub fn sample(&mut self, cur: CpuTimes) -> f32 {
        let raw = match self.prev {
            None => 0.0,
            Some(prev) => cpu_percent(prev, cur),
        };
        self.prev = Some(cur);
        let smoothed = self.ema.update(raw);
        self.history.push(smoothed);
        smoothed
    }

    /// Forget the baseline, e.g. after sleep/resume where counters reset.
    pub fn reset(&mut self) {
        self.prev = None;
        self.ema.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(idle: u64, kernel: u64, user: u64) -> CpuTimes {
        CpuTimes { idle, kernel, user }
    }

    #[test]
    fn cpu_percent_matches_hand_calculation() {
        // Windows semantics: kernel time includes idle, so total = kernel + user.
        // Here 100 ticks total with 40 idle -> 60% busy.
        let a = times(0, 0, 0);
        let b = times(40, 40, 60);
        assert!((cpu_percent(a, b) - 60.0).abs() < 0.01);
    }

    #[test]
    fn cpu_percent_handles_unchanged_and_impossible_samples() {
        let a = times(10, 10, 10);
        assert_eq!(cpu_percent(a, a), 0.0);
        // Idle delta larger than total delta: report 0, never negative.
        assert_eq!(cpu_percent(times(0, 0, 0), times(100, 10, 10)), 0.0);
    }

    #[test]
    fn per_core_samples_align() {
        let prev = vec![times(0, 0, 0), times(0, 0, 0)];
        let cur = vec![times(50, 50, 50), times(0, 100, 0)];
        let pct = per_core_percent(&prev, &cur);
        assert_eq!(pct.len(), 2);
        assert!((pct[0] - 50.0).abs() < 0.01);
        assert!((pct[1] - 100.0).abs() < 0.01);
    }

    #[test]
    fn rates_handle_resets_and_zero_intervals() {
        assert_eq!(rate_per_sec(0, 1000, 1.0), 1000.0);
        assert_eq!(
            rate_per_sec(1000, 500, 1.0),
            0.0,
            "counter reset must not spike"
        );
        assert_eq!(rate_per_sec(0, 1000, 0.0), 0.0);
        assert!((rate_per_sec(0, 1500, 1.5) - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn ema_smooths_towards_the_sample() {
        let mut ema = Ema::new(0.5);
        assert_eq!(ema.update(100.0), 100.0);
        assert_eq!(ema.update(0.0), 50.0);
        assert_eq!(ema.update(0.0), 25.0);
        ema.reset();
        assert_eq!(ema.value(), None);
        assert_eq!(ema.update(10.0), 10.0);
    }

    #[test]
    fn history_is_bounded_and_ordered() {
        let mut h = History::new(3);
        for v in [1.0, 2.0, 3.0, 4.0] {
            h.push(v);
        }
        assert_eq!(h.len(), 3);
        assert_eq!(h.series(), vec![2.0, 3.0, 4.0]);
        assert_eq!(h.latest(), Some(4.0));
        assert_eq!(h.maximum(), 4.0);
        assert!((h.average() - 3.0).abs() < 1e-6);
        h.push(f32::NAN);
        assert_eq!(h.latest(), Some(0.0));
    }

    #[test]
    fn tracker_first_sample_is_a_baseline() {
        let mut t = CpuTracker::new(16, 1.0);
        assert_eq!(t.sample(times(0, 0, 0)), 0.0);
        let v = t.sample(times(25, 25, 75));
        assert!((v - 75.0).abs() < 0.01);
        assert_eq!(t.history.len(), 2);
        t.reset();
        assert_eq!(t.sample(times(0, 0, 0)), 0.0);
    }
}
