//! # AETHER Platform
//!
//! The only crate that talks to Windows. Everything here is gated to `cfg(windows)`;
//! on any other host a stub with the same API is compiled so the rest of the
//! workspace (and the CLI self-test) still builds and runs.
//!
//! Windows side:
//! * `win::device` — D3D11 device, DXGI composition swap chain, DirectComposition
//!   visual tree bound to a `WS_EX_NOREDIRECTIONBITMAP` window.
//! * `win::glass` — runtime-compiled HLSL glass pipeline (see `aether-glass`).
//! * `win::backdrop` — DXGI Desktop Duplication capture for real refraction.
//! * `win::shell` — hotkeys, AppBar work-area reservation, window queries, DPI.
//! * `win::processes` — live CPU/memory/GPU telemetry provider.
//! * `win::discovery` — Start Menu, Store and uninstall-registry app discovery.
//! * `win::watchdog` — restores the desktop workspace after a crash.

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

/// True when this binary can create real windows and render glass.
pub const fn has_native_desktop() -> bool {
    cfg!(windows)
}
