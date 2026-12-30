// Read-only per-output mode discovery. The WGC source and the AV1 output
// can have different sizes. Never change the user's desktop mode.
#define NOMINMAX
#include <windows.h>
#include <vector>
#include <cwchar>
#include <algorithm>

namespace {
struct Mode { UINT32 width, height, hz; };
struct Display {
    Mode current;
    UINT32 primary, hdr, milliHz;
};
static_assert(sizeof(Mode) == 12 && sizeof(Display) == 24);

void colorAndTiming(const wchar_t* name, Display& display) {
    constexpr UINT32 flags = QDC_ONLY_ACTIVE_PATHS | QDC_VIRTUAL_MODE_AWARE;
    for (unsigned attempt = 0; attempt < 3; ++attempt) {
        UINT32 paths = 0, modes = 0;
        if (GetDisplayConfigBufferSizes(flags, &paths, &modes) != ERROR_SUCCESS ||
            !paths || !modes) return;
        std::vector<DISPLAYCONFIG_PATH_INFO> p(paths);
        std::vector<DISPLAYCONFIG_MODE_INFO> m(modes);
        LONG status = QueryDisplayConfig(flags, &paths, p.data(), &modes, m.data(), nullptr);
        if (status == ERROR_INSUFFICIENT_BUFFER) continue;
        if (status != ERROR_SUCCESS) return;
        bool found = false;
        for (UINT32 i = 0; i < paths; ++i) {
            const auto& src = p[i].sourceInfo;
            const auto& target = p[i].targetInfo;
            DISPLAYCONFIG_SOURCE_DEVICE_NAME source{};
            source.header = {DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, sizeof source, src.adapterId, src.id};
            if (DisplayConfigGetDeviceInfo(&source.header) != ERROR_SUCCESS ||
                _wcsicmp(name, source.viewGdiDeviceName) != 0) continue;
            const auto hz = target.refreshRate;
            if (hz.Denominator && hz.Numerator) {
                auto mhz = (1000ULL * hz.Numerator + hz.Denominator / 2) / hz.Denominator;
                // Keep the desktop rate for dynamic refresh or GPU scaling.
                auto expected = display.current.hz * 1000ULL;
                if ((!expected || (mhz <= expected + 1000 && mhz + 1000 >= expected)) && mhz <= 1000000)
                    display.milliHz = static_cast<UINT32>(mhz);
            }
            UINT32 hdr = 0;
#if defined(NTDDI_WIN11_GA) && NTDDI_VERSION >= NTDDI_WIN11_GA
            DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO_2 info{};
            info.header = {DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO_2, sizeof info,
                           target.adapterId, target.id};
            if (DisplayConfigGetDeviceInfo(&info.header) == ERROR_SUCCESS) {
                hdr = info.activeColorMode == DISPLAYCONFIG_ADVANCED_COLOR_MODE_HDR ? 3 :
                      info.highDynamicRangeSupported ? 2 : 1;
            }
#endif
            // A cloned desktop may span several physical targets. A wide
            // color gamut by itself is not evidence that HDR is on.
            display.hdr = found ? std::min(display.hdr, hdr) : hdr;
            found = true;
        }
        return;
    }
}
}

extern "C" int bw_display_modes(HMONITOR monitor, Display* out, Mode* list, UINT32 capacity) noexcept {
    if (!monitor || !out || (capacity && !list)) return -1;
    MONITORINFOEXW mi{};
    mi.cbSize = sizeof mi;
    if (!GetMonitorInfoW(monitor, &mi)) return -1;
    DEVMODEW active{};
    active.dmSize = sizeof active;
    if (!EnumDisplaySettingsW(mi.szDevice, ENUM_CURRENT_SETTINGS, &active)) return -1;
    *out = {{active.dmPelsWidth, active.dmPelsHeight, active.dmDisplayFrequency},
            (mi.dwFlags & MONITORINFOF_PRIMARY) != 0, 0, 0};
    try { colorAndTiming(mi.szDevice, *out); } catch (...) { /* partial data */ }
    UINT32 count = 0;
    for (DWORD i = 0; count < capacity && i < 8192; ++i) {
        DEVMODEW mode{};
        mode.dmSize = sizeof mode;
        if (!EnumDisplaySettingsW(mi.szDevice, i, &mode)) break;
        if (mode.dmDisplayFlags & DM_INTERLACED) continue;
        auto w = mode.dmPelsWidth, h = mode.dmPelsHeight;
        if ((mode.dmDisplayOrientation ^ active.dmDisplayOrientation) & 1) std::swap(w, h);
        if (!w || !h) continue;
        // Collapse refresh variants for the same resolution before crossing the ABI.
        UINT32 j = 0;
        for (; j < count; ++j) {
            if (list[j].width == w && list[j].height == h) {
                list[j].hz = (std::max)(list[j].hz, static_cast<UINT32>(mode.dmDisplayFrequency));
                break;
            }
        }
        if (j == count) list[count++] = {w, h, mode.dmDisplayFrequency};
    }
    return static_cast<int>(count);
}
