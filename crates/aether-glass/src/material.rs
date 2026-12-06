//! Glass material model: twelve presets plus a fully independent custom material.
//!
//! A material is pure data. It is validated and clamped once, then uploaded to the
//! GPU as `GlassUniforms`, so the dock, notch, launcher and file manager cannot
//! diverge in how they interpret "blur" or "refraction".

use serde::{Deserialize, Serialize};

/// Numeric ranges the shaders and the settings UI agree on.
pub mod range {
    pub const BLUR: (f32, f32) = (0.0, 48.0);
    pub const REFRACTION: (f32, f32) = (0.0, 1.0);
    pub const OPACITY: (f32, f32) = (0.0, 1.0);
    pub const SATURATION: (f32, f32) = (0.0, 2.0);
    pub const RADIUS: (f32, f32) = (0.0, 64.0);
    pub const SHADOW: (f32, f32) = (0.0, 1.0);
    pub const DISPERSION: (f32, f32) = (0.0, 1.0);
    pub const HIGHLIGHT: (f32, f32) = (0.0, 1.0);
    pub const ANIMATION: (f32, f32) = (0.0, 3.0);
    pub const THICKNESS: (f32, f32) = (0.05, 1.0);
    pub const IOR: (f32, f32) = (1.0, 1.9);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    CrystalClear,
    LiquidGlass,
    FrostedGlass,
    DarkObsidian,
    Graphite,
    Aurora,
    PearlWhite,
    MidnightBlue,
    Titanium,
    TransparentMinimal,
    CyberGlass,
    Custom,
}

impl Preset {
    pub const ALL: [Preset; 12] = [
        Preset::CrystalClear,
        Preset::LiquidGlass,
        Preset::FrostedGlass,
        Preset::DarkObsidian,
        Preset::Graphite,
        Preset::Aurora,
        Preset::PearlWhite,
        Preset::MidnightBlue,
        Preset::Titanium,
        Preset::TransparentMinimal,
        Preset::CyberGlass,
        Preset::Custom,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Preset::CrystalClear => "crystal-clear",
            Preset::LiquidGlass => "liquid-glass",
            Preset::FrostedGlass => "frosted-glass",
            Preset::DarkObsidian => "dark-obsidian",
            Preset::Graphite => "graphite",
            Preset::Aurora => "aurora",
            Preset::PearlWhite => "pearl-white",
            Preset::MidnightBlue => "midnight-blue",
            Preset::Titanium => "titanium",
            Preset::TransparentMinimal => "transparent-minimal",
            Preset::CyberGlass => "cyber-glass",
            Preset::Custom => "custom",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Preset::CrystalClear => "Crystal Clear",
            Preset::LiquidGlass => "Liquid Glass",
            Preset::FrostedGlass => "Frosted Glass",
            Preset::DarkObsidian => "Dark Obsidian",
            Preset::Graphite => "Graphite",
            Preset::Aurora => "Aurora",
            Preset::PearlWhite => "Pearl White",
            Preset::MidnightBlue => "Midnight Blue",
            Preset::Titanium => "Titanium",
            Preset::TransparentMinimal => "Transparent Minimal",
            Preset::CyberGlass => "Cyber Glass",
            Preset::Custom => "Custom Material",
        }
    }

    pub fn from_id(id: &str) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| p.id() == id)
    }
}

/// A concrete, GPU-ready material description.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlassMaterial {
    pub preset: Preset,
    /// Blur radius in DIPs applied to the captured backdrop before refraction.
    pub blur_radius: f32,
    /// Strength of the lens-style displacement, 0..=1.
    pub refraction: f32,
    /// Surface opacity: 0 is pure glass, 1 is an opaque panel.
    pub opacity: f32,
    /// Backdrop saturation multiplier (1.0 leaves it untouched).
    pub saturation: f32,
    /// Corner radius in DIPs.
    pub corner_radius: f32,
    /// Layered/contact shadow strength, 0..=1.
    pub shadow: f32,
    /// Chromatic dispersion (fringe separation), 0..=1.
    pub dispersion: f32,
    /// Specular highlight and Fresnel rim strength, 0..=1.
    pub highlight: f32,
    /// Straight RGBA tint multiplied into the composite.
    pub tint: [f32; 4],
    /// Multiplier for animated highlight speed.
    pub animation_speed: f32,
    /// Apparent pane thickness, which drives lens curvature falloff.
    pub thickness: f32,
    /// Index of refraction (glass is ~1.5, heavy flint up to ~1.8).
    pub ior: f32,
}

impl Default for GlassMaterial {
    fn default() -> Self {
        Preset::LiquidGlass.material()
    }
}

impl Preset {
    pub fn material(self) -> GlassMaterial {
        // Every field is independent; presets are only starting points.
        let base = GlassMaterial {
            preset: self,
            blur_radius: 18.0,
            refraction: 0.55,
            opacity: 0.22,
            saturation: 1.12,
            corner_radius: 20.0,
            shadow: 0.5,
            dispersion: 0.18,
            highlight: 0.55,
            tint: [1.0, 1.0, 1.0, 1.0],
            animation_speed: 1.0,
            thickness: 0.45,
            ior: 1.52,
        };
        match self {
            Preset::CrystalClear => GlassMaterial {
                blur_radius: 2.0,
                refraction: 0.25,
                opacity: 0.06,
                saturation: 1.0,
                dispersion: 0.05,
                highlight: 0.7,
                thickness: 0.2,
                ..base
            },
            Preset::LiquidGlass => base,
            Preset::FrostedGlass => GlassMaterial {
                blur_radius: 32.0,
                refraction: 0.18,
                opacity: 0.42,
                saturation: 0.95,
                dispersion: 0.04,
                highlight: 0.35,
                thickness: 0.6,
                ..base
            },
            Preset::DarkObsidian => GlassMaterial {
                blur_radius: 24.0,
                refraction: 0.4,
                opacity: 0.72,
                saturation: 0.8,
                tint: [0.10, 0.11, 0.14, 1.0],
                shadow: 0.85,
                dispersion: 0.10,
                highlight: 0.28,
                thickness: 0.75,
                ior: 1.62,
                ..base
            },
            Preset::Graphite => GlassMaterial {
                blur_radius: 20.0,
                refraction: 0.3,
                opacity: 0.58,
                saturation: 0.55,
                tint: [0.32, 0.33, 0.35, 1.0],
                highlight: 0.4,
                thickness: 0.7,
                ..base
            },
            Preset::Aurora => GlassMaterial {
                blur_radius: 26.0,
                refraction: 0.7,
                opacity: 0.24,
                saturation: 1.45,
                dispersion: 0.45,
                highlight: 0.7,
                tint: [0.72, 0.95, 1.0, 1.0],
                animation_speed: 1.6,
                thickness: 0.5,
                ..base
            },
            Preset::PearlWhite => GlassMaterial {
                blur_radius: 28.0,
                refraction: 0.22,
                opacity: 0.62,
                saturation: 0.9,
                tint: [0.98, 0.98, 1.0, 1.0],
                highlight: 0.45,
                shadow: 0.35,
                ..base
            },
            Preset::MidnightBlue => GlassMaterial {
                blur_radius: 22.0,
                refraction: 0.45,
                opacity: 0.66,
                saturation: 1.05,
                tint: [0.14, 0.22, 0.44, 1.0],
                dispersion: 0.22,
                highlight: 0.4,
                ..base
            },
            Preset::Titanium => GlassMaterial {
                blur_radius: 14.0,
                refraction: 0.35,
                opacity: 0.8,
                saturation: 0.4,
                tint: [0.62, 0.65, 0.70, 1.0],
                highlight: 0.5,
                shadow: 0.7,
                thickness: 0.85,
                ior: 1.7,
                ..base
            },
            Preset::TransparentMinimal => GlassMaterial {
                blur_radius: 0.0,
                refraction: 0.0,
                opacity: 0.02,
                saturation: 1.0,
                dispersion: 0.0,
                highlight: 0.2,
                shadow: 0.15,
                thickness: 0.1,
                ..base
            },
            Preset::CyberGlass => GlassMaterial {
                blur_radius: 12.0,
                refraction: 0.75,
                opacity: 0.3,
                saturation: 1.6,
                dispersion: 0.72,
                highlight: 0.85,
                tint: [0.55, 0.85, 1.0, 1.0],
                animation_speed: 1.9,
                thickness: 0.35,
                ..base
            },
            Preset::Custom => base,
        }
    }
}

impl GlassMaterial {
    /// Clamp every field into its documented range. Called before upload and after
    /// any settings change, so a bad slider value can never destabilise the shader.
    pub fn sanitized(mut self) -> Self {
        let clamp = |v: f32, (lo, hi): (f32, f32), fallback: f32| {
            if v.is_finite() {
                v.clamp(lo, hi)
            } else {
                fallback
            }
        };
        self.blur_radius = clamp(self.blur_radius, range::BLUR, 18.0);
        self.refraction = clamp(self.refraction, range::REFRACTION, 0.5);
        self.opacity = clamp(self.opacity, range::OPACITY, 0.3);
        self.saturation = clamp(self.saturation, range::SATURATION, 1.0);
        self.corner_radius = clamp(self.corner_radius, range::RADIUS, 20.0);
        self.shadow = clamp(self.shadow, range::SHADOW, 0.5);
        self.dispersion = clamp(self.dispersion, range::DISPERSION, 0.1);
        self.highlight = clamp(self.highlight, range::HIGHLIGHT, 0.5);
        self.animation_speed = clamp(self.animation_speed, range::ANIMATION, 1.0);
        self.thickness = clamp(self.thickness, range::THICKNESS, 0.5);
        self.ior = clamp(self.ior, range::IOR, 1.52);
        for c in &mut self.tint {
            *c = if c.is_finite() {
                c.clamp(0.0, 1.0)
            } else {
                1.0
            };
        }
        self
    }

    /// Whether this material needs a captured backdrop at all. The transparent
    /// minimal preset deliberately skips capture to save GPU time.
    pub fn needs_backdrop(&self) -> bool {
        self.opacity < 0.99 && (self.blur_radius > 0.5 || self.refraction > 0.01)
    }

    /// Effective opacity after accounting for Windows' transparency preference.
    pub fn effective_opacity(&self, transparency_enabled: bool, high_contrast: bool) -> f32 {
        if high_contrast {
            1.0
        } else if transparency_enabled {
            self.opacity
        } else {
            self.opacity.max(0.92)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_twelve_presets_have_unique_ids_and_names() {
        let mut ids: Vec<_> = Preset::ALL.iter().map(|p| p.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 12);
        for p in Preset::ALL {
            assert_eq!(Preset::from_id(p.id()), Some(p));
            assert!(!p.display_name().is_empty());
        }
        assert_eq!(Preset::from_id("nope"), None);
    }

    #[test]
    fn presets_are_all_valid_after_sanitizing() {
        for p in Preset::ALL {
            let m = p.material();
            let s = m.clone().sanitized();
            assert_eq!(s, m, "preset {} was out of range", p.id());
            assert!(s.ior >= 1.0 && s.ior <= 1.9);
        }
    }

    #[test]
    fn sanitize_clamps_hostile_values() {
        let mut m = Preset::Custom.material();
        m.blur_radius = 9999.0;
        m.refraction = f32::NAN;
        m.tint = [5.0, -1.0, f32::INFINITY, 0.5];
        let s = m.sanitized();
        assert_eq!(s.blur_radius, 48.0);
        assert_eq!(s.refraction, 0.5);
        assert_eq!(s.tint, [1.0, 0.0, 1.0, 0.5]);
    }

    #[test]
    fn transparent_minimal_skips_backdrop_capture() {
        assert!(!Preset::TransparentMinimal.material().needs_backdrop());
        assert!(Preset::LiquidGlass.material().needs_backdrop());
    }

    #[test]
    fn opacity_respects_accessibility_preferences() {
        let m = Preset::LiquidGlass.material();
        assert_eq!(m.effective_opacity(false, false), 0.92);
        assert_eq!(m.effective_opacity(true, false), m.opacity);
        assert_eq!(m.effective_opacity(true, true), 1.0);
    }
}
