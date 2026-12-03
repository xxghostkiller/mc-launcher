#define RS "RootConstants(num32BitConstants=5,b0),SRV(t0),UAV(u0)"
cbuffer Counts : register(b0) { uint base, quads, doubles, singles, first; };
ByteAddressBuffer records : register(t0);
RWByteAddressBuffer target : register(u0);
[RootSignature(RS)]
[numthreads(64,1,1)]
void main(uint3 tid : SV_DispatchThreadID) {
    uint i = first + tid.x;
    if (i < quads) {
        uint at = base + i * 20u;
        target.Store4(records.Load(at),records.Load4(at + 4u));
    } else if (i < quads + doubles) {
        uint at = base + quads * 20u + (i - quads) * 12u;
        target.Store2(records.Load(at),records.Load2(at + 4u));
    } else if (i < quads + doubles + singles) {
        uint at = base + quads * 20u + doubles * 12u + (i - quads - doubles) * 8u;
        uint2 value = records.Load2(at);
        target.Store(value.x,value.y);
    }
}
