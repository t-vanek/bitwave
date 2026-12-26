//! Device-bound wrapping of a 32-byte vault secret. The native bridge accepts
//! only a fixed-size identifier and never a caller-selected CNG key name.
use anyhow::{Result, ensure};
use zeroize::Zeroizing;

const SEALED_LEN: usize = 2048 / 8;

unsafe extern "C" {
    fn bw_tpm_available() -> i32;
    fn bw_tpm_create(id: *const u8, key: *const u8, sealed: *mut u8) -> i32;
    fn bw_tpm_unwrap(id: *const u8, sealed: *const u8, key: *mut u8) -> i32;
    fn bw_tpm_remove(id: *const u8) -> i32;
}

fn check(status: i32, action: &str) -> Result<()> {
    ensure!(status == 0, "{action} (Windows 0x{status:08X}).");
    Ok(())
}

/// Read-only capability check. Only creation can confirm an OAEP round trip.
pub(super) fn available() -> Result<()> {
    check(
        unsafe { bw_tpm_available() },
        "Hardwarový poskytovatel TPM 2.0 s podporou RSA není dostupný",
    )
}

pub(super) fn create(id: &[u8; 16], key: &[u8; 32]) -> Result<Vec<u8>> {
    let mut sealed = vec![0; SEALED_LEN];
    // SAFETY: all buffers have the exact CNG bridge sizes (16, 32, 256)
    // and stay alive through this synchronous call. The bridge verifies
    // that reopening and decrypting succeeds before returning success.
    check(
        unsafe { bw_tpm_create(id.as_ptr(), key.as_ptr(), sealed.as_mut_ptr()) },
        "Vytvoření nebo kontrola klíče TPM 2.0 se nezdařila",
    )?;
    Ok(sealed)
}

pub(super) fn unwrap(id: &[u8; 16], sealed: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    ensure!(
        sealed.len() == SEALED_LEN,
        "Neplatná délka dat chráněných TPM."
    );
    let mut key = Zeroizing::new([0u8; 32]);
    // SAFETY: the length check precedes FFI. The native function writes
    // exactly 32 bytes on success and retains no references to these buffers.
    check(
        unsafe { bw_tpm_unwrap(id.as_ptr(), sealed.as_ptr(), key.as_mut_ptr()) },
        "Klíč úložiště se nepodařilo odemknout pomocí TPM 2.0",
    )?;
    Ok(key)
}

pub(super) fn remove(id: &[u8; 16]) -> Result<()> {
    // SAFETY: the bridge consumes the 16-byte identifier synchronously.
    check(
        unsafe { bw_tpm_remove(id.as_ptr()) },
        "Klíč úložiště se nepodařilo odstranit z TPM 2.0",
    )
}

#[test]
#[ignore = "read-only TPM 2.0 and platform provider capability check"]
fn tpm_availability() -> Result<()> {
    available()
}

#[test]
#[ignore = "creates and removes one temporary current-user TPM 2.0 key"]
fn tpm_roundtrip() -> Result<()> {
    use ring::rand::{SecureRandom, SystemRandom};

    struct TemporaryKey(Option<[u8; 16]>);
    impl Drop for TemporaryKey {
        fn drop(&mut self) {
            if let Some(id) = self.0 {
                let _ = remove(&id);
            }
        }
    }

    let id = rand::random();
    let mut secret = Zeroizing::new([0u8; 32]);
    SystemRandom::new()
        .fill(&mut secret[..])
        .map_err(|_| anyhow::anyhow!("Generování testovacích dat se nezdařilo."))?;
    let sealed = create(&id, &secret)?;
    // Never arm cleanup before successful creation, even in case of an ID collision.
    let mut guard = TemporaryKey(Some(id));
    let restored = unwrap(&id, &sealed)?;
    ensure!(*secret == *restored, "TPM vrátilo odlišná testovací data.");
    remove(&id)?;
    guard.0 = None;
    Ok(())
}
