// Only the background worker polls receivers. Match endpoints by device identity,
// never by a shared display name or by the first battery found on the PC.
#define NOMINMAX
#include <windows.h>
#include <cfgmgr32.h>
#include <initguid.h>
#include <devpkey.h>
extern "C" {
#include <hidsdi.h>
}
#include <string>
#include <vector>
#include "receivers.h"

namespace {
enum Link : BYTE { Unknown, Cable, Usb, Bluetooth, Radio = 5, UsbCable };
struct Info {
    BYTE link = Unknown, battery = 255, charging = 0, offline = 0;
    USHORT vendor = 0;
    BYTE headset = 0, estimated = 0;
};
static_assert(sizeof(Info) == 8);
struct Handle {
    HANDLE h;
    ~Handle() {
        if (h && h != INVALID_HANDLE_VALUE)
            CloseHandle(h);
    }
};

bool container(DEVINST node, GUID &id) {
    DEVPROPTYPE type{};
    ULONG size = sizeof(id);
    constexpr GUID computer{0, 0, 0, {0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff}};
    return CM_Get_DevNode_PropertyW(node, &DEVPKEY_Device_ContainerId, &type, reinterpret_cast<BYTE *>(&id),
                                    &size, 0) == CR_SUCCESS &&
           type == DEVPROP_TYPE_GUID && id != GUID_NULL && id != computer;
}

BYTE battery(DEVINST node) {
    // Bluetooth battery level and System.Devices.BatteryLife.
    constexpr DEVPROPKEY keys[] = {
        {{0x104ea319, 0x6ee2, 0x4701, {0xbd, 0x47, 0x8d, 0xdb, 0xf4, 0x25, 0xbb, 0xe5}}, 2},
        {{0x49cd1f76, 0x5626, 0x4b17, {0xa4, 0xe8, 0x18, 0xb4, 0xaa, 0x1a, 0x22, 0x13}}, 10}};
    for (const auto &key : keys) {
        DEVPROPTYPE type{};
        DWORD value = 0;
        ULONG size = sizeof(value);
        if (CM_Get_DevNode_PropertyW(node, &key, &type, reinterpret_cast<BYTE *>(&value), &size, 0) ==
                CR_SUCCESS &&
            (type == DEVPROP_TYPE_BYTE || type == DEVPROP_TYPE_UINT32) && value <= 100)
            return static_cast<BYTE>(value);
    }
    return 255;
}

// Bound slow or disconnected receiver I/O. Drain cancelled operations before
// allowing OVERLAPPED and its buffer to leave scope.
DWORD transfer(HANDLE device, bool send, std::vector<BYTE> &report, DWORD timeout = 300) {
    Handle event{CreateEventW(nullptr, TRUE, FALSE, nullptr)};
    if (!event.h)
        return 0;
    OVERLAPPED op{};
    op.hEvent = event.h;
    DWORD done = 0, size = static_cast<DWORD>(report.size());
    BOOL ok = send ? WriteFile(device, report.data(), size, &done, &op)
                   : ReadFile(device, report.data(), size, &done, &op);
    if (ok)
        return done;
    if (GetLastError() != ERROR_IO_PENDING)
        return 0;
    if (WaitForSingleObject(event.h, timeout) != WAIT_OBJECT_0) {
        CancelIoEx(device, &op);
        GetOverlappedResult(device, &op, &done, TRUE);
        return 0;
    }
    return GetOverlappedResult(device, &op, &done, FALSE) ? done : 0;
}

struct Descriptor {
    PHIDP_PREPARSED_DATA data{};
    HIDP_CAPS caps{};
    ~Descriptor() {
        if (data)
            HidD_FreePreparsedData(data);
    }
    bool load(HANDLE h) {
        return HidD_GetPreparsedData(h, &data) && HidP_GetCaps(data, &caps) == HIDP_STATUS_SUCCESS;
    }
    bool has_report(HIDP_REPORT_TYPE type, BYTE id) const {
        USHORT values = type == HidP_Output ? caps.NumberOutputValueCaps : caps.NumberFeatureValueCaps;
        USHORT buttons = type == HidP_Output ? caps.NumberOutputButtonCaps : caps.NumberFeatureButtonCaps;
        std::vector<HIDP_VALUE_CAPS> v(values);
        std::vector<HIDP_BUTTON_CAPS> b(buttons);
        if (values && HidP_GetValueCaps(type, v.data(), &values, data) == HIDP_STATUS_SUCCESS)
            for (USHORT i = 0; i < values; ++i)
                if (v[i].ReportID == id)
                    return true;
        if (buttons && HidP_GetButtonCaps(type, b.data(), &buttons, data) == HIDP_STATUS_SUCCESS)
            for (USHORT i = 0; i < buttons; ++i)
                if (b[i].ReportID == id)
                    return true;
        return false;
    }
};

// Standard HID Generic Device Controls / Battery Strength. GET only, and
// only for a feature explicitly declared by this audio device's container.
BYTE standard_battery(HANDLE h, const Descriptor &d) {
    if (!d.caps.FeatureReportByteLength || !d.caps.NumberFeatureValueCaps)
        return 255;
    USHORT count = d.caps.NumberFeatureValueCaps;
    std::vector<HIDP_VALUE_CAPS> fields(count);
    if (HidP_GetSpecificValueCaps(HidP_Feature, 6, 0, 0x20, fields.data(), &count, d.data) !=
        HIDP_STATUS_SUCCESS)
        return 255;
    for (USHORT i = 0; i < count; ++i) {
        const auto &f = fields[i];
        if (f.LogicalMin < 0 || f.LogicalMax <= f.LogicalMin)
            continue;
        std::vector<BYTE> report(d.caps.FeatureReportByteLength);
        report[0] = f.ReportID;
        ULONG value{};
        if (!HidD_GetFeature(h, report.data(), d.caps.FeatureReportByteLength) || report[0] != f.ReportID ||
            HidP_GetUsageValue(HidP_Feature, 6, f.LinkCollection, 0x20, &value, d.data,
                               reinterpret_cast<PCHAR>(report.data()),
                               d.caps.FeatureReportByteLength) != HIDP_STATUS_SUCCESS)
            continue;
        if (value < ULONG(f.LogicalMin) || value > ULONG(f.LogicalMax))
            continue;
        const auto range = f.LogicalMax - f.LogicalMin;
        return static_cast<BYTE>(((value - f.LogicalMin) * 100ULL + range / 2) / range);
    }
    return 255;
}

struct Reports {
    HANDLE h;
    const Descriptor &d;
    receivers::Protocol protocol;
    int feature(BYTE id) {
        std::vector<BYTE> r(d.caps.FeatureReportByteLength);
        if (r.size() < 2 || !d.has_report(HidP_Feature, id))
            return -1;
        r[0] = id;
        if (!HidD_GetFeature(h, r.data(), d.caps.FeatureReportByteLength) || r[0] != id)
            return -1;
        return r[1];
    }
    template <class Accept> receivers::Bytes ask(receivers::Bytes request, Accept accept) {
        using receivers::Protocol;
        bool feature = protocol == Protocol::Quantum ||
                       (protocol == Protocol::Cloud3 && !d.has_report(HidP_Output, request[0]));
        auto size = feature ? d.caps.FeatureReportByteLength : d.caps.OutputReportByteLength;
        if (request.size() > size || !d.has_report(feature ? HidP_Feature : HidP_Output, request[0]))
            return {};
        request.resize(size);
        if (feature) {
            if (!HidD_SetFeature(h, request.data(), size))
                return {};
        } else if (transfer(h, true, request) != size)
            return {};
        const auto deadline = GetTickCount64() + 900;
        for (int attempt = 0; attempt < 12; ++attempt) {
            receivers::Bytes r(d.caps.InputReportByteLength);
            auto now = GetTickCount64();
            if (now >= deadline)
                break;
            DWORD count = transfer(h, false, r, static_cast<DWORD>(deadline - now));
            if (!count)
                break;
            r.resize(count);
            if (!r.front())
                r.erase(r.begin());
            if (accept(r))
                return r;
        }
        return {};
    }
};

// A shared VID/PID alone is insufficient if two identical devices are present.
void hid_battery(const GUID &group, USHORT vendor, USHORT product, receivers::Profile profile, Info &info) {
    GUID hid{};
    HidD_GetHidGuid(&hid);
    ULONG size = 0;
    if (CM_Get_Device_Interface_List_SizeW(&size, &hid, nullptr, 0) != CR_SUCCESS || !size)
        return;
    std::vector<wchar_t> paths(size);
    if (CM_Get_Device_Interface_ListW(&hid, nullptr, paths.data(), size, 0) != CR_SUCCESS)
        return;
    for (auto path = paths.data(); *path; path += wcslen(path) + 1) {
        wchar_t instance[MAX_DEVICE_ID_LEN]{};
        DEVPROPTYPE type{};
        ULONG bytes = sizeof(instance);
        DEVINST node{};
        GUID id{};
        if (CM_Get_Device_Interface_PropertyW(path, &DEVPKEY_Device_InstanceId, &type,
                                              reinterpret_cast<BYTE *>(instance), &bytes, 0) != CR_SUCCESS ||
            CM_Locate_DevNodeW(&node, instance, 0) != CR_SUCCESS || !container(node, id) || id != group)
            continue;
        Handle file{CreateFileW(path, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING,
                                FILE_FLAG_OVERLAPPED, nullptr)};
        if (file.h == INVALID_HANDLE_VALUE)
            continue;
        HIDD_ATTRIBUTES attr{};
        attr.Size = sizeof(attr);
        Descriptor descriptor;
        if (!HidD_GetAttributes(file.h, &attr) || !descriptor.load(file.h))
            continue;
        const auto &caps = descriptor.caps;
        if (info.battery > 100)
            info.battery = standard_battery(file.h, descriptor);
        if (profile.protocol == receivers::Protocol::None) {
            if (info.battery <= 100)
                return;
            continue;
        }
        if (attr.VendorID != vendor || attr.ProductID != product)
            continue;
        CharUpperBuffW(instance, static_cast<DWORD>(wcslen(instance)));
        int mi = -1;
        if (auto part = wcsstr(instance, L"&MI_")) {
            unsigned number{};
            if (swscanf_s(part, L"&MI_%2x", &number) == 1)
                mi = static_cast<int>(number);
        }
        if (!profile.matches(mi, caps.UsagePage, caps.Usage, caps.InputReportByteLength,
                             caps.OutputReportByteLength, caps.FeatureReportByteLength))
            continue;
        Handle io{CreateFileW(path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr,
                              OPEN_EXISTING, FILE_FLAG_OVERLAPPED, nullptr)};
        if (io.h == INVALID_HANDLE_VALUE)
            continue;
        Reports reports{io.h, descriptor, profile.protocol};
        auto reading = receivers::read(profile, reports);
        if (reading.offline) {
            info.offline = 1;
            info.battery = 255;
            return;
        }
        if (!reading.valid())
            continue;
        info.battery = static_cast<BYTE>(reading.level);
        info.charging = reading.charging;
        info.estimated = reading.estimated;
        return;
    }
}

BYTE sibling_battery(const GUID &group) {
    // Windows often publishes charge on a sibling service of the same device.
    for (auto bus : {L"BTHENUM", L"BTHLEDEVICE", L"BTHHFENUM", L"BTHLE", L"HID", L"USB"}) {
        constexpr ULONG flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
        ULONG size = 0;
        if (CM_Get_Device_ID_List_SizeW(&size, bus, flags) != CR_SUCCESS || !size)
            continue;
        std::vector<wchar_t> ids(size);
        if (CM_Get_Device_ID_ListW(bus, ids.data(), size, flags) != CR_SUCCESS)
            continue;
        for (auto p = ids.data(); *p; p += wcslen(p) + 1) {
            GUID id{};
            DEVINST node{};
            if (CM_Locate_DevNodeW(&node, p, 0) == CR_SUCCESS && container(node, id) && id == group) {
                BYTE level = battery(node);
                if (level <= 100)
                    return level;
            }
        }
    }
    return 255;
}

struct Adapter {
    DEVINST node{};
    std::wstring name;
    GUID group{};
    bool grouped = false;
    USHORT vendor = 0, product = 0;
    BYTE level = 255;
};
Adapter adapter(const wchar_t *endpoint) {
    if (!endpoint || !*endpoint)
        return {};
    std::wstring path = L"SWD\\MMDEVAPI\\";
    path += endpoint;
    DEVINST node{}, parent{};
    wchar_t model[MAX_DEVICE_ID_LEN]{};
    if (CM_Locate_DevNodeW(&node, path.data(), 0) != CR_SUCCESS)
        return {};
    Adapter a;
    a.level = battery(node);
    // A software endpoint may have an intermediate audio service as parent.
    // Stop at the first audio transport, never at the Bluetooth host's USB bus.
    for (int depth = 0; depth < 5; ++depth) {
        if (CM_Get_Parent(&parent, node, 0) != CR_SUCCESS ||
            CM_Get_Device_IDW(parent, model, MAX_DEVICE_ID_LEN, 0) != CR_SUCCESS)
            break;
        CharUpperBuffW(model, static_cast<DWORD>(wcslen(model)));
        a.node = node = parent;
        a.name = model;
        if (a.level > 100)
            a.level = battery(node);
        if (a.name.starts_with(L"USB\\") || a.name.starts_with(L"BTH") || a.name.starts_with(L"HDAUDIO\\") ||
            a.name.starts_with(L"INTELAUDIO\\") || a.name.starts_with(L"ROOT\\") ||
            a.name.starts_with(L"PCI\\"))
            break;
    }
    if (a.node)
        a.grouped = container(a.node, a.group);
    unsigned vid = 0, pid = 0;
    if (swscanf_s(a.name.c_str(), L"USB\\VID_%4x&PID_%4x", &vid, &pid) == 2) {
        a.vendor = static_cast<USHORT>(vid);
        a.product = static_cast<USHORT>(pid);
    }
    return a;
}

Info inspect(const Adapter &a, bool poll = true) {
    Info info;
    const auto &id = a.name;
    info.battery = a.level;
    auto profile = receivers::lookup(a.vendor, a.product);
    if (profile.protocol != receivers::Protocol::None) {
        info.vendor = a.vendor;
        info.headset = 1;
        info.link = profile.cable ? UsbCable : Radio;
    } else if (id.starts_with(L"BTH")) {
        info.link = Bluetooth;
    } else if (id.starts_with(L"USB\\")) {
        info.link = Usb;
    } else if (id.starts_with(L"HDAUDIO\\") || id.starts_with(L"INTELAUDIO\\")) {
        info.link = Cable;
    }
    if (poll && a.grouped && (info.link == Usb || info.link == Bluetooth || info.headset)) {
        if (info.battery > 100 && !info.headset)
            info.battery = sibling_battery(a.group);
        if (info.headset || info.battery > 100)
            hid_battery(a.group, a.vendor, a.product, profile, info);
        if (info.headset && !info.offline && info.battery > 100)
            info.battery = sibling_battery(a.group);
    }
    return info;
}
} // namespace

// For the settings list, only look up Windows metadata. Do not open HID devices.
extern "C" bool bw_audio_container(const wchar_t *endpoint, BYTE *group) noexcept {
    try {
        const auto a = adapter(endpoint);
        // Never pair multiple analog jacks by their common sound card alone.
        if (!a.grouped || (!a.vendor && !a.name.starts_with(L"BTH")))
            return false;
        static_assert(sizeof(GUID) == 16);
        memcpy(group, &a.group, sizeof(a.group));
        return true;
    } catch (...) {
        return false;
    }
}

extern "C" void bw_audio_metadata(const wchar_t *endpoint, Info *info) noexcept {
    try {
        *info = inspect(adapter(endpoint), false);
    } catch (...) {
        *info = Info{};
    }
}

extern "C" void bw_audio_links(const wchar_t *input, const wchar_t *output, Info *pair) noexcept {
    try {
        auto mic = adapter(input), speaker = adapter(output);
        pair[0] = inspect(mic);
        bool same =
            mic.node && (mic.node == speaker.node ||
                         (mic.grouped && speaker.grouped && mic.group == speaker.group && mic.vendor &&
                          mic.vendor == speaker.vendor && mic.product == speaker.product));
        pair[1] = same ? pair[0] : inspect(speaker);
    } catch (...) {
        pair[0] = pair[1] = Info{};
    }
}
