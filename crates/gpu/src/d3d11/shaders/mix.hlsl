// A transition between two scene canvases (ADR-0079): with a the
// outgoing canvas, b the incoming one and w the incoming weight at the
// pixel, out = a * (1 - w) + b * w on the premultiplied float canvases,
// before the quantization to 8 bits. The weight is computed as the CPU
// reference computes it (crates/compositor/src/transition.rs,
// `MixParams::weight`), from the same numbers, with IEEE strictness, so
// nothing fuses or reorders.

cbuffer MixConstants : register(b0)
{
    float g_weight;       // the weight everywhere, unless g_wipe
    uint g_wipe;          // 1: a wipe, its weight from the numbers below
    uint g_axis;          // 0: along x, 1: along y
    uint g_reversed;      // 1: measured from the far side
    float g_extent;       // the canvas's size along the axis
    float g_front;        // where the front is, in pixels
    float g_inverse_band; // 1 / the soft band's width; 0 for a hard edge
    float g_unused;
};

Texture2D<float4> g_outgoing : register(t0);
Texture2D<float4> g_incoming : register(t1);

float4 main(float4 position : SV_Position) : SV_Target
{
    int3 pixel = int3(int2(position.xy), 0);
    float4 a = g_outgoing.Load(pixel);
    float4 b = g_incoming.Load(pixel);
    float w = g_weight;
    if (g_wipe != 0)
    {
        // SV_Position holds the pixel center, x + 0.5, as the CPU uses.
        float coordinate = g_axis == 0 ? position.x : position.y;
        float s = g_reversed != 0 ? g_extent - coordinate : coordinate;
        if (g_inverse_band == 0.0)
        {
            w = s < g_front ? 1.0 : 0.0;
        }
        else
        {
            w = clamp((g_front - s) * g_inverse_band, 0.0, 1.0);
        }
    }
    float keep = 1.0 - w;
    return a * keep + b * w;
}
