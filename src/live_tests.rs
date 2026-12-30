use crate::{
    net::Input,
    net::{Output, Session},
    room::{Action, Event},
    screen::{Share, Source},
    video::Quality,
};
use std::time::{Duration, Instant};
use windows_capture::window::Window;

// WGC follows the real source display. Keep the requested quality unchanged,
// and check the actual stream against the independently queried display.
pub(crate) fn expected_capture_color(
    target: crate::screen::Target,
    requested: crate::video::Color,
) -> crate::video::Color {
    use crate::{
        display::{Display, Hdr},
        video::Color,
    };
    let hdr = Display::read(target, false).map(|d| d.limits.hdr);
    let expected = match (requested, hdr) {
        (Color::Hdr10, Some(Hdr::Off | Hdr::Unsupported)) => Color::Sdr10,
        _ => requested,
    };
    println!("Display {hdr:?}, requested {requested:?}, expecting {expected:?}");
    expected
}

#[test]
#[ignore = "run only with the dedicated BitWave synthetic window fixture"]
fn capture_test_window_and_its_audio() {
    let pid = std::env::var("OZ_FIXTURE_PID")
        .unwrap()
        .parse::<u32>()
        .unwrap();
    let w = Window::from_name("BitWave controlled media fixture").unwrap();
    assert_eq!(w.process_id().unwrap(), pid);
    let source = Source {
        title: w.title().unwrap(),
        target: crate::screen::Target::Window(w, pid),
    };
    let host = Session::start("host".into(), None);
    let Output::Invite(code) = host.rx.recv_timeout(Duration::from_secs(8)).unwrap() else {
        panic!("no invite")
    };
    let mut guest = Session::start("guest".into(), Some(code.clone()));
    let other = Session::start("other".into(), Some(code));
    for s in [&host, &guest, &other] {
        crate::network_tests::full(s, 3);
    }
    let (tx, mut rx) = tokio::sync::mpsc::channel(256);
    // Only the named fixture, previously matched by PID, can be opened here.
    let preview = crate::preview::Preview::start(source.target);
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut count = 0;
    while count < 2 && Instant::now() < deadline {
        if let Some(image) = preview.poll().unwrap() {
            assert_eq!(image.size, [640, 360]);
            count += 1;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(count, 2);
    assert!(guest.latest.borrow().is_none());
    assert!(rx.try_recv().is_err());
    assert!(other.latest.borrow().is_none());
    drop(preview);
    host.tx.try_send(Input::Do(Action::ShareWithSound)).unwrap();
    for s in [&guest, &other] {
        loop {
            if let Output::Report(Event::State(r)) =
                s.rx.recv_timeout(Duration::from_secs(8)).unwrap()
                && r.sound
            {
                break;
            }
        }
    }
    println!("Preview: two local 640x360 frames before broadcasting");
    let capture = Share::start(
        tx,
        source,
        true,
        Quality::default(),
        host.metrics.clone(),
        None,
    );
    capture.video.preview_enabled.store(true, std::sync::atomic::Ordering::Relaxed);
    let viewer = &mut guest.latest;
    let mut warm = 0;
    let mut slow = 0;
    let mut switched = false;
    let mut hd_size = [0, 0];
    let mut bytes = 0;
    let mut frames = 0;
    let mut sounds = 0;
    let mut displayed = 0;
    let mut size = [0, 0];
    let begin = Instant::now();
    while begin.elapsed() < Duration::from_secs(10) {
        if !switched && begin.elapsed() >= Duration::from_secs(6) {
            hd_size = size;
            switched = true;
            capture.configure(Quality {
                height: 1080,
                fps: 24,
                kbps: 3000,
                ..Quality::default()
            });
        }
        if let Ok(error) = capture.errors.try_recv() {
            panic!("{error}");
        }
        while let Ok(msg) = rx.try_recv() {
            match msg {
                Input::Sound(p, at) => {
                    assert_eq!(p.len(), crate::app_sound::BYTES);
                    sounds += 1;
                    let _ = host.tx.try_send(Input::Sound(p, at));
                }
                Input::Screen(frame) => {
                    frames += 1;
                    if !switched && begin.elapsed() >= Duration::from_secs(2) {
                        bytes += frame.len();
                    }
                    let _ = host.tx.try_send(Input::Screen(frame));
                }
                _ => {}
            }
        }
        // The player clears its previous surface on every stream switch.
        // Consume that initial notification without counting it as a frame.
        if viewer.has_changed().unwrap()
            && let Some((_, surface)) = viewer.borrow_and_update().as_ref()
        {
            size = surface.size;
            displayed += 1;
            if begin.elapsed() >= Duration::from_secs(7) {
                slow += 1;
            }
            if !switched && begin.elapsed() >= Duration::from_secs(2) {
                warm += 1;
            }
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    println!(
        "controlled capture: {frames} frames, {displayed} decoded, {sounds} stereo packets, {size:?}, AV1 DX12"
    );
    println!(
        "P2P after warmup {hd_size:?}: {:.2} FPS, {:.2} Mb/s; switched {size:?}: {:.2} FPS",
        warm as f32 / 4.,
        bytes as f32 * 8. / 4_000_000.,
        slow as f32 / 3.
    );
    assert_eq!(hd_size, [1920, 1080]);
    println!(
        "Filter {}  |  Link {:?}  |  Preview {:?}",
        host.metrics.snapshot().scale,
        host.metrics.snapshot().link.rtt_ms,
        capture
            .video
            .preview
            .lock()
            .unwrap()
            .as_ref()
            .map(|p| p.size)
    );
    assert_eq!(host.metrics.snapshot().scale, "DX12 · 1:1");
    assert!(capture.video.preview.lock().unwrap().is_some());
    assert_eq!(size, [1920, 1080]);
    assert!(warm > 180 && (56..=76).contains(&slow));
    for s in [&guest, &other] {
        let forwarded = crate::network_tests::stats(s).1;
        println!("AV1 forwarded: {forwarded} bytes");
        assert!(forwarded > 0 && s.track.len() > 0);
        assert_eq!(s.latest.borrow().as_ref().unwrap().1.size, [1920, 1080]);
    }
    assert!(frames > 30 && displayed > 20 && sounds > 100);
}

// Only enabled for the controlled capture test. Keep timestamps, never image data.
#[derive(Default)]
pub(crate) struct FrameTrace(std::sync::Mutex<Option<Vec<Sample>>>);

struct Sample {
    stage: &'static str,
    at: Instant,
    source: Option<i64>,
}

impl FrameTrace {
    fn start(&self) {
        *self.0.lock().unwrap() = Some(Vec::with_capacity(16_384));
    }

    pub(crate) fn mark(&self, stage: &'static str) {
        if let Some(events) = self.0.lock().unwrap().as_mut() {
            events.push(Sample {
                stage,
                at: Instant::now(),
                source: None,
            });
        }
    }

    pub(crate) fn capture(&self, at: Instant, source: i64) {
        if let Some(events) = self.0.lock().unwrap().as_mut() {
            events.push(Sample {
                stage: "WGC",
                at,
                source: Some(source),
            });
        }
    }

    fn finish(
        &self,
        start: Instant,
        seconds: u64,
        stages: &[&str],
        violations: &mut Vec<String>,
    ) -> Vec<u64> {
        let events = self.0.lock().unwrap().take().unwrap();
        let end = start + Duration::from_secs(seconds);
        let mut rates = vec![0; seconds as usize];
        let mut prev = None;
        let mut captured = None;
        let mut source_gaps = Vec::new();
        let mut reported = 0;
        let mut work = Vec::new();
        for e in events.iter().filter(|e| e.at >= start && e.at < end) {
            if let Some(stamp) = e.source {
                if let Some((old, before)) = prev {
                    // SystemRelativeTime is expressed in 100 ns ticks. Only compare deltas.
                    let source_us = (stamp - old) / 10;
                    let callback_us = e.at.duration_since(before).as_micros();
                    source_gaps.push(source_us);
                    if (source_us > 25_000 || callback_us > 25_000) && reported < 12 {
                        reported += 1;
                        println!(
                            "Gap at {} ms: capture {} us, callback {} us",
                            e.at.duration_since(start).as_millis(),
                            source_us,
                            callback_us
                        );
                    }
                }
                prev = Some((stamp, e.at));
                captured = Some(e.at);
            } else if e.stage == "converted"
                && let Some(t) = captured.take()
            {
                work.push(e.at.duration_since(t).as_micros());
            }
        }
        if !source_gaps.is_empty() {
            println!(
                "WGC timestamps: {} gaps >25 ms, max {} us",
                source_gaps.iter().filter(|&&gap| gap > 25_000).count(),
                source_gaps.iter().max().unwrap()
            );
            if let Some(max) = work.iter().max() {
                println!("Callback to mailbox max {max} us");
            }
        }
        for &stage in stages {
            let times: Vec<_> = events
                .iter()
                .filter_map(|e| (e.stage == stage && e.at >= start && e.at < end).then_some(e.at))
                .collect();
            let mut buckets = vec![0; seconds as usize];
            for t in &times {
                buckets[t.duration_since(start).as_secs() as usize] += 1;
            }
            if stage == "complete" || stages.len() == 1 {
                rates.clone_from(&buckets);
            }
            let mut gaps: Vec<_> = times
                .windows(2)
                .map(|p| (p[1] - p[0]).as_micros())
                .collect();
            gaps.sort_unstable();
            let percentile = |p: usize| {
                gaps.get((gaps.len() * p).div_ceil(100).saturating_sub(1))
                    .copied()
                    .unwrap_or(0)
            };
            let above = |limit| gaps.iter().filter(|&&gap| gap > limit).count();
            println!(
                "{stage}: {} frames, {}..{} FPS, p50/95/99/max {} / {} / {} / {} us, >25/33.33 ms {}/{}",
                times.len(),
                buckets.iter().min().unwrap(),
                buckets.iter().max().unwrap(),
                percentile(50),
                percentile(95),
                percentile(99),
                percentile(100),
                above(25_000),
                above(33_333)
            );
            // Optional end-to-end gate for a continuously moving 60 Hz source.
            // A sample may land in either second at a boundary. No long gap
            // or repeated keyframe may cover a missed moving frame.
            if seconds == 30 && std::env::var_os("OZ_TEST_STRICT_60").is_some() {
                if matches!(stage, "fresh" | "published") {
                    if times.len() < 1799 || buckets.iter().any(|&n| n < 59) {
                        violations.push(format!("{stage} missed the 4K60 budget: {buckets:?}"));
                    }
                    if percentile(99) > 20_000 || percentile(100) > 25_000 {
                        violations.push(format!(
                            "{stage} cadence exceeded 20 ms p99 or 25 ms maximum"
                        ));
                    }
                } else if stage == "repeat" && !times.is_empty() {
                    violations.push("Repeated frames in a moving scene".into());
                }
            }
            if stage == "published" {
                assert!(
                    !buckets.contains(&0),
                    "No frames published for a full second"
                );
            }
        }
        rates
    }
}

// Optional control measurement using the same WGC source and format. No GPU
// conversion, preview, encoder, room or network during this part of the test.
fn measure_input(target: crate::screen::Target) {
    use std::sync::Arc;
    use windows_capture::{
        capture::{Context, GraphicsCaptureApiHandler},
        frame::Frame,
        graphics_capture_api::InternalCaptureControl,
    };
    struct Probe(Arc<FrameTrace>);
    impl GraphicsCaptureApiHandler for Probe {
        type Flags = Arc<FrameTrace>;
        type Error = anyhow::Error;
        fn new(ctx: Context<Self::Flags>) -> anyhow::Result<Self> {
            Ok(Self(ctx.flags))
        }
        fn on_frame_arrived(
            &mut self,
            frame: &mut Frame,
            control: InternalCaptureControl,
        ) -> anyhow::Result<()> {
            if crate::net::media_blocked() {
                control.stop();
                return Ok(());
            }
            anyhow::ensure!((frame.width(), frame.height()) == (3840, 2160));
            self.0.capture(Instant::now(), frame.timestamp()?.Duration);
            Ok(())
        }
    }
    let trace = Arc::new(FrameTrace::default());
    let control = target.start::<Probe>(trace.clone()).unwrap();
    std::thread::sleep(Duration::from_secs(2));
    trace.start();
    let start = Instant::now();
    std::thread::sleep(Duration::from_secs(30));
    control.stop().unwrap();
    println!("Capture only");
    let rates = trace.finish(start, 30, &["WGC"], &mut Vec::new());
    assert!(!rates.contains(&0), "No input for a full second");
}

// End-to-end resize of the synthetic fixture only, checked by PID and title.
// The same share, capture session and two local peers stay alive throughout.
#[test]
#[ignore = "requires tools/Video-Fixture.ps1 -Resize and hardware AV1"]
fn capture_resizing_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SW_MINIMIZE, SW_RESTORE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowPos,
        ShowWindowAsync,
    };
    let pid: u32 = std::env::var("OZ_FIXTURE_PID").unwrap().parse().unwrap();
    let w = Window::from_name("BitWave controlled media fixture").unwrap();
    let target = crate::screen::Target::Window(w, pid);
    assert!(target.valid());
    let source = Source {
        title: w.title().unwrap(),
        target,
    };
    let resize = |width: i32, height: i32| {
        assert_eq!(w.process_id().unwrap(), pid);
        // SAFETY: this is the dedicated fixture window, never a desktop or user window.
        assert_ne!(
            unsafe {
                SetWindowPos(
                    w.as_raw_hwnd(),
                    std::ptr::null_mut(),
                    0,
                    0,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER,
                )
            },
            0
        );
    };
    let host = Session::start("host".into(), None);
    let Output::Invite(code) = host.rx.recv_timeout(Duration::from_secs(8)).unwrap() else {
        panic!("no invitation")
    };
    let guest = Session::start("guest".into(), Some(code));
    for peer in [&host, &guest] {
        crate::network_tests::full(peer, 2);
    }
    host.tx.try_send(Input::Do(Action::Share(true))).unwrap();
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < Duration::from_secs(8));
        if let Output::Report(Event::State(r)) =
            guest.rx.recv_timeout(Duration::from_secs(8)).unwrap()
            && r.sharing.is_some()
        {
            break;
        }
    }
    let hdr = std::env::var_os("OZ_TEST_HDR").is_some();
    let quality = Quality {
        color: if hdr {
            crate::video::Color::Hdr10
        } else {
            crate::video::Color::Sdr8
        },
        ..Default::default()
    };
    let expected_color = expected_capture_color(target, quality.color);
    resize(1280, 720);
    let share = Share::start(
        host.tx.clone(),
        source,
        false,
        quality,
        host.metrics.clone(),
        None,
    );
    let expect_size = |expected| {
        let start = Instant::now();
        let initial = guest.metrics.snapshot().frames;
        loop {
            if let Ok(error) = share.errors.try_recv() {
                panic!("{error}");
            }
            let got = guest.metrics.snapshot();
            if got.size == expected && got.frames >= initial + 2 {
                let mode = host.metrics.video.applied().flatten().unwrap();
                assert_eq!(mode.dimensions(), expected);
                assert_eq!(mode.color, expected_color);
                println!(
                    "decoded {expected:?} {:?} after {:?}",
                    mode.color,
                    start.elapsed()
                );
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(6),
                "expected {expected:?}, got {:?}, native {:?}, mode {:?}, pause {:?}",
                got.size,
                share.video.native.lock().map(|n| *n),
                host.metrics.video.applied(),
                share.video.window_pause(target)
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    expect_size((1280, 720));
    resize(1920, 1080);
    expect_size((1920, 1080));
    resize(1280, 720);
    expect_size((1280, 720));
    resize(980, 720);
    expect_size((980, 720));
    resize(1001, 701);
    expect_size((1000, 700));

    let mut during_drag = std::collections::BTreeSet::new();
    for step in 0..48 {
        resize(1024 + step * 16, 720 + step * 6);
        std::thread::sleep(Duration::from_millis(28));
        during_drag.insert(guest.metrics.snapshot().size);
    }
    println!("decoded while dragging: {during_drag:?}");
    assert!(
        during_drag.len() >= 3,
        "video stalled during continuous resize"
    );
    resize(1280, 800);
    expect_size((1280, 800));
    assert_eq!(w.process_id().unwrap(), pid);
    // SAFETY: only minimize and restore the synthetic window from this test.
    unsafe { ShowWindowAsync(w.as_raw_hwnd(), SW_MINIMIZE) };
    let start = Instant::now();
    while !target.minimized() {
        assert!(start.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(250));
    let before = host.metrics.snapshot().frames;
    std::thread::sleep(Duration::from_millis(1150));
    assert_eq!(host.metrics.snapshot().frames, before);
    assert!(share.video.window_pause(target).is_some());
    assert_eq!(w.process_id().unwrap(), pid);
    // SAFETY: restore only the original fixture after verifying its owner.
    unsafe { ShowWindowAsync(w.as_raw_hwnd(), SW_RESTORE) };
    expect_size((1280, 800));
    resize(1920, 1080);
    expect_size((1920, 1080));
    assert!(!guest.metrics.snapshot().video_error);
}

// Controlled fixture, two peers and a real WGC window. No capture of the desktop.
#[test]
#[ignore = "requires dedicated BitWave controlled media fixture at 3840x2160"]
fn capture_uhd_window() {
    let pid = std::env::var("OZ_FIXTURE_PID")
        .unwrap()
        .parse::<u32>()
        .unwrap();
    let w = Window::from_name("BitWave controlled media fixture").unwrap();
    assert_eq!(w.process_id().unwrap(), pid);
    let source = Source {
        title: w.title().unwrap(),
        target: crate::screen::Target::Window(w, pid),
    };
    if std::env::var_os("OZ_TEST_CAPTURE_PROBE").is_some() {
        measure_input(source.target);
    }
    let host = Session::start("host".into(), None);
    let Output::Invite(code) = host.rx.recv_timeout(Duration::from_secs(8)).unwrap() else {
        panic!()
    };
    let guest = Session::start("guest".into(), Some(code));
    for s in [&host, &guest] {
        crate::network_tests::full(s, 2);
    }
    host.tx.try_send(Input::Do(Action::Share(true))).unwrap();
    loop {
        if let Output::Report(Event::State(r)) =
            guest.rx.recv_timeout(Duration::from_secs(8)).unwrap()
            && r.sharing.is_some()
        {
            break;
        }
    }
    let color = if std::env::var_os("OZ_TEST_HDR").is_some() {
        crate::video::Color::Hdr10
    } else {
        crate::video::Color::Sdr8
    };
    let hd = Quality {
        color,
        height: 2160,
        kbps: 45000,
        ..Default::default()
    };
    guest.metrics.hdr_requested.store(
        color == crate::video::Color::Hdr10,
        std::sync::atomic::Ordering::Release,
    );
    let expected_color = expected_capture_color(source.target, color);
    let share = Share::start(
        host.tx.clone(),
        source,
        false,
        hd,
        host.metrics.clone(),
        None,
    );
    share.video.preview_enabled.store(true, std::sync::atomic::Ordering::Relaxed);
    // Still exercise color, preview and live resize after a timing violation.
    let mut violations = Vec::new();
    for (width, height, rate) in [(3840, 2160, 45000), (2560, 1440, 22000)] {
        share.configure(Quality {
            height,
            kbps: rate,
            ..hd
        });
        std::thread::sleep(Duration::from_secs(2));
        if let Ok(e) = share.errors.try_recv() {
            panic!("{e}");
        }
        let gpu_start = crate::av1::timings();
        let memory_start = crate::av1::memory();
        let stats_start = crate::av1::stats();
        let (a, b) = (host.metrics.snapshot(), guest.metrics.snapshot());
        host.metrics.trace.start();
        guest.metrics.trace.start();
        // The bridge reports the last completed timestamp query per stage.
        // Sample at fixed intervals instead of treating the last frame as an average.
        let seconds = if height == 2160 { 30 } else { 3 };
        let mut pack = Vec::with_capacity(300);
        let mut preview = Vec::with_capacity(300);
        let tick = Instant::now();
        let duration = Duration::from_secs(seconds);
        loop {
            let left = duration.saturating_sub(tick.elapsed());
            std::thread::sleep(left.min(Duration::from_millis(100)));
            let gpu = crate::av1::timings();
            pack.push(gpu[0]);
            preview.push(gpu[4]);
            if tick.elapsed() >= duration {
                break;
            }
        }
        let dt = tick.elapsed().as_secs_f64();
        let (sent, got) = (host.metrics.snapshot(), guest.metrics.snapshot());
        pack.sort_unstable();
        preview.sort_unstable();
        let mid = pack.len() / 2;
        println!(
            "GPU sampled median pack {} us, preview {} us ({} samples)",
            pack[mid],
            preview[mid],
            pack.len()
        );
        println!("Sender");
        host.metrics.trace.finish(
            tick,
            seconds,
            &["WGC", "converted", "fresh", "repeat", "complete"],
            &mut violations,
        );
        println!("Receiver");
        let rates =
            guest
                .metrics
                .trace
                .finish(tick, seconds, &["complete", "published"], &mut violations);
        println!("Decoded frames per second {rates:?}");
        assert!(
            !rates.contains(&0),
            "No frames for a full second at {width}x{height}"
        );
        println!(
            "Window {:?} to {:?} via {} | {:.2} encoded, {:.2} decoded FPS | skips {}/{}",
            sent.size,
            got.size,
            sent.scale,
            (sent.frames - a.frames) as f64 / dt,
            (got.frames - b.frames) as f64 / dt,
            sent.skipped,
            got.skipped
        );
        let gpu = crate::av1::timings();
        println!(
            "GPU [pack, display, preview, present] µs {:?}, events {}, bridge fence waits {}, pressure {}, submit-to-result {} / {} µs",
            [gpu[0], gpu[3], gpu[4], gpu[5]],
            gpu[6] - gpu_start[6],
            gpu[7] - gpu_start[7],
            gpu[8] - gpu_start[8],
            sent.latency_us,
            got.latency_us
        );
        let memory = crate::av1::memory();
        println!(
            "DXGI local {} / {} MiB, shrinks {}, FFmpeg encoders {}, tight frames {}",
            memory[0] >> 20,
            memory[1] >> 20,
            memory[3] - memory_start[3],
            memory[5] - memory_start[5],
            memory[7] - memory_start[7]
        );
        let stats = crate::av1::stats();
        println!(
            "HDR slots {}, mapped to SDR only {}, new GPU events {}, reused events {}, pending {}",
            stats[0],
            stats[3] - stats_start[3],
            stats[4] - stats_start[4],
            stats[5] - stats_start[5],
            stats[6]
        );
        assert_eq!(stats[0] > 0, expected_color == crate::video::Color::Hdr10);
        assert_eq!(gpu[7], gpu_start[7]);
        assert!(gpu[6] > gpu_start[6]);
        let image = guest.latest.borrow();
        let surface = &image.as_ref().unwrap().1;
        assert_eq!(surface.color, expected_color);
        let px = surface.pixel(80, 100);
        println!("AV1 {} SDR preview {px:?}", surface.color.label());
        assert!(
            px.r().abs_diff(19) < 10 && px.g().abs_diff(22) < 10 && px.b().abs_diff(44) < 10,
            "BT.709 {px:?}"
        );
        drop(image);
        assert_eq!(sent.size, (width, height));
        assert_eq!(got.size, sent.size);
        assert!(got.frames > b.frames + 30);
        assert!(guest.latest.borrow().is_some());
        let thumb = share.video.preview.lock().unwrap().take().unwrap();
        assert_eq!(thumb.size, [640, 360]);
        let px = thumb.pixel(10, 10);
        assert!(
            px.r().abs_diff(19) < 10 && px.g().abs_diff(22) < 10 && px.b().abs_diff(44) < 10,
            "Preview {px:?}"
        );
    }
    assert!(violations.is_empty(), "{}", violations.join(", "));
}
