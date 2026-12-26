#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod app_sound;
mod audio;
mod av1;
mod design;
mod emoji;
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
    let Some(dir) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir).join("OzvenaP2P");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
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
    let msg = format!("{text}\n\nPrůběh spouštění najdeš v %LOCALAPPDATA%\\OzvenaP2P\\start.log.");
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
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--verify-room-copy")
    {
        std::process::exit(net::archive::backup::verify_child());
    }
    let normal = std::env::args_os().skip(1).all(|a| a == "--tray");
    if normal {
        launch_log("Vstup do aplikace");
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        if STARTING.swap(false, std::sync::atomic::Ordering::Relaxed) {
            launch_log("Selhání inicializace okna");
            startup_error("Nepodařilo se inicializovat okno BitWave.");
        }
        previous(p);
    }));
    velopack::VelopackApp::build()
        .on_before_uninstall_fast_callback(|_| app::remove_autostart())
        .run();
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
    launch_log(if tray_start {
        "Automatický start do tray"
    } else {
        "Kontrola běžící instance"
    });
    // Route a second launch to the original window before loading any data.
    // The local Win32 mutex alone does not cover simultaneous RDP sessions.
    if unsafe { wr_claim_instance(tray_start.into()) } == 0 {
        return Ok(());
    }
    let _profile_guard = match vault::claim_profile() {
        Ok(guard) => guard,
        Err(e) => {
            startup_error(&format!("Profil BitWave nelze otevřít. {e:#}"));
            return Ok(());
        }
    };
    let endpoint = app::Endpoint::load();
    let home = endpoint.can_connect().then(|| {
        let rooms = net::history::History::load();
        let startup = rooms.startup();
        (rooms, startup)
    });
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
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1040., 680.])
            .with_min_inner_size([860., 590.])
            .with_icon(design::app_icon()),
        ..Default::default()
    };
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::default();
    setup.instance_descriptor.backends = wgpu::Backends::DX12;
    // egui needs small vertex/font buffers. Large video surfaces are allocated
    // directly by ozmedia, independently of wgpu's heap block size.
    let descriptor = setup.device_descriptor;
    setup.device_descriptor = std::sync::Arc::new(move |adapter| {
        let mut desc = descriptor(adapter);
        desc.memory_hints = wgpu::MemoryHints::MemoryUsage;
        desc
    });
    options.wgpu_options.wgpu_setup = eframe::egui_wgpu::WgpuSetup::CreateNew(setup);
    let result = eframe::run_native(
        "BitWave",
        options,
        Box::new(move |cc| {
            launch_log("Okno vytvořeno, načítám video a nastavení");
            let mut app = app::BitWave::default();
            if let Some(state) = cc.wgpu_render_state.as_ref()
                && let Err(e) = av1::bind(state)
            {
                app.video_problem(e.to_string());
            }
            app.attach_desktop(cc, open_prefs);
            app.start_endpoint(endpoint, home);
            cc.egui_ctx.set_theme(egui::ThemePreference::Dark);
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            if let Some(dir) = std::env::var_os("SystemRoot")
                && let Ok(font) =
                    std::fs::read(std::path::PathBuf::from(dir).join(r"Fonts\seguiemj.ttf"))
            {
                let mut fonts = egui::FontDefinitions::default();
                fonts
                    .font_data
                    .insert("emoji".into(), egui::FontData::from_owned(font).into());
                fonts
                    .families
                    .get_mut(&egui::FontFamily::Proportional)
                    .unwrap()
                    .insert(1, "emoji".into());
                cc.egui_ctx.set_fonts(fonts);
            }
            Ok(Box::new(app))
        }),
    );
    if STARTING.swap(false, std::sync::atomic::Ordering::Relaxed) {
        unsafe {
            wr_loading(0);
        }
    }
    if let Err(e) = &result {
        launch_log("Chyba spuštění grafického rozhraní");
        startup_error(&format!("Okno BitWave nelze otevřít. {e}"));
    }
    result
}

fn supported_windows() -> bool {
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(info: *mut OSVERSIONINFOW) -> i32;
    }
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: RtlGetVersion writes only the initialized, size-tagged structure.
    unsafe { RtlGetVersion(&mut info) == 0 && info.dwBuildNumber >= 26100 }
}

fn wake_background() {
    unsafe extern "C" {
        fn wr_wake();
    }
    // Posts a coalesced window message only while minimized or in the tray.
    unsafe { wr_wake() }
}
