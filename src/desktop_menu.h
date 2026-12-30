#pragma once
// The logon tray can run without an egui viewport. Keep Windows in charge
// of keyboard navigation, dismissal, checked states and command dispatch.
struct MenuColors {
    COLORREF panel, text, accent, edge, danger;
} menuColors{RGB(29,40,49), RGB(245,248,250), RGB(101,235,202),
             RGB(53,66,79), RGB(255,144,157)};

struct TrayMenu {
    struct Entry {
        Command id;
        const wchar_t* label;
        const wchar_t* icon;
        bool divider;
    };
    static constexpr Entry rows[] = {
        {Open, L"Otevřít BitWave", L"\xE8A7", false},
        {Alerts, L"Zobrazovat oznámení", L"\xEA8F", true},
        {Sounds, L"Zvuky příchodů a odchodů", L"\xE767", false},
        {Options, L"Nastavení BitWave…", L"\xE713", true},
        {Quit, L"Ukončit BitWave", L"\xE7E8", true},
    };
    const HMENU handle;
    const MenuColors colors = menuColors;
    UINT dpi = 96;
    HFONT font{}, icons{};
    HBRUSH background{};

    int px(int logical) const { return MulDiv(logical, dpi, 96); }

    TrayMenu(HMENU m, POINT point) : handle(m) {
        HIGHCONTRASTW contrast{sizeof(contrast)};
        UINT x, y;
        if (SystemParametersInfoW(SPI_GETHIGHCONTRAST, sizeof(contrast), &contrast, 0) &&
            !(contrast.dwFlags & HCF_HIGHCONTRASTON) &&
            SUCCEEDED(GetDpiForMonitor(MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST),
                                       MDT_EFFECTIVE_DPI, &x, &y))) {
            dpi = x;
            auto makeFont = [&](int size, const wchar_t* face) {
                return CreateFontW(-px(size), 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE,
                                   DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
                                   CLEARTYPE_QUALITY, DEFAULT_PITCH, face);
            };
            font = makeFont(14, L"Segoe UI");
            icons = makeFont(17, L"Segoe Fluent Icons");
            background = CreateSolidBrush(colors.panel);
        }
        MENUINFO info{sizeof(info)};
        info.fMask = MIM_BACKGROUND;
        info.hbrBack = background;
        const bool styled = font && icons && background && SetMenuInfo(m, &info);
        for (const auto& row : rows) {
            if (!styled && row.divider) AppendMenuW(m, MF_SEPARATOR, 0, nullptr);
            bool checked = (row.id == Alerts && !tray.quiet) || (row.id == Sounds && !tray.muted);
            AppendMenuW(m, MF_STRING | (checked ? MF_CHECKED : 0), row.id, row.label);
            if (styled) {
                // Retain the native string for accessibility.
                MENUITEMINFOW item{sizeof(item)};
                item.fMask = MIIM_FTYPE | MIIM_DATA;
                item.fType = MFT_OWNERDRAW;
                item.dwItemData = reinterpret_cast<ULONG_PTR>(this);
                SetMenuItemInfoW(m, row.id, FALSE, &item);
            }
        }
    }
    ~TrayMenu() {
        if (font) DeleteObject(font);
        if (icons) DeleteObject(icons);
        if (background) DeleteObject(background);
    }
    bool measure(MEASUREITEMSTRUCT& m) const {
        if (m.CtlType != ODT_MENU || m.itemData != reinterpret_cast<ULONG_PTR>(this) ||
            m.itemID < Open || m.itemID > Quit) return false;
        m.itemWidth = px(256);
        m.itemHeight = px(33 + (rows[m.itemID - Open].divider ? 8 : 0));
        return true;
    }
    bool draw(const DRAWITEMSTRUCT& d) const {
        if (d.CtlType != ODT_MENU || reinterpret_cast<HMENU>(d.hwndItem) != handle ||
            d.itemID < Open || d.itemID > Quit) return false;
        const auto& row = rows[d.itemID - Open];
        const auto dc = d.hDC;
        const int saved = SaveDC(dc);
        if (!saved) return false;
        auto r = d.rcItem;
        FillRect(dc, &r, background);
        SelectObject(dc, GetStockObject(DC_BRUSH));
        SelectObject(dc, GetStockObject(NULL_PEN));
        if (row.divider) {
            SetDCBrushColor(dc, colors.edge);
            Rectangle(dc, r.left + px(7), r.top + px(3), r.right - px(7), r.top + px(4));
            r.top += px(8);
        }
        const bool hot = (d.itemState & ODS_SELECTED) != 0;
        const auto tint = row.id == Quit ? colors.danger : colors.accent;
        if (hot) {
            auto mix = [](int a, int b) { return (a * 9 + b) / 10; };
            auto bg = colors.panel;
            SetDCBrushColor(dc, RGB(mix(GetRValue(bg), GetRValue(tint)),
                                    mix(GetGValue(bg), GetGValue(tint)),
                                    mix(GetBValue(bg), GetBValue(tint))));
            RoundRect(dc, r.left + px(5), r.top + px(1), r.right - px(5),
                      r.bottom - px(1), px(10), px(10));
        }
        constexpr UINT format = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, tint);
        SelectObject(dc, icons);
        RECT symbol{r.left + px(6), r.top, r.left + px(40), r.bottom};
        DrawTextW(dc, row.icon, -1, &symbol, format | DT_CENTER);
        if (d.itemState & ODS_CHECKED) {
            symbol.left = r.right - px(36);
            symbol.right = r.right - px(6);
            DrawTextW(dc, L"\xE73E", -1, &symbol, format | DT_CENTER);
        }
        SelectObject(dc, font);
        SetTextColor(dc, hot || row.id == Quit ? tint : colors.text);
        r.left += px(42);
        r.right -= px(36);
        DrawTextW(dc, row.label, -1, &r, format | DT_END_ELLIPSIS);
        RestoreDC(dc, saved);
        return true;
    }
};
TrayMenu* activeMenu{};
