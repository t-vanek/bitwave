#pragma once
#include <atomic>
#include <memory>

constexpr UINT Depth = 4;
enum Stage : UINT { Pack, Readback, Upload, Display, Preview, Present, StageCount };
static std::atomic_uint64_t elapsedUs[StageCount], callbacks, blocking, pressure;
API void oz_metrics19(UINT64 *out) {
    for (UINT i = 0; i < StageCount; ++i)
        out[i] = elapsedUs[i].load();
    out[6] = callbacks.load();
    out[7] = blocking.load();
    out[8] = pressure.load();
}
static uint8_t *mapped(ID3D12Resource *resource, bool upload = false) {
    uint8_t *p = nullptr;
    D3D12_RANGE empty = {};
    CHECK(resource->Map(0, upload ? &empty : nullptr, (void **)&p));
    return p;
}
using Wake = void (*)(void *);
struct Completion {
    ComPtr<ID3D12Fence> fence;
    HANDLE event;
    Wake wake;
    void *context;
    static void CALLBACK fire(PTP_CALLBACK_INSTANCE, void *raw, PTP_WAIT wait, TP_WAIT_RESULT) {
        std::unique_ptr<Completion> c(static_cast<Completion *>(raw));
        CloseThreadpoolWait(wait);
        CloseHandle(c->event);
        ++callbacks;
        c->wake(c->context);
    }
};
struct Point {
    ID3D12Fence *fence = nullptr;
    UINT64 value = 0;
    bool complete() const noexcept { return !value || fence->GetCompletedValue() >= value; }
    bool arm(Wake wake, void *ctx) const noexcept {
        if (complete()) {
            wake(ctx);
            return true;
        }
        auto c =
            new (std::nothrow) Completion{fence, CreateEventW(nullptr, FALSE, FALSE, nullptr), wake, ctx};
        if (!c)
            return false;
        auto wait = c->event ? CreateThreadpoolWait(&Completion::fire, c, nullptr) : nullptr;
        if (!wait || FAILED(fence->SetEventOnCompletion(value, c->event))) {
            if (wait)
                CloseThreadpoolWait(wait);
            if (c->event)
                CloseHandle(c->event);
            delete c;
            return false;
        }
        SetThreadpoolWait(wait, c->event, nullptr);
        return true;
    }
};
// Destruction runs only once every producer has released its resources.
// On event allocation failure retain the object rather than release a live GPU allocation.
template <class T> void retire(T *p) noexcept {
    auto point = p->pending();
    if (!point.value) {
        delete p;
        return;
    }
    if (!point.arm([](void *ctx) { retire(static_cast<T *>(ctx)); }, p))
        fprintf(stderr, "DX12 retirement registration failed\n");
}
struct Timings {
    ComPtr<ID3D12QueryHeap> heap;
    Tex readback;
    UINT64 *values = nullptr, hz = 0;
    Stage stage = StageCount;
    void setup(ID3D12CommandQueue *queue, Stage which) {
        auto type = queue->GetDesc().Type;
        bool copy = type == D3D12_COMMAND_LIST_TYPE_COPY;
        if (which == StageCount)
            return;
        if (copy) {
            D3D12_FEATURE_DATA_D3D12_OPTIONS3 options = {};
            if (FAILED(device->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS3, &options, sizeof options)) ||
                !options.CopyQueueTimestampQueriesSupported)
                return;
        }
        if (FAILED(queue->GetTimestampFrequency(&hz)) || !hz)
            return;
        D3D12_QUERY_HEAP_DESC desc = {copy ? D3D12_QUERY_HEAP_TYPE_COPY_QUEUE_TIMESTAMP
                                           : D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                                      Depth * 2, 0};
        if (FAILED(device->CreateQueryHeap(&desc, IID_PPV_ARGS(&heap))))
            return;
        readback = buffer(Depth * 16, true);
        values = (UINT64 *)mapped(readback.Get());
        stage = which;
    }
    void sample(UINT i) {
        if (!values)
            return;
        auto start = values[2 * i], end = values[2 * i + 1];
        if (end >= start)
            elapsedUs[stage] = UINT64((end - start) * 1000000.0 / hz + 0.5);
    }
};
