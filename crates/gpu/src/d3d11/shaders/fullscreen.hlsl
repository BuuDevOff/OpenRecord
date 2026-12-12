// One triangle that covers the whole viewport, from SV_VertexID alone: no
// vertex or index buffer, no input layout. Draw(3, 0).
//
// Pixel shaders read SV_Position, which holds the render-target pixel
// center (x + 0.5, y + 0.5) whatever the viewport.

float4 main(uint id : SV_VertexID) : SV_Position
{
    float2 corner = float2((id << 1) & 2, id & 2);
    return float4(corner * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
}
