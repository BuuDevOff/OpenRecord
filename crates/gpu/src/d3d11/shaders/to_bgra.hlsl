// Program preview: the scene canvas (R32G32B32A32_FLOAT, R'G'B' in 0..255
// over an opaque background) to the 8-bit BGRA rows the preview shows.
//
// Each channel is quantized as floor(clamp(c, 0, 255) + 0.5), exactly as
// the NV12 passes quantize the same canvas (to_nv12.hlsl), so the preview
// shows the program's own pixels. The target is an R8G8B8A8_UINT texture
// written blue first: read back, its bytes are B, G, R, A rows. Alpha is
// 255: the background is opaque, so the canvas is.

Texture2D<float4> g_canvas : register(t0);

uint4 main(float4 position : SV_Position) : SV_Target
{
    float3 c = g_canvas.Load(int3(int2(position.xy), 0)).rgb;
    uint3 q = uint3(floor(clamp(c, 0.0, 255.0) + 0.5));
    return uint4(q.b, q.g, q.r, 255);
}
