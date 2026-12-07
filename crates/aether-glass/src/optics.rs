//! The optical model behind AETHER Glass.
//!
//! This is a physically inspired approximation, not a renderer of a real pane of
//! glass: a rounded-rect signed distance field becomes a surface normal, the normal
//! refracts the captured backdrop through a thin lens, and Fresnel terms add rim
//! light plus a contact shadow. Everything here is deterministic maths so it can be
//! tested on any host and then uploaded verbatim to the HLSL shaders.

use crate::material::GlassMaterial;

/// GPU constant buffer shared with `shaders/glass.hlsl`.
///
/// Field order and padding must match the HLSL `cbuffer GlassConstants`. The struct
/// is 208 bytes (13 * 16-byte registers), which is what `size_of` asserts below.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassUniforms {
    /// Straight RGBA tint.
    pub tint: [f32; 4],
    /// Specular colour (usually white with the highlight strength in alpha).
    pub highlight: [f32; 4],
    /// Inverse backdrop texture size, in pixels.
    pub inv_backdrop_size: [f32; 2],
    /// Corner radius in physical pixels.
    pub radius: f32,
    /// Lens displacement strength.
    pub refraction: f32,
    /// Apparent thickness.
    pub thickness: f32,
    /// Chromatic dispersion.
    pub dispersion: f32,
    /// Backdrop saturation multiplier.
    pub saturation: f32,
    /// Seconds since the surface appeared, for animated highlights.
    pub time: f32,
    /// Median backdrop luminance in 0..=1.
    pub luminance: f32,
    /// Surface opacity.
    pub opacity: f32,
    /// Blur radius in physical pixels.
    pub blur_radius: f32,
    /// Explicit padding: HLSL will not let the `float4 g_corners` straddle a 16-byte
    /// boundary, so it inserts four bytes here. Without this field every uniform from
    /// `corners` onwards would be uploaded four bytes out of place.
    pub _pad_corners: f32,
    /// Per-corner radii: top-left, top-right, bottom-right, bottom-left.
    pub corners: [f32; 4],
    /// x: contact shadow alpha, y: contact spread, z: ambient alpha, w: ambient blur.
    pub shadow: [f32; 4],
    /// Blur tap axis for the current pass: (1, 0) horizontal, (0, 1) vertical.
    pub pass_dir: [f32; 2],
    /// Screen-space UV of the panel's top-left corner inside the captured desktop.
    pub uv_offset: [f32; 2],
    /// Panel size as a fraction of the captured desktop.
    pub uv_scale: [f32; 2],
    /// Spring-driven appear progress, 0..=1.
    pub reveal: f32,
    /// How strongly the surface compensates for low-contrast backdrops, 0..=1.
    pub adaptive: f32,
    /// Window DPI scale, so the shader can keep rim widths physically consistent.
    pub dpi_scale: f32,
    /// 0 = refraction, 1 = acrylic, 2 = opaque. Matches `GlassMode`.
    pub mode: f32,
    /// Width of the lit rim in physical pixels.
    pub rim_width: f32,
    /// Strength of the reflected band across the top of the pane, 0..=1.
    pub reflection: f32,
    /// Number of symmetric tap pairs in use (0..=7).
    pub blur_pairs: f32,
    /// Gaussian sigma in pixels the weights were built for.
    pub blur_sigma: f32,
    /// Quality tier: 0 low, 1 balanced, 2 high.
    pub blur_quality: f32,
    /// Packing float; keeps the two weight vectors on 16-byte boundaries.
    pub blur_pad: f32,
    /// Normalised weights `w0..w3`: `w0` is the centre tap, `w1..` the pairs.
    pub blur_weights: [f32; 4],
    /// Normalised weights `w4..w7`.
    pub blur_weights_hi: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<GlassUniforms>() == 208);
const _: () = assert!(std::mem::size_of::<GlassUniforms>() % 16 == 0);

/// Highest number of symmetric tap pairs the constant buffer can carry.
pub const MAX_BLUR_PAIRS: u32 = 7;

/// One separable gaussian kernel, ready to upload.
///
/// `weights[0]` is the centre tap and `weights[1..=pairs]` are the symmetric pairs, so
/// the full kernel is `weights[0] + 2 * weights[1..=pairs]`. The sum is exactly 1, which
/// is what lets the shader skip its old per-pixel division by the weight sum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlurKernel {
    pub pairs: u32,
    pub sigma: f32,
    pub weights: [f32; 8],
}

impl BlurKernel {
    /// Sum of the whole symmetric kernel; 1.0 when normalised.
    pub fn total(&self) -> f32 {
        let mut total = self.weights[0];
        for weight in &self.weights[1..=self.pairs as usize] {
            total += 2.0 * weight;
        }
        total
    }
}

/// Normalised discrete gaussian over `pairs` symmetric taps.
///
/// Cheaper hardware gets fewer pairs (fewer texture fetches) and the sigma is capped at
/// 0.9 pairs so the kernel never truncates so hard that the blur turns into a box.
pub fn gaussian_kernel(sigma: f32, pairs: u32) -> BlurKernel {
    let pairs = pairs.clamp(1, MAX_BLUR_PAIRS);
    let sigma = if sigma.is_finite() {
        sigma.clamp(0.5, pairs as f32 * 0.9)
    } else {
        1.0
    };
    let mut raw = [0.0f32; 8];
    let mut total = 0.0f32;
    for (k, slot) in raw.iter_mut().enumerate().take(pairs as usize + 1) {
        let kf = k as f32;
        let value = (-(kf * kf) / (2.0 * sigma * sigma)).exp();
        *slot = value;
        total += if k == 0 { value } else { 2.0 * value };
    }
    let mut weights = [0.0f32; 8];
    if total > 0.0 {
        for k in 0..=pairs as usize {
            weights[k] = raw[k] / total;
        }
    }
    BlurKernel {
        pairs,
        sigma,
        weights,
    }
}

/// How much of the GPU budget the glass is allowed to use.
///
/// The pass count never changes; only the number of taps inside the two blur passes, so
/// a low tier is a straight reduction in texture fetches rather than a different look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// 3 pairs (7 taps): integrated GPUs, WARP, remote sessions.
    Low,
    /// 5 pairs (11 taps): the default.
    Balanced,
    /// 7 pairs (15 taps): discrete GPUs.
    High,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Low, Quality::Balanced, Quality::High];

    pub const fn pairs(self) -> u32 {
        match self {
            Quality::Low => 3,
            Quality::Balanced => 5,
            Quality::High => 7,
        }
    }

    pub const fn index(self) -> u32 {
        match self {
            Quality::Low => 0,
            Quality::Balanced => 1,
            Quality::High => 2,
        }
    }

    pub const fn from_index(index: u32) -> Quality {
        match index {
            0 => Quality::Low,
            2 => Quality::High,
            _ => Quality::Balanced,
        }
    }

    /// Pick a tier from what the device actually is.
    pub const fn for_hardware(hardware: bool, software: bool) -> Quality {
        if software {
            Quality::Low
        } else if hardware {
            Quality::High
        } else {
            Quality::Balanced
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Quality::Low => "low (7 taps)",
            Quality::Balanced => "balanced (11 taps)",
            Quality::High => "high (15 taps)",
        }
    }

    /// Kernel for a blur radius expressed in physical pixels.
    pub fn kernel(self, blur_radius_px: f32) -> BlurKernel {
        let radius = if blur_radius_px.is_finite() {
            blur_radius_px.clamp(0.0, 256.0)
        } else {
            0.0
        };
        // 0.32 * radius keeps the visible extent close to the authored blur radius at
        // the balanced tier; the cap in gaussian_kernel stops the tail from clipping.
        gaussian_kernel(radius * 0.32, self.pairs())
    }
}

impl GlassUniforms {
    /// Build the constant buffer for a material at a physical pixel size.
    pub fn from_material(
        material: &GlassMaterial,
        backdrop_px: [u32; 2],
        dpi_scale: f32,
        time: f32,
        luminance: f32,
    ) -> Self {
        let w = backdrop_px[0].max(1) as f32;
        let h = backdrop_px[1].max(1) as f32;
        let scale = dpi_scale.clamp(0.5, 4.0);
        let r = material.corner_radius * scale;
        let blur_px = material.blur_radius * scale;
        let kernel = Quality::Balanced.kernel(blur_px);
        Self {
            tint: material.tint,
            highlight: [1.0, 1.0, 1.0, material.highlight],
            inv_backdrop_size: [1.0 / w, 1.0 / h],
            radius: r,
            refraction: material.refraction,
            thickness: material.thickness,
            dispersion: material.dispersion,
            saturation: material.saturation,
            time,
            luminance,
            opacity: material.opacity,
            blur_radius: blur_px,
            _pad_corners: 0.0,
            corners: [r, r, r, r],
            shadow: [
                material.shadow * 0.35,
                6.0 * scale,
                material.shadow * 0.5,
                18.0 * scale,
            ],
            pass_dir: [0.0, 0.0],
            uv_offset: [0.0, 0.0],
            uv_scale: [1.0, 1.0],
            reveal: 1.0,
            adaptive: 1.0,
            dpi_scale: scale,
            mode: 0.0,
            rim_width: 1.5 * scale,
            reflection: material.highlight * 0.6,
            blur_pairs: kernel.pairs as f32,
            blur_sigma: kernel.sigma,
            blur_quality: Quality::Balanced.index() as f32,
            blur_pad: 0.0,
            blur_weights: [
                kernel.weights[0],
                kernel.weights[1],
                kernel.weights[2],
                kernel.weights[3],
            ],
            blur_weights_hi: [
                kernel.weights[4],
                kernel.weights[5],
                kernel.weights[6],
                kernel.weights[7],
            ],
        }
    }

    /// Set the blur tap axis for one separable pass.
    pub fn with_pass_dir(mut self, direction: [f32; 2]) -> Self {
        self.pass_dir = direction;
        self
    }

    /// Map panel-local UVs onto the captured desktop region.
    ///
    /// `offset` is the panel's top-left corner as a fraction of the captured desktop
    /// and `scale` its size, so the glass refracts the pixels actually behind it
    /// rather than the whole screen squeezed into the panel.
    pub fn with_backdrop_region(mut self, offset: [f32; 2], scale: [f32; 2]) -> Self {
        self.uv_offset = offset;
        self.uv_scale = [scale[0].max(1e-4), scale[1].max(1e-4)];
        self
    }

    /// Spring-driven appear progress, clamped to 0..=1.
    pub fn with_reveal(mut self, reveal: f32) -> Self {
        self.reveal = reveal.clamp(0.0, 1.0);
        self
    }

    /// Recompute the blur kernel for a quality tier from the current blur radius.
    ///
    /// Cheap hardware gets fewer, wider taps; that keeps the pass count identical while
    /// cutting the per-pixel texture fetches, which is what actually costs time.
    pub fn with_quality(mut self, quality: Quality) -> Self {
        self.apply_kernel(quality.kernel(self.blur_radius));
        self.blur_quality = quality.index() as f32;
        self
    }

    /// Install a kernel that was computed elsewhere (used by tests and the self-test).
    pub fn with_blur_kernel(mut self, kernel: BlurKernel) -> Self {
        self.apply_kernel(kernel);
        self
    }

    fn apply_kernel(&mut self, kernel: BlurKernel) {
        self.blur_weights = [
            kernel.weights[0],
            kernel.weights[1],
            kernel.weights[2],
            kernel.weights[3],
        ];
        self.blur_weights_hi = [
            kernel.weights[4],
            kernel.weights[5],
            kernel.weights[6],
            kernel.weights[7],
        ];
        self.blur_pairs = kernel.pairs as f32;
        self.blur_sigma = kernel.sigma;
    }

    /// Clamp every field into its documented range and replace `NaN`/infinity.
    ///
    /// Shader input can come from a broken capture (zero-sized backdrop), a DPI change
    /// mid-frame or a material file edited by hand. A single `NaN` in the constant
    /// buffer makes the whole pane render black, so the values are repaired before they
    /// are uploaded rather than trusted.
    pub fn sanitize(mut self) -> Self {
        fn finite(value: f32, fallback: f32) -> f32 {
            if value.is_finite() {
                value
            } else {
                fallback
            }
        }
        let clamp = |value: f32, low: f32, high: f32, fallback: f32| {
            finite(value, fallback).clamp(low, high)
        };

        self.tint = self.tint.map(|v| clamp(v, 0.0, 1.0, 0.5));
        self.highlight = self.highlight.map(|v| clamp(v, 0.0, 1.0, 0.5));
        self.inv_backdrop_size = [
            clamp(self.inv_backdrop_size[0], 0.0, 1.0, 0.0),
            clamp(self.inv_backdrop_size[1], 0.0, 1.0, 0.0),
        ];
        self.radius = clamp(self.radius, 0.0, 4096.0, 16.0);
        self.corners = self.corners.map(|v| clamp(v, 0.0, 4096.0, self.radius));
        self.refraction = clamp(self.refraction, 0.0, 1.0, 0.0);
        self.thickness = clamp(self.thickness, 0.0, 64.0, 1.0);
        self.dispersion = clamp(self.dispersion, 0.0, 1.0, 0.0);
        self.saturation = clamp(self.saturation, 0.0, 2.0, 1.0);
        self.time = finite(self.time, 0.0);
        self.luminance = clamp(self.luminance, 0.0, 1.0, 0.5);
        self.opacity = clamp(self.opacity, 0.0, 1.0, 1.0);
        self.blur_radius = clamp(self.blur_radius, 0.0, 256.0, 0.0);
        self.shadow = self.shadow.map(|v| clamp(v, 0.0, 256.0, 0.0));
        self.pass_dir = [
            clamp(self.pass_dir[0], -1.0, 1.0, 0.0),
            clamp(self.pass_dir[1], -1.0, 1.0, 0.0),
        ];
        self.uv_offset = [
            clamp(self.uv_offset[0], 0.0, 1.0, 0.0),
            clamp(self.uv_offset[1], 0.0, 1.0, 0.0),
        ];
        self.uv_scale = [
            clamp(self.uv_scale[0], 1e-4, 1.0, 1.0),
            clamp(self.uv_scale[1], 1e-4, 1.0, 1.0),
        ];
        self.reveal = clamp(self.reveal, 0.0, 1.0, 1.0);
        self.adaptive = clamp(self.adaptive, 0.0, 1.0, 1.0);
        self.dpi_scale = clamp(self.dpi_scale, 0.5, 4.0, 1.0);
        self.mode = clamp(self.mode.round(), 0.0, 2.0, 0.0);
        self.rim_width = clamp(self.rim_width, 0.0, 8.0, 1.0);
        self.reflection = clamp(self.reflection, 0.0, 1.0, 0.0);

        // A malformed kernel (hand-built uniforms) would darken the pane, so it is
        // rebuilt from whatever quality tier the buffer claims.
        let quality = Quality::from_index(self.blur_quality as u32);
        let kernel = quality.kernel(self.blur_radius);
        self.apply_kernel(kernel);
        self.blur_quality = quality.index() as f32;
        self
    }

    /// Rendering path: 0 refraction, 1 acrylic, 2 opaque.
    pub fn with_mode(mut self, mode: GlassMode) -> Self {
        self.mode = match mode {
            GlassMode::Refraction => 0.0,
            GlassMode::Acrylic => 1.0,
            GlassMode::Opaque => 2.0,
        };
        self
    }
}

/// Schlick approximation of the Fresnel reflectance for an unpolarised dielectric.
/// `cos_theta` is the cosine of the angle between view and surface normal.
pub fn fresnel(cos_theta: f32, f0: f32) -> f32 {
    let c = cos_theta.clamp(0.0, 1.0);
    let m = 1.0 - c;
    f0 + (1.0 - f0) * m.powi(5)
}

/// Fresnel reflectance at normal incidence for an interface with `ior`.
pub fn f0_from_ior(ior: f32) -> f32 {
    let n = ior.max(1.0);
    let t = (n - 1.0) / (n + 1.0);
    (t * t).clamp(0.0, 1.0)
}

/// Displacement vector for a point on the glass surface.
///
/// `normal` is the outward surface normal in tangent space, `edge_distance` the
/// distance to the nearest edge in pixels, and `radius` the corner radius. The lens
/// bends light most near the rim, which is what gives the characteristic thick-edge
/// look; the falloff is smooth so there is no visible seam in the middle.
pub fn refraction_offset(
    normal: [f32; 2],
    edge_distance: f32,
    radius: f32,
    material: &GlassMaterial,
    scale: f32,
) -> [f32; 2] {
    let r = radius.max(1.0);
    // 0 at the centre, 1 at the rim.
    let rim = (1.0 - (edge_distance.max(0.0) / r).min(1.0)).powf(1.6);
    let lens = (material.ior - 1.0) * 2.0 * material.thickness;
    let amount = material.refraction * lens * rim * 14.0 * scale;
    [normal[0] * amount, normal[1] * amount]
}

/// Per-channel displacement multipliers for chromatic dispersion.
pub fn chromatic_spread(material: &GlassMaterial) -> [f32; 3] {
    // Blue bends more than red: index of refraction rises toward short wavelengths.
    let d = material.dispersion * 0.22;
    let red = 1.0 - d;
    let green = 1.0;
    let blue = 1.0 + d;
    [red, green, blue]
}

/// Edge light bending: a bright, thin rim whose intensity depends on how steeply the
/// surface curves away from the viewer.
pub fn edge_light(cos_theta: f32, ior: f32, strength: f32) -> f32 {
    let rim = 1.0 - cos_theta.clamp(0.0, 1.0);
    let f = fresnel(cos_theta, f0_from_ior(ior));
    (f * 1.6 + rim.powi(3) * 0.35) * strength.clamp(0.0, 1.0)
}

/// Weighted median-ish luminance of a backdrop sample grid.
///
/// Samples near the centre of the surface matter more, because that is where the
/// content the user reads sits. An empty grid reports mid grey rather than 0, so a
/// failed capture cannot produce white text on a white window.
pub fn adaptive_luminance(samples: &[[f32; 3]]) -> f32 {
    if samples.is_empty() {
        return 0.5;
    }
    let n = samples.len();
    let side = (n as f32).sqrt().ceil().max(1.0);
    let center = (side - 1.0) * 0.5;
    let mut weighted = 0.0;
    let mut total = 0.0;
    for (i, s) in samples.iter().enumerate() {
        let x = (i as f32 % side) - center;
        let y = (i as f32 / side).floor() - center;
        let dist = (x * x + y * y).sqrt() / (center.max(0.5) * std::f32::consts::SQRT_2);
        let weight = 1.0 - dist.clamp(0.0, 1.0) * 0.6;
        let l = 0.2126 * s[0] + 0.7152 * s[1] + 0.0722 * s[2];
        weighted += l * weight;
        total += weight;
    }
    if total <= 0.0 {
        0.5
    } else {
        (weighted / total).clamp(0.0, 1.0)
    }
}

/// Text colour plus the scrim the surface must draw behind it.
///
/// Mid-grey wallpaper is the hard case: neither white nor black text alone reaches
/// WCAG AA there, which is why a real glass material needs a contrast scrim rather
/// than pretending transparency is free.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Foreground {
    pub color: [f32; 4],
    /// Alpha of an opaque scrim (black or white) drawn behind text.
    pub scrim_alpha: f32,
    pub scrim_dark: bool,
}

const TEXT_LIGHT: [f32; 4] = [0.98, 0.98, 1.0, 0.96];
const TEXT_DARK: [f32; 4] = [0.06, 0.07, 0.10, 0.96];
// Rec.709 luminance of the two text colours above, precomputed.
const TEXT_LIGHT_LUM: f32 = 0.9814;
const TEXT_DARK_LUM: f32 = 0.0700;
/// Safety margin so floating point rounding cannot drop below the AA target.
const CONTRAST_MARGIN: f32 = 0.006;
/// Target AA contrast for body text.
pub const MIN_CONTRAST: f32 = 4.5;

/// Text/icon colour and scrim that keep a WCAG-AA contrast ratio against the glass.
pub fn foreground_for(luminance: f32) -> Foreground {
    let lum = luminance.clamp(0.0, 1.0);
    // Light text needs the backdrop at or below this luminance to hit AA.
    let light_limit = (TEXT_LIGHT_LUM + 0.05) / MIN_CONTRAST - 0.05 - CONTRAST_MARGIN;
    // Dark text needs the backdrop at or above this luminance.
    let dark_limit = (TEXT_DARK_LUM + 0.05) * MIN_CONTRAST - 0.05 + CONTRAST_MARGIN;

    let light_alpha = if lum <= light_limit {
        0.0
    } else if lum >= 1.0 {
        1.0
    } else {
        (1.0 - light_limit / lum).clamp(0.0, 1.0)
    };
    let dark_alpha = if lum >= dark_limit {
        0.0
    } else {
        ((dark_limit - lum) / (1.0 - lum).max(1e-3)).clamp(0.0, 1.0)
    };

    if light_alpha <= dark_alpha + 0.02 {
        Foreground {
            color: TEXT_LIGHT,
            scrim_alpha: light_alpha.min(0.9),
            scrim_dark: true,
        }
    } else {
        Foreground {
            color: TEXT_DARK,
            scrim_alpha: dark_alpha.min(0.9),
            scrim_dark: false,
        }
    }
}

/// Relative luminance contrast ratio, used by tests and the settings preview.
pub fn contrast_ratio(l1: f32, l2: f32) -> f32 {
    let a = l1.max(l2) + 0.05;
    let b = l1.min(l2) + 0.05;
    a / b
}

/// Derive an accent colour from wallpaper samples.
///
/// The result is the most saturated frequent hue, normalised for contrast so an
/// almost-white wallpaper still produces a usable accent rather than pale grey.
pub fn accent_from_wallpaper(samples: &[[f32; 3]]) -> [f32; 4] {
    if samples.is_empty() {
        return [0.47, 0.66, 1.0, 1.0];
    }
    let mut best = [0.47, 0.66, 1.0];
    let mut best_score = f32::MIN;
    for s in samples {
        let (h, sat, val) = rgb_to_hsv(s[0], s[1], s[2]);
        // Mid-to-bright, saturated colours read best as accents.
        let score = sat * 0.75 + (1.0 - (val - 0.6).abs()) * 0.25;
        if score > best_score {
            best_score = score;
            let _ = h;
            let out_sat = sat.clamp(0.45, 0.95);
            let out_val = val.clamp(0.55, 0.95);
            let (r, g, b) = hsv_to_rgb(h, out_sat, out_val);
            best = [r, g, b];
        }
    }
    [best[0], best[1], best[2], 1.0]
}

pub fn rgb_to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let h = if delta.abs() < 1e-6 {
        0.0
    } else if (max - r).abs() < 1e-6 {
        60.0 * (((g - b) / delta) % 6.0)
    } else if (max - g).abs() < 1e-6 {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    let h = if h < 0.0 { h + 360.0 } else { h };
    let s = if max <= 1e-6 { 0.0 } else { delta / max };
    (h, s, max)
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let c = v * s;
    let h = ((h % 360.0) + 360.0) % 360.0;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let (r1, g1, b1) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    (r1 + m, g1 + m, b1 + m)
}

/// Which rendering path the current machine can support.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassMode {
    /// DXGI desktop duplication + D3D11 refraction shader.
    Refraction,
    /// DWM acrylic on the window itself, no captured backdrop.
    Acrylic,
    /// Opaque brush; used for high contrast, remote sessions and remote GPUs.
    Opaque,
}

impl GlassMode {
    /// Honest capability selection. Refraction is only chosen when capture actually
    /// worked (or is at least known-good), not optimistically.
    pub fn choose(
        has_capture: bool,
        composition_enabled: bool,
        high_contrast: bool,
        material: &GlassMaterial,
    ) -> GlassMode {
        if high_contrast || !composition_enabled || !material.needs_backdrop() {
            GlassMode::Opaque
        } else if has_capture {
            GlassMode::Refraction
        } else {
            GlassMode::Acrylic
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            GlassMode::Refraction => "real-time refraction (captured backdrop)",
            GlassMode::Acrylic => "DWM acrylic fallback",
            GlassMode::Opaque => "opaque fallback",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::Preset;

    #[test]
    fn uniforms_are_gpu_register_aligned() {
        assert_eq!(std::mem::size_of::<GlassUniforms>(), 208);
        assert_eq!(std::mem::size_of::<GlassUniforms>() % 16, 0);
        assert_eq!(std::mem::align_of::<GlassUniforms>(), 4);
    }

    #[test]
    fn pass_region_reveal_and_mode_are_buildable() {
        let m = Preset::LiquidGlass.material();
        let u = GlassUniforms::from_material(&m, [800, 600], 1.25, 1.0, 0.4)
            .with_pass_dir([1.0, 0.0])
            .with_backdrop_region([0.25, 0.1], [0.5, 0.4])
            .with_reveal(1.7)
            .with_mode(GlassMode::Acrylic);
        assert_eq!(u.pass_dir, [1.0, 0.0]);
        assert_eq!(u.uv_offset, [0.25, 0.1]);
        assert_eq!(u.uv_scale, [0.5, 0.4]);
        assert_eq!(u.reveal, 1.0, "reveal is clamped");
        assert_eq!(u.mode, 1.0);
        assert_eq!(u.dpi_scale, 1.25);
        assert_eq!(u.with_mode(GlassMode::Opaque).mode, 2.0);
    }

    #[test]
    fn uniforms_scale_with_dpi() {
        let m = Preset::LiquidGlass.material();
        let a = GlassUniforms::from_material(&m, [800, 600], 1.0, 0.0, 0.3);
        let b = GlassUniforms::from_material(&m, [800, 600], 2.0, 0.0, 0.3);
        assert!((b.radius - a.radius * 2.0).abs() < 0.01);
        assert!((b.blur_radius - a.blur_radius * 2.0).abs() < 0.01);
        assert!((a.inv_backdrop_size[0] - 1.0 / 800.0).abs() < 1e-6);
    }

    #[test]
    fn fresnel_is_monotonic_and_bounded() {
        let mut prev = fresnel(1.0, 0.04);
        assert!((prev - 0.04).abs() < 1e-6);
        for i in 0..100 {
            let c = 1.0 - i as f32 / 100.0;
            let f = fresnel(c, 0.04);
            assert!(f >= prev - 1e-6, "fresnel must not decrease");
            assert!((0.0..=1.0).contains(&f));
            prev = f;
        }
        assert!(fresnel(0.0, 0.04) > 0.99);
    }

    #[test]
    fn f0_matches_known_glass_value() {
        let f0 = f0_from_ior(1.5);
        assert!((f0 - 0.04).abs() < 0.001, "f0={f0}");
    }

    #[test]
    fn refraction_is_stronger_at_the_rim_than_at_the_centre() {
        let m = Preset::LiquidGlass.material();
        let centre = refraction_offset([1.0, 0.0], 100.0, 20.0, &m, 1.0);
        let rim = refraction_offset([1.0, 0.0], 0.0, 20.0, &m, 1.0);
        assert!(rim[0] > centre[0]);
        // A zero-refraction material does not displace anything.
        let mut flat = m.clone();
        flat.refraction = 0.0;
        assert_eq!(
            refraction_offset([1.0, 0.0], 0.0, 20.0, &flat, 1.0),
            [0.0, 0.0]
        );
    }

    #[test]
    fn dispersion_separates_blue_more_than_red() {
        let m = Preset::CyberGlass.material();
        let spread = chromatic_spread(&m);
        assert!(spread[0] < spread[1] && spread[1] < spread[2]);
    }

    #[test]
    fn luminance_tracks_backdrop_brightness() {
        let dark = vec![[0.02, 0.02, 0.03]; 16];
        let light = vec![[0.95, 0.95, 0.94]; 16];
        assert!(adaptive_luminance(&dark) < 0.1);
        assert!(adaptive_luminance(&light) > 0.9);
        assert_eq!(adaptive_luminance(&[]), 0.5);
    }

    #[test]
    fn foreground_choice_meets_contrast_targets() {
        for lum in [0.0, 0.05, 0.1, 0.2, 0.35, 0.5, 0.7, 0.9, 1.0] {
            let fg = foreground_for(lum);
            let scrim_lum = if fg.scrim_dark { 0.0 } else { 1.0 };
            let bg = lum * (1.0 - fg.scrim_alpha) + scrim_lum * fg.scrim_alpha;
            let fg_lum = 0.2126 * fg.color[0] + 0.7152 * fg.color[1] + 0.0722 * fg.color[2];
            let ratio = contrast_ratio(fg_lum, bg);
            assert!(
                ratio >= MIN_CONTRAST,
                "lum={lum} scrim={} ratio={ratio}",
                fg.scrim_alpha
            );
        }
    }

    #[test]
    fn wallpaper_accent_is_saturated_and_usable() {
        let samples = vec![
            [0.9, 0.92, 0.95],
            [0.88, 0.9, 0.93],
            [0.12, 0.55, 0.86],
            [0.9, 0.91, 0.94],
        ];
        let accent = accent_from_wallpaper(&samples);
        let (_, sat, val) = rgb_to_hsv(accent[0], accent[1], accent[2]);
        assert!(sat >= 0.4, "sat={sat}");
        assert!((0.5..=1.0).contains(&val), "val={val}");
        assert_eq!(accent_from_wallpaper(&[]).len(), 4);
    }

    #[test]
    fn hsv_round_trips() {
        for (r, g, b) in [
            (0.2_f32, 0.5_f32, 0.9_f32),
            (1.0, 0.0, 0.0),
            (0.5, 0.5, 0.5),
        ] {
            let (h, s, v) = rgb_to_hsv(r, g, b);
            let (r2, g2, b2) = hsv_to_rgb(h, s, v);
            assert!((r - r2).abs() < 1e-3 && (g - g2).abs() < 1e-3 && (b - b2).abs() < 1e-3);
        }
    }

    #[test]
    fn gaussian_kernel_is_normalised_and_symmetric() {
        for quality in Quality::ALL {
            for radius in [0.0, 1.0, 6.0, 24.0, 96.0, 400.0] {
                let kernel = quality.kernel(radius);
                assert_eq!(kernel.pairs, quality.pairs());
                assert!(
                    (kernel.total() - 1.0).abs() < 1e-5,
                    "{} radius {radius}: kernel sums to {}",
                    quality.label(),
                    kernel.total()
                );
                // Centre is the heaviest tap and the tail is monotonically lighter.
                assert!(kernel.weights[0] > 0.0);
                for k in 2..=kernel.pairs as usize {
                    assert!(
                        kernel.weights[k] <= kernel.weights[k - 1] + 1e-6,
                        "weights must decrease: {:?}",
                        kernel.weights
                    );
                }
                // Unused taps stay zero so a stale buffer cannot add energy.
                for weight in &kernel.weights[kernel.pairs as usize + 1..] {
                    assert_eq!(*weight, 0.0);
                }
            }
        }
    }

    #[test]
    fn kernel_sigma_is_bounded_by_the_tap_count() {
        let kernel = gaussian_kernel(1000.0, 3);
        assert!(kernel.sigma <= 3.0 * 0.9 + 1e-6, "sigma={}", kernel.sigma);
        let kernel = gaussian_kernel(0.0, 5);
        assert!(kernel.sigma >= 0.5 - 1e-6, "sigma={}", kernel.sigma);
        // Out-of-range tap counts are clamped, never panicking.
        assert_eq!(gaussian_kernel(2.0, 0).pairs, 1);
        assert_eq!(gaussian_kernel(2.0, 99).pairs, MAX_BLUR_PAIRS);
        assert!(gaussian_kernel(f32::NAN, 4).sigma.is_finite());
    }

    #[test]
    fn quality_tiers_trade_taps_for_fidelity() {
        let low = Quality::Low.kernel(24.0);
        let high = Quality::High.kernel(24.0);
        assert!(low.pairs < high.pairs);
        // Fewer taps means less work per pixel.
        assert!(2 * low.pairs + 1 < 2 * high.pairs + 1);
        assert_eq!(Quality::from_index(0), Quality::Low);
        assert_eq!(Quality::from_index(2), Quality::High);
        assert_eq!(Quality::from_index(99), Quality::Balanced);
        assert_eq!(Quality::for_hardware(true, false), Quality::High);
        assert_eq!(Quality::for_hardware(false, true), Quality::Low);
        assert_eq!(Quality::for_hardware(false, false), Quality::Balanced);
        // The chosen tier reaches the constant buffer.
        let m = Preset::LiquidGlass.material();
        let u =
            GlassUniforms::from_material(&m, [800, 600], 1.0, 0.0, 0.5).with_quality(Quality::Low);
        assert_eq!(u.blur_quality, 0.0);
        assert_eq!(u.blur_pairs, 3.0);
        assert!(
            (u.blur_weights[0] + 2.0 * (u.blur_weights[1] + u.blur_weights[2] + u.blur_weights[3])
                - 1.0)
                .abs()
                < 1e-5
        );
    }

    #[test]
    fn sanitize_repairs_shader_input() {
        let m = Preset::LiquidGlass.material();
        let mut u = GlassUniforms::from_material(&m, [800, 600], 1.0, 0.0, 0.5);
        u.radius = f32::NAN;
        u.opacity = 7.0;
        u.mode = 9.0;
        u.blur_radius = f32::INFINITY;
        u.uv_scale = [0.0, f32::NAN];
        u.tint = [f32::NAN, 2.0, -1.0, 0.5];
        u.dpi_scale = 0.0;
        u.time = f32::NAN;
        let repaired = u.sanitize();
        assert!(repaired.radius.is_finite() && repaired.radius > 0.0);
        assert_eq!(repaired.opacity, 1.0);
        assert_eq!(repaired.mode, 2.0);
        assert!(repaired.blur_radius.is_finite());
        assert!(repaired.uv_scale[0] > 0.0 && repaired.uv_scale[1] <= 1.0);
        assert!(repaired.tint.iter().all(|v| (0.0..=1.0).contains(v)));
        assert_eq!(repaired.dpi_scale, 0.5);
        assert_eq!(repaired.time, 0.0);
        assert!(
            (repaired.blur_weights[0]
                + 2.0
                    * (repaired.blur_weights[1]
                        + repaired.blur_weights[2]
                        + repaired.blur_weights[3]
                        + repaired.blur_weights_hi[0])
                - 1.0)
                .abs()
                < 1e-5
        );
        // Sanitising a valid buffer changes nothing that matters.
        let clean = GlassUniforms::from_material(&m, [800, 600], 1.0, 0.0, 0.5);
        let again = clean.sanitize();
        assert_eq!(again.blur_pairs, clean.blur_pairs);
        assert!((again.opacity - clean.opacity).abs() < 1e-6);
    }

    #[test]
    fn glass_mode_degrades_honestly() {
        let m = Preset::LiquidGlass.material();
        assert_eq!(
            GlassMode::choose(true, true, false, &m),
            GlassMode::Refraction
        );
        assert_eq!(
            GlassMode::choose(false, true, false, &m),
            GlassMode::Acrylic
        );
        assert_eq!(GlassMode::choose(true, true, true, &m), GlassMode::Opaque);
        assert_eq!(
            GlassMode::choose(true, true, false, &Preset::TransparentMinimal.material()),
            GlassMode::Opaque
        );
    }
}
