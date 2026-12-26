#pragma once
// Only operate on the clipboard while it is exclusively open. Do not retain
// a second plaintext copy in the application just to check the expiry.
struct BitWaveClipboard {
    bool open;
    explicit BitWaveClipboard(HWND owner) : open(owner && OpenClipboard(owner)) {}
    ~BitWaveClipboard() { if (open) CloseClipboard(); }
    static bool put(UINT type, const void* src, SIZE_T length) {
        HGLOBAL data = GlobalAlloc(GMEM_MOVEABLE, length);
        if (!data) return false;
        void* dst = GlobalLock(data);
        if (dst) {
            memcpy(dst, src, length);
            GlobalUnlock(data);
            if (SetClipboardData(type, data)) return true;
            if (void* p = GlobalLock(data)) {
                SecureZeroMemory(p, length);
                GlobalUnlock(data);
            }
        }
        GlobalFree(data);
        return false;
    }
};
// This state belongs to the window thread. A native timer keeps expiry
// working during file pickers and when egui is hidden in the tray.
static DWORD invitationSequence = 0;
static ULONGLONG invitationExpiry = 0;
extern "C" DWORD wr_copy_invite(const wchar_t* code, UINT length, int expire) {
    if (!code || !length || length > 1024 * 1024 || code[length-1]) return 0;
    const auto exclude = RegisterClipboardFormatW(L"ExcludeClipboardContentFromMonitorProcessing");
    BitWaveClipboard clip(tray.window);
    const DWORD marker = 1;
    if (!exclude || !clip.open || !EmptyClipboard() ||
        !BitWaveClipboard::put(exclude, &marker, sizeof(marker)) ||
        !BitWaveClipboard::put(CF_UNICODETEXT, code, SIZE_T(length)*sizeof(wchar_t)))
        return 0;
    const DWORD seq = GetClipboardSequenceNumber();
    if (!seq) EmptyClipboard();
    invitationSequence = expire ? seq : 0;
    invitationExpiry = GetTickCount64() + 30000;
    return seq;
}
extern "C" void wr_expire_invite(int force) {
    if (!invitationSequence) return;
    if (force) invitationExpiry = 0;
    if (GetTickCount64() < invitationExpiry) return;
    BitWaveClipboard clip(tray.window);
    if (!clip.open) return;
    if (GetClipboardOwner() != tray.window || GetClipboardSequenceNumber() != invitationSequence ||
        EmptyClipboard())
        invitationSequence = 0;
}
