//! D3D11 + DXGI + DirectComposition device for glass surfaces.
//!
//! The window is created with `WS_EX_NOREDIRECTIONBITMAP`, which means Windows never
//! allocates a redirection surface for it; every pixel comes from the composition swap
//! chain. That is what allows real transparency over the desktop instead of an opaque
//! client area with a fake screenshot behind it.

use windows::core::{Interface, Result as WinResult};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_1};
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

/// Feature levels in the order they are attempted. 11_1 is preferred, but older
/// Windows 10 drivers and every WARP configuration below Windows 10 1809 only
/// expose 11_0 or 10_1, and refusing those would turn a working machine into a
/// "glass unavailable" dialog for no reason.
pub const FEATURE_LEVELS: [D3D_FEATURE_LEVEL; 4] = [
    D3D_FEATURE_LEVEL_11_1,
    windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0,
    windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_10_1,
    windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_10_0,
];

pub fn create_device(hardware: bool) -> WinResult<(ID3D11Device, ID3D11DeviceContext)> {
    let driver = if hardware {
        D3D_DRIVER_TYPE_HARDWARE
    } else {
        D3D_DRIVER_TYPE_WARP
    };
    let mut last = windows::core::Error::from(windows::Win32::Foundation::E_FAIL);
    for level in FEATURE_LEVELS {
        let mut device = None;
        let mut context = None;
        let levels = [level];
        let outcome = unsafe {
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
            )
        };
        match outcome {
            Ok(()) => {
                if let (Some(d), Some(c)) = (device, context) {
                    return Ok((d, c));
                }
                last = windows::core::Error::from(windows::Win32::Foundation::E_FAIL);
            }
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Errors that mean the device, not the frame, is gone.
///
/// DXGI reports these when the driver is reset, the GPU is removed (eGPU unplug,
/// driver update, TDR) or the adapter is hung. The only correct response is to
/// release every device object and rebuild; retrying the same swap chain loops.
pub fn device_lost(error: &windows::core::Error) -> bool {
    const DXGI_ERROR_DEVICE_REMOVED: u32 = 0x887A_0005;
    const DXGI_ERROR_DEVICE_RESET: u32 = 0x887A_0007;
    const DXGI_ERROR_DEVICE_HUNG: u32 = 0x887A_0006;
    const D2DERR_RECREATE_TARGET: u32 = 0x8899_0028;
    matches!(
        error.code().0 as u32,
        DXGI_ERROR_DEVICE_REMOVED
            | DXGI_ERROR_DEVICE_RESET
            | DXGI_ERROR_DEVICE_HUNG
            | D2DERR_RECREATE_TARGET
    )
}

impl GpuContext {
    /// Create a composition swap chain and bind it to `hwnd`.
    ///
    /// Hardware first, WARP as a documented fallback (remote sessions and some VMs
    /// have no usable D3D11 adapter). The `hardware` flag reports which one was used
    /// so Settings can say so instead of guessing.
    pub fn new(hwnd: HWND, width: u32, height: u32) -> WinResult<Self> {
        Self::new_with_mode(hwnd, width, height, false)
    }

    /// `software` forces the WARP rasteriser, which is what the installer smoke
    /// test and `--software` use on GPU-less machines.
    pub fn new_with_mode(hwnd: HWND, width: u32, height: u32, software: bool) -> WinResult<Self> {
        let width = width.max(1);
        let height = height.max(1);
        let (device, context, hardware) = if software {
            let (d, c) = create_device(false)?;
            (d, c, false)
        } else {
            match create_device(true) {
                Ok((d, c)) => (d, c, true),
                Err(_) => {
                    let (d, c) = create_device(false)?;
                    (d, c, false)
                }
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
