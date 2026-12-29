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
struct Completion;
// One spare auto-reset event/wait pair per stream. In-flight callbacks own
// the cache independently of the stream, and cached pairs own no GPU objects.
struct WaitCache {
    std::atomic<Completion *> spare{nullptr};
    ~WaitCache();
};
struct Completion {
    ComPtr<ID3D12Fence> fence;
    HANDLE event = nullptr;
    PTP_WAIT wait = nullptr;
    Wake wake = nullptr;
    void *context = nullptr;
    std::shared_ptr<WaitCache> cache;
    ~Completion() {
        if (wait)
            CloseThreadpoolWait(wait);
        if (event)
            CloseHandle(event);
    }
    static void CALLBACK fire(PTP_CALLBACK_INSTANCE, void *raw, PTP_WAIT, TP_WAIT_RESULT) {
        std::unique_ptr<Completion> c(static_cast<Completion *>(raw));
        auto wake = c->wake;
        auto context = c->context;
        auto cache = std::move(c->cache);
        c->fence.Reset();
        c->context = nullptr;
        c->wake = nullptr;
        --media71::outstanding;
        ++callbacks;
        // The wait has consumed the event. A subsequent registration can
        // fire as soon as the pair is published, even inside wake().
        if (cache)
            delete cache->spare.exchange(c.release());
        wake(context);
    }
};
inline WaitCache::~WaitCache() { delete spare.load(); }
struct Point {
    ID3D12Fence *fence = nullptr;
    UINT64 value = 0;
    bool complete() const noexcept {
        if (!value)
            return true;
        auto done = fence->GetCompletedValue();
        if (done == UINT64_MAX)
            media71::removed();
        // Removal also unblocks retirement. Producers reject the sentinel.
        return done >= value;
    }
    bool arm(Wake wake, void *ctx, const std::shared_ptr<WaitCache> &cache = {}) const noexcept {
        if (complete()) {
            wake(ctx);
            return true;
        }
        std::unique_ptr<Completion> c(cache ? cache->spare.exchange(nullptr) : nullptr);
        if (!c) {
            c.reset(new (std::nothrow) Completion);
            if (!c)
                return false;
            c->event = CreateEventW(nullptr, FALSE, FALSE, nullptr);
            if (!c->event)
                return false;
            c->wait = CreateThreadpoolWait(&Completion::fire, c.get(), nullptr);
            if (!c->wait)
                return false;
            ++media71::waitCreated;
        } else {
            ++media71::waitReused;
        }
        c->cache = cache;
        c->fence = fence;
        c->wake = wake;
        c->context = ctx;
        if (FAILED(fence->SetEventOnCompletion(value, c->event)))
            return false;
        ++media71::outstanding;
        auto pending = c.release();
        SetThreadpoolWait(pending->wait, pending->event, nullptr);
        return true;
    }
};
namespace media71 {
static DeviceUser *deferred = nullptr;
// Retry a snapshot without holding initLock. A retry may delete a DeviceUser
// (whose destructor takes the lock), complete synchronously or defer again.
static void retryRetirements() noexcept {
    DeviceUser *list;
    {
        std::lock_guard lock(initLock);
        list = deferred;
        deferred = nullptr;
    }
    while (list) {
        auto item = list;
        list = item->nextDrop;
        item->retryDrop(item);
    }
}
} // namespace media71

// Destruction runs only once every producer has released its resources.
template <class T> void retire(T *p) noexcept {
    auto point = p->pending();
    if (!point.value) {
        delete p;
        return;
    }
    if (point.arm([](void *ctx) { retire(static_cast<T *>(ctx)); }, p))
        return;
    // Removal may race SetEventOnCompletion. The user still pins this
    // device, so checking its status here cannot observe a newer binding.
    if (FAILED(device->GetDeviceRemovedReason())) {
        media71::removed();
        delete p;
    } else if (point.complete()) {
        retire(p);
    } else {
        // Avoid orphaning a native owner forever if removal occurs just
        // after registration failed. No allocations and no CPU fence wait.
        std::lock_guard lock(initLock);
        p->retryDrop = [](DeviceUser *item) noexcept { retire(static_cast<T *>(item)); };
        p->nextDrop = media71::deferred;
        media71::deferred = p;
    }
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
