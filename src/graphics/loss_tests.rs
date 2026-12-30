//! Each test runs alone in a process with its own local profile. No global
//! driver resets, TDR settings, desktop capture, or external peers.
use super::*;
use crate::video::{Color, Compressor, Quality};
use eframe::egui_wgpu::RenderState;
use windows58::{Win32::Graphics::Direct3D12::ID3D12Device5, core::Interface};

fn lose_device(renderer: &RenderState) -> anyhow::Result<()> {
    // SAFETY: this test is the only owner of the application in this process.
    // DX12 marks only this process's test device removed. No reference to
    // either the device or the HAL guard may survive the recovery boundary.
    unsafe {
        let hal = renderer.device.as_hal::<wgpu::hal::api::Dx12>().unwrap();
        let device = hal.raw_device().cast::<ID3D12Device5>()?;
        device.GetDeviceRemovedReason()?;
        device.RemoveDevice();
        let reason = device.GetDeviceRemovedReason().unwrap_err().code().0;
        println!("DX12 removal reported HRESULT {reason:#010x}");
    }
    Ok(())
}

fn exercise(renderer: &RenderState, remove: bool) -> anyhow::Result<()> {
    assert!(!av1::device_lost() && av1::available());
    let before = av1::stats();
    let q = Quality {
        height: 2160,
        kbps: 45000,
        color: Color::Hdr10,
        ..Default::default()
    };
    let mut enc = Compressor::new(q)?;
    let raw = av1::sample_color(3840, 2160, q.color);
    let mut dec = av1::Codec::decoder().unwrap();
    let packet = enc.encode(&raw, true)?;
    dec.request_hdr(true);
    assert!(dec.input(&packet[9..], true, [3840, 2160], q.color)?);
    let start = Instant::now();
    let image = loop {
        if let Some(result) = dec.output([3840, 2160], q.color)? {
            break result;
        }
        anyhow::ensure!(start.elapsed() < Duration::from_secs(5));
        dec.arm()?;
        std::thread::park_timeout(Duration::from_millis(15));
    };
    let mut texture = None;
    av1::Texture::show(&mut texture, &image);
    assert!(texture.as_ref().is_some_and(|t| t.has_hdr()));
    println!(
        "4K HDR keyframe and UI texture on {}",
        renderer.adapter.get_info().name
    );
    if remove {
        // Keep the encoder, decoder, output texture and input alive. Both
        // callbacks can finish either before removal or because of removal.
        assert!(dec.input(&packet[9..], true, [3840, 2160], q.color)?);
        dec.arm()?;
        assert!(enc.submit(Rc::new(raw.retained()), false, "device-loss")?);
        enc.arm()?;
        println!(
            "Live GPU waits immediately before loss: {}",
            av1::stats()[6]
        );
        lose_device(renderer)?;
        assert!(av1::device_lost());
        assert!(!av1::available());
        assert!(av1::Codec::decoder().is_none());
        assert_eq!(av1::stats()[7], before[7] + 1);
    }
    Ok(())
}

fn rebind(remove: bool) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    for generation in 0..2 {
        let config = options().wgpu_options;
        let instance = rt.block_on(config.wgpu_setup.new_instance());
        let renderer = rt.block_on(RenderState::create(
            &config,
            &instance,
            None,
            Default::default(),
        ))?;
        let previous = av1::adapter_epoch();
        av1::bind(&renderer, generation != 0)?;
        let bound = av1::adapter_epoch();
        assert_ne!(bound, previous);
        println!("Generation {generation}");
        exercise(&renderer, remove && generation == 0)?;
        av1::unbind()?;
        assert_ne!(av1::adapter_epoch(), bound);
        assert!(!av1::available());
        assert!(av1::Codec::decoder().is_none());
        assert!(av1::adapter_name().is_none());
        let stats = av1::stats();
        assert_eq!((stats[0], stats[6]), (0, 0), "unreleased textures or waits");
        assert_eq!(stats[7], u64::from(remove));
    }
    Ok(())
}

#[test]
#[ignore = "Standalone DX12 device and media rebind, run in a separate test process"]
fn hardware_av1_device_rebind() -> anyhow::Result<()> {
    rebind(false)
}

#[test]
#[ignore = "Removes the process-local DX12 device during codec work, run alone"]
fn hardware_av1_device_loss() -> anyhow::Result<()> {
    rebind(true)
}

// Exercise the real eframe window loop in addition to the offscreen codec test.
// A small synthetic frame callback replaces the ordinary chat / network UI.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Start,
    Remove,
    Recover,
    Paint,
    Close,
}
thread_local! {
    static PHASE: Cell<Phase> = const { Cell::new(Phase::Idle) };
    static GUEST: RefCell<Option<net::Session>> = const { RefCell::new(None) };
}

pub(super) fn frame(ctx: &egui::Context, frame: &eframe::Frame, app: &mut app::BitWave) -> bool {
    let phase = PHASE.get();
    if phase == Phase::Idle {
        return false;
    }
    let renderer = frame.wgpu_render_state().unwrap();
    ctx.request_repaint();
    match phase {
        Phase::Start => PHASE.set(Phase::Remove),
        Phase::Remove => {
            PHASE.set(Phase::Recover);
            GUEST.with_borrow_mut(|guest| {
                if let Some(viewer) = guest {
                    app.verify_recovery_fixture(viewer, false);
                }
                exercise(renderer, true).unwrap();
                // Both loopback peers use this same removed device.
                if let Some(viewer) = guest {
                    viewer.video_visible(false);
                }
            });
        }
        Phase::Recover if !av1::device_lost() => {
            assert_eq!(av1::stats()[7], 1);
            exercise(renderer, false).unwrap();
            GUEST.with_borrow_mut(|guest| {
                if let Some(viewer) = guest {
                    app.verify_recovery_fixture(viewer, true);
                }
            });
            PHASE.set(Phase::Paint);
        }
        Phase::Paint => {
            assert!(!av1::device_lost());
            PHASE.set(Phase::Close);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        Phase::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        _ => {}
    }
    true
}

#[test]
#[ignore = "Process-local DX12 removal during eframe rendering. Run alone in a temporary profile"]
fn hardware_av1_window_loss() -> anyhow::Result<()> {
    anyhow::ensure!(std::env::var("BITWAVE_TEST_WINDOW_LOSS").as_deref() == Ok("1"));
    let start = Instant::now();
    let pid = std::env::var("OZ_FIXTURE_PID")
        .ok()
        .map(|s| s.parse::<u32>().unwrap());
    run(false, false, move |app| {
        if let Some(pid) = pid {
            GUEST.set(Some(app.begin_recovery_fixture(pid)));
        }
        PHASE.set(Phase::Start);
    })
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    drop(GUEST.take());
    assert!(
        PHASE.get() == Phase::Close,
        "window recovery did not finish"
    );
    av1::unbind()?;
    let stats = av1::stats();
    assert_eq!((stats[0], stats[6], stats[7]), (0, 0, 1));
    println!(
        "Window and HDR codec recovered and closed cleanly in {:?}",
        start.elapsed()
    );
    Ok(())
}
