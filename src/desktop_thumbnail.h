#pragma once
// Explorer accepts at most seven fixed slots, added once per taskbar button.
// Keep the action codes synchronized with src/app/alerts/thumbnail.rs.
enum class Tool : BYTE {
    None, Inbox, Unread, Friends, Join, Answer, Decline, Mute, Unmute, BlockPtt, EnablePtt,
    Silence, Listen, Pick, Stop, HangUp, Cancel, OpenRoom
};
using Tools = std::array<Tool, 7>;
constexpr UINT FirstTool = 0x6b10;
struct Toolbar {
    Tools buttons{};
    Tool clicked{};
    bool added{};
} toolbar;

const wchar_t* toolHint(Tool t) {
    constexpr const wchar_t* names[] = {
        L"", L"Centrum oznámení", L"Otevřít nepřečtené zprávy", L"Přátelé a soukromé zprávy",
        L"Připojit k hovoru s vypnutým mikrofonem", L"Přijmout hovor s vypnutým mikrofonem",
        L"Odmítnout hovor", L"Ztlumit mikrofon", L"Zapnout mikrofon",
        L"Blokovat Push to Talk", L"Povolit Push to Talk", L"Vypnout zvuk", L"Zapnout zvuk",
        L"Vybrat okno nebo monitor ke sdílení", L"Zastavit sdílení obrazovky", L"Ukončit hovor",
        L"Zrušit volání", L"Otevřít místnost s hovorem"
    };
    static_assert(std::size(names) == unsigned(Tool::OpenRoom) + 1);
    return names[unsigned(t)];
}

DWORD toolPixel(Tool t, int x, int y) {
    if (t == Tool::None) return 0;
    const auto stroke = [&](float ax, float ay, float bx, float by, float radius = 1.4f) {
        const float u = bx-ax, v = by-ay;
        const float p = std::clamp(((x-ax)*u + (y-ay)*v) / (u*u+v*v), 0.f, 1.f);
        const float dx = x-ax-p*u, dy = y-ay-p*v;
        return dx*dx + dy*dy <= radius*radius;
    };
    const auto dot = [&](int cx, int cy, int r) {
        return (x-cx)*(x-cx) + (y-cy)*(y-cy) <= r*r;
    };
    const auto box = [&](int l, int top, int r, int b) {
        return x >= l && x <= r && y >= top && y <= b;
    };
    bool ink = false;
    DWORD color = 0xffc7dae8;
    switch (t) {
    case Tool::Unread:
    case Tool::Inbox:
        ink = (box(5,6,26,21) && !box(8,9,23,18)) || stroke(9,21,9,26) || stroke(9,26,16,20)
           || stroke(12,14,19,14);
        if (t == Tool::Unread) {
            color = 0xff66ebc7;
            if (dot(25,6,6)) return dot(25,6,4) ? 0xffff607c : 0;
        }
        break;
    case Tool::Friends:
        ink = dot(12,10,5) || dot(23,11,4) || (y <= 26 && (dot(12,26,9) || dot(23,26,7)));
        break;
    case Tool::Answer: case Tool::Join: case Tool::OpenRoom:
        color = 0xff54ee87;
        ink = handset(x, y);
        break;
    case Tool::Decline: case Tool::Cancel: case Tool::HangUp:
        color = 0xffff607c;
        ink = dot(16,30,20) && !dot(16,30,14) && y < 19;
        ink |= (box(2,15,9,21) || box(22,15,29,21));
        break;
    case Tool::Mute: case Tool::Unmute: case Tool::EnablePtt: case Tool::BlockPtt:
        ink = stroke(16,7,16,15,4.f) || stroke(16,23,16,27) || stroke(11,28,21,28)
           || (y >= 14 && dot(16,14,10) && !dot(16,14,7));
        color = 0xff66ebc7;
        break;
    case Tool::Listen: case Tool::Silence:
        ink = box(3,12,10,20) || (box(9,6,16,26) && std::abs(y-16) <= x-6)
           || (x>19 && dot(15,16,9) && !dot(15,16,6))
           || (x>22 && dot(15,16,14) && !dot(15,16,11));
        break;
    case Tool::Pick: case Tool::Stop:
        ink = (box(3,5,28,23) && !box(6,8,25,20)) || stroke(16,24,16,27) || stroke(10,28,22,28);
        if (t == Tool::Stop) {
            ink |= box(12,10,19,17);
            color = 0xffff607c;
        } else {
            ink |= stroke(16,18,16,11) || stroke(12,14,16,10) || stroke(16,10,20,14);
            color = 0xff66ebc7;
        }
        break;
    default: break;
    }
    if ((t == Tool::Unmute || t == Tool::EnablePtt || t == Tool::Listen) &&
         stroke(5,5,27,27,3.f))
        return stroke(5,5,27,27,1.7f) ? 0xffff607c : 0;
    return ink ? color : 0;
}

void updateTools() {
    if (!ensureTaskbar()) return;
    if (!toolbar.added && toolbar.buttons == Tools{}) return;
    THUMBBUTTON buttons[7]{};
    for (UINT i = 0; i < std::size(buttons); ++i) {
        auto &b = buttons[i];
        const auto tool = toolbar.buttons[i];
        b.dwMask = tool == Tool::None ? THB_FLAGS : THB_ICON | THB_FLAGS | THB_TOOLTIP;
        b.iId = FirstTool + i;
        b.dwFlags = tool == Tool::None ? THBF_HIDDEN : THBF_DISMISSONCLICK;
        if (tool != Tool::None)
            b.hIcon = makeIcon([tool](int x,int y){ return toolPixel(tool,x,y); });
        wcscpy_s(b.szTip, toolHint(tool));
    }
    auto bar = attention.taskbar;
    const auto hr = toolbar.added
        ? bar->ThumbBarUpdateButtons(tray.window, UINT(std::size(buttons)), buttons)
        : bar->ThumbBarAddButtons(tray.window, UINT(std::size(buttons)), buttons);
    for (auto &b : buttons)
        if (b.hIcon) DestroyIcon(b.hIcon);
    if (SUCCEEDED(hr)) toolbar.added = true;
}

bool toolClick(HWND w, WPARAM wp) {
    if (HIWORD(wp) != THBN_CLICKED) return false;
    const UINT index = LOWORD(wp) - FirstTool;
    if (index >= toolbar.buttons.size()) return false;
    if (!toolbar.added || privateDesktop() || tray.hidden || tray.waiting || tray.closing) return true;
    const auto tool = toolbar.buttons[index];
    if (tool == Tool::None || toolbar.clicked != Tool::None) return true;
    toolbar.clicked = tool;
    if (tool == Tool::Inbox || tool == Tool::Unread || tool == Tool::Friends ||
        tool == Tool::Pick || tool == Tool::OpenRoom || tool == Tool::Answer || tool == Tool::Join)
        restore(false);
    PostMessageW(w, BackgroundEvent, 0, 0);
    return true;
}
