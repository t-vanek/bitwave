#pragma once
// Only called from the inspector's disposable, single-adapter child process.
// The desktop never installs a process-wide FFmpeg log callback.
#include <cstdarg>
#include <cstring>
namespace probe963 {
static thread_local char *buffer;
static thread_local size_t remaining;
static void capture(void *, int level, const char *format, va_list args) {
    if (!buffer || remaining < 2 ||
        (level > AV_LOG_ERROR && std::strncmp(format, "BWAV1 ", 6))) return;
    const int n = std::vsnprintf(buffer, remaining, format, args);
    if (n > 0) {
        const auto used = std::min<size_t>(remaining - 1, n);
        buffer += used;
        remaining -= used;
    }
}
}
// Query Main independently even when the encoder rejects the rate control
// mode before it reaches the FFmpeg sequence validation step.
API int bw_caps963(char *out, UINT capacity) {
    if (!out || !capacity) return 0;
    out[0] = 0;
    try {
        DeviceUser scope;
        ComPtr<ID3D12VideoDevice3> vd;
        HRESULT hr = device->QueryInterface(IID_PPV_ARGS(&vd));
        D3D12_VIDEO_ENCODER_AV1_PROFILE profile = D3D12_VIDEO_ENCODER_AV1_PROFILE_MAIN;
        D3D12_VIDEO_ENCODER_AV1_CODEC_CONFIGURATION_SUPPORT caps = {};
        D3D12_FEATURE_DATA_VIDEO_ENCODER_CODEC_CONFIGURATION_SUPPORT q = {};
        q.Codec = D3D12_VIDEO_ENCODER_CODEC_AV1;
        q.Profile.DataSize = sizeof(profile);
        q.Profile.pAV1Profile = &profile;
        q.CodecSupportLimits.DataSize = sizeof(caps);
        q.CodecSupportLimits.pAV1Support = &caps;
        if (SUCCEEDED(hr))
            hr = vd->CheckFeatureSupport(D3D12_FEATURE_VIDEO_ENCODER_CODEC_CONFIGURATION_SUPPORT, &q, sizeof(q));
        std::snprintf(out, capacity,
            "DX12 AV1 Main HR=%08lX supported=%d required=%#x available=%#x filters=%#x tx=%#x/%#x",
            hr, q.IsSupported, caps.RequiredFeatureFlags, caps.SupportedFeatureFlags,
            caps.SupportedInterpolationFilters, caps.SupportedTxModes[0], caps.SupportedTxModes[1]);
        return 1;
    } catch (...) { return 0; }
}
// Unlike the fast desktop survey, test one exact frame rate without inference.
API int bw_probe963(UINT w, UINT h, UINT fps, UINT mode, char *out, UINT capacity) {
    if (!out || !capacity || w < 16 || w > 8192 || h < 16 || h > 8192 || mode > HDR10)
        return -1;
    out[0] = 0;
    probe963::buffer = out;
    probe963::remaining = capacity;
    av_log_set_callback(probe963::capture);
    int ok = 0;
    try {
        Encoder test((w + 63) & ~63u, (h + 15) & ~15u, fps, 96, mode, true);
        ok = 1;
    } catch (...) {}
    av_log_set_callback(av_log_default_callback);
    probe963::buffer = nullptr;
    return ok;
}
