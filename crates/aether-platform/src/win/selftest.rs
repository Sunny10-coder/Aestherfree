//! Native self-test: prove the five-pass GPU pipeline actually produces pixels.
//!
//! `AETHER.exe --selftest-window` has two halves:
//!
//! * `pipeline_check()` — headless. Creates a WARP D3D11 device, compiles every
//!   shader, runs the real five-pass glass pipeline into an offscreen target and
//!   reads the result back to confirm non-zero coverage. This works on machines with
//!   no GPU and no interactive desktop, which is exactly what a CI runner is.
//! * the launcher window itself — created, shown, rendered, and closed again by
//!   `window::run_launcher_with`, which reports whether it presented frames.
//!
//! Both halves are reported as JSON so the installer smoke test can assert on real
//! numbers instead of scraping a console that a GUI-subsystem binary does not have.

use serde_json::json;
use windows::core::Interface;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11RenderTargetView, ID3D11Resource, ID3D11ShaderResourceView,
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};

use aether_glass::material::Preset;
use aether_glass::optics::{GlassMode, GlassUniforms};

use crate::win::device::create_device;
use crate::win::glass::GlassPipeline;

/// Result of the headless pipeline check.
#[derive(Clone, Debug)]
pub struct PipelineReport {
    pub ok: bool,
    /// Human-readable reason, empty when `ok`.
    pub detail: String,
    /// Pixels with non-zero alpha out of the rendered area.
    pub covered_pixels: u32,
    pub total_pixels: u32,
}

const CHECK_SIZE: u32 = 64;

pub(crate) fn fallback_backdrop(
    device: &ID3D11Device,
) -> windows::core::Result<ID3D11ShaderResourceView> {
    let pixels = [0u8, 0, 0, 0];
    let desc = D3D11_TEXTURE2D_DESC {
        Width: 1,
        Height: 1,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let init = D3D11_SUBRESOURCE_DATA {
        pSysMem: pixels.as_ptr() as *const core::ffi::c_void,
        SysMemPitch: 4,
        SysMemSlicePitch: 0,
    };
    let mut texture = None;
    unsafe { device.CreateTexture2D(&desc, Some(&init), Some(&mut texture))? };
    let texture = texture.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
    let mut srv = None;
    unsafe { device.CreateShaderResourceView(&texture, None, Some(&mut srv))? };
    srv.ok_or_else(|| windows::core::Error::from(E_FAIL))
}

fn target_texture(
    device: &ID3D11Device,
) -> windows::core::Result<windows::Win32::Graphics::Direct3D11::ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: CHECK_SIZE,
        Height: CHECK_SIZE,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut texture = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture))? };
    texture.ok_or_else(|| windows::core::Error::from(E_FAIL))
}

fn staging_texture(
    device: &ID3D11Device,
) -> windows::core::Result<windows::Win32::Graphics::Direct3D11::ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: CHECK_SIZE,
        Height: CHECK_SIZE,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
    };
    let mut texture = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture))? };
    texture.ok_or_else(|| windows::core::Error::from(E_FAIL))
}

/// Compile and run the real five-pass pipeline offscreen, then read the pixels back.
pub fn pipeline_check() -> PipelineReport {
    match pipeline_check_inner() {
        Ok(covered) => PipelineReport {
            ok: covered > 0,
            detail: if covered > 0 {
                String::new()
            } else {
                "the composite pass produced no covered pixels".into()
            },
            covered_pixels: covered,
            total_pixels: CHECK_SIZE * CHECK_SIZE,
        },
        Err(error) => PipelineReport {
            ok: false,
            detail: error,
            covered_pixels: 0,
            total_pixels: CHECK_SIZE * CHECK_SIZE,
        },
    }
}

fn pipeline_check_inner() -> Result<u32, String> {
    // WARP: the check must work on a runner with no GPU at all.
    let (device, context) =
        create_device(false).map_err(|e| format!("no D3D11 WARP device: {e}"))?;
    let mut glass =
        GlassPipeline::new(&device, CHECK_SIZE, CHECK_SIZE).map_err(|e| format!("shaders: {e}"))?;
    let backdrop = fallback_backdrop(&device).map_err(|e| format!("backdrop: {e}"))?;
    let target = target_texture(&device).map_err(|e| format!("target: {e}"))?;
    let mut rtv = None;
    unsafe { device.CreateRenderTargetView(&target, None, Some(&mut rtv)) }
        .map_err(|e| format!("rtv: {e}"))?;
    let rtv: ID3D11RenderTargetView = rtv.ok_or("render target view was null")?;

    let material = Preset::LiquidGlass.material();
    let mut uniforms =
        GlassUniforms::from_material(&material, [CHECK_SIZE, CHECK_SIZE], 1.0, 0.5, 0.4)
            .with_mode(GlassMode::Refraction);
    uniforms.reveal = 1.0;
    glass
        .render(&context, &backdrop, &rtv, &uniforms)
        .map_err(|e| format!("render: {e}"))?;
    // The pipeline writes through the immediate context; drain it before readback.
    unsafe { context.Flush() };

    let staging = staging_texture(&device).map_err(|e| format!("staging: {e}"))?;
    let src: ID3D11Resource = target.cast().map_err(|e| format!("resource: {e}"))?;
    let dst: ID3D11Resource = staging.cast().map_err(|e| format!("resource: {e}"))?;
    unsafe { context.CopyResource(&dst, &src) };

    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe {
        context
            .Map(&dst, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .map_err(|e| format!("map: {e}"))?;
    }
    let mut covered = 0u32;
    for y in 0..CHECK_SIZE {
        let row = unsafe { (mapped.pData as *const u8).add((y * mapped.RowPitch) as usize) };
        for x in 0..CHECK_SIZE {
            let alpha = unsafe { *row.add((x * 4 + 3) as usize) };
            if alpha > 0 {
                covered += 1;
            }
        }
    }
    unsafe { context.Unmap(&dst, 0) };
    Ok(covered)
}

/// Where a self-test report is written. An explicit `--report` wins; otherwise the
/// user's temp directory, so a failed run still leaves evidence behind.
pub fn report_path(explicit: Option<&std::path::Path>) -> std::path::PathBuf {
    match explicit {
        Some(path) => path.to_path_buf(),
        None => std::env::temp_dir().join("aether-selftest.json"),
    }
}

/// Write the JSON report, creating the parent directory when needed.
pub fn write_report(path: &std::path::Path, json: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, json)
}

/// Everything the installer smoke test asserts on.
pub struct WindowReport {
    pub frames: u32,
    pub hardware: bool,
    pub adapter: String,
    pub capture: String,
    pub hotkey: String,
    pub tray: bool,
    pub width: u32,
    pub height: u32,
    pub dpi: f32,
    pub errors: Vec<String>,
    pub window_error: Option<String>,
}

impl WindowReport {
    pub fn to_json(&self, pipeline: &PipelineReport) -> String {
        json!({
            "ok": pipeline.ok && self.window_error.is_none() && self.frames > 0,
            "frames": self.frames,
            "window": self.window_error.is_none(),
            "window_error": self.window_error,
            "pipeline": {
                "ok": pipeline.ok,
                "detail": pipeline.detail,
                "covered_pixels": pipeline.covered_pixels,
                "total_pixels": pipeline.total_pixels,
            },
            "hardware": self.hardware,
            "adapter": self.adapter,
            "capture": self.capture,
            "hotkey": self.hotkey,
            "tray": self.tray,
            "width": self.width,
            "height": self.height,
            "dpi": self.dpi,
            "errors": self.errors,
        })
        .to_string()
    }
}
