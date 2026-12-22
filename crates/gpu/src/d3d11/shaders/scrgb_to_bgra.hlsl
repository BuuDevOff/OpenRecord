// An HDR desktop's picture (scRGB half floats: linear light, BT.709
// primaries, 1 for 80 cd/m2) to 8-bit sRGB (ADR-0303). SDR white becomes
// 1; brighter pixels are brought down to it with their hue kept.
//
// crates/media-core/src/hdr/scrgb.rs computes the same thing on the CPU;
// the two may differ by one code, where pow and the target round.

cbuffer ScrgbConstants : register(b0)
{
    int2 g_origin;   // source texel of the output's top-left pixel
    float g_gain;    // scRGB to light over SDR white
    float g_unused;
};

Texture2D<float4> g_source : register(t0);

// Largest finite half float.
static const float HALF_MAX = 65504.0;

float srgb(float light)
{
    return light <= 0.0031308 ? light * 12.92 : 1.055 * pow(max(light, 0.0), 1.0 / 2.4) - 0.055;
}

float4 main(float4 position : SV_Position) : SV_Target
{
    float3 scrgb = g_source.Load(int3(int2(position.xy) + g_origin, 0)).rgb;
    // max takes the 0 for a NaN.
    float3 light = min(max(scrgb, 0.0), HALF_MAX) * g_gain;
    light /= max(max(light.r, max(light.g, light.b)), 1.0);
    return float4(srgb(light.r), srgb(light.g), srgb(light.b), 1.0);
}
