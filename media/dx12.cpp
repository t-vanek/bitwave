#define NOMINMAX
#include <windows.h>
#include <d3d12.h>
#include <d3d12video.h>
#include <d3d11_4.h>
#include <dxgi1_6.h>
#include <d3dcompiler.h>
#include <wrl/client.h>
#include <vector>
#include <mutex>
#include <stdexcept>
#include <algorithm>
#include <cstdio>
#include <cstdint>
#include <bit>
using Microsoft::WRL::ComPtr;
using Bytes = std::vector<uint8_t>;
using Tex = ComPtr<ID3D12Resource>;
#define CHECK(x)                                                                                             \
    do {                                                                                                     \
        HRESULT hr_ = (x);                                                                                   \
        if (FAILED(hr_)) {                                                                                   \
            fprintf(stderr, "%s: %d HRESULT %08lx\n", #x, __LINE__, hr_);                                    \
            throw std::runtime_error(#x);                                                                    \
        }                                                                                                    \
    } while (0)
#define VALID(x)                                                                                             \
    do {                                                                                                     \
        if (!(x)) {                                                                                          \
            fprintf(stderr, "unsupported: %s (%d)\n", #x, __LINE__);                                         \
            throw std::runtime_error(#x);                                                                    \
        }                                                                                                    \
    } while (0)
#define API extern "C" __declspec(dllexport)
// The Rust RenderState keeps the bound device alive. Hold native COM references
// only while media objects exist. Releasing the last D3D12 device from a DLL
// static destructor may re-enter a graphics driver during process detach.
static ID3D12Device *boundDevice = nullptr;
static ID3D12CommandQueue *boundQueue = nullptr;
static std::mutex initLock;
static UINT users = 0;
static ID3D12Device *device = nullptr;
static ID3D12CommandQueue *displayQueue = nullptr;
#include "vram.h"
#include "health.h"
struct DeviceUser {
    // Intrusive fallback when even allocating a completion event fails.
    DeviceUser *nextDrop = nullptr;
    void (*retryDrop)(DeviceUser *) noexcept = nullptr;
    DeviceUser(const DeviceUser &) = delete;
    DeviceUser &operator=(const DeviceUser &) = delete;
    DeviceUser() {
        std::lock_guard lock(initLock);
        VALID(!media71::detached);
        if (users) {
            if (FAILED(device->GetDeviceRemovedReason()))
                media71::removed();
            VALID(!media71::lost.load());
        } else {
            ComPtr<ID3D12Device> d = boundDevice;
            ComPtr<ID3D12CommandQueue> q = boundQueue;
            if (!d) {
                CHECK(D3D12CreateDevice(nullptr, D3D_FEATURE_LEVEL_11_0, IID_PPV_ARGS(&d)));
                D3D12_COMMAND_QUEUE_DESC desc = {};
                CHECK(d->CreateCommandQueue(&desc, IID_PPV_ARGS(&q)));
                media71::lost = false;
            }
            if (FAILED(d->GetDeviceRemovedReason()))
                media71::removed();
            VALID(!media71::lost.load());
            device = d.Detach();
            displayQueue = q.Detach();
        }
        ++users;
    }
    ~DeviceUser() {
        std::lock_guard lock(initLock);
        if (!--users) {
            vram::reset();
            displayQueue->Release();
            device->Release();
            displayQueue = nullptr;
            device = nullptr;
        }
    }
};
API int oz_set_device(ID3D12Device *d, ID3D12CommandQueue *q) {
    media71::retryRetirements();
    std::lock_guard lock(initLock);
    if (media71::busy() || boundDevice || media71::detached || !media71::matchingQueue(d, q))
        return 0;
    ++media71::binding;
    boundDevice = d;
    boundQueue = q;
    media71::lost = false;
    return 1;
}
#include "gpu.h"
// A picture retained by the encoding worker can outlive its capture pool.
// Count the allocation once, independently of the number of shared owners.
struct Frame : DeviceUser {
    Frame(Tex image, UINT width, UINT height) : tex(std::move(image)), w(width), h(height) {}
    Tex tex;
    UINT w, h;
    ComPtr<ID3D12Fence> ready;
    UINT64 point = 0;
};
using Picture = std::shared_ptr<Frame>;
enum Color : UINT { SDR8, SDR10, HDR10 };
static DXGI_FORMAT videoFormat(UINT color) {
    VALID(color <= HDR10);
    return color == SDR8 ? DXGI_FORMAT_NV12 : DXGI_FORMAT_P010;
}
#include "ffmpeg.h"
#include "cpu_av1.h"
#include "vpx.h"
#include "recording.h"
API UINT bw_codec_rates(UINT kind, UINT w, UINT h, UINT mode, UINT encode);
API UINT oz_rates18(UINT w, UINT h, UINT mode, UINT encode) {
    return bw_codec_rates(0, w, h, mode, encode);
}
#include "encode.h"
#include "compute.h"
#include "capture.h"
#include "decode.h"
#include "hdr.h"
#include "probe.h"
// Validate each requested rate independently. Driver support can have gaps.
API UINT bw_codec_rates(UINT kind, UINT w, UINT h, UINT mode, UINT encode) {
    if (!ff::supports(kind,mode)) return 0;
    if (kind >= vp::VP8) {
        if (!vp::validSize(w,h) || media71::lost.load()) return 0;
        return avcodec_find_decoder_by_name(kind==vp::VP9 ? "vp9" : "vp8") ? 7 : 0;
    }
    if (w < 16 || h < 16 || w > 8192 || h > 8192 || w * h > 8192 * 4320 || mode > HDR10)
        return 0;
    w = (w + 63) & ~63u;
    h = (h + 15) & ~15u;
    UINT mask = 0;
    try {
        DeviceUser scope;
        ComPtr<ID3D12VideoDevice> vd;
        // A vendor encoder may work without a D3D12 video decoder on this
        // adapter. Never gate encoding or H.26x on unrelated AV1 features.
        if (!encode) CHECK(device->QueryInterface(IID_PPV_ARGS(&vd)));
        constexpr UINT rates[] = {15, 24, 30, 45, 60};
        for (int n = 4; n >= 0; --n) {
            if (media71::lost.load() || FAILED(device->GetDeviceRemovedReason())) {
                media71::removed();
                return 0;
            }
            if (encode) {
                try {
                    Encoder test(w, h, rates[n], 96, mode, true, false, kind);
                } catch (...) {
                    continue;
                }
            } else {
                D3D12_FEATURE_DATA_VIDEO_DECODE_SUPPORT q = {};
                q.Configuration.DecodeProfile = kind == 0 ? D3D12_VIDEO_DECODE_PROFILE_AV1_PROFILE0 :
                    kind == 1 ? D3D12_VIDEO_DECODE_PROFILE_H264 :
                    mode == SDR8 ? D3D12_VIDEO_DECODE_PROFILE_HEVC_MAIN : D3D12_VIDEO_DECODE_PROFILE_HEVC_MAIN10;
                q.Width = w;
                q.Height = h;
                q.DecodeFormat = videoFormat(mode);
                q.FrameRate = {rates[n], 1};
                if (FAILED(vd->CheckFeatureSupport(D3D12_FEATURE_VIDEO_DECODE_SUPPORT, &q, sizeof q)) ||
                    !(q.SupportFlags & D3D12_VIDEO_DECODE_SUPPORT_FLAG_SUPPORTED))
                    continue;
            }
            mask |= 1u << n;
        }
    } catch (...) {
        return 0;
    }
    return media71::lost.load() ? 0 : mask;
}
API UINT oz_hdr_active() {
    ComPtr<IDXGIFactory2> f;
    if (FAILED(CreateDXGIFactory2(0, IID_PPV_ARGS(&f))))
        return 0;
    return hdrEnabled(f.Get(), MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY));
}
