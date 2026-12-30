#pragma once
// CPU fallback only. Keep the existing padded AV1 Main stream and the
// existing NV12 capture/display shaders on the selected DirectX device.
#include <aom/aomcx.h>
#include <aom/aom_decoder.h>
#include <aom/aomdx.h>
#include <cstring>

namespace cpu963 {
struct Context {
    aom_codec_ctx_t ctx{};
    Context() = default;
    Context(const Context &) = delete;
    ~Context() { if (ctx.iface) aom_codec_destroy(&ctx); }
};
inline unsigned threads() { return std::clamp(std::thread::hardware_concurrency() / 2, 1u, 8u); }
inline bool allowed(UINT w, UINT h, UINT color) {
    return w >= 16 && h >= 16 && w <= 4096 && h <= 1088 && color == SDR8;
}

struct Transfer {
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT layout[2]{};
    Tex staging;
    UINT64 bytes = 0;
    void init(ID3D12Resource *nv, bool upload) {
        auto desc = nv->GetDesc();
        VALID(desc.Format == DXGI_FORMAT_NV12 && desc.DepthOrArraySize == 1 && desc.MipLevels == 1);
        device->GetCopyableFootprints(&desc, 0, 2, 0, layout, nullptr, nullptr, &bytes);
        VALID(bytes && bytes < UINT32_MAX);
        if (upload) {
            D3D12_RESOURCE_DESC d = {D3D12_RESOURCE_DIMENSION_BUFFER, 0, bytes, 1, 1, 1,
                DXGI_FORMAT_UNKNOWN, {1,0}, D3D12_TEXTURE_LAYOUT_ROW_MAJOR};
            staging = resource(d, D3D12_RESOURCE_STATE_GENERIC_READ, D3D12_HEAP_TYPE_UPLOAD);
        } else staging = buffer((UINT)bytes,true);
    }
    void copy(Graphics &cmd, ID3D12Resource *nv, bool upload) {
        auto state = upload ? D3D12_RESOURCE_STATE_COPY_DEST : D3D12_RESOURCE_STATE_COPY_SOURCE;
        cmd.transition(nv, D3D12_RESOURCE_STATE_COMMON, state);
        for (UINT i = 0; i < 2; ++i) {
            D3D12_TEXTURE_COPY_LOCATION a = {staging.Get(), D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT};
            a.PlacedFootprint = layout[i];
            D3D12_TEXTURE_COPY_LOCATION b = {nv, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX};
            b.SubresourceIndex = i;
            cmd.list->CopyTextureRegion(upload ? &b : &a, 0, 0, 0, upload ? &a : &b, nullptr);
        }
        cmd.transition(nv, state, D3D12_RESOURCE_STATE_COMMON);
    }
};

struct ReadbackFrame {
    Graphics commands;
    Transfer transfer;
    void copy(Frame &pic) {
        auto nv=pic.tex.Get();
        if (!transfer.staging) transfer.init(nv,false);
        if (pic.point) CHECK(commands.queue->Wait(pic.ready.Get(),pic.point));
        commands.begin();
        transfer.copy(commands,nv,false);
        commands.submit();
        // Only this encoder's worker waits. Keep the texture pinned until
        // the copy is complete, never block the WGC or renderer callbacks.
        CHECK(commands.fence->SetEventOnCompletion(commands.tick,nullptr));
        VALID(commands.point().complete() && !media71::lost.load());
    }
};

struct UploadFrame {
    Tex nv;
    Transfer transfer;
    ID3D12Resource *upload(UINT w, UINT h, uint8_t *const *planes, const int *stride) {
        if (!nv || nv->GetDesc().Width!=w || nv->GetDesc().Height!=h) {
            nv=texture(w,h,DXGI_FORMAT_NV12);
            transfer.init(nv.Get(),true);
        }
        auto p=mapped(transfer.staging.Get(),true);
        auto &y=transfer.layout[0], &uv=transfer.layout[1];
        for (UINT row=0; row<h; ++row)
            memcpy(p+y.Offset+row*y.Footprint.RowPitch,planes[0]+row*stride[0],w);
        for (UINT row=0; row<h/2; ++row) {
            auto dst=p+uv.Offset+row*uv.Footprint.RowPitch;
            for (UINT col=0; col<w/2; ++col) {
                dst[2*col]=planes[1][row*stride[1]+col];
                dst[2*col+1]=planes[2][row*stride[2]+col];
            }
        }
        transfer.staging->Unmap(0,nullptr);
        return nv.Get();
    }
};

struct Encoder : Context, ReadbackFrame {
    Encoder(UINT w, UINT h, UINT fps, UINT quality) {
        VALID(allowed(w,h,SDR8) && fps && fps <= 30 && quality && quality <= 255);
        aom_codec_enc_cfg_t cfg{};
        VALID(aom_codec_enc_config_default(aom_codec_av1_cx(), &cfg, AOM_USAGE_REALTIME) == AOM_CODEC_OK);
        cfg.g_w=w; cfg.g_h=h; cfg.g_threads=threads();
        cfg.g_timebase={1,(int)fps};
        cfg.g_lag_in_frames=0;
        cfg.kf_mode=AOM_KF_DISABLED;
        cfg.rc_dropframe_thresh=0;
        cfg.rc_end_usage=AOM_Q;
        cfg.rc_min_quantizer=1;
        cfg.rc_max_quantizer=63;
        VALID(aom_codec_enc_init(&ctx,aom_codec_av1_cx(),&cfg,0)==AOM_CODEC_OK);
        VALID(!aom_codec_control(&ctx,AOME_SET_CPUUSED,11));
        VALID(!aom_codec_control(&ctx,AOME_SET_CQ_LEVEL,std::clamp((quality+2)/4,1u,63u)));
        VALID(!aom_codec_control(&ctx,AV1E_SET_ROW_MT,1u));
        if (w >= 1024 && cfg.g_threads >= 4) VALID(!aom_codec_control(&ctx,AV1E_SET_TILE_COLUMNS,1u));
        VALID(!aom_codec_control(&ctx,AV1E_SET_TUNE_CONTENT,(int)AOM_CONTENT_SCREEN));
        VALID(!aom_codec_control(&ctx,AV1E_SET_COLOR_PRIMARIES,(int)AOM_CICP_CP_BT_709));
        VALID(!aom_codec_control(&ctx,AV1E_SET_TRANSFER_CHARACTERISTICS,(int)AOM_CICP_TC_BT_709));
        VALID(!aom_codec_control(&ctx,AV1E_SET_MATRIX_COEFFICIENTS,(int)AOM_CICP_MC_BT_709));
        commands.create(D3D12_COMMAND_LIST_TYPE_DIRECT,nullptr,Readback);
    }
    ff::Packet encode(Frame &pic, bool key, UINT64 pts) {
        copy(pic);
        auto nv=pic.tex.Get();
        Read read(transfer.staging.Get(),transfer.bytes);
        aom_image_t input{};
        const auto desc=nv->GetDesc();
        VALID(aom_img_wrap(&input,AOM_IMG_FMT_NV12,(UINT)desc.Width,desc.Height,1,read.ptr));
        for (int i=0;i<2;++i) {
            input.planes[i]=read.ptr+transfer.layout[i].Offset;
            input.stride[i]=(int)transfer.layout[i].Footprint.RowPitch;
        }
        input.cp=AOM_CICP_CP_BT_709; input.tc=AOM_CICP_TC_BT_709; input.mc=AOM_CICP_MC_BT_709;
        VALID(aom_codec_encode(&ctx,&input,pts,1,key ? AOM_EFLAG_FORCE_KF : 0)==AOM_CODEC_OK);
        aom_codec_iter_t it=nullptr;
        ff::Packet packet;
        while (auto unit=aom_codec_get_cx_data(&ctx,&it)) {
            if (unit->kind!=AOM_CODEC_CX_FRAME_PKT) continue;
            const auto &f=unit->data.frame;
            VALID(!packet && f.sz && f.sz<=INT_MAX && f.pts==(int64_t)pts);
            packet.reset(av_packet_alloc());
            VALID(packet);
            ff::check(av_new_packet(packet.get(),(int)f.sz));
            memcpy(packet->data,f.buf,f.sz);
            if (f.flags&AOM_FRAME_IS_KEY) packet->flags|=AV_PKT_FLAG_KEY;
        }
        VALID(packet && (!key || (packet->flags&AV_PKT_FLAG_KEY)));
        VALID(bw_av1_unit(packet.get(),!!(packet->flags&AV_PKT_FLAG_KEY)));
        return packet;
    }
};

struct Decoder : Context, UploadFrame {
    Decoder() {
        aom_codec_dec_cfg_t cfg{};
        cfg.threads=threads();
        cfg.allow_lowbitdepth=1;
        VALID(!aom_codec_dec_init(&ctx,aom_codec_av1_dx(),&cfg,0));
    }
    ID3D12Resource *decode(const AVPacket &packet, UINT w, UINT h, bool key) {
        VALID(allowed(w,h,SDR8));
        if (key) {
            aom_codec_stream_info_t info{};
            VALID(!aom_codec_peek_stream_info(aom_codec_av1_dx(),packet.data,packet.size,&info));
            VALID(info.is_kf && info.w==w && info.h==h);
        }
        VALID(!aom_codec_decode(&ctx,packet.data,packet.size,nullptr));
        aom_codec_iter_t it=nullptr;
        auto f=aom_codec_get_frame(&ctx,&it);
        VALID(f && f->fmt==AOM_IMG_FMT_I420 && f->bit_depth==8 && f->d_w==w && f->d_h==h);
        VALID(f->cp==AOM_CICP_CP_BT_709 && f->tc==AOM_CICP_TC_BT_709 &&
              f->mc==AOM_CICP_MC_BT_709 && f->range==AOM_CR_STUDIO_RANGE);
        int flags=0, corrupt=0;
        VALID(!aom_codec_control(&ctx,AOMD_GET_FRAME_FLAGS,&flags) && !!(flags&AOM_FRAME_IS_KEY)==key);
        VALID(!aom_codec_control(&ctx,AOMD_GET_FRAME_CORRUPTED,&corrupt) && !corrupt);
        upload(w,h,f->planes,f->stride);
        VALID(!aom_codec_get_frame(&ctx,&it));
        return nv.Get();
    }
};
} // namespace cpu963
API UINT bw_cpu_av1_963() {
    return aom_codec_av1_cx() && aom_codec_av1_dx() ? aom_codec_version() : 0;
}
