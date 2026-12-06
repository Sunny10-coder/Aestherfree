//! Shared design tokens.
//!
//! Every surface (launcher, dock, notch, file manager, task manager, settings,
//! widgets) reads from this single table, which is what stops the suite from
//! drifting into a dozen slightly different corner radii.

/// Linear RGBA in 0..=1. Kept linear so the renderer can hand it to Direct2D and
/// HLSL without a per-call conversion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb8(r: u8, g: u8, b: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: 1.0,
        }
    }

    pub const fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    /// Rec. 709 relative luminance, used for background-aware contrast.
    pub fn luminance(&self) -> f32 {
        0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b
    }

    pub fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Dark,
    Light,
    HighContrast,
}

/// Spacing scale, in DIPs.
pub const SPACE: [f32; 7] = [2.0, 4.0, 8.0, 12.0, 16.0, 24.0, 32.0];

/// Corner radius scale, in DIPs. `RADIUS_WINDOW` is used by floating glass windows,
/// `RADIUS_PILL` by the notch's compact state.
pub const RADIUS_XS: f32 = 4.0;
pub const RADIUS_SM: f32 = 8.0;
pub const RADIUS_MD: f32 = 12.0;
pub const RADIUS_LG: f32 = 16.0;
pub const RADIUS_XL: f32 = 20.0;
pub const RADIUS_WINDOW: f32 = 28.0;
pub const RADIUS_PILL: f32 = 999.0;

/// Type scale in DIPs. Segoe UI Variable is the Windows 11 text face; the fallback
/// chain is resolved by DirectWrite, not guessed here.
pub const FONT_FAMILY: &str = "Segoe UI Variable";
pub const FONT_FAMILY_FALLBACK: &str = "Segoe UI";
pub const FONT_MONO: &str = "Cascadia Mono";
pub const TYPE_CAPTION: f32 = 11.0;
pub const TYPE_BODY_SMALL: f32 = 12.0;
pub const TYPE_BODY: f32 = 14.0;
pub const TYPE_SUBTITLE: f32 = 18.0;
pub const TYPE_TITLE: f32 = 24.0;
pub const TYPE_DISPLAY: f32 = 34.0;

/// Heights for interactive chrome, in DIPs.
pub const DOCK_ICON: f32 = 44.0;
pub const DOCK_ICON_MAGNIFIED: f32 = 62.0;
pub const DOCK_HEIGHT: f32 = 60.0;
pub const NOTCH_IDLE_HEIGHT: f32 = 18.0;
pub const NOTCH_COMPACT_HEIGHT: f32 = 30.0;
pub const NOTCH_EXPANDED_HEIGHT: f32 = 420.0;
pub const LAUNCHER_WIDTH: f32 = 760.0;
pub const LAUNCHER_ROW_HEIGHT: f32 = 52.0;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub theme: Theme,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_disabled: Color,
    pub surface: Color,
    pub surface_elevated: Color,
    pub stroke_subtle: Color,
    pub stroke_strong: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub danger: Color,
    pub warning: Color,
    pub success: Color,
    pub shadow: Color,
}

impl Palette {
    pub const fn for_theme(theme: Theme) -> Palette {
        match theme {
            Theme::Dark => Palette {
                theme,
                text_primary: Color::rgba(0.96, 0.97, 1.0, 0.95),
                text_secondary: Color::rgba(0.72, 0.75, 0.82, 0.85),
                text_disabled: Color::rgba(0.55, 0.57, 0.62, 0.5),
                surface: Color::rgba(0.07, 0.08, 0.11, 0.55),
                surface_elevated: Color::rgba(0.12, 0.13, 0.17, 0.78),
                stroke_subtle: Color::rgba(1.0, 1.0, 1.0, 0.10),
                stroke_strong: Color::rgba(1.0, 1.0, 1.0, 0.22),
                accent: Color::rgb8(120, 168, 255),
                accent_hover: Color::rgb8(150, 188, 255),
                danger: Color::rgb8(255, 106, 106),
                warning: Color::rgb8(255, 191, 92),
                success: Color::rgb8(96, 214, 148),
                shadow: Color::rgba(0.0, 0.0, 0.0, 0.45),
            },
            Theme::Light => Palette {
                theme,
                text_primary: Color::rgba(0.09, 0.10, 0.13, 0.95),
                text_secondary: Color::rgba(0.28, 0.30, 0.36, 0.8),
                text_disabled: Color::rgba(0.45, 0.47, 0.52, 0.45),
                surface: Color::rgba(1.0, 1.0, 1.0, 0.55),
                surface_elevated: Color::rgba(1.0, 1.0, 1.0, 0.85),
                stroke_subtle: Color::rgba(0.0, 0.0, 0.0, 0.08),
                stroke_strong: Color::rgba(0.0, 0.0, 0.0, 0.18),
                accent: Color::rgb8(38, 108, 224),
                accent_hover: Color::rgb8(20, 84, 200),
                danger: Color::rgb8(200, 38, 38),
                warning: Color::rgb8(168, 106, 0),
                success: Color::rgb8(20, 130, 76),
                shadow: Color::rgba(0.0, 0.0, 0.0, 0.20),
            },
            Theme::HighContrast => Palette {
                theme,
                text_primary: Color::rgb8(255, 255, 255),
                text_secondary: Color::rgb8(255, 255, 255),
                text_disabled: Color::rgb8(180, 180, 180),
                surface: Color::rgb8(0, 0, 0),
                surface_elevated: Color::rgb8(8, 8, 8),
                stroke_subtle: Color::rgb8(255, 255, 255),
                stroke_strong: Color::rgb8(255, 255, 0),
                accent: Color::rgb8(0, 255, 255),
                accent_hover: Color::rgb8(255, 255, 0),
                danger: Color::rgb8(255, 0, 0),
                warning: Color::rgb8(255, 255, 0),
                success: Color::rgb8(0, 255, 0),
                shadow: Color::rgba(0.0, 0.0, 0.0, 1.0),
            },
        }
    }

    /// High contrast and reduced transparency both force an opaque surface; the
    /// renderer checks this before touching the glass pipeline.
    pub fn prefers_opaque(&self) -> bool {
        matches!(self.theme, Theme::HighContrast)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luminance_orders_black_below_white() {
        assert!(Color::rgb8(0, 0, 0).luminance() < Color::rgb8(255, 255, 255).luminance());
        let mid = Color::rgb8(128, 128, 128).luminance();
        assert!((0.45..0.55).contains(&mid), "mid grey luminance {mid}");
    }

    #[test]
    fn high_contrast_palette_is_always_opaque() {
        assert!(Palette::for_theme(Theme::HighContrast).prefers_opaque());
        assert!(!Palette::for_theme(Theme::Dark).prefers_opaque());
    }

    #[test]
    fn design_tokens_are_ordered() {
        const { assert!(RADIUS_XS < RADIUS_SM) };
        const { assert!(RADIUS_SM < RADIUS_MD && RADIUS_MD < RADIUS_LG && RADIUS_LG < RADIUS_XL) };
        const {
            assert!(TYPE_CAPTION < TYPE_BODY && TYPE_BODY < TYPE_TITLE && TYPE_TITLE < TYPE_DISPLAY)
        };
        const { assert!(NOTCH_IDLE_HEIGHT < NOTCH_COMPACT_HEIGHT) };
        const { assert!(NOTCH_COMPACT_HEIGHT < NOTCH_EXPANDED_HEIGHT) };
        assert!(SPACE.windows(2).all(|w| w[0] < w[1]));
    }
}
