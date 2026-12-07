//! Windows backend.

pub mod actions;
pub mod backdrop;
pub mod device;
pub mod discovery;
pub mod glass;
pub mod processes;
pub mod selftest;
pub mod shell;
pub mod text;
pub mod tray;
pub mod watchdog;
pub mod window;

pub use device::GpuContext;

/// Human-readable diagnostics for `aether doctor`.
pub fn probe_report() -> Vec<String> {
    let mut lines = Vec::new();
    let shell = ShellState::new();
    lines.push(format!(
        "DWM composition: {}",
        if shell.composition_enabled() {
            "enabled"
        } else {
            "disabled or unavailable"
        }
    ));
    if let Some(rect) = shell.work_area() {
        lines.push(format!(
            "work area: {}x{} at ({}, {})",
            rect.right - rect.left,
            rect.bottom - rect.top,
            rect.left,
            rect.top
        ));
    }
    match device::create_device(true) {
        Ok((device, context)) => {
            lines.push("D3D11: hardware device created".into());
            let capture = backdrop::DesktopCapture::new(&device, &context);
            lines.push(format!("desktop capture: {:?}", capture.status));
            lines.push(format!(
                "glass shaders: {}",
                if glass::GlassPipeline::new(&device, 64, 64).is_ok() {
                    "compiled and pipeline created".to_string()
                } else {
                    "failed to compile on this driver".to_string()
                }
            ));
            lines.push(format!(
                "DirectWrite text pass: {}",
                if text::TextRenderer::new(&device).is_ok() {
                    "Direct2D device context created".to_string()
                } else {
                    "Direct2D or DirectWrite unavailable".to_string()
                }
            ));
        }
        Err(e) => {
            lines.push(format!(
                "D3D11: no hardware device ({e}); WARP fallback applies"
            ));
        }
    }
    lines.push(format!(
        "store (MSIX) discovery: {}",
        if installed_store_packages_supported() {
            "supported"
        } else {
            "not in this build"
        }
    ));
    lines.push(format!(
        "discovered applications: {}",
        discover_installed().len()
    ));
    lines
}
/// Detach from the console the shell created for a console-subsystem process.
///
/// `aether.exe` is a console binary, so double clicking it would flash a console
/// window. When it is started with no arguments — the double-click case — the launcher
/// detaches immediately and the window closes with it, leaving only the glass panel.
pub fn detach_console() {
    unsafe {
        let _ = windows::Win32::System::Console::FreeConsole();
    }
}

/// Show a fatal error even though a Windows-subsystem process has no console.
pub fn report_fatal(message: &str) {
    let body: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::MessageBoxW(
            None::<&windows::Win32::Foundation::HWND>,
            windows::core::PCWSTR(body.as_ptr()),
            windows::core::w!("AETHER OS"),
            windows::Win32::UI::WindowsAndMessaging::MB_ICONERROR
                | windows::Win32::UI::WindowsAndMessaging::MB_OK,
        );
    }
}

/// Informational text for `--help` in a GUI process.
pub fn report_info(message: &str) {
    let body: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::MessageBoxW(
            None::<&windows::Win32::Foundation::HWND>,
            windows::core::PCWSTR(body.as_ptr()),
            windows::core::w!("AETHER OS"),
            windows::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION
                | windows::Win32::UI::WindowsAndMessaging::MB_OK,
        );
    }
}

/// Pre-uninstall cleanup: restore the desktop and disarm the crash watchdog.
///
/// The uninstaller runs this before removing files so a reserved AppBar strip or a
/// stale recovery marker can never outlive the application.
pub fn cleanup() -> Result<(), String> {
    let root = crate::data_root();
    let watchdog = watchdog::Watchdog::new(&root);
    watchdog.disarm();
    watchdog::restore_full_work_area();
    Ok(())
}

pub use discovery::{discover_installed, installed_store_packages_supported};
pub use shell::{HotkeyId, ShellState};
pub use watchdog::Watchdog;
pub use window::{run_launcher, run_launcher_with};

/// Render `frames` real frames, write the JSON report and exit.
///
/// Used by the Windows CI job and the installer smoke test: it proves the process
/// starts, creates a composition surface, compiles the five-pass shader pipeline and
/// presents frames, on a machine that may have no GPU at all.
pub fn run_window_selftest(frames: u32, report: Option<std::path::PathBuf>) -> Result<i32, String> {
    window::run_launcher_with(crate::LaunchOptions {
        software: false,
        startup_hidden: false,
        selftest_frames: Some(frames.max(1)),
        report,
    })
}
