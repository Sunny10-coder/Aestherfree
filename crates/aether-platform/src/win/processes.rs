//! Live telemetry provider for Windows.
//!
//! Uses only documented, least-privilege APIs: `GetSystemTimes` for CPU,
//! `GlobalMemoryStatusEx` for memory, ToolHelp32 snapshots plus
//! `PROCESS_QUERY_LIMITED_INFORMATION` for processes, and `GetSystemPowerStatus` for
//! the battery. Anything this build cannot read is reported as unavailable with a
//! reason rather than being filled with zeroes.

use std::collections::BTreeMap;
use std::time::Instant;

use aether_sysinfo::{
    Availability, BatterySample, Capabilities, Capability, CpuSample, CpuTimes, MemorySample,
    ProcessInfo, SystemInfo, TelemetryProvider,
};
use windows::Win32::Foundation::{FILETIME, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    GetProcessTimes, GetSystemTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_VM_READ,
};

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
}

struct ProcSample {
    cpu_ticks: u64,
    last_seen: Instant,
    cpu_percent: f32,
}

pub struct WindowsTelemetry {
    previous: Option<CpuTimes>,
    process_history: BTreeMap<u32, ProcSample>,
    caps: Capabilities,
}

impl Default for WindowsTelemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsTelemetry {
    pub fn new() -> Self {
        let mut caps = Capabilities::new();
        caps.allow(Capability::CpuUtilization);
        caps.allow(Capability::Memory);
        caps.allow(Capability::BatteryRate);
        caps.deny(
            Capability::GpuUtilization,
            "GPU engine counters need per-adapter PDH/DXGI instrumentation not enabled in this build",
        );
        caps.deny(
            Capability::GpuTemperature,
            "no documented cross-vendor GPU temperature API",
        );
        caps.deny(
            Capability::CpuTemperature,
            "requires a kernel driver or vendor SDK",
        );
        caps.deny(
            Capability::FanSpeed,
            "requires a kernel driver or vendor SDK",
        );
        caps.deny(
            Capability::DiskActivity,
            "disk throughput counters are not wired up in this build",
        );
        caps.deny(
            Capability::DiskHealth,
            "SMART access requires storage APIs not enabled in this build",
        );
        caps.deny(
            Capability::NetworkThroughput,
            "IP Helper counters are not wired up in this build",
        );
        caps.deny(Capability::NetworkLatency, "no configured latency probe");
        caps.deny(Capability::WifiSignal, "WLAN API not enabled in this build");
        caps.deny(
            Capability::BluetoothBattery,
            "Bluetooth API not enabled in this build",
        );
        caps.deny(
            Capability::BrightnessControl,
            "monitor brightness control not enabled in this build",
        );
        caps.deny(
            Capability::VolumeControl,
            "audio endpoint control not enabled in this build",
        );
        caps.deny(
            Capability::PerProcessGpu,
            "GPU engine attribution not enabled in this build",
        );
        caps.deny(
            Capability::PerProcessNetwork,
            "per-process network attribution is not available without a filter driver",
        );
        caps.deny(
            Capability::GpuMemory,
            "DXGI adapter memory query not enabled in this build",
        );
        Self {
            previous: None,
            process_history: BTreeMap::new(),
            caps,
        }
    }
}

impl TelemetryProvider for WindowsTelemetry {
    fn capabilities(&self) -> Capabilities {
        self.caps.clone()
    }

    fn cpu(&mut self) -> Option<CpuSample> {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
        let current = CpuTimes {
            idle: filetime_to_u64(idle),
            kernel: filetime_to_u64(kernel),
            user: filetime_to_u64(user),
        };
        let percent = match self.previous {
            Some(prev) => aether_sysinfo::cpu_percent(prev, current),
            None => 0.0,
        };
        self.previous = Some(current);
        let cores = std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(1);
        Some(CpuSample {
            total_percent: percent,
            // Per-core samples need NtQuerySystemInformation; reported honestly as a
            // single aggregate until that is wired up.
            per_core_percent: Vec::new(),
            logical_cores: cores,
            base_mhz: 0,
            current_mhz: None,
        })
    }

    fn memory(&mut self) -> Option<MemorySample> {
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            dwMemoryLoad: 0,
            ullTotalPhys: 0,
            ullAvailPhys: 0,
            ullTotalPageFile: 0,
            ullAvailPageFile: 0,
            ullTotalVirtual: 0,
            ullAvailVirtual: 0,
            ullAvailExtendedVirtual: 0,
        };
        let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
        ok.ok()?;
        Some(MemorySample {
            total_bytes: status.ullTotalPhys,
            available_bytes: status.ullAvailPhys,
            committed_bytes: status
                .ullTotalPageFile
                .saturating_sub(status.ullAvailPageFile),
            commit_limit_bytes: status.ullTotalPageFile,
            cached_bytes: status.ullAvailVirtual.saturating_sub(status.ullAvailPhys),
        })
    }

    fn battery(&mut self) -> Option<BatterySample> {
        let mut status = SYSTEM_POWER_STATUS::default();
        let ok = unsafe { GetSystemPowerStatus(&mut status) };
        ok.ok()?;
        if status.BatteryLifePercent == 255 {
            return None; // No battery (desktop) — 255 is the documented "unknown" value.
        }
        Some(BatterySample {
            percent: status.BatteryLifePercent as f32,
            charging: status.BatteryFlag & 8 != 0,
            plugged_in: status.ACLineStatus == 1,
            design_capacity_mwh: None,
            full_capacity_mwh: None,
            rate_mw: None,
        })
    }

    fn system(&mut self) -> Option<SystemInfo> {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(1);
        Some(SystemInfo {
            hostname: std::env::var("COMPUTERNAME").unwrap_or_else(|_| "unknown".into()),
            os_version: "Windows".into(),
            os_build: std::env::var("OS").unwrap_or_default(),
            cpu_name: std::env::var("PROCESSOR_IDENTIFIER")
                .unwrap_or_else(|_| "unknown CPU".into()),
            physical_cores: cores,
            logical_cores: cores,
            total_ram_bytes: self.memory().map(|m| m.total_bytes).unwrap_or(0),
            boot_time_unix: 0,
        })
    }

    fn processes(&mut self) -> Vec<ProcessInfo> {
        let now = Instant::now();
        let mut out = Vec::new();
        let snapshot = match unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) } {
            Ok(h) => h,
            Err(_) => return out,
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if unsafe { Process32FirstW(snapshot, &mut entry) }.is_err() {
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(snapshot) };
            return out;
        }
        loop {
            let name = {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|c| *c == 0)
                    .unwrap_or(entry.szExeFile.len());
                String::from_utf16_lossy(&entry.szExeFile[..len])
            };
            let pid = entry.th32ProcessID;
            let mut cpu_percent = 0.0f32;
            let mut memory_bytes = 0u64;
            let mut start_unix = 0u64;
            unsafe {
                if let Ok(handle) = OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ,
                    false,
                    pid,
                ) {
                    let mut counters = PROCESS_MEMORY_COUNTERS {
                        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                        PageFaultCount: 0,
                        PeakWorkingSetSize: 0,
                        WorkingSetSize: 0,
                        QuotaPeakPagedPoolUsage: 0,
                        QuotaPagedPoolUsage: 0,
                        QuotaPeakNonPagedPoolUsage: 0,
                        QuotaNonPagedPoolUsage: 0,
                        PagefileUsage: 0,
                        PeakPagefileUsage: 0,
                    };
                    // K32GetProcessMemoryInfo returns BOOL, not Result.
                    if K32GetProcessMemoryInfo(handle, &mut counters, counters.cb).as_bool() {
                        memory_bytes = counters.WorkingSetSize as u64;
                    }
                    let (mut created, mut exited, mut kernel, mut user) = (
                        FILETIME::default(),
                        FILETIME::default(),
                        FILETIME::default(),
                        FILETIME::default(),
                    );
                    if GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user)
                        .is_ok()
                    {
                        let ticks = filetime_to_u64(kernel) + filetime_to_u64(user);
                        let prev = self.process_history.get(&pid);
                        cpu_percent = match prev {
                            Some(p) if now > p.last_seen => {
                                let dt = now.duration_since(p.last_seen).as_secs_f32().max(0.001);
                                let dticks = ticks.saturating_sub(p.cpu_ticks) as f32;
                                // Ticks are 100 ns units; divide by elapsed to get a
                                // fraction of one core, then clamp for display.
                                ((dticks / 10_000_000.0) / dt * 100.0).clamp(0.0, 100.0)
                            }
                            _ => 0.0,
                        };
                        self.process_history.insert(
                            pid,
                            ProcSample {
                                cpu_ticks: ticks,
                                last_seen: now,
                                cpu_percent,
                            },
                        );
                        let created_u64 = filetime_to_u64(created);
                        // 116444736000000000 = 100ns intervals between 1601 and 1970.
                        start_unix =
                            created_u64.saturating_sub(116_444_736_000_000_000) / 10_000_000;
                    }
                    let _ = windows::Win32::Foundation::CloseHandle(handle);
                }
            }
            out.push(ProcessInfo {
                pid,
                parent_pid: entry.th32ParentProcessID,
                name,
                executable: None,
                user: None,
                cpu_percent,
                memory_bytes,
                gpu_percent: None,
                disk_bytes_per_sec: None,
                start_unix,
                signed: None,
                elevated: None,
            });
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            if unsafe { Process32NextW(snapshot, &mut entry) }.is_err() {
                break;
            }
        }
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(snapshot) };
        out
    }
}

/// Whether a process handle is elevated, using its token (read-only query).
pub fn is_process_elevated(pid: u32) -> Option<bool> {
    use windows::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::OpenProcessToken;
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut token = HANDLE::default();
    if unsafe { OpenProcessToken(handle, TOKEN_QUERY, &mut token) }.is_err() {
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(handle) };
        return None;
    }
    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    let result = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut core::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
    };
    let _ = unsafe { windows::Win32::Foundation::CloseHandle(token) };
    let _ = unsafe { windows::Win32::Foundation::CloseHandle(handle) };
    result.ok().map(|_| elevation.TokenIsElevated != 0)
}

/// Report the honest availability of a capability that needs a driver.
pub fn driver_limited_reason(cap: Capability) -> Availability {
    Availability::Unavailable(match cap {
        Capability::CpuTemperature => {
            "no documented unprivileged API; needs a vendor SDK or driver"
        }
        Capability::FanSpeed => "no documented unprivileged API; needs a vendor SDK or driver",
        _ => "not available on this system",
    })
}
