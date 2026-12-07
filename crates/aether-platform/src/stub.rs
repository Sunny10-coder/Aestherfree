//! Non-Windows stub.
//!
//! The workspace builds and its self-test runs on any host. On Linux/macOS every
//! desktop operation reports "unsupported" instead of pretending to work, so the CLI
//! self-test proves the platform-independent logic without faking a Windows desktop.

use std::path::{Path, PathBuf};

use aether_apps::Discovered;
use aether_sysinfo::{Capabilities, Capability, TelemetryProvider};

/// Name of the backend, shown in Settings > Diagnostics.
pub fn backend_name() -> &'static str {
    "host stub (no native desktop)"
}

/// Whether a native composition surface can be created here.
pub fn has_native_desktop() -> bool {
    false
}

pub fn installed_store_packages_supported() -> bool {
    false
}

/// The launcher window needs a Windows desktop; there is nothing to open here.
pub fn run_launcher() -> Result<i32, String> {
    run_launcher_with(crate::LaunchOptions::default())
}

/// Same contract as the Windows launcher: report why it cannot start rather than
/// pretending to have opened a window.
pub fn run_launcher_with(options: crate::LaunchOptions) -> Result<i32, String> {
    Err(format!(
        "the AETHER launcher needs Windows (DirectComposition + Direct3D 11); this host is {}, mode: {}",
        crate::target_triple(),
        options.describe()
    ))
}

/// No composition surface exists off Windows, so there is no frame to render.
pub fn run_window_selftest(frames: u32, _report: Option<PathBuf>) -> Result<i32, String> {
    Err(format!(
        "the native window self-test needs Windows; it would have rendered {frames} frames"
    ))
}

/// No console to detach from off Windows.
pub fn detach_console() {}

/// No message box outside Windows; print to stderr instead.
pub fn report_fatal(message: &str) {
    eprintln!("{message}");
}

pub fn report_info(message: &str) {
    println!("{message}");
}

/// Nothing to restore on a host without a desktop, but the contract is the same, so
/// the CLI and the GUI binary behave identically when scripted.
pub fn cleanup() -> Result<(), String> {
    let root = crate::data_root();
    let watchdog = Watchdog::new(&root);
    watchdog.disarm();
    Ok(())
}

/// Diagnostics for `aether doctor` on a non-Windows host.
pub fn probe_report() -> Vec<String> {
    vec![
        "DWM composition: not applicable (host stub)".into(),
        "D3D11: not available outside Windows".into(),
        "desktop capture: not available outside Windows".into(),
        "glass shaders: sources embedded, cannot be compiled without D3DCompile".into(),
        format!("discovered applications: {}", discover_installed().len()),
    ]
}

/// No application discovery outside Windows.
pub fn discover_installed() -> Vec<Discovered> {
    Vec::new()
}

/// Hotkey/AppBar state. Everything is rejected with a reason.
#[derive(Default)]
pub struct ShellState;

impl ShellState {
    pub fn new() -> Self {
        Self
    }

    pub fn register_hotkey(&mut self, _id: i32, _modifiers: u32, _vk: u32) -> Result<(), String> {
        Err("global hotkeys need Windows".into())
    }

    pub fn has_appbar(&self) -> bool {
        false
    }

    pub fn reserve_appbar(&mut self, _edge: &str, _thickness: u32) -> Result<(), String> {
        Err("AppBar reservation needs Windows".into())
    }

    pub fn foreground_title(&self) -> Option<String> {
        None
    }

    pub fn foreground_is_fullscreen(&self) -> bool {
        false
    }

    pub fn composition_enabled(&self) -> bool {
        false
    }
}

/// Telemetry that is honest about having nothing to report.
pub struct HostTelemetry {
    caps: Capabilities,
}

impl Default for HostTelemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl HostTelemetry {
    pub fn new() -> Self {
        let mut caps = Capabilities::new();
        for cap in Capability::ALL {
            caps.deny(
                cap,
                "this host is not Windows; no system telemetry is available",
            );
        }
        Self { caps }
    }
}

impl TelemetryProvider for HostTelemetry {
    fn capabilities(&self) -> Capabilities {
        self.caps.clone()
    }
}

/// Watchdog marker handling is plain file work and is exercised on every host.
pub struct Watchdog {
    marker: PathBuf,
    pub recovered_previous_crash: bool,
}

impl Watchdog {
    pub fn new(state_dir: &Path) -> Self {
        let marker = state_dir.join("desktop-guard.marker");
        let recovered_previous_crash = marker.exists();
        if recovered_previous_crash {
            let _ = std::fs::remove_file(&marker);
        }
        Self {
            marker,
            recovered_previous_crash,
        }
    }

    pub fn arm(&self) -> std::io::Result<()> {
        if let Some(parent) = self.marker.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&self.marker, b"armed")
    }

    pub fn heartbeat(&self, ts: u64) {
        let _ = std::fs::write(&self.marker, format!("armed {ts}"));
    }

    pub fn disarm(&self) {
        let _ = std::fs::remove_file(&self.marker);
    }

    pub fn marker_path(&self) -> &Path {
        &self.marker
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_reports_every_capability_unavailable_with_a_reason() {
        let provider = HostTelemetry::new();
        assert_eq!(
            provider.capabilities().matrix().len(),
            Capability::ALL.len()
        );
        assert!(!provider.capabilities().is_available(Capability::Memory));
        assert!(!has_native_desktop());
        assert!(discover_installed().is_empty());
    }

    #[test]
    fn launcher_reports_the_missing_platform_instead_of_pretending() {
        let error = run_launcher().unwrap_err();
        assert!(error.contains("Windows"));
        let error = run_launcher_with(crate::LaunchOptions {
            software: true,
            ..Default::default()
        })
        .unwrap_err();
        assert!(error.contains("software rendering forced"));
        assert!(run_window_selftest(30, None).is_err());
    }

    #[test]
    fn watchdog_marker_round_trips_on_any_host() {
        let dir = std::env::temp_dir().join(format!("aether-wd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wd = Watchdog::new(&dir);
        assert!(!wd.recovered_previous_crash);
        wd.arm().unwrap();
        assert!(wd.marker_path().exists());
        wd.disarm();
        assert!(!wd.marker_path().exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
