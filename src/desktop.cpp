// UI-thread Win32 bridge. The subclass owns the tray icon for the lifetime of
// the main HWND. No callbacks borrow Rust data or run after WM_NCDESTROY.
#define NOMINMAX
#include <windows.h>
#include <commctrl.h>
#include <dwmapi.h>
#include <shobjidl.h>
#include <shlobj.h>
#include <roapi.h>
#include <commdlg.h>
#include <cderr.h>
#include <shellapi.h>
#include <shellscalingapi.h>
#include <mmsystem.h>
#include <wtsapi32.h>
#include <userconsentverifierinterop.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Security.Credentials.UI.h>
#if BITWAVE_MSIX
#include <winrt/Windows.Storage.h>
#include <winrt/Windows.Data.Xml.Dom.h>
#include <winrt/Windows.UI.Notifications.h>
#endif
#include <algorithm>
#include <array>
#include <atomic>
static std::atomic<unsigned long long> witnessPowerGeneration{0};
extern "C" unsigned long long wr_witness_power_generation() {
    return witnessPowerGeneration.load();
}
#include <chrono>
#include <cmath>
#include <cstring>
#include <cwchar>
#include <vector>

extern "C" void wr_expire_invite(int force);

// A file chosen locally by the user. Run Shell thumbnail providers only on
// background workers. Never use an embedded file icon as a video frame.
extern "C" int bw_file_thumbnail(const wchar_t* path, BYTE* rgba, unsigned side,
                                  unsigned* width, unsigned* height) noexcept {
    if (!path || !rgba || side == 0 || side > 256 || !width || !height) return 0;
    if (FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE))) return 0;
    struct Apartment { ~Apartment() { CoUninitialize(); } } apartment;
    winrt::com_ptr<IShellItemImageFactory> item;
    if (FAILED(SHCreateItemFromParsingName(path, nullptr, IID_PPV_ARGS(item.put())))) return 0;
    const auto edge = static_cast<LONG>(side);
    HBITMAP image = nullptr;
    if (FAILED(item->GetImage(SIZE{edge, edge}, SIIGBF_THUMBNAILONLY, &image)) || !image) return 0;
    struct Bitmap { HBITMAP handle; ~Bitmap() { DeleteObject(handle); } } bitmap{image};
    BITMAP dims{};
    if (!GetObjectW(image, sizeof(dims), &dims) || dims.bmWidth < 1 || dims.bmHeight < 1 ||
        dims.bmWidth > edge || dims.bmHeight > edge) return 0;
    BITMAPINFO info{};
    auto& h = info.bmiHeader;
    h.biSize = sizeof(h);
    h.biWidth = dims.bmWidth;
    h.biHeight = -dims.bmHeight;
    h.biPlanes = 1;
    h.biBitCount = 32;
    h.biCompression = BI_RGB;
    const auto dc = CreateCompatibleDC(nullptr);
    if (!dc) return 0;
    const int lines = GetDIBits(dc, image, 0, dims.bmHeight, rgba, &info, DIB_RGB_COLORS);
    DeleteDC(dc);
    if (lines != dims.bmHeight) return 0;
    *width = dims.bmWidth;
    *height = dims.bmHeight;
    for (unsigned i = 0; i < *width * *height; ++i) {
        std::swap(rgba[i * 4], rgba[i * 4 + 2]);
        rgba[i * 4 + 3] = 255;
    }
    return 1;
}


// Only these two fixed Windows destinations are exposed to the UI.
extern "C" int bw_store_settings(int startup) {
    auto uri = startup ? L"ms-settings:startupapps" : L"ms-windows-store://downloadsandupdates";
    return reinterpret_cast<INT_PTR>(ShellExecuteW(nullptr, L"open", uri, nullptr, nullptr, SW_SHOWNORMAL)) > 32;
}

#if BITWAVE_MSIX
// Called once on a fresh worker, before any client/profile initialization.
extern "C" unsigned bw_store_folder(wchar_t *out, unsigned capacity) {
    try {
        winrt::init_apartment();
        struct End { ~End() { winrt::uninit_apartment(); } } end;
        auto path = winrt::Windows::Storage::ApplicationData::Current().LocalFolder().Path();
        if (path.empty() || path.size() >= capacity) return 0;
        std::copy_n(path.c_str(), path.size(), out);
        return path.size();
    } catch (...) { return 0; }
}
#endif

namespace {
// The mesh can request a UI pass without touching the window from its thread.
// Hidden Win32 windows do not receive ordinary invalidation paints.
constexpr UINT BackgroundEvent = WM_APP + 0x318;
std::atomic<HWND> wakeWindow{};
std::atomic_bool queued{};
std::atomic<unsigned> resumeCount{};
#if BITWAVE_MSIX
constexpr auto InstanceTag = L"BitWave.Store.LogonTray";
constexpr auto InstanceMutex = L"Local\\BitWave.Store.LogonTray";
#else
// Shared with older releases to avoid running two writers on one archive.
constexpr auto InstanceTag = L"WaveRoom.LogonTray.47cd4420";
constexpr auto InstanceMutex = L"Local\\WaveRoom.LogonTray.47cd4420";
#endif
constexpr UINT OpenEvent = WM_APP + 0x319;
// Both the logon placeholder and the renderer run on the UI thread.
// The navigation request survives destruction of the placeholder HWND.
UINT pendingJump{};
constexpr UINT SetupRequest = WM_APP + 0x31a;
HWND loading{};
bool startHidden{};
BOOL CALLBACK findRunning(HWND window, LPARAM output) {
    if (!GetPropW(window, InstanceTag)) return TRUE;
    *reinterpret_cast<HWND*>(output) = window;
    return FALSE;
}
// The process owns the session-local mutex until Windows tears it down.
// A second start during renderer setup waits for the real HWND.
bool claimInstance(bool silent) {
    static HANDLE owner{};
    if (owner) return true;
    owner = CreateMutexW(nullptr, TRUE, InstanceMutex);
    if (!owner || GetLastError() != ERROR_ALREADY_EXISTS) return true;
    for (unsigned i=0; i<200; ++i) {
        HWND current{};
        EnumWindows(findRunning,reinterpret_cast<LPARAM>(&current));
        if (current) {
            if (silent) return false;
            DWORD process{};
            GetWindowThreadProcessId(current,&process);
            AllowSetForegroundWindow(process);
            DWORD_PTR result{};
            if (SendMessageTimeoutW(current,OpenEvent,pendingJump,0,SMTO_ABORTIFHUNG|SMTO_BLOCK,1500,&result) && result==1)
                return false;
            if (IsWindow(current)) break;
        }
        DWORD waited=WaitForSingleObject(owner,50);
        if (waited==WAIT_ABANDONED || waited==WAIT_OBJECT_0) return true;
    }
    if (!silent) MessageBoxW(nullptr,L"BitWave už běží, ale okno zatím nereaguje. Počkej na dokončení startu.",L"BitWave",MB_OK|MB_ICONINFORMATION);
    return false;
}
constexpr UINT TrayEvent = WM_APP + 0x317;
constexpr UINT_PTR TrayId = 426;
constexpr UINT CaptureMic = 1, CaptureScreen = 2;
enum Command : UINT { Open = 101, Alerts, Sounds, Options, Quit };
struct Tray {
    HWND window{};
    HICON normal{}, unread{};
    HICON indicators[4][2][2]{};
    UINT capture{};
    UINT created{}, count{}, requests{};
    bool ringing{};
    bool waiting{}, changed{}, installed{}, closing{}, jump{}, options{}, quiet{}, muted{}, hidden{},
        explained{}, minimizeOnShow{};
} tray;
// Only scalar state crosses the lifetime of a root HWND. A logon tray
// placeholder is not a renderer replacement.
struct WindowResume {
    bool pending{}, hidden{}, minimized{};
} windowResume;

// Only the UI thread owns registrations. A chord packs the virtual key in
// the low byte and the RegisterHotKey modifier flags in the high byte.
constexpr UINT PushSlot = 3;
constexpr UINT_PTR PushTimer = 0x574b;
struct ShortcutState {
    UINT code[4]{}, id[4]{}, events{}, captured{};
    DWORD pasteSequence{};
    bool recording{}, held{};
} keys;

constexpr UINT_PTR SecurityTimer = 0x574c;
constexpr int LockKey = 0x5a18; // 0x5a10 through 0x5a17 belong to the media shortcuts.
struct Endpoint {
    bool watching{}, hotkey{}, blocked{}, locked{}, lockRequested{}, emergency{}, idlePending{};
    UINT idleLimit{};
    bool lockOnHide{};
    ULONGLONG unlockedAt{};
} endpoint;
std::atomic<DWORD> endpointThread{};
// Media producers run off-thread and must stop even if a modal common dialog
// is pumping window messages while eframe is unable to run its update loop.
std::atomic_bool mediaBlocked{};

bool privateDesktop() {
    return endpoint.locked || endpoint.blocked || endpoint.lockRequested || endpoint.emergency ||
           endpoint.idlePending;
}

UINT idleSeconds() {
    LASTINPUTINFO input{sizeof(input)};
    if (!GetLastInputInfo(&input))
        return UINT_MAX;
    UINT idle = (GetTickCount() - input.dwTime) / 1000; // unsigned DWORD rollover
    // A biometric unlock need not produce a keyboard/mouse event. Let it
    // begin a fresh idle interval instead of immediately locking again.
    if (endpoint.unlockedAt)
        idle = UINT(std::min<ULONGLONG>(idle, (GetTickCount64() - endpoint.unlockedAt) / 1000));
    return idle;
}

void clearMediaShortcuts(HWND w) {
    KillTimer(w, PushTimer);
    keys.held = keys.recording = false;
    keys.events = keys.captured = keys.pasteSequence = 0;
}

bool pressed(UINT vk) { return GetAsyncKeyState(vk) < 0; }
bool held(UINT code) {
    auto mods = code >> 8;
    return pressed(code & 255) && (!(mods & MOD_CONTROL) || pressed(VK_CONTROL)) &&
           (!(mods & MOD_SHIFT) || pressed(VK_SHIFT)) && (!(mods & MOD_ALT) || pressed(VK_MENU));
}
void releasePush(HWND w) {
    KillTimer(w, PushTimer);
    keys.held = false;
    keys.events &= ~(1u << PushSlot);
    keys.events |= 16;
    PostMessageW(w, BackgroundEvent, 0, 0);
}
bool shortcutMessage(HWND w, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_TIMER && wp == PushTimer) {
        if (keys.held && !held(keys.code[PushSlot]))
            releasePush(w);
        return true;
    }
    if (keys.recording && msg == WM_KILLFOCUS) {
        keys.recording = false;
        keys.captured = VK_ESCAPE;
        PostMessageW(w, BackgroundEvent, 0, 0);
    }
    if (keys.recording && (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN) && GetForegroundWindow() == w) {
        if (wp == VK_MENU || wp == VK_CONTROL || wp == VK_SHIFT || wp == VK_LWIN || wp == VK_RWIN ||
            (lp & (1LL << 30)))
            return true;
        auto mods = (GetKeyState(VK_CONTROL) < 0 ? MOD_CONTROL : 0) |
                    (GetKeyState(VK_SHIFT) < 0 ? MOD_SHIFT : 0) | (GetKeyState(VK_MENU) < 0 ? MOD_ALT : 0) |
                    ((GetKeyState(VK_LWIN) < 0 || GetKeyState(VK_RWIN) < 0) ? MOD_WIN : 0);
        keys.captured = UINT(wp) | (mods << 8);
        keys.recording = false;
        PostMessageW(w, BackgroundEvent, 0, 0);
        return true;
    }
    // egui-winit consumes these keystrokes even if the clipboard has no text.
    // Leave text input untouched. Only remember a gesture in our foreground
    // window, never clipboard bytes or a global shortcut.
    if (GetForegroundWindow() == w && (msg == WM_PASTE ||
        (msg == WM_KEYDOWN && !(lp & (1LL << 30)) &&
        GetKeyState(VK_MENU) >= 0 && GetKeyState(VK_LWIN) >= 0 && GetKeyState(VK_RWIN) >= 0 &&
        ((wp == 'V' && GetKeyState(VK_CONTROL) < 0 && GetKeyState(VK_SHIFT) >= 0) ||
         (wp == VK_INSERT && GetKeyState(VK_SHIFT) < 0 && GetKeyState(VK_CONTROL) >= 0))))) {
        keys.pasteSequence = GetClipboardSequenceNumber();
        PostMessageW(w, BackgroundEvent, 0, 0);
    }
    if (msg != WM_HOTKEY)
        return false;
    for (UINT slot = 0; slot < 4; slot++) {
        if (!keys.code[slot] || keys.id[slot] != wp ||
            keys.code[slot] != (UINT(HIWORD(lp)) | ((LOWORD(lp) & 15u) << 8)))
            continue;
        if (keys.recording) {
            keys.captured = GetForegroundWindow() == w ? keys.code[slot] : VK_ESCAPE;
            keys.recording = false;
        } else if (slot == PushSlot) {
            if (keys.held || !held(keys.code[slot]) || !SetTimer(w, PushTimer, 15, nullptr))
                return true;
            keys.held = true;
            keys.events |= 1u << slot;
        } else {
            keys.events ^= 1u << slot;
        }
        PostMessageW(w, BackgroundEvent, 0, 0);
        return true;
    }
    return false;
}

template<class Pixel>
HICON makeIcon(Pixel pixel) {
    constexpr int n = 32;
    BITMAPV5HEADER h{};
    h.bV5Size = sizeof h;
    h.bV5Width = n;
    h.bV5Height = -n;
    h.bV5Planes = 1;
    h.bV5BitCount = 32;
    h.bV5Compression = BI_BITFIELDS;
    h.bV5RedMask = 0xff0000;
    h.bV5GreenMask = 0xff00;
    h.bV5BlueMask = 0xff;
    h.bV5AlphaMask = 0xff000000;
    DWORD *bits = nullptr;
    auto color = CreateDIBSection(nullptr, reinterpret_cast<BITMAPINFO *>(&h), DIB_RGB_COLORS,
                                  reinterpret_cast<void **>(&bits), nullptr, 0);
    if (!color)
        return nullptr;
    for (int y = 0; y < n; y++)
        for (int x = 0; x < n; x++)
            bits[y * n + x] = pixel(x, y);
    BYTE maskBits[n * n / 8] = {};
    auto mask = CreateBitmap(n, n, 1, 1, maskBits);
    ICONINFO ii{TRUE, 0, 0, mask, color};
    HICON result = CreateIconIndirect(&ii);
    DeleteObject(mask);
    DeleteObject(color);
    return result;
}

bool handset(int x, int y) {
    constexpr unsigned rows[] = {
        0x380, 0x7c0, 0x7c0, 0x7c0, 0x780, 0x3c0,
        0x1e0, 0x0f6, 0x07f, 0x03f, 0x00f, 0x006
    };
    return x >= 4 && x < 28 && y >= 4 && y < 28 &&
        (rows[(y - 4) / 2] & (1u << (11 - (x - 4) / 2)));
}

HICON icon(bool unread, UINT capture = 0, bool ringing = false) {
    return makeIcon([=](int x, int y) {
            const int dx = std::max(0, std::abs(2 * x - 31) - 17),
                      dy = std::max(0, std::abs(2 * y - 31) - 17);
            DWORD c = dx * dx + dy * dy <= 196 ? 0xff66ebc7 : 0;
            constexpr int bars[] = {4, 11, 19, 10, 5};
            if (ringing) {
                if (c) c = handset(x, y) ? 0xff052821 : 0xff54ee87;
            } else {
                for (int i = 0; i < 5; i++)
                    if (std::abs(x - 8 - 4 * i) <= 1 && std::abs(y - 16) <= bars[i] / 2)
                        c = 0xff082626;
            }
            const int d = (x - 25) * (x - 25) + (y - 6) * (y - 6);
            if (unread && d < 66)
                c = d <= 36 ? 0xffff607c : 0xff10131d;
            // Separate shapes as well as colors at 16 px. The unread dot
            // remains at the top right even when both inputs are active.
            const int mic = (x - 6) * (x - 6) + (y - 25) * (y - 25);
            if ((capture & CaptureMic) && mic <= 49)
                c = mic <= 25 ? 0xffffad37 : 0xff10131d;
            const int sx = std::abs(x - 24), sy = std::abs(y - 25);
            if ((capture & CaptureScreen) && sx <= 7 && sy <= 6)
                c = sx <= 5 && sy <= 4 ? 0xff62acff : 0xff10131d;
            return c;
    });
}

NOTIFYICONDATAW data() {
    NOTIFYICONDATAW d{};
    d.cbSize = sizeof d;
    d.hWnd = tray.window;
    d.uID = TrayId;
    d.uFlags = NIF_ICON | NIF_TIP | NIF_SHOWTIP | NIF_MESSAGE;
    d.uCallbackMessage = TrayEvent;
    const bool unread = tray.count || tray.requests;
    d.hIcon = unread ? tray.unread : tray.normal;
    wcscpy_s(d.szTip, tray.ringing ? L"BitWave · Příchozí hovor" : L"BitWave");
    wchar_t suffix[40]{};
    if (tray.count) {
        swprintf_s(suffix, L" · Nepřečtené zprávy (%u)", tray.count);
        wcscat_s(d.szTip, suffix);
    }
    if (tray.requests) {
        swprintf_s(suffix, L" · Žádosti (%u)", tray.requests);
        wcscat_s(d.szTip, suffix);
    }
    if (tray.capture || tray.ringing) {
        auto &badge = tray.indicators[tray.capture][unread][tray.ringing];
        if (!badge)
            badge = icon(unread, tray.capture, tray.ringing);
        if (badge)
            d.hIcon = badge;
        if (tray.capture & CaptureMic)
            wcscat_s(d.szTip, L" · Aktivní mikrofon");
        if (tray.capture & CaptureScreen)
            wcscat_s(d.szTip, L" · Sdílení obrazovky");
    }
    return d;
}
bool add() {
    auto d = data();
    if (!Shell_NotifyIconW(NIM_ADD, &d))
        return false;
    d.uVersion = NOTIFYICON_VERSION_4;
    if (!Shell_NotifyIconW(NIM_SETVERSION, &d)) {
        Shell_NotifyIconW(NIM_DELETE, &d);
        return false;
    }
    return true;
}
bool focused() { return !tray.hidden && !IsIconic(tray.window) && GetForegroundWindow() == tray.window; }
void restore(bool jump) {
    tray.jump |= jump;
    tray.hidden = false;
    if (tray.waiting)
        return;
    ShowWindow(tray.window, IsIconic(tray.window) ? SW_RESTORE : SW_SHOW);
    SetForegroundWindow(tray.window);
    InvalidateRect(tray.window, nullptr, FALSE);
}
void balloon(const wchar_t *title, const wchar_t *text) {
    if (!tray.installed || tray.quiet || privateDesktop())
        return;
    auto d = data();
    d.uFlags = NIF_INFO | NIF_REALTIME;
    d.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
    d.hBalloonIcon = tray.normal;
    wcsncpy_s(d.szInfoTitle, title, _TRUNCATE);
    wcsncpy_s(d.szInfo, text, _TRUNCATE);
    Shell_NotifyIconW(NIM_MODIFY, &d);
}

#include "desktop_notifications.h"

void protectDesktop(HWND w) {
    tray.capture = 0;
    toolbar.buttons = {};
    toolbar.clicked = Tool::None;
    updateTools();
    dismissSystemNotice();
    stopFlash();
    setAttention(0, 0, 0);
    wr_expire_invite(1);
    clearMediaShortcuts(w);
    PlaySoundW(nullptr, nullptr, 0);
    if (tray.installed) {
        auto d = data();
        d.uFlags |= NIF_INFO; // Clear both capture marks and any current balloon.
        Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

void requestLock(HWND w, bool emergency = false) {
    mediaBlocked.store(true, std::memory_order_release);
    if (emergency)
        endpoint.emergency = true;
    else
        endpoint.lockRequested = true;
    protectDesktop(w);
    PostMessageW(w, BackgroundEvent, 0, 0);
}

// Query on startup/reconnect to cover a lock preceding notification registration.
// Only a known active, unlocked session can clear a previous system block.
void refreshSession(HWND w) {
    LPWSTR buffer = nullptr;
    DWORD length = 0;
    if (!WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION,
                                     WTSSessionInfoEx, &buffer, &length))
        return;
    auto info = reinterpret_cast<const WTSINFOEXW *>(buffer);
    if (info && length >= sizeof(*info) && info->Level == 1) {
        const auto &state = info->Data.WTSInfoExLevel1;
        if (state.SessionState == WTSDisconnected || state.SessionFlags == WTS_SESSIONSTATE_LOCK) {
            if (!endpoint.blocked) {
                endpoint.blocked = true;
                requestLock(w);
            }
        } else if (state.SessionState == WTSActive && state.SessionFlags == WTS_SESSIONSTATE_UNLOCK) {
            endpoint.blocked = false;
        }
    }
    WTSFreeMemory(buffer);
}

void watchSession(HWND w) {
    endpoint.watching = WTSRegisterSessionNotification(w, NOTIFY_FOR_THIS_SESSION) != FALSE;
    refreshSession(w);
}

void endpointEvent(HWND w, UINT msg, WPARAM wp) {
    if (msg == WM_WTSSESSION_CHANGE) {
        switch (wp) {
        case WTS_SESSION_LOCK:
        case WTS_CONSOLE_DISCONNECT:
        case WTS_REMOTE_DISCONNECT:
        case WTS_SESSION_LOGOFF:
            endpoint.blocked = true;
            requestLock(w);
            break;
        case WTS_SESSION_UNLOCK:
        case WTS_CONSOLE_CONNECT:
        case WTS_REMOTE_CONNECT:
            refreshSession(w);
            PostMessageW(w, BackgroundEvent, 0, 0);
            break;
        }
    } else if (msg == WM_POWERBROADCAST) {
        if (wp == PBT_APMSUSPEND || wp == PBT_APMRESUMEAUTOMATIC || wp == PBT_APMRESUMESUSPEND)
            ++witnessPowerGeneration;
        if (wp == PBT_APMSUSPEND)
            requestLock(w);
        else if (wp == PBT_APMRESUMEAUTOMATIC) {
            // Some devices provide only the resume notification. Keep this
            // request independent of the actual Windows session lock state.
            requestLock(w);
            refreshSession(w);
        }
    } else if (msg == WM_TIMER && wp == SecurityTimer) {
        wr_expire_invite(0);
        // The WTS service can still be starting at sign-in. Recover without
        // requiring a restart, and retry a stale block after reconnect.
        if (!endpoint.watching)
            watchSession(w);
        else if (endpoint.blocked)
            refreshSession(w);
        if (endpoint.idleLimit && !privateDesktop()) {
            const auto idle = idleSeconds();
            if (idle != UINT_MAX && idle >= endpoint.idleLimit) {
                // This window procedure runs even inside a native file picker.
                // Latch the event until Rust polls it, even if input resumes.
                endpoint.idlePending = true;
                mediaBlocked.store(true, std::memory_order_release);
                protectDesktop(w);
                PostMessageW(w, BackgroundEvent, 0, 0);
            }
        }
        if (!tray.waiting && (tray.hidden || IsIconic(w)) && endpoint.locked && !endpoint.blocked)
            PostMessageW(w, BackgroundEvent, 0, 0);
    }
}
#include "desktop_menu.h"

void menu(POINT p) {
    if (activeMenu) return;
    auto m = CreatePopupMenu();
    if (!m)
        return;
    SetForegroundWindow(tray.window);
    if (p.x == -1 && p.y == -1)
        GetCursorPos(&p);
    TrayMenu appearance(m, p);
    SetMenuDefaultItem(m, Open, FALSE);
    activeMenu = &appearance;
    auto cmd =
        TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, p.x, p.y, 0, tray.window, nullptr);
    activeMenu = nullptr;
    DestroyMenu(m);
    PostMessageW(tray.window, WM_NULL, 0, 0);
    switch (cmd) {
    case Open:
        restore(false);
        break;
    case Alerts:
        tray.quiet = !tray.quiet;
        if (tray.waiting)
            tray.changed = true;
        else
            PostMessageW(tray.window, BackgroundEvent, 0, 0);
        break;
    case Sounds:
        tray.muted = !tray.muted;
        if (tray.waiting)
            tray.changed = true;
        else
            PostMessageW(tray.window, BackgroundEvent, 0, 0);
        break;
    case Options:
        tray.options = true;
        restore(false);
        break;
    case Quit:
        tray.closing = true;
        restore(false);
        if (!tray.waiting)
            PostMessageW(tray.window, WM_CLOSE, 0, 0);
        break;
    }
}
LRESULT CALLBACK procedure(HWND w, UINT msg, WPARAM wp, LPARAM lp, UINT_PTR id, DWORD_PTR) {
    endpointEvent(w, msg, wp);
    if (activeMenu && lp && msg == WM_MEASUREITEM &&
        activeMenu->measure(*reinterpret_cast<MEASUREITEMSTRUCT*>(lp))) return TRUE;
    if (activeMenu && lp && msg == WM_DRAWITEM &&
        activeMenu->draw(*reinterpret_cast<DRAWITEMSTRUCT*>(lp))) return TRUE;
    if (msg == attention.taskbarCreated && msg) {
        attention.ready = true;
        toolbar.added = false;
        refreshOverlay();
        updateTools();
        return 0;
    }
    if (msg == ToastClick) {
        if (wp && wp == attention.activation && !privateDesktop() && !tray.waiting) {
            attention.activation = 0;
            restore(true);
        }
        return 0;
    }
    if (msg == WM_SETFOCUS) stopFlash();
    if (msg == WM_SHOWWINDOW && !wp) resetTaskbar();
    if (msg == WM_COMMAND && toolClick(w, wp)) return 0;
    if (msg == WM_KILLFOCUS || privateDesktop())
        keys.pasteSequence = 0;
    // eframe shows a freshly rendered root window after its first paint.
    // Only an explicit restore from the shell should reveal a hidden room.
    if (msg == WM_WINDOWPOSCHANGING && tray.hidden && tray.installed) {
        auto pos = reinterpret_cast<WINDOWPOS *>(lp);
        if (pos->flags & SWP_SHOWWINDOW)
            pos->flags = (pos->flags & ~SWP_SHOWWINDOW) | SWP_NOACTIVATE | SWP_NOZORDER;
    }
    if (msg == WM_WINDOWPOSCHANGED && tray.minimizeOnShow &&
        (reinterpret_cast<WINDOWPOS *>(lp)->flags & SWP_SHOWWINDOW)) {
        tray.minimizeOnShow = false;
        PostMessageW(w, WM_SYSCOMMAND, SC_MINIMIZE, 0);
    }
    if (msg == WM_TIMER && wp == SecurityTimer)
        return 0;
    if (msg == WM_HOTKEY && wp == LockKey && endpoint.hotkey) {
        requestLock(w, true);
        return 0;
    }
    if (msg == WM_POWERBROADCAST && wp == PBT_APMRESUMEAUTOMATIC)
        resumeCount.fetch_add(1, std::memory_order_relaxed);
    if (msg == SetupRequest) {
        // A window message is never proof of consent. The client must confirm exit.
        static bool confirming = false;
        if (confirming || tray.closing || privateDesktop()) return 0;
        confirming = true;
        restore(false);
        const auto lang = PRIMARYLANGID(GetUserDefaultUILanguage());
        const auto text = (lang == LANG_CZECH || lang == LANG_SLOVAK)
            ? L"Ukončit BitWave kvůli instalaci? Probíhající hovory a sdílení se ukončí."
            : L"Exit BitWave for setup? Active calls and screen sharing will end.";
        const auto reply = MessageBoxW(w, text, L"BitWave", MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION);
        confirming = false;
        if (reply == IDYES && IsWindow(w)) {
            tray.closing = true;
            PostMessageW(w, WM_CLOSE, 0, 0);
        }
        return 0;
    }
    if (msg == OpenEvent) {
        if (wp && wp <= UINT_MAX) pendingJump = static_cast<UINT>(wp);
        restore(false);
        if (tray.waiting) PostMessageW(w, WM_NULL,0,0);
        return 1;
    }
    if (!tray.waiting && !privateDesktop() && shortcutMessage(w, msg, wp, lp))
        return 0;
    if (tray.waiting && msg == WM_CLOSE) {
        tray.closing = true;
        return 0;
    }
    if (msg == BackgroundEvent) {
        queued = false;
        if (tray.hidden || IsIconic(w))
            return DefSubclassProc(w, WM_PAINT, 0, 0);
        InvalidateRect(w, nullptr, FALSE);
        return 0;
    }
    if (msg == TrayEvent) {
        switch (LOWORD(lp)) {
        case NIN_SELECT:
        case NIN_KEYSELECT:
            restore(tray.ringing || tray.count);
            break;
        case NIN_BALLOONUSERCLICK:
            restore(true);
            break;
        case WM_CONTEXTMENU:
            menu({short(LOWORD(wp)), short(HIWORD(wp))});
            break;
        }
        return 0;
    }
    if (msg == WM_CLOSE && !tray.closing && tray.installed) {
        auto d = data();
        if (Shell_NotifyIconW(NIM_MODIFY, &d) || (tray.installed = add())) {
            if (endpoint.lockOnHide && !privateDesktop())
                requestLock(w);
            tray.hidden = true;
            ShowWindow(w, SW_HIDE);
            PostMessageW(w, BackgroundEvent, 0, 0);
            if (!tray.explained) {
                tray.explained = true;
                balloon(L"BitWave běží na pozadí", L"Aktivní hovor i sdílení pokračují. Pro ukončení klikni "
                                                    L"pravým tlačítkem na ikonu BitWave.");
            }
            return 0;
        }
    }
    if (msg == tray.created && tray.created) {
        resetTaskbar();
        tray.installed = add();
        if (!tray.installed && tray.hidden)
            restore(false);
        return 0;
    }
    if (msg == WM_NCDESTROY) {
        endAttention();
        wr_expire_invite(1);
        endpointThread = 0;
        if (!tray.waiting) {
            windowResume = {true, tray.hidden, IsIconic(w) != FALSE};
            mediaBlocked.store(true, std::memory_order_release);
        }
        KillTimer(w, SecurityTimer);
        if (endpoint.watching)
            WTSUnRegisterSessionNotification(w);
        if (endpoint.hotkey)
            UnregisterHotKey(w, LockKey);
        // A pending session lock or emergency shortcut must survive a lost
        // renderer, but registrations themselves belong to the old HWND.
        if (tray.waiting)
            endpoint = {};
        else
            endpoint.watching = endpoint.hotkey = false;
        if (keys.held)
            KillTimer(w, PushTimer);
        for (auto keyId : keys.id)
            if (keyId)
                UnregisterHotKey(w, keyId);
        keys = {};
        wakeWindow = nullptr;
        queued = false;
        RemovePropW(w,InstanceTag);
        RemovePropW(w,L"BitWave.Setup.RequestExit");
        RemoveWindowSubclass(w, procedure, id);
        if (tray.installed) {
            auto d = data();
            Shell_NotifyIconW(NIM_DELETE, &d);
        }
        DestroyIcon(tray.normal);
        DestroyIcon(tray.unread);
        for (auto &group : tray.indicators)
            for (auto &pair : group)
                for (auto badge : pair)
                    if (badge)
                        DestroyIcon(badge);
        tray = {};
    }
    return DefSubclassProc(w, msg, wp, lp);
}

} // namespace
extern "C" void bw_menu_palette(COLORREF panel, COLORREF text, COLORREF accent,
                                COLORREF edge, COLORREF danger) {
    if (endpointThread == GetCurrentThreadId())
        menuColors = {panel, text, accent, edge, danger};
}
// Session protection must work even when the shell icon is unavailable.
extern "C" int wr_watch_endpoint(HWND hwnd) {
    if (!hwnd || tray.window || !SetWindowSubclass(hwnd, procedure, TrayId, 0))
        return 0;
    tray.window = hwnd;
    wakeWindow = hwnd;
    endpointThread = GetCurrentThreadId();
    // Leave the gate closed across a graphics restart until Rust has
    // rechecked session and endpoint policy on the new window.
    mediaBlocked.store(windowResume.pending, std::memory_order_release);
    watchSession(hwnd);
    SetTimer(hwnd, SecurityTimer, 1000, nullptr);
    return 1;
}
extern "C" int wr_install(HWND hwnd) {
    if (!wr_watch_endpoint(hwnd))
        return 0;
    const auto previous = windowResume;
    windowResume = {};
    SetPropW(hwnd,InstanceTag,reinterpret_cast<HANDLE>(1));
    SetPropW(hwnd,L"BitWave.Setup.RequestExit",reinterpret_cast<HANDLE>(1));
    tray.normal = icon(false);
    tray.unread = icon(true);
    if (!tray.normal || !tray.unread)
        return 0;
    tray.created = RegisterWindowMessageW(L"TaskbarCreated");
    attention.taskbarCreated = RegisterWindowMessageW(L"TaskbarButtonCreated");
    auto hr = RoInitialize(RO_INIT_SINGLETHREADED);
    if (hr == RPC_E_CHANGED_MODE) hr = RoInitialize(RO_INIT_MULTITHREADED);
    attention.apartment = SUCCEEDED(hr);
    tray.installed = add();
    if (previous.pending) {
        tray.hidden = previous.hidden && tray.installed;
        tray.minimizeOnShow = !tray.hidden && previous.minimized;
        if (tray.hidden) {
            tray.explained = true;
            PostMessageW(hwnd, BackgroundEvent, 0, 0);
        }
    }
    if (startHidden && tray.installed) {
        startHidden=false;
        tray.explained=true;
        PostMessageW(hwnd, WM_CLOSE,0,0);
    }
    return tray.installed;
}
extern "C" int wr_media_blocked() {
    return mediaBlocked.load(std::memory_order_acquire);
}
extern "C" void wr_capture_indicator(int mic, int sharing) {
    if (endpointThread != GetCurrentThreadId())
        return;
    const UINT state = privateDesktop() ? 0u : (mic ? CaptureMic : 0u) | (sharing ? CaptureScreen : 0u);
    if (state == tray.capture)
        return;
    tray.capture = state;
    if (tray.installed) {
        auto d = data();
        Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}
extern "C" UINT wr_endpoint_poll(UINT *idle) {
    if (endpointThread != GetCurrentThreadId())
        return 0;
    *idle = endpoint.idlePending ? endpoint.idleLimit : idleSeconds();
    UINT state = (endpoint.lockRequested ? 1u : 0u) | (endpoint.emergency ? 2u : 0u) |
                 (endpoint.blocked ? 4u : 0u) | (endpoint.hotkey ? 8u : 0u) |
                 (endpoint.watching ? 16u : 0u);
    endpoint.lockRequested = endpoint.emergency = endpoint.idlePending = false;
    return state;
}
extern "C" void wr_endpoint_idle_limit(UINT seconds, int lockOnHide) {
    if (endpointThread == GetCurrentThreadId()) {
        endpoint.idleLimit = seconds;
        endpoint.lockOnHide = lockOnHide != 0;
    }
}
extern "C" void wr_endpoint_lock(int locked) {
    if (endpointThread != GetCurrentThreadId())
        return;
    if (!locked && endpoint.locked)
        endpoint.unlockedAt = GetTickCount64();
    bool entering = locked && !endpoint.locked;
    endpoint.locked = locked != 0;
    mediaBlocked.store(privateDesktop(), std::memory_order_release);
    if (entering)
        protectDesktop(tray.window);
}
extern "C" void wr_endpoint_hotkey(int enable) {
    if (endpointThread != GetCurrentThreadId() || tray.waiting || endpoint.hotkey == (enable != 0))
        return;
    if (enable) {
        endpoint.hotkey =
            RegisterHotKey(tray.window, LockKey, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, 'L') != FALSE;
    } else {
        UnregisterHotKey(tray.window, LockKey);
        endpoint.hotkey = false;
    }
}

namespace {
bool ownsHelloWindow(HWND w) {
    DWORD pid = 0;
    return w && GetWindowThreadProcessId(w, &pid) == endpointThread.load() && pid == GetCurrentProcessId();
}

// Run only on a dedicated MTA thread. Availability and verification use
// different WinRT operations. A verification never falls back to availability.
template <typename Result>
int helloOutcome(const winrt::Windows::Foundation::IAsyncOperation<Result> &op,
                 Result success, std::chrono::seconds timeout) {
    using winrt::Windows::Foundation::AsyncStatus;
    if (!op)
        return 0;
    const auto status = op.wait_for(timeout);
    if (status == AsyncStatus::Started) {
        op.Cancel();
        return 8;
    }
    if (status == AsyncStatus::Canceled)
        return 7;
    if (status != AsyncStatus::Completed)
        return 0;
    const auto result = op.GetResults();
    if (result == success)
        return 1;
    const int value = static_cast<int>(result);
    return value >= 1 && value <= 6 ? value + 1 : 0;
}
} // namespace

extern "C" HWND wr_hello_owner() {
    return endpointThread == GetCurrentThreadId() && !tray.waiting ? tray.window : nullptr;
}
extern "C" int wr_hello_task(HWND owner, const wchar_t *prompt) {
    using namespace winrt::Windows::Security::Credentials::UI;
    if (!ownsHelloWindow(owner))
        return 0;
    try {
        winrt::init_apartment(winrt::apartment_type::multi_threaded);
        struct Cleanup {
            ~Cleanup() { winrt::uninit_apartment(); }
        } cleanup;
        if (!prompt)
            return helloOutcome(UserConsentVerifier::CheckAvailabilityAsync(),
                                UserConsentVerifierAvailability::Available, std::chrono::seconds(15));
        if (!*prompt || !IsWindowVisible(owner) || IsIconic(owner))
            return 0;
        const auto interop = winrt::get_activation_factory<UserConsentVerifier>().as<IUserConsentVerifierInterop>();
        winrt::Windows::Foundation::IAsyncOperation<UserConsentVerificationResult> operation{nullptr};
        const winrt::hstring message{prompt};
        winrt::check_hresult(interop->RequestVerificationForWindowAsync(
            owner, reinterpret_cast<HSTRING>(winrt::get_abi(message)), winrt::guid_of<decltype(operation)>(),
            winrt::put_abi(operation)));
        return helloOutcome(operation, UserConsentVerificationResult::Verified, std::chrono::seconds(120));
    } catch (...) {
        return 0;
    }
}
extern "C" void wr_hello_wake(HWND owner) {
    // The message carries no result or pointer; only the Rust channel can
    // deliver the response to the request that initiated it.
    if (ownsHelloWindow(owner))
        PostMessageW(owner, BackgroundEvent, 0, 0);
}
// The UI thread takes a short-lived snapshot of visible screen regions.
// No pixels, window titles, or process data are read. Ignore translucent
// and shaped overlay windows rather than hiding a partially visible movie.
namespace {
struct ExposedRegion {
    HWND owner{};
    ULONGLONG updated{};
    HRGN visible{};
    POINT origin{};
    bool usable{};
    ~ExposedRegion() { if (visible) DeleteObject(visible); }
};
thread_local ExposedRegion exposure;
BOOL CALLBACK addMonitor(HMONITOR, HDC, LPRECT monitor, LPARAM data) {
    auto region = reinterpret_cast<HRGN>(data);
    auto part = CreateRectRgnIndirect(monitor);
    if (!part) return FALSE;
    const auto result = CombineRgn(region, region, part, RGN_OR);
    DeleteObject(part);
    return result != ERROR;
}
bool cloaked(HWND w) {
    DWORD value{};
    return SUCCEEDED(DwmGetWindowAttribute(w, DWMWA_CLOAKED, &value, sizeof(value))) && value;
}
bool refreshRegion(HWND w) {
    auto &s = exposure;
    if (!s.visible) s.visible = CreateRectRgn(0,0,0,0);
    if (!s.visible || !SetRectRgn(s.visible,0,0,0,0)) return false;
    s.origin = {};
    if (!ClientToScreen(w,&s.origin)) return false;
    if (cloaked(w)) return true;
    if (!EnumDisplayMonitors(nullptr,nullptr,addMonitor,reinterpret_cast<LPARAM>(s.visible))) return false;
    auto part = CreateRectRgn(0,0,0,0);
    if (!part) return false;
    auto other = w;
    bool ok = true;
    for (int i=0; i<96 && (other=GetWindow(other,GW_HWNDPREV)); ++i) {
        if (other == w) break;
        if (!IsWindowVisible(other) || IsIconic(other)) continue;
        if (GetWindowLongPtrW(other,GWL_EXSTYLE) & (WS_EX_LAYERED | WS_EX_TRANSPARENT)) continue;
        RECT rect{};
        if (cloaked(other) || FAILED(DwmGetWindowAttribute(other,DWMWA_EXTENDED_FRAME_BOUNDS,&rect,sizeof(rect)))) continue;
        if (GetWindowRgn(other,part) != ERROR) continue;
        if (!SetRectRgn(part,rect.left,rect.top,rect.right,rect.bottom)
            || CombineRgn(s.visible,s.visible,part,RGN_DIFF)==ERROR) {
            ok = false;
            break;
        }
    }
    DeleteObject(part);
    return ok;
}
}
extern "C" int bw_exposed(int left,int top,int right,int bottom) {
    if (endpointThread != GetCurrentThreadId() || !tray.window) return 1;
    auto w = tray.window;
    auto &s = exposure;
    if (tray.hidden || IsIconic(w) || !IsWindowVisible(w)) {
        s.owner = nullptr;
        return 0;
    }
    const auto now = GetTickCount64();
    if (s.owner != w || now - s.updated >= 180) {
        s.owner = w;
        s.updated = now;
        s.usable = refreshRegion(w);
    }
    if (!s.usable) return 1;
    RECT rect{left,top,right,bottom};
    OffsetRect(&rect,s.origin.x,s.origin.y);
    return RectInRegion(s.visible,&rect);
}

extern "C" UINT wr_state() {
    UINT state = (focused() ? 1 : 0) | (tray.hidden ? 2 : 0) | (tray.jump ? 4 : 0) | (tray.quiet ? 8 : 0);
    state |= (tray.muted ? 16 : 0) | (tray.options ? 32 : 0);
    tray.options = false;
    tray.jump = false;
    return state;
}
extern "C" void bw_thumbnail(const BYTE* codes) {
    if (endpointThread != GetCurrentThreadId()) return;
    Tools next{};
    if (codes && !privateDesktop()) {
        for (size_t i = 0; i < next.size(); ++i)
            if (codes[i] <= unsigned(Tool::OpenRoom)) next[i] = Tool(codes[i]);
    }
    if (toolbar.buttons == next) return;
    toolbar.buttons = next;
    updateTools();
}
extern "C" UINT bw_take_tool() {
    if (endpointThread != GetCurrentThreadId()) return 0;
    const auto code = toolbar.clicked;
    toolbar.clicked = Tool::None;
    return privateDesktop() ? 0u : unsigned(code);
}
extern "C" void bw_attention(UINT messages, UINT requests, UINT flags) {
    if (endpointThread != GetCurrentThreadId()) return;
    setAttention(messages, requests, privateDesktop() ? 0 : flags);
}
extern "C" void bw_clear_notice() {
    if (endpointThread != GetCurrentThreadId()) return;
    dismissSystemNotice();
    stopFlash();
}
extern "C" void wr_prefs(int visuals, int presence_sound) {
    tray.quiet = !visuals;
    tray.muted = !presence_sound;
}
extern "C" void bw_notify(const wchar_t *title, const wchar_t *body, int call, int popup, int pulse) {
    if (endpointThread != GetCurrentThreadId() || focused() || privateDesktop() || tray.quiet) return;
    if (pulse) flash(call != 0);
    if (!popup) return;
    dismissSystemNotice();
#if BITWAVE_MSIX
    if (showToast(title, body, call != 0)) return;
#endif
    // Also works for portable copies without a registered package identity.
    balloon(title, body);
    attention.balloon = true;
}
// UI thread only. PlaySound borrows the WAV until completion or cancellation.
// Stop before replacing it and keep at most one two-second clip resident.
extern "C" int wr_play(const BYTE *pcm, UINT bytes, UINT volume) {
    constexpr UINT rate = 24000;
    static BYTE wav[44 + 4 * rate];
    if (!pcm)
        return PlaySoundW(nullptr, nullptr, 0);
    if (privateDesktop() || !volume || volume > 100 || !bytes || bytes > 4 * rate || bytes % 2)
        return 0;
    if (!PlaySoundW(nullptr, nullptr, 0))
        return 0;
    auto put = [](UINT i, DWORD v, UINT len = 4) { memcpy(wav + i, &v, len); };
    memcpy(wav, "RIFF", 4);
    put(4, 36 + bytes);
    memcpy(wav + 8, "WAVEfmt ", 8);
    put(16, 16);
    put(20, 1, 2);
    put(22, 1, 2);
    put(24, rate);
    put(28, rate * 2);
    put(32, 2, 2);
    put(34, 16, 2);
    memcpy(wav + 36, "data", 4);
    put(40, bytes);
    for (UINT i = 0; i < bytes; i += 2) {
        short sample;
        memcpy(&sample, pcm + i, 2);
        sample = short(int(sample) * int(volume) / 100);
        memcpy(wav + 44 + i, &sample, 2);
    }
    return PlaySoundW(reinterpret_cast<LPCWSTR>(wav), nullptr,
                      SND_ASYNC | SND_MEMORY | SND_NODEFAULT);
}
extern "C" unsigned wr_resume_count() {
    return resumeCount.load(std::memory_order_relaxed);
}
extern "C" void wr_wake() {
    if (auto w = wakeWindow.load(); w && !queued.exchange(true)) {
        if (!PostMessageW(w, BackgroundEvent, 0, 0))
            queued = false;
    }
}

// Only modify the named entry for this user. An uninstall must never remove
// a different installation's registration (e.g. a separate portable copy).
extern "C" void bw_quit_for_update() {
    tray.closing = true;
    PostMessageW(tray.window, WM_CLOSE, 0, 0);
}

extern "C" LONG wr_startup(int action, int *enabled) {
    constexpr auto key = L"Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    constexpr auto name = L"BitWave";
    constexpr auto legacy = L"WaveRoom";
    wchar_t exe[MAX_PATH + 1]{}, command[MAX_PATH + 1]{}, current[MAX_PATH + 1]{};
    DWORD len = GetModuleFileNameW(nullptr, exe, MAX_PATH + 1);
    if (!len)
        return GetLastError();
    // Register the stable launcher, never the transient version directory.
    if (GetEnvironmentVariableW(L"BITWAVE_SUPERVISED", nullptr, 0)) {
        constexpr auto suffix = L"\\current\\BitWave.exe";
        const size_t n = wcslen(suffix);
        auto slot = len >= n && !_wcsicmp(exe + len - n, suffix) ? exe + len - n : nullptr;
        if (!slot) {
            slot = wcsstr(exe, L"\\versions\\");
            if (slot)
                while (auto next = wcsstr(slot + 1, L"\\versions\\")) slot = next;
        }
        if (slot) {
            wcscpy_s(slot, MAX_PATH + 1 - (slot - exe), L"\\BitWave.exe");
            len = DWORD(wcslen(exe));
        }
    }
    if (len + 9 > MAX_PATH)
        return ERROR_FILENAME_EXCED_RANGE;
    swprintf_s(command, L"\"%s\" --tray", exe);
    auto read = [&](const wchar_t *entry) {
        DWORD bytes = sizeof(current);
        return RegGetValueW(HKEY_CURRENT_USER, key, entry, RRF_RT_REG_SZ, nullptr, current, &bytes);
    };
    auto write = [&](const wchar_t *entry) {
        return RegSetKeyValueW(HKEY_CURRENT_USER, key, entry, REG_SZ, command,
                               DWORD((wcslen(command)+1)*sizeof(wchar_t)));
    };
    auto status = read(name);
    if (status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND)
        return status;
    const bool registered = status == ERROR_SUCCESS;
    const bool matches = registered && _wcsicmp(command,current)==0;
    *enabled = matches;
    // Keep an existing Run value's name so Windows retains its startup
    // preference. Only retarget the old executable in this same directory.
    const auto base = wcsrchr(exe,L'\\');
    if (!registered && base && !_wcsicmp(base+1,L"BitWave.exe") && read(legacy)==ERROR_SUCCESS) {
        wchar_t old[MAX_PATH+1]{};
        swprintf_s(old,L"\"%.*sOzvena.exe\" --tray",int(base+1-exe),exe);
        const bool previous = !_wcsicmp(current,old);
        if (previous || !_wcsicmp(command,current)) {
            if (action==2) return RegDeleteKeyValueW(HKEY_CURRENT_USER,key,legacy);
            if (previous && (action==3 || action==1)) {
                status=write(legacy);
                if (status!=ERROR_SUCCESS) return status;
            }
            *enabled=1;
            return ERROR_SUCCESS;
        }
    }
    if (action == 1 && !matches) {
        if (registered) return ERROR_ALREADY_EXISTS;
        status = write(name);
        if (status == ERROR_SUCCESS) *enabled = 1;
        return status;
    }
    if (action == 2 && matches) {
        status = RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name);
        if (status == ERROR_SUCCESS) *enabled = 0;
        return status;
    }
    return ERROR_SUCCESS;
}

// Keep the GPU and eframe entirely uninitialized until Open. The hidden
// top-level window receives TaskbarCreated if Explorer restarts.
// 0 = quit, 1 = open, 2 = options, 4 = preferences changed (+ flag bits).
extern "C" int wr_claim_instance(int silent, UINT action) {
    pendingJump = action;
    return claimInstance(silent != 0);
}
extern "C" UINT bw_take_jump() {
    const UINT action = pendingJump;
    pendingJump = 0;
    return action;
}
extern "C" UINT wr_wait(int start, int visuals, int sounds) {
    constexpr auto title = InstanceTag;
    if (!claimInstance(start!=0)) return 0;
    if (!tray.waiting) {
        if (auto existing = FindWindowW(L"Static", title)) {
            if (start || PostMessageW(existing, TrayEvent, 0, MAKELPARAM(NIN_SELECT, TrayId)))
                return 0;
        }
        if (start==2) { startHidden=true; return 1; }
        if (!start)
            return 1;
        auto w = CreateWindowExW(WS_EX_TOOLWINDOW, L"Static", title, WS_POPUP, 0, 0, 0, 0, nullptr, nullptr,
                                 GetModuleHandleW(nullptr), nullptr);
        if (!w)
            return 1;
        if (!wr_install(w)) {
            DestroyWindow(w);
            return 1;
        }
        tray.waiting = true;
        tray.hidden = true;
        wr_prefs(visuals, sounds);
    }
    while (tray.hidden && !tray.closing) {
        MSG m{};
        auto result = GetMessageW(&m, nullptr, 0, 0);
        if (result <= 0) {
            tray.closing = result == 0;
            break;
        }
        TranslateMessage(&m);
        DispatchMessageW(&m);
        if (tray.changed) {
            tray.changed = false;
            return 4 | (tray.quiet ? 8 : 0) | (tray.muted ? 16 : 0);
        }
    }
    auto action = tray.closing ? 0u : tray.options ? 2u : 1u;
    if (tray.window)
        DestroyWindow(tray.window);
    return action;
}

extern "C" void wr_loading(int show) {
    if (show && startHidden) return;
    if (!show) {
        if (loading) DestroyWindow(loading);
        loading=nullptr;
        if (tray.window && !tray.hidden && !tray.waiting) {
            if (!MonitorFromWindow(tray.window, MONITOR_DEFAULTTONULL)) {
                SetWindowPos(tray.window,nullptr,40,40,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE);
            }
            restore(false);
        }
        return;
    }
    RECT r{};
    SystemParametersInfoW(SPI_GETWORKAREA,0,&r,0);
    loading=CreateWindowExW(WS_EX_TOOLWINDOW,L"STATIC",L"BitWave    ·    Spouštím aplikaci…",
        WS_POPUP|WS_BORDER|SS_CENTER|SS_CENTERIMAGE,(r.right+r.left-320)/2,(r.bottom+r.top-76)/2,
        320,76,nullptr,nullptr,GetModuleHandleW(nullptr),nullptr);
    if (loading) {
        SendMessageW(loading,WM_SETFONT,reinterpret_cast<WPARAM>(GetStockObject(DEFAULT_GUI_FONT)),0);
        ShowWindow(loading,SW_SHOWNOACTIVATE);
        UpdateWindow(loading);
    }
}

extern "C" int wr_bind(UINT slot, UINT code, int probe) {
    if (slot >= 4 || !tray.window || tray.waiting)
        return 0;
    if (keys.code[slot] == code)
        return 1;
    // Register the replacement before giving up a working combination.
    UINT id = 0x5a10 + 2 * slot;
    if (keys.id[slot] == id)
        ++id;
    if (code && !RegisterHotKey(tray.window, id, (code >> 8) | MOD_NOREPEAT, code & 255))
        return 0;
    if (probe) {
        if (code)
            UnregisterHotKey(tray.window, id);
        return 1;
    }
    if (keys.id[slot])
        UnregisterHotKey(tray.window, keys.id[slot]);
    if (slot == PushSlot && keys.held)
        releasePush(tray.window);
    keys.events &= ~(1u << slot);
    keys.id[slot] = code ? id : 0;
    keys.code[slot] = code;
    return 1;
}
extern "C" UINT wr_capture(int mode) {
    UINT result = keys.captured;
    keys.captured = 0;
    if (mode >= 0)
        keys.recording = mode != 0;
    return result;
}
extern "C" DWORD bw_take_paste() {
    const auto sequence = keys.pasteSequence;
    keys.pasteSequence = 0;
    return sequence && tray.window && GetForegroundWindow() == tray.window &&
        !tray.hidden && !privateDesktop() ? sequence : 0;
}

extern "C" UINT wr_keys() {
    if (keys.held && !held(keys.code[PushSlot]))
        releasePush(tray.window);
    UINT result = keys.events;
    keys.events = 0;
    return result;
}
extern "C" int wr_held(UINT code) { return held(code); }
extern "C" void wr_open_picker() {
    if (tray.window && !tray.waiting)
        restore(false);
}

extern "C" int wr_pick_image(wchar_t *buf, DWORD len) {
    OPENFILENAMEW dialog{};
    dialog.lStructSize = sizeof(dialog);
    dialog.hwndOwner = tray.window;
    dialog.lpstrFilter = L"PNG, JPEG, GIF\0*.png;*.jpg;*.jpeg;*.gif\0";
    dialog.lpstrFile = buf;
    dialog.nMaxFile = len;
    dialog.Flags = OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT;
    return GetOpenFileNameW(&dialog) && !privateDesktop();
}

extern "C" int bw_chat_file(int mode, const wchar_t *name, wchar_t *out, int capacity) {
    const bool save = mode == 1, multi = mode == 2;
    if (!out || capacity < 2 || privateDesktop())
        return 0;
    out[0] = L'\0';
    if (save && name) {
        const auto limit = static_cast<size_t>(capacity);
        const auto len = wcsnlen_s(name, limit);
        if (len >= limit)
            return 0;
        std::wmemcpy(out, name, len + 1);
    }

    OPENFILENAMEW dialog{};
    dialog.lStructSize = sizeof(dialog);
    dialog.hwndOwner = tray.window;
    dialog.lpstrTitle = save ? L"Uložit přílohu jako" : multi ? L"Vybrat přílohy" : L"Vybrat soubor k odeslání";
    dialog.lpstrFilter = L"Všechny soubory\0*.*\0";
    dialog.lpstrFile = out;
    dialog.nMaxFile = static_cast<DWORD>(capacity);
    dialog.Flags = OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT |
                   OFN_NODEREFERENCELINKS | OFN_HIDEREADONLY |
                   (multi ? OFN_EXPLORER | OFN_ALLOWMULTISELECT : 0) |
                   (save ? OFN_NOTESTFILECREATE : OFN_FILEMUSTEXIST);
    if (!save) {
        if (GetOpenFileNameW(&dialog))
            return !privateDesktop();
        return CommDlgExtendedError() == FNERR_BUFFERTOOSMALL ? -1 : 0;
    }

    // Rust also commits without replacing existing files after the transfer.
    while (!privateDesktop() && GetSaveFileNameW(&dialog) && !privateDesktop()) {
        if (GetFileAttributesW(out) == INVALID_FILE_ATTRIBUTES)
            return 1;
        MessageBoxW(tray.window, L"Soubor už existuje. Vyber jiný název nebo složku.",
                    L"BitWave", MB_OK | MB_ICONINFORMATION);
    }
    return 0;
}

#include <d2d1_1.h>
#include <dwrite.h>
#include <wincodec.h>
#include <wrl/client.h>

namespace {
using Microsoft::WRL::ComPtr;
struct WindowsEmoji {
    static constexpr UINT side = 64;
    HRESULT com = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    ComPtr<ID2D1Factory> factory;
    ComPtr<IDWriteFactory> write;
    ComPtr<IWICBitmap> bitmap;
    ComPtr<ID2D1RenderTarget> target;
    ComPtr<ID2D1SolidColorBrush> brush;
    ComPtr<IDWriteTextFormat> font;
    WindowsEmoji() {
        ComPtr<IWICImagingFactory> wic;
        if (FAILED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&wic))) ||
            FAILED(wic->CreateBitmap(side, side, GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad, &bitmap)) ||
            FAILED(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, factory.GetAddressOf())) ||
            FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory),
                                       reinterpret_cast<IUnknown **>(write.GetAddressOf())))) return;
        auto props = D2D1::RenderTargetProperties(D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED), 96, 96);
        if (FAILED(factory->CreateWicBitmapRenderTarget(bitmap.Get(), props, &target)) ||
            FAILED(write->CreateTextFormat(L"Segoe UI Emoji", nullptr, DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 48, L"cs-CZ", &font))) return;
        font->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        font->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        font->SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        target->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        target->CreateSolidColorBrush(D2D1::ColorF(D2D1::ColorF::White), &brush);
    }
    ~WindowsEmoji() {
        brush.Reset(); font.Reset(); target.Reset(); bitmap.Reset(); write.Reset(); factory.Reset();
        if (SUCCEEDED(com)) CoUninitialize();
    }
    bool render(const wchar_t *text, UINT len, BYTE *dest) {
        if (!brush || len == 0 || len > 48) return false;
        target->BeginDraw();
        target->Clear(D2D1::ColorF(0.f, 0.f, 0.f, 0.f));
        target->DrawText(text,len,font.Get(),D2D1::RectF(0,0,side,side),brush.Get(),
                         D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        if (FAILED(target->EndDraw())) return false;
        return SUCCEEDED(bitmap->CopyPixels(nullptr, side*4, side*side*4, dest));
    }
};
}
extern "C" int wr_emoji(const wchar_t *text, UINT len, BYTE *dest) {
    WindowsEmoji renderer;
    return renderer.render(text,len,dest);
}
// Requested explicitly by the user from a focused composer or reaction field.
extern "C" int wr_emoji_panel() {
    if (!tray.window || GetForegroundWindow()!=tray.window || held(VK_LWIN) || held(VK_RWIN)
        || held(VK_CONTROL) || held(VK_MENU) || held(VK_SHIFT)) return 0;
    INPUT input[4]{};
    for (int i=0; i<4; ++i) {
        input[i].type=INPUT_KEYBOARD;
        input[i].ki.wVk=(i==0 || i==3) ? VK_LWIN : VK_OEM_PERIOD;
        input[i].ki.dwFlags=i>=2 ? KEYEVENTF_KEYUP : 0;
    }
    return SendInput(4,input,sizeof(INPUT))==4;
}

extern "C" int wr_identity_file(wchar_t *buf, DWORD len, int save) {
    OPENFILENAMEW dialog{};
    dialog.lStructSize=sizeof(dialog);
    dialog.hwndOwner=tray.window;
    dialog.lpstrFilter=save ? L"BitWave – záloha identity\0*.bwidentity\0" : L"BitWave – záloha identity\0*.bwidentity;*.wridentity;*.wrwallet\0";
    dialog.lpstrDefExt=L"bwidentity";
    if(save==5 || save==6){
        save-=5;
        dialog.lpstrFilter=L"BitWave – obnova správy místnosti\0*.bwrecovery\0";
        dialog.lpstrDefExt=L"bwrecovery";
    }else if(save==4){
        save=1;
        dialog.lpstrFilter=L"BitWave – výsledky měření\0*.json\0";
        dialog.lpstrDefExt=L"json";
        if(buf && len && !*buf)
            wcscpy_s(buf,len,L"BitWave-Benchmark.json");
    }else if(save>=2){
        save-=2;
        dialog.lpstrFilter=save ? L"BitWave – záloha místnosti\0*.bwroom\0" : L"BitWave – záloha místnosti\0*.bwroom;*.wrroom\0";
        dialog.lpstrDefExt=L"bwroom";
    }
    dialog.lpstrFile=buf;
    dialog.nMaxFile=len;
    dialog.Flags=OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT |
        (save ? OFN_OVERWRITEPROMPT : OFN_FILEMUSTEXIST);
    return (save ? GetSaveFileNameW(&dialog) : GetOpenFileNameW(&dialog)) && !privateDesktop();
}

#include "endpoint_clipboard.h"
