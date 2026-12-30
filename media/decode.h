#pragma once
// BitWave sends Annex B, one picture per packet, one slice and no B frames.
// Accept parameter sets only with an independently decodable refresh.
inline bool h26xUnit(const AVPacket &pkt, bool hevc, bool key) {
    unsigned count=0, zeros=0;
    bool sps=false, pps=false, vps=!hevc, picture=false;
    for (int i=0; i<pkt.size; ++i) {
        const auto b=pkt.data[i];
        if (!b) { ++zeros; continue; }
        if (b!=1 || zeros<2) {
            if (!count) return false;
            zeros=0;
            continue;
        }
        zeros=0;
        if (++count>32 || i+(hevc ? 3 : 2)>=pkt.size) return false;
        const auto header=pkt.data[++i];
        if (header&128) return false;
        if (hevc && ((header&1) || pkt.data[++i]!=1)) return false;
        const int type=hevc ? header>>1 : header&31;
        if (hevc && type==32) {
            if (!key || vps || picture) return false;
            vps=true;
        } else if (type==(hevc ? 33 : 7)) {
            if (!key || !vps || sps || picture) return false;
            sps=true;
        } else if (type==(hevc ? 34 : 8)) {
            if (!key || !sps || pps || picture) return false;
            pps=true;
        } else if (hevc ? (type==35 || type==39 || type==40) : (type==6 || type==9)) {
            continue;
        } else {
            const bool idr=hevc ? (type==19 || type==20) : type==5;
            if (picture || (key ? !idr : type!=1 && !(hevc && type==0))) return false;
            picture=true;
        }
    }
    return picture && (!key || (sps && pps && vps));
}
struct Decoder : DeviceUser {
    UINT kind = 0;
    std::shared_ptr<WaitCache> waits = std::make_shared<WaitCache>();
    ff::Codec codec;
    std::unique_ptr<cpu963::Decoder> cpu;
    cpu963::UploadFrame upload;
    bool forceCpu = false;
    bool softwareFrames = false;
    struct Slot {
        Compute display;
        ff::Packet packet;
        ff::Image image;
        UINT w = 0, h = 0, color = 0;
        bool key = false, high = false;
    } slots[Depth];
    av1_buffers::DisplayRing<Depth> ring;
    av1_buffers::HdrOutput hdrOutput;
    UINT width = 0, height = 0, color = SDR8;

    static AVPixelFormat choose(AVCodecContext *ctx, const AVPixelFormat *formats) {
        auto &d = *static_cast<Decoder *>(ctx->opaque);
        if (ctx->width != (int)d.width || ctx->height != (int)d.height ||
            ctx->profile != (d.kind == vp::VP9 ? AV_PROFILE_VP9_0 : d.kind == 0 ? AV_PROFILE_AV1_MAIN : d.kind == 1 ? AV_PROFILE_H264_HIGH :
                d.color == SDR8 ? AV_PROFILE_HEVC_MAIN : AV_PROFILE_HEVC_MAIN_10) ||
            ctx->sw_pix_fmt != (d.color == SDR8 ? AV_PIX_FMT_YUV420P : AV_PIX_FMT_YUV420P10LE))
            return AV_PIX_FMT_NONE;
        for (; *formats != AV_PIX_FMT_NONE; ++formats)
            if (*formats == AV_PIX_FMT_D3D12) return *formats;
        return AV_PIX_FMT_NONE;
    }
    void open(bool software = false) {
        if (software) {
            static constexpr const char *names[]={"","h264","hevc","vp8","vp9"};
            VALID(kind && kind<=vp::VP9);
            auto dec=avcodec_find_decoder_by_name(names[kind]);
            VALID(dec);
            codec.reset(avcodec_alloc_context3(dec));
            VALID(codec);
            codec->thread_count=cpu963::threads();
            codec->thread_type=FF_THREAD_SLICE;
        } else {
            codec = ff::context(kind, false);
            codec->get_format = choose;
        }
        codec->opaque = this;
        codec->max_pixels = software || kind>=vp::VP8 ? 4096*1088 : 8192*4320;
        codec->err_recognition = AV_EF_EXPLODE | AV_EF_BITSTREAM | AV_EF_BUFFER;
        ff::check(avcodec_open2(codec.get(), codec->codec, nullptr));
    }
    void setHdr(bool enabled) {
        hdrOutput.enabled = enabled;
        if (!enabled)
            for (UINT i = ring.queued; i < Depth; ++i)
                slots[ring.index(i)].display.dropHdr();
    }
    Point pending() const {
        for (auto &s : slots)
            if (auto p = s.display.cmd.pending(); p.value) return p;
        return {};
    }
    Point completion() const { return slots[ring.index()].display.cmd.point(); }

    // Decode the next unit only after the previous display fence. FFmpeg may
    // use that very same texture as a reference on its private decode queue.
    AVFrame *receive(Slot &job) {
        auto ctx = codec.get();
        job.image.reset(av_frame_alloc());
        VALID(job.image);
        ff::check(avcodec_send_packet(ctx, job.packet.get()));
        auto f = job.image.get();
        ff::check(avcodec_receive_frame(ctx, f));
        VALID(f->data[0] &&
              f->width == (int)width && f->height == (int)height &&
              !!(f->flags & AV_FRAME_FLAG_KEY) == job.key &&
              !(f->flags & AV_FRAME_FLAG_CORRUPT) && !f->decode_error_flags);
        if (kind>=vp::VP8) {
            VALID(f->color_range != AVCOL_RANGE_JPEG);
            if (kind==vp::VP9) VALID(ctx->profile==AV_PROFILE_VP9_0 && f->colorspace==AVCOL_SPC_BT709);
            return f;
        }
        if (softwareFrames) VALID(ctx->profile==(kind==1 ? AV_PROFILE_H264_HIGH : AV_PROFILE_HEVC_MAIN));
        VALID(f->color_range == AVCOL_RANGE_MPEG &&
              f->color_primaries == (color == HDR10 ? AVCOL_PRI_BT2020 : AVCOL_PRI_BT709) &&
              f->color_trc == (color == HDR10 ? AVCOL_TRC_SMPTE2084 : AVCOL_TRC_BT709) &&
              f->colorspace == (color == HDR10 ? AVCOL_SPC_BT2020_NCL : AVCOL_SPC_BT709));
        return f;
    }
    void start(Slot &job) {
        width = (job.w + 63) & ~63u;
        height = (job.h + 15) & ~15u;
        color = job.color;
        const bool canUpload=cpu963::allowed(width,height,color) && job.h<=1080;
        if (kind) {
            if (job.key && (!codec || (softwareFrames && !canUpload))) {
                softwareFrames = kind==vp::VP8 || (kind==vp::VP9 && !vp::hardware(width,height));
                if (!softwareFrames) {
                    try { open(); } catch (...) {
                        if (!canUpload || media71::lost.load()) throw;
                        softwareFrames=true;
                    }
                }
                if (softwareFrames) open(true);
            }
            VALID(!softwareFrames || canUpload);
        } else if (job.key) {
            const bool software = forceCpu || (!kind && !oz_rates18(width,height,color,0));
            if (software) {
                VALID(cpu963::allowed(width,height,color) && job.h<=1080);
                if (!cpu) cpu = std::make_unique<cpu963::Decoder>();
                codec.reset();
            } else {
                cpu.reset();
                if (!codec) open();
            }
        }
        VALID(cpu || codec);
        AVD3D12VAFrame *surface = nullptr;
        ID3D12Resource *nv = nullptr;
        if (cpu) {
            VALID(color == SDR8 && job.h<=1080);
            nv = cpu->decode(*job.packet,width,height,job.key);
            job.packet.reset();
        } else {
            AVFrame *f;
            try {
                f=receive(job);
            } catch (...) {
                if (!kind || softwareFrames || !job.key || !canUpload || media71::lost.load()) throw;
                softwareFrames=true;
                open(true);
                f=receive(job);
            }
            job.packet.reset();
            if (softwareFrames) {
                VALID(f->format==AV_PIX_FMT_YUV420P && f->data[1] && f->data[2] &&
                      f->linesize[0]>=(int)width && f->linesize[1]>=(int)width/2 && f->linesize[2]>=(int)width/2);
                nv=upload.upload(width,height,f->data,f->linesize);
            } else {
                VALID(f->format==AV_PIX_FMT_D3D12 && f->hw_frames_ctx);
                surface=reinterpret_cast<AVD3D12VAFrame *>(f->data[0]);
                nv=surface->texture;
            }
        }
        VALID(nv && nv->GetDesc().Format == videoFormat(color) && nv->GetDesc().DepthOrArraySize == 1);
        auto &display = job.display;
        if (!display.root)
            display.setup(media_cs::Kernel::Display, slots[0].display.root ? &slots[0].display : nullptr);
        display.view(nv, color ? DXGI_FORMAT_R16_UNORM : DXGI_FORMAT_R8_UNORM, 0);
        display.view(nv, color ? DXGI_FORMAT_R16G16_UNORM : DXGI_FORMAT_R8G8_UNORM, 1);
        display.resize(job.w, job.h, job.high);
        if (job.high && !display.hdr) hdrOutput.defer(GetTickCount64());
        auto &c = display.cmd;
        if (surface) CHECK(c.queue->Wait(surface->sync_ctx.fence, surface->sync_ctx.fence_value));
        c.begin();
        if (cpu) cpu->transfer.copy(c,nv,true);
        if (softwareFrames) upload.transfer.copy(c,nv,true);
        constexpr auto common = D3D12_RESOURCE_STATE_COMMON;
        constexpr auto uav = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        constexpr auto srv = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        c.transition(nv, common, srv);
        c.transition(display.image.Get(), common, uav);
        if (display.hdr) c.transition(display.hdr.Get(), common, uav);
        display.dispatch(job.w, job.h, width, height, 0, display.hdr ? 1u : 0u, 0, color);
        if (display.hdr) c.transition(display.hdr.Get(), uav, common);
        c.transition(display.image.Get(), uav, common);
        c.transition(nv, srv, common);
        c.submit();
    }
    int pop(ID3D12Resource **result, ID3D12Resource **hdr) {
        VALID(ring.queued);
        auto &job = slots[ring.index()];
        if (!completion().complete()) return 0;
        VALID(!media71::lost.load());
        job.image.reset();
        Tex image = job.display.image, high = job.display.hdr;
        if (job.color == HDR10 && !high) ++media71::sdrOnly;
        if (!hdrOutput.enabled) job.display.dropHdr();
        ring.pop();
        if (ring.queued) start(slots[ring.index()]);
        *result = image.Detach();
        *hdr = high.Detach();
        return 1;
    }
    int push(const uint8_t *src, int n, int key, UINT w, UINT h, UINT mode) {
        VALID(!media71::lost.load() && src && n > 0 && n <= 2500000 && mode <= HDR10);
        VALID(w >= 16 && h >= 16 && w <= 8192 && h <= 8192 && w * h <= 8192 * 4320 &&
              !(w % 2) && !(h % 2));
        if (ring.queued == Depth) { ++pressure; return 0; }
        if (ring.trim(vram::underPressure()))
            for (UINT i = 2; i < Depth; ++i)
                if (slots[i].display.image) { slots[i].display.dropOutputs(); ++vram::shrinks; }
        auto &job = slots[ring.index(ring.queued)];
        job.packet.reset(av_packet_alloc());
        VALID(job.packet);
        ff::check(av_new_packet(job.packet.get(), n));
        memcpy(job.packet->data, src, n);
        VALID(ff::supports(kind, mode));
        if (kind>=vp::VP8) {
            VALID(vp::validSize(w,h) && n>=3);
            if (kind==vp::VP8) {
                VALID((src[0]&0x10) && !(src[0]&0x08) && ((src[0]&1)==0)==!!key);
                if (key) VALID(n>=10 && src[3]==0x9d && src[4]==1 && src[5]==0x2a);
            } else {
                // VP9 profile 0, visible frame, no show-existing-frame.
                VALID((src[0]&0xfa)==0x82 && ((src[0]&4)==0)==!!key);
                if (key) VALID(n>=4 && src[1]==0x49 && src[2]==0x83 && src[3]==0x42);
            }
        } else VALID(kind ? h26xUnit(*job.packet, kind == 2, key != 0) : bw_av1_unit(job.packet.get(), key));
        job.w = w;
        job.h = h;
        job.color = mode;
        job.key = key != 0;
        job.high = hdrOutput.requested(mode == HDR10, GetTickCount64());
        if (!ring.queued) start(job);
        ++ring.queued;
        return 1;
    }
};
API int bw_decoder_software(const Decoder *d) {
    return d && (d->cpu || d->softwareFrames);
}
API int bw_vpx_software(const Decoder *d) {
    return d && d->kind>=vp::VP8 && d->softwareFrames;
}
API Decoder *bw_h26x_decoder(UINT kind) {
    if (!kind || !ff::supports(kind,SDR8)) return nullptr;
    try {
        auto d = std::make_unique<Decoder>();
        d->kind = kind;
        return d.release();
    } catch (...) { return nullptr; }
}
API Decoder *oz_decoder() {
    try {
        auto d = std::make_unique<Decoder>();
        if (oz_rates18(1920,1080,SDR8,0)) d->open();
        return d.release();
    } catch (...) { return nullptr; }
}
API Decoder *bw_cpu_decoder963() {
    try {
        auto d = std::make_unique<Decoder>();
        d->forceCpu = true;
        return d.release();
    } catch (...) {
        return nullptr;
    }
}
API void oz_drop_decoder(Decoder *d) { retire(d); }
API void oz_hdr71(Decoder *d, UINT enabled) {
    if (d && !media71::lost.load())
        d->setHdr(enabled != 0);
}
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
    Point p = decoder ? d->completion() : e->completion();
    return p.arm(wake, context, decoder ? d->waits : e->waits);
}
// Diagnostic readback on the decoder's display queue. Enqueue before
// the ring slot is reused. Keep both resources alive through cancellation.
struct BenchmarkPatches : DeviceUser {
    static constexpr UINT side = 8, pitch = 256, stride = side * pitch;
    Graphics c;
    Tex cpu, source;
    UINT count = 0, pixelSize = 4;
    Point pending() const { return c.pending(); }
    void begin(ID3D12Resource *tex, const UINT *xy, UINT n) {
        VALID(tex && xy && n > 0 && n <= 1024);
        count = n;
        source = tex;
        const auto info = tex->GetDesc();
        if (info.Format == DXGI_FORMAT_R16G16B16A16_FLOAT) pixelSize = 8;
        VALID((pixelSize == 8 || info.Format == DXGI_FORMAT_R8G8B8A8_UNORM) &&
              info.Width >= side && info.Height >= side);
        for (UINT i = 0; i < count; ++i)
            VALID(xy[2*i] <= info.Width - side && xy[2*i+1] <= info.Height - side);
        c.create(D3D12_COMMAND_LIST_TYPE_DIRECT, displayQueue);
        cpu = buffer(stride * count, true);
        D3D12_TEXTURE_COPY_LOCATION src = {tex, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX};
        D3D12_TEXTURE_COPY_LOCATION dst = {cpu.Get(), D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT};
        c.begin();
        for (UINT i = 0; i < count; ++i) {
            const UINT x = xy[2*i], y = xy[2*i+1];
            dst.PlacedFootprint = {i*stride, {info.Format, side, side, 1, pitch}};
            D3D12_BOX box = {x, y, 0, x+side, y+side, 1};
            c.list->CopyTextureRegion(&dst, 0, 0, 0, &src, &box);
        }
        c.submit();
    }
    void read(uint8_t *rgba, UINT capacity) {
        VALID(rgba && capacity >= count * side * side * pixelSize);
        Read val(cpu.Get(), stride * count);
        for (UINT row = 0; row < side * count; ++row)
            memcpy(rgba + row * side * pixelSize, val.ptr + row * pitch, side * pixelSize);
    }
};
API BenchmarkPatches *oz_benchmark_begin898(ID3D12Resource *tex, const UINT *xy, UINT n) {
    try {
        auto job = std::make_unique<BenchmarkPatches>();
        job->begin(tex, xy, n);
        return job.release();
    } catch (...) { return nullptr; }
}
API int oz_benchmark_poll898(BenchmarkPatches *job, uint8_t *rgba, UINT capacity) {
    try {
        VALID(job);
        if (!job->c.point().complete())
            return 0;
        VALID(!media71::lost.load());
        job->read(rgba, capacity);
        return 1;
    } catch (...) { return -1; }
}
API void oz_benchmark_drop898(BenchmarkPatches *job) {
    if (job)
        retire(job);
}
// Compatibility for earlier diagnostic clients, called after the timer.
API int oz_benchmark_patches(ID3D12Resource *tex, const UINT *xy, UINT count,
                             uint8_t *rgba, UINT capacity) {
    try {
        VALID(rgba && count <= 576 && capacity >= count * 8 * 8 * 4);
        BenchmarkPatches job;
        job.begin(tex, xy, count);
        if (!job.c.point().complete()) {
            ++blocking;
            CHECK(job.c.fence->SetEventOnCompletion(job.c.tick, nullptr));
        }
        job.read(rgba, capacity);
        return 1;
    } catch (...) {
        return 0;
    }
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
