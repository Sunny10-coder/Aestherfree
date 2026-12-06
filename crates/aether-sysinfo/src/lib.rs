//! # AETHER Sysinfo
//!
//! The telemetry contract between the platform layer and everything that displays
//! live data (task manager, widgets, notch, dock). Provides the sample types, the
//! capability report, and the delta/smoothing maths that every consumer shares — so
//! the widget showing CPU and the task manager's graph cannot disagree.

pub mod aggregate;
pub mod model;

pub use aggregate::{cpu_percent, per_core_percent, rate_per_sec, CpuTracker, Ema, History};
pub use model::{
    Availability, BatterySample, Capabilities, Capability, CpuSample, CpuTimes, DiskSample,
    GpuSample, MemorySample, NetworkSample, ProcessInfo, SystemInfo, VolumeInfo,
};

/// What the platform layer must implement to feed the UI.
///
/// Every method returns owned data so sampling can happen on a background thread and
/// the UI never blocks on a driver query.
pub trait TelemetryProvider: Send {
    fn capabilities(&self) -> Capabilities;

    fn cpu(&mut self) -> Option<CpuSample> {
        None
    }

    fn memory(&mut self) -> Option<MemorySample> {
        None
    }

    fn gpus(&mut self) -> Vec<GpuSample> {
        Vec::new()
    }

    fn disks(&mut self) -> Option<DiskSample> {
        None
    }

    fn network(&mut self) -> Option<NetworkSample> {
        None
    }

    fn battery(&mut self) -> Option<BatterySample> {
        None
    }

    fn system(&mut self) -> Option<SystemInfo> {
        None
    }

    fn processes(&mut self) -> Vec<ProcessInfo> {
        Vec::new()
    }
}

/// Format a byte-per-second rate for display (used by widgets and the task manager).
pub fn format_rate(bytes_per_sec: f64) -> String {
    let bits = bytes_per_sec * 8.0;
    if bits < 1000.0 {
        format!("{bits:.0} bps")
    } else if bits < 1_000_000.0 {
        format!("{:.1} Kbps", bits / 1000.0)
    } else if bits < 1_000_000_000.0 {
        format!("{:.1} Mbps", bits / 1_000_000.0)
    } else {
        format!("{:.2} Gbps", bits / 1_000_000_000.0)
    }
}

/// Format uptime as `3d 4h 12m`.
pub fn format_uptime(secs: u64) -> String {
    let d = secs / 86_400;
    let h = (secs % 86_400) / 3600;
    let m = (secs % 3600) / 60;
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_are_formatted_in_bits() {
        assert_eq!(format_rate(0.0), "0 bps");
        assert_eq!(format_rate(125_000.0), "1.0 Mbps");
        assert_eq!(format_rate(12_500_000.0), "100.0 Mbps");
        assert!(format_rate(1e9).contains("Gbps"));
    }

    #[test]
    fn uptime_formatting_drops_empty_units() {
        assert_eq!(format_uptime(90), "1m");
        assert_eq!(format_uptime(3_600), "1h 0m");
        assert_eq!(format_uptime(90_061), "1d 1h 1m");
    }

    #[test]
    fn default_provider_methods_reveal_nothing() {
        struct Empty;
        impl TelemetryProvider for Empty {
            fn capabilities(&self) -> Capabilities {
                Capabilities::new()
            }
        }
        let mut p = Empty;
        assert!(p.cpu().is_none());
        assert!(p.processes().is_empty());
        assert!(!p.capabilities().is_available(Capability::GpuUtilization));
    }
}
