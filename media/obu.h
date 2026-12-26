// AV1 Main, 8/10-bit 4:2:0, one operating point, low-delay IP, uniform tiles.
// D3D12 produces the tile payload. Serialize the driver's post-encode
// parameters into the matching sequence and frame OBUs.
struct Bits {
    Bytes out;
    UINT offset = 0;
    void put(UINT n, uint64_t v) {
        while (n--) {
            if (!offset)
                out.push_back(0);
            out.back() |= ((v >> n) & 1) << (7 - offset);
            offset = (offset + 1) % 8;
        }
    }
    void flag(bool b) { put(1, b); }
    void delta(int64_t v) {
        flag(v != 0);
        if (v)
            put(7, v);
    }
    void obu(Bytes &dest, UINT type, const uint8_t *payload = nullptr, size_t length = 0) {
        dest.push_back((type << 3) | 2);
        size_t count = out.size() + length;
        do {
            dest.push_back((count & 127) | (count > 127 ? 128 : 0));
            count >>= 7;
        } while (count);
        dest.insert(dest.end(), out.begin(), out.end());
        if (length)
            dest.insert(dest.end(), payload, payload + length);
    }
};
void pack(const D3D12_VIDEO_ENCODER_AV1_PICTURE_CONTROL_CODEC_DATA &pic, const Values &v, const uint8_t *data,
          size_t n, bool key, UINT contextTile) {
    packet = {0x12, 0}; // temporal delimiter
    if (key) {
        Bits b;
        b.put(5, 0); // profile, still picture and reduced header
        b.put(7, 0); // timing, initial display delay, one operating point
        b.put(12, 0);
        b.put(5, avLevel.Level);
        if (avLevel.Level > 7)
            b.flag(avLevel.Tier != 0);
        const UINT x = std::bit_width(res.Width - 1), y = std::bit_width(res.Height - 1);
        b.put(4, x - 1);
        b.put(4, y - 1);
        b.put(x, res.Width - 1);
        b.put(y, res.Height - 1);
        b.flag(false); // frame ids
        b.put(3, 0);   // 64 x 64 superblocks, filter intra and intra edge off
        b.put(4, 0);
        b.flag(order);
        if (order)
            b.put(2, 0); // no joint compound or reference MVs
        b.put(2, 0);     // no screen tools or integer MV syntax
        if (order)
            b.put(3, 7);
        b.flag(false);
        b.flag(cdef);
        b.flag(false);
        b.flag(color != SDR8);             // high_bitdepth, Main profile
        b.flag(false);                     // monochrome
        b.flag(true);                      // explicit color description
        b.put(8, color == HDR10 ? 9 : 1);  // BT.2020 or BT.709
        b.put(8, color == HDR10 ? 16 : 1); // ST 2084 PQ or BT.709
        b.put(8, color == HDR10 ? 9 : 1);  // non-constant luminance
        b.put(5, 0);                       // limited, chroma position, separate UV delta, film grain
        b.flag(true);                      // trailing bits
        b.obu(packet, 1);
    }
    Bits b;
    b.flag(false);
    b.put(2, pic.FrameType);
    b.flag(true);
    if (!key)
        b.flag(false); // error resilience
    b.put(2, 0);       // disable CDF update, override size
    if (order)
        b.put(8, pic.OrderHint);
    if (!key) {
        b.put(3, pic.PrimaryRefFrame);
        b.put(8, pic.RefreshFrameFlags);
        if (order)
            b.flag(false);
        for (auto idx : pic.ReferenceIndices)
            b.put(3, idx);
    }
    b.flag(false); // render at frame dimensions
    if (!key) {
        b.flag(false);
        b.flag(true);
        b.flag(false);
    } // standard precision, switchable filter, simple motion
    b.flag(false); // update frame-end CDF
    b.flag(true);  // uniform tiles
    // Minimum legal column and row counts, so the first increment is zero.
    if (((res.Width + 63) / 64) > tiles.ColCount)
        b.flag(false);
    if (((res.Height + 63) / 64) > tiles.RowCount)
        b.flag(false);
    if (logCols + logRows) {
        b.put(logCols + logRows, contextTile);
        b.put(2, 3);
    }

    auto &q = v.Quantization;
    VALID(q.BaseQIndex && !q.UsingQMatrix && !v.SegmentationConfig.NumSegments);
    b.put(8, q.BaseQIndex);
    b.delta(q.YDCDeltaQ);
    b.delta(q.UDCDeltaQ);
    b.delta(q.UACDeltaQ);
    b.put(2, 0); // qmatrix and segmentation
    b.flag(v.QuantizationDelta.DeltaQPresent);
    if (v.QuantizationDelta.DeltaQPresent) {
        b.put(2, v.QuantizationDelta.DeltaQRes);
        b.flag(false);
    }
    auto &f = v.LoopFilter;
    b.put(6, f.LoopFilterLevel[0]);
    b.put(6, f.LoopFilterLevel[1]);
    if (f.LoopFilterLevel[0] || f.LoopFilterLevel[1]) {
        b.put(6, f.LoopFilterLevelU);
        b.put(6, f.LoopFilterLevelV);
    }
    b.put(3, f.LoopFilterSharpnessLevel);
    b.flag(f.LoopFilterDeltaEnabled);
    if (f.LoopFilterDeltaEnabled) {
        b.flag(f.UpdateRefDelta || f.UpdateModeDelta);
        if (f.UpdateRefDelta || f.UpdateModeDelta) {
            for (auto d : f.RefDeltas) {
                b.flag(true);
                b.put(7, d);
            }
            for (auto d : f.ModeDeltas) {
                b.flag(true);
                b.put(7, d);
            }
        }
    }
    if (cdef) {
        auto &f = v.CDEF;
        VALID(f.CdefBits <= 3);
        b.put(2, f.CdefDampingMinus3);
        b.put(2, f.CdefBits);
        for (UINT i = 0; i < (1u << f.CdefBits); i++) {
            b.put(4, f.CdefYPriStrength[i]);
            b.put(2, f.CdefYSecStrength[i]);
            b.put(4, f.CdefUVPriStrength[i]);
            b.put(2, f.CdefUVSecStrength[i]);
        }
    }
    b.flag(pic.TxMode == D3D12_VIDEO_ENCODER_AV1_TX_MODE_SELECT);
    if (!key)
        b.flag(false); // single reference
    b.flag(false);     // full transform set
    if (!key)
        b.put(7, 0); // global motion identity
    b.obu(packet, 6, data, n);
}
