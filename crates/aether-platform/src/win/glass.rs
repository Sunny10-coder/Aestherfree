//! The AETHER Glass pipeline: five fullscreen passes on D3D11.
//!
//!   backdrop -> downsample -> blur H -> blur V -> displacement -> composite
//!
//! Shaders are compiled at runtime from the sources in `aether-glass`, so a driver
//! that rejects the shader produces a logged, actionable error instead of a blank
//! window with no explanation.

use aether_glass::hlsl::{ShaderSource, GLASS_HLSL, PASSES};
use aether_glass::optics::GlassUniforms;
use windows::core::{Result as WinResult, PCSTR};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};

/// A ping-pong render target used between passes. The texture itself is kept alive
/// by the views created from it.
struct Intermediate {
    rtv: ID3D11RenderTargetView,
    srv: ID3D11ShaderResourceView,
    width: u32,
    height: u32,
}

fn create_intermediate(device: &ID3D11Device, width: u32, height: u32) -> WinResult<Intermediate> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width.max(1),
        Height: height.max(1),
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
    let texture = texture.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
    let mut rtv = None;
    unsafe { device.CreateRenderTargetView(&texture, None, Some(&mut rtv))? };
    let mut srv = None;
    unsafe { device.CreateShaderResourceView(&texture, None, Some(&mut srv))? };
    Ok(Intermediate {
        rtv: rtv.ok_or_else(|| windows::core::Error::from(E_FAIL))?,
        srv: srv.ok_or_else(|| windows::core::Error::from(E_FAIL))?,
        width,
        height,
    })
}

fn compile(source: &str, entry: &str, target: &str) -> WinResult<ID3DBlob> {
    let mut code = None;
    let mut errors = None;
    let entry_c = format!("{entry}\0");
    let target_c = format!("{target}\0");
    unsafe {
        D3DCompile(
            source.as_ptr() as *const core::ffi::c_void,
            source.len(),
            PCSTR::null(),
            None,
            None::<&windows::Win32::Graphics::Direct3D::ID3DInclude>,
            PCSTR(entry_c.as_ptr()),
            PCSTR(target_c.as_ptr()),
            0,
            0,
            &mut code,
            Some(&mut errors),
        )?;
    }
    code.ok_or_else(|| windows::core::Error::from(E_FAIL))
}

fn blob_bytes(blob: &ID3DBlob) -> &[u8] {
    unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize())
    }
}

pub struct GlassPipeline {
    vertex: ID3D11VertexShader,
    pixel_composite: ID3D11PixelShader,
    pixel_downsample: ID3D11PixelShader,
    pixel_blur: ID3D11PixelShader,
    pixel_displacement: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    constants: ID3D11Buffer,
    blend_premultiplied: ID3D11BlendState,
    blend_opaque: ID3D11BlendState,
    a: Intermediate,
    b: Intermediate,
    /// Current render size; every pass covers the whole surface.
    size: (u32, u32),
}

impl GlassPipeline {
    pub fn new(device: &ID3D11Device, width: u32, height: u32) -> WinResult<Self> {
        let vs_blob = compile(GLASS_HLSL, "VS_Fullscreen", "vs_5_0")?;
        let mut vertex = None;
        unsafe {
            device.CreateVertexShader(
                blob_bytes(&vs_blob),
                None::<&ID3D11ClassLinkage>,
                Some(&mut vertex),
            )?
        };

        let load = |name: &str| -> WinResult<ID3D11PixelShader> {
            let source = PASSES
                .iter()
                .find(|p| p.name == name)
                .map(|p| p.source)
                .unwrap_or(ShaderSource::Glass)
                .text();
            let blob = compile(source, name, "ps_5_0")?;
            let mut shader = None;
            unsafe {
                device.CreatePixelShader(
                    blob_bytes(&blob),
                    None::<&ID3D11ClassLinkage>,
                    Some(&mut shader),
                )?
            };
            shader.ok_or_else(|| windows::core::Error::from(E_FAIL))
        };
        let vertex = vertex.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let pixel_composite = load("PS_Composite")?;
        let pixel_downsample = load("PS_Downsample")?;
        let pixel_blur = load("PS_Blur")?;
        let pixel_displacement = load("PS_Displacement")?;

        let sampler_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MipLODBias: 0.0,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            BorderColor: [0.0; 4],
            MinLOD: 0.0,
            MaxLOD: f32::MAX,
        };
        let mut sampler = None;
        unsafe { device.CreateSamplerState(&sampler_desc, Some(&mut sampler))? };

        let buffer_desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of::<GlassUniforms>() as u32,
            Usage: D3D11_USAGE_DYNAMIC,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
            MiscFlags: 0,
            StructureByteStride: 0,
        };
        let mut constants = None;
        unsafe { device.CreateBuffer(&buffer_desc, None, Some(&mut constants))? };

        // Premultiplied source over the composition backdrop.
        let blend_desc = D3D11_BLEND_DESC {
            RenderTarget: [D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            }; 8],
            ..Default::default()
        };
        let mut blend_premultiplied = None;
        unsafe { device.CreateBlendState(&blend_desc, Some(&mut blend_premultiplied))? };

        let opaque_target = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: false.into(),
            SrcBlend: D3D11_BLEND_ONE,
            DestBlend: D3D11_BLEND_ZERO,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_ZERO,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let opaque_desc = D3D11_BLEND_DESC {
            AlphaToCoverageEnable: false.into(),
            IndependentBlendEnable: false.into(),
            RenderTarget: [opaque_target; 8],
        };
        let mut blend_opaque = None;
        unsafe { device.CreateBlendState(&opaque_desc, Some(&mut blend_opaque))? };

        let a = create_intermediate(device, width, height)?;
        let b = create_intermediate(device, width, height)?;

        Ok(Self {
            vertex,
            pixel_composite,
            pixel_downsample,
            pixel_blur,
            pixel_displacement,
            sampler: sampler.ok_or_else(|| windows::core::Error::from(E_FAIL))?,
            constants: constants.ok_or_else(|| windows::core::Error::from(E_FAIL))?,
            blend_premultiplied: blend_premultiplied
                .ok_or_else(|| windows::core::Error::from(E_FAIL))?,
            blend_opaque: blend_opaque.ok_or_else(|| windows::core::Error::from(E_FAIL))?,
            a,
            b,
            size: (width.max(1), height.max(1)),
        })
    }

    pub fn resize(&mut self, device: &ID3D11Device, width: u32, height: u32) -> WinResult<()> {
        if self.a.width == width && self.a.height == height {
            return Ok(());
        }
        self.a = create_intermediate(device, width, height)?;
        self.b = create_intermediate(device, width, height)?;
        self.size = (width.max(1), height.max(1));
        Ok(())
    }

    fn upload(&self, context: &ID3D11DeviceContext, uniforms: &GlassUniforms) -> WinResult<()> {
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(
                &self.constants,
                0,
                D3D11_MAP_WRITE_DISCARD,
                0,
                Some(&mut mapped),
            )?;
            std::ptr::copy_nonoverlapping(
                uniforms as *const GlassUniforms as *const u8,
                mapped.pData as *mut u8,
                std::mem::size_of::<GlassUniforms>(),
            );
            context.Unmap(&self.constants, 0);
            context.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            context.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
        }
        Ok(())
    }

    fn pass(
        &self,
        context: &ID3D11DeviceContext,
        shader: &ID3D11PixelShader,
        srv: &ID3D11ShaderResourceView,
        target: &ID3D11RenderTargetView,
        blend: &ID3D11BlendState,
        uniforms: &GlassUniforms,
    ) -> WinResult<()> {
        // Each pass uploads its own constants: the blur axis changes per pass, so a
        // single upload per frame would make both blur directions identical.
        self.upload(context, uniforms)?;
        let (width, height) = self.size;
        unsafe {
            let viewport = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: width as f32,
                Height: height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            context.RSSetViewports(Some(&[viewport]));
            context.OMSetRenderTargets(
                Some(&[Some(target.clone())]),
                None::<&ID3D11DepthStencilView>,
            );
            context.OMSetBlendState(blend, None, u32::MAX);
            context.IASetInputLayout(None::<&ID3D11InputLayout>);
            context.IASetPrimitiveTopology(
                windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
            );
            context.VSSetShader(&self.vertex, None);
            context.PSSetShader(shader, None);
            context.PSSetShaderResources(0, Some(&[Some(srv.clone())]));
            context.Draw(3, 0);
        }
        Ok(())
    }

    /// Render one glass surface: five passes, one frame.
    ///
    /// `backdrop` is the captured desktop (or a 1x1 black texture when capture is
    /// unavailable, in which case the composites' acrylic/opaque mode draws a solid
    /// tint instead of sampling garbage).
    pub fn render(
        &mut self,
        context: &ID3D11DeviceContext,
        backdrop: &ID3D11ShaderResourceView,
        back_buffer: &ID3D11RenderTargetView,
        uniforms: &GlassUniforms,
    ) -> WinResult<()> {
        // 1. Downsample the panel region of the captured desktop into ping A.
        self.pass(
            context,
            &self.pixel_downsample,
            backdrop,
            &self.a.rtv,
            &self.blend_opaque,
            uniforms,
        )?;
        // 2. Separable blur, horizontal: A -> B.
        self.pass(
            context,
            &self.pixel_blur,
            &self.a.srv,
            &self.b.rtv,
            &self.blend_opaque,
            &uniforms.with_pass_dir([1.0, 0.0]),
        )?;
        // 3. Separable blur, vertical: B -> A.
        self.pass(
            context,
            &self.pixel_blur,
            &self.b.srv,
            &self.a.rtv,
            &self.blend_opaque,
            &uniforms.with_pass_dir([0.0, 1.0]),
        )?;
        // 4. Lens displacement and chromatic dispersion: A -> B.
        self.pass(
            context,
            &self.pixel_displacement,
            &self.a.srv,
            &self.b.rtv,
            &self.blend_opaque,
            uniforms,
        )?;
        // 5. Composite (tint, Fresnel, reflection, reveal) straight to the window.
        self.pass(
            context,
            &self.pixel_composite,
            &self.b.srv,
            back_buffer,
            &self.blend_premultiplied,
            uniforms,
        )
    }
}
