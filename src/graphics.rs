//! The desktop owns the room sessions. A native window is disposable and
//! borrows them only for the lifetime of its current D3D12 device.
use super::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

struct Window {
    app: Rc<RefCell<app::BitWave>>,
    lost: Arc<AtomicBool>,
    requested: Rc<Cell<bool>>,
    next_check: Instant,
    watch_bridge: bool,
}

impl eframe::App for Window {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let now = Instant::now();
        if self.watch_bridge && now >= self.next_check {
            self.next_check = now + Duration::from_millis(750);
            if av1::device_lost() {
                self.lost.store(true, Ordering::Release);
            }
        }
        if self.lost.load(Ordering::Acquire) && !updates::restart_requested() {
            self.requested.set(true);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        #[cfg(test)]
        if loss_tests::frame(ctx, frame, &mut self.app.borrow_mut()) {
            return;
        }
        self.app.borrow_mut().update(ctx, frame);
    }
}

fn options() -> eframe::NativeOptions {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_inner_size([1040., 716.])
            .with_min_inner_size([860., 626.])
            .with_icon(design::app_icon()),
        run_and_return: true,
        ..Default::default()
    };
    #[cfg(test)]
    {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        options.event_loop_builder = Some(Box::new(|builder| {
            builder.with_any_thread(true);
        }));
        options.viewport = options
            .viewport
            .with_active(false)
            .with_position([-30000., -30000.]);
    }
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::default();
    setup.instance_descriptor.backends = wgpu::Backends::DX12;
    let descriptor = setup.device_descriptor;
    setup.device_descriptor = std::sync::Arc::new(move |adapter| {
        let mut desc = descriptor(adapter);
        desc.memory_hints = wgpu::MemoryHints::MemoryUsage;
        desc
    });
    options.wgpu_options.wgpu_setup = eframe::egui_wgpu::WgpuSetup::CreateNew(setup);
    options
}

#[derive(Default)]
struct Attempts(Vec<Instant>);
impl Attempts {
    fn allow(&mut self, now: Instant) -> bool {
        self.0
            .retain(|&t| now.saturating_duration_since(t) < Duration::from_secs(60));
        if self.0.len() >= 2 {
            return false;
        }
        self.0.push(now);
        true
    }
}

fn is_lost_frame(payload: &(dyn std::any::Any + Send)) -> bool {
    let Some(message) = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
    else {
        return false;
    };
    (message.starts_with("Error in Surface::") || message.starts_with("wgpu error:"))
        && message.contains("device is lost")
}

// wgpu 27 treats loss during Surface::present as fatal even if the device
// callback was registered. The last present happens *after* App::update.
// Contain only this render failure, only on confirmed loss, and let every
// unrelated panic propagate. The discarded renderer is never reused.
fn run_window(lost: &AtomicBool, safe: bool, create: eframe::AppCreator<'_>) -> eframe::Result<()> {
    let window = || eframe::run_native("BitWave", options(), create);
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(window)) {
        Ok(result) => result,
        Err(payload) => {
            if !is_lost_frame(payload.as_ref())
                || !(lost.load(Ordering::Acquire) || (!safe && av1::device_lost()))
            {
                std::panic::resume_unwind(payload);
            }
            crate::event_log::record("Video a sdílení", "ERROR", "Při vykreslování bylo ztraceno zařízení DirectX 12");
            lost.store(true, Ordering::Release);
            Ok(())
        }
    }
}

#[test]
fn renderer_loss_never_swallows_unrelated_panics() {
    assert!(is_lost_frame(&String::from(
        "Error in Surface::present: Validation Error

Caused by:
  Parent device is lost"
    )));
    assert!(!is_lost_frame(&"device is lost"));
    assert!(!is_lost_frame(
        &"Error in Surface::present: invalid descriptor"
    ));
    assert!(!is_lost_frame(&"wgpu error: invalid texture"));
}

pub(super) fn run(
    safe: bool,
    open_prefs: bool,
    init: impl FnOnce(&mut app::BitWave) + 'static,
) -> eframe::Result<()> {
    let shared = Rc::new(RefCell::new(app::BitWave::default()));
    let mut initial = Some(init);
    let mut attempts = Attempts::default();
    loop {
        let first = initial.take();
        let desktop = shared.clone();
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        let requested = Rc::new(Cell::new(false));
        let closing = requested.clone();
        let result = run_window(
            &lost,
            safe,
            Box::new(move |cc| {
                let recovering = first.is_none();
                launch_log(if recovering {
                    "Obnovuji grafické zařízení"
                } else {
                    "Okno vytvořeno, načítám video a nastavení"
                });
                let mut app = desktop.borrow_mut();
                if safe {
                    app.video_problem(
                        "Nouzový režim · automatické připojení a video jsou vypnuté.".into(),
                    );
                }
                let mut video = false;
                if let Some(state) = cc.wgpu_render_state.as_ref() {
                    let event = flag.clone();
                    let wake = cc.egui_ctx.clone();
                    state.device.set_device_lost_callback(move |reason, _| {
                        if matches!(reason, wgpu::DeviceLostReason::Unknown) {
                            event.store(true, Ordering::Release);
                            wake.request_repaint();
                            crate::wake_background();
                        }
                    });
                    if !safe {
                        match av1::bind(state, recovering) {
                            Ok(()) => video = true,
                            Err(e) => app.video_problem(e.to_string()),
                        }
                    }
                }
                if let Some(initialize) = first {
                    app.attach_desktop(cc, open_prefs);
                    initialize(&mut app);
                } else {
                    app.restore_graphics(cc, video);
                }
                drop(app);
                style(&cc.egui_ctx);
                Ok(Box::new(Window {
                    app: desktop,
                    lost: flag,
                    requested: closing,
                    next_check: Instant::now(),
                    watch_bridge: video,
                }))
            }),
        );
        if updates::restart_requested()
            || !(requested.get()
                || lost.load(Ordering::Acquire)
                || (result.is_err() && !safe && av1::device_lost()))
        {
            shared.borrow_mut().sync_room_draft(true);
            return result;
        }
        if !attempts.allow(Instant::now()) {
            return Err(eframe::Error::AppCreation(
                "Opakovaná ztráta zařízení DirectX 12.".into(),
            ));
        }
        crate::event_log::record("Video a sdílení", "WARN", "Ztráta GPU, uvolňuji video před novým vytvořením okna");
        shared.borrow_mut().suspend_graphics();
        if !safe {
            av1::unbind().map_err(|e| eframe::Error::AppCreation(e.into()))?;
        }
    }
}

#[test]
fn retry_budget_does_not_loop_forever() {
    let mut a = Attempts::default();
    let t = Instant::now();
    assert!(a.allow(t));
    assert!(a.allow(t + Duration::from_secs(1)));
    assert!(!a.allow(t + Duration::from_secs(59)));
    assert!(a.allow(t + Duration::from_secs(60)));
}

fn style(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_visuals(crate::design::visuals());
}

#[cfg(test)]
mod loss_tests;
