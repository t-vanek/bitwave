// CNG bridge for the Windows Hello share of the vault wrapping key.
// Only the Microsoft Passport KSP is ever opened. No user PIN enters BitWave.
#define NOMINMAX
#include <windows.h>
#include <sddl.h>
#include <bcrypt.h>
#include <ncrypt.h>
#include <cstring>
#include <cwchar>

namespace {
// Only a stage number crosses FFI for diagnostics, never the key name or data.
thread_local int stage = 0;
constexpr DWORD secretSize = 32;
constexpr DWORD rsaBytes = 256;
// Provider-specific properties, not part of the generic NCRYPT_* constants
// in SDK 26100. Accept only the mandatory-per-use policy on either spelling.
constexpr wchar_t authPolicy[] = L"NgcCacheType";
constexpr wchar_t olderPolicy[] = L"NgcCacheTypeProperty";
constexpr DWORD authMandatory = 1;

struct Object {
    NCRYPT_HANDLE handle{};
    Object() = default;
    Object(const Object &) = delete;
    Object &operator=(const Object &) = delete;
    ~Object() {
        if (handle)
            NCryptFreeObject(handle);
    }
    SECURITY_STATUS erase() {
        auto status = NCryptDeleteKey(handle, NCRYPT_SILENT_FLAG);
        if (status == NTE_BAD_FLAGS) status = NCryptDeleteKey(handle, 0);
        if (!status)
            handle = 0; // NCryptDeleteKey consumes the handle on success.
        return status;
    }
};

struct Cleartext {
    BYTE data[rsaBytes]{};
    ~Cleartext() { SecureZeroMemory(data, sizeof data); }
};

bool validWindow(HWND owner) {
    DWORD pid = 0;
    return owner && GetWindowThreadProcessId(owner, &pid) && pid == GetCurrentProcessId()
        && IsWindowVisible(owner) && !IsIconic(owner);
}

template<typename T>
SECURITY_STATUS property(NCRYPT_KEY_HANDLE key, LPCWSTR name, T &value) {
    return NCryptSetProperty(key, name, reinterpret_cast<PBYTE>(&value), sizeof value, 0);
}

SECURITY_STATUS context(NCRYPT_KEY_HANDLE key, HWND owner) {
    if (!validWindow(owner))
        return NTE_INVALID_HANDLE;
    auto status = property(key, NCRYPT_WINDOW_HANDLE_PROPERTY, owner);
    wchar_t text[] = L"BitWave – odemknout identitu a historii";
    return status ? status : property(key, NCRYPT_USE_CONTEXT_PROPERTY, text);
}

SECURITY_STATUS requirePolicy(NCRYPT_KEY_HANDLE key) {
    DWORD actual = 0, bytes = 0;
    auto status = NCryptGetProperty(key, authPolicy, reinterpret_cast<PBYTE>(&actual),
                                    sizeof actual, &bytes, 0);
    if (status)
        status = NCryptGetProperty(key, olderPolicy, reinterpret_cast<PBYTE>(&actual),
                                   sizeof actual, &bytes, 0);
    if (status)
        return status;
    return bytes == sizeof actual && actual == authMandatory ? ERROR_SUCCESS : NTE_BAD_KEY_STATE;
}

struct Passport {
    Object provider;
    wchar_t name[256]{};

    SECURITY_STATUS connect(const BYTE *id) {
        // Passport container format: user SID // domain / subdomain / key.
        // The application supplies only a fixed-size random identifier.
        SE_TOKEN_USER user{};
        DWORD bytes = 0;
        if (!GetTokenInformation(GetCurrentProcessToken(), TokenUser, &user, sizeof user, &bytes))
            return HRESULT_FROM_WIN32(GetLastError());
        LPWSTR sid = nullptr;
        if (!ConvertSidToStringSidW(user.User.Sid, &sid))
            return HRESULT_FROM_WIN32(GetLastError());
        wchar_t suffix[33]{};
        constexpr wchar_t hex[] = L"0123456789abcdef";
        for (int i = 0; i < 16; ++i) {
            suffix[i * 2] = hex[id[i] >> 4];
            suffix[i * 2 + 1] = hex[id[i] & 15];
        }
        const int chars = _snwprintf_s(name, _countof(name), _TRUNCATE,
                                       L"%ls//BitWave//Vault-%ls", sid, suffix);
        LocalFree(sid);
        if (chars <= 0)
            return NTE_INVALID_PARAMETER;
        return NCryptOpenStorageProvider(&provider.handle, MS_NGC_KEY_STORAGE_PROVIDER, 0);
    }

    SECURITY_STATUS decrypt(HWND owner, const BYTE *sealed, Cleartext &plain) const {
        if (!validWindow(owner))
            return NTE_INVALID_HANDLE;
        stage=5;
        Object key;
        auto status = NCryptOpenKey(provider.handle, &key.handle, name, 0, 0);
        if (!status)
            status = requirePolicy(key.handle);
        if (!status)
            status = context(key.handle, owner);
        if(status) return status;
        stage=6;
        DWORD gesture = NCRYPT_PIN_CACHE_REQUIRE_GESTURE_FLAG;
        status = property(key.handle, NCRYPT_PIN_CACHE_IS_GESTURE_REQUIRED_PROPERTY, gesture);
        if (status)
            return status;
        DWORD written = 0;
        // Use the full modulus-sized output buffer to avoid a second UI operation.
        stage=7;
        status = NCryptDecrypt(key.handle, const_cast<PBYTE>(sealed), rsaBytes, nullptr,
                               plain.data, sizeof plain.data, &written, NCRYPT_PAD_PKCS1_FLAG);
        if (status)
            return status;
        if (!validWindow(owner))
            return NTE_USER_CANCELLED;
        return written == secretSize ? ERROR_SUCCESS : NTE_BAD_DATA;
    }
};
} // namespace

extern "C" int bw_hello_stage() { return stage; }
extern "C" LONG bw_hello_create(HWND owner, const BYTE *id, const BYTE *secret, BYTE *sealed) {
    stage=1;
    if (!validWindow(owner))
        return NTE_INVALID_HANDLE;
    Passport passport;
    auto status = passport.connect(id);
    if (status)
        return status;
    Object key;
    // Per-user namespace, never overwrite a key on a matching name.
    status = NCryptCreatePersistedKey(passport.provider.handle, &key.handle,
                                       BCRYPT_RSA_ALGORITHM, passport.name, 0, 0);
    if (status)
        return status;
    stage=2;
    DWORD bits = rsaBytes * 8, usage = NCRYPT_ALLOW_DECRYPT_FLAG, policy = authMandatory;
    status = property(key.handle, NCRYPT_LENGTH_PROPERTY, bits);
    if (!status)
        status = property(key.handle, NCRYPT_KEY_USAGE_PROPERTY, usage);
    if (!status) {
        status = property(key.handle, authPolicy, policy);
        if (status)
            status = property(key.handle, olderPolicy, policy);
    }
    if (!status)
        status = context(key.handle, owner);
    if (!status) {
        stage=3;
        status = NCryptFinalizeKey(key.handle, 0);
    }
    if (status)
        return status;

    // The Passport provider accepts RSA PKCS#1 for its local random share.
    // The independent TPM share uses OAEP-SHA256. Neither is a data key.
    DWORD written = 0;
    stage=4;
    status = NCryptEncrypt(key.handle, const_cast<PBYTE>(secret), secretSize, nullptr,
                           sealed, rsaBytes, &written, NCRYPT_PAD_PKCS1_FLAG);
    if (!status && written != rsaBytes)
        status = NTE_BAD_DATA;
    // Verify the persisted policy and a complete fresh-handle Hello unlock
    // before allowing the caller to commit a binding or migrate any files.
    Cleartext check;
    if (!status)
        status = passport.decrypt(owner, sealed, check);
    if (!status && std::memcmp(check.data, secret, secretSize) != 0)
        status = NTE_BAD_DATA;
    if (status) {
        SecureZeroMemory(sealed, rsaBytes);
        if (auto cleanup = key.erase()) return cleanup; // Only the newly generated handle is eligible for cleanup.
    }
    return status;
}

extern "C" LONG bw_hello_unwrap(HWND owner, const BYTE *id, const BYTE *sealed, BYTE *secret) {
    stage=1;
    SecureZeroMemory(secret, secretSize);
    Passport passport;
    auto status = passport.connect(id);
    Cleartext plain;
    if (!status)
        status = passport.decrypt(owner, sealed, plain);
    if (!status)
        std::memcpy(secret, plain.data, secretSize);
    return status;
}

extern "C" LONG bw_hello_remove(const BYTE *id) {
    stage=8;
    Passport passport;
    auto status = passport.connect(id);
    if (status)
        return status;
    Object key;
    status = NCryptOpenKey(passport.provider.handle, &key.handle, passport.name, 0, NCRYPT_SILENT_FLAG);
    if (status == NTE_BAD_KEYSET || status == NTE_NOT_FOUND || status == NTE_NO_KEY)
        return ERROR_SUCCESS;
    return status ? status : key.erase();
}
