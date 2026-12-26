//! A fresh per-operation Passport KSP handle requires a Windows Hello gesture.
//! The caller runs these blocking operations outside the window thread.
use anyhow::{Result, bail, ensure};
use zeroize::Zeroizing;

const SEALED_BYTES: usize = 256;

unsafe extern "C" {
    fn bw_hello_stage() -> i32;
    fn bw_hello_create(owner: isize, id: *const u8, key: *const u8, sealed: *mut u8) -> i32;
    fn bw_hello_unwrap(owner: isize, id: *const u8, sealed: *const u8, key: *mut u8) -> i32;
    fn bw_hello_remove(id: *const u8) -> i32;
}

fn check(status: i32) -> Result<()> {
    match status as u32 {
        0 => Ok(()),
        0x8009_0036 | 0x8007_04c7 => bail!("Ověření přes Windows Hello bylo zrušeno."),
        0x8009_000b => bail!("Klíč Windows Hello neumožňuje povinné ověření při každém použití."),
        0x8009_0029 => bail!("Tento počítač nepodporuje požadovanou ochranu přes Windows Hello."),
        _ => {
            // SAFETY: reads only a thread-local integer for this worker.
            let step = unsafe { bw_hello_stage() };
            bail!("Operace s klíčem Windows Hello se nezdařila (krok {step}, 0x{status:08X}).");
        }
    }
}

pub(super) fn create(owner: isize, id: &[u8; 16], key: &[u8; 32]) -> Result<Vec<u8>> {
    ensure!(owner != 0, "Pro ověření otevři okno BitWave.");
    let mut sealed = vec![0; SEALED_BYTES];
    // SAFETY: Fixed buffers of 16, 32 and 256 bytes live through the synchronous
    // operation, including the native reopen and decryption self-check.
    check(unsafe { bw_hello_create(owner, id.as_ptr(), key.as_ptr(), sealed.as_mut_ptr()) })?;
    Ok(sealed)
}

pub(super) fn unwrap(owner: isize, id: &[u8; 16], sealed: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    ensure!(owner != 0, "Pro ověření otevři okno BitWave.");
    ensure!(
        sealed.len() == SEALED_BYTES,
        "Neplatná délka dat pro Windows Hello."
    );
    let mut key = Zeroizing::new([0; 32]);
    // SAFETY: The input lengths are checked and only the 32-byte output is
    // writable. The native code retains no pointers after returning.
    check(unsafe { bw_hello_unwrap(owner, id.as_ptr(), sealed.as_ptr(), key.as_mut_ptr()) })?;
    Ok(key)
}

pub(super) fn remove(id: &[u8; 16]) -> Result<()> {
    // SAFETY: Only a fixed-size identifier is read during this call.
    check(unsafe { bw_hello_remove(id.as_ptr()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_requests_never_open_hello() {
        let id = [1; 16];
        assert!(create(0, &id, &[0; 32]).is_err());
        assert!(unwrap(0, &id, &[0; SEALED_BYTES]).is_err());
        for size in [0, 1, SEALED_BYTES - 1, SEALED_BYTES + 1] {
            assert!(unwrap(1, &id, &vec![0; size]).is_err());
        }
        assert!(check(0).is_ok());
        for code in [1, -1, 0x8009_0036u32 as i32, 0x8009_000bu32 as i32] {
            assert!(check(code).is_err());
        }
    }
}
