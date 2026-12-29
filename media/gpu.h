#pragma once
static Tex resource(D3D12_RESOURCE_DESC desc, D3D12_RESOURCE_STATES state = D3D12_RESOURCE_STATE_COMMON,
                    D3D12_HEAP_TYPE type = D3D12_HEAP_TYPE_DEFAULT,
                    D3D12_HEAP_FLAGS flags = D3D12_HEAP_FLAG_NONE, bool optional = false) {
    D3D12_HEAP_PROPERTIES heap = {type};
    Tex result;
    auto hr = device->CreateCommittedResource(&heap, flags, &desc, state, nullptr, IID_PPV_ARGS(&result));
    if (optional && hr == E_OUTOFMEMORY)
        return {};
    CHECK(hr);
    return result;
}
static Tex texture(UINT w, UINT h, DXGI_FORMAT format, D3D12_RESOURCE_FLAGS flags = D3D12_RESOURCE_FLAG_NONE,
                   UINT layers = 1, bool optional = false) {
    D3D12_RESOURCE_DESC d = {
        D3D12_RESOURCE_DIMENSION_TEXTURE2D, 0,    w, h, (UINT16)layers, 1, format, {1, 0},
        D3D12_TEXTURE_LAYOUT_UNKNOWN,       flags};
    return resource(d, D3D12_RESOURCE_STATE_COMMON, D3D12_HEAP_TYPE_DEFAULT, D3D12_HEAP_FLAG_NONE, optional);
}
static Tex buffer(UINT bytes, bool read = false, D3D12_RESOURCE_FLAGS flags = D3D12_RESOURCE_FLAG_NONE) {
    D3D12_RESOURCE_DESC d = {
        D3D12_RESOURCE_DIMENSION_BUFFER, 0,    bytes, 1, 1, 1, DXGI_FORMAT_UNKNOWN, {1, 0},
        D3D12_TEXTURE_LAYOUT_ROW_MAJOR,  flags};
    return resource(d, read ? D3D12_RESOURCE_STATE_COPY_DEST : D3D12_RESOURCE_STATE_COMMON,
                    read ? D3D12_HEAP_TYPE_READBACK : D3D12_HEAP_TYPE_DEFAULT);
}
#include "async.h"
template <class T> struct Commands {
    ComPtr<ID3D12CommandQueue> queue;
    // A command list can be reset after submission, an allocator only
    // after its own fence. Allow four outstanding submissions per queue.
    ComPtr<ID3D12CommandAllocator> allocators[Depth];
    UINT64 slotFence[Depth] = {};
    ComPtr<T> list;
    ComPtr<ID3D12Fence> fence;
    UINT64 tick = 0;
    Timings timing;
    Point point() const { return {fence.Get(), tick}; }
    Point pending() const { return point().complete() ? Point{} : point(); }
    bool available() const { return Point{fence.Get(), slotFence[tick % Depth]}.complete(); }
    void create(D3D12_COMMAND_LIST_TYPE type, ID3D12CommandQueue *shared = nullptr,
                Stage stage = StageCount) {
        D3D12_COMMAND_QUEUE_DESC desc = {type};
        if (shared)
            queue = shared;
        else
            CHECK(device->CreateCommandQueue(&desc, IID_PPV_ARGS(&queue)));
        CHECK(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&fence)));
        timing.setup(queue.Get(), stage);
        for (auto &a : allocators)
            CHECK(device->CreateCommandAllocator(type, IID_PPV_ARGS(&a)));
        CHECK(device->CreateCommandList(0, type, allocators[0].Get(), nullptr, IID_PPV_ARGS(&list)));
        CHECK(list->Close());
    }
    template <class U> void after(const Commands<U> &source) {
        if (source.tick && queue.Get() != source.queue.Get())
            CHECK(queue->Wait(source.fence.Get(), source.tick));
    }
    void begin() {
        auto &allocator = allocators[tick % Depth];
        const auto done = fence->GetCompletedValue();
        if (done == UINT64_MAX)
            media71::removed();
        VALID(!media71::lost.load() && done >= slotFence[tick % Depth]);
        if (slotFence[tick % Depth])
            timing.sample(UINT(tick % Depth));
        CHECK(allocator->Reset());
        if constexpr (std::is_same_v<T, ID3D12GraphicsCommandList>)
            CHECK(list->Reset(allocator.Get(), nullptr));
        else
            CHECK(list->Reset(allocator.Get()));
        if constexpr (std::is_same_v<T, ID3D12GraphicsCommandList>)
            if (timing.heap)
                list->EndQuery(timing.heap.Get(), D3D12_QUERY_TYPE_TIMESTAMP, UINT(tick % Depth) * 2);
    }
    void transition(ID3D12Resource *res, D3D12_RESOURCE_STATES a, D3D12_RESOURCE_STATES b,
                    UINT sub = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES) {
        D3D12_RESOURCE_BARRIER bar = {};
        bar.Transition = {res, sub, a, b};
        list->ResourceBarrier(1, &bar);
    }
    void submit() {
        if constexpr (std::is_same_v<T, ID3D12GraphicsCommandList>) {
            if (timing.heap) {
                UINT n = UINT(tick % Depth) * 2;
                list->EndQuery(timing.heap.Get(), D3D12_QUERY_TYPE_TIMESTAMP, n + 1);
                list->ResolveQueryData(timing.heap.Get(), D3D12_QUERY_TYPE_TIMESTAMP, n, 2,
                                       timing.readback.Get(), n * 8);
            }
        }
        CHECK(list->Close());
        VALID(!media71::lost.load());
        ID3D12CommandList *batch[] = {list.Get()};
        queue->ExecuteCommandLists(1, batch);
        auto hr = queue->Signal(fence.Get(), tick + 1);
        if (FAILED(hr) && FAILED(device->GetDeviceRemovedReason()))
            media71::removed();
        CHECK(hr);
        slotFence[tick % Depth] = tick + 1;
        ++tick;
    }
};
using Graphics = Commands<ID3D12GraphicsCommandList>;
struct Read {
    uint8_t *ptr = nullptr;
    ID3D12Resource *res;
    Read(ID3D12Resource *r, size_t n) : res(r) {
        D3D12_RANGE region = {0, n};
        CHECK(res->Map(0, &region, (void **)&ptr));
    }
    ~Read() {
        D3D12_RANGE empty = {};
        res->Unmap(0, &empty);
    }
};
