// Fit pipeline: scale the source onto the canvas with the integer area
// average of the CPU converter (crates/compositor/src/cpu.rs, `source_span`
// and `CpuConverter::scale`). Pixels outside the placement are black.
// Integer arithmetic only, and the canvas's floats hold every 8-bit value
// exactly, so the result is bit-exact with the CPU converter.

struct Fit {
    placement: vec4u, // x, y, width, height of the scaled image on the canvas
    source: vec4u,    // source width, height; canvas width, height
};

@group(0) @binding(0) var<storage, read_write> canvas: array<vec4f>;
@group(0) @binding(1) var<uniform> fit: Fit;
// BGRA8 or RGBA8 UNORM: loads return R, G, B, A for both.
@group(1) @binding(0) var source: texture_2d<f32>;

// Source range covered by output index `index` of `out_len`, at least one
// source pixel wide.
fn source_span(index: u32, out_len: u32, src_len: u32) -> vec2u {
    let start = index * src_len / out_len;
    let end = min(max((index + 1u) * src_len / out_len, start + 1u), src_len);
    return vec2u(start, end);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3u) {
    let size = fit.source.zw;
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let at = id.y * size.x + id.x;
    let origin = fit.placement.xy;
    let extent = fit.placement.zw;
    if (any(id.xy < origin) || any(id.xy >= origin + extent)) {
        canvas[at] = vec4f(0.0, 0.0, 0.0, 1.0);
        return;
    }
    let pixel = id.xy - origin;
    let xs = source_span(pixel.x, extent.x, fit.source.x);
    let ys = source_span(pixel.y, extent.y, fit.source.y);
    var sum = vec3u(0u);
    for (var y = ys.x; y < ys.y; y++) {
        for (var x = xs.x; x < xs.y; x++) {
            // UNORM loads hold c / 255; scaling back and rounding recovers c.
            sum += vec3u(textureLoad(source, vec2u(x, y), 0).rgb * 255.0 + 0.5);
        }
    }
    let count = (xs.y - xs.x) * (ys.y - ys.x);
    canvas[at] = vec4f(vec3f((sum + count / 2u) / count), 1.0);
}
