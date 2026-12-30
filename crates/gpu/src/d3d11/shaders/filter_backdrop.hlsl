// Source filter: the blurred background of a layer (ADR-0446). Reads a
// BGRA8 or RGBA8 UNORM source of straight alpha and writes the source's
// format, in a smaller picture.
//
// One shader for its three passes: without a step it averages a part of
// the source, 8 by 8 texels spread over each output pixel's cell; with one
// it blurs a picture of the output's size along the step.
//
// crates/compositor/src/filters/backdrop.rs mirrors this file: the same
// integer operations, so the two agree exactly.

cbuffer BackdropConstants : register(b0)
{
    uint2 g_origin;
    uint2 g_part;
    uint2 g_cells;
    uint2 g_step;
    uint4 g_weights[2];   // of a pixel, then of those 1 to 6 pixels away
};

Texture2D<float4> g_source : register(t0);

static const uint GRID = 8;
static const uint AWAY = 6;

// The f32 nearest to 1 / 255, as bits: Rust's `1.0_f32 / 255.0`.
static const float UNIT = asfloat(0x3B808081);

// Colours times alpha in rgb, alpha in a, times `weight`.
uint4 weighted(uint2 texel, uint weight)
{
    uint4 code = uint4(floor(g_source.Load(int3(texel, 0)) * 255.0 + 0.5));
    uint alpha = code.a * weight;
    return uint4(code.rgb * alpha, alpha);
}

float4 main(float4 position : SV_Position) : SV_Target
{
    uint2 pixel = uint2(position.xy);
    uint4 sum = 0;
    uint total;
    if (g_step.x + g_step.y == 0)
    {
        total = GRID * GRID;
        [loop] for (uint row = 0; row < GRID; row++)
        {
            [loop] for (uint column = 0; column < GRID; column++)
            {
                uint2 k = pixel * GRID + uint2(column, row);
                sum += weighted(g_origin + ((2 * k + 1) * g_part) / (2 * GRID * g_cells), 1);
            }
        }
    }
    else
    {
        total = 4096;
        sum = weighted(pixel, g_weights[0].x);
        [loop] for (uint away = 1; away <= AWAY; away++)
        {
            uint weight = g_weights[away / 4][away % 4];
            uint2 back = min(pixel, g_step * away);
            sum += weighted(min(pixel + g_step * away, g_cells - 1), weight);
            sum += weighted(pixel - back, weight);
        }
    }
    uint alpha = (sum.a + total / 2) / total;
    uint3 colour = sum.a == 0 ? uint3(0, 0, 0) : (sum.rgb + sum.a / 2) / max(sum.a, 1);
    // c / 255 converts back to exactly c in the UNORM target.
    return float4(uint4(colour, alpha)) * UNIT;
}
