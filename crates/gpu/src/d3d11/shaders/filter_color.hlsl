// Source filter: color correction (TASK.md 4.7). Reads a BGRA8 or RGBA8
// UNORM source of straight alpha and writes the same format.
//
// crates/compositor/src/filters/color.rs (`correct_color`) mirrors this
// file operation for operation, in f32 and in the same order, from the
// same constants; the compile uses IEEE strictness, so multiplies and adds
// stay separately rounded. log2 and exp2 (gamma) are the only operations
// the GPU may round differently.

cbuffer ColorConstants : register(b0)
{
    float4 g_row_r;          // color matrix rows; w unused
    float4 g_row_g;
    float4 g_row_b;
    float g_inverse_gamma;   // 1 / gamma
    uint g_apply_gamma;      // 0 when gamma is 1
    float g_contrast;
    float g_brightness;
};

Texture2D<float4> g_source : register(t0);

// The f32 nearest to 1 / 255, as bits: Rust's `1.0_f32 / 255.0`.
static const float UNIT = asfloat(0x3B808081);

float channel(float v)
{
    if (g_apply_gamma != 0)
    {
        v = v > 0.0 ? exp2(log2(v) * g_inverse_gamma) : 0.0;
    }
    v = (v - 0.5) * g_contrast + 0.5;
    return v + g_brightness;
}

float4 main(float4 position : SV_Position) : SV_Target
{
    // UNORM loads hold c / 255; scaling back and rounding recovers c.
    float4 code = floor(g_source.Load(int3(int2(position.xy), 0)) * 255.0 + 0.5);
    float r = channel(code.r * UNIT);
    float g = channel(code.g * UNIT);
    float b = channel(code.b * UNIT);
    float3 color = float3(
        g_row_r.x * r + g_row_r.y * g + g_row_r.z * b,
        g_row_g.x * r + g_row_g.y * g + g_row_g.z * b,
        g_row_b.x * r + g_row_b.y * g + g_row_b.z * b);
    float3 q = floor(saturate(color) * 255.0 + 0.5);
    // q / 255 converts back to exactly q in the UNORM target.
    return float4(q * UNIT, code.a * UNIT);
}
