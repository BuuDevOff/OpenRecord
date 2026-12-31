// Canvas R'G'B' to limited- or full-range NV12, with the integer arithmetic
// of the CPU converter (crates/compositor/src/cpu.rs, `Coefficients`): luma
// per pixel, chroma from the rounded average of each 2x2 block. The planes of
// the NV12 texture are written through R8_UINT (luma) and R8G8_UINT
// (chroma) render-target views, so every output is an exact integer.
//
// FLOAT_CANVAS selects the scene canvas (R32G32B32A32_FLOAT, R'G'B' in
// 0..255), quantized here as floor(clamp(c, 0, 255) + 0.5); otherwise the
// canvas is the fit pipeline's R8G8B8A8_UINT texture.
//
// DIRECT_CANVAS: there is no canvas. This file follows layer.hlsl, which
// has the constants and computes `canvas_rgb` from the one layer of the scene.

#ifndef DIRECT_CANVAS
cbuffer YuvConstants : register(b0)
{
    int4 g_luma; // xyz: R, G, B coefficients scaled by 65536; w: black luma code
    int4 g_cb;
    int4 g_cr;
};
#endif

#if defined(DIRECT_CANVAS)
#elif defined(FLOAT_CANVAS)
Texture2D<float4> g_canvas : register(t0);

int3 canvas_rgb(int2 pixel)
{
    float3 c = g_canvas.Load(int3(pixel, 0)).rgb;
    return int3(floor(clamp(c, 0.0, 255.0) + 0.5));
}
#else
Texture2D<uint4> g_canvas : register(t0);

int3 canvas_rgb(int2 pixel)
{
    return int3(g_canvas.Load(int3(pixel, 0)).rgb);
}
#endif

// `>> 16` on a signed int is an arithmetic shift, as in Rust.
int apply(int4 coefficients, int3 c, int offset)
{
    return ((coefficients.x * c.r + coefficients.y * c.g + coefficients.z * c.b + 32768) >> 16)
        + offset;
}

uint luma_main(float4 position : SV_Position) : SV_Target
{
    int3 c = canvas_rgb(int2(position.xy));
    return uint(clamp(apply(g_luma, c, g_luma.w), 0, 255));
}

uint2 chroma_main(float4 position : SV_Position) : SV_Target
{
    int2 pixel = int2(position.xy) * 2;
    int3 sum = canvas_rgb(pixel) + canvas_rgb(pixel + int2(1, 0))
        + canvas_rgb(pixel + int2(0, 1)) + canvas_rgb(pixel + int2(1, 1));
    // Non-negative, so the shift is the CPU's `(sum + 2) / 4`.
    int3 c = (sum + 2) >> 2;
    return uint2(clamp(apply(g_cb, c, 128), 0, 255), clamp(apply(g_cr, c, 128), 0, 255));
}
