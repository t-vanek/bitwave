#pragma once
extern "C" {
#include <libavutil/hwcontext_d3d11va.h>
}
#include <chrono>
#include <array>
#pragma comment(lib,"d3d11.lib")

namespace vendor {
enum Backend : UINT { Direct = 0, Cpu = 1, Nvidia = 2, Amd = 3, Intel = 4 };
inline Backend adapter(ComPtr<IDXGIAdapter1> &gpu) {
    ComPtr<IDXGIFactory4> factory;
    CHECK(CreateDXGIFactory1(IID_PPV_ARGS(&factory)));
    CHECK(factory->EnumAdapterByLuid(device->GetAdapterLuid(),IID_PPV_ARGS(&gpu)));
    DXGI_ADAPTER_DESC1 desc{};
    CHECK(gpu->GetDesc1(&desc));
    switch (desc.VendorId) {
        case 0x10de: return Nvidia;
        case 0x1002: return Amd;
        case 0x8086: return Intel;
        default: return Direct;
    }
}
inline const char *name(Backend backend, UINT kind) {
    constexpr const char *names[][3] = {
        {"av1_nvenc","h264_nvenc","hevc_nvenc"},
        {"av1_amf","h264_amf","hevc_amf"},
        {"av1_qsv","h264_qsv","hevc_qsv"}
    };
    VALID(backend>=Nvidia && backend<=Intel && kind<3);
    return names[backend-Nvidia][kind];
}
struct Buffer {
    AVBufferRef *ref=nullptr;
    Buffer()=default;
    Buffer(const Buffer &)=delete;
    ~Buffer() { av_buffer_unref(&ref); }
};
struct Encoder {
    Backend backend;
    Buffer source;
    ComPtr<ID3D11Device1> reader;
    struct Shared {
        std::weak_ptr<Frame> picture;
        ComPtr<ID3D11Texture2D> texture;
    };
    std::vector<Shared> shared;
    ff::Codec codec;
    Encoder(UINT kind, UINT w, UINT h, UINT fps, UINT quality, UINT color) {
        ComPtr<IDXGIAdapter1> gpu;
        backend=adapter(gpu);
        VALID(backend!=Direct);
        auto enc=avcodec_find_encoder_by_name(name(backend,kind));
        VALID(enc);
        codec.reset(avcodec_alloc_context3(enc));
        VALID(codec);
        auto ctx=codec.get();
        Buffer d11;
        d11.ref=av_hwdevice_ctx_alloc(AV_HWDEVICE_TYPE_D3D11VA);
        VALID(d11.ref);
        auto base=reinterpret_cast<AVHWDeviceContext *>(d11.ref->data);
        auto hw=static_cast<AVD3D11VADeviceContext *>(base->hwctx);
        CHECK(D3D11CreateDevice(gpu.Get(),D3D_DRIVER_TYPE_UNKNOWN,nullptr,
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT,nullptr,0,D3D11_SDK_VERSION,&hw->device,nullptr,nullptr));
        ff::check(av_hwdevice_ctx_init(d11.ref));
        source.ref=av_hwframe_ctx_alloc(d11.ref);
        VALID(source.ref);
        auto pool=reinterpret_cast<AVHWFramesContext *>(source.ref->data);
        pool->format=AV_PIX_FMT_D3D11;
        pool->sw_format=ff::format(color);
        pool->width=w;
        pool->height=h;
        auto native=static_cast<AVD3D11VAFramesContext *>(pool->hwctx);
        native->BindFlags=D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
        ff::check(av_hwframe_ctx_init(source.ref));
        if (backend==Intel) {
            ff::check(av_hwdevice_ctx_create_derived(&ctx->hw_device_ctx,AV_HWDEVICE_TYPE_QSV,d11.ref,0));
            ff::check(av_hwframe_ctx_create_derived(&ctx->hw_frames_ctx,AV_PIX_FMT_QSV,
                ctx->hw_device_ctx,source.ref,AV_HWFRAME_MAP_READ));
            ctx->pix_fmt=AV_PIX_FMT_QSV;
        } else {
            ctx->hw_device_ctx=av_buffer_ref(d11.ref);
            ctx->hw_frames_ctx=av_buffer_ref(source.ref);
            VALID(ctx->hw_device_ctx && ctx->hw_frames_ctx);
            ctx->pix_fmt=AV_PIX_FMT_D3D11;
        }
        ctx->width=w; ctx->height=h;
        ctx->time_base={1,(int)fps}; ctx->framerate={(int)fps,1};
        ctx->gop_size=fps; ctx->max_b_frames=0;
        ctx->flags|=AV_CODEC_FLAG_LOW_DELAY;
        ctx->profile=!kind ? AV_PROFILE_AV1_MAIN : kind==1 ? AV_PROFILE_H264_HIGH :
            color==SDR8 ? AV_PROFILE_HEVC_MAIN : AV_PROFILE_HEVC_MAIN_10;
        ff::describe(ctx,color);
        auto opt=[&](const char *k,const char *v){ ff::check(av_opt_set(ctx->priv_data,k,v,0)); };
        auto number=[&](const char *k,int v){ ff::check(av_opt_set_int(ctx->priv_data,k,v,0)); };
        int qp=std::clamp((quality+2)/5,1u,51u);
        if (backend==Nvidia) {
            opt("preset","p2"); opt("tune","ull"); opt("rc","constqp");
            number("qp",qp); number("delay",0); number("zerolatency",1);
            number("forced-idr",1);
        } else if (backend==Amd) {
            opt("usage","ultralowlatency"); opt("quality","speed"); opt("rc","cqp");
            number("qp_i",kind ? qp : quality); number("qp_p",kind ? qp : quality);
            number("async_depth",1); number("forced_idr",1);
            if (kind!=1) opt("header_insertion_mode",kind ? "idr" : "frame");
        } else {
            number("async_depth",1); opt("preset","veryfast");
            number("forced_idr",1);
            ctx->flags|=AV_CODEC_FLAG_QSCALE;
            ctx->global_quality=(kind ? qp : quality)*FF_QP2LAMBDA;
        }
        ff::check(avcodec_open2(ctx,enc,nullptr));
        CHECK(hw->device->QueryInterface(IID_PPV_ARGS(&reader)));
    }
    ID3D11Texture2D *view(const Picture &pic) {
        std::erase_if(shared,[](const Shared &e){return e.picture.expired();});
        for (auto &entry: shared)
            if (entry.picture.lock()==pic) return entry.texture.Get();
        HANDLE handle=nullptr;
        CHECK(device->CreateSharedHandle(pic->tex.Get(),nullptr,GENERIC_ALL,nullptr,&handle));
        ComPtr<ID3D11Texture2D> texture;
        auto hr=reader->OpenSharedResource1(handle,IID_PPV_ARGS(&texture));
        CloseHandle(handle);
        CHECK(hr);
        shared.push_back({pic,texture});
        return texture.Get();
    }
    void prepare(const Picture &pic) {
        view(pic);
        if (pic->point && !Point{pic->ready.Get(),pic->point}.complete())
            CHECK(pic->ready->SetEventOnCompletion(pic->point,nullptr));
        VALID(!media71::lost.load());
    }
    ff::Packet encode(const Picture &pic, bool key, UINT64 pts) {
        ff::Image frame(av_frame_alloc());
        VALID(frame);
        // Keep the capture slot pinned until the encoder releases its final
        // reference. No pixels cross the CPU or a second GPU allocation.
        prepare(pic);
        frame->format=AV_PIX_FMT_D3D11;
        frame->width=codec->width;
        frame->height=codec->height;
        frame->hw_frames_ctx=av_buffer_ref(source.ref);
        VALID(frame->hw_frames_ctx);
        frame->data[0]=reinterpret_cast<uint8_t *>(view(pic));
        auto owner=std::make_unique<Picture>(pic);
        frame->buf[0]=av_buffer_create(frame->data[0],sizeof(void *),
            [](void *p,uint8_t *){delete static_cast<Picture *>(p);},owner.get(),0);
        VALID(frame->buf[0]);
        owner.release();
        if (backend==Intel) {
            ff::Image mapped(av_frame_alloc());
            VALID(mapped);
            mapped->format=AV_PIX_FMT_QSV;
            mapped->hw_frames_ctx=av_buffer_ref(codec->hw_frames_ctx);
            VALID(mapped->hw_frames_ctx);
            ff::check(av_hwframe_map(mapped.get(),frame.get(),AV_HWFRAME_MAP_READ));
            frame=std::move(mapped);
        }
        frame->width=codec->width; frame->height=codec->height;
        frame->pts=pts;
        frame->pict_type=key ? AV_PICTURE_TYPE_I : AV_PICTURE_TYPE_NONE;
        frame->color_range=codec->color_range;
        frame->colorspace=codec->colorspace;
        frame->color_primaries=codec->color_primaries;
        frame->color_trc=codec->color_trc;
        ff::Packet packet(av_packet_alloc());
        VALID(packet);
        ff::check(avcodec_send_frame(codec.get(),frame.get()));
        ff::check(avcodec_receive_packet(codec.get(),packet.get()));
        VALID(packet->size>0 && packet->pts==(int64_t)pts && (!key || (packet->flags&AV_PKT_FLAG_KEY)));
        return packet;
    }
};
// A bounded, process-local cache avoids repeating the comparison after each
// rate-control change. Never reuse a result on another adapter or format.
struct Mode {
    LUID id;
    UINT w,h,fps,color,kind;
    UINT64 binding = media71::binding;
    bool operator==(const Mode &b) const {
        return binding==b.binding && id.HighPart==b.id.HighPart && id.LowPart==b.id.LowPart &&
            w==b.w && h==b.h && fps==b.fps && color==b.color && kind==b.kind;
    }
};
enum Choice { Unknown, UseDirect, UseVendor };
inline Choice preference(const Mode &mode, Choice update=Unknown) {
    static std::mutex guard;
    static std::array<std::pair<Mode,Choice>,64> cache{};
    static size_t cursor=0;
    std::lock_guard lock(guard);
    for (auto &[key,value]: cache) {
        if (key==mode) {
            if (update!=Unknown) value=update;
            return value;
        }
    }
    if (update!=Unknown) cache[cursor++%cache.size()]={mode,update};
    return update;
}
} // namespace vendor
