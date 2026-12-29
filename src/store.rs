//! Store builds use package-scoped storage, Windows startup and Store servicing.
pub(crate) const EDITION: bool = cfg!(feature = "microsoft-store");

#[cfg(feature = "microsoft-store")]
pub(crate) static DATA: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

#[cfg(feature = "microsoft-store")]
pub(crate) fn initialize() -> anyhow::Result<()> {
    use anyhow::{Context, ensure};
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
    let dir = std::thread::spawn(|| {
        unsafe extern "C" {
            fn bw_store_folder(out: *mut u16, capacity: u32) -> u32;
        }
        let mut buf = vec![0u16; 32768];
        // SAFETY: the bridge copies at most capacity UTF-16 units synchronously.
        let len = unsafe { bw_store_folder(buf.as_mut_ptr(), buf.len() as u32) };
        PathBuf::from(OsString::from_wide(&buf[..len as usize]))
    })
    .join()
    .map_err(|_| anyhow::anyhow!("Chyba čtení cesty balíčku."))?;
    ensure!(
        dir.is_absolute() && dir.is_dir(),
        "Spusť nainstalovaný balíček MSIX z nabídky Start."
    );
    DATA.set(dir).ok().context("Profil MSIX je už otevřený.")
}

pub(crate) fn open_settings(startup: bool) -> bool {
    unsafe extern "C" {
        fn bw_store_settings(startup: i32) -> i32;
    }
    // SAFETY: selects between two fixed URIs, no user-controlled argument.
    unsafe { bw_store_settings(startup.into()) != 0 }
}
