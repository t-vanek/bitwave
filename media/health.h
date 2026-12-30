#pragma once
#include <atomic>

namespace media71 {
static std::atomic_uint64_t hdrHeld, hdrAllocated, hdrReleased, sdrOnly;
static std::atomic_uint64_t waitCreated, waitReused, outstanding, losses;
static std::atomic_bool lost;
static bool detached = false; // protected by initLock
// Only change while no DeviceUser exists. A re-created device can have
// the same LUID after driver recovery but different encoder capabilities.
static UINT64 binding = 0;
static bool matchingQueue(ID3D12Device *d, ID3D12CommandQueue *q) {
    ComPtr<ID3D12Device> parent;
    ComPtr<IUnknown> owner, expected;
    return d && q && SUCCEEDED(d->GetDeviceRemovedReason()) &&
        q->GetDesc().Type == D3D12_COMMAND_LIST_TYPE_DIRECT &&
        SUCCEEDED(q->GetDevice(IID_PPV_ARGS(&parent))) && SUCCEEDED(parent.As(&owner)) &&
        SUCCEEDED(d->QueryInterface(IID_PPV_ARGS(&expected))) && owner.Get() == expected.Get();
}
static void removed() noexcept {
    if (!lost.exchange(true))
        ++losses;
}
// A stream can retire immediately after removal while a scheduled wait
// still owns a fence. Completion::fire drops that COM reference first.
static bool busy() noexcept { return users || outstanding.load(); } // under initLock
static void retryRetirements() noexcept;
} // namespace media71

// No new device, adapter or queue on a diagnostic poll. A stale non-owning
// binding is replaced only by Rust, after the last native user has retired.
API int oz_health71() {
    std::unique_lock lock(initLock, std::try_to_lock);
    if (lock.owns_lock()) {
        auto active = device ? device : boundDevice;
        if (active && FAILED(active->GetDeviceRemovedReason()))
            media71::removed();
    }
    return media71::lost.load() ? 1 : 0;
}
API int oz_rebind71(ID3D12Device *d, ID3D12CommandQueue *q) {
    media71::retryRetirements();
    std::lock_guard lock(initLock);
    if (media71::busy())
        return 0;
    if (!media71::matchingQueue(d, q))
        return -1;
    vram::reset();
    ++media71::binding;
    boundDevice = d;
    boundQueue = q;
    media71::detached = false;
    media71::lost = false;
    return 1;
}
API int oz_unbind71() {
    media71::retryRetirements();
    std::lock_guard lock(initLock);
    if (media71::busy())
        return 0;
    media71::detached = true;
    boundDevice = nullptr;
    boundQueue = nullptr;
    vram::reset();
    return 1;
}
API void oz_stats71(UINT64 *out) {
    if (!out)
        return;
    out[0] = media71::hdrHeld.load();
    out[1] = media71::hdrAllocated.load();
    out[2] = media71::hdrReleased.load();
    out[3] = media71::sdrOnly.load();
    out[4] = media71::waitCreated.load();
    out[5] = media71::waitReused.load();
    out[6] = media71::outstanding.load();
    out[7] = media71::losses.load();
}
