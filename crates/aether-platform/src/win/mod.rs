//! Windows backend.

pub mod backdrop;
pub mod device;
pub mod discovery;
pub mod glass;
pub mod processes;
pub mod shell;
pub mod text;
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
pub use discovery::{discover_installed, installed_store_packages_supported};
pub use shell::{HotkeyId, ShellState};
pub use watchdog::Watchdog;
pub use window::run_launcher;
