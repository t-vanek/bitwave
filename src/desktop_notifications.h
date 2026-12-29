#pragma once
// Included by desktop.cpp inside its anonymous namespace. The tray, COM
// interfaces and active notice are owned by the main window thread only.
constexpr UINT ToastClick = WM_APP + 0x31b;
constexpr UINT ShowTaskbar = 1, ShowTray = 2, Incoming = 4;
struct Attention {
    UINT taskbarCreated{}, count{};
    bool ready{}, ringing{}, apartment{}, flashing{}, balloon{};
    ULONGLONG lastFlash{};
    ITaskbarList3* taskbar{};
#if BITWAVE_MSIX
    winrt::Windows::UI::Notifications::ToastNotification toast{nullptr};
#endif
    UINT_PTR activation{};
} attention;
UINT_PTR nextActivation = 0;

// Render directly into an alpha DIB so tiny overlay digits stay legible on
// both light and dark taskbars, without depending on installed fonts.
DWORD overlayPixel(int x, int y, UINT count, bool ringing) {
    const int dx = x * 2 - 31, dy = y * 2 - 31;
    if (dx * dx + dy * dy > 1024) return 0;
    if (ringing) return handset(x, y) ? 0xff082626 : 0xff66ebc7;
    constexpr unsigned glyphs[] = {
        0b111101101101111, 0b010110010010111, 0b111001111100111, 0b111001111001111,
        0b101101111001001, 0b111100111001111, 0b111100111101111, 0b111001001001001,
        0b111101111101111, 0b111101111001111, 0b000010111010000
    };
    const int length = count < 10 ? 1 : count < 100 ? 2 : 3;
    const UINT digits[] = {count < 10 ? count : std::min(count / 10, 9u), count < 100 ? count % 10 : 9u, 10};
    const int scale = length == 1 ? 4 : length == 2 ? 3 : 2;
    const int px = x - (32 - (4 * length - 1) * scale) / 2;
    const int py = y - (length == 1 ? 6 : 8);
    if (px >= 0 && py >= 0) {
        const int col = px / scale, row = py / (length == 1 ? 4 : 3);
        if (row < 5 && col / 4 < length && col % 4 < 3 &&
            (glyphs[digits[col / 4]] & (1u << (14 - row * 3 - col % 4))))
            return 0xffffffff;
    }
    return 0xffcb2549;
}

bool ensureTaskbar() {
    if (!attention.ready || !attention.apartment || !tray.window || tray.waiting || tray.hidden)
        return false;
    if (!attention.taskbar) {
        ITaskbarList3* bar = nullptr;
        if (FAILED(CoCreateInstance(__uuidof(TaskbarList), nullptr, CLSCTX_INPROC_SERVER,
                                    IID_PPV_ARGS(&bar)))) return false;
        if (FAILED(bar->HrInit())) { bar->Release(); return false; }
        attention.taskbar = bar;
    }
    return true;
}

#include "desktop_thumbnail.h"

void refreshOverlay() {
    if (!ensureTaskbar()) return;
    wchar_t description[80]{};
    HICON overlay{};
    if (attention.ringing || attention.count) {
        if (attention.ringing)
            wcscpy_s(description, L"Příchozí hovor");
        else
            swprintf_s(description, L"Nepřečtené zprávy (%u)", attention.count);
        overlay = makeIcon([](int x, int y) { return overlayPixel(x,y,attention.count,attention.ringing); });
    }
    const HRESULT status = attention.taskbar->SetOverlayIcon(tray.window, overlay, description);
    if (overlay) DestroyIcon(overlay); // Explorer owns its copy.
    if (FAILED(status)) {
        attention.taskbar->Release();
        attention.taskbar = nullptr;
    }
}

void stopFlash() {
    if (!attention.flashing) return;
    FLASHWINFO info{sizeof(info), tray.window, FLASHW_STOP, 0, 0};
    FlashWindowEx(&info);
    attention.flashing = false;
}

void flash(bool call) {
    const auto now = GetTickCount64();
    if (tray.hidden || focused() || (!call && attention.lastFlash && now - attention.lastFlash < 4000))
        return;
    FLASHWINFO info{sizeof(info), tray.window, FLASHW_TRAY, call ? 3u : 2u, 0};
    FlashWindowEx(&info);
    attention.lastFlash = now;
    attention.flashing = true;
}

void dismissSystemNotice() {
    attention.activation = 0;
#if BITWAVE_MSIX
    if (attention.toast) {
        try {
            auto notifier = winrt::Windows::UI::Notifications::ToastNotificationManager::CreateToastNotifier();
            notifier.Hide(attention.toast);
        } catch (...) {}
        attention.toast = nullptr;
    }
#endif
    if (attention.balloon && tray.installed) {
        auto d = data();
        d.uFlags = NIF_INFO;
        Shell_NotifyIconW(NIM_MODIFY, &d);
    }
    attention.balloon = false;
}

#if BITWAVE_MSIX
bool showToast(const wchar_t* title, const wchar_t* body, bool call) {
    using namespace winrt::Windows::UI::Notifications;
    if (!attention.apartment) return false;
    try {
        auto notifier = ToastNotificationManager::CreateToastNotifier();
        // Honor Windows' notification settings. Don't bypass them with a balloon.
        if (notifier.Setting() != NotificationSetting::Enabled) return true;
        winrt::Windows::Data::Xml::Dom::XmlDocument xml;
        xml.LoadXml(call
            ? L"<toast duration='long'><visual><binding template='ToastGeneric'><text/><text/></binding></visual><audio silent='true'/></toast>"
            : L"<toast><visual><binding template='ToastGeneric'><text/><text/></binding></visual><audio silent='true'/></toast>");
        // Peer-provided strings are text nodes, never XML or launch arguments.
        const auto parts = xml.GetElementsByTagName(L"text");
        parts.Item(0).InnerText(title);
        parts.Item(1).InnerText(body);
        ToastNotification notice{xml};
        notice.Tag(L"BitWaveLive");
        notice.ExpiresOnReboot(true);
        notice.ExpirationTime(winrt::clock::now() + std::chrono::seconds(call ? 35 : 120));
        const auto ticket = ++nextActivation;
        const HWND w = tray.window;
        notice.Activated([w, ticket](auto const&, auto const&) noexcept {
            PostMessageW(w, ToastClick, ticket, 0);
        });
        notifier.Show(notice);
        attention.activation = ticket;
        attention.toast = notice;
        return true;
    } catch (...) {
        return false;
    }
}
#endif

void setAttention(UINT count, UINT requests, UINT flags) {
    const bool task = (flags & ShowTaskbar) != 0, area = (flags & ShowTray) != 0;
    const bool incoming = (flags & Incoming) != 0;
    if (tray.count != (area ? count : 0) || tray.requests != (area ? requests : 0) ||
        tray.ringing != (area && incoming)) {
        tray.count = area ? count : 0;
        tray.requests = area ? requests : 0;
        tray.ringing = area && incoming;
        if (tray.installed) {
            auto d = data();
            Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }
    if (attention.count == (task ? count : 0) && attention.ringing == (task && incoming)) return;
    if (!task || (!count && !incoming) || (attention.ringing && !incoming)) stopFlash();
    attention.count = task ? count : 0;
    attention.ringing = task && incoming;
    wchar_t title[64] = L"BitWave";
    if (attention.ringing)
        wcscpy_s(title, L"Příchozí hovor · BitWave");
    else if (attention.count)
        swprintf_s(title, L"(%u) BitWave", attention.count);
    SetWindowTextW(tray.window, title);
    refreshOverlay();
}

void resetTaskbar() {
    toolbar.added = false;
    toolbar.clicked = Tool::None;
    attention.ready = false;
    if (attention.taskbar) attention.taskbar->Release();
    attention.taskbar = nullptr;
}

void endAttention() {
    dismissSystemNotice();
    stopFlash();
    resetTaskbar();
    if (attention.apartment) RoUninitialize();
    attention = {};
    toolbar = {};
}
