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

// Keep prediction independent of committed capacity. A large keyframe should
// neither inflate the next inter readback nor be forgotten before the next GOP.
struct Forecast {
    UINT bytes[2] = {65536, 262144};
    constexpr void observe(bool key, UINT actual) {
        const UINT low = key ? 262144u : 65536u;
        const UINT padded = (actual + actual / 4 + 4095u) & ~4095u;
        auto &predicted = bytes[key];
        predicted = std::max({low, padded, predicted - predicted / 4});
    }
};

struct Capacity {
    UINT quiet = 0;
    // Sample only when a slot is about to be reused, after the last GPU
    // consumer completed. Isolated large frames must not cause resize thrash.
    constexpr UINT target(UINT current, UINT requested, bool tight) {
        const UINT next = std::max(65536u, std::bit_ceil(requested));
        if (next > current || next > current / 4) {
            quiet = 0;
            return std::max(current, next);
        }
        if (++quiet < (tight ? 12u : 90u))
            return current;
        quiet = 0;
        return next;
    }
};

constexpr bool congested(UINT64 usage, UINT64 budget, bool wasTight) {
    if (!budget)
        return false;
    return wasTight ? usage > budget - budget / 5 : usage >= budget - budget / 10;
}
} // namespace av1_buffers
