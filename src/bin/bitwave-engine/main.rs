#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod diagnostics;
mod engine;
#[path = "../../journal.rs"]
mod journal;
mod layout;
#[path = "../../bue_package.rs"]
mod package;
mod replacement;
mod setup;
mod wizard;
use anyhow::{Context, Result, ensure};
use layout::*;
use package::*;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_ICONINFORMATION, MessageBoxW};

fn dialog(text: &str, flags: u32) {
    let msg: Vec<_> = text.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            msg.as_ptr(),
            windows_sys::w!("BitWave Update Engine"),
            flags,
        );
    }
}
fn main() {
    if let Err(error) = run() {
        dialog(
            &format!("BitWave nemohl dokončit operaci.\n\n{error:#}"),
            MB_ICONERROR,
        );
        std::process::exit(1)
    }
}
fn run() -> Result<()> {
    let exe = std::env::current_exe()?;
    let root = exe.parent().context("Chybí složka aplikace.")?;
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    // Only the optional transition package uses the legacy lifecycle callbacks.
    if args
        .iter()
        .any(|a| a.to_string_lossy().starts_with("--veloapp-"))
    {
        // The legacy package owns the root executable, so only this process
        // can remove a Run value pointing to that exact installation.
        if root.join("sq.version").is_file() {
            velopack::VelopackApp::build()
                .on_before_uninstall_fast_callback(|_| {
                    unsafe extern "C" {
                        fn wr_startup(action: i32, enabled: *mut i32) -> i32;
                    }
                    let mut enabled = 0;
                    unsafe {
                        wr_startup(2, &mut enabled);
                    }
                })
                .run();
        }
        return Ok(());
    }
    if setup::start_if_installer(&exe)? {
        return Ok(());
    }
    plain(root, true)?;
    if args.first().is_some_and(|s| s == "--import-keys") {
        let path = Path::new(args.get(1).context("Chybí soubor .bwkeys.")?);
        let seq = guard::import_chain(&read_file(path, policy::MAX_POLICY as u64)?)?;
        let status = if guard::snapshot()?.chain.head().publisher.is_some() {
            "Podpisový klíč je aktivní."
        } else {
            "Vydavatel byl odvolán."
        };
        dialog(
            &format!("Ověřena generace vydavatelských klíčů {seq}. {status}"),
            MB_ICONINFORMATION,
        );
        return Ok(());
    }
    let mut state = State::read(root)
        .context("Rozbal celý ZIP včetně souboru current.json a složky current.")?;
    // Restoration is a disposable subprocess, not a launch or activation.
    // Preserve its isolated working directory, its pipes and the exact exit code.
    if args.first().is_some_and(|arg| arg == "--verify-room-copy") {
        let status = Command::new(state.checked_app(root)?)
            .args(&args)
            .env_remove("BITWAVE_TRIAL")
            .status()?;
        std::process::exit(status.code().unwrap_or(1));
    }
    let bundled = root.join("BitWave.bwkeys");
    if bundled.try_exists()? {
        let bytes = read_file(&bundled, policy::MAX_POLICY as u64)?;
        let chain: policy::Chain = serde_json::from_slice(&bytes)?;
        chain.validate(anchor())?;
        guard::transact(|t| {
            if t.chain.extends(&chain) {
                return Ok(((), false));
            }
            Ok(((), t.advance(&chain)?))
        })?;
    }
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("engine.lock"))?;
    let uninstall = args.iter().any(|a| a == "--uninstall");
    if let Err(err) = lock.try_lock() {
        ensure!(matches!(err, std::fs::TryLockError::WouldBlock), "{err}");
        ensure!(
            !uninstall && !args.iter().any(|arg| arg == "--repair"),
            "Nejdřív ukonči BitWave i v oznamovací oblasti."
        );
        // The child enforces the application-wide single-instance mutex.
        Command::new(state.checked_app(root)?)
            .args(args)
            .spawn()?;
        return Ok(());
    }
    state = State::read(root)?;
    if uninstall {
        state.recover(root)?;
        return setup::uninstall(root, &state, lock);
    }
    guard::transact(|trust| {
        let changed = trust.record_install(&stable(&state.highest)?)?;
        if let Some(previous) = &state.previous {
            let receipt = previous.receipt()?;
            if changed {
                trust.rollback = Some(receipt.clone());
            }
            ensure!(
                trust.rollback.as_ref() == Some(&receipt),
                "Nepotvrzená záložní instalace."
            );
        }
        if state.current.version != state.highest {
            ensure!(
                trust.rollback.as_deref() == Some(&state.current.receipt()?),
                "Nepovolený návrat ke starší instalaci."
            );
        }
        Ok(((), changed))
    })?;
    state.recover(root)?;
    if args.first().is_some_and(|s| s == "--repair") {
        setup::repair_cached(root, &state)?;
        dialog("Oprava BitWave je dokončena.", MB_ICONINFORMATION);
        return Ok(());
    }
    engine::serve(root, state, &args)
}

fn prepare(root: &Path, state: &mut State) -> Result<()> {
    prepare_file(root, state, NEXT)
}
fn prepare_file(root: &Path, state: &mut State, name: &str) -> Result<()> {
    let path = root.join(name);
    let bytes = read_file(&path, LIMIT as u64)?;
    let verified = verify(&bytes)?;
    guard::transact(|trust| {
        trust.admit(&verified, true)?;
        let version = verified.release.version.clone();
        let fallback = state.current.receipt()?;
        state.stage(root, verified.release)?;
        trust.record_install(&version)?;
        trust.rollback = Some(fallback);
        Ok(((), true))
    })?;
    // Keep an exact, signed local source for offline repair. No second ZIP is needed.
    if publish(&path, &root.join(engine::CACHE), true).is_err() {
        let _ = fs::remove_file(path);
    }
    engine::event(root, &state.current.version, "Zkušební spuštění");
    Ok(())
}

fn supervise(
    root: &Path,
    mut state: State,
    args: &[std::ffi::OsString],
    notify: impl Fn(&str),
) -> Result<()> {
    if state.trial
        || (state.previous.is_some()
            && (state.checked_app(root).is_err()
                || engine::failures(root, &state.current) >= 3))
    {
        state.rollback(root)?;
        notify(
            "Poslední spuštění se nepotvrdilo nebo je verze poškozená. BitWave obnovil předchozí verzi.",
        );
    }
    launch(root, state, args, notify)
}
fn launch(
    root: &Path,
    mut state: State,
    args: &[std::ffi::OsString],
    notify: impl Fn(&str),
) -> Result<()> {
    let mut first = true;
    'launch: loop {
        let nonce = format!("{:032x}", rand::random::<u128>());
        let safe =
            args.iter().any(|a| a == "--safe-mode") || engine::failures(root, &state.current) >= 3;
        let started = Instant::now();
        let start = || -> Result<std::process::Child> {
            let path = state.checked_app(root)?;
            let mut cmd = Command::new(&path);
            engine::configure(&mut cmd, safe);
            cmd.current_dir(path.parent().unwrap())
                .env("BITWAVE_SUPERVISED", "1")
                .env_remove("BITWAVE_TRIAL");
            #[cfg(test)]
            cmd.args(["--exact", "tests::fixture_client"])
                .env("BUE_TEST_CHILD", "1");
            if first {
                cmd.args(args);
            }
            if state.trial {
                cmd.env("BITWAVE_TRIAL", &nonce);
            }
            Ok(cmd.spawn()?)
        };
        let mut child = match start() {
            Ok(c) => c,
            Err(e) if state.previous.is_some() => {
                state.rollback(root)?;
                notify(&format!(
                    "Nová verze se nespustila. Obnovena předchozí verze.\n{e:#}"
                ));
                continue;
            }
            Err(e) => return Err(e),
        };
        first = false;
        if state.trial {
            let since = Instant::now();
            let ready = root.join("ready");
            loop {
                if child.try_wait()?.is_some() {
                    state.rollback(root)?;
                    notify("Nová verze skončila při spouštění. BitWave obnovil předchozí verzi.");
                    continue 'launch;
                }
                if read_file(&ready, 64).is_ok_and(|b| b == nonce.as_bytes()) {
                    state.trial = false;
                    state.save(root)?;
                    engine::event(root, &state.current.version, "Start potvrzen");
                    let _ = fs::remove_file(&ready);
                    break;
                }
                if since.elapsed() >= Duration::from_secs(90) {
                    // Do not kill a client that may still be writing a profile.
                    notify(
                        "Nová verze nepotvrdila spuštění. Po jejím ukončení se obnoví předchozí verze.",
                    );
                    child.wait()?;
                    state.rollback(root)?;
                    continue 'launch;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        let status = child.wait()?;
        if status.code() == Some(68) {
            match setup::repair_cached(root, &state) {
                Ok(()) => notify("Oprava dokončena. Spouštím BitWave."),
                Err(e) => notify(&format!("Oprava se nezdařila. {e:#}")),
            }
            continue 'launch;
        }
        if status.code() != Some(RESTART) {
            let early = !status.success() && started.elapsed() < Duration::from_secs(120);
            if engine::record_exit(root, &state.current, early)? >= 3 && !safe {
                if state.previous.is_some() {
                    state.rollback(root)?;
                    notify("Po třech pádech se obnovila poslední funkční verze.");
                } else {
                    engine::event(root, &state.current.version, "Nouzové spuštění");
                    notify(
                        "Po třech pádech se BitWave spustí bez automatického připojení a videa.",
                    );
                }
                continue 'launch;
            }
            return Ok(());
        }
        if let Err(e) = prepare(root, &mut state) {
            // A late policy write failure must never launch the uncommitted trial.
            if state.trial || state.transition.is_some() {
                return Err(e);
            }
            notify(&format!(
                "Aktualizace se nezdařila. Spustí se původní verze.\n{e:#}"
            ));
        }
    }
}

#[cfg(test)]
mod tests;
