// Scene pipeline: draws one layer onto the R32G32B32A32_FLOAT canvas.
//
// The canvas holds premultiplied color: R'G'B' in 0..255 times alpha, and
// alpha in 0..1. Each layer pixel is premultiplied too and blended by the
// fixed-function blender with ONE, INV_SRC_ALPHA:
//     dst = src + dst * (1 - src.a)
// which for one unfiltered texel of straight alpha `a` (times the layer
// opacity) is the Normal blend c * a + dst * (1 - a). Filtering happens on
// premultiplied texels, so transparent texels do not bleed their color.
// Additive, multiply and screen layers use other blend states (blend.rs).
//
// crates/compositor/src/cpu_scene.rs mirrors this file operation for
// operation, in f32 and in the same order. The compile uses IEEE
// strictness, which keeps multiplies and adds separately rounded, as Rust
// computes them. Divisions are the one place the GPU may round
// differently (DXBC `div` allows 2.5 ULP).

cbuffer LayerConstants : register(b0)
{
    float2 g_center;      // canvas position of the layer's center
    float2 g_rotation;    // cos and sin of the clockwise rotation
    float2 g_half_size;   // half the layer size, in canvas pixels
    float2 g_size;        // layer size, in canvas pixels
    float2 g_to_source;   // source texels per layer pixel, x < 0 if mirrored
    float2 g_crop_origin; // source texel under the layer's top-left corner
    int4 g_crop;          // crop texel bounds: x0, y0, x1, y1 (exclusive)
    float g_opacity;      // 0..1
    uint g_filter;        // 0: area average, 1: bilinear, 2: nearest, 3: bicubic
    uint g_blend;         // 0: normal, 1: additive, 2: multiply, 3: screen
    float g_skew;         // canvas pixels to the right per pixel below the center
    float4 g_clip[8];     // normal x, y and offset of the lines the layer is
                          // cut along; w of the first: how many there are
#ifdef DIRECT_CANVAS
    // `cbuffer YuvConstants` of to_nv12.hlsl, then what the canvas pass
    // would have known.
    int4 g_luma;
    int4 g_cb;
    int4 g_cr;
    int4 g_bounds;        // canvas pixels the layer may cover: x0, y0, x1, y1
    float4 g_background;  // R'G'B' of the scene's background, 0..255
#endif
};

// Blend modes whose output differs from the premultiplied color; the
// fixed-function blend state of each mode is in blend.rs (ADR-0103).
static const uint BLEND_MULTIPLY = 2;
static const uint BLEND_SCREEN = 3;

// BGRA8 or RGBA8 UNORM, straight alpha.
Texture2D<float4> g_source : register(t0);

// The f32 nearest to 1 / 255, written as bits so that the compiler cannot
// round it differently from Rust's `1.0_f32 / 255.0`.
static const float ALPHA_SCALE = asfloat(0x3B808081);

// The texel at `pixel`, premultiplied.
float4 texel(int2 pixel)
{
    // UNORM loads hold c / 255; scaling back and rounding recovers c.
    float4 c = floor(g_source.Load(int3(pixel, 0)) * 255.0 + 0.5);
    float a = c.a * ALPHA_SCALE;
    return float4(c.rgb * a, a);
}

// The texel under the pixel's center, clamped to the crop.
float4 nearest(float lx, float ly)
{
    int x = int(floor(g_crop_origin.x + lx * g_to_source.x));
    int y = int(floor(g_crop_origin.y + ly * g_to_source.y));
    return texel(int2(clamp(x, g_crop.x, g_crop.z - 1), clamp(y, g_crop.y, g_crop.w - 1)));
}

// Average of the source under the pixel's footprint, each texel weighted by
// the area it covers. The automatic choice for axis-aligned layers scaled
// down (or 1:1); a turned layer's footprint is a square turned with it.
float4 area(float lx, float ly)
{
    // Either way round: a mirrored layer reads the source right to left.
    float ua = g_crop_origin.x + (lx - 0.5) * g_to_source.x;
    float ub = g_crop_origin.x + (lx + 0.5) * g_to_source.x;
    float u0 = max(min(ua, ub), float(g_crop.x));
    float u1 = min(max(ua, ub), float(g_crop.z));
    float v0 = max(g_crop_origin.y + (ly - 0.5) * g_to_source.y, float(g_crop.y));
    float v1 = min(g_crop_origin.y + (ly + 0.5) * g_to_source.y, float(g_crop.w));
    int x_start = int(floor(u0));
    int x_end = int(ceil(u1));
    int y_end = int(ceil(v1));
    float4 sum = float4(0.0, 0.0, 0.0, 0.0);
    float weight = 0.0;
    [loop]
    for (int y = int(floor(v0)); y < y_end; ++y)
    {
        float wy = min(v1, float(y + 1)) - max(v0, float(y));
        [loop]
        for (int x = x_start; x < x_end; ++x)
        {
            float w = (min(u1, float(x + 1)) - max(u0, float(x))) * wy;
            sum += texel(int2(x, y)) * w;
            weight += w;
        }
    }
    // No weight: an enlargement so strong that both ends round to one value.
    return weight > 0.0 ? sum / weight : nearest(lx, ly);
}

// Bilinear interpolation between the four nearest texels, clamped to the
// crop. The automatic choice for rotated layers and for upscaling.
float4 bilinear(float lx, float ly)
{
    float sx = g_crop_origin.x + lx * g_to_source.x - 0.5;
    float sy = g_crop_origin.y + ly * g_to_source.y - 0.5;
    float fx = floor(sx);
    float fy = floor(sy);
    float tx = sx - fx;
    float ty = sy - fy;
    int x0 = clamp(int(fx), g_crop.x, g_crop.z - 1);
    int x1 = clamp(int(fx) + 1, g_crop.x, g_crop.z - 1);
    int y0 = clamp(int(fy), g_crop.y, g_crop.w - 1);
    int y1 = clamp(int(fy) + 1, g_crop.y, g_crop.w - 1);
    float4 c00 = texel(int2(x0, y0));
    float4 c10 = texel(int2(x1, y0));
    float4 c01 = texel(int2(x0, y1));
    float4 c11 = texel(int2(x1, y1));
    float4 top = c00 + (c10 - c00) * tx;
    float4 bottom = c01 + (c11 - c01) * tx;
    return top + (bottom - top) * ty;
}

// The weights of the four texels around a point `t` past the second one, on
// a Catmull-Rom curve.
float4 catmull_rom(float t)
{
    return float4(
        ((-0.5 * t + 1.0) * t - 0.5) * t,
        (1.5 * t - 2.5) * t * t + 1.0,
        ((-1.5 * t + 2.0) * t + 0.5) * t,
        (0.5 * t - 0.5) * t * t);
}

// The Catmull-Rom curve through the sixteen nearest texels, clamped to the
// crop, and brought back to the range of a premultiplied color, which the
// curve passes above and below hard edges.
float4 bicubic(float lx, float ly)
{
    float sx = g_crop_origin.x + lx * g_to_source.x - 0.5;
    float sy = g_crop_origin.y + ly * g_to_source.y - 0.5;
    float fx = floor(sx);
    float fy = floor(sy);
    float4 wx = catmull_rom(sx - fx);
    float4 wy = catmull_rom(sy - fy);
    float4 sum = float4(0.0, 0.0, 0.0, 0.0);
    [unroll]
    for (int j = 0; j < 4; ++j)
    {
        int y = clamp(int(fy) + j - 1, g_crop.y, g_crop.w - 1);
        float4 row = float4(0.0, 0.0, 0.0, 0.0);
        [unroll]
        for (int i = 0; i < 4; ++i)
        {
            int x = clamp(int(fx) + i - 1, g_crop.x, g_crop.z - 1);
            row += texel(int2(x, y)) * wx[i];
        }
        sum += row * wy[j];
    }
    float a = clamp(sum.a, 0.0, 1.0);
    return float4(clamp(sum.rgb, 0.0, 255.0 * a), a);
}

// The layer's premultiplied color, times its opacity, at the canvas point
// `position` (a pixel's center); false where the layer does not cover it.
bool shade(float2 position, out float4 c)
{
    c = float4(0.0, 0.0, 0.0, 0.0);
    // Cut along the edges of the nested scenes the layer is in.
    bool kept = true;
    int clips = int(g_clip[0].w);
    [loop]
    for (int i = 0; i < clips; ++i)
    {
        if (g_clip[i].x * position.x + g_clip[i].y * position.y < g_clip[i].z)
        {
            kept = false;
        }
    }
    // Into layer space (x right, y down, origin at the layer's top-left
    // corner) by the inverse rotation about the center, then upright.
    float dx = position.x - g_center.x;
    float dy = position.y - g_center.y;
    float below = dy * g_rotation.x - dx * g_rotation.y;
    float lx = dx * g_rotation.x + dy * g_rotation.y + g_half_size.x;
    if (g_skew != 0.0)
    {
        lx -= g_skew * below;
    }
    float ly = below + g_half_size.y;
    if (lx < 0.0 || ly < 0.0 || lx >= g_size.x || ly >= g_size.y)
    {
        kept = false;
    }
    [branch]
    if (kept)
    {
        [branch]
        if (g_filter == 0)
        {
            c = area(lx, ly);
        }
        else if (g_filter == 2)
        {
            c = nearest(lx, ly);
        }
        else if (g_filter == 3)
        {
            c = bicubic(lx, ly);
        }
        else
        {
            c = bilinear(lx, ly);
        }
        c = c * g_opacity;
    }
    return kept;
}

#ifdef DIRECT_CANVAS
// One layer over the background, with no canvas between them (ADR-0473):
// the value the scene canvas would hold at `pixel`, as the blender computes
// it for a Normal layer (`src + dst * (1 - src.a)`), quantized as to_nv12.hlsl
// quantizes the canvas. to_nv12.hlsl, compiled after this file, converts it.
int3 canvas_rgb(int2 pixel)
{
    float3 value = g_background.rgb;
    [branch]
    if (pixel.x >= g_bounds.x && pixel.y >= g_bounds.y && pixel.x < g_bounds.z
        && pixel.y < g_bounds.w)
    {
        float4 c;
        if (shade(float2(pixel) + 0.5, c))
        {
            value = c.rgb + value * (1.0 - c.a);
        }
    }
    return int3(floor(clamp(value, 0.0, 255.0) + 0.5));
}

#ifdef DIRECT_ROWS
// The preview's BGRA rows of that value, as to_bgra.hlsl writes the canvas.
uint4 rows_main(float4 position : SV_Position) : SV_Target
{
    int3 q = canvas_rgb(int2(position.xy));
    return uint4(q.b, q.g, q.r, 255);
}
#endif
#else
float4 main(float4 position : SV_Position) : SV_Target
{
    float4 c;
    if (!shade(position.xy, c))
    {
        discard;
    }
    // Multiply and screen scale the canvas by the color, so it leaves in
    // 0..1; screen carries 255 in alpha for the SRC_ALPHA source factor.
    [branch]
    if (g_blend == BLEND_MULTIPLY)
    {
        return float4(c.rgb * ALPHA_SCALE, c.a);
    }
    [branch]
    if (g_blend == BLEND_SCREEN)
    {
        return float4(c.rgb * ALPHA_SCALE, 255.0);
    }
    return c;
}
#endif
