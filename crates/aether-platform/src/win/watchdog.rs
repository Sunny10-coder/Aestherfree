//! Watchdog: AETHER must never leave the user with a broken desktop.
//!
//! A marker file with a heartbeat is written while AETHER owns an AppBar. If the
//! process dies without clearing it, the next launch (or the guard process) restores
//! the full work area before anything else happens. The marker is a plain file, so a
//! crash of the whole graphics stack is also covered.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SystemParametersInfoW, SM_CXSCREEN, SM_CYSCREEN, SPI_SETWORKAREA,
};

pub struct Watchdog {
    marker: PathBuf,
    /// Set when a previous session ended uncleanly.
    pub recovered_previous_crash: bool,
}

impl Watchdog {
    pub fn new(state_dir: &Path) -> Self {
        let marker = state_dir.join("desktop-guard.marker");
        let recovered_previous_crash = marker.exists();
        if recovered_previous_crash {
            // Take the desktop back before the UI appears.
            restore_full_work_area();
            let _ = std::fs::remove_file(&marker);
        }
        Self {
            marker,
            recovered_previous_crash,
        }
    }

    /// Arm the guard: from now on, a crash leaves a marker behind.
    pub fn arm(&self) -> std::io::Result<()> {
        if let Some(parent) = self.marker.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&self.marker, b"armed")
    }

    pub fn heartbeat(&self, ts: u64) {
        let _ = std::fs::write(&self.marker, format!("armed {ts}"));
    }

    /// Called on a clean exit: disarms and never triggers recovery.
    pub fn disarm(&self) {
        let _ = std::fs::remove_file(&self.marker);
    }

    pub fn marker_path(&self) -> &Path {
        &self.marker
    }
}

/// Reset the desktop work area to the whole primary screen.
pub fn restore_full_work_area() {
    let width = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let height = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    if width <= 0 || height <= 0 {
        return;
    }
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_SETWORKAREA,
            0,
            Some(&mut rect as *mut RECT as *mut core::ffi::c_void),
            Default::default(),
        );
    }
}
