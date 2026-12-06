//! Desktop backdrop capture via DXGI Desktop Duplication.
//!
//! The captured frame never leaves the GPU: it is copied into a private texture and
//! sampled by the glass shader. There is no readback, no file, no upload, and the
//! capture is skipped entirely when the compositor is in a state where duplication is
//! unavailable (protected content, remote session, driver refusal) — in that case the
//! pipeline falls back to acrylic/opaque.

use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11ShaderResourceView, ID3D11Texture2D,
    D3D11_BIND_SHADER_RESOURCE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource, DXGI_OUTDUPL_FRAME_INFO,
};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

/// Why capture is not available, surfaced in Settings > Performance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureStatus {
    Active {
        width: u32,
        height: u32,
        output: String,
    },
    Unavailable(String),
}

pub struct DesktopCapture {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    duplication: Option<IDXGIOutputDuplication>,
    texture: Option<ID3D11Texture2D>,
    srv: Option<ID3D11ShaderResourceView>,
    pub status: CaptureStatus,
    pub frames: u64,
}

impl DesktopCapture {
    pub fn new(device: &ID3D11Device, context: &ID3D11DeviceContext) -> Self {
        let mut capture = Self {
            device: device.clone(),
            context: context.clone(),
            duplication: None,
            texture: None,
            srv: None,
            status: CaptureStatus::Unavailable("not initialised".into()),
            frames: 0,
        };
        capture.try_init();
        capture
    }

    fn try_init(&mut self) {
        let dxgi_device: windows::Win32::Graphics::Dxgi::IDXGIDevice = match self.device.cast() {
            Ok(d) => d,
            Err(e) => {
                self.status = CaptureStatus::Unavailable(format!("no DXGI device: {e}"));
                return;
            }
        };
        let adapter = match unsafe { dxgi_device.GetAdapter() } {
            Ok(a) => a,
            Err(e) => {
                self.status = CaptureStatus::Unavailable(format!("no DXGI adapter: {e}"));
                return;
            }
        };
        let output = match unsafe { adapter.EnumOutputs(0) } {
            Ok(o) => o,
            Err(e) => {
                // Headless or output-less adapter (some VMs): acrylic is the honest mode.
                self.status = CaptureStatus::Unavailable(format!("no display output: {e}"));
                return;
            }
        };
        // The duplication surface must cover the primary output; the primary screen
        // metrics are the documented size for that output.
        let width = (unsafe { GetSystemMetrics(SM_CXSCREEN) }).max(1) as u32;
        let height = (unsafe { GetSystemMetrics(SM_CYSCREEN) }).max(1) as u32;

        let output1: IDXGIOutput1 = match output.cast() {
            Ok(o) => o,
            Err(e) => {
                self.status = CaptureStatus::Unavailable(format!("output cannot duplicate: {e}"));
                return;
            }
        };
        let duplication = match unsafe { output1.DuplicateOutput(&self.device) } {
            Ok(d) => d,
            Err(e) => {
                self.status = CaptureStatus::Unavailable(format!(
                    "desktop duplication refused (protected content or remote session): {e}"
                ));
                return;
            }
        };

        let texture_desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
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
        let mut texture = None;
        if let Err(e) = unsafe {
            self.device
                .CreateTexture2D(&texture_desc, None, Some(&mut texture))
        } {
            self.status = CaptureStatus::Unavailable(format!("capture texture failed: {e}"));
            return;
        }
        let Some(texture) = texture else {
            self.status = CaptureStatus::Unavailable("capture texture is null".into());
            return;
        };
        let mut srv_view = None;
        if let Err(e) = unsafe {
            self.device
                .CreateShaderResourceView(&texture, None, Some(&mut srv_view))
        } {
            self.status = CaptureStatus::Unavailable(format!("capture SRV failed: {e}"));
            return;
        }
        let Some(srv) = srv_view else {
            self.status = CaptureStatus::Unavailable("capture SRV is null".into());
            return;
        };
        self.duplication = Some(duplication);
        self.texture = Some(texture);
        self.srv = Some(srv);
        self.status = CaptureStatus::Active {
            width,
            height,
            output: "primary".into(),
        };
    }

    pub fn is_active(&self) -> bool {
        self.duplication.is_some()
    }

    pub fn texture(&self) -> Option<&ID3D11ShaderResourceView> {
        self.srv.as_ref()
    }

    /// Grab the newest frame if one is ready. Returns true when the texture changed.
    pub fn capture_frame(&mut self) -> bool {
        let Some(duplication) = &self.duplication else {
            return false;
        };
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        match unsafe { duplication.AcquireNextFrame(0, &mut info, &mut resource) } {
            Ok(()) => {}
            Err(_) => {
                // No new frame yet; not an error. The GPU keeps the previous texture.
                return false;
            }
        }
        let mut updated = false;
        if let (Some(res), Some(target)) = (resource, &self.texture) {
            if let Ok(frame_texture) = res.cast::<ID3D11Texture2D>() {
                // Explicitly no CPU readback and no staging: GPU-to-GPU copy only.
                if let (Ok(dst), Ok(src)) = (
                    target.cast::<windows::Win32::Graphics::Direct3D11::ID3D11Resource>(),
                    frame_texture.cast::<windows::Win32::Graphics::Direct3D11::ID3D11Resource>(),
                ) {
                    unsafe { self.context.CopyResource(&dst, &src) };
                    updated = true;
                    self.frames += 1;
                }
            }
        }
        // ReleaseFrame must always be called after a successful acquire.
        let _ = unsafe { duplication.ReleaseFrame() };
        let _ = info;
        updated
    }

    /// Recreate the duplication object after a display change or GPU device loss.
    pub fn reset(&mut self) {
        self.duplication = None;
        self.texture = None;
        self.srv = None;
        self.try_init();
    }
}
