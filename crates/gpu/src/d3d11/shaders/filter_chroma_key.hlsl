// Source filter: chroma key with spill reduction (TASK.md 4.7). Reads a
// BGRA8 or RGBA8 UNORM source of straight alpha and writes the same
// format.
//
// crates/compositor/src/filters/chroma_key.rs (`key_pixel`) mirrors this
// file operation for operation, in f32 and in the same order, from the
// same constants; the compile uses IEEE strictness. sqrt is the one
// operation the GPU may round differently.

cbuffer ChromaKeyConstants : register(b0)
{
    float4 g_luma;              // BT.709 weights of R, G, B; w unused
    float2 g_to_chroma;         // 1 / 1.8556, 1 / 1.5748
    float2 g_from_chroma;       // 1.8556, 1.5748
    float2 g_key_chroma;        // the key's Cb, Cr
    float2 g_spill_direction;   // the key's (Cb, Cr) as a unit vector
    float g_similarity;
    float g_inverse_smoothness; // 0: a hard edge
    float g_spill;              // 0: no spill reduction
    float g_inverse_green;      // 1 / 0.7152
};

Texture2D<float4> g_source : register(t0);

// The f32 nearest to 1 / 255, as bits: Rust's `1.0_f32 / 255.0`.
static const float UNIT = asfloat(0x3B808081);

float4 main(float4 position : SV_Position) : SV_Target
{
    float4 c = floor(g_source.Load(int3(int2(position.xy), 0)) * 255.0 + 0.5) * UNIT;
    float r = c.r;
    float g = c.g;
    float b = c.b;
    float y = g_luma.x * r + g_luma.y * g + g_luma.z * b;
    float cb = (b - y) * g_to_chroma.x;
    float cr = (r - y) * g_to_chroma.y;
    float dcb = cb - g_key_chroma.x;
    float dcr = cr - g_key_chroma.y;
    float distance = sqrt(dcb * dcb + dcr * dcr);
    float over = distance - g_similarity;
    float keep;
    if (g_inverse_smoothness > 0.0)
    {
        float t = clamp(over * g_inverse_smoothness, 0.0, 1.0);
        keep = t * t * (3.0 - 2.0 * t);
    }
    else
    {
        keep = over > 0.0 ? 1.0 : 0.0;
    }
    float alpha = c.a * keep;
    if (g_spill > 0.0)
    {
        float along = cb * g_spill_direction.x + cr * g_spill_direction.y;
        if (along > 0.0)
        {
            float remove = along * g_spill;
            cb = cb - g_spill_direction.x * remove;
            cr = cr - g_spill_direction.y * remove;
            r = y + cr * g_from_chroma.y;
            b = y + cb * g_from_chroma.x;
            g = (y - g_luma.x * r - g_luma.z * b) * g_inverse_green;
        }
    }
    float4 q = floor(saturate(float4(r, g, b, alpha)) * 255.0 + 0.5);
    // q / 255 converts back to exactly q in the UNORM target.
    return q * UNIT;
}
