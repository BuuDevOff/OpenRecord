// Scene pipeline: draws one layer onto the canvas, a buffer of vec4f, one
// per pixel, row by row.
//
// The port of crates/gpu/src/d3d11/shaders/layer.hlsl, and as it the mirror
// of the CPU reference (crates/compositor/src/cpu_scene.rs, sampling.rs and
// blend.rs), operation for operation and in the same order. The canvas
// holds premultiplied color: R'G'B' in 0..255 times alpha, and alpha in
// 0..1. The blend is computed here, where Direct3D 11 leaves it to the
// fixed-function blender: blending on 32-bit float render targets is
// optional in Vulkan and Metal.
//
// WGSL has no way to ask that a multiply and an add stay separately
// rounded, so a driver may differ from the CPU in the last bit: the parity
// tests hold it to the tolerance of ADR-0017.

struct Layer {
    center: vec2f,      // canvas position of the layer's center
    rotation: vec2f,    // cos and sin of the clockwise rotation
    half_size: vec2f,   // half the layer size, in canvas pixels
    size: vec2f,        // layer size, in canvas pixels
    to_source: vec2f,   // source texels per layer pixel, x < 0 if mirrored
    crop_origin: vec2f, // source texel under the layer's top-left corner
    crop: vec4i,        // crop texel bounds: x0, y0, x1, y1 (exclusive)
    opacity: f32,       // 0..1
    sampling: u32,      // 0: area average, 1: bilinear, 2: nearest, 3: bicubic
    blend: u32,         // 0: normal, 1: additive, 2: multiply, 3: screen
    skew: f32,          // canvas pixels to the right per pixel below the center
    clip: array<vec4f, 8>, // normal x, y and offset of the lines the layer is
                           // cut along; w of the first: how many there are
    bounds: vec4u,      // canvas pixels to evaluate: x0, y0, x1, y1 (exclusive)
    canvas_width: u32,  // pixels in a canvas row
};

const BLEND_ADDITIVE = 1u;
const BLEND_MULTIPLY = 2u;
const BLEND_SCREEN = 3u;

// The f32 nearest to 1 / 255.
const ALPHA_SCALE: f32 = 0.003921568859368563;

@group(0) @binding(0) var<storage, read_write> canvas: array<vec4f>;
@group(0) @binding(1) var<uniform> layer: Layer;
// BGRA8 or RGBA8 UNORM, straight alpha: loads return R, G, B, A for both.
@group(1) @binding(0) var source: texture_2d<f32>;

// The texel at (x, y), premultiplied.
fn texel(x: i32, y: i32) -> vec4f {
    // UNORM loads hold c / 255; scaling back and rounding recovers c.
    let c = floor(textureLoad(source, vec2i(x, y), 0) * 255.0 + 0.5);
    let a = c.a * ALPHA_SCALE;
    return vec4f(c.rgb * a, a);
}

// The texel under the pixel's center, clamped to the crop.
fn nearest(lx: f32, ly: f32) -> vec4f {
    let x = i32(floor(layer.crop_origin.x + lx * layer.to_source.x));
    let y = i32(floor(layer.crop_origin.y + ly * layer.to_source.y));
    return texel(clamp(x, layer.crop.x, layer.crop.z - 1), clamp(y, layer.crop.y, layer.crop.w - 1));
}

// Average of the source under the pixel's footprint, each texel weighted by
// the area it covers.
fn area(lx: f32, ly: f32) -> vec4f {
    // Either way round: a mirrored layer reads the source right to left.
    let ua = layer.crop_origin.x + (lx - 0.5) * layer.to_source.x;
    let ub = layer.crop_origin.x + (lx + 0.5) * layer.to_source.x;
    let u0 = max(min(ua, ub), f32(layer.crop.x));
    let u1 = min(max(ua, ub), f32(layer.crop.z));
    let v0 = max(layer.crop_origin.y + (ly - 0.5) * layer.to_source.y, f32(layer.crop.y));
    let v1 = min(layer.crop_origin.y + (ly + 0.5) * layer.to_source.y, f32(layer.crop.w));
    let x_start = i32(floor(u0));
    let x_end = i32(ceil(u1));
    let y_end = i32(ceil(v1));
    var sum = vec4f(0.0);
    var weight = 0.0;
    for (var y = i32(floor(v0)); y < y_end; y++) {
        let wy = min(v1, f32(y + 1)) - max(v0, f32(y));
        for (var x = x_start; x < x_end; x++) {
            let w = (min(u1, f32(x + 1)) - max(u0, f32(x))) * wy;
            sum += texel(x, y) * w;
            weight += w;
        }
    }
    if (weight > 0.0) {
        return sum / weight;
    }
    // An enlargement so strong that both ends round to one value.
    return nearest(lx, ly);
}

// Bilinear interpolation between the four nearest texels, clamped to the
// crop.
fn bilinear(lx: f32, ly: f32) -> vec4f {
    let sx = layer.crop_origin.x + lx * layer.to_source.x - 0.5;
    let sy = layer.crop_origin.y + ly * layer.to_source.y - 0.5;
    let fx = floor(sx);
    let fy = floor(sy);
    let tx = sx - fx;
    let ty = sy - fy;
    let x0 = clamp(i32(fx), layer.crop.x, layer.crop.z - 1);
    let x1 = clamp(i32(fx) + 1, layer.crop.x, layer.crop.z - 1);
    let y0 = clamp(i32(fy), layer.crop.y, layer.crop.w - 1);
    let y1 = clamp(i32(fy) + 1, layer.crop.y, layer.crop.w - 1);
    let c00 = texel(x0, y0);
    let c10 = texel(x1, y0);
    let c01 = texel(x0, y1);
    let c11 = texel(x1, y1);
    let top = c00 + (c10 - c00) * tx;
    let bottom = c01 + (c11 - c01) * tx;
    return top + (bottom - top) * ty;
}

// The weights of the four texels around a point `t` past the second one, on
// a Catmull-Rom curve.
fn catmull_rom(t: f32) -> vec4f {
    return vec4f(
        ((-0.5 * t + 1.0) * t - 0.5) * t,
        (1.5 * t - 2.5) * t * t + 1.0,
        ((-1.5 * t + 2.0) * t + 0.5) * t,
        (0.5 * t - 0.5) * t * t);
}

// The four texels of row `y` (clamped to the crop) from column `x`, weighted.
fn bicubic_row(x: i32, y: i32, weights: vec4f) -> vec4f {
    let row = clamp(y, layer.crop.y, layer.crop.w - 1);
    let left = layer.crop.x;
    let right = layer.crop.z - 1;
    return texel(clamp(x, left, right), row) * weights.x
        + texel(clamp(x + 1, left, right), row) * weights.y
        + texel(clamp(x + 2, left, right), row) * weights.z
        + texel(clamp(x + 3, left, right), row) * weights.w;
}

// The Catmull-Rom curve through the sixteen nearest texels, clamped to the
// crop, and brought back to the range of a premultiplied color, which the
// curve passes above and below hard edges.
fn bicubic(lx: f32, ly: f32) -> vec4f {
    let sx = layer.crop_origin.x + lx * layer.to_source.x - 0.5;
    let sy = layer.crop_origin.y + ly * layer.to_source.y - 0.5;
    let fx = floor(sx);
    let fy = floor(sy);
    let wx = catmull_rom(sx - fx);
    let wy = catmull_rom(sy - fy);
    let x = i32(fx) - 1;
    let y = i32(fy) - 1;
    let sum = bicubic_row(x, y, wx) * wy.x
        + bicubic_row(x, y + 1, wx) * wy.y
        + bicubic_row(x, y + 2, wx) * wy.z
        + bicubic_row(x, y + 3, wx) * wy.w;
    let a = clamp(sum.a, 0.0, 1.0);
    return vec4f(clamp(sum.rgb, vec3f(0.0), vec3f(255.0 * a)), a);
}

// The canvas pixel `d` after blending the layer pixel `s` (premultiplied,
// times the opacity) onto it, as crates/compositor/src/blend.rs.
fn blended(s: vec4f, d: vec4f) -> vec4f {
    let keep = 1.0 - s.a;
    switch (layer.blend) {
        case BLEND_ADDITIVE: {
            return vec4f(d.rgb + s.rgb, s.a + d.a * keep);
        }
        case BLEND_MULTIPLY: {
            let o = s.rgb * ALPHA_SCALE;
            return vec4f(o * d.rgb + d.rgb * keep, s.a + d.a * keep);
        }
        case BLEND_SCREEN: {
            let o = s.rgb * ALPHA_SCALE;
            return vec4f(o * 255.0 + d.rgb * (vec3f(1.0) - o), d.a);
        }
        default: {
            return s + d * keep;
        }
    }
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3u) {
    let pixel = layer.bounds.xy + id.xy;
    if (pixel.x >= layer.bounds.z || pixel.y >= layer.bounds.w) {
        return;
    }
    let position = vec2f(pixel) + 0.5;
    // Cut along the edges of the nested scenes the layer is in.
    let clips = i32(layer.clip[0].w);
    for (var i = 0; i < clips; i++) {
        let line = layer.clip[i];
        if (line.x * position.x + line.y * position.y < line.z) {
            return;
        }
    }
    // Into layer space (x right, y down, origin at the layer's top-left
    // corner) by the inverse rotation about the center, then upright.
    let dx = position.x - layer.center.x;
    let dy = position.y - layer.center.y;
    let below = dy * layer.rotation.x - dx * layer.rotation.y;
    var lx = dx * layer.rotation.x + dy * layer.rotation.y + layer.half_size.x;
    if (layer.skew != 0.0) {
        lx -= layer.skew * below;
    }
    let ly = below + layer.half_size.y;
    if (lx < 0.0 || ly < 0.0 || lx >= layer.size.x || ly >= layer.size.y) {
        return;
    }
    var c: vec4f;
    switch (layer.sampling) {
        case 0u: {
            c = area(lx, ly);
        }
        case 2u: {
            c = nearest(lx, ly);
        }
        case 3u: {
            c = bicubic(lx, ly);
        }
        default: {
            c = bilinear(lx, ly);
        }
    }
    let at = pixel.y * layer.canvas_width + pixel.x;
    canvas[at] = blended(c * layer.opacity, canvas[at]);
}
