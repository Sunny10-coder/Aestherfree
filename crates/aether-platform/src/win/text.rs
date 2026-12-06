//! Direct2D + DirectWrite text over the glass surface.
//!
//! The glass pipeline writes premultiplied BGRA into the composition swap chain's back
//! buffer. This module wraps that same back buffer in an `ID2D1Bitmap1` and draws text
//! into it with DirectWrite, so glyphs are real ClearType/Greyscale-rasterised text
//! rendered by the GPU — not textured HTML.
//!
//! Ordering matters: D2D must draw *after* the glass passes and *before* `Present`.
//! The D2D device is created from the same `IDXGIDevice` as the D3D11 device, so both
//! write through the same immediate context and stay in order.

use windows::core::{Interface, Result as WinResult};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateDevice, ID2D1DeviceContext, ID2D1Image, ID2D1RenderTarget, ID2D1SolidColorBrush,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_NONE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11Texture2D};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGISurface;

/// Type ramp. Sizes are in DIPs (the D2D target carries the window DPI).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextStyle {
    /// The launcher search line.
    Display = 0,
    /// Result titles.
    Title = 1,
    /// Body copy and empty states.
    Body = 2,
    /// Paths, hints, footers.
    Caption = 3,
}

/// Named colours from the AETHER surface palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Primary,
    Secondary,
    Tertiary,
    Accent,
    /// 1px separator inside a glass panel.
    Hairline,
    /// Selected-row wash.
    Selection,
}

impl Tone {
    fn color(self) -> D2D1_COLOR_F {
        match self {
            Tone::Primary => D2D1_COLOR_F {
                r: 0.96,
                g: 0.97,
                b: 1.0,
                a: 0.95,
            },
            Tone::Secondary => D2D1_COLOR_F {
                r: 0.96,
                g: 0.97,
                b: 1.0,
                a: 0.58,
            },
            Tone::Tertiary => D2D1_COLOR_F {
                r: 0.96,
                g: 0.97,
                b: 1.0,
                a: 0.38,
            },
            Tone::Accent => D2D1_COLOR_F {
                r: 0.40,
                g: 0.76,
                b: 1.0,
                a: 1.0,
            },
            Tone::Hairline => D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.14,
            },
            Tone::Selection => D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.10,
            },
        }
    }
}

const FORMAT_COUNT: usize = 4;

pub struct TextRenderer {
    dc: ID2D1DeviceContext,
    rt: ID2D1RenderTarget,
    dwrite: IDWriteFactory,
    formats: Vec<IDWriteTextFormat>,
    primary: ID2D1SolidColorBrush,
    secondary: ID2D1SolidColorBrush,
    tertiary: ID2D1SolidColorBrush,
    accent: ID2D1SolidColorBrush,
    hairline: ID2D1SolidColorBrush,
    selection: ID2D1SolidColorBrush,
}

fn make_format(
    dwrite: &IDWriteFactory,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
) -> WinResult<IDWriteTextFormat> {
    // "Segoe UI Variable" is the Windows 11 UI font; DirectWrite's own font fallback
    // resolves it to Segoe UI on Windows 10 without any extra work here.
    let format = unsafe {
        dwrite.CreateTextFormat(
            windows::core::w!("Segoe UI Variable Display"),
            None::<&IDWriteFontCollection>,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            windows::core::w!("en-us"),
        )?
    };
    unsafe {
        format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
        format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
    }
    Ok(format)
}

impl TextRenderer {
    pub fn new(d3d: &ID3D11Device) -> WinResult<Self> {
        let dxgi: windows::Win32::Graphics::Dxgi::IDXGIDevice = d3d.cast()?;
        let d2d_device = unsafe { D2D1CreateDevice(&dxgi, None)? };
        let dc: ID2D1DeviceContext =
            unsafe { d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)? };
        let rt: ID2D1RenderTarget = dc.cast()?;
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };

        let formats = vec![
            make_format(&dwrite, 26.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            make_format(&dwrite, 15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            make_format(&dwrite, 13.5, DWRITE_FONT_WEIGHT_NORMAL)?,
            make_format(&dwrite, 11.5, DWRITE_FONT_WEIGHT_NORMAL)?,
        ];

        let brush = |tone: Tone| -> WinResult<ID2D1SolidColorBrush> {
            let color = tone.color();
            unsafe { rt.CreateSolidColorBrush(&color, None) }
        };
        let (primary, secondary, tertiary, accent, hairline, selection) = (
            brush(Tone::Primary)?,
            brush(Tone::Secondary)?,
            brush(Tone::Tertiary)?,
            brush(Tone::Accent)?,
            brush(Tone::Hairline)?,
            brush(Tone::Selection)?,
        );

        Ok(Self {
            dc,
            rt,
            dwrite,
            formats,
            primary,
            secondary,
            tertiary,
            accent,
            hairline,
            selection,
        })
    }

    fn brush(&self, tone: Tone) -> &ID2D1SolidColorBrush {
        match tone {
            Tone::Primary => &self.primary,
            Tone::Secondary => &self.secondary,
            Tone::Tertiary => &self.tertiary,
            Tone::Accent => &self.accent,
            Tone::Hairline => &self.hairline,
            Tone::Selection => &self.selection,
        }
    }

    /// Run one text pass over `surface` (the swap chain back buffer).
    ///
    /// The target is never cleared: everything already rendered by the glass
    /// pipeline stays and the glyphs blend on top of it.
    pub fn frame<F>(
        &self,
        surface: &ID3D11Texture2D,
        dpi_scale: f32,
        width_dip: f32,
        height_dip: f32,
        paint: F,
    ) -> WinResult<()>
    where
        F: FnOnce(&TextCanvas<'_>) -> WinResult<()>,
    {
        let dxgi_surface: IDXGISurface = surface.cast()?;
        let dpi = 96.0 * dpi_scale.clamp(0.5, 4.0);
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let bitmap = unsafe {
            self.dc
                .CreateBitmapFromDxgiSurface(&dxgi_surface, Some(&props))?
        };
        unsafe {
            self.dc.SetTarget(&bitmap);
            self.rt.BeginDraw();
            self.rt
                .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }

        let canvas = TextCanvas {
            dwrite: &self.dwrite,
            rt: &self.rt,
            formats: &self.formats,
            renderer: self,
            width: width_dip,
            height: height_dip,
        };
        let painted = paint(&canvas);

        let ended = unsafe { self.rt.EndDraw(None, None) };
        // Always detach the target, even if drawing failed, so the next frame can
        // bind the new back buffer cleanly after Present.
        unsafe { self.dc.SetTarget(None::<&ID2D1Image>) };
        painted?;
        ended
    }
}

pub struct TextCanvas<'a> {
    dwrite: &'a IDWriteFactory,
    rt: &'a ID2D1RenderTarget,
    formats: &'a [IDWriteTextFormat],
    renderer: &'a TextRenderer,
    width: f32,
    height: f32,
}

impl TextCanvas<'_> {
    /// Panel size in DIPs.
    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    fn format(&self, style: TextStyle) -> WinResult<&IDWriteTextFormat> {
        let index = style as usize;
        if index >= FORMAT_COUNT {
            return Err(windows::core::Error::from(E_FAIL));
        }
        self.formats
            .get(index)
            .ok_or_else(|| windows::core::Error::from(E_FAIL))
    }

    /// Draw one single-line run, clipped to `max_size` (width, height) without wrapping.
    pub fn text(
        &self,
        text: &str,
        style: TextStyle,
        tone: Tone,
        x: f32,
        y: f32,
        max_size: (f32, f32),
    ) -> WinResult<()> {
        if text.is_empty() {
            return Ok(());
        }
        let (max_width, max_height) = max_size;
        let units: Vec<u16> = text.encode_utf16().collect();
        let format = self.format(style)?;
        let layout = unsafe {
            self.dwrite
                .CreateTextLayout(&units, format, max_width.max(1.0), max_height.max(1.0))?
        };
        let brush = self.renderer.brush(tone);
        let color = tone.color();
        unsafe {
            brush.SetColor(&color);
            self.rt.DrawTextLayout(
                D2D_POINT_2F { x, y },
                &layout,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        Ok(())
    }

    /// Width and height of `text` in DIPs at the given style.
    pub fn measure(&self, text: &str, style: TextStyle) -> WinResult<(f32, f32)> {
        if text.is_empty() {
            return Ok((0.0, 0.0));
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        let format = self.format(style)?;
        let layout = unsafe {
            self.dwrite
                .CreateTextLayout(&units, format, self.width.max(1.0), 4096.0)?
        };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut metrics) }?;
        Ok((metrics.widthIncludingTrailingWhitespace, metrics.height))
    }

    /// Fill a rectangle, used for the caret, separators and the selected row wash.
    pub fn fill_rect(&self, tone: Tone, x: f32, y: f32, width: f32, height: f32) -> WinResult<()> {
        let rect = D2D_RECT_F {
            left: x,
            top: y,
            right: x + width.max(0.0),
            bottom: y + height.max(0.0),
        };
        let brush = self.renderer.brush(tone);
        let color = tone.color();
        unsafe {
            brush.SetColor(&color);
            self.rt.FillRectangle(&rect, brush);
        }
        Ok(())
    }
}
