#pragma once
#include "parser.h"

struct Decoder : DeviceUser {
    ComPtr<ID3D12VideoDevice> vd;
    ComPtr<ID3D12VideoDecoder> codec;
    ComPtr<ID3D12VideoDecoderHeap> heap;
    ComPtr<ID3D12QueryHeap> query;
    Commands<ID3D12VideoDecodeCommandList> dec;
    struct Slot {
        Compute display;
        Tex upload, stream, stats, output;
        UINT streamCapacity = 0;
        uint8_t *dst = nullptr;
        const D3D12_QUERY_DATA_VIDEO_DECODE_STATISTICS *status = nullptr;
    } slots[Depth];
    UINT64 head = 0, tail = 0;
    Graphics transfer;
    Tex refs[3];
    Point pending() const {
        for (auto &s : slots)
            if (auto p = s.display.cmd.pending(); p.value)
                return p;
        if (auto p = dec.pending(); p.value)
            return p;
        return transfer.pending();
    }
    av1::Sequence sequence;
    UINT color = SDR8;
    UINT width = 0, height = 0, report = 0;
    bool separate = false, array = false;
    UCHAR last = 0;
    static constexpr auto common = D3D12_RESOURCE_STATE_COMMON;
    static constexpr auto read = D3D12_RESOURCE_STATE_VIDEO_DECODE_READ;
    static constexpr auto write = D3D12_RESOURCE_STATE_VIDEO_DECODE_WRITE;

    auto support(UINT w, UINT h, UINT mode = SDR8, UINT fps = 0) {
        D3D12_FEATURE_DATA_VIDEO_DECODE_SUPPORT q = {};
        q.Configuration.DecodeProfile = D3D12_VIDEO_DECODE_PROFILE_AV1_PROFILE0;
        q.Width = w;
        q.Height = h;
        q.DecodeFormat = videoFormat(mode);
        q.FrameRate = {fps, 1};
        CHECK(vd->CheckFeatureSupport(D3D12_FEATURE_VIDEO_DECODE_SUPPORT, &q, sizeof q));
        VALID(q.SupportFlags & D3D12_VIDEO_DECODE_SUPPORT_FLAG_SUPPORTED);
        return q;
    }
    void open() {
        CHECK(device->QueryInterface(IID_PPV_ARGS(&vd)));
        support(1920, 1088, SDR8, 15);
    }
    void configure(UINT w, UINT h, UINT mode) {
        auto q = support(w, h, mode);
        color = mode;
        if (!codec) {
            D3D12_VIDEO_DECODER_DESC d = {0, q.Configuration};
            CHECK(vd->CreateVideoDecoder(&d, IID_PPV_ARGS(&codec)));
            dec.create(D3D12_COMMAND_LIST_TYPE_VIDEO_DECODE);

            transfer.create(D3D12_COMMAND_LIST_TYPE_COPY, nullptr, Upload);
            D3D12_QUERY_HEAP_DESC desc = {D3D12_QUERY_HEAP_TYPE_VIDEO_DECODE_STATISTICS, 1, 0};
            CHECK(device->CreateQueryHeap(&desc, IID_PPV_ARGS(&query)));
        }
        heap.Reset();
        D3D12_VIDEO_DECODER_HEAP_DESC hd = {0, q.Configuration, w, h, q.DecodeFormat, q.FrameRate, 0, 8};
        CHECK(vd->CreateVideoDecoderHeap(&hd, IID_PPV_ARGS(&heap)));
        separate =
            q.ConfigurationFlags & D3D12_VIDEO_DECODE_CONFIGURATION_FLAG_REFERENCE_ONLY_ALLOCATIONS_REQUIRED;
        array = q.DecodeTier == D3D12_VIDEO_DECODE_TIER_1;
        UINT th =
            q.ConfigurationFlags & D3D12_VIDEO_DECODE_CONFIGURATION_FLAG_HEIGHT_ALIGNMENT_MULTIPLE_32_REQUIRED
                ? (h + 31) & ~31u
                : h;
        auto flags = separate ? D3D12_RESOURCE_FLAG_VIDEO_DECODE_REFERENCE_ONLY |
                                    D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE
                              : D3D12_RESOURCE_FLAG_NONE;
        for (UINT i = 0; i < 3; i++)
            refs[i] = array && i ? refs[0] : texture(w, th, q.DecodeFormat, flags, array ? 3 : 1);
        for (auto &s : slots)
            s.output.Reset();
        width = w;
        height = h;
    }
    void fill(const av1::Picture &frame, Slot &job) {
        auto &upload = job.upload, &stream = job.stream;
        auto &streamCapacity = job.streamCapacity;
        if (!job.stats) {
            job.stats = buffer(sizeof(D3D12_QUERY_DATA_VIDEO_DECODE_STATISTICS), true);
            job.status = (const D3D12_QUERY_DATA_VIDEO_DECODE_STATISTICS *)mapped(job.stats.Get());
            job.display.setup("display", true, tail % Depth ? &slots[0].display : nullptr);
        }
        if ((separate || array) && !job.output) {
            auto d = refs[0]->GetDesc();
            job.output = texture(width, d.Height, d.Format);
        }
        UINT size = (frame.bytes + 127) & ~127u;
        if (size > streamCapacity) {
            auto next = std::max(65536u, std::bit_ceil(size));
            auto newStream = buffer(next);
            auto staging =
                resource(newStream->GetDesc(), D3D12_RESOURCE_STATE_GENERIC_READ, D3D12_HEAP_TYPE_UPLOAD);
            upload = std::move(staging);
            stream = std::move(newStream);
            job.dst = mapped(upload.Get(), true);
            streamCapacity = next;
        }
        auto dst = job.dst;
        for (UINT i = 0; i < frame.count; i++)
            memcpy(dst + frame.tiles[i].DataOffset, frame.payload[i].data(), frame.tiles[i].DataSize);
        memset(dst + frame.bytes, 0, size - frame.bytes);
        transfer.begin();
        transfer.list->CopyBufferRegion(stream.Get(), 0, upload.Get(), 0, size);
        transfer.submit();
        dec.after(transfer);
        if (tail)
            dec.after(slots[(tail - 1) % Depth].display.cmd);
    }
    void barrier(UINT index, D3D12_RESOURCE_STATES before, D3D12_RESOURCE_STATES after) {
        if (!array)
            dec.transition(refs[index].Get(), before, after);
        else
            for (UINT plane = 0; plane < 2; plane++)
                dec.transition(refs[0].Get(), before, after, index + plane * 3);
    }
    void submit(av1::Picture &frame, UCHAR current, Slot &job) {
        auto &stream = job.stream, &output = job.output, &stats = job.stats;
        auto &display = job.display;
        // The key stays in map entries 1..7. Only entry 0 is refreshed by P frames.
        auto &p = frame.p;
        p.CurrPicTextureIndex = current;
        if (!++report)
            ++report;
        p.StatusReportFeedbackNumber = report;
        ID3D12Resource *textures[8] = {};
        UINT sub[8] = {};
        if (array) {
            sub[1] = 1;
            sub[2] = 2;
        }
        if (!frame.key) {
            memset(p.RefFrameMapTextureIndex, 0, sizeof p.RefFrameMapTextureIndex);
            p.RefFrameMapTextureIndex[0] = last;
            textures[0] = refs[0].Get();
            textures[last] = refs[last].Get();
        }
        D3D12_VIDEO_DECODE_INPUT_STREAM_ARGUMENTS in = {};
        in.NumFrameArguments = 2;
        in.FrameArguments[0] = {D3D12_VIDEO_DECODE_ARGUMENT_TYPE_PICTURE_PARAMETERS, sizeof p, &p};
        in.FrameArguments[1] = {D3D12_VIDEO_DECODE_ARGUMENT_TYPE_SLICE_CONTROL,
                                UINT(frame.count * sizeof(frame.tiles[0])), frame.tiles};
        in.ReferenceFrames = {8, textures, sub, nullptr};
        in.CompressedBitstream = {stream.Get(), 0, frame.bytes};
        in.pHeap = heap.Get();
        D3D12_VIDEO_DECODE_OUTPUT_STREAM_ARGUMENTS out = {};
        out.pOutputTexture2D = separate ? output.Get() : refs[current].Get();
        out.OutputSubresource = separate ? 0 : sub[current];
        if (separate) {
            auto space = color == HDR10 ? DXGI_COLOR_SPACE_YCBCR_STUDIO_G2084_LEFT_P2020
                                        : DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709;
            out.ConversionArguments = {TRUE, refs[current].Get(), sub[current], space, space};
        }
        auto states = [&](bool start) {
            dec.transition(stream.Get(), start ? common : read, start ? read : common);
            for (UINT i = 0; i < 3; i++)
                if (textures[i])
                    barrier(i, start ? common : read, start ? read : common);
            barrier(current, start ? common : write, start ? write : common);
            if (separate)
                dec.transition(output.Get(), start ? common : write, start ? write : common);
        };
        dec.begin();
        states(true);
        dec.list->DecodeFrame(codec.Get(), &out, &in);
        constexpr auto type = D3D12_QUERY_TYPE_VIDEO_DECODE_STATISTICS;
        dec.list->EndQuery(query.Get(), type, 0);
        dec.list->ResolveQueryData(query.Get(), type, 0, 1, stats.Get(), 0);
        states(false);
        dec.submit();
        display.cmd.after(dec);
    }
    void render(UCHAR current, UINT w, UINT h, Slot &job) {
        auto &display = job.display;
        auto &output = job.output;
        auto nv = output ? output.Get() : refs[current].Get();
        display.view(nv, color ? DXGI_FORMAT_R16_UNORM : DXGI_FORMAT_R8_UNORM, 0);
        display.view(nv, color ? DXGI_FORMAT_R16G16_UNORM : DXGI_FORMAT_R8G8_UNORM, 1);
        display.resize(w, h, color == HDR10);
        auto &c = display.cmd;
        c.begin();
        // Only tier 1 without a separate output needs to extract the array slice.
        if (array && !separate) {
            c.transition(nv, common, D3D12_RESOURCE_STATE_COPY_DEST);
            for (UINT plane = 0; plane < 2; plane++) {
                D3D12_TEXTURE_COPY_LOCATION src = {refs[0].Get(), D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX};
                D3D12_TEXTURE_COPY_LOCATION dst = {nv, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX};
                src.SubresourceIndex = current + plane * 3;
                dst.SubresourceIndex = plane;
                c.transition(src.pResource, common, D3D12_RESOURCE_STATE_COPY_SOURCE, src.SubresourceIndex);
                c.list->CopyTextureRegion(&dst, 0, 0, 0, &src, nullptr);
                c.transition(src.pResource, D3D12_RESOURCE_STATE_COPY_SOURCE, common, src.SubresourceIndex);
            }
            c.transition(nv, D3D12_RESOURCE_STATE_COPY_DEST, common);
        }
        c.transition(nv, common, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        c.transition(display.image.Get(), common, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        if (display.hdr)
            c.transition(display.hdr.Get(), common, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        display.dispatch(w, h, width, height, 0, 0, 0, color);
        if (display.hdr)
            c.transition(display.hdr.Get(), D3D12_RESOURCE_STATE_UNORDERED_ACCESS, common);
        c.transition(display.image.Get(), D3D12_RESOURCE_STATE_UNORDERED_ACCESS, common);
        c.transition(nv, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, common);
        c.submit();
    }
    Point completion() const { return slots[head % Depth].display.cmd.point(); }
    int pop(ID3D12Resource **result, ID3D12Resource **hdr) {
        VALID(head < tail);
        auto &job = slots[head % Depth];
        auto end = completion();
        if (!end.complete())
            return 0;
        VALID(end.fence->GetCompletedValue() != UINT64_MAX);
        VALID(job.status->Status == D3D12_VIDEO_DECODE_STATUS_OK);
        *result = Tex(job.display.image).Detach();
        *hdr = Tex(job.display.hdr).Detach();
        ++head;
        return 1;
    }
    int push(const uint8_t *src, int n, int key, UINT w, UINT h, UINT expected) {
        VALID(src && n > 0);
        if (tail - head == Depth) {
            ++pressure;
            return 0;
        }
        auto &job = slots[tail % Depth];
        av1::Picture frame({src, size_t(n)}, sequence, key != 0);
        auto &s = frame.seq;
        VALID(w >= 16 && h >= 16 && w <= s.w && h <= s.h && !(w % 2) && !(h % 2) && s.w - w < 64 &&
              s.h - h < 16);
        VALID(s.color == expected);
        if (width != s.w || height != s.h || color != s.color) {
            VALID(frame.key);
            if (head != tail)
                return 0;
            configure(s.w, s.h, s.color);
        }
        UCHAR current = frame.key ? 0 : (last == 1 ? 2 : 1);
        fill(frame, job);
        submit(frame, current, job);
        render(current, w, h, job);
        ++tail;
        sequence = s;
        last = current;
        return 1;
    }
};
API Decoder *oz_decoder() {
    try {
        auto d = std::make_unique<Decoder>();
        d->open();
        return d.release();
    } catch (...) {
        return nullptr;
    }
}
API void oz_drop_decoder(Decoder *d) { retire(d); }
API int oz_input19(Decoder *d, const uint8_t *src, int n, int key, UINT w, UINT h, UINT mode) {
    try {
        return d->push(src, n, key, w, h, mode);
    } catch (...) {
        return -1;
    }
}
API int oz_output19(Decoder *d, ID3D12Resource **image, ID3D12Resource **hdr) {
    try {
        return d->pop(image, hdr);
    } catch (...) {
        return -1;
    }
}
// Event owns its fence and wake context, never a borrowed encoder/decoder.
API int oz_arm19(void *handle, int decoder, Wake wake, void *context) {
    auto d = static_cast<Decoder *>(handle);
    auto e = static_cast<Encoder *>(handle);
    Point p = decoder ? d->completion() : e->jobs[e->head % Depth].end;
    return p.arm(wake, context);
}
// Test diagnostics. Only a single selected pixel is copied to verify color.
API int oz_pixel(ID3D12Resource *tex, UINT x, UINT y, uint8_t *rgba) {
    try {
        VALID(tex && x < tex->GetDesc().Width && y < tex->GetDesc().Height);
        DeviceUser scope;
        Graphics c;
        c.create(D3D12_COMMAND_LIST_TYPE_DIRECT, displayQueue);
        auto format = tex->GetDesc().Format;
        VALID(format == DXGI_FORMAT_R8G8B8A8_UNORM || format == DXGI_FORMAT_R16G16B16A16_FLOAT);
#ifndef PROBE
        VALID(format == DXGI_FORMAT_R8G8B8A8_UNORM);
#endif
        UINT bytes = format == DXGI_FORMAT_R8G8B8A8_UNORM ? 4 : 8;
        Tex cpu = buffer(256, true);
        D3D12_TEXTURE_COPY_LOCATION src = {tex, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX};
        D3D12_TEXTURE_COPY_LOCATION dst = {cpu.Get(), D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT};
        dst.PlacedFootprint = {0, {format, 1, 1, 1, 256}};
        D3D12_BOX box = {x, y, 0, x + 1, y + 1, 1};
        c.begin();
        c.list->CopyTextureRegion(&dst, 0, 0, 0, &src, &box);
        c.submit();
        // Synchronous diagnostic only. Never called by screen sharing.
        if (!c.point().complete()) {
            ++blocking;
            CHECK(c.fence->SetEventOnCompletion(c.tick, nullptr));
        }
        Read val(cpu.Get(), bytes);
        memcpy(rgba, val.ptr, bytes);
        return 1;
    } catch (...) {
        return 0;
    }
}
