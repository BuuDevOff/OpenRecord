// Program preview shown from the card: the BGRA rows (an R8G8B8A8_UINT
// texture written blue first, see to_bgra.hlsl) to a B8G8R8A8_UNORM swap
// chain buffer. Each byte is written as the byte it is: n / 255 is stored
// as n by an 8-bit UNORM target.

Texture2D<uint4> g_rows : register(t0);

float4 main(float4 position : SV_Position) : SV_Target
{
    uint4 v = g_rows.Load(int3(int2(position.xy), 0));
    return float4(v.z, v.y, v.x, 255.0) / 255.0;
}
