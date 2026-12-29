//! Stable launcher contract. New worker releases must use a separate signed
//! envelope. Only the embedded worker is eligible in protocol 1.
use super::*;
use std::io::Write;
pub const PROTOCOL: &str = "1";
pub const CACHE: &str = "repair.bwupdate";
pub const QUEUE: &str = "install-on-start.bwupdate";
pub const FAILURES: &str = "startup-failures.json";
pub const LOG: &str = "engine-history.log";
pub fn configure(cmd: &mut Command, safe: bool) {
    cmd.env("BITWAVE_ENGINE_PROTOCOL", PROTOCOL)
        .env("BITWAVE_ENGINE_VERSION", env!("CARGO_PKG_VERSION"))
        .env_remove("BITWAVE_SAFE_MODE");
    if safe {
        cmd.env("BITWAVE_SAFE_MODE", "1");
    }
}
pub fn atomic(root: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let mut t = tempfile::NamedTempFile::new_in(root)?;
    t.write_all(bytes)?;
    t.as_file().sync_all()?;
    publish(t.path(), &root.join(name), true)
}
pub fn event(root: &Path, version: &str, what: &str) {
    let mut history = read_file(&root.join(LOG), 65536)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();
    let stamp = chrono::Local::now().format("%d.%m.%Y %H:%M");
    history = format!(
        "{stamp}   {version}   {what}\n{}",
        history.lines().take(19).collect::<Vec<_>>().join("\n")
    );
    let _ = atomic(root, LOG, history.as_bytes());
}
pub fn failures(root: &Path, slot: &Slot) -> u8 {
    let Some((version, count)) = read_file(&root.join(FAILURES), 512)
        .ok()
        .and_then(|b| serde_json::from_slice::<(String, u8)>(&b).ok())
    else {
        return 0;
    };
    if version == slot.version { count } else { 0 }
}
pub fn record_exit(root: &Path, slot: &Slot, early_failure: bool) -> Result<u8> {
    let n = if early_failure {
        failures(root, slot).saturating_add(1)
    } else {
        0
    };
    if n != 0 || root.join(FAILURES).try_exists()? {
        atomic(root, FAILURES, &serde_json::to_vec(&(&slot.version, n))?)?;
    }
    Ok(n)
}
pub fn serve(root: &Path, mut state: State, args: &[std::ffi::OsString]) -> Result<()> {
    // No path or executable is selected by a downloaded client manifest.
    if !state.trial && root.join(QUEUE).try_exists()? {
        if let Err(e) = prepare_file(root, &mut state, QUEUE) {
            event(
                root,
                &state.current.version,
                "Instalace při startu odmítnuta",
            );
            dialog(
                &format!("Odloženou aktualizaci nelze nainstalovat.\n{e:#}"),
                MB_ICONINFORMATION,
            );
            let _ = fs::remove_file(root.join(QUEUE));
        } else {
            return launch(root, state, args, |s| {
                dialog(s, MB_ICONINFORMATION);
            });
        }
    }
    supervise(root, state, args, |s| {
        dialog(s, MB_ICONINFORMATION);
    })
}
