#pragma once
// The egui window is SDR. Present linear FP16 on a separate flip-model
// swap chain on the UI thread, only on an output with HDR enabled.
static bool hdrEnabled(IDXGIFactory2 *factory, HMONITOR monitor) {
    for (UINT a = 0;; a++) {
        ComPtr<IDXGIAdapter1> adapter;
        if (FAILED(factory->EnumAdapters1(a, &adapter)))
            return false;
        for (UINT n = 0;; n++) {
            ComPtr<IDXGIOutput> out;
            if (FAILED(adapter->EnumOutputs(n, &out)))
                break;
            ComPtr<IDXGIOutput6> advanced;
            DXGI_OUTPUT_DESC1 desc = {};
            if (SUCCEEDED(out.As(&advanced)) && SUCCEEDED(advanced->GetDesc1(&desc)) &&
                desc.Monitor == monitor)
                return desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
        }
    }
}
struct HdrWindow : DeviceUser {
    HWND window = nullptr, child = nullptr;
    ComPtr<IDXGIFactory2> factory;
    ComPtr<IDXGISwapChain3> swap;
    // Pending presentation can outlive its HWND. Keep device rebinding
    // suspended until the last copy on that queue has retired as well.
    struct Buffers : DeviceUser {
        Graphics copy;
        Tex inputs[Depth], targets[Depth];
        Point pending() const { return copy.pending(); }
    };
    std::unique_ptr<Buffers> buffers = std::make_unique<Buffers>();
    UINT width = 0, height = 0;
    static LRESULT CALLBACK proc(HWND wnd, UINT msg, WPARAM key, LPARAM data) {
        if (msg == WM_CLOSE || msg == WM_LBUTTONDBLCLK || msg == WM_DISPLAYCHANGE ||
            (msg == WM_KEYDOWN && (key == VK_ESCAPE || key == VK_F11))) {
            ShowWindow(wnd, SW_HIDE);
            return 0;
        }
        return DefWindowProcW(wnd, msg, key, data);
    }
    ~HdrWindow() {
        retire(buffers.release());
        swap.Reset();
        if (window)
            DestroyWindow(window);
    }
    bool open(UINT w, UINT h) {
        width = w;
        height = h;
        auto monitor = MonitorFromWindow(GetActiveWindow(), MONITOR_DEFAULTTOPRIMARY);
        CHECK(CreateDXGIFactory2(0, IID_PPV_ARGS(&factory)));
#ifndef PROBE
        if (!hdrEnabled(factory.Get(), monitor))
            return false;
#endif
        MONITORINFO info = {sizeof info};
        VALID(GetMonitorInfoW(monitor, &info));
        RECT r = info.rcMonitor;
        int mw = r.right - r.left, mh = r.bottom - r.top;
        auto instance = GetModuleHandleW(nullptr);
        WNDCLASSW wc = {};
        wc.style = CS_DBLCLKS;
        wc.lpfnWndProc = proc;
        wc.hInstance = instance;
        wc.hCursor = LoadCursorW(nullptr, MAKEINTRESOURCEW(32512));
        wc.hbrBackground = (HBRUSH)GetStockObject(BLACK_BRUSH);
        wc.lpszClassName = L"BitWaveHDR17";
        VALID(RegisterClassW(&wc) || GetLastError() == ERROR_CLASS_ALREADY_EXISTS);
        window = CreateWindowExW(0, wc.lpszClassName, L"BitWave \u00b7 HDR", WS_POPUP | WS_CLIPCHILDREN,
                                 r.left, r.top, mw, mh, nullptr, nullptr, instance, nullptr);
        VALID(window);
        double scale = std::min(double(mw) / w, double(mh) / h);
        int vw = int(w * scale + .5), vh = int(h * scale + .5);
        // A disabled child forwards clicks to the parent for double-click exit.
        child = CreateWindowExW(0, L"STATIC", L"", WS_CHILD | WS_VISIBLE | WS_DISABLED, (mw - vw) / 2,
                                (mh - vh) / 2, vw, vh, window, nullptr, instance, nullptr);
        VALID(child);
        DXGI_SWAP_CHAIN_DESC1 d = {};
        d.Width = w;
        d.Height = h;
        d.Format = DXGI_FORMAT_R16G16B16A16_FLOAT;
        d.SampleDesc.Count = 1;
        d.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
        d.BufferCount = 3;
        d.Scaling = DXGI_SCALING_STRETCH;
        d.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
        d.AlphaMode = DXGI_ALPHA_MODE_IGNORE;
        ComPtr<IDXGISwapChain1> chain;
        CHECK(factory->CreateSwapChainForHwnd(displayQueue, child, &d, nullptr, nullptr, &chain));
        CHECK(chain.As(&swap));
        UINT support = 0;
        constexpr auto linear = DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709;
        CHECK(swap->CheckColorSpaceSupport(linear, &support));
        VALID(support & DXGI_SWAP_CHAIN_COLOR_SPACE_SUPPORT_FLAG_PRESENT);
        CHECK(swap->SetColorSpace1(linear));
        buffers->copy.create(D3D12_COMMAND_LIST_TYPE_DIRECT, displayQueue, Present);
#ifndef PROBE
        ShowWindow(window, SW_SHOW);
        SetForegroundWindow(window);
#endif
        return true;
    }
    UINT64 lastPresented = 0;
    int present(ID3D12Resource *image, UINT64 serial) {
        if (media71::lost.load())
            return -2;
#ifndef PROBE
        if (!IsWindowVisible(window))
            return 0;
#endif
        auto d = image->GetDesc();
        if (!factory->IsCurrent())
            return -2;
        if (d.Width != width || d.Height != height)
            return -1;
        VALID(d.Format == DXGI_FORMAT_R16G16B16A16_FLOAT);
        // Keep checking window and display state on every UI repaint.
        // Retry busy frames until a Present succeeds or a newer frame arrives.
        if (serial && serial == lastPresented)
            return 1;
        Tex target;
        CHECK(swap->GetBuffer(swap->GetCurrentBackBufferIndex(), IID_PPV_ARGS(&target)));
        constexpr auto common = D3D12_RESOURCE_STATE_COMMON;
        auto &copy = buffers->copy;
        if (!copy.available()) {
            ++pressure;
            return 2;
        }
        buffers->inputs[copy.tick % Depth] = image;
        buffers->targets[copy.tick % Depth] = target;
        copy.begin();
        copy.transition(image, common, D3D12_RESOURCE_STATE_COPY_SOURCE);
        copy.transition(target.Get(), common, D3D12_RESOURCE_STATE_COPY_DEST);
        copy.list->CopyResource(target.Get(), image);
        copy.transition(target.Get(), D3D12_RESOURCE_STATE_COPY_DEST, common);
        copy.transition(image, D3D12_RESOURCE_STATE_COPY_SOURCE, common);
        copy.submit();
        auto hr = swap->Present(1, DXGI_PRESENT_DO_NOT_WAIT);
        if (hr == DXGI_ERROR_WAS_STILL_DRAWING) {
            ++pressure;
            return 2;
        }
        CHECK(hr);
        if (hr == S_OK)
            lastPresented = serial;
        return 1;
    }
};
API HdrWindow *oz_hdr_open(UINT w, UINT h) {
    try {
        auto view = std::make_unique<HdrWindow>();
        if (view->open(w, h))
            return view.release();
    } catch (...) {
    }
    return nullptr;
}
API int oz_hdr_present63(HdrWindow *view, ID3D12Resource *image, UINT64 serial) {
    try {
        return view->present(image, serial);
    } catch (...) {
        return -2;
    }
}
API void oz_hdr_close(HdrWindow *view) { delete view; }
