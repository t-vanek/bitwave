#pragma once
// Only libavcodec handles the AV1 bitstream. Keep the hardware device on
// the same adapter as the renderer and Windows Graphics Capture.
extern "C" {
#include <libavcodec/avcodec.h>
#include <libavutil/hwcontext_d3d12va.h>
#include <libavutil/opt.h>
int bw_av1_unit(const AVPacket *, int);
}
#include <condition_variable>
#include <thread>

namespace ff {
inline void check(int result) {
    if (result < 0) {
        char message[AV_ERROR_MAX_STRING_SIZE]{};
        av_strerror(result, message, sizeof(message));
        fprintf(stderr, "FFmpeg video: %s (%d)\n", message, result);
        throw std::runtime_error(message);
    }
}
template<class T, void (*Release)(T **)> struct Dispose {
    void operator()(T *ptr) const { Release(&ptr); }
};
using Codec = std::unique_ptr<AVCodecContext, Dispose<AVCodecContext, avcodec_free_context>>;
using Packet = std::unique_ptr<AVPacket, Dispose<AVPacket, av_packet_free>>;
using Image = std::unique_ptr<AVFrame, Dispose<AVFrame, av_frame_free>>;
inline AVPixelFormat format(UINT color) {
    return color == SDR8 ? AV_PIX_FMT_NV12 : AV_PIX_FMT_P010LE;
}
// Stable numeric IDs shared with Rust. Do not select codecs from untrusted names.
inline bool supports(UINT kind, UINT color) {
    if (kind == 3 || kind == 4) return color == SDR8;
    return kind <= 2 && color <= HDR10 && (kind != 1 || color == SDR8);
}
inline Codec context(UINT kind, bool encoding) {
    static constexpr AVCodecID ids[] = {AV_CODEC_ID_AV1, AV_CODEC_ID_H264, AV_CODEC_ID_HEVC, AV_CODEC_ID_VP8, AV_CODEC_ID_VP9};
    static constexpr const char *enc[] = {"av1_d3d12va", "h264_d3d12va", "hevc_d3d12va"};
    static constexpr const char *dec[] = {"av1","h264","hevc","vp8","vp9"};
    VALID(kind < 3 || (!encoding && kind == 4));
    const char *name = encoding ? enc[kind] : dec[kind];
    auto codec = encoding ? avcodec_find_encoder_by_name(name) : avcodec_find_decoder_by_name(name);
    VALID(codec && codec->id == ids[kind]);
    Codec ctx(avcodec_alloc_context3(codec));
    VALID(ctx);
    ctx->hw_device_ctx = av_hwdevice_ctx_alloc(AV_HWDEVICE_TYPE_D3D12VA);
    VALID(ctx->hw_device_ctx);
    auto base = reinterpret_cast<AVHWDeviceContext *>(ctx->hw_device_ctx->data);
    auto hw = static_cast<AVD3D12VADeviceContext *>(base->hwctx);
    device->AddRef();
    hw->device = device;
    check(av_hwdevice_ctx_init(ctx->hw_device_ctx));
    ctx->thread_count = 1;
    ctx->flags |= AV_CODEC_FLAG_LOW_DELAY;
    return ctx;
}
inline void describe(AVCodecContext *ctx, UINT color) {
    ctx->color_range = AVCOL_RANGE_MPEG;
    ctx->color_primaries = color == HDR10 ? AVCOL_PRI_BT2020 : AVCOL_PRI_BT709;
    ctx->color_trc = color == HDR10 ? AVCOL_TRC_SMPTE2084 : AVCOL_TRC_BT709;
    ctx->colorspace = color == HDR10 ? AVCOL_SPC_BT2020_NCL : AVCOL_SPC_BT709;
}
}
API unsigned bw_ffmpeg_av1() {
    return avcodec_find_encoder_by_name("av1_d3d12va") && avcodec_find_decoder_by_name("av1")
        ? avcodec_version() : 0;
}
