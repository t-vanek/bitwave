// Standalone protocol tests. No Windows device handles or audio streams.
#include "../src/audio/receivers.h"
#include <cassert>
#include <cstdio>

namespace {
using namespace receivers;
struct Fake {
    std::vector<Bytes> replies, requests;
    int feature(Byte id) {
        requests.push_back({id});
        return id == 0x68 ? 1 : id == 0x49 ? 38 : -1;
    }
    template <class Accept> Bytes ask(Bytes request, Accept accept) {
        requests.push_back(request);
        while (!replies.empty()) {
            auto answer = replies.front();
            replies.erase(replies.begin());
            if (accept(answer))
                return answer;
        }
        return {};
    }
};

struct FakeRazer : Fake {
    bool corrupt = false;
    template <class Accept> Bytes ask(Bytes request, Accept accept) {
        assert(request.size() == 64 && request[9] == 0x80);
        assert(request[62] == (report_check(request) ^ 2));
        Bytes reply(64);
        reply[0] = reply[1] = 2;
        reply[2] = request[2];
        reply[6] = 5;
        reply[9] = request[9];
        reply[10] = request[10];
        reply[11] = reply[12] = 1;
        reply[13] = request[10] == 0x21 ? 68 : 1;
        reply[62] = report_check(reply) ^ (corrupt ? 1 : 0);
        replies.push_back(reply);
        return Fake::ask(request, accept);
    }
};
} // namespace

int main() {
    Fake unknown;
    assert(!read(lookup(0x1038, 0xffff), unknown).valid());
    assert(!read(lookup(0xffff, 0x2232), unknown).valid());
    assert(unknown.requests.empty());
    auto nova5 = lookup(0x1038, 0x2232);
    assert(nova5.matches(3, 0xffc0, 1, 65, 65, 0));
    assert(!nova5.matches(2, 0xffc0, 1, 65, 65, 0));
    assert(!nova5.matches(3, 0xffc1, 1, 65, 65, 0));
    assert(!nova5.matches(3, 0xffc0, 1, 65, 0, 0));
    Fake steel{{{0xb0}, {0x45, 0, 0, 0, 0}, {0xb0, 1, 0, 51, 0}}};
    auto value = read(nova5, steel);
    assert(value.level == 51 && !value.offline && !value.charging);
    assert(steel.requests.front() == Bytes({0, 0xb0}));
    assert(nova(Protocol::Nova5, {0xb0, 2, 0, 100, 0}).offline);
    assert(!nova(Protocol::Nova5, {0xb0, 1, 0, 255, 0}).valid());
    assert(nova(Protocol::Nova5, {0xb0, 1, 0, 0, 1}).valid());
    assert(nova(Protocol::GameBuds, {0xb0, 1, 0, 2, 3, 0, 27}).level == 27);
    assert(nova(Protocol::Nova7Steps, {0xb0, 1, 3, 2, 0}).level == 75);

    Fake logitech{{{0x11, 0xff, 7, 1, 0x0f, 0x0a, 3}}};
    value = read(lookup(0x046d, 0x0a66), logitech);
    assert(value.level == 50 && value.estimated && value.charging);
    assert(voltage(Protocol::GPro, 0) < 0);
    Fake cloud{{{0x66, 0x82, 1, 0, 0}, {0x66, 12, 1, 0, 0}, {0x66, 13, 1, 0, 32}}};
    value = read(lookup(0x03f0, 0x05b7), cloud);
    assert(value.level == 32 && value.charging);
    Fake corsair{{{1, 0, 2, 0, 0xee, 2, 0, 0}, {1, 0, 2, 0, 1, 0, 0, 0}}};
    auto cable = lookup(0x1b1c, 0x0a62);
    value = read(cable, corsair);
    assert(cable.cable && value.level == 75 && value.charging);
    assert(corsair.requests.back() == Bytes({2, 8, 2, 16}));
    Fake sony{{{2, 18, 4, 0xff, 0, 0, 0x96, 0xc3, 0x10, 4, 16, 2, 0, 0, 86, 0, 45, 0, 0}}};
    assert(read(lookup(0x054c, 0x0ec2), sony).level == 45);
    Fake asus{{{0xcc, 0x12, 7, 0, 0, 0, 82, 0, 0}, {0xcc, 0x12, 8, 0, 0, 1, 0, 0, 0}}};
    value = read(lookup(0x0b05, 0x1b84), asus);
    assert(value.level == 82 && value.charging);
    Fake jbl{{{0x86, 0, 0xdd, 1, 0, 1, 0, 0, 0, 0, 0, 13, 0, 1, 0, 0x80 | 43}}};
    value = read(lookup(0x0ecb, 0x2125), jbl);
    assert(value.level == 43 && value.charging);
    assert(read(lookup(0x0ecb, 0x206b), jbl).level == 38);
    FakeRazer razer;
    auto profile = lookup(0x1532, 0x0565);
    assert(!profile.matches(1, 0xff14, 1, 32, 64, 0));
    value = read(profile, razer);
    assert(value.level == 68 && value.charging);
    razer.corrupt = true;
    assert(!read(profile, razer).valid());
    std::puts("Audio receiver profiles OK (8 vendor IDs)");
}
