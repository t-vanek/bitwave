#pragma once
#include <dxva.h>
#include <span>

// Low-overhead AV1 bitstream emitted by obu.h. One complete temporal unit
// per network frame. Unsupported tools are rejected before submitting to DXVA.
namespace av1 {
using View = std::span<const uint8_t>;
constexpr UINT MaxPacket = 2500000;
struct Reader {
    View data;
    size_t pos = 0;
    UINT bits(UINT n) {
        VALID(n <= 32 && pos + n <= data.size() * 8);
        UINT value = 0;
        while (n--) {
            value = (value << 1) | ((data[pos / 8] >> (7 - pos % 8)) & 1);
            ++pos;
        }
        return value;
    }
    bool bit() { return bits(1) != 0; }
    void zero(UINT n) { VALID(bits(n) == 0); }
    CHAR signed7() { return static_cast<CHAR>(int(bits(7) ^ 64) - 64); }
    CHAR delta() { return bit() ? signed7() : 0; }
    View aligned() {
        zero((8 - pos % 8) % 8);
        return data.subspan(pos / 8);
    }
};
inline View take(View &input, size_t count) {
    VALID(count <= input.size());
    auto bytes = input.first(count);
    input = input.subspan(count);
    return bytes;
}
inline View obu(View &input, UINT type) {
    VALID(take(input, 1)[0] == ((type << 3) | 2)); // size present, no extension
    uint64_t size = 0;
    for (UINT shift = 0; shift < 56; shift += 7) {
        auto b = take(input, 1)[0];
        size |= uint64_t(b & 127) << shift;
        if (!(b & 128)) {
            VALID(size <= input.size());
            return take(input, size);
        }
    }
    throw std::runtime_error("invalid AV1 leb128");
}

struct Sequence {
    UINT w = 0, h = 0, color = SDR8;
    bool order = false, cdef = false;
    CHAR refs[8] = {1, 0, 0, 0, -1, 0, -1, -1};
    CHAR modes[2] = {};
    void parse(Reader r) {
        r.zero(24); // main, full header, no timing, one operating point
        const UINT level = r.bits(5);
        if (level > 7)
            r.bit();
        const UINT x = r.bits(4) + 1, y = r.bits(4) + 1;
        w = r.bits(x) + 1;
        h = r.bits(y) + 1;
        VALID(w >= 64 && w <= 8192 && h >= 16 && h <= 8192 && !(w % 64) && !(h % 16) && w * h <= 8192 * 4352);
        r.zero(8); // frame ids, 128x128 blocks, intra and compound tools
        order = r.bit();
        if (order)
            r.zero(2);
        r.zero(2);
        if (order)
            VALID(r.bits(3) == 7);
        r.zero(1);
        cdef = r.bit();
        r.zero(1); // restoration
        const bool ten = r.bit();
        r.zero(1); // monochrome
        VALID(r.bit());
        const UINT description = r.bits(24);
        VALID(description == 0x010101 || (ten && description == 0x091009));
        color = description == 0x091009 ? HDR10 : ten ? SDR10 : SDR8;
        r.zero(5);
        VALID(r.bit() && r.aligned().empty());
    }
};
struct Picture {
    Sequence seq;
    DXVA_PicParams_AV1 p = {};
    DXVA_Tile_AV1 tiles[8] = {};
    View payload[8] = {};
    UINT count = 0, bytes = 0, sizeBytes = 0;
    bool key;
    void grid(Reader &r) {
        VALID(r.bit()); // uniform spacing, minimum legal tile count
        UINT sx = (seq.w + 63) / 64, sy = (seq.h + 63) / 64, cols = 1, rows = 1, log = 0;
        while (64 * cols < sx) {
            cols *= 2;
            ++log;
        }
        while (2304 * cols * rows < sx * sy) {
            rows *= 2;
            ++log;
        }
        if (sx > cols)
            r.zero(1);
        if (sy > rows)
            r.zero(1);
        count = cols * rows;
        VALID(count <= std::size(tiles));
        auto &t = p.tiles;
        t.cols = UCHAR(cols);
        t.rows = UCHAR(rows);
        auto split = [](USHORT *lengths, UINT total, UINT n) {
            UINT step = (total + n - 1) / n;
            for (UINT i = 0; i < n; ++i) {
                VALID(i * step < total);
                lengths[i] = USHORT(std::min(step, total - i * step));
            }
        };
        split(t.widths, sx, cols);
        split(t.heights, sy, rows);
        if (log) {
            t.context_update_id = USHORT(r.bits(log));
            VALID(t.context_update_id < count);
            sizeBytes = r.bits(2) + 1;
        }
    }
    void filters(Reader &r) {
        auto &q = p.quantization;
        q.base_qindex = UCHAR(r.bits(8));
        VALID(q.base_qindex > 0);
        q.y_dc_delta_q = r.delta();
        q.u_dc_delta_q = q.v_dc_delta_q = r.delta();
        q.u_ac_delta_q = q.v_ac_delta_q = r.delta();
        r.zero(2); // no matrices or segmentation
        q.qm_y = q.qm_u = q.qm_v = 255;
        q.delta_q_present = r.bit();
        if (q.delta_q_present) {
            q.delta_q_res = r.bits(2);
            r.zero(1);
        }
        auto &lf = p.loop_filter;
        for (auto &level : lf.filter_level)
            level = UCHAR(r.bits(6));
        if (lf.filter_level[0] || lf.filter_level[1]) {
            lf.filter_level_u = UCHAR(r.bits(6));
            lf.filter_level_v = UCHAR(r.bits(6));
        }
        lf.sharpness_level = UCHAR(r.bits(3));
        lf.mode_ref_delta_enabled = r.bit();
        if (lf.mode_ref_delta_enabled && r.bit()) {
            lf.mode_ref_delta_update = 1;
            for (auto &d : seq.refs)
                if (r.bit())
                    d = r.signed7();
            for (auto &d : seq.modes)
                if (r.bit())
                    d = r.signed7();
        }
        memcpy(lf.ref_deltas, seq.refs, sizeof seq.refs);
        memcpy(lf.mode_deltas, seq.modes, sizeof seq.modes);
        if (seq.cdef) {
            auto &c = p.cdef;
            c.damping = r.bits(2);
            c.bits = r.bits(2);
            for (UINT i = 0; i < (1u << c.bits); ++i) {
                c.y_strengths[i].primary = r.bits(4);
                c.y_strengths[i].secondary = r.bits(2);
                c.uv_strengths[i].primary = r.bits(4);
                c.uv_strengths[i].secondary = r.bits(2);
            }
        }
    }
    void group(View data) {
        if (count > 1)
            VALID(take(data, 1)[0] == 0); // whole group, byte aligned
        for (UINT i = 0; i < count; ++i) {
            uint64_t len = data.size();
            if (i + 1 < count) {
                len = 1;
                for (UINT j = 0; j < sizeBytes; ++j)
                    len += uint64_t(take(data, 1)[0]) << (j * 8);
            }
            VALID(len > 0 && len <= data.size());
            payload[i] = take(data, len);
            tiles[i] = {bytes, UINT(len), USHORT(i / p.tiles.cols), USHORT(i % p.tiles.cols), 0, 0xff, 0};
            bytes += UINT(len);
        }
        VALID(data.empty());
    }
    Picture(View input, const Sequence &previous, bool expectedKey) : key(expectedKey) {
        VALID(input.size() <= MaxPacket && obu(input, 2).empty());
        if (key)
            seq.parse({obu(input, 1)});
        else {
            VALID(previous.w);
            seq = previous;
        }
        Reader r{obu(input, 6)};
        VALID(input.empty());
        r.zero(1); // show_existing_frame
        VALID(r.bits(2) == (key ? 0 : 1) && r.bit());
        if (!key)
            r.zero(1);
        r.zero(2); // CDF updates on, sequence dimensions
        p.width = p.max_width = seq.w;
        p.height = p.max_height = seq.h;
        p.superres_denom = 8;
        p.bitdepth = seq.color == SDR8 ? 8 : 10;
        p.coding.cdef = seq.cdef;
        p.coding.integer_mv = key;
        p.coding.reference_frame_update = 1;
        p.format.frame_type = key ? 0 : 1;
        p.format.show_frame = 1;
        p.format.showable_frame = !key;
        p.format.subsampling_x = p.format.subsampling_y = 1;
        p.primary_ref_frame = key ? 7 : 0;
        if (seq.order) {
            p.order_hint_bits = 8;
            p.order_hint = UCHAR(r.bits(8));
        }
        if (!key) {
            VALID(r.bits(3) == 0 && r.bits(8) == 1); // primary LAST, refresh slot 0
            if (seq.order)
                r.zero(1);
            r.zero(21); // all seven references address slot 0
        }
        for (auto &ref : p.frame_refs) {
            ref.Index = key ? 0xff : 0;
            ref.width = seq.w;
            ref.height = seq.h;
            ref.wmmat[2] = ref.wmmat[5] = 1 << 16;
        }
        memset(p.RefFrameMapTextureIndex, 0xff, sizeof p.RefFrameMapTextureIndex);
        r.zero(1); // render dimensions
        if (!key) {
            VALID(r.bits(3) == 2);
            p.interp_filter = 4; // switchable
        }
        r.zero(1);
        grid(r);
        filters(r);
        p.coding.tx_mode = r.bit() ? 2 : 1;
        if (!key)
            r.zero(1);
        r.zero(1);
        if (!key)
            r.zero(7); // identity global motion
        group(r.aligned());
    }
};
} // namespace av1
