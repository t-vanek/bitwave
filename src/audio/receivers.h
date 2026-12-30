// Read-only audio receiver protocols. Hardware IDs and report layouts checked
// against BatteryTray (see docs/audio-devices.md). No user-supplied commands.
#pragma once
#include <algorithm>
#include <atomic>
#include <cstdint>
#include <initializer_list>
#include <vector>

namespace receivers {
using Byte = std::uint8_t;
using Bytes = std::vector<Byte>;
enum class Protocol {
    None,
    Nova5,
    Nova7,
    Nova7Steps,
    ArctisPlus,
    GameBuds,
    NovaPro,
    Elite,
    Omni,
    G533,
    G535,
    GSeries,
    GPro,
    Astro,
    Cloud2,
    Cloud3,
    CloudAlpha,
    Void,
    Bragi,
    Inzone,
    InzoneBuds,
    Rog,
    Cetra,
    CetraOpen,
    Quantum,
    QuantumLegacy,
    Razer,
};
struct Profile {
    Protocol protocol = Protocol::None;
    int page = 0, usage = -1, interface_id = -1;
    bool cable = false;
    bool matches(int mi, int p, int u, int input, int output, int feature) const {
        if (protocol == Protocol::None || (interface_id >= 0 && mi != interface_id) ||
            (usage >= 0 && usage != u))
            return false;
        if (protocol == Protocol::Razer)
            return (p == 0xff14 || p == 0xff00) && input == 64 && output == 64;
        // A zero page in a profile allows only vendor-defined collections.
        if (page ? p != page : p < 0xff00)
            return false;
        if (protocol == Protocol::QuantumLegacy)
            return feature >= 2;
        if (protocol == Protocol::Quantum)
            return feature >= 11 && input >= 16;
        if (protocol == Protocol::Cloud3)
            return (output >= 62 || feature >= 62) && input >= 5;
        if (protocol == Protocol::CloudAlpha)
            return output >= 3 && input >= 4;
        if (protocol == Protocol::Rog || protocol == Protocol::Cetra || protocol == Protocol::CetraOpen)
            return output >= 64 && input >= 9;
        return input >= 3 && output >= 2;
    }
};

inline bool one_of(int pid, std::initializer_list<int> values) {
    return std::find(values.begin(), values.end(), pid) != values.end();
}

inline Profile lookup(int vid, int pid) {
    using enum Protocol;
    switch (vid) {
    case 0x1038: // SteelSeries
        if (one_of(pid, {0x2232, 0x2253, 0x2269, 0x226d}))
            return {Nova5, 0xffc0, 1, 3};
        if (one_of(pid, {0x2202, 0x2206, 0x220a, 0x223a, 0x227a, 0x22a4}))
            return {Nova7Steps, 0xffc0, 1, 3};
        if (one_of(pid, {0x22a1, 0x227e, 0x2258, 0x229e, 0x22ad, 0x22a9, 0x22a5, 0x22a7, 0x2298}))
            return {Nova7, 0xffc0, 1, 3};
        if (one_of(pid, {0x220e, 0x2212, 0x2216, 0x2236}))
            return {ArctisPlus, 0xffc0, 1, 3};
        if (pid == 0x230a)
            return {GameBuds, 0xffc0, 1, 3};
        if (one_of(pid, {0x12e0, 0x12e5, 0x225d}))
            return {NovaPro, 0, -1, 4};
        if (one_of(pid, {0x2244, 0x2246, 0x2249, 0x2270}))
            return {Elite, 0, -1, 3};
        if (pid == 0x2290)
            return {Omni, 0, -1, 3};
        break;
    case 0x046d: // Logitech / ASTRO
        if (pid == 0x0a66)
            return {G533, 0xff43, 0x0202, 3};
        if (pid == 0x0ac4)
            return {G535, 0x000c, 1, 3};
        if (one_of(pid, {0x0a5b, 0x0a87, 0x0ab5, 0x0afe, 0x0b1f}))
            return {GSeries, 0xff43, 0x0202};
        if (one_of(pid, {0x0aa7, 0x0aaa, 0x0aba, 0x0afb, 0x0afc}))
            return {GPro, 0xff43, 0x0202};
        if (one_of(pid, {0x0b1c, 0x0b0b}))
            return {Astro, 0xff32, 0x74};
        break;
    case 0x03f0: // HP HyperX
        if (one_of(pid, {0x0696, 0x018b, 0x0d93}))
            return {Cloud2, 0xff90, 0x0303};
        if (one_of(pid, {0x05b7, 0x0c9d, 0x069f, 0x0995}))
            return {Cloud3};
        if (one_of(pid, {0x098d, 0x1743, 0x1765}))
            return {CloudAlpha};
        break;
    case 0x1b1c: // Corsair
        if (one_of(pid, {0x1b1c, 0x1b27, 0x0a14, 0x0a16, 0x0a17, 0x0a1d, 0x0a1a, 0x1b2a, 0x1b23, 0x1b29,
                         0x0a55, 0x0a51, 0x0a52, 0x0a38, 0x0a4f, 0x0a2b, 0x0a75, 0x0a56}))
            return {Void, 0xffc5, 1, 3};
        if (one_of(pid, {0x0a64, 0x0a3e, 0x0a40, 0x0a42, 0x0a44, 0x0a6b, 0x0a73}))
            return {Bragi, 0xff42, 1, 3};
        if (one_of(pid, {0x0a62, 0x0a3d, 0x0a3f, 0x0a41, 0x0a43, 0x0a69}))
            return {Bragi, 0xff42, 1, 3, true};
        break;
    case 0x054c: // Sony
        if (one_of(pid, {0x0ebf, 0x0fa8}))
            return {Inzone, 0xff04};
        if (pid == 0x0ec2)
            return {InzoneBuds, 0xff04};
        break;
    case 0x0b05: // ASUS ROG
        if (one_of(pid, {0x1b84, 0x1afa, 0x1d41}))
            return {Rog, 0xff00};
        if (pid == 0x1ad3)
            return {Cetra, 0xff00};
        if (pid == 0x1cac)
            return {CetraOpen, 0xff00};
        break;
    case 0x0ecb: // JBL
        if (one_of(pid, {0x2125, 0x213b, 0x2127, 0x213e, 0x218d, 0x21a7, 0x219a}))
            return {Quantum, 0xff12};
        if (one_of(pid, {0x2126, 0x213d, 0x2128, 0x2140, 0x218e, 0x21a9, 0x219b}))
            return {Quantum, 0xff12, -1, -1, true};
        if (pid == 0x206b)
            return {QuantumLegacy, 1, 0, 3};
        if (one_of(pid, {0x2115, 0x205c}))
            return {QuantumLegacy, 0, -1, 5};
        if (one_of(pid, {0x2069, 0x2088}))
            return {QuantumLegacy};
        break;
    case 0x1532: // Razer
        if (one_of(pid, {0x0565, 0x0568, 0x056c, 0x0588}))
            return {Razer, 0, 1};
        if (one_of(pid, {0x056e, 0x0567, 0x0587}))
            return {Razer, 0, 1, -1, true};
        break;
    }
    return {};
}

struct Reading {
    int level = -1;
    bool charging = false, offline = false, estimated = false;
    bool valid() const { return level >= 0 && level <= 100; }
};

inline int lower_bud(int a, int b, int minimum = 0) {
    if (a < minimum || a > 100)
        return b >= minimum && b <= 100 ? b : -1;
    return b >= minimum && b <= 100 ? std::min(a, b) : a;
}

inline Reading nova(Protocol protocol, const Bytes &r) {
    using enum Protocol;
    if (r.size() < 5 || r[0] != 0xb0)
        return {};
    if (protocol == Nova5) {
        if (r[1] == 2)
            return {.offline = true};
        return {r[3], r[4] == 1};
    }
    if (protocol == GameBuds) {
        if (r.size() < 7)
            return {};
        return {lower_bud(r[3] == 3 ? r[5] : -1, r[4] == 3 ? r[6] : -1)};
    }
    if (protocol == ArctisPlus ? r[1] == 1 : r[3] == 0)
        return {.offline = true};
    bool steps = protocol != Nova7;
    return {r[2] * (steps ? 25 : 1), r[3] == 1 || (protocol != ArctisPlus && r[3] == 2), false, steps};
}

// Piecewise linear estimates for devices which report millivolts only.
struct Point {
    int mv, percent;
};
inline int interpolate(int mv, std::initializer_list<Point> curve) {
    if (mv < curve.begin()->mv || mv > 4500)
        return -1;
    Point previous = *curve.begin();
    for (auto next : curve) {
        if (mv < next.mv)
            return previous.percent +
                   (mv - previous.mv) * (next.percent - previous.percent) / (next.mv - previous.mv);
        previous = next;
    }
    return previous.percent;
}
inline int voltage(Protocol p, int mv) {
    switch (p) {
    case Protocol::G533:
        return interpolate(mv, {{3330, 0}, {3680, 5}, {3750, 20}, {3790, 30}, {3850, 50}, {4200, 100}});
    case Protocol::G535:
        return interpolate(mv, {{3310, 0}, {3664, 5}, {3730, 20}, {3766, 30}, {3817, 50}, {4175, 100}});
    case Protocol::GPro:
        return interpolate(mv, {{3320, 0}, {3670, 5}, {3740, 20}, {3780, 30}, {3830, 50}, {4150, 100}});
    default:
        return interpolate(
            mv,
            {{3150, 0}, {3300, 5}, {3500, 10}, {3650, 20}, {3750, 40}, {3850, 60}, {3950, 80}, {4100, 100}});
    }
}

inline bool prefix(const Bytes &data, std::initializer_list<Byte> expected) {
    return data.size() >= expected.size() && std::equal(expected.begin(), expected.end(), data.begin());
}

inline Byte report_check(const Bytes &data) {
    Byte result = 0;
    for (int i = 1; i < 62; ++i)
        result ^= data[i];
    return result;
}

// IO can only submit a status request, read a feature or wait for a matching
// answer. Unrelated asynchronous notifications are not battery samples.
template <class IO> Reading read(Profile profile, IO &io) {
    using enum Protocol;
    const auto p = profile.protocol;
    switch (p) {
    case Nova5:
    case Nova7:
    case Nova7Steps:
    case ArctisPlus:
    case GameBuds:
        return nova(p, io.ask({0, 0xb0}, [](auto &r) { return r.size() >= 5 && prefix(r, {0xb0}); }));
    case NovaPro:
    case Elite:
    case Omni: {
        Byte report = p == NovaPro ? 6 : 1;
        auto r = io.ask({report, 0xb0}, [=](auto &r) { return r.size() >= 16 && prefix(r, {report, 0xb0}); });
        if (r.empty())
            return {};
        if (p == NovaPro) {
            if (r[15] == 1)
                return {.offline = true};
            return {r[6] * 100 / 8, r[15] == 2, false, true};
        }
        if (r[14] == 1 || (p == Omni && r[15] != 2 && r[15] != 8))
            return {.offline = true};
        bool charging = r[15] == 2 || (p != Omni && r[14] == 2);
        return {r[6] || charging ? r[6] : -1, charging};
    }
    case G533:
    case G535:
    case GSeries:
    case GPro: {
        Byte index = p == G533 ? 7 : p == G535 ? 5 : p == GPro ? 6 : 8;
        Byte function = p == G533 ? 1 : p == GSeries ? 10 : 13;
        auto r = io.ask({0x11, 0xff, index, function},
                        [=](auto &r) { return r.size() >= 7 && prefix(r, {0x11, 0xff, index, function}); });
        if (r.empty())
            return {};
        return {voltage(p, (r[4] << 8) | r[5]), r[6] == 3, false, true};
    }
    case Astro: {
        auto r = io.ask({2, 12, 3, 0, 6, 12},
                        [](auto &r) { return r.size() > 8 && prefix(r, {2, 12}) && r[4] == 6; });
        if (!r.empty())
            return {r[6], r[8] != 0};
        return {};
    }
    case Cloud2:
    case CloudAlpha: {
        auto query = [&](Byte command) {
            auto req = p == Cloud2 ? Bytes{6, 0xff, 0xbb, command} : Bytes{0x21, 0xbb, command};
            return io.ask(req, [&](auto &r) {
                return r.size() >= (p == Cloud2 ? 8u : 4u) && std::equal(req.begin(), req.end(), r.begin());
            });
        };
        if (p == CloudAlpha) {
            auto r = query(3);
            if (r.empty())
                return {};
            if (r[3] == 1)
                return {.offline = true};
        }
        auto level = query(p == Cloud2 ? 2 : 11);
        if (level.empty())
            return {};
        auto power = query(p == Cloud2 ? 3 : 12);
        return {level[p == Cloud2 ? 7 : 3], !power.empty() && power[p == Cloud2 ? 4 : 3] == 1};
    }
    case Cloud3: {
        auto query = [&](Byte cmd, Byte event) {
            return io.ask({0x66, cmd}, [=](auto &r) {
                return r.size() >= 5 && r[0] == 0x66 && (r[1] == cmd || r[1] == event);
            });
        };
        auto link = query(0x82, 11);
        if (link.empty())
            return {};
        if (link[2] != 1)
            return {.offline = true};
        auto power = query(0x8a, 12);
        auto level = query(0x89, 13);
        if (level.empty() || !(level[2] | level[3]))
            return {};
        return {level[4], !power.empty() && power[2] == 1};
    }
    case Void: {
        auto r = io.ask({0xc9, 0x64}, [](auto &r) { return r.size() > 4 && r[0] == 0x64; });
        if (r.empty())
            return {};
        if (!r[4])
            return {.offline = true};
        return {r[2] & 0x7f, r[4] == 4 || r[4] == 5};
    }
    case Bragi: {
        Byte route = profile.cable ? 8 : 9;
        auto get = [&](Byte prop) -> int {
            auto r = io.ask({2, route, 2, prop}, [=](auto &r) {
                return r.size() >= 8 && r[0] == 1 && r[1] == route - 8 && r[2] == 2;
            });
            if (r.empty() || r[3] || r[6] || r[7])
                return -1;
            return r[4] | (r[5] << 8);
        };
        int level = get(15);
        if (profile.cable && level < 0) {
            route = 9; // Virtuoso SE also uses the headset target over USB.
            level = get(15);
        }
        if (level < 0 || level > 1000)
            return {};
        return {level / 10, get(16) == 1};
    }
    case Inzone:
    case InzoneBuds: {
        Bytes req{2, 12, 1, 0, 0xfc, 8, 0x96, 0xc3, 0x41, 4, 1, 2, 0, 0};
        for (int i = 6; i < 13; ++i)
            req[13] += req[i];
        auto r = io.ask(req, [=](auto &r) {
            const auto need = p == Inzone ? 15u : 19u;
            return r.size() >= need && r[0] == 2 && r[1] >= need - 1 && r[2] == 4 && r[3] == 0xff &&
                   r[6] == 0x96 && r[7] == 0xc3 && (r[8] >> 4) == 1 && r[9] == 4 &&
                   (r[10] == 16 || r[10] == 0xa0) && r[11] == 2 && r[12] == 0;
        });
        if (r.empty())
            return {};
        if (p == InzoneBuds)
            return {lower_bud(r[14], r[16])};
        return {r[14], r[13] != 0};
    }
    case Rog:
    case Cetra:
    case CetraOpen: {
        auto get = [&](Byte cmd) {
            return io.ask({0xcc, 0x12, cmd}, [=](auto &r) {
                return r.size() >= 9 && prefix(r, {0xcc, 0x12, cmd}) && !(r[5] == 0xff && r[6] == 0xaa);
            });
        };
        auto r = get(p == CetraOpen ? 0x12 : 7);
        if (r.empty())
            return {};
        if (p == CetraOpen)
            return {lower_bud(r[5], r[6], 1)};
        auto power = get(8);
        bool charging = !power.empty() && (p == Cetra ? (power[5] & 3) != 0 : power[5] == 1);
        return {p == Cetra ? lower_bud(r[6], r[7], 1) : r[6], charging};
    }
    case Quantum: {
        auto r = io.ask({0x88, 0, 0xdd, 1, 0, 1, 0, 2, 0, 13, 0}, [](auto &r) {
            return r.size() >= 16 && prefix(r, {0x86, 0, 0xdd, 1, 0, 1}) && !(r[10] & 128) && r[11] == 13 &&
                   r[12] == 0 && (r[13] || r[14]);
        });
        if (r.empty())
            return {};
        return {r[15] & 127, (r[15] & 128) != 0};
    }
    case QuantumLegacy: {
        if (io.feature(0x68) != 1)
            return {};
        int level = io.feature(0x49);
        return {level > 0 ? level : -1};
    }
    case Razer: {
        static std::atomic_uint sequence{};
        auto get = [&](Byte cmd) -> int {
            Bytes req(64);
            req[0] = 2;
            req[2] = static_cast<Byte>(0x60 | (sequence++ & 31));
            req[6] = 4;
            req[9] = profile.cable ? 0 : 0x80;
            req[10] = cmd;
            req[62] = report_check(req) ^ 2;
            auto r = io.ask(req, [&](auto &r) {
                if (r.size() != 64 || r[0] != 2 || r[1] != 2 || r[2] != req[2] || r[10] != cmd ||
                    r[11] != 1 || !r[12] || r[6] != 4 + r[12])
                    return false;
                if (r[9] != req[9] && !(profile.cable && r[9] == 0x80))
                    return false;
                auto check = report_check(r);
                return r[62] == check || r[62] == (check ^ 2);
            });
            return r.empty() ? -1 : r[13];
        };
        int level = get(0x21);
        if (level < 0 || level > 100)
            return {};
        int charging = get(0x2a);
        return {level, charging > 0 && charging < 255};
    }
    default:
        return {};
    }
}
} // namespace receivers
