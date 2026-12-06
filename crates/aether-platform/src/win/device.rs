//! D3D11 + DXGI + DirectComposition device for glass surfaces.
//!
//! The window is created with `WS_EX_NOREDIRECTIONBITMAP`, which means Windows never
//! allocates a redirection surface for it; every pixel comes from the composition swap
//! chain. That is what allows real transparency over the desktop instead of an opaque
//! client area with a fake screenshot behind it.

use windows::core::{Interface, Result as WinResult};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_1;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIAdapter, IDXGIDevice, IDXGIFactory2, IDXGIOutput, IDXGISwapChain1, IDXGISwapChain2,
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};

/// A live composition-backed rendering context for one surface.
pub struct GpuContext {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub swap_chain: IDXGISwapChain1,
    pub dcomp: IDCompositionDevice,
    pub target: IDCompositionTarget,
    pub visual: IDCompositionVisual,
    pub width: u32,
    pub height: u32,
    /// True when hardware D3D11 was used; false means WARP (software rasteriser).
    pub hardware: bool,
    pub adapter_name: String,
}

pub fn create_device(hardware: bool) -> WinResult<(ID3D11Device, ID3D11DeviceContext)> {
    let levels = [D3D_FEATURE_LEVEL_11_1];
    let driver = if hardware {
        D3D_DRIVER_TYPE_HARDWARE
    } else {
        D3D_DRIVER_TYPE_WARP
    };
    let mut device = None;
    let mut context = None;
    unsafe {
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            driver,
            None::<&windows::Win32::Foundation::HMODULE>,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    match (device, context) {
        (Some(d), Some(c)) => Ok((d, c)),
        _ => Err(windows::core::Error::from(
            windows::Win32::Foundation::E_FAIL,
        )),
    }
}

impl GpuContext {
    /// Create a composition swap chain and bind it to `hwnd`.
    ///
    /// Hardware first, WARP as a documented fallback (remote sessions and some VMs
    /// have no usable D3D11 adapter). The `hardware` flag reports which one was used
    /// so Settings can say so instead of guessing.
    pub fn new(hwnd: HWND, width: u32, height: u32) -> WinResult<Self> {
        let width = width.max(1);
        let height = height.max(1);
        let (device, context, hardware) = match create_device(true) {
            Ok((d, c)) => (d, c, true),
            Err(_) => {
                let (d, c) = create_device(false)?;
                (d, c, false)
            }
        };

        let dxgi_device: IDXGIDevice = device.cast()?;
        let adapter: IDXGIAdapter = unsafe { dxgi_device.GetAdapter()? };
        let factory: IDXGIFactory2 = unsafe { adapter.GetParent::<IDXGIFactory2>()? };
        let adapter_name = unsafe {
            adapter
                .GetDesc()
                .map(|d| {
                    String::from_utf16_lossy(&d.Description)
                        .trim_end_matches('\0')
                        .to_string()
                })
                .unwrap_or_else(|_| "unknown adapter".into())
        };

        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            // FLIP_SEQUENTIAL is required for composition swap chains and gives the
            // lowest-latency path for animated glass.
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            // Premultiplied alpha: the glass shader outputs premultiplied colour.
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };
        let swap_chain =
            unsafe { factory.CreateSwapChainForComposition(&device, &desc, None::<&IDXGIOutput>)? };

        let dcomp: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi_device)? };
        let target = unsafe { dcomp.CreateTargetForHwnd(hwnd, true)? };
        let visual = unsafe { dcomp.CreateVisual()? };
        unsafe {
            let content: windows::core::IUnknown = swap_chain.cast()?;
            visual.SetContent(&content)?;
            visual.SetOffsetX2(0.0)?;
            visual.SetOffsetY2(0.0)?;
            target.SetRoot(&visual)?;
            dcomp.Commit()?;
        }

        Ok(Self {
            device,
            context,
            swap_chain,
            dcomp,
            target,
            visual,
            width,
            height,
            hardware,
            adapter_name,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) -> WinResult<()> {
        let width = width.max(1);
        let height = height.max(1);
        if width == self.width && height == self.height {
            return Ok(());
        }
        unsafe {
            self.swap_chain.ResizeBuffers(
                2,
                width,
                height,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_SWAP_CHAIN_FLAG(0),
            )?;
            self.swap_chain
                .cast::<IDXGISwapChain2>()?
                .SetMaximumFrameLatency(1)?;
        }
        self.width = width;
        self.height = height;
        Ok(())
    }

    /// Present with vsync. `Present(1, 0)` blocks until the next vblank, which is how
    /// the 60..144 Hz pacing is achieved without a timer.
    pub fn present(&self) -> WinResult<()> {
        // Present returns HRESULT, not Result.
        unsafe { self.swap_chain.Present(1, DXGI_PRESENT(0)).ok() }
    }

    pub fn back_buffer(&self) -> WinResult<windows::Win32::Graphics::Direct3D11::ID3D11Texture2D> {
        unsafe { self.swap_chain.GetBuffer(0) }
    }
}
