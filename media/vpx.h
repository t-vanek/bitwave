#pragma once
#include <vpx/vp8cx.h>
#include <vpx/vpx_encoder.h>

namespace vp {
constexpr UINT VP8 = 3, VP9 = 4;
inline bool validSize(UINT w, UINT h) {
    return w >= 16 && h >= 16 && w <= 4096 && h <= 1080;
}
struct Context {
    vpx_codec_ctx_t ctx{};
    vpx_image_t image{};
    Context() = default;
    Context(const Context &) = delete;
    ~Context() {
        if (ctx.iface) vpx_codec_destroy(&ctx);
        if (image.img_data) vpx_img_free(&image);
    }
};
struct Encoder : Context, cpu963::ReadbackFrame {
    Encoder(UINT kind, UINT w, UINT h, UINT fps, UINT quality) {
        VALID(cpu963::allowed(w,h,SDR8) && fps && fps<=30);
        auto iface = kind == VP9 ? vpx_codec_vp9_cx() : vpx_codec_vp8_cx();
        vpx_codec_enc_cfg_t cfg{};
        VALID(!vpx_codec_enc_config_default(iface,&cfg,0));
        cfg.g_w=w;
        cfg.g_h=h;
        cfg.g_threads=cpu963::threads();
        cfg.g_timebase={1,(int)fps};
        cfg.g_lag_in_frames=0;
        cfg.kf_mode=VPX_KF_DISABLED;
        cfg.rc_dropframe_thresh=0;
        cfg.rc_end_usage=VPX_Q;
        cfg.rc_min_quantizer=1;
        cfg.rc_max_quantizer=63;
        VALID(!vpx_codec_enc_init(&ctx,iface,&cfg,0));
        VALID(!vpx_codec_control(&ctx,VP8E_SET_CPUUSED,kind==VP9 ? 8 : 12));
        VALID(!vpx_codec_control(&ctx,VP8E_SET_CQ_LEVEL,std::clamp((quality+2)/4,1u,63u)));
        if (kind==VP9) {
            VALID(!vpx_codec_control(&ctx,VP9E_SET_ROW_MT,1u));
            VALID(!vpx_codec_control(&ctx,VP9E_SET_COLOR_SPACE,(int)VPX_CS_BT_709));
            VALID(!vpx_codec_control(&ctx,VP9E_SET_TUNE_CONTENT,(int)VP9E_CONTENT_SCREEN));
        }
        VALID(vpx_img_alloc(&image,VPX_IMG_FMT_I420,w,h,32));
        commands.create(D3D12_COMMAND_LIST_TYPE_DIRECT,nullptr,Readback);
    }
    ff::Packet encode(Frame &pic, bool key, UINT64 pts) {
        copy(pic);
        Read read(transfer.staging.Get(),transfer.bytes);
        auto &y=transfer.layout[0], &uv=transfer.layout[1];
        for (UINT row=0; row<image.d_h; ++row)
            memcpy(image.planes[0]+row*image.stride[0],read.ptr+y.Offset+row*y.Footprint.RowPitch,image.d_w);
        for (UINT row=0; row<image.d_h/2; ++row) {
            auto src=read.ptr+uv.Offset+row*uv.Footprint.RowPitch;
            for (UINT col=0; col<image.d_w/2; ++col) {
                image.planes[1][row*image.stride[1]+col]=src[2*col];
                image.planes[2][row*image.stride[2]+col]=src[2*col+1];
            }
        }
        VALID(!vpx_codec_encode(&ctx,&image,pts,1,key ? VPX_EFLAG_FORCE_KF : 0,VPX_DL_REALTIME));
        vpx_codec_iter_t it=nullptr;
        ff::Packet packet;
        while (auto unit=vpx_codec_get_cx_data(&ctx,&it)) {
            if (unit->kind!=VPX_CODEC_CX_FRAME_PKT) continue;
            const auto &f=unit->data.frame;
            VALID(!packet && f.sz && f.sz<=2500000 && f.pts==(int64_t)pts);
            packet.reset(av_packet_alloc());
            VALID(packet);
            ff::check(av_new_packet(packet.get(),(int)f.sz));
            memcpy(packet->data,f.buf,f.sz);
            if (f.flags&VPX_FRAME_IS_KEY) packet->flags|=AV_PKT_FLAG_KEY;
        }
        VALID(packet && (!key || (packet->flags&AV_PKT_FLAG_KEY)));
        return packet;
    }
};
inline bool hardware(UINT w, UINT h) {
    ComPtr<ID3D12VideoDevice> vd;
    if (FAILED(device->QueryInterface(IID_PPV_ARGS(&vd)))) return false;
    D3D12_FEATURE_DATA_VIDEO_DECODE_SUPPORT q{};
    q.Configuration.DecodeProfile=D3D12_VIDEO_DECODE_PROFILE_VP9;
    q.Width=w;
    q.Height=h;
    q.DecodeFormat=DXGI_FORMAT_NV12;
    q.FrameRate={30,1};
    return SUCCEEDED(vd->CheckFeatureSupport(D3D12_FEATURE_VIDEO_DECODE_SUPPORT,&q,sizeof q)) &&
        (q.SupportFlags&D3D12_VIDEO_DECODE_SUPPORT_FLAG_SUPPORTED);
}
} // namespace vp
