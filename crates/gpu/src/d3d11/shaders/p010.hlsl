// P010 to and from 8-bit R'G'B' with SDR, PQ or HLG on the P010 side
// (ADR-0105). The arithmetic follows the CPU reference step by step
// (crates/compositor/src/hdr, `HdrConversion`), in f32:
//
// decode_main         P010 (R16_UINT luma, R16G16_UINT chroma views) to a
//                     BGRA8 or RGBA8 UNORM target, SDR BT.709.
// encode_luma_main    BGRA8 or RGBA8 UNORM to the P010 luma plane
//                     (R16_UINT render-target view).
// encode_chroma_main  the same to the chroma plane (R16G16_UINT view),
//                     from the average R'G'B' of each 2x2 block.
//
// Samples hold the 10-bit code in their high bits (code << 6). Codes are
// quantized as floor(offset + scale * v + 0.5), clamped to 0..1023; 8-bit
// output as floor(v * 255 + 0.5), written as q / 255 so the UNORM target
// stores q exactly.

cbuffer HdrConstants : register(b0)
{
    float4 g_range;    // luma offset, luma scale, chroma offset, chroma scale
    float4 g_matrix;   // kr, kb, kg, largest code
    int4 g_mode;       // passthrough, P010 curve, 8-bit curve, tone mapping on
    float4 g_tone;     // knee, max_lum, PQ of the source peak, source peak nits
    float4 g_light;    // SDR white nits, HLG peak nits, HLG system gamma, unused
    float4 g_hlg_luma; // luminance weights of the HLG side's primaries
    float4 g_gamut0;   // rows of the linear-light primaries conversion
    float4 g_gamut1;
    float4 g_gamut2;
};

Texture2D<uint> g_p010_luma : register(t0);
Texture2D<uint2> g_p010_chroma : register(t1);
Texture2D<float4> g_rgb : register(t2);

// Curves, as `Curve` numbers them.
#define CURVE_BT1886 0
#define CURVE_SRGB 1
#define CURVE_PQ 2
#define CURVE_HLG 3

static const float PQ_M1 = 2610.0 / 16384.0;
static const float PQ_M2 = 2523.0 / 4096.0 * 128.0;
static const float PQ_C1 = 3424.0 / 4096.0;
static const float PQ_C2 = 2413.0 / 4096.0 * 32.0;
static const float PQ_C3 = 2392.0 / 4096.0 * 32.0;
static const float PQ_PEAK = 10000.0;

static const float HLG_A = 0.17883277;
static const float HLG_B = 0.28466892;
static const float HLG_C = 0.55991073;

float pq_eotf(float signal)
{
    float e = pow(saturate(signal), 1.0 / PQ_M2);
    float y = pow(max(e - PQ_C1, 0.0) / (PQ_C2 - PQ_C3 * e), 1.0 / PQ_M1);
    return y * PQ_PEAK;
}

float pq_inverse_eotf(float nits)
{
    float y = pow(saturate(nits / PQ_PEAK), PQ_M1);
    return pow((PQ_C1 + PQ_C2 * y) / (1.0 + PQ_C3 * y), PQ_M2);
}

float hlg_oetf(float scene)
{
    float e = saturate(scene);
    return e <= 1.0 / 12.0 ? sqrt(3.0 * e) : HLG_A * log(12.0 * e - HLG_B) + HLG_C;
}

float hlg_inverse_oetf(float signal)
{
    float e = saturate(signal);
    return e <= 0.5 ? e * e / 3.0 : (exp((e - HLG_C) / HLG_A) + HLG_B) / 12.0;
}

float3 hlg_ootf(float3 scene)
{
    float luminance = max(dot(g_hlg_luma.xyz, scene), 0.0);
    if (luminance <= 0.0)
    {
        return float3(0.0, 0.0, 0.0);
    }
    return g_light.y * pow(abs(luminance), g_light.z - 1.0) * scene;
}

float3 hlg_inverse_ootf(float3 nits)
{
    float luminance = max(dot(g_hlg_luma.xyz, nits), 0.0) / g_light.y;
    if (luminance <= 0.0)
    {
        return float3(0.0, 0.0, 0.0);
    }
    // Positive here; abs() tells the compiler so.
    return pow(abs(luminance), (1.0 - g_light.z) / g_light.z) / g_light.y * nits;
}

float srgb_eotf(float signal)
{
    float v = saturate(signal);
    return v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4);
}

float srgb_inverse_eotf(float light)
{
    float l = saturate(light);
    return l <= 0.0031308 ? 12.92 * l : 1.055 * pow(l, 1.0 / 2.4) - 0.055;
}

float bt1886_eotf(float signal)
{
    return pow(saturate(signal), 2.4);
}

float bt1886_inverse_eotf(float light)
{
    return pow(saturate(light), 1.0 / 2.4);
}

// Display light in nits of R'G'B' encoded with `curve`.
float3 display_light(float3 rgb, int curve)
{
    float3 nits;
    if (curve == CURVE_PQ)
    {
        nits = float3(pq_eotf(rgb.r), pq_eotf(rgb.g), pq_eotf(rgb.b));
    }
    else if (curve == CURVE_HLG)
    {
        nits = hlg_ootf(float3(hlg_inverse_oetf(rgb.r), hlg_inverse_oetf(rgb.g),
            hlg_inverse_oetf(rgb.b)));
    }
    else if (curve == CURVE_SRGB)
    {
        nits = float3(srgb_eotf(rgb.r), srgb_eotf(rgb.g), srgb_eotf(rgb.b)) * g_light.x;
    }
    else
    {
        nits = float3(bt1886_eotf(rgb.r), bt1886_eotf(rgb.g), bt1886_eotf(rgb.b)) * g_light.x;
    }
    return nits;
}

// BT.2390 EETF on the largest channel, every channel scaled alike.
float3 tone_map(float3 nits)
{
    float peak = max(nits.r, max(nits.g, nits.b));
    if (peak <= 0.0)
    {
        return float3(0.0, 0.0, 0.0);
    }
    float mapped;
    if (g_mode.w == 0)
    {
        mapped = clamp(peak, 0.0, g_tone.w);
    }
    else
    {
        float knee = g_tone.x;
        float max_lum = g_tone.y;
        float e = saturate(pq_inverse_eotf(peak) / g_tone.z);
        if (e >= knee)
        {
            float t = (e - knee) / (1.0 - knee);
            float t2 = t * t;
            float t3 = t2 * t;
            e = (2.0 * t3 - 3.0 * t2 + 1.0) * knee + (t3 - 2.0 * t2 + t) * (1.0 - knee)
                + (-2.0 * t3 + 3.0 * t2) * max_lum;
        }
        mapped = pq_eotf(e * g_tone.z);
    }
    return max(nits, 0.0) * (mapped / peak);
}

float3 convert_gamut(float3 v)
{
    return float3(dot(g_gamut0.xyz, v), dot(g_gamut1.xyz, v), dot(g_gamut2.xyz, v));
}

float3 ycbcr_to_rgb(float3 ycbcr)
{
    float kr = g_matrix.x;
    float kb = g_matrix.y;
    float r = ycbcr.x + 2.0 * (1.0 - kr) * ycbcr.z;
    float b = ycbcr.x + 2.0 * (1.0 - kb) * ycbcr.y;
    float g = (ycbcr.x - kr * r - kb * b) / g_matrix.z;
    return float3(r, g, b);
}

float3 rgb_to_ycbcr(float3 rgb)
{
    float kr = g_matrix.x;
    float kb = g_matrix.y;
    float y = kr * rgb.r + g_matrix.z * rgb.g + kb * rgb.b;
    return float3(y, (rgb.b - y) / (2.0 * (1.0 - kb)), (rgb.r - y) / (2.0 * (1.0 - kr)));
}

uint code(float offset, float scale, float value)
{
    return uint(clamp(floor(offset + scale * value + 0.5), 0.0, g_matrix.w));
}

float4 decode_main(float4 position : SV_Position) : SV_Target
{
    int2 pixel = int2(position.xy);
    float luma = float(g_p010_luma.Load(int3(pixel, 0)) >> 6);
    float2 chroma = float2(g_p010_chroma.Load(int3(pixel >> 1, 0)) >> 6);
    float3 ycbcr = float3((luma - g_range.x) / g_range.y, (chroma - g_range.z) / g_range.w);
    float3 rgb = saturate(ycbcr_to_rgb(ycbcr));
    if (g_mode.x == 0)
    {
        float3 nits = tone_map(display_light(rgb, g_mode.y));
        float3 converted = convert_gamut(nits) / g_light.x;
        rgb = float3(bt1886_inverse_eotf(converted.r), bt1886_inverse_eotf(converted.g),
            bt1886_inverse_eotf(converted.b));
    }
    float3 q = clamp(floor(rgb * 255.0 + 0.5), 0.0, 255.0);
    return float4(q / 255.0, 1.0);
}

// P010 side R'G'B' of the 8-bit pixel at `pixel`.
float3 encode_pixel(int2 pixel)
{
    // UNORM loads are q / 255; rounding recovers q, as the CPU reads it.
    float3 rgb = floor(g_rgb.Load(int3(pixel, 0)).rgb * 255.0 + 0.5) / 255.0;
    if (g_mode.x != 0)
    {
        return rgb;
    }
    float3 converted = max(convert_gamut(display_light(rgb, g_mode.z)), 0.0);
    float3 relative = converted / g_light.x;
    float3 encoded;
    int curve = g_mode.y;
    if (curve == CURVE_PQ)
    {
        encoded = float3(pq_inverse_eotf(converted.r), pq_inverse_eotf(converted.g),
            pq_inverse_eotf(converted.b));
    }
    else if (curve == CURVE_HLG)
    {
        float3 scene = hlg_inverse_ootf(converted);
        encoded = float3(hlg_oetf(scene.r), hlg_oetf(scene.g), hlg_oetf(scene.b));
    }
    else if (curve == CURVE_SRGB)
    {
        encoded = float3(srgb_inverse_eotf(relative.r), srgb_inverse_eotf(relative.g),
            srgb_inverse_eotf(relative.b));
    }
    else
    {
        encoded = float3(bt1886_inverse_eotf(relative.r), bt1886_inverse_eotf(relative.g),
            bt1886_inverse_eotf(relative.b));
    }
    return encoded;
}

uint encode_luma_main(float4 position : SV_Position) : SV_Target
{
    float y = rgb_to_ycbcr(encode_pixel(int2(position.xy))).x;
    return code(g_range.x, g_range.y, y) << 6;
}

uint2 encode_chroma_main(float4 position : SV_Position) : SV_Target
{
    int2 pixel = int2(position.xy) * 2;
    float3 sum = encode_pixel(pixel) + encode_pixel(pixel + int2(1, 0))
        + encode_pixel(pixel + int2(0, 1)) + encode_pixel(pixel + int2(1, 1));
    float3 ycbcr = rgb_to_ycbcr(sum / 4.0);
    return uint2(code(g_range.z, g_range.w, ycbcr.y) << 6, code(g_range.z, g_range.w, ycbcr.z) << 6);
}
