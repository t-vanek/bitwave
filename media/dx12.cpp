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
    if (media71::busy() || boundDevice || media71::detached || !d || !q || FAILED(d->GetDeviceRemovedReason()))
        return 0;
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
struct Encoder : DeviceUser {
    std::shared_ptr<WaitCache> waits = std::make_shared<WaitCache>();
    ComPtr<ID3D12VideoDevice3> vd;
    D3D12_VIDEO_ENCODER_AV1_PROFILE avProfile = {};
    D3D12_VIDEO_ENCODER_AV1_LEVEL_TIER_CONSTRAINTS avLevel = {};
    D3D12_VIDEO_ENCODER_AV1_CODEC_CONFIGURATION avConfig = {};
    D3D12_VIDEO_ENCODER_AV1_CODEC_CONFIGURATION_SUPPORT caps = {};
    D3D12_VIDEO_ENCODER_AV1_SEQUENCE_STRUCTURE gop = {};
    D3D12_VIDEO_ENCODER_PROFILE_DESC profile = {};
    D3D12_VIDEO_ENCODER_LEVEL_SETTING level = {};
    D3D12_VIDEO_ENCODER_PICTURE_RESOLUTION_DESC res = {};
    D3D12_VIDEO_ENCODER_SEQUENCE_CONTROL_DESC seq = {};
    D3D12_VIDEO_ENCODER_AV1_PICTURE_CONTROL_SUBREGIONS_LAYOUT_DATA_TILES tiles = {};
    D3D12_VIDEO_ENCODER_RATE_CONTROL_CQP quant = {};
    D3D12_VIDEO_ENCODER_CODEC_CONFIGURATION config = {};
    static constexpr auto codec = D3D12_VIDEO_ENCODER_CODEC_AV1;
    const UINT color;
    const DXGI_FORMAT fmt;
    ComPtr<ID3D12VideoEncoder> encoder;
    ComPtr<ID3D12VideoEncoderHeap> heap;
    UINT logCols = 0, logRows = 0;
    bool order = false, cdef = false;
    D3D12_VIDEO_ENCODER_AV1_TX_MODE tx[2] = {};
    Encoder(UINT w, UINT h, UINT fps, UINT qp, UINT mode = SDR8, bool probe = false)
        : color(mode), fmt(videoFormat(mode)) {
        CHECK(device->QueryInterface(IID_PPV_ARGS(&vd)));
        profile.DataSize = sizeof(avProfile);
        profile.pAV1Profile = &avProfile;
        level.DataSize = sizeof(avLevel);
        level.pAV1LevelSetting = &avLevel;
        D3D12_FEATURE_DATA_VIDEO_ENCODER_CODEC_CONFIGURATION_SUPPORT cc = {};
        cc.Codec = codec;
        cc.Profile = profile;
        cc.CodecSupportLimits.DataSize = sizeof(caps);
        cc.CodecSupportLimits.pAV1Support = &caps;
        CHECK(
            vd->CheckFeatureSupport(D3D12_FEATURE_VIDEO_ENCODER_CODEC_CONFIGURATION_SUPPORT, &cc, sizeof cc));
        VALID(cc.IsSupported);
        avConfig.FeatureFlags = caps.RequiredFeatureFlags;
        constexpr UINT orderFlag = D3D12_VIDEO_ENCODER_AV1_FEATURE_FLAG_ORDER_HINT_TOOLS;
        constexpr UINT cdefFlag = D3D12_VIDEO_ENCODER_AV1_FEATURE_FLAG_CDEF_FILTERING;
        // Never emit headers for a mandatory tool we cannot serialize.
        VALID(!(avConfig.FeatureFlags & ~(orderFlag | cdefFlag)));
        order = avConfig.FeatureFlags & orderFlag;
        cdef = avConfig.FeatureFlags & cdefFlag;
        avConfig.OrderHintBitsMinus1 = order ? 7 : 0;
        VALID(caps.SupportedInterpolationFilters &
              D3D12_VIDEO_ENCODER_AV1_INTERPOLATION_FILTERS_FLAG_SWITCHABLE);
        for (UINT kind = 0; kind < 2; ++kind) {
            const auto modes = caps.SupportedTxModes[kind];
            VALID(modes & (D3D12_VIDEO_ENCODER_AV1_TX_MODE_FLAG_SELECT |
                           D3D12_VIDEO_ENCODER_AV1_TX_MODE_FLAG_LARGEST));
            tx[kind] = (modes & D3D12_VIDEO_ENCODER_AV1_TX_MODE_FLAG_SELECT)
                           ? D3D12_VIDEO_ENCODER_AV1_TX_MODE_SELECT
                           : D3D12_VIDEO_ENCODER_AV1_TX_MODE_LARGEST;
        }
        config.DataSize = sizeof(avConfig);
        config.pAV1Config = &avConfig;
        gop = {fps, 1};
        seq.CodecGopSequence.DataSize = sizeof(gop);
        seq.CodecGopSequence.pAV1SequenceStructure = &gop;
        seq.PictureTargetResolution = res = {w, h};
        quant = {qp, qp, qp};
        auto &rc = seq.RateControl;
        rc.Mode = D3D12_VIDEO_ENCODER_RATE_CONTROL_MODE_CQP;
        rc.TargetFrameRate = {fps, 1};
        rc.ConfigParams.DataSize = sizeof(quant);
        rc.ConfigParams.pConfiguration_CQP = &quant;
        D3D12_FEATURE_DATA_VIDEO_ENCODER_SUPPORT1 support = {};
        support.Codec = codec;
        support.InputFormat = fmt;
        support.CodecConfiguration = config;
        support.CodecGopSequence = seq.CodecGopSequence;
        support.RateControl = rc;
        support.ResolutionsListCount = 1;
        support.pResolutionList = &res;
        const UINT sx = (w + 63) / 64, sy = (h + 63) / 64;
        while ((64u << logCols) < sx)
            ++logCols;
        while ((2304u << (logCols + logRows)) < sx * sy)
            ++logRows;
        tiles.ColCount = 1u << logCols;
        tiles.RowCount = 1u << logRows;
        if (logCols + logRows) {
            seq.SelectedLayoutMode = D3D12_VIDEO_ENCODER_FRAME_SUBREGION_LAYOUT_MODE_UNIFORM_GRID_PARTITION;
            support.SubregionFrameEncoding = seq.SelectedLayoutMode;
        }
        auto layout = [](UINT length, UINT count, UINT64 *parts) {
            const auto part = (length + count - 1) / count;
            for (UINT i = 0; i < count; ++i)
                parts[i] = std::min(part, length - i * part);
        };
        layout(sx, (UINT)tiles.ColCount, tiles.ColWidths);
        layout(sy, (UINT)tiles.RowCount, tiles.RowHeights);
        seq.FrameSubregionsLayoutData.DataSize = sizeof(tiles);
        seq.FrameSubregionsLayoutData.pTilesPartition_AV1 = &tiles;
        support.SubregionFrameEncodingData = seq.FrameSubregionsLayoutData;
        support.MaxReferenceFramesInDPB = 1;
        support.SuggestedProfile = profile;
        support.SuggestedLevel = level;
        D3D12_FEATURE_DATA_VIDEO_ENCODER_RESOLUTION_SUPPORT_LIMITS limits = {};
        support.pResolutionDependentSupport = &limits;
        CHECK(vd->CheckFeatureSupport(D3D12_FEATURE_VIDEO_ENCODER_SUPPORT1, &support, sizeof support));
        VALID(support.SupportFlags & D3D12_VIDEO_ENCODER_SUPPORT_FLAG_GENERAL_SUPPORT_OK);
        if (probe)
            return;
        D3D12_VIDEO_ENCODER_DESC desc = {};
        desc.EncodeCodec = codec;
        desc.EncodeProfile = profile;
        desc.InputFormat = fmt;
        desc.CodecConfiguration = config;
        CHECK(vd->CreateVideoEncoder(&desc, IID_PPV_ARGS(&encoder)));
        D3D12_VIDEO_ENCODER_HEAP_DESC hd = {};
        hd.EncodeCodec = codec;
        hd.EncodeProfile = profile;
        hd.EncodeLevel = level;
        hd.ResolutionsListCount = 1;
        hd.pResolutionList = &res;
        CHECK(vd->CreateVideoEncoderHeap(&hd, IID_PPV_ARGS(&heap)));
        allocate(support.SupportFlags);
        ++vram::encoders;
    }
#include "encode.h"
};
#include "compute.h"
#include "capture.h"
#include "decode.h"
#include "hdr.h"
// Bit n corresponds to the nth FPS choice. Query coded dimensions and
// encoder tool restrictions, without allocating a video heap per probe.
API UINT oz_rates18(UINT w, UINT h, UINT mode, UINT encode) {
    if (w < 16 || h < 16 || w > 8192 || h > 8192 || w * h > 8192 * 4320 || mode > HDR10)
        return 0;
    w = (w + 63) & ~63u;
    h = (h + 15) & ~15u;
    UINT mask = 0;
    try {
        DeviceUser scope;
        ComPtr<ID3D12VideoDevice> vd;
        CHECK(device->QueryInterface(IID_PPV_ARGS(&vd)));
        constexpr UINT rates[] = {15, 24, 30, 45, 60};
        for (UINT n = 0; n < 5; ++n) {
            if (encode) {
                try {
                    Encoder test(w, h, rates[n], 96, mode, true);
                } catch (...) {
                    continue;
                }
            } else {
                D3D12_FEATURE_DATA_VIDEO_DECODE_SUPPORT q = {};
                q.Configuration.DecodeProfile = D3D12_VIDEO_DECODE_PROFILE_AV1_PROFILE0;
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
    return mask;
}
API UINT oz_hdr_active() {
    ComPtr<IDXGIFactory2> f;
    if (FAILED(CreateDXGIFactory2(0, IID_PPV_ARGS(&f))))
        return 0;
    return hdrEnabled(f.Get(), MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY));
}
#ifdef PROBE
static bool encodeTest(Encoder &e, Picture frame) {
    VALID(e.push(frame, false));
    int key = 0;
    while (!e.pop(&key))
        Sleep(1);
    return key != 0;
}
static Tex decodeTest(Decoder &d, Bytes &bytes, bool key, UINT w, UINT h, Tex &image, UINT mode = SDR8) {
    VALID(d.push(bytes.data(), int(bytes.size()), key, w, h, mode));
    Tex hdr;
    while (!d.pop(&image, &hdr))
        Sleep(1);
    return hdr;
}
int main(int argc, char **argv) {
    ComPtr<ID3D12Debug> debug;
    if (SUCCEEDED(D3D12GetDebugInterface(IID_PPV_ARGS(&debug))))
        debug->EnableDebugLayer();
    std::unique_ptr<DeviceUser> scope;
    try {
        scope = std::make_unique<DeviceUser>();
        ComPtr<ID3D11Device> d;
        CHECK(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                                nullptr, 0, D3D11_SDK_VERSION, &d, nullptr, nullptr));
        ComPtr<ID3D11Texture2D> original;
        D3D11_TEXTURE2D_DESC desc = {1920,
                                     1080,
                                     1,
                                     1,
                                     DXGI_FORMAT_R16G16B16A16_FLOAT,
                                     {1, 0},
                                     D3D11_USAGE_DEFAULT,
                                     D3D11_BIND_SHADER_RESOURCE,
                                     0,
                                     0};
        CHECK(d->CreateTexture2D(&desc, nullptr, &original));
        Capture cap(original.Get(), 1920, 1080);
        cap.submit(original.Get());
        cap.scale();
        cap.thumb(640, 360);
        Decoder decoder;
        decoder.open();
        ComPtr<IDXGIFactory4> factory;
        ComPtr<IDXGIAdapter1> adapter;
        DXGI_ADAPTER_DESC1 gpu = {};
        CHECK(CreateDXGIFactory1(IID_PPV_ARGS(&factory)));
        CHECK(factory->EnumAdapterByLuid(device->GetAdapterLuid(), IID_PPV_ARGS(&adapter)));
        CHECK(adapter->GetDesc1(&gpu));
        printf("Primary HDR active: %d\n",
               hdrEnabled(factory.Get(), MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY)));
        printf("AV1 adapter: %ls\n", gpu.Description);
        Encoder e(5120, 1440, 60, 90);
        Capture src(nullptr, 5120, 1440);
        if (argc != 2 && argc != 3)
            return 2;
        FILE *file = fopen(argv[1], "wb");
        VALID(file);
        for (int i = 0; i < 4; i++) {
            auto frame = src.scale(1 + i % 2);
            CHECK(e.cmd.queue->Wait(frame->ready.Get(), frame->point));
            bool key = encodeTest(e, frame);
            Tex image;
            decodeTest(decoder, e.packet, key, 5120, 1440, image);
            for (UINT x : {16u, 4112u}) {
                uint8_t c[4] = {};
                VALID(oz_pixel(image.Get(), x, 16, c));
                printf("%d x=%u RGB %u %u %u\n", i, x, c[0], c[1], c[2]);
                VALID(abs(int(c[0]) - (i % 2 ? 230 : 120)) < 24);
            }
            fwrite(e.packet.data(), 1, e.packet.size(), file);
        }
        fclose(file);
        HdrWindow check;
        int repaints = 0;
        if (argc == 3)
            VALID(check.open(3840, 2160));
        for (UINT mode : {SDR10, HDR10}) {
            Encoder enc(3840, 2160, 60, 80, mode);
            Capture source(nullptr, 3840, 2160, mode);
            for (int i = 0; i < (mode == HDR10 ? 8 : 6); i++) {
                if (i == 6) {
                    oz_hdr71(&decoder, 0);
                    VALID(!media71::hdrHeld.load());
                } else if (i == 7) {
                    oz_hdr71(&decoder, 1);
                }
                auto pixels = source.scale(1 + i % 2);
                CHECK(enc.cmd.queue->Wait(pixels->ready.Get(), pixels->point));
                bool key = encodeTest(enc, pixels);
                Tex view;
                Tex hdr = decodeTest(decoder, enc.packet, key, 3840, 2160, view, mode);
                uint8_t c[4] = {};
                VALID(oz_pixel(view.Get(), 16, 16, c));
                printf("4K mode %u frame %u: SDR RGB %u %u %u", mode, i, c[0], c[1], c[2]);
                if (mode == HDR10 && i == 6) {
                    VALID(!hdr && !media71::hdrHeld.load() && c[0] > 245 && c[1] > 245 && c[2] > 245);
                } else if (mode == HDR10) {
                    VALID(hdr);
                    if (argc == 3) {
                        auto image = hdr.Get();
                        const UINT64 serial = i + 1;
                        int result = check.present(image, serial);
                        VALID(result == 1 || result == 2);
                        if (check.lastPresented == serial) {
                            auto submitted = check.buffers->copy.tick;
                            VALID(check.present(image, serial) == 1);
                            VALID(check.buffers->copy.tick == submitted);
                            ++repaints;
                        } else {
                            VALID(check.lastPresented < serial);
                        }
                    }
                    uint16_t half[4] = {};
                    VALID(oz_pixel(hdr.Get(), 16, 16, (uint8_t *)half));
                    printf(" scRGB %x %x %x", half[0], half[1], half[2]);
                    for (UINT j = 0; j < 3; j++)
                        VALID(half[j] > 0x4900 && half[j] < 0x4b80 && c[j] > 245);
                } else
                    VALID(!hdr && abs(int(c[0]) - (i % 2 ? 230 : 120)) < 24);
                puts("");
            }
        }
        if (argc == 3) {
            printf("HDR repaints without another copy: %d\n", repaints);
            VALID(repaints > 0);
        }
        ComPtr<ID3D12InfoQueue> info;
        if (SUCCEEDED(device->QueryInterface(IID_PPV_ARGS(&info)))) {
            VALID(!info->GetNumStoredMessagesAllowedByRetrievalFilter());
        }
        return 0;
    } catch (...) {
        ComPtr<ID3D12InfoQueue> info;
        if (device && SUCCEEDED(device->QueryInterface(IID_PPV_ARGS(&info))))
            for (UINT i = 0; i < info->GetNumStoredMessages(); i++) {
                SIZE_T size = 0;
                info->GetMessage(i, nullptr, &size);
                Bytes v(size);
                auto msg = (D3D12_MESSAGE *)v.data();
                info->GetMessage(i, msg, &size);
                fprintf(stderr, "%s\n", msg->pDescription);
            }
        return 1;
    }
}
#endif
