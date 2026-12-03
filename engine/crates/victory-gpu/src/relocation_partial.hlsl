// Isolated extension to the V4 classifier for the exact audited relocation kernel.
// The host still proves the original four nonaliasing views and one workgroup.
RWByteAddressBuffer heap : register(u0);
RWByteAddressBuffer guestArgs : register(u1);
RWByteAddressBuffer runOriginal : register(u2);
cbuffer HeapDescription : register(b0) {
    uint4 layout;
    uint4 cursors;
    uint moveCapacity;
};

// Every accepted boundary tag must be canonical in both directions. At most
// eight blocks are inspected. A potential move or an incomplete walk leaves
// all guest data for the original dispatch. Keep one thread to avoid races.
static const uint blockLimit = 8;

[RootSignature("DescriptorTable(UAV(u0, numDescriptors=2)), DescriptorTable(CBV(b0)), UAV(u2)")]
[numthreads(1,1,1)]
void main() {
    uint bytes;
    heap.GetDimensions(bytes);
    uint front = cursors.z, back = cursors.w;
    bool layoutOK = bytes >= 48 && bytes < 0x7ffffff0 &&
        all(layout == uint4(bytes - 16, 16, 15, 4)) &&
        all(cursors.xy == uint2(1, 8)) && moveCapacity == 128;
    bool complete = layoutOK && front == 0xffffffff && back == 0xffffffff;
    bool walkable = layoutOK && front < back && back <= bytes - 8 &&
        (front & 15) == 0 && (back & 15) == 8;
    uint head = front, largestEarlierFree = 0, count = 0;
    bool firstIsFree = false;
    uint tags[blockLimit];
    [loop] for (uint i = 0; walkable && i < blockLimit; ++i) {
        if (back - head < 8) break;
        uint tag = heap.Load(head);
        uint units = tag & 0x00ffffff;
        if ((tag & 0x7f000000) != 0 || units < 2 || units > (back - head - 8) / 16)
            break;
        uint tail = head + 8 + units * 16;
        if (heap.Load(tail) != tag) break;
        if ((tag & 0x80000000) != 0) {
            // If an earlier hole could fit this allocation the ordinary
            // kernel arbitrates moves. Equality is deliberately conservative.
            if (largestEarlierFree >= units) break;
        } else {
            largestEarlierFree = max(largestEarlierFree, units);
        }
        tags[i] = tag;
        if (i == 0) firstIsFree = (tag & 0x80000000) == 0;
        ++count;
        if (tail == back) {
            complete = true;
            break;
        }
        if (back - tail < 16) break;
        head = tail + 8;
    }
    // Exactly the two cases the V4 classifier accepted. Do not classify an
    // interior single free block as a V4 hit. With absent cursors count is 0.
    bool v4Hit = complete && (count == 0 ||
        (count == 1 && front == 0 && back == bytes - 8 && firstIsFree));
    bool skip = complete;
#ifdef OBSERVE_ONLY
    skip = v4Hit;
#endif
    if (skip) {
        // The original writes each free boundary twice (footer then head),
        // and reconstructs the head for each occupied boundary. Tags match
        // before entering this loop. No move-list entry is published.
        head = front;
        [loop] for (uint j = 0; j < count; ++j) {
            uint tag = tags[j];
            uint tail = head + 8 + (tag & 0x00ffffff) * 16;
            if ((tag & 0x80000000) == 0) heap.Store(tail, tag);
            heap.Store(head, tag);
            head = tail + 8;
        }
        guestArgs.Store3(0, uint3(0, 1, 1));
    }
    runOriginal.Store3(0, uint3(skip ? 0 : 1, 1, 1));
    // Offset 12 is private list scratch outside D3D12_DISPATCH_ARGUMENTS.
    // 0: old hit, 1: stock fallback, 3: additional bounded no-move proof.
    runOriginal.Store(12, v4Hit ? 0 : (complete ? 3 : 1));
}
