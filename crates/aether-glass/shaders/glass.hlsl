// AETHER Glass — five-pass composite and refraction pipeline.
//
// Passes (all fullscreen triangles on the D3D11 immediate context):
//   1. PS_Downsample  captured desktop -> quarter-tone prefilter
//   2. PS_Blur        separable gaussian, horizontal  (g_passDir = 1,0)
//   3. PS_Blur        separable gaussian, vertical    (g_passDir = 0,1)
//   4. PS_Displacement rounded-rect SDF lens with per-channel chromatic dispersion
//   5. PS_Composite   adaptive tint, Fresnel rim, reflection sweep, reveal, output
//
// The backdrop is a captured desktop region: never read back to the CPU, never
// written to disk and never uploaded anywhere. UVs are remapped from the panel into
// the captured desktop with g_uvOffset/g_uvScale, so the glass refracts the pixels
// that are actually behind it even though the panel is a fraction of the screen.

cbuffer GlassConstants : register(b0)
{
    float4 g_tint;              // straight RGBA tint
    float4 g_highlight;         // rgb = specular colour, a = strength
    float2 g_invBackdropSize;   // 1 / panel dimensions in pixels
    float  g_radius;            // corner radius, physical px
    float  g_refraction;        // lens displacement strength 0..1
    float  g_thickness;         // apparent pane thickness
    float  g_dispersion;        // chromatic dispersion 0..1
    float  g_saturation;        // backdrop saturation multiplier
    float  g_time;              // seconds, drives the animated highlight sweep
    float  g_luminance;         // median backdrop luminance 0..1
    float  g_opacity;           // surface opacity 0..1
    float  g_blurRadius;        // gaussian sigma in px
    float4 g_corners;           // tl, tr, br, bl radii
    float4 g_shadow;            // x contact alpha, y spread, z ambient, w ambient blur
    float2 g_passDir;           // (1,0) horizontal blur, (0,1) vertical blur
    float2 g_uvOffset;          // panel top-left inside the captured desktop
    float2 g_uvScale;           // panel size as a fraction of the desktop
    float  g_reveal;            // spring-driven appear progress 0..1
    float  g_adaptive;          // adaptive-transparency amount 0..1
    float  g_dpiScale;          // window DPI scale
    float  g_mode;              // 0 refraction, 1 acrylic, 2 opaque
    float  g_rimWidth;          // lit rim width in physical px
    float  g_reflection;        // reflected band strength 0..1
    float  g_blurPairs;         // symmetric tap pairs in g_blurWeights
    float  g_blurSigma;         // sigma the weights were built for
    float  g_blurQuality;       // 0 low, 1 balanced, 2 high
    float  g_blurPad;           // keeps the weight vectors 16-byte aligned
    float4 g_blurWeights;       // w0 (centre), w1..w3 (pairs)
    float4 g_blurWeightsHi;     // w4..w7
};

Texture2D    BackdropTex  : register(t0);
Texture2D    SurfaceTex   : register(t1);  // reserved for composited content
SamplerState LinearClamp  : register(s0);

static const float PI = 3.14159265f;

// Signed distance to a rounded rectangle centred on the origin.
float roundedRectSDF(float2 p, float2 halfSize, float radius)
{
    float2 q = abs(p) - halfSize + radius;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
}

// Gradient of the SDF is the outward surface normal in tangent space.
float2 sdfNormal(float2 p, float2 halfSize, float radius)
{
    const float e = 0.75f;
    float dx = roundedRectSDF(p + float2(e, 0), halfSize, radius)
             - roundedRectSDF(p - float2(e, 0), halfSize, radius);
    float dy = roundedRectSDF(p + float2(0, e), halfSize, radius)
             - roundedRectSDF(p - float2(0, e), halfSize, radius);
    float2 n = float2(dx, dy);
    float len = length(n);
    return len > 1e-5f ? n / len : float2(0, 0);
}

struct VSOut
{
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

// Fullscreen triangle: no vertex buffer, three verts generated from SV_VertexID.
VSOut VS_Fullscreen(uint id : SV_VertexID)
{
    VSOut o;
    float2 uv = float2((id << 1) & 2, id & 2);
    o.uv = uv;
    o.pos = float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return o;
}

// Panel-local UV -> desktop UV, clamped so a panel at the screen edge never wraps.
float2 desktopUV(float2 uv)
{
    return saturate(g_uvOffset + uv * g_uvScale);
}

float4 PS_Downsample(VSOut i) : SV_TARGET
{
    // 4-tap prefilter. The backdrop is screen sized, so its texel size is the panel
    // texel scaled by how much of the screen the panel covers.
    float2 texel = g_invBackdropSize * g_uvScale * 0.5f;
    float2 uv = desktopUV(i.uv);
    float3 c = BackdropTex.SampleLevel(LinearClamp, saturate(uv + float2(-texel.x, -texel.y)), 0).rgb;
    c += BackdropTex.SampleLevel(LinearClamp, saturate(uv + float2( texel.x, -texel.y)), 0).rgb;
    c += BackdropTex.SampleLevel(LinearClamp, saturate(uv + float2(-texel.x,  texel.y)), 0).rgb;
    c += BackdropTex.SampleLevel(LinearClamp, saturate(uv + float2( texel.x,  texel.y)), 0).rgb;
    return float4(c * 0.25f, 1.0f);
}

// Separable gaussian. g_passDir selects the axis; callers run both directions.
//
// The weights are a normalised kernel computed on the CPU (aether_glass::optics), so
// there is no exp() per tap and no per-pixel division by the weight sum: the kernel
// totals exactly 1. g_blurPairs decides how many symmetric taps are spent, which is
// what the quality tiers change.
float4 PS_Blur(VSOut i) : SV_TARGET
{
    float2 texel = g_invBackdropSize * g_passDir;
    float w[8] = {
        g_blurWeights.x, g_blurWeights.y, g_blurWeights.z, g_blurWeights.w,
        g_blurWeightsHi.x, g_blurWeightsHi.y, g_blurWeightsHi.z, g_blurWeightsHi.w
    };
    // Defensive: a zero sigma or no pairs means "no blur", not "sample garbage".
    if (g_blurSigma <= 0.0f || g_blurPairs < 1.0f)
        return float4(BackdropTex.SampleLevel(LinearClamp, i.uv, 0).rgb, 1.0f);
    // The tier caps the taps so a stale buffer cannot make an integrated GPU do the
    // work of a discrete one.
    int tier = clamp((int)g_blurQuality, 0, 2);
    int pairs = min(clamp((int)g_blurPairs, 0, 7), tier == 0 ? 3 : (tier == 1 ? 5 : 7));
    float3 acc = BackdropTex.SampleLevel(LinearClamp, i.uv, 0).rgb * w[0];
    [unroll]
    for (int k = 1; k <= 7; ++k)
    {
        if (k > pairs)
            break;
        float2 delta = texel * k;
        acc += BackdropTex.SampleLevel(LinearClamp, saturate(i.uv + delta), 0).rgb * w[k];
        acc += BackdropTex.SampleLevel(LinearClamp, saturate(i.uv - delta), 0).rgb * w[k];
    }
    return float4(acc, 1.0f);
}

// Per-pixel refraction UV offset. Blue bends slightly further than red, which is
// what produces the thin colour fringe along curved edges.
float2 refractionOffset(float2 uv, float2 sizePx, float channelScale)
{
    float2 p = (uv - 0.5f) * sizePx;
    float2 halfSize = sizePx * 0.5f;
    float2 n = sdfNormal(p, halfSize, g_radius);
    float d = roundedRectSDF(p, halfSize, g_radius);
    // Falloff from centre (0) to rim (1).
    float rim = saturate(1.0f - abs(d) / max(g_radius, 1.0f));
    rim = pow(rim, 1.6f);
    float lens = (g_thickness * 2.0f) * g_refraction;
    float amount = lens * rim * 26.0f * channelScale;
    return n * amount * g_invBackdropSize;
}

float4 PS_Displacement(VSOut i) : SV_TARGET
{
    float2 sizePx = 1.0f / g_invBackdropSize;
    float d = g_dispersion * 0.22f;
    float2 uvR = i.uv + refractionOffset(i.uv, sizePx, 1.0f - d);
    float2 uvG = i.uv + refractionOffset(i.uv, sizePx, 1.0f);
    float2 uvB = i.uv + refractionOffset(i.uv, sizePx, 1.0f + d);
    float3 c;
    c.r = BackdropTex.SampleLevel(LinearClamp, saturate(uvR), 0).r;
    c.g = BackdropTex.SampleLevel(LinearClamp, saturate(uvG), 0).g;
    c.b = BackdropTex.SampleLevel(LinearClamp, saturate(uvB), 0).b;
    return float4(c, 1.0f);
}

float3 applySaturation(float3 c, float s)
{
    float l = dot(c, float3(0.2126f, 0.7152f, 0.0722f));
    return lerp(float3(l, l, l), c, s);
}

float4 PS_Composite(VSOut i) : SV_TARGET
{
    float2 sizePx = 1.0f / g_invBackdropSize;
    float2 p = (i.uv - 0.5f) * sizePx;
    float2 halfSize = sizePx * 0.5f;
    float sd = roundedRectSDF(p, halfSize, g_radius);

    // Antialiased rounded-rect coverage (1 px feather).
    float coverage = saturate(0.5f - sd);
    if (coverage <= 0.0001f)
        discard;

    float3 backdrop = BackdropTex.SampleLevel(LinearClamp, i.uv, 0).rgb;
    if (g_mode > 1.5f)
    {
        // Opaque fallback: no captured content at all.
        backdrop = g_tint.rgb;
    }
    else if (g_mode > 0.5f)
    {
        // Acrylic fallback: a neutral DWM-like base, tinted.
        backdrop = lerp(float3(0.13f, 0.14f, 0.17f), g_tint.rgb, 0.35f);
    }
    backdrop = applySaturation(backdrop, g_saturation);

    // Adaptive tint: lift the glass toward the tint colour, and compensate for very
    // bright or very dark backdrops so text stays legible.
    float3 tinted = lerp(backdrop, g_tint.rgb, g_tint.a);
    float bgLum = dot(backdrop, float3(0.2126f, 0.7152f, 0.0722f));
    float contrastLift = (bgLum - 0.5f) * -0.12f;
    tinted = saturate(tinted + contrastLift);

    // Fresnel rim: view is straight on at the centre, grazing at the edge.
    float edge = saturate(1.0f - abs(sd) / max(g_radius, 1.0f));
    float cosTheta = saturate(1.0f - edge * 0.9f);
    float fresnelF0 = 0.04f;
    float fresnelTerm = fresnelF0 + (1.0f - fresnelF0) * pow(1.0f - cosTheta, 5.0f);

    // Animated specular sweep across the pane.
    float sweep = frac(g_time * 0.08f);
    float2 dir = normalize(float2(0.6f, 0.8f));
    float grad = saturate(dot(i.uv - 0.5f, dir) + 0.5f);
    float specular = pow(saturate(1.0f - abs(grad - sweep)), 24.0f);
    float rimLight = fresnelTerm * g_highlight.a;

    float3 color = tinted + g_highlight.rgb * (rimLight * 0.55f + specular * 0.18f);

    // Reflection: a soft band along the top edge and a cool wash in the upper half,
    // which is what makes a glass pane read as a physical surface rather than a blur.
    float topBand = saturate(1.0f - i.uv.y * 5.0f);
    float upperWash = saturate(1.0f - i.uv.y) * 0.05f;
    color += g_highlight.rgb * (topBand * g_reflection * 0.10f + upperWash);

    // Edge-based light bending: a thin bright line just inside the border.
    // NB: smoothstep(e0 > e1) is undefined in HLSL, so the falloff is spelled out.
    float border = smoothstep(0.0f, g_rimWidth, abs(sd))
                 * (1.0f - smoothstep(0.0f, g_rimWidth * 2.0f, abs(sd)));
    color += g_highlight.rgb * border * g_highlight.a * 0.25f;

    // Contact shadow: darken the innermost pixels slightly where the surface meets
    // the wallpaper. The compositor draws the drop shadow outside the surface.
    float contact = saturate(1.0f - abs(sd) / (g_shadow.y * 2.0f));
    color *= 1.0f - contact * g_shadow.x * 0.35f;

    // Adaptive transparency: mid-grey backdrops are the hard case for contrast, so
    // the pane becomes more opaque there instead of failing WCAG AA.
    float midGrey = saturate((abs(g_luminance - 0.5f) * 2.0f - 0.35f) * -1.0f + 1.0f);
    float adaptiveOpacity = lerp(g_opacity, min(1.0f, g_opacity + 0.28f), midGrey * g_adaptive);

    float alpha = saturate(adaptiveOpacity + fresnelTerm * 0.06f) * coverage * g_reveal;
    // Reveal also darkens the first frames slightly so the panel fades rather than pops.
    color *= lerp(0.86f, 1.0f, g_reveal);
    // Premultiplied output: the composite blend is (ONE, INV_SRC_ALPHA).
    return float4(saturate(color) * alpha, alpha);
}
