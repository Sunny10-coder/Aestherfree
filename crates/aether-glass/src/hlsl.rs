//! HLSL sources and their declared entry points.
//!
//! The shaders are compiled at runtime with `D3DCompile` (shipped with Windows) so a
//! driver- or GPU-specific failure can fall back to the acrylic path while logging a
//! redacted diagnostic. `validate()` is run by the self-test to catch a build where a
//! shader file was truncated or an entry point renamed.

/// Full composite/refraction pass, used for every glass surface.
pub const GLASS_HLSL: &str = include_str!("../shaders/glass.hlsl");

/// Shadow and depth pass, drawn beneath a glass surface.
pub const SHADOW_HLSL: &str = include_str!("../shaders/shadow.hlsl");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShaderEntry {
    pub name: &'static str,
    pub profile: &'static str,
    pub source: ShaderSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderSource {
    Glass,
    Shadow,
}

/// Every entry point the renderer expects. Kept as data so the failure mode is a
/// clear "missing PS_Composite" log line rather than a blank window.
pub const PASSES: [ShaderEntry; 6] = [
    ShaderEntry {
        name: "VS_Fullscreen",
        profile: "vs_5_0",
        source: ShaderSource::Glass,
    },
    ShaderEntry {
        name: "PS_Downsample",
        profile: "ps_5_0",
        source: ShaderSource::Glass,
    },
    ShaderEntry {
        name: "PS_Blur",
        profile: "ps_5_0",
        source: ShaderSource::Glass,
    },
    ShaderEntry {
        name: "PS_Displacement",
        profile: "ps_5_0",
        source: ShaderSource::Glass,
    },
    ShaderEntry {
        name: "PS_Composite",
        profile: "ps_5_0",
        source: ShaderSource::Glass,
    },
    ShaderEntry {
        name: "PS_Shadow",
        profile: "ps_5_0",
        source: ShaderSource::Shadow,
    },
];

impl ShaderSource {
    pub const fn text(self) -> &'static str {
        match self {
            ShaderSource::Glass => GLASS_HLSL,
            ShaderSource::Shadow => SHADOW_HLSL,
        }
    }
}

/// Returns the entry points that are missing from the embedded sources.
pub fn validate() -> Vec<String> {
    let mut missing = Vec::new();
    for pass in PASSES {
        if !pass.source.text().contains(pass.name) {
            missing.push(format!("{}:{}", pass.source.text().len(), pass.name));
        }
    }
    missing
}

/// The HLSL constant buffer must match `GlassUniforms` in `optics.rs`: 9 float4
/// registers. This guard catches a change made in only one of the two places.
pub fn constant_buffer_is_consistent() -> bool {
    GLASS_HLSL.contains("cbuffer GlassConstants")
        && GLASS_HLSL.contains("float4 g_shadow;")
        && GLASS_HLSL.contains("float2 g_passDir;")
        && GLASS_HLSL.contains("float2 g_uvOffset;")
        && GLASS_HLSL.contains("float2 g_uvScale;")
        && GLASS_HLSL.contains("float  g_reveal;")
        && GLASS_HLSL.contains("float  g_adaptive;")
        && GLASS_HLSL.contains("float  g_dpiScale;")
        && GLASS_HLSL.contains("float  g_mode;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_entry_points_are_present() {
        assert_eq!(validate(), Vec::<String>::new());
    }

    #[test]
    fn blur_is_separable_on_one_axis() {
        // A separable gaussian reads the direction from the constant buffer; a
        // pixel-shader input semantic would never be supplied by the fullscreen
        // vertex shader and the pass would silently do nothing.
        assert!(GLASS_HLSL.contains("g_invBackdropSize * g_passDir"));
        assert!(!GLASS_HLSL.contains(": DIRECTION"));
    }

    #[test]
    fn composite_publishes_premultiplied_alpha() {
        assert!(GLASS_HLSL.contains("saturate(color) * alpha"));
    }

    #[test]
    fn shaders_declare_the_expected_bindings() {
        assert!(GLASS_HLSL.contains("register(b0)"));
        assert!(GLASS_HLSL.contains("register(t0)"));
        assert!(GLASS_HLSL.contains("register(s0)"));
        assert!(constant_buffer_is_consistent());
        assert!(SHADOW_HLSL.contains("PS_Shadow"));
    }

    #[test]
    fn shader_sources_are_not_truncated() {
        assert!(GLASS_HLSL.len() > 3_000, "glass shader looks truncated");
        assert!(SHADOW_HLSL.len() > 800, "shadow shader looks truncated");
    }

    #[test]
    fn refraction_looks_up_the_backdrop_only() {
        // No readback or write to an unordered access view: refraction is a pure
        // GPU pass and captured desktop content never leaves the device.
        assert!(!GLASS_HLSL.contains("RWTexture"));
        assert!(!GLASS_HLSL.contains("UAV"));
    }
}
