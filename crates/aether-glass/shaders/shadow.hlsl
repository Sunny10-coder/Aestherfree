// AETHER Glass — layered shadow pass.
//
// Draws a soft contact shadow plus a wider ambient shadow underneath a glass
// surface. Both are derived from the same rounded-rect SDF used by the composite
// pass so the shadow follows the surface's animated corner radii exactly.

cbuffer ShadowConstants : register(b0)
{
    float2 g_sizePx;      // surface size in physical px
    float  g_radius;      // corner radius, physical px
    float  g_contactAlpha;
    float  g_contactSpread;
    float  g_ambientAlpha;
    float  g_ambientBlur;
    float  g_pad0;
    float4 g_shadowTint;  // usually black
};

struct VSOut
{
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

VSOut VS_Fullscreen(uint id : SV_VertexID)
{
    VSOut o;
    float2 uv = float2((id << 1) & 2, id & 2);
    o.uv = uv;
    o.pos = float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return o;
}

float roundedRectSDF(float2 p, float2 halfSize, float radius)
{
    float2 q = abs(p) - halfSize + radius;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
}

float4 PS_Shadow(VSOut i) : SV_TARGET
{
    float2 p = (i.uv - 0.5f) * g_sizePx;
    float2 halfSize = g_sizePx * 0.5f;

    // Contact shadow: tight, high frequency, sits directly under the surface.
    float contactD = roundedRectSDF(p, halfSize - g_contactSpread, max(g_radius - g_contactSpread, 0.0f));
    float contact = saturate(1.0f - contactD / max(g_contactSpread * 2.0f, 0.5f));
    contact = pow(contact, 2.2f);

    // Ambient shadow: wide, low frequency, gives the pane its sense of depth.
    float ambientD = roundedRectSDF(p, halfSize - g_ambientBlur * 0.5f, max(g_radius - g_ambientBlur * 0.5f, 0.0f));
    float ambient = saturate(1.0f - ambientD / max(g_ambientBlur, 1.0f));
    ambient = pow(ambient, 1.7f);

    float a = saturate(contact * g_contactAlpha + ambient * g_ambientAlpha);
    return float4(g_shadowTint.rgb, a);
}
