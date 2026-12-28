// A transition between two scene canvases (ADR-0079): with a the outgoing
// canvas, b the incoming one and w the incoming weight at the pixel,
// a = a * (1 - w) + b * w on the premultiplied float canvases, before the
// quantization to 8 bits. The weight is computed as the CPU reference
// computes it (crates/compositor/src/transition.rs, `MixParams::weight`).

struct Mix {
    weight: f32,       // the weight everywhere, unless `wipe`
    wipe: u32,         // 1: a wipe, its weight from the numbers below
    axis: u32,         // 0: along x, 1: along y
    reversed: u32,     // 1: measured from the far side
    extent: f32,       // the canvas's size along the axis
    front: f32,        // where the front is, in pixels
    inverse_band: f32, // 1 / the soft band's width; 0 for a hard edge
    unused: f32,
    size: vec4u,       // canvas width and height; zw unused
};

@group(0) @binding(0) var<storage, read_write> outgoing: array<vec4f>;
@group(0) @binding(1) var<uniform> params: Mix;
@group(1) @binding(0) var<storage, read> incoming: array<vec4f>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= params.size.x || id.y >= params.size.y) {
        return;
    }
    let at = id.y * params.size.x + id.x;
    var w = params.weight;
    if (params.wipe != 0u) {
        let position = vec2f(id.xy) + 0.5;
        let coordinate = select(position.y, position.x, params.axis == 0u);
        let s = select(coordinate, params.extent - coordinate, params.reversed != 0u);
        if (params.inverse_band == 0.0) {
            w = select(0.0, 1.0, s < params.front);
        } else {
            w = clamp((params.front - s) * params.inverse_band, 0.0, 1.0);
        }
    }
    outgoing[at] = outgoing[at] * (1.0 - w) + incoming[at] * w;
}
