// Fit pipeline, pass 1: scale the source onto the canvas with the integer
// area average of the CPU converter (crates/compositor/src/cpu.rs,
// `source_span` and `CpuConverter::scale`), into an R8G8B8A8_UINT canvas.
// Pixels outside the placement are black. Integer arithmetic only, so the
// result is bit-exact with the CPU converter.

cbuffer FitConstants : register(b0)
{
    uint4 g_placement; // x, y, width, height of the scaled image on the canvas
    uint4 g_source;    // source width, height; zw unused
};

// BGRA8 or RGBA8 UNORM: Load returns R, G, B, A in xyzw for both.
Texture2D<float4> g_source_texture : register(t0);

// Source range covered by output index `index` of `out_len`, at least one
// source pixel wide (`source_span` in cpu.rs).
uint2 source_span(uint index, uint out_len, uint src_len)
{
    uint start = index * src_len / out_len;
    uint end = min(max((index + 1) * src_len / out_len, start + 1), src_len);
    return uint2(start, end);
}

uint4 main(float4 position : SV_Position) : SV_Target
{
    uint2 pixel = uint2(position.xy);
    if (any(pixel < g_placement.xy) || any(pixel >= g_placement.xy + g_placement.zw))
    {
        return uint4(0, 0, 0, 255);
    }
    uint2 out_pixel = pixel - g_placement.xy;
    uint2 xs = source_span(out_pixel.x, g_placement.z, g_source.x);
    uint2 ys = source_span(out_pixel.y, g_placement.w, g_source.y);
    uint3 sum = uint3(0, 0, 0);
    [loop]
    for (uint y = ys.x; y < ys.y; ++y)
    {
        [loop]
        for (uint x = xs.x; x < xs.y; ++x)
        {
            // UNORM loads hold c / 255; scaling back and rounding recovers c.
            float3 rgb = g_source_texture.Load(int3(x, y, 0)).rgb;
            sum += uint3(rgb * 255.0 + 0.5);
        }
    }
    uint count = (xs.y - xs.x) * (ys.y - ys.x);
    return uint4((sum + count / 2) / count, 255);
}
