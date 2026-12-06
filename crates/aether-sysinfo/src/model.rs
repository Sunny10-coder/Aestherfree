//! Telemetry data model.
//!
//! Every value carries its own availability. There is no sentinel zero for "not
//! supported": a widget that cannot read a sensor shows *unavailable*, because a
//! fabricated `0 °C` is worse than an honest gap.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Capability {
    CpuUtilization,
    CpuTemperature,
    GpuUtilization,
    GpuTemperature,
    GpuMemory,
    PerProcessGpu,
    Memory,
    DiskActivity,
    DiskHealth,
    NetworkThroughput,
    NetworkLatency,
    WifiSignal,
    BatteryHealth,
    BatteryRate,
    FanSpeed,
    BrightnessControl,
    VolumeControl,
    BluetoothBattery,
    PerProcessNetwork,
}

impl Capability {
    pub const ALL: [Capability; 19] = [
        Capability::CpuUtilization,
        Capability::CpuTemperature,
        Capability::GpuUtilization,
        Capability::GpuTemperature,
        Capability::GpuMemory,
        Capability::PerProcessGpu,
        Capability::Memory,
        Capability::DiskActivity,
        Capability::DiskHealth,
        Capability::NetworkThroughput,
        Capability::NetworkLatency,
        Capability::WifiSignal,
        Capability::BatteryHealth,
        Capability::BatteryRate,
        Capability::FanSpeed,
        Capability::BrightnessControl,
        Capability::VolumeControl,
        Capability::BluetoothBattery,
        Capability::PerProcessNetwork,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Capability::CpuUtilization => "CPU utilization",
            Capability::CpuTemperature => "CPU temperature",
            Capability::GpuUtilization => "GPU utilization",
            Capability::GpuTemperature => "GPU temperature",
            Capability::GpuMemory => "GPU memory",
            Capability::PerProcessGpu => "per-process GPU",
            Capability::Memory => "memory",
            Capability::DiskActivity => "disk activity",
            Capability::DiskHealth => "drive health",
            Capability::NetworkThroughput => "network throughput",
            Capability::NetworkLatency => "network latency",
            Capability::WifiSignal => "Wi-Fi signal",
            Capability::BatteryHealth => "battery health",
            Capability::BatteryRate => "battery rate",
            Capability::FanSpeed => "fan speed",
            Capability::BrightnessControl => "brightness control",
            Capability::VolumeControl => "volume control",
            Capability::BluetoothBattery => "Bluetooth battery",
            Capability::PerProcessNetwork => "per-process network",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Availability {
    Available,
    /// Why the value cannot be read, and what the user could do about it.
    Unavailable(&'static str),
}

impl Availability {
    pub fn is_available(&self) -> bool {
        matches!(self, Availability::Available)
    }
}

/// Which sensors and controls this machine actually supports.
#[derive(Clone, Debug, Default)]
pub struct Capabilities {
    entries: BTreeMap<Capability, Availability>,
}

impl Capabilities {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, cap: Capability, availability: Availability) {
        self.entries.insert(cap, availability);
    }

    pub fn allow(&mut self, cap: Capability) {
        self.set(cap, Availability::Available);
    }

    pub fn deny(&mut self, cap: Capability, reason: &'static str) {
        self.set(cap, Availability::Unavailable(reason));
    }

    pub fn get(&self, cap: Capability) -> Availability {
        self.entries
            .get(&cap)
            .cloned()
            .unwrap_or(Availability::Unavailable("not reported by this provider"))
    }

    pub fn is_available(&self, cap: Capability) -> bool {
        self.get(cap).is_available()
    }

    /// Rows for Settings > Diagnostics > Capability matrix.
    pub fn matrix(&self) -> Vec<(Capability, Availability)> {
        Capability::ALL.iter().map(|c| (*c, self.get(*c))).collect()
    }
}

/// Cumulative CPU tick counters, as Windows reports them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTimes {
    pub idle: u64,
    pub kernel: u64,
    pub user: u64,
}

impl CpuTimes {
    pub fn total(&self) -> u64 {
        self.kernel + self.user
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CpuSample {
    /// 0..=100, summed across logical processors.
    pub total_percent: f32,
    pub per_core_percent: Vec<f32>,
    pub logical_cores: u32,
    pub base_mhz: u32,
    pub current_mhz: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemorySample {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub committed_bytes: u64,
    pub commit_limit_bytes: u64,
    pub cached_bytes: u64,
}

impl MemorySample {
    pub fn used_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.available_bytes)
    }

    pub fn used_percent(&self) -> f32 {
        if self.total_bytes == 0 {
            0.0
        } else {
            (self.used_bytes() as f64 / self.total_bytes as f64 * 100.0) as f32
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuSample {
    pub name: String,
    pub utilization_percent: f32,
    pub dedicated_used: u64,
    pub dedicated_total: u64,
    pub shared_used: u64,
    pub temperature_c: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiskSample {
    pub read_bytes_per_sec: f64,
    pub write_bytes_per_sec: f64,
    pub volumes: Vec<VolumeInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeInfo {
    pub mount: String,
    pub label: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub removable: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NetworkSample {
    pub up_bytes_per_sec: f64,
    pub down_bytes_per_sec: f64,
    pub latency_ms: Option<f32>,
    pub wifi_signal_percent: Option<u8>,
    pub local_ip: Option<String>,
    pub interface: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatterySample {
    pub percent: f32,
    pub charging: bool,
    pub plugged_in: bool,
    pub design_capacity_mwh: Option<u32>,
    pub full_capacity_mwh: Option<u32>,
    pub rate_mw: Option<i32>,
}

impl BatterySample {
    /// Health = full charge capacity / design capacity. `None` when the firmware does
    /// not expose both values (common on desktops and some VMs).
    pub fn health_percent(&self) -> Option<f32> {
        match (self.design_capacity_mwh, self.full_capacity_mwh) {
            (Some(design), Some(full)) if design > 0 => {
                Some((full as f32 / design as f32 * 100.0).clamp(0.0, 150.0))
            }
            _ => None,
        }
    }

    pub fn minutes_remaining(&self, current_mwh: u32) -> Option<u32> {
        let rate = self.rate_mw?;
        if rate.abs() < 500 {
            return None;
        }
        Some((current_mwh as f32 / rate.abs() as f32 * 60.0) as u32)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SystemInfo {
    pub hostname: String,
    pub os_version: String,
    pub os_build: String,
    pub cpu_name: String,
    pub physical_cores: u32,
    pub logical_cores: u32,
    pub total_ram_bytes: u64,
    pub boot_time_unix: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent_pid: u32,
    pub name: String,
    pub executable: Option<String>,
    pub user: Option<String>,
    pub cpu_percent: f32,
    pub memory_bytes: u64,
    pub gpu_percent: Option<f32>,
    pub disk_bytes_per_sec: Option<f64>,
    pub start_unix: u64,
    /// `Some(true)` only when a signature was actually verified.
    pub signed: Option<bool>,
    pub elevated: Option<bool>,
}

impl ProcessInfo {
    pub fn uptime_secs(&self, now_unix: u64) -> u64 {
        now_unix.saturating_sub(self.start_unix)
    }

    pub fn is_system_critical(&self) -> bool {
        const CRITICAL: &[&str] = &[
            "system",
            "system idle process",
            "csrss.exe",
            "wininit.exe",
            "winlogon.exe",
            "services.exe",
            "lsass.exe",
            "smss.exe",
            "dwm.exe",
            "explorer.exe",
        ];
        CRITICAL.contains(&self.name.to_lowercase().as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_default_to_unavailable_with_a_reason() {
        let caps = Capabilities::new();
        match caps.get(Capability::CpuTemperature) {
            Availability::Unavailable(reason) => assert!(!reason.is_empty()),
            Availability::Available => panic!("must not claim an unreported sensor"),
        }
        assert!(!caps.is_available(Capability::FanSpeed));
        assert_eq!(caps.matrix().len(), Capability::ALL.len());
    }

    #[test]
    fn capability_overrides_are_recorded() {
        let mut caps = Capabilities::new();
        caps.allow(Capability::CpuUtilization);
        caps.deny(Capability::BatteryHealth, "desktop system has no battery");
        assert!(caps.is_available(Capability::CpuUtilization));
        assert_eq!(
            caps.get(Capability::BatteryHealth),
            Availability::Unavailable("desktop system has no battery")
        );
    }

    #[test]
    fn memory_percentages_are_bounded() {
        let m = MemorySample {
            total_bytes: 16_000,
            available_bytes: 4_000,
            ..Default::default()
        };
        assert_eq!(m.used_bytes(), 12_000);
        assert!((m.used_percent() - 75.0).abs() < 0.01);
        let empty = MemorySample::default();
        assert_eq!(empty.used_percent(), 0.0);
    }

    #[test]
    fn battery_health_and_runtime() {
        let b = BatterySample {
            design_capacity_mwh: Some(50_000),
            full_capacity_mwh: Some(45_000),
            rate_mw: Some(-10_000),
            percent: 80.0,
            ..Default::default()
        };
        assert_eq!(b.health_percent(), Some(90.0));
        assert_eq!(b.minutes_remaining(40_000), Some(240));
        let unknown = BatterySample::default();
        assert_eq!(unknown.health_percent(), None);
        assert_eq!(unknown.minutes_remaining(1000), None);
    }

    #[test]
    fn critical_processes_are_flagged() {
        let p = ProcessInfo {
            name: "LSASS.exe".into(),
            ..Default::default()
        };
        assert!(p.is_system_critical());
        let q = ProcessInfo {
            name: "notepad.exe".into(),
            ..Default::default()
        };
        assert!(!q.is_system_critical());
        assert_eq!(q.uptime_secs(1000), 1000);
    }
}
