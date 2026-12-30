#pragma once
namespace av1_buffers {
// A drained decoder may alternate just two surfaces under pressure. Keep
// the full submission capacity in case more packets arrive before a pop.
template <UINT Depth> struct DisplayRing {
    static_assert(Depth >= 2);
    UINT first = 0, queued = 0, grace = 0;
    constexpr UINT index(UINT offset = 0) const { return (first + offset) % Depth; }
    constexpr void pop() {
        first = index(1);
        --queued;
    }
    constexpr bool trim(bool tight) {
        if (!tight)
            return false;
        // A consumer submitting bursts of 3-4 frames still needs these
        // surfaces. Avoid reallocating them on every burst under pressure.
        if (queued && index(queued) >= 2)
            grace = 24;
        if (queued)
            return false;
        first %= 2;
        if (grace) {
            --grace;
            return false;
        }
        return true;
    }
};

struct HdrOutput {
    bool enabled = true;
    UINT64 retryAt = 0;
    constexpr bool requested(bool sourceHdr, UINT64 now) const {
        return sourceHdr && enabled && now >= retryAt;
    }
    constexpr void defer(UINT64 now) { retryAt = now + 2000; }
};

constexpr bool congested(UINT64 usage, UINT64 budget, bool wasTight) {
    if (!budget)
        return false;
    return wasTight ? usage > budget - budget / 5 : usage >= budget - budget / 10;
}
} // namespace av1_buffers
