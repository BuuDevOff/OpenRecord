// Source filter: image mask (TASK.md 4.7). Reads a BGRA8 or RGBA8 UNORM
// source of straight alpha and a mask image of any size, and writes the
// source's format: its color codes unchanged, its alpha times the mask.
//
// crates/compositor/src/filters/mask.rs mirrors this file: the same
// integer nearest sampling (`mask_texel`) and the same f32 operations in
// the same order (`mask_value`), with IEEE strictness, so the two agree
// exactly.

cbuffer MaskConstants : register(b0)
{
    float4 g_luma;        // BT.709 weights of R, G, B; w unused
    uint g_channel;       // 0: the mask's alpha, 1: its luma times alpha
    uint g_invert;        // 1: 1 - the value
    uint2 g_source_size;
    uint2 g_mask_size;
    uint2 g_unused;
};

Texture2D<float4> g_source : register(t0);
Texture2D<float4> g_mask : register(t1);

// The f32 nearest to 1 / 255, as bits: Rust's `1.0_f32 / 255.0`.
static const float UNIT = asfloat(0x3B808081);

float4 main(float4 position : SV_Position) : SV_Target
{
    uint2 pixel = uint2(position.xy);
    float4 code = floor(g_source.Load(int3(pixel, 0)) * 255.0 + 0.5);
    // The mask texel under the pixel center: sides are at most 16384, so
    // (2x + 1) * mask side fits 32 bits.
    uint2 texel = ((2 * pixel + 1) * g_mask_size) / (2 * g_source_size);
    float4 t = floor(g_mask.Load(int3(texel, 0)) * 255.0 + 0.5) * UNIT;
    float m = g_channel == 0
        ? t.a
        : (g_luma.x * t.r + g_luma.y * t.g + g_luma.z * t.b) * t.a;
    if (g_invert != 0)
    {
        m = 1.0 - m;
    }
    float alpha = floor(saturate(code.a * UNIT * m) * 255.0 + 0.5);
    // c / 255 converts back to exactly c in the UNORM target.
    return float4(code.rgb, alpha) * UNIT;
}
