//! AETHER core: geometry, motion, design tokens, configuration and logging.
//!
//! This crate is deliberately platform neutral so that every other component can
//! share one definition of layout, timing and configuration without pulling in
//! Win32 or a GPU dependency. Anything that touches the operating system lives in
//! `aether-platform`.

pub mod config;
pub mod geom;
pub mod logging;
pub mod paths;
pub mod spring;
pub mod tokens;

pub use config::AetherConfig;
pub use geom::{Corners, Point, Rect, Size};
pub use spring::{Spring, SpringState};

/// Current schema revision for persisted configuration.
pub const CONFIG_VERSION: u32 = 1;

/// Identity strings used consistently across shell integration, IPC and the
/// installer. Changing these is a breaking change for the watchdog and shell
/// hooks, so they live in one place.
pub mod identity {
    pub const APP_NAME: &str = "AETHER OS";
    pub const APP_ID: &str = "AetherOS.Desktop";
    pub const MUTEX_NAME: &str = r"Local\AetherOS.SingleInstance.v1";
    pub const IPC_PIPE: &str = r"\\.\pipe\aether-os-ipc-v1";
    pub const WATCHDOG_EVENT: &str = r"Local\AetherOS.Watchdog.Ping.v1";
}

/// Which side of the 60 Hz floor / 144 Hz ceiling a frame budget should use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshClass {
    /// Minimum acceptable: 60 frames per second.
    Smooth,
    /// 120 Hz panels.
    Fast,
    /// 144 Hz panels.
    Ultra,
}

impl RefreshClass {
    pub const fn hz(self) -> u32 {
        match self {
            RefreshClass::Smooth => 60,
            RefreshClass::Fast => 120,
            RefreshClass::Ultra => 144,
        }
    }

    /// Clamp a measured monitor refresh rate into the supported 60..=144 band.
    pub fn from_monitor_hz(hz: u32) -> Self {
        match hz {
            0..=74 => RefreshClass::Smooth,
            75..=131 => RefreshClass::Fast,
            _ => RefreshClass::Ultra,
        }
    }

    pub const fn frame_micros(self) -> u64 {
        1_000_000 / self.hz() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_classification_respects_band_limits() {
        assert_eq!(RefreshClass::from_monitor_hz(59), RefreshClass::Smooth);
        assert_eq!(RefreshClass::from_monitor_hz(60), RefreshClass::Smooth);
        assert_eq!(RefreshClass::from_monitor_hz(90), RefreshClass::Fast);
        assert_eq!(RefreshClass::from_monitor_hz(144), RefreshClass::Ultra);
        assert_eq!(RefreshClass::from_monitor_hz(240), RefreshClass::Ultra);
        assert_eq!(RefreshClass::Ultra.frame_micros(), 6944);
    }
}
