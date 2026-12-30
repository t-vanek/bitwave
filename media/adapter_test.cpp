// Isolated process. No desktop capture, persistent settings or driver reset.
#include <windows.h>
#include <d3d11.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include <wrl/client.h>
#include <cstdio>
using Microsoft::WRL::ComPtr;
extern "C" __declspec(dllimport) int oz_set_device(ID3D12Device *, ID3D12CommandQueue *);
extern "C" __declspec(dllimport) int oz_rebind71(ID3D12Device *, ID3D12CommandQueue *);
extern "C" __declspec(dllimport) int oz_unbind71();
struct Capture;
extern "C" __declspec(dllimport) Capture *oz_capture17(ID3D11Texture2D *, UINT, UINT, UINT);
extern "C" __declspec(dllimport) void oz_drop_capture(Capture *);
#pragma comment(lib, "d3d11.lib")

#define REQUIRE(expr) do { if (!(expr)) { std::fprintf(stderr, "Failed: %s\n", #expr); return 1; } } while (0)
int main() {
    ComPtr<IDXGIFactory1> factory;
    REQUIRE(SUCCEEDED(CreateDXGIFactory1(IID_PPV_ARGS(&factory))));
    ComPtr<ID3D12Device> devices[2];
    ComPtr<ID3D11Texture2D> sources[2];
    UINT count = 0;
    for (UINT i = 0; count < 2; ++i) {
        ComPtr<IDXGIAdapter1> adapter;
        const auto hr = factory->EnumAdapters1(i, &adapter);
        if (hr == DXGI_ERROR_NOT_FOUND) break;
        REQUIRE(SUCCEEDED(hr));
        DXGI_ADAPTER_DESC1 desc{};
        REQUIRE(SUCCEEDED(adapter->GetDesc1(&desc)));
        if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) continue;
        if (FAILED(D3D12CreateDevice(adapter.Get(), D3D_FEATURE_LEVEL_11_0,
                                     IID_PPV_ARGS(&devices[count])))) continue;
        ComPtr<ID3D11Device> input;
        REQUIRE(SUCCEEDED(D3D11CreateDevice(adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0, D3D11_SDK_VERSION, &input, nullptr, nullptr)));
        D3D11_TEXTURE2D_DESC image{};
        image.Width = 256;
        image.Height = 144;
        image.MipLevels = image.ArraySize = image.SampleDesc.Count = 1;
        image.Format = DXGI_FORMAT_R16G16B16A16_FLOAT;
        image.BindFlags = D3D11_BIND_SHADER_RESOURCE;
        REQUIRE(SUCCEEDED(input->CreateTexture2D(&image, nullptr, &sources[count])));
        ++count;
    }
    REQUIRE(count);
    for (UINT pass = 0; pass < 2; ++pass) {
        const auto attach = pass ? oz_rebind71 : oz_set_device;
        auto device = devices[pass % count].Get();
        D3D12_COMMAND_QUEUE_DESC desc{};
        desc.Type = D3D12_COMMAND_LIST_TYPE_COPY;
        ComPtr<ID3D12CommandQueue> copy, other, direct;
        REQUIRE(SUCCEEDED(device->CreateCommandQueue(&desc, IID_PPV_ARGS(&copy))));
        REQUIRE(attach(device, copy.Get()) != 1);
        desc.Type = D3D12_COMMAND_LIST_TYPE_DIRECT;
        if (count == 2) {
            REQUIRE(SUCCEEDED(devices[1-pass]->CreateCommandQueue(&desc, IID_PPV_ARGS(&other))));
            REQUIRE(attach(device, other.Get()) != 1);
        }
        REQUIRE(SUCCEEDED(device->CreateCommandQueue(&desc, IID_PPV_ARGS(&direct))));
        REQUIRE(attach(device, direct.Get()) == 1);
        if (count == 2) REQUIRE(!oz_capture17(sources[1-pass].Get(), 256, 144, 0));
        auto capture = oz_capture17(sources[pass % count].Get(), 256, 144, 0);
        REQUIRE(capture);
        oz_drop_capture(capture);
        REQUIRE(oz_unbind71() == 1);
    }
    std::printf("DX12 bind/rebind OK, foreign queue and D3D11 texture: %s\n",
                count == 2 ? "rejected on both adapters" : "skipped (one adapter)");
}
