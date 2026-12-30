#pragma once
#include <shobjidl.h>
#include <propkey.h>
#include <wrl/client.h>

// The installed shortcut targets the update engine, while the window belongs
// to its versioned child. Explorer must group both under the same identity.
inline constexpr wchar_t BitWaveDesktopId[] = L"BitWave.Desktop";

inline HRESULT shellString(IShellLinkW* link, REFPROPERTYKEY key, const wchar_t* text) {
    Microsoft::WRL::ComPtr<IPropertyStore> store;
    HRESULT hr = link->QueryInterface(IID_PPV_ARGS(&store));
    if (FAILED(hr)) return hr;
    PROPVARIANT value{};
    value.vt = VT_LPWSTR;
    value.pwszVal = const_cast<wchar_t*>(text); // borrowed for SetValue
    hr = store->SetValue(key, value);
    return SUCCEEDED(hr) ? store->Commit() : hr;
}
