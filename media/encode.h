#pragma once
#include <avrt.h>
#include "vendor_encoder.h"
inline bool h26xUnit(const AVPacket &,bool,bool);
#pragma comment(lib, "avrt.lib")

// Register only the hardware submission thread, never the CPU codecs or
// the whole process. Failure to join MMCSS leaves normal scheduling intact.
struct CaptureScheduling {
    DWORD task = 0;
    HANDLE registration;
    explicit CaptureScheduling(bool hardware) noexcept
        : registration(hardware ? AvSetMmThreadCharacteristicsW(L"Capture", &task) : nullptr) {}
    CaptureScheduling(const CaptureScheduling &) = delete;
    ~CaptureScheduling() {
        if (registration) AvRevertMmThreadCharacteristics(registration);
    }
};
// FFmpeg signals its input fence after encoding. Give it a private fence,
// never the shared capture timeline (advancing that would release other frames).
struct Encoder : DeviceUser {
    // The encoder signals this private timeline too. Return a fence only
    // after FFmpeg releases the last input reference AND both signals finish.
    struct FencePool {
        std::mutex lock;
        ComPtr<ID3D12Fence> free[Depth];
        UINT count = 0;
        ComPtr<ID3D12Fence> take() {
            std::lock_guard guard(lock);
            return count ? std::move(free[--count]) : ComPtr<ID3D12Fence>{};
        }
    };
    struct Input {
        AVD3D12VAFrame view{};
        Picture picture;
        ComPtr<ID3D12Fence> fence;
        std::shared_ptr<FencePool> pool;
        ~Input() {
            if (!fence || !pool) return;
            const auto done = fence->GetCompletedValue();
            if (done != view.sync_ctx.fence_value || done >= UINT64_MAX - 2) return;
            std::lock_guard guard(pool->lock);
            if (pool->count < Depth) pool->free[pool->count++] = std::move(fence);
        }
    };
    struct Job {
        Picture picture;
        bool key = false;
        ff::Packet packet;
    } jobs[Depth];
    const UINT width, height, color, kind;
    ff::Codec codec;
    std::unique_ptr<vendor::Encoder> native;
    std::atomic<UINT> backend{vendor::Direct};
    const vendor::Mode modeKey;
    const UINT initialQuality;
    const bool nativeOnly;
    const bool automatic;
    std::unique_ptr<cpu963::Encoder> cpu;
    std::unique_ptr<vp::Encoder> vpx;
    std::shared_ptr<FencePool> fences = std::make_shared<FencePool>();
    std::shared_ptr<WaitCache> waits = std::make_shared<WaitCache>();
    ComPtr<ID3D12Fence> finished;
    ComPtr<ID3D12CommandQueue> sync;
    std::mutex lock;
    std::condition_variable changed;
    UINT64 head = 0, tail = 0;
    bool stop = false, failed = false;
    ff::Packet returned;
    std::thread worker;

    Encoder(UINT w, UINT h, UINT fps, UINT quality, UINT mode, bool probe = false, bool software = false, UINT type = 0, bool forceVendor = false, UINT preferred = UINT_MAX)
        : width(w), height(h), color(mode), kind(type),
          modeKey{device->GetAdapterLuid(),w,h,fps,mode,type}, initialQuality(quality), nativeOnly(forceVendor),
          automatic(!forceVendor && preferred==UINT_MAX) {
        VALID(ff::supports(kind, mode) && (!software || kind == 0));
        VALID(w >= 16 && h >= 16 && w <= 8192 && h <= 8192 && w * h <= 8192 * 4320 &&
              fps && fps <= 60 && quality >= 1 && quality <= 255 && mode <= HDR10);
        if (kind >= vp::VP8) {
            vpx = std::make_unique<vp::Encoder>(kind,w,h,fps,quality);
        } else if (software) {
            VALID(mode == SDR8 && !probe);
            cpu = std::make_unique<cpu963::Encoder>(w,h,fps,quality);
        } else {
            auto choice=automatic ? vendor::preference(modeKey) :
                (preferred==vendor::Direct ? vendor::UseDirect : vendor::UseVendor);
            if (forceVendor || (!probe && choice==vendor::UseVendor)) {
                try {
                    ComPtr<IDXGIAdapter1> gpu;
                    if (forceVendor || automatic || vendor::adapter(gpu)==preferred) openNative();
                } catch (...) { if (forceVendor) throw; }
            }
            if (!native) {
                try { openHardware(w,h,fps,quality); }
                catch (...) {
                    codec.reset();
                    openNative();
                }
            }
            if (!probe && !native && choice==vendor::Unknown && !vram::underPressure()) {
                try { openNative(); }
                catch (...) { if (automatic) vendor::preference(modeKey,vendor::UseDirect); }
            }
        }
        if (probe) return;
        if (cpu || vpx) backend=vendor::Cpu;
        else if (native && !codec) backend=native->backend;
        CHECK(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&finished)));
        if (!cpu && !vpx) {
            D3D12_COMMAND_QUEUE_DESC desc = {D3D12_COMMAND_LIST_TYPE_DIRECT};
            CHECK(device->CreateCommandQueue(&desc, IID_PPV_ARGS(&sync)));
        }
        worker = std::thread([this] { run(); });
        ++vram::encoders;
    }
    void openNative() {
        native=std::make_unique<vendor::Encoder>(kind,width,height,modeKey.fps,initialQuality,color);
    }
    void openHardware(UINT w, UINT h, UINT fps, UINT quality, bool preferSpeed = true) {
        codec = ff::context(kind, true);
        auto ctx = codec.get();
        ctx->width = w;
        ctx->height = h;
        ctx->pix_fmt = AV_PIX_FMT_D3D12;
        ctx->time_base = {1, (int)fps};
        ctx->framerate = {(int)fps, 1};
        ctx->gop_size = fps;
        ctx->max_b_frames = 0;
        // AV1 global_quality takes a full 8-bit qindex. The private qp
        // option is limited to 52, which is insufficient for high motion.
        if (!kind) ctx->global_quality = quality;
        else {
            ctx->profile = kind == 1 ? AV_PROFILE_H264_HIGH :
                (color == SDR8 ? AV_PROFILE_HEVC_MAIN : AV_PROFILE_HEVC_MAIN_10);
            ff::check(av_opt_set_int(ctx->priv_data, "qp", std::clamp((quality + 2) / 5, 1u, 51u), 0));
        }
        ff::describe(ctx, color);
        ctx->hw_frames_ctx = av_hwframe_ctx_alloc(ctx->hw_device_ctx);
        VALID(ctx->hw_frames_ctx);
        auto pool = reinterpret_cast<AVHWFramesContext *>(ctx->hw_frames_ctx->data);
        pool->format = ctx->pix_fmt;
        pool->sw_format = ff::format(color);
        pool->width = w;
        pool->height = h;
        ff::check(av_hwframe_ctx_init(ctx->hw_frames_ctx));
        ff::check(av_opt_set(ctx->priv_data, "rc_mode", "CQP", 0));
        // One packet per submission even when capture stops on a still desktop.
        ff::check(av_opt_set_int(ctx->priv_data, "async_depth", 1, 0));
        // The D3D12 encoder clamps this hint to the driver-supported range.
        // Keep the default for lower pixel rates and retry without the hint
        // on drivers that reject the extended rate-control configuration.
        const bool fast = preferSpeed && UINT64(w) * h * fps >= UINT64(3840) * 2160 * 60 &&
            av_opt_set_int(ctx->priv_data, "preset", 0, 0) >= 0;
        const auto rc = avcodec_open2(ctx, ctx->codec, nullptr);
        if (rc < 0 && fast) {
            codec.reset();
            return openHardware(w, h, fps, quality, false);
        }
        ff::check(rc);
    }
    ~Encoder() {
        {
            std::lock_guard guard(lock);
            stop = true;
        }
        changed.notify_one();
        if (worker.joinable()) worker.join();
    }
    ff::Packet encode(Picture picture, bool key, UINT64 pts, const ff::Image &frame) {
        ff::Packet packet(av_packet_alloc());
        VALID(frame && packet);
        auto input = std::make_unique<Input>();
        input->picture = std::move(picture);
        auto &pic = *input->picture;
        input->pool = fences;
        input->fence = fences->take();
        if (!input->fence) {
            CHECK(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&input->fence)));
        }
        auto &value = input->view.sync_ctx.fence_value;
        value = input->fence->GetCompletedValue();
        VALID(value < UINT64_MAX - 2);
        input->view.texture = pic.tex.Get();
        input->view.sync_ctx.fence = input->fence.Get();
        if (pic.point && !Point{pic.ready.Get(), pic.point}.complete()) {
            CHECK(sync->Wait(pic.ready.Get(), pic.point));
            CHECK(sync->Signal(input->fence.Get(), ++value));
        }
        frame->format = codec->pix_fmt;
        frame->width = width;
        frame->height = height;
        frame->pts = pts;
        frame->pict_type = key ? AV_PICTURE_TYPE_I : AV_PICTURE_TYPE_NONE;
        frame->hw_frames_ctx = av_buffer_ref(codec->hw_frames_ctx);
        VALID(frame->hw_frames_ctx);
        frame->data[0] = reinterpret_cast<uint8_t *>(&input->view);
        frame->buf[0] = av_buffer_create(frame->data[0], sizeof(input->view),
            [](void *p, uint8_t *) { delete static_cast<Input *>(p); }, input.get(), 0);
        VALID(frame->buf[0]);
        input.release();
        ff::check(avcodec_send_frame(codec.get(), frame.get()));
        av_frame_unref(frame.get());
        ff::check(avcodec_receive_packet(codec.get(), packet.get()));
        VALID(packet->size > 0 && packet->pts == (int64_t)pts &&
              (!key || (packet->flags & AV_PKT_FLAG_KEY)));
        return packet;
    }
    ff::Packet hardware(Picture pic, bool key, UINT64 pts, const ff::Image &frame) {
        using Clock=std::chrono::steady_clock;
        ff::Packet alternative;
        Clock::duration elapsed{};
        if (native) {
            try {
                // Exclude capture completion and first-time shared-handle
                // setup from the comparison with the D3D12 submission.
                if (codec) native->prepare(pic);
                auto start=Clock::now();
                alternative=native->encode(pic,key,pts);
                elapsed=Clock::now()-start;
                bool refresh=!!(alternative->flags&AV_PKT_FLAG_KEY);
                VALID(kind ? h26xUnit(*alternative,kind==2,refresh) : bw_av1_unit(alternative.get(),refresh));
                if (!codec) return alternative;
            } catch (...) {
                if (nativeOnly || media71::lost.load()) throw;
                alternative.reset();
                native.reset();
                if (automatic) vendor::preference(modeKey,vendor::UseDirect);
                backend=vendor::Direct;
                key=true;
            }
        }
        try {
            if (!codec) openHardware(width,height,modeKey.fps,initialQuality);
            auto start=Clock::now();
            auto packet=encode(pic,key,pts,frame);
            if (!alternative) return packet;
            if (Clock::now()-start <= elapsed) {
                native.reset();
                if (automatic) vendor::preference(modeKey,vendor::UseDirect);
                return packet;
            }
        } catch (...) {
            if (media71::lost.load()) throw;
            if (!alternative) {
                openNative();
                alternative=native->encode(pic,true,pts);
                VALID(kind ? h26xUnit(*alternative,kind==2,true) : bw_av1_unit(alternative.get(),true));
            }
        }
        codec.reset();
        backend=native->backend;
        if (automatic) vendor::preference(modeKey,vendor::UseVendor);
        return alternative;
    }
    // libavcodec can wait for GPU readback. Only this bounded worker does so.
    void run() noexcept {
        CaptureScheduling scheduling(!cpu && !vpx);
        UINT64 next = 0;
        try {
            ff::Image frame(av_frame_alloc());
            for (;;) {
                std::unique_lock guard(lock);
                changed.wait(guard, [&]{ return stop || next < tail; });
                if (stop) return;
                auto &job = jobs[next % Depth];
                auto pic = std::move(job.picture);
                const bool key = job.key;
                guard.unlock();
                ff::Packet packet;
                if (vpx) packet=vpx->encode(*pic,key,next);
                else if (cpu) packet=cpu->encode(*pic,key,next);
                else {
                    try {
                        packet=hardware(pic,key,next,frame);
                    } catch (...) {
                        // Only AV1 SDR can switch to software without changing
                        // the negotiated stream. Restart its reference chain.
                        if (nativeOnly || kind || modeKey.fps>30 || pic->h>1080 ||
                            !cpu963::allowed(width,height,color) || media71::lost.load()) throw;
                        native.reset();
                        codec.reset();
                        cpu=std::make_unique<cpu963::Encoder>(width,height,modeKey.fps,initialQuality);
                        packet=cpu->encode(*pic,true,next);
                        backend=vendor::Cpu;
                    }
                }
                guard.lock();
                job.packet = std::move(packet);
                CHECK(finished->Signal(++next));
            }
        } catch (...) {
            std::lock_guard guard(lock);
            failed = true;
            if (FAILED(device->GetDeviceRemovedReason())) media71::removed();
            finished->Signal(tail);
        }
    }
    Point completion() const { return {finished.Get(), head + 1}; }
    int push(const Picture &picture, bool key) {
        std::lock_guard guard(lock);
        VALID(!failed && !media71::lost.load());
        if (tail - head >= Depth) { ++pressure; return 0; }
        auto &job = jobs[tail++ % Depth];
        job.picture = picture;
        job.key = key;
        changed.notify_one();
        return 1;
    }
    int pop(const uint8_t **data, int *key) {
        std::lock_guard guard(lock);
        VALID(!failed && head < tail);
        if (!completion().complete()) return 0;
        returned = std::move(jobs[head++ % Depth].packet);
        VALID(returned && !media71::lost.load());
        *data = returned->data;
        *key = !!(returned->flags & AV_PKT_FLAG_KEY);
        return returned->size;
    }
};
API UINT bw_encoder_backend(Encoder *e) {
    return e ? e->backend.load() : 0;
}
// A manual preference bypasses timing and never changes the automatic cache.
// Keep the usual same-codec recovery if opening or submitting fails.
API Encoder *bw_preferred_encoder(UINT backend, UINT kind, UINT w, UINT h, UINT fps, UINT quality, UINT color) {
    if (backend==vendor::Cpu || backend>vendor::Intel || kind>2 ||
        w<16 || h<16 || w>8192 || h>8192) return nullptr;
    try { return new Encoder((w+63)&~63u,(h+15)&~15u,fps,quality,color,false,false,kind,false,backend); }
    catch (...) { return nullptr; }
}
API Encoder *bw_vendor_encoder(UINT kind, UINT w, UINT h, UINT fps, UINT quality, UINT color) {
    if (kind>2 || w<16 || h<16 || w>8192 || h>8192) return nullptr;
    try { return new Encoder((w+63)&~63u,(h+15)&~15u,fps,quality,color,false,false,kind,true); }
    catch (...) { return nullptr; }
}
API Encoder *bw_h26x_encoder(UINT kind, UINT w, UINT h, UINT fps, UINT quality, UINT color) {
    if (kind >= vp::VP8 && !vp::validSize(w,h)) return nullptr;
    if (!kind || !ff::supports(kind,color) || w < 16 || h < 16 || w > 8192 || h > 8192) return nullptr;
    try { return new Encoder((w+63)&~63u,(h+15)&~15u,fps,quality,color,false,false,kind); }
    catch (...) { return nullptr; }
}
API Encoder *bw_av1_encoder(UINT w, UINT h, UINT fps, UINT quality, UINT color) {
    try {
        VALID(w <= 8192 && h <= 8192);
        return new Encoder((w + 63) & ~63u, (h + 15) & ~15u, fps, quality, color);
    } catch (...) { return nullptr; }
}
API Encoder *bw_cpu_encoder963(UINT w, UINT h, UINT fps, UINT quality, UINT color) {
    if (!cpu963::allowed(w,h,color) || h>1080 || fps>30) return nullptr;
    try { return new Encoder((w+63)&~63u,(h+15)&~15u,fps,quality,color,false,true); }
    catch (...) { return nullptr; }
}
API void oz_drop_encoder(Encoder *e) { delete e; }
API int bw_av1_push(Encoder *e, Picture *frame, int force) {
    try {
        VALID(e && frame && *frame);
        auto &pic = **frame;
        VALID(e->width == ((pic.w + 63) & ~63u) && e->height == ((pic.h + 15) & ~15u));
        VALID(pic.tex->GetDesc().Format == videoFormat(e->color));
        return e->push(*frame, force != 0);
    } catch (...) { return -1; }
}
API int oz_pop19(Encoder *e, const uint8_t **out, int *key) {
    try { return e->pop(out, key); } catch (...) { return -1; }
}
