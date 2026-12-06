// AETHER Glass — composite and refraction pass.
//
// Pipeline (all fullscreen passes on the D3D11 immediate context):
//   1. PS_Downsample  backdrop texture -> half resolution
//   2. PS_Blur        separable gaussian (two passes, H then V)
//   3. PS_Displacement computes per-pixel UV offset from the rounded-rect SDF
//                     with per-channel chromatic dispersion
//   4. PS_Composite   samples the refracted blurred backdrop, applies tint,
//                     saturation, Fresnel rim and contact shadow
//
// The backdrop is a captured desktop region. It is never read back to the CPU and
// never leaves the GPU.

cbuffer GlassConstants : register(b0)
{
    float4 g_tint;              // straight RGBA tint
    float4 g_highlight;         // rgb = specular colour, a = strength
    float2 g_invBackdropSize;   // 1 / backdrop dimensions
    float  g_radius;            // corner radius, physical px
    float  g_refraction;        // lens displacement strength 0..1
    float  g_thickness;         // apparent pane thickness
    float  g_dispersion;        // chromatic dispersion 0..1
    float  g_saturation;        // backdrop saturation multiplier
    float  g_time;              // seconds, drives animated highlight sweep
    float  g_luminance;         // median backdrop luminance 0..1
    float  g_opacity;           // surface opacity 0..1
    float  g_blurRadius;        // gaussian sigma in px
    float4 g_corners;           // tl, tr, br, bl radii
    float4 g_shadow;            // x contact alpha, y spread, z ambient, w ambient blur
    float  g_pad;
};

Texture2D    BackdropTex  : register(t0);
Texture2D    SurfaceTex   : register(t1);  // optional content (icons/text) already drawn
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

float4 PS_Downsample(VSOut i) : SV_TARGET
{
    // 4-tap box filter, deliberately cheap: the gaussian does the heavy lifting.
    float2 t = g_invBackdropSize;
    float3 c = BackdropTex.SampleLevel(LinearClamp, i.uv + float2(-t.x, -t.y) * 0.5f, 0).rgb;
    c += BackdropTex.SampleLevel(LinearClamp, i.uv + float2( t.x, -t.y) * 0.5f, 0).rgb;
    c += BackdropTex.SampleLevel(LinearClamp, i.uv + float2(-t.x,  t.y) * 0.5f, 0).rgb;
    c += BackdropTex.SampleLevel(LinearClamp, i.uv + float2( t.x,  t.y) * 0.5f, 0).rgb;
    return float4(c * 0.25f, 1.0f);
}

// Separable gaussian. `dir` is (1,0) or (0,1); callers run it twice.
float4 PS_Blur(VSOut i, float2 dir : DIRECTION) : SV_TARGET
{
    float sigma = max(g_blurRadius, 0.001f) * 0.25f;
    float2 texel = g_invBackdropSize * dir;
    float3 acc = 0;
    float wsum = 0;
    [unroll]
    for (int k = -8; k <= 8; ++k)
    {
        float w = exp(-(k * k) / (2.0f * sigma * sigma));
        acc += BackdropTex.SampleLevel(LinearClamp, i.uv + texel * k, 0).rgb * w;
        wsum += w;
    }
    return float4(acc / max(wsum, 1e-5f), 1.0f);
}

// Per-pixel refraction UV offset. Blue is bent slightly further than red, which is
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
    c.r = BackdropTex.SampleLevel(LinearClamp, uvR, 0).r;
    c.g = BackdropTex.SampleLevel(LinearClamp, uvG, 0).g;
    c.b = BackdropTex.SampleLevel(LinearClamp, uvB, 0).b;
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

    // Animated specular sweep across the top-left corner of the pane.
    float sweep = frac(g_time * 0.08f);
    float2 dir = normalize(float2(0.6f, 0.8f));
    float grad = saturate(dot(i.uv - 0.5f, dir) + 0.5f);
    float specular = pow(saturate(1.0f - abs(grad - sweep)), 24.0f);
    float rimLight = fresnelTerm * g_highlight.a;

    float3 color = tinted + g_highlight.rgb * (rimLight * 0.55f + specular * 0.18f);

    // Edge-based light bending: a thin bright line just inside the border.
    float border = smoothstep(g_radius * 0.0f, 1.5f, abs(sd)) * smoothstep(3.0f, 0.0f, abs(sd));
    color += g_highlight.rgb * border * g_highlight.a * 0.25f;

    // Contact shadow is drawn by the compositor outside the surface; we only darken
    // the innermost pixels slightly where the surface meets the wallpaper.
    float contact = saturate(1.0f - abs(sd) / (g_shadow.y * 2.0f));
    color *= 1.0f - contact * g_shadow.x * 0.35f;

    float alpha = saturate(g_opacity + fresnelTerm * 0.06f) * coverage;
    return float4(saturate(color), alpha);
}
