// Driver-independent checks for the wire format, including optional AV1 tools.
#define NOMINMAX
#include <windows.h>
#include <d3d12.h>
#include <d3d12video.h>
#include <cstdint>
#include <cstdio>
#include <vector>
#include <stdexcept>
#include <bit>
#include <algorithm>
#include "av1_buffers.h"
using Bytes = std::vector<uint8_t>;
#define VALID(x)                                                                                             \
    do {                                                                                                     \
        if (!(x))                                                                                            \
            throw std::runtime_error(#x);                                                                    \
    } while (0)
enum Color : UINT { SDR8, SDR10, HDR10 };
#include "parser.h"

struct Writer {
    UINT color = 0;
    using Values = D3D12_VIDEO_ENCODER_AV1_POST_ENCODE_VALUES;
    D3D12_VIDEO_ENCODER_AV1_LEVEL_TIER_CONSTRAINTS avLevel = {};
    D3D12_VIDEO_ENCODER_PICTURE_RESOLUTION_DESC res = {5120, 1440};
    D3D12_VIDEO_ENCODER_AV1_PICTURE_CONTROL_SUBREGIONS_LAYOUT_DATA_TILES tiles = {};
    UINT logCols = 1, logRows = 0;
    bool order = false, cdef = false;
    Bytes packet;
#include "obu.h"
    void make(bool key) {
        avLevel.Level = static_cast<D3D12_VIDEO_ENCODER_AV1_LEVELS>(12);
        tiles.ColCount = 2;
        tiles.RowCount = 1;
        Values v = {};
        v.Quantization.BaseQIndex = 96;
        v.Quantization.YDCDeltaQ = -2;
        v.Quantization.UACDeltaQ = 3;
        v.QuantizationDelta.DeltaQPresent = 1;
        v.QuantizationDelta.DeltaQRes = 2;
        v.LoopFilter.LoopFilterDeltaEnabled = 1;
        v.LoopFilter.UpdateRefDelta = key;
        v.LoopFilter.RefDeltas[2] = -3;
        v.CDEF.CdefBits = 1;
        v.CDEF.CdefYPriStrength[1] = 7;
        D3D12_VIDEO_ENCODER_AV1_PICTURE_CONTROL_CODEC_DATA pic = {};
        pic.FrameType = static_cast<D3D12_VIDEO_ENCODER_AV1_FRAME_TYPE>(key ? 0 : 1);
        pic.RefreshFrameFlags = key ? 255 : 1;
        pic.OrderHint = key ? 0 : 1;
        // Sentinel bytes substitute for entropy data. Never submit to a GPU.
        uint8_t group[] = {0, 1, 0, 0, 0, 11, 12, 13, 14, 15};
        pack(pic, v, group, sizeof group, key, 1);
    }
};
static void reject(av1::View v, bool key = true) {
    try {
        av1::Picture parsed(v, {}, key);
    } catch (const std::runtime_error &) {
        return;
    }
    throw std::runtime_error("invalid packet accepted");
}
static void checkOutputPolicy() {
    using namespace av1_buffers;
    HdrOutput hdr;
    VALID(hdr.requested(true, 0) && !hdr.requested(false, 0));
    hdr.enabled = false;
    VALID(!hdr.requested(true, 100));
    hdr.enabled = true;
    hdr.defer(100);
    VALID(!hdr.requested(true, 2099) && hdr.requested(true, 2100));
    VALID(!hdr.requested(false, 2100));

    DisplayRing<4> ring;
    for (UINT i = 0; i < 24; ++i) {
        VALID(ring.trim(true));
        VALID(ring.index() == i % 2);
        ++ring.queued;
        ring.pop();
    }
    // A wrapped burst restoring the full queue cannot discard any live
    // slot, even if pressure rises halfway through the burst.
    for (UINT start = 0; start < 4; ++start) {
        ring.first = start;
        VALID(!ring.trim(false));
        for (UINT i = 0; i < 4; ++i) {
            VALID(ring.index(ring.queued) == (start + i) % 4);
            ++ring.queued;
            VALID(!ring.trim(true));
        }
        for (UINT i = 0; i < 4; ++i) {
            VALID(!ring.trim(true));
            VALID(ring.index() == (start + i) % 4);
            ring.pop();
        }
        for (UINT i = 0; i < 24; ++i) {
            VALID(!ring.trim(true));
            VALID(ring.index() < 2);
            ++ring.queued;
            ring.pop();
        }
        VALID(ring.trim(true) && ring.index() == start % 2);
    }
}
static void checkBufferPolicy() {
    using namespace av1_buffers;
    Forecast prediction;
    prediction.observe(true, 1200000);
    auto key = prediction.bytes[1];
    VALID(key >= 1200000 && prediction.bytes[0] == 65536);
    prediction.observe(false, 220000);
    VALID(prediction.bytes[1] == key && prediction.bytes[0] >= 220000);
    prediction.observe(false, 1024);
    VALID(prediction.bytes[0] > 65536 && prediction.bytes[0] < 220000);
    VALID(!congested(1000, 0, true));
    VALID(!congested(899, 1000, false) && congested(900, 1000, false));
    VALID(congested(801, 1000, true) && !congested(800, 1000, true));
    for (bool tight : {false, true}) {
        Capacity policy;
        const auto initial = policy.target(0, 900000, tight);
        VALID(initial == (1u << 20));
        const int threshold = tight ? 12 : 90;
        for (int i = 1; i < threshold; ++i)
            VALID(policy.target(initial, 1400, tight) == initial);
        // A new spike cancels the pending downsize.
        VALID(policy.target(initial, 800000, tight) == initial);
        for (int i = 1; i < threshold; ++i)
            VALID(policy.target(initial, 1400, tight) == initial);
        VALID(policy.target(initial, 1400, tight) == 65536);
    }
}
int main() {
    try {
        checkBufferPolicy();
        checkOutputPolicy();
        Writer w;
        for (int mask = 0; mask < 12; mask++) {
            w.color = mask / 4;
            w.order = mask & 1;
            w.cdef = mask & 2;
            w.make(true);
            av1::View v = w.packet;
            av1::Picture k(v, {}, true);
            VALID(k.seq.color == w.color && k.p.bitdepth == (w.color ? 10 : 8));
            VALID(k.p.width == 5120 && k.p.height == 1440 && k.p.tiles.context_update_id == 1);
            VALID(k.count == 2 && k.bytes == 5 && k.tiles[1].DataOffset == 2 && k.tiles[1].DataSize == 3);
            VALID(k.payload[0][0] == 11 && k.payload[1][0] == 13);
            VALID(k.p.quantization.y_dc_delta_q == -2 && k.p.quantization.v_ac_delta_q == 3);
            VALID(k.p.quantization.delta_q_res == 2 && k.p.cdef.y_strengths[1].primary == (w.cdef ? 7 : 0));
            for (size_t n = 0; n < v.size(); n++)
                reject(v.first(n));
            reject(v, false);
            auto invalid = w.packet;
            invalid[invalid.size() - 6] = 0xff; // tile length beyond OBU
            reject(invalid);
            invalid = w.packet;
            invalid[4] |= 0x20; // non-Main profile
            reject(invalid);
            w.make(false);
            av1::Picture p(w.packet, k.seq, false);
            VALID(p.p.loop_filter.ref_deltas[2] == -3 && p.p.order_hint == UINT(w.order));
            reject(w.packet, false); // missing reference
        }
        reject(Bytes{0x12, 0, 0x0a, 128, 128, 128, 128, 128, 128, 128, 128, 0});
        puts("AV1 parser tests passed");
        return 0;
    } catch (const std::exception &e) {
        fprintf(stderr, "%s\n", e.what());
        return 1;
    }
}
