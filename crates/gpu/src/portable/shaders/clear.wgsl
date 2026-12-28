// The scene canvas filled with its background: R'G'B' in 0..255, opaque.

struct Clear {
    color: vec4f,
    size: vec4u, // canvas width and height; zw unused
};

@group(0) @binding(0) var<storage, read_write> canvas: array<vec4f>;
@group(0) @binding(1) var<uniform> clear: Clear;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= clear.size.x || id.y >= clear.size.y) {
        return;
    }
    canvas[id.y * clear.size.x + id.x] = clear.color;
}
