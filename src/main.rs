#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod app_sound;
mod audio;
mod av1;
mod bue_package;
mod design;
mod emoji;
mod files;
mod graphics;
mod klipy;
#[cfg(test)]
mod live_tests;
mod metrics;
mod net;
#[cfg(test)]
mod network_tests;
mod picture;
mod preview;
mod room;
mod screen;
mod store;
mod updates;
mod vault;
mod video;

use eframe::egui;
unsafe extern "C" {
    fn wr_loading(show: i32);
    fn wr_claim_instance(silent: i32) -> i32;
}
static STARTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn launch_log(stage: &str) {
    use std::io::Write;
    static BEGIN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let elapsed = BEGIN
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis();
    let Ok(dir) = vault::root() else {
        return;
    };
    let path = dir.join("start.log");
    if path.metadata().is_ok_and(|m| m.len() > 65536) {
        let _ = std::fs::rename(&path, dir.join("start.previous.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(
            f,
            "{}  v{}  pid={}  +{}ms  {}",
            chrono::Local::now().format("%F %T%.3f"),
            env!("CARGO_PKG_VERSION"),
            std::process::id(),
            elapsed,
            stage
        );
    }
}
fn startup_error(text: &str) {
    let mut msg = text.to_owned();
    if vault::root().is_ok_and(|dir| dir.join("start.log").is_file()) {
        msg.push_str(if store::EDITION {
            "\n\nProtokol spuštění je ve složce balíčku LocalState\\BitWave\\start.log."
        } else {
            "\n\nProtokol spuštění najdeš v %LOCALAPPDATA%\\BitWave\\start.log."
        });
    }
    let wide: Vec<_> = msg.encode_utf16().chain(Some(0)).collect();
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
            std::ptr::null_mut(),
            wide.as_ptr(),
            windows_sys::w!("BitWave"),
            0x10,
        );
    }
}
fn first_frame() {
    if STARTING.swap(false, std::sync::atomic::Ordering::Relaxed) {
        unsafe {
            wr_loading(0);
        }
        launch_log("První snímek okna");
    }
}
fn main() -> eframe::Result<()> {
    match std::env::args_os()
        .nth(1)
        .as_deref()
        .and_then(|a| a.to_str())
    {
        Some("--verify-room-copy") => std::process::exit(net::archive::backup::verify_child()),
        // Offline packaging check, before starting the UI or opening a profile.
        Some("--verify-klipy") => std::process::exit(i32::from(klipy::app_key().is_err())),
        Some("--verify-msix") => std::process::exit(i32::from(
            !store::EDITION || klipy::app_key().is_err() || !av1::bridge_loaded(),
        )),
        _ => {}
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        if STARTING.swap(false, std::sync::atomic::Ordering::Relaxed) {
            launch_log("Selhání inicializace okna");
            startup_error("Nepodařilo se inicializovat okno BitWave.");
        }
        previous(p);
    }));
    if !supported_windows() {
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                std::ptr::null_mut(),
                windows_sys::w!("BitWave vyžaduje Windows 11 24H2 (sestavení 26100) nebo novější."),
                windows_sys::w!("BitWave"),
                0x10,
            );
        }
        return Ok(());
    }
    let tray_start = std::env::args_os().skip(1).any(|arg| arg == "--tray");
    // Route a second launch to the original window before loading any data.
    // The local Win32 mutex alone does not cover simultaneous RDP sessions.
    if unsafe { wr_claim_instance(tray_start.into()) } == 0 {
        return Ok(());
    }
    #[cfg(feature = "microsoft-store")]
    if let Err(e) = store::initialize() {
        startup_error(&format!("Profil MSIX nelze otevřít. {e:#}"));
        return Ok(());
    }
    if !store::EDITION && updates::engine_root().is_none() {
        // Direct development launches must respect the same per-account floor.
        let admitted = bue_package::guard::transact(|t| {
            Ok((
                (),
                t.record_install(&bue_package::stable(updates::CURRENT)?)?,
            ))
        });
        if let Err(e) = admitted {
            startup_error(&format!("Verzi aplikace nelze ověřit. {e:#}"));
            return Ok(());
        }
    }
    let _profile_guard = match vault::claim_profile() {
        Ok(guard) => guard,
        Err(e) => {
            startup_error(&format!("Profil BitWave nelze otevřít. {e:#}"));
            return Ok(());
        }
    };
    // Logging must not create the destination before the profile is moved.
    launch_log(if tray_start {
        "Automatický start do tray"
    } else {
        "Vstup do aplikace"
    });
    let endpoint = app::Endpoint::load();
    let safe = std::env::var_os("BITWAVE_SAFE_MODE").is_some();
    let home = (!safe && endpoint.can_connect()).then(|| {
        let rooms = net::history::History::load();
        let startup = rooms.startup();
        (rooms, startup)
    });
    if std::env::var_os("BITWAVE_TRIAL").is_some() && updates::engine_root().is_some() {
        // Probe local dependencies only. Network reachability, AV1 hardware
        // and a successful Hello unlock are never required for trial health.
        let profile_ok = endpoint.configuration_loaded()
            && home.as_ref().is_none_or(|(rooms, _)| rooms.error.is_none());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        if !profile_ok || runtime.is_err() || !av1::bridge_loaded() {
            launch_log(
                "Zkušební start selhal při kontrole profilu, síťové vrstvy nebo knihovny videa.",
            );
            return Ok(());
        }
    }
    let reconnect = home
        .as_ref()
        .is_some_and(|(_, plan)| !plan.rooms.is_empty());
    let Some(open_prefs) = app::launch(tray_start, reconnect) else {
        launch_log("Ukončení nebo předání běžící instanci");
        return Ok(());
    };
    STARTING.store(true, std::sync::atomic::Ordering::Relaxed);
    unsafe {
        wr_loading(1);
    }
    launch_log("Vytvářím okno a DirectX 12");
    let result = graphics::run(safe, open_prefs, move |app| {
        app.start_endpoint(endpoint, home)
    });
    if STARTING.swap(false, std::sync::atomic::Ordering::Relaxed) {
        unsafe {
            wr_loading(0);
        }
    }
    if let Err(e) = &result {
        launch_log("Chyba spuštění grafického rozhraní");
        startup_error(&format!("Okno BitWave nelze otevřít. {e}"));
    }
    if result.is_ok() && updates::restart_requested() {
        drop(_profile_guard);
        std::process::exit(if updates::repair_requested() {
            68
        } else {
            bue_package::RESTART
        });
    }
    result
}

#[path = "bue_windows.rs"]
mod platform;
use platform::supported_windows;
fn wake_background() {
    unsafe extern "C" {
        fn wr_wake();
    }
    // Posts a coalesced window message only while minimized or in the tray.
    unsafe { wr_wake() }
}
