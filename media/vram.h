#pragma once
#include <atomic>
#include "av1_buffers.h"

namespace vram {
static std::atomic_uint64_t shrinks, extraCopies, encoders, reconfigurations, tightFrames;
static std::atomic_uint64_t nextCheck;
static std::atomic_bool tight;
// Guard the adapter and the matched usage/budget pair with initLock. Never
// keep an adapter alive through DLL detach or create a device just to sample.
static IDXGIAdapter3 *adapter = nullptr;
static UINT64 used = 0, budget = 0;
static void reset() {
    if (adapter)
        adapter->Release();
    adapter = nullptr;
    used = budget = 0;
    tight = false;
    nextCheck = 0;
}
static void refresh(UINT64 now) {
    if (now < nextCheck.load(std::memory_order_relaxed))
        return;
    nextCheck.store(now + 750, std::memory_order_relaxed);
    auto active = device ? device : boundDevice;
    if (!active)
        return;
    ComPtr<IDXGIAdapter3> temporary;
    if (!adapter) {
        ComPtr<IDXGIFactory4> factory;
        if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory))) ||
            FAILED(factory->EnumAdapterByLuid(active->GetAdapterLuid(), IID_PPV_ARGS(&temporary))))
            return;
        if (users)
            adapter = temporary.Detach();
    }
    DXGI_QUERY_VIDEO_MEMORY_INFO info = {};
    auto source = adapter ? adapter : temporary.Get();
    if (FAILED(source->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &info))) {
        used = budget = 0;
        tight = false;
        return;
    }
    used = info.CurrentUsage;
    budget = info.Budget;
    tight = av1_buffers::congested(used, budget, tight.load(std::memory_order_relaxed));
}
static bool underPressure() {
    const auto now = GetTickCount64();
    if (now >= nextCheck.load(std::memory_order_relaxed)) {
        std::unique_lock lock(initLock, std::try_to_lock);
        if (lock.owns_lock())
            refresh(now);
    }
    return tight.load(std::memory_order_relaxed);
}
} // namespace vram
// Timing-critical queue decisions must not wait for device initialization.
API UINT oz_pressure70() {
    return vram::underPressure() ? 1u : 0u;
}
API void oz_memory70(UINT64 *out) {
    if (!out)
        return;
    {
        std::lock_guard lock(initLock);
        vram::refresh(GetTickCount64());
        out[0] = vram::used;
        out[1] = vram::budget;
        out[2] = vram::tight.load();
    }
    out[3] = vram::shrinks.load();
    out[4] = vram::extraCopies.load();
    out[5] = vram::encoders.load();
    out[6] = vram::reconfigurations.load();
    out[7] = vram::tightFrames.load();
}
