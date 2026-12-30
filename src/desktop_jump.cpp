// Windows Jump List. Only fixed navigation commands go into Explorer's cache.
#define NOMINMAX
#include <windows.h>
#include <appmodel.h>
#include <shellapi.h>
#include <shlobj.h>
#include "shell_identity.h"

namespace {
using Microsoft::WRL::ComPtr;
struct Task {
    UINT code;
    const wchar_t* argument;
    const wchar_t* title;
    SHSTOCKICONID icon;
};
constexpr Task tasks[] = {
    {1, L"--jump-invite", L"Připojit se pozvánkou", SIID_NETWORKCONNECT},
    {2, L"--jump-create", L"Vytvořit místnost", SIID_FOLDER},
    {3, L"--jump-people", L"Přátelé a zprávy", SIID_USERS},
    {4, L"--jump-search", L"Vyhledat v BitWave", SIID_FIND},
    {5, L"--jump-audio", L"Nastavení zvuku", SIID_SETTINGS},
};

HRESULT addTask(IObjectCollection* items, const wchar_t* exe, const Task& task) {
    ComPtr<IShellLinkW> link;
    HRESULT hr = CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER,
                                  IID_PPV_ARGS(&link));
    if (SUCCEEDED(hr)) hr = link->SetPath(exe);
    if (SUCCEEDED(hr)) hr = link->SetArguments(task.argument);
    if (FAILED(hr)) return hr;
    SHSTOCKICONINFO icon{sizeof(icon)};
    if (FAILED(SHGetStockIconInfo(task.icon, SHGSI_ICONLOCATION, &icon)) ||
        !icon.szPath[0] || FAILED(link->SetIconLocation(icon.szPath, icon.iIcon)))
        link->SetIconLocation(exe, 0);
    hr = shellString(link.Get(), PKEY_Title, task.title);
    return SUCCEEDED(hr) ? items->AddObject(link.Get()) : hr;
}
}

extern "C" UINT bw_jump_action(const wchar_t* arg) {
    for (const auto& task : tasks)
        if (wcscmp(arg, task.argument) == 0) return task.code;
    return 0;
}

extern "C" int bw_jump_identity() {
    return SUCCEEDED(SetCurrentProcessExplicitAppUserModelID(BitWaveDesktopId));
}

// Called once on a worker thread. The test path builds the same collection
// without changing the Jump List of any installed or pinned application.
extern "C" int bw_publish_jumps(const wchar_t* exe, int supervised, int dryRun) {
    if (FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)))
        return 0;
    struct Apartment { ~Apartment() { CoUninitialize(); } } apartment;
    ComPtr<IObjectCollection> items;
    if (FAILED(CoCreateInstance(CLSID_EnumerableObjectCollection, nullptr, CLSCTX_INPROC_SERVER,
                                IID_PPV_ARGS(&items)))) return 0;
    for (const auto& task : tasks)
        if (FAILED(addTask(items.Get(), exe, task))) return 0;
    if (dryRun) {
        UINT size{};
        return SUCCEEDED(items->GetCount(&size)) ? int(size) : 0;
    }

    ComPtr<ICustomDestinationList> list;
    if (FAILED(CoCreateInstance(CLSID_DestinationList, nullptr, CLSCTX_INPROC_SERVER,
                                IID_PPV_ARGS(&list)))) return 0;
#if BITWAVE_MSIX
    wchar_t id[APPLICATION_USER_MODEL_ID_MAX_LENGTH + 1]{};
    UINT32 length = ARRAYSIZE(id);
    if (GetCurrentApplicationUserModelId(&length, id) != ERROR_SUCCESS ||
        FAILED(list->SetAppID(id))) return 0;
#else
    if (supervised && FAILED(list->SetAppID(BitWaveDesktopId))) return 0;
#endif
    UINT slots{};
    ComPtr<IObjectArray> removed;
    if (FAILED(list->BeginList(&slots, IID_PPV_ARGS(&removed)))) return 0;
    // Tasks are not destinations. No recent files or previously removed
    // destinations are added back, even when the user has disabled history.
    if (FAILED(list->AddUserTasks(items.Get())) || FAILED(list->CommitList())) {
        list->AbortList();
        return 0;
    }
    return 1;
}
