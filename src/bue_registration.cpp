// Per-user registration. No shell command execution or machine-wide writes.
#define NOMINMAX
#include <windows.h>
#include <shlobj.h>
#include <string>
#include "shell_identity.h"

// Only the current account's Windows profile may be considered for erasure.
extern "C" int bue_local_app_data(wchar_t* out, unsigned len) {
    if(len < MAX_PATH || FAILED(SHGetFolderPathW(nullptr, CSIDL_LOCAL_APPDATA, nullptr, SHGFP_TYPE_CURRENT, out)))return 0;
    return int(wcslen(out));
}
static void removeShortcut(const wchar_t* exe, int folder, const wchar_t* filename);
extern "C" int bue_registration(const wchar_t* exe,int remove,const wchar_t* version) {
    constexpr auto reg=L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\BitWave.BUE";
    constexpr auto run=L"Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    wchar_t programs[MAX_PATH]{};
    if (FAILED(SHGetFolderPathW(nullptr, CSIDL_PROGRAMS, nullptr, SHGFP_TYPE_CURRENT, programs))) return 0;
    const auto link=std::wstring(programs)+L"\\BitWave (BUE).lnk";
    const auto quoted=std::wstring(L"\"")+exe+L"\"";
    const auto uninstall=quoted+L" --uninstall";
    if (remove) {
        wchar_t value[32768]{};
        DWORD bytes=sizeof(value);
        auto status=RegGetValueW(HKEY_CURRENT_USER,reg,L"UninstallString",RRF_RT_REG_SZ,nullptr,value,&bytes);
        if (status!=ERROR_SUCCESS && status!=ERROR_FILE_NOT_FOUND) return 0;
        if (status==ERROR_SUCCESS) {
            if (_wcsicmp(value,uninstall.c_str())!=0) return 0;
            if (RegDeleteKeyW(HKEY_CURRENT_USER,reg)!=ERROR_SUCCESS) return 0;
            removeShortcut(exe,CSIDL_PROGRAMS,L"\\BitWave (BUE).lnk");
            removeShortcut(exe,CSIDL_DESKTOPDIRECTORY,L"\\BitWave.lnk");
        }
        bytes=sizeof(value);
        if (RegGetValueW(HKEY_CURRENT_USER,run,L"BitWave",RRF_RT_REG_SZ,nullptr,value,&bytes)==ERROR_SUCCESS &&
            _wcsicmp(value,(quoted+L" --tray").c_str())==0)
            RegDeleteKeyValueW(HKEY_CURRENT_USER,run,L"BitWave");
        return 1;
    }
    const auto write=[&](const wchar_t* name,const std::wstring& text){
        return RegSetKeyValueW(HKEY_CURRENT_USER,reg,name,REG_SZ,text.c_str(),DWORD((text.size()+1)*sizeof(wchar_t)))==ERROR_SUCCESS;
    };
    auto path=std::wstring(exe);
    if (!write(L"InstallLocation",path.substr(0,path.find_last_of(L'\\'))) || !write(L"DisplayVersion",version) || !write(L"UninstallString",uninstall)||!write(L"DisplayName",L"BitWave")||
        !write(L"DisplayIcon",exe)||!write(L"Publisher",L"BitWave")) return 0;

    if (FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED))) return 0;
    IShellLinkW* shell=nullptr;
    auto hr=CoCreateInstance(__uuidof(ShellLink),nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&shell));
    if (SUCCEEDED(hr)) {
        hr=shell->SetPath(exe);
        if(SUCCEEDED(hr))hr=shellString(shell,PKEY_AppUserModel_ID,BitWaveDesktopId);
        IPersistFile* file=nullptr;
        if(SUCCEEDED(hr)) hr=shell->QueryInterface(IID_PPV_ARGS(&file));
        if(SUCCEEDED(hr)){
            hr=file->Save(link.c_str(),TRUE);
            file->Release();
        }
        shell->Release();
    }
    CoUninitialize();
    return SUCCEEDED(hr);
}

#include <shobjidl.h>
#include <chrono>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Security.Credentials.UI.h>
#include <d3d12.h>
#include <dxgi1_4.h>
#include <wrl/client.h>
#pragma comment(lib,"dxgi.lib")
#pragma comment(lib,"d3d12.lib")
static constexpr auto settings=L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\BitWave.BUE";
extern "C" int bue_dest(wchar_t *out, unsigned len){
    DWORD size=len*sizeof(wchar_t);
    if(RegGetValueW(HKEY_CURRENT_USER,settings,L"InstallLocation",RRF_RT_REG_SZ,nullptr,out,&size)!=ERROR_SUCCESS) return 0;
    return int(wcsnlen_s(out,len));
}
extern "C" int bue_choose(wchar_t *out, unsigned len){
    if(FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)))return 0;
    IFileOpenDialog *dialog=nullptr;
    int n=0;
    if(SUCCEEDED(CoCreateInstance(CLSID_FileOpenDialog,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&dialog)))){
        IShellItem *folder=nullptr;
        if(SUCCEEDED(dialog->SetOptions(FOS_PICKFOLDERS|FOS_FORCEFILESYSTEM|FOS_PATHMUSTEXIST)) &&
           SUCCEEDED(dialog->Show(nullptr)) && SUCCEEDED(dialog->GetResult(&folder))){
            PWSTR path=nullptr;
            if(SUCCEEDED(folder->GetDisplayName(SIGDN_FILESYSPATH,&path))){
                if(wcscpy_s(out,len,path)==0)n=int(wcslen(out));
                CoTaskMemFree(path);
            }
            folder->Release();
        }
        dialog->Release();
    }
    CoUninitialize();
    return n;
}
extern "C" int bue_preferences() {
    BOOL animate = FALSE;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &animate, 0);
    const auto lang = PRIMARYLANGID(GetUserDefaultUILanguage());
    return (lang == LANG_CZECH || lang == LANG_SLOVAK ? 0 : 1) | (animate ? 2 : 0);
}
extern "C" int bue_device(wchar_t *model, unsigned capacity){
    using namespace winrt::Windows::Security::Credentials::UI;
    // The setup probe and the unbound media module use the default D3D12 adapter.
    using Microsoft::WRL::ComPtr;
    ComPtr<ID3D12Device> device;
    int mask = SUCCEEDED(D3D12CreateDevice(nullptr, D3D_FEATURE_LEVEL_11_0, IID_PPV_ARGS(&device))) ? 1 : 0;
    if (device && model && capacity >= 128) {
        ComPtr<IDXGIFactory4> factory;
        ComPtr<IDXGIAdapter1> adapter;
        DXGI_ADAPTER_DESC1 desc{};
        if (SUCCEEDED(CreateDXGIFactory1(IID_PPV_ARGS(&factory))) &&
            SUCCEEDED(factory->EnumAdapterByLuid(device->GetAdapterLuid(), IID_PPV_ARGS(&adapter))) &&
            SUCCEEDED(adapter->GetDesc1(&desc))) {
            wcsncpy_s(model, capacity, desc.Description, 127);
        }
    }
    try{
        winrt::init_apartment();
        struct End{~End(){winrt::uninit_apartment();}} end;
        auto check=UserConsentVerifier::CheckAvailabilityAsync();
        if(check.wait_for(std::chrono::seconds(5))==winrt::Windows::Foundation::AsyncStatus::Completed &&
           check.GetResults()==UserConsentVerifierAvailability::Available)mask|=2;
    } catch(...) {}
    return mask;
}
static void removeShortcut(const wchar_t* exe, int folder, const wchar_t* filename){
    wchar_t desktop[MAX_PATH]{};
    if(FAILED(SHGetFolderPathW(nullptr,folder,nullptr,SHGFP_TYPE_CURRENT,desktop)))return;
    if(FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)))return;
    std::wstring name=std::wstring(desktop)+filename;
    IShellLinkW *link=nullptr;
    if(SUCCEEDED(CoCreateInstance(CLSID_ShellLink,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&link)))){
        IPersistFile *file=nullptr;
        if(SUCCEEDED(link->QueryInterface(IID_PPV_ARGS(&file)))){
            wchar_t path[MAX_PATH]{};
            if(SUCCEEDED(file->Load(name.c_str(),STGM_READ)) && SUCCEEDED(link->GetPath(path,MAX_PATH,nullptr,0)) && !_wcsicmp(path,exe))
                DeleteFileW(name.c_str());
            file->Release();
        }
        link->Release();
    }
    CoUninitialize();
}
extern "C" int bue_options(const wchar_t* exe,int desktop,int startup){
    if(startup){
        std::wstring value=L"\""+std::wstring(exe)+L"\" --tray";
        if(RegSetKeyValueW(HKEY_CURRENT_USER,L"Software\\Microsoft\\Windows\\CurrentVersion\\Run",L"BitWave",REG_SZ,value.c_str(),DWORD((value.size()+1)*2))!=ERROR_SUCCESS)return 0;
    }
    if(!desktop)return 1;
    wchar_t dir[MAX_PATH]{};
    if(FAILED(SHGetFolderPathW(nullptr,CSIDL_DESKTOPDIRECTORY,nullptr,SHGFP_TYPE_CURRENT,dir)))return 0;
    auto name=std::wstring(dir)+L"\\BitWave.lnk";
    if(FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)))return 0;
    IShellLinkW *link=nullptr;
    auto hr=CoCreateInstance(CLSID_ShellLink,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&link));
    if(SUCCEEDED(hr)){
        hr=link->SetPath(exe);
        if(SUCCEEDED(hr))hr=shellString(link,PKEY_AppUserModel_ID,BitWaveDesktopId);
        IPersistFile* file=nullptr;
        if(SUCCEEDED(hr))hr=link->QueryInterface(IID_PPV_ARGS(&file));
        if(SUCCEEDED(hr)){hr=file->Save(name.c_str(),TRUE);file->Release();}
        link->Release();
    }
    CoUninitialize();
    return SUCCEEDED(hr);
}

// Only address the client in the selected version directory, including its hidden tray window.
struct SetupTarget { const wchar_t* expected; HWND window; };
static BOOL CALLBACK findSetupClient(HWND hwnd, LPARAM param) {
    if (!GetPropW(hwnd, L"WaveRoom.LogonTray.47cd4420")) return TRUE;
    auto& target = *reinterpret_cast<SetupTarget*>(param);
    DWORD pid = 0;
    GetWindowThreadProcessId(hwnd, &pid);
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (!process) return TRUE;
    wchar_t file[512]{};
    DWORD size = 512;
    const bool match = QueryFullProcessImageNameW(process, 0, file, &size) &&
        CompareStringOrdinal(target.expected, -1, file, -1, TRUE) == CSTR_EQUAL;
    CloseHandle(process);
    if (!match) return TRUE;
    target.window = hwnd;
    return FALSE;
}
extern "C" int bue_client(const wchar_t* expected, int request) {
    SetupTarget target{expected, nullptr};
    EnumWindows(findSetupClient, reinterpret_cast<LPARAM>(&target));
    if (!target.window) return 0;
    const bool supported = GetPropW(target.window, L"BitWave.Setup.RequestExit") != nullptr;
    if (request) {
        DWORD pid = 0;
        GetWindowThreadProcessId(target.window, &pid);
        AllowSetForegroundWindow(pid);
        if (!PostMessageW(target.window, supported ? WM_APP + 0x31a : WM_APP + 0x319, 0, 0)) return 0;
    }
    return supported ? 2 : 1;
}
