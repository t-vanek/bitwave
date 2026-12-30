#pragma once
#include "kernels.h"
struct Compute {
    Graphics cmd;
    ComPtr<ID3D12RootSignature> root;
    ComPtr<ID3D12PipelineState> pipeline;
    ComPtr<ID3D12DescriptorHeap> heap;
    Tex image, hdr;
    UINT w = 0, h = 0;
    ~Compute() {
        if (hdr) {
            --media71::hdrHeld;
            ++media71::hdrReleased;
        }
    }
    D3D12_CPU_DESCRIPTOR_HANDLE slot(UINT n) const {
        auto p = heap->GetCPUDescriptorHandleForHeapStart();
        p.ptr += n * device->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        return p;
    }
    void setup(media_cs::Kernel kernel, const Compute *reuse = nullptr) {
        const bool preview = kernel == media_cs::Kernel::Preview;
        const bool render = preview || kernel == media_cs::Kernel::Display;
        cmd.create(render ? D3D12_COMMAND_LIST_TYPE_DIRECT : D3D12_COMMAND_LIST_TYPE_COMPUTE,
                   render ? displayQueue : nullptr, render ? (preview ? Preview : Display) : Pack);
        D3D12_DESCRIPTOR_HEAP_DESC hd = {D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 5,
                                         D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE};
        CHECK(device->CreateDescriptorHeap(&hd, IID_PPV_ARGS(&heap)));
        if (reuse) {
            root = reuse->root;
            pipeline = reuse->pipeline;
        } else {
            D3D12_DESCRIPTOR_RANGE ranges[] = {{D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 2, 0, 0, 0},
                                               {D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 3, 0, 0, 2}};
            D3D12_ROOT_PARAMETER params[2] = {};
            params[0].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
            params[0].DescriptorTable = {2, ranges};
            params[1].ParameterType = D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS;
            params[1].Constants = {0, 0, 9};
            D3D12_ROOT_SIGNATURE_DESC rd = {2, params};
            ComPtr<ID3DBlob> sig, err;
            CHECK(D3D12SerializeRootSignature(&rd, D3D_ROOT_SIGNATURE_VERSION_1, &sig, &err));
            CHECK(device->CreateRootSignature(0, sig->GetBufferPointer(), sig->GetBufferSize(),
                                              IID_PPV_ARGS(&root)));
            D3D12_COMPUTE_PIPELINE_STATE_DESC p = {};
            p.pRootSignature = root.Get();
#ifdef BITWAVE_EMBEDDED_CS
            p.CS = media_cs::bytecode[static_cast<unsigned>(kernel)];
#else
            // Standalone diagnostics can still be built without the generated header.
            ComPtr<ID3DBlob> code;
            auto hr = media_cs::compile(kernel, &code, &err);
            if (FAILED(hr) && err)
                fprintf(stderr, "%s\n", (char *)err->GetBufferPointer());
            CHECK(hr);
            p.CS = {code->GetBufferPointer(), code->GetBufferSize()};
#endif
            CHECK(device->CreateComputePipelineState(&p, IID_PPV_ARGS(&pipeline)));
        }
        view(nullptr, DXGI_FORMAT_R8G8B8A8_UNORM, 0);
        view(nullptr, DXGI_FORMAT_R8G8_UNORM, 1);
        raw(nullptr, 4);
        target(nullptr);
        target(nullptr, true);
    }
    void view(ID3D12Resource *input, DXGI_FORMAT fmt, UINT plane) {
        D3D12_SHADER_RESOURCE_VIEW_DESC d = {};
        d.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
        d.Format = fmt;
        d.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        d.Texture2D.MipLevels = 1;
        d.Texture2D.PlaneSlice = input ? plane : 0;
        device->CreateShaderResourceView(input, &d, slot(plane));
    }
    void raw(ID3D12Resource *buf, UINT bytes) {
        D3D12_UNORDERED_ACCESS_VIEW_DESC d = {};
        d.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
        d.Format = DXGI_FORMAT_R32_TYPELESS;
        d.Buffer.NumElements = bytes / 4;
        d.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
        device->CreateUnorderedAccessView(buf, nullptr, &d, slot(2));
    }
    void target(ID3D12Resource *tex, bool linear = false) {
        D3D12_UNORDERED_ACCESS_VIEW_DESC d = {};
        d.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D;
        d.Format = linear ? DXGI_FORMAT_R16G16B16A16_FLOAT : DXGI_FORMAT_R8G8B8A8_UNORM;
        device->CreateUnorderedAccessView(tex, nullptr, &d, slot(linear ? 4 : 3));
    }
    // Only the owner of a completed slot may modify its descriptors. The UI
    // and swap chain keep independent COM references until their copies end.
    void dropHdr() {
        if (hdr) {
            target(nullptr, true);
            hdr.Reset();
            --media71::hdrHeld;
            ++media71::hdrReleased;
        }
    }
    void dropOutputs() {
        dropHdr();
        if (image) {
            target(nullptr);
            image.Reset();
        }
        w = h = 0;
    }
    void resize(UINT width, UINT height, bool high = false) {
        if (w != width || h != height) {
            dropOutputs();
            image = texture(width, height, DXGI_FORMAT_R8G8B8A8_UNORM,
                            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS |
                                D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS);
            target(image.Get());
            w = width;
            h = height;
        }
        if (!high)
            dropHdr();
        else if (!hdr) {
            hdr = texture(width, height, DXGI_FORMAT_R16G16B16A16_FLOAT,
                          D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, 1, true);
            if (hdr) {
                ++media71::hdrHeld;
                ++media71::hdrAllocated;
                target(hdr.Get(), true);
            }
        }
    }
    void dispatch(UINT width, UINT height, UINT sw, UINT sh, UINT pitch = 0, UINT plane = 0,
                  UINT synthetic = 0, UINT mode = 0, UINT effect = 0) {
        ID3D12DescriptorHeap *heaps[] = {heap.Get()};
        auto l = cmd.list.Get();
        l->SetDescriptorHeaps(1, heaps);
        l->SetPipelineState(pipeline.Get());
        l->SetComputeRootSignature(root.Get());
        l->SetComputeRootDescriptorTable(0, heap->GetGPUDescriptorHandleForHeapStart());
        UINT args[] = {width, height, sw, sh, pitch, plane, synthetic, mode, effect};
        l->SetComputeRoot32BitConstants(1, 9, args, 0);
        l->Dispatch(pitch ? (width + 63) / 64 * 2 : (width + 15) / 16, (height + 15) / 16, 1);
    }
};
