// BitWave's local wrapping key is a per-user, persisted CNG key. Only the
// Microsoft Platform Crypto Provider is allowed, including on reopen.
#define NOMINMAX
#include <windows.h>
#include <bcrypt.h>
#include <ncrypt.h>
#include <tbs.h>
#include <cstring>

namespace {
constexpr DWORD KeyBytes = 32;
constexpr DWORD RsaBits = 2048;
constexpr DWORD WrappedBytes = RsaBits / 8;
constexpr DWORD OaepFlags = NCRYPT_PAD_OAEP_FLAG | NCRYPT_SILENT_FLAG;

struct Container {
    static constexpr wchar_t prefix[] = L"BitWave.Vault.TPM.v1.";
    wchar_t name[_countof(prefix) + 32]{};
    explicit Container(const BYTE *id) {
        constexpr wchar_t digits[] = L"0123456789abcdef";
        memcpy(name, prefix, sizeof(prefix));
        auto p = name + _countof(prefix) - 1;
        for (unsigned i = 0; i < 16; ++i) {
            *p++ = digits[id[i] >> 4];
            *p++ = digits[id[i] & 15];
        }
    }
};

struct Handle {
    NCRYPT_HANDLE value{};
    Handle() = default;
    Handle(const Handle &) = delete;
    Handle &operator=(const Handle &) = delete;
    ~Handle() {
        if (value)
            NCryptFreeObject(value);
    }
    SECURITY_STATUS erase() {
        // PCP rejects NCRYPT_SILENT_FLAG for deletion. This handle is
        // either our own just-finalized key or a validated silent open.
        const auto status = NCryptDeleteKey(value, 0);
        if (!status)
            value = 0; // Successful deletion also frees the handle.
        return status;
    }
};

template <typename T>
SECURITY_STATUS property(NCRYPT_HANDLE object, LPCWSTR name, T &value) {
    DWORD size = 0;
    const auto status = NCryptGetProperty(object, name, reinterpret_cast<PBYTE>(&value),
                                          sizeof(value), &size, NCRYPT_SILENT_FLAG);
    if (status)
        return status;
    return size == sizeof(value) ? ERROR_SUCCESS : NTE_BAD_DATA;
}

SECURITY_STATUS provider(Handle &pcp) {
    TPM_DEVICE_INFO device{};
    device.structVersion = TPM_VERSION_20;
    if (auto result = Tbsi_GetDeviceInfo(sizeof(device), &device))
        return static_cast<SECURITY_STATUS>(result);
    if (device.tpmVersion != TPM_VERSION_20 || device.tpmInterfaceType == TPM_IFTYPE_EMULATOR)
        return NTE_NOT_SUPPORTED;
    if (auto status = NCryptOpenStorageProvider(&pcp.value, MS_PLATFORM_CRYPTO_PROVIDER, 0))
        return status;
    DWORD implementation = 0;
    if (auto status = property(pcp.value, NCRYPT_IMPL_TYPE_PROPERTY, implementation))
        return status;
    if (!(implementation & NCRYPT_IMPL_HARDWARE_FLAG) || (implementation & NCRYPT_IMPL_SOFTWARE_FLAG))
        return NTE_NOT_SUPPORTED;
    // PCP requires zero flags for this read-only algorithm capability query.
    // Keep silent operation on the actual private-key calls.
    return NCryptIsAlgSupported(pcp.value, NCRYPT_RSA_ALGORITHM, 0);
}

SECURITY_STATUS checkKey(NCRYPT_KEY_HANDLE key) {
    // PCP creates a non-exportable private key by default. Never request
    // export or migration privileges. Require CNG to confirm the persisted policy.
    DWORD policy{}, type{}, bits{}, usage{};
    wchar_t algorithm[_countof(NCRYPT_RSA_ALGORITHM)]{};
    if (auto status = property(key, NCRYPT_EXPORT_POLICY_PROPERTY, policy))
        return status;
    if (auto status = property(key, NCRYPT_KEY_TYPE_PROPERTY, type))
        return status;
    if (auto status = property(key, NCRYPT_LENGTH_PROPERTY, bits))
        return status;
    if (auto status = property(key, NCRYPT_KEY_USAGE_PROPERTY, usage))
        return status;
    if (auto status = property(key, NCRYPT_ALGORITHM_PROPERTY, algorithm))
        return status;
    if (policy || type || bits != RsaBits || !(usage & NCRYPT_ALLOW_DECRYPT_FLAG) ||
        memcmp(algorithm, NCRYPT_RSA_ALGORITHM, sizeof(algorithm)) != 0)
        return NTE_BAD_KEY_STATE;
    return ERROR_SUCCESS;
}

SECURITY_STATUS openKey(NCRYPT_PROV_HANDLE pcp, const Container &container, Handle &key) {
    if (auto status = NCryptOpenKey(pcp, &key.value, container.name, 0, NCRYPT_SILENT_FLAG))
        return status;
    return checkKey(key.value);
}

struct Plaintext {
    BYTE bytes[WrappedBytes]{};
    ~Plaintext() { SecureZeroMemory(bytes, sizeof(bytes)); }
};

SECURITY_STATUS decrypt(NCRYPT_PROV_HANDLE pcp, const Container &container,
                        const BYTE *sealed, Plaintext &plain) {
    Handle key;
    if (auto status = openKey(pcp, container, key))
        return status;
    BCRYPT_OAEP_PADDING_INFO padding{BCRYPT_SHA256_ALGORITHM, nullptr, 0};
    DWORD size = 0;
    if (auto status = NCryptDecrypt(key.value, const_cast<PBYTE>(sealed), WrappedBytes, &padding,
                                    plain.bytes, sizeof(plain.bytes), &size, OaepFlags))
        return status;
    return size == KeyBytes ? ERROR_SUCCESS : NTE_BAD_DATA;
}

SECURITY_STATUS wrap(NCRYPT_PROV_HANDLE pcp, const Container &container, NCRYPT_KEY_HANDLE key,
                     const BYTE *secret, BYTE *sealed) {
    if (auto status = checkKey(key))
        return status;
    BCRYPT_OAEP_PADDING_INFO padding{BCRYPT_SHA256_ALGORITHM, nullptr, 0};
    DWORD size = 0;
    if (auto status = NCryptEncrypt(key, const_cast<PBYTE>(secret), KeyBytes, &padding,
                                    sealed, WrappedBytes, &size, OaepFlags))
        return status;
    if (size != WrappedBytes)
        return NTE_BAD_DATA;
    // Reopen by name, not just through the original creation handle.
    Plaintext check;
    if (auto status = decrypt(pcp, container, sealed, check))
        return status;
    return memcmp(secret, check.bytes, KeyBytes) == 0 ? ERROR_SUCCESS : NTE_BAD_DATA;
}
} // namespace

extern "C" SECURITY_STATUS bw_tpm_available() {
    Handle pcp;
    return provider(pcp);
}

extern "C" SECURITY_STATUS bw_tpm_create(const BYTE *id, const BYTE *secret, BYTE *sealed) {
    Handle pcp, key;
    if (auto status = provider(pcp))
        return status;
    const Container container(id);
    // Zero flags select the current user and never replace an existing key.
    if (auto status = NCryptCreatePersistedKey(pcp.value, &key.value, NCRYPT_RSA_ALGORITHM,
                                               container.name, 0, 0))
        return status;
    DWORD bits = RsaBits, usage = NCRYPT_ALLOW_DECRYPT_FLAG;
    if (auto status = NCryptSetProperty(key.value, NCRYPT_LENGTH_PROPERTY,
                                        reinterpret_cast<PBYTE>(&bits), sizeof(bits), 0))
        return status;
    if (auto status = NCryptSetProperty(key.value, NCRYPT_KEY_USAGE_PROPERTY,
                                        reinterpret_cast<PBYTE>(&usage), sizeof(usage), 0))
        return status;
    if (auto status = NCryptFinalizeKey(key.value, NCRYPT_SILENT_FLAG))
        return status;
    const auto status = wrap(pcp.value, container, key.value, secret, sealed);
    // Roll back only our own successfully finalized handle. A creation
    // collision must never delete the other user's or another profile's key.
    if (status) {
        if (auto cleanup = key.erase())
            return cleanup;
    }
    return status;
}

extern "C" SECURITY_STATUS bw_tpm_unwrap(const BYTE *id, const BYTE *sealed, BYTE *secret) {
    Handle pcp;
    if (auto status = provider(pcp))
        return status;
    Plaintext plain;
    if (auto status = decrypt(pcp.value, Container(id), sealed, plain))
        return status;
    memcpy(secret, plain.bytes, KeyBytes);
    return ERROR_SUCCESS;
}

extern "C" SECURITY_STATUS bw_tpm_remove(const BYTE *id) {
    Handle pcp, key;
    if (auto status = provider(pcp))
        return status;
    if (auto status = openKey(pcp.value, Container(id), key))
        return status;
    return key.erase();
}
