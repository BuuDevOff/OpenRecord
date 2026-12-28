// The canvas to the rows that are read back, in a buffer of 32-bit words:
// limited- or full-range NV12 or I420 for the encoder, with the integer
// arithmetic of the CPU converter (crates/compositor/src/cpu.rs,
// `Coefficients`), or BGRA for the previews. Luma per pixel, chroma from the
// rounded average of each 2x2 block.
//
// Bytes go four to a word, the first in the low bits: the byte order of
// every system wgpu runs on. Rows of planes start on a word, so a row whose
// length is not a multiple of four has up to three bytes of padding.

struct Convert {
    luma: vec4i, // xyz: R, G, B coefficients scaled by 65536; w: black luma code
    cb: vec4i,
    cr: vec4i,
    size: vec4u,   // canvas width and height; words in a luma and a chroma row
    planes: vec4u, // first word of the chroma plane (NV12) or of Cb and Cr (I420)
};

@group(0) @binding(0) var<storage, read_write> canvas: array<vec4f>;
@group(0) @binding(1) var<uniform> convert: Convert;
@group(1) @binding(0) var<storage, read_write> rows: array<u32>;

fn canvas_rgb(x: u32, y: u32) -> vec3i {
    let c = canvas[y * convert.size.x + x].rgb;
    return vec3i(floor(clamp(c, vec3f(0.0), vec3f(255.0)) + 0.5));
}

// `>> 16` on an i32 is an arithmetic shift, as in Rust.
fn code(coefficients: vec4i, c: vec3i, offset: i32) -> u32 {
    let scaled = coefficients.x * c.r + coefficients.y * c.g + coefficients.z * c.b + 32768;
    return u32(clamp((scaled >> 16u) + offset, 0, 255));
}

// The codes of Cb and Cr of the 2x2 block (cx, cy).
fn chroma(cx: u32, cy: u32) -> vec2u {
    let x = cx * 2u;
    let y = cy * 2u;
    let sum = canvas_rgb(x, y) + canvas_rgb(x + 1u, y) + canvas_rgb(x, y + 1u)
        + canvas_rgb(x + 1u, y + 1u);
    // Non-negative, so the shift is the CPU's `(sum + 2) / 4`.
    let c = (sum + 2) >> vec3u(2u);
    return vec2u(code(convert.cb, c, 128), code(convert.cr, c, 128));
}

@compute @workgroup_size(8, 8)
fn luma_main(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= convert.size.z || id.y >= convert.size.y) {
        return;
    }
    var word = 0u;
    for (var i = 0u; i < 4u; i++) {
        let x = id.x * 4u + i;
        if (x < convert.size.x) {
            word |= code(convert.luma, canvas_rgb(x, id.y), convert.luma.w) << (8u * i);
        }
    }
    rows[id.y * convert.size.z + id.x] = word;
}

@compute @workgroup_size(8, 8)
fn chroma_nv12_main(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= convert.size.w || id.y >= convert.size.y / 2u) {
        return;
    }
    var word = 0u;
    for (var i = 0u; i < 2u; i++) {
        let cx = id.x * 2u + i;
        if (cx < convert.size.x / 2u) {
            let c = chroma(cx, id.y);
            word |= (c.x | (c.y << 8u)) << (16u * i);
        }
    }
    rows[convert.planes.x + id.y * convert.size.w + id.x] = word;
}

@compute @workgroup_size(8, 8)
fn chroma_i420_main(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= convert.size.w || id.y >= convert.size.y / 2u) {
        return;
    }
    var words = vec2u(0u);
    for (var i = 0u; i < 4u; i++) {
        let cx = id.x * 4u + i;
        if (cx < convert.size.x / 2u) {
            words |= chroma(cx, id.y) << vec2u(8u * i);
        }
    }
    let at = id.y * convert.size.w + id.x;
    rows[convert.planes.x + at] = words.x;
    rows[convert.planes.y + at] = words.y;
}

@compute @workgroup_size(8, 8)
fn bgra_main(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= convert.size.x || id.y >= convert.size.y) {
        return;
    }
    let c = vec3u(canvas_rgb(id.x, id.y));
    rows[id.y * convert.size.x + id.x] = c.b | (c.g << 8u) | (c.r << 16u) | 0xFF000000u;
}
