// The relocation kernel builds a move list from free blocks scanned from the
// front and occupied blocks scanned from the back. One fully free extent has
// no occupied blocks. A pair of absent cursors has neither kind of block.
RWByteAddressBuffer heap : register(u0);
RWByteAddressBuffer guestArgs : register(u1);
RWByteAddressBuffer runOriginal : register(u2);
cbuffer HeapDescription : register(b0) {
    uint4 layout;
    uint4 cursors;
    uint moveCapacity;
};
[RootSignature("DescriptorTable(UAV(u0, numDescriptors=2)), DescriptorTable(CBV(b0)), UAV(u2)")]
[numthreads(1,1,1)]
void main() {
    uint front = cursors.z, back = cursors.w;
    bool singleFree = false;
    uint tag = 0;
    uint heapBytes;
    heap.GetDimensions(heapBytes);
    bool layoutOK = heapBytes >= 48 && heapBytes < 0x7ffffff0 &&
        all(layout == uint4(heapBytes - 16,16,15,4)) &&
        all(cursors.xy == uint2(1,8)) && moveCapacity == 128;
    bool empty = layoutOK && front == 0xffffffff && back == 0xffffffff;
    if (layoutOK && front == 0 && back == heapBytes - 8) {
        tag = heap.Load(front);
        // The guest's boundary tag has a signed allocated flag and a 24-bit
        // length. Reject every flagged tag and every malformed/wrapped span.
        singleFree = tag >= 2 && tag <= 0x00ffffff &&
                     back == 8 + (tag << 4) && heap.Load(back) == tag;
    }
    if (singleFree) {
        // Preserve the original finalizer's two stores, including their width.
        heap.Store(back, tag);
        heap.Store(front, tag);
    }
    if (empty || singleFree)
        guestArgs.Store3(0, uint3(0,1,1));
    // All other inputs execute the original, unmodified one-group pipeline.
    runOriginal.Store3(0, uint3(empty || singleFree ? 0 : 1,1,1));
}
