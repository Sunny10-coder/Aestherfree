//! # AETHER Platform
//!
//! The only crate that talks to Windows. Everything Windows-specific is gated to
//! `cfg(windows)`; on any other host a stub with the same API is compiled so the rest
//! of the workspace (and the CLI self-test) still builds and runs.
//!
//! Host-neutral pieces live outside the backend and are unit tested everywhere:
//! * `cli` — the `AETHER.exe` flag set (`--software`, `--startup`, `--selftest-window`).
//! * `hotkey` — the configurable launcher hotkey grammar.
//! * `diagnostics` — the redacted `diagnostics.txt` / `aether.log` sink.
//!
//! Windows side:
//! * `win::device` — D3D11 device (hardware then WARP), DXGI composition swap chain and
//!   DirectComposition visual tree bound to a `WS_EX_NOREDIRECTIONBITMAP` window.
//! * `win::glass` — runtime-compiled five-pass HLSL glass pipeline.
//! * `win::backdrop` — DXGI Desktop Duplication capture and self-capture exclusion.
//! * `win::window` — the launcher: message loop, keyboard/mouse selection, launching,
//!   presets, DPI and device-loss recovery.
//! * `win::tray` — notification-area icon and menu.
//! * `win::actions` — `ShellExecuteW` launching of apps, files and folders.
//! * `win::selftest` — headless five-pass pipeline check and the JSON report.
//! * `win::shell` — hotkeys, AppBar work-area reservation, window queries, DPI.
//! * `win::processes` — live CPU/memory/GPU telemetry provider.
//! * `win::discovery` — Start Menu, Store and uninstall-registry app discovery.
//! * `win::watchdog` — restores the desktop workspace after a crash.

pub mod cli;
pub mod diagnostics;
pub mod hotkey;

pub use cli::LaunchOptions;

#[cfg(windows)]
pub mod win;

#[cfg(windows)]
pub use win as backend;

#[cfg(not(windows))]
pub mod stub;

#[cfg(not(windows))]
pub use stub as backend;

/// Build/runtime target description shown in Settings > Diagnostics.
pub fn target_triple() -> &'static str {
    if cfg!(windows) {
        if cfg!(target_arch = "aarch64") {
            "aarch64-pc-windows-msvc"
        } else {
            "x86_64-pc-windows-msvc"
        }
    } else if cfg!(target_os = "linux") {
        "linux (host stub)"
    } else {
        "unsupported host"
    }
}

/// Root for configuration, logs and diagnostics, honouring portable mode.
///
/// Portable mode is a marker file next to the executable, so a USB install keeps
/// everything (config, logs, index, vault) inside its own folder.
pub fn data_root() -> std::path::PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if let Some(portable) = aether_core::paths::portable_root(dir) {
                let _ = aether_core::paths::ensure_layout(&portable);
                return portable;
            }
        }
    }
    let root = aether_core::paths::data_root();
    let _ = aether_core::paths::ensure_layout(&root);
    root
}

/// True when this binary can create real windows and render glass.
pub const fn has_native_desktop() -> bool {
    cfg!(windows)
}
