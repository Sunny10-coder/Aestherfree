//! # AETHER Glass
//!
//! The optical model and shader sources shared by every AETHER surface. This crate
//! is deliberately free of D3D types: it produces a GPU-ready `GlassUniforms`
//! constant buffer, and `aether-platform` uploads it. That separation is what lets
//! the optical maths be unit tested on any host.

pub mod hlsl;
pub mod material;
pub mod optics;

pub use hlsl::{GLASS_HLSL, SHADOW_HLSL};
pub use material::{GlassMaterial, Preset};
pub use optics::{
    accent_from_wallpaper, adaptive_luminance, chromatic_spread, edge_light, f0_from_ior,
    foreground_for, fresnel, GlassMode, GlassUniforms,
};

/// Material rendered when configuration is missing or references an unknown preset.
pub fn material_for_id(id: &str) -> GlassMaterial {
    Preset::from_id(id)
        .unwrap_or(Preset::LiquidGlass)
        .material()
}
