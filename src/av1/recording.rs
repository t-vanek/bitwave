use super::{Handle, api};
use crate::{room::RecordingAction, video::VideoCodec};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread::{self, JoinHandle},
};

type Open =
    unsafe extern "C" fn(Handle, u32, u32, u32, u32, u32, u32, u32, *const u8, i32) -> Handle;
type Write = unsafe extern "C" fn(Handle, *const u8, i32, i64, i32) -> i32;
type Close = unsafe extern "C" fn(Handle) -> i32;

struct Segment {
    raw: Handle,
    close: Close,
    _file: File,
    start: u64,
    format: [u8; 5],
}
impl Segment {
    fn finish(&mut self) -> Result<()> {
        if !self.raw.is_null() {
            let ptr = std::mem::replace(&mut self.raw, std::ptr::null_mut());
            ensure!(unsafe { (self.close)(ptr) } == 1, "Nelze dokončit soubor.");
        }
        Ok(())
    }
}
impl Drop for Segment {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

struct Packet {
    bytes: Vec<u8>,
    at: u64,
    // None denotes a 20 ms stereo PCM block.
    fps: Option<u32>,
}
#[derive(Default)]
struct Progress {
    message: String,
    first: Option<std::time::Instant>,
    last: Option<std::time::Instant>,
    slow: bool,
    done: bool,
}
type Status = Arc<Mutex<Progress>>;

// Keep the outcome without retaining a permission or a file handle.
#[derive(Clone)]
pub(crate) struct Receipt(Status);
impl Receipt {
    pub fn result(&self) -> Option<String> {
        let p = self.0.lock().unwrap();
        p.done.then(|| {
            if p.slow {
                format!("Pomalý zápis přerušil nahrávání. {}", p.message)
            } else {
                p.message.clone()
            }
        })
    }
}

// Both tracks use the presenter's clock. Untimed packets use arrival.
#[derive(Default)]
struct Timeline(Option<(u64, u64)>);
impl Timeline {
    fn at(&mut self, captured: Option<u64>, arrival: u64) -> u64 {
        let Some(stamp) = captured else {
            return arrival;
        };
        let (origin, local) = *self.0.get_or_insert((stamp, arrival));
        let mapped = i128::from(local) + i128::from(stamp) - i128::from(origin);
        if (mapped - i128::from(arrival)).abs() > 5_000_000 {
            self.0 = Some((stamp, arrival));
            return arrival;
        }
        mapped.max(0) as u64
    }
}
fn save(
    dir: &Path,
    mp4: bool,
    sound: bool,
    rx: mpsc::Receiver<Packet>,
    status: &Status,
) -> Result<()> {
    let lib = &api().context("Chybí knihovna videa.")?._lib;
    // All calls and the borrowed file handle stay on this writer thread.
    let (open, write, close) = unsafe {
        (
            *lib.get::<Open>(b"bw_rec_open")?,
            *lib.get::<Write>(b"bw_rec_write")?,
            *lib.get::<Close>(b"bw_rec_close")?,
        )
    };
    let mut current: Option<Segment> = None;
    let name = chrono::Local::now()
        .format("BitWave-%Y%m%d-%H%M%S-%3f")
        .to_string();
    let mut part = 0;
    let mut path = PathBuf::new();
    for Packet { bytes, at, fps } in rx {
        let (data, flag) = if let Some(fps) = fps {
            ensure!(bytes.len() > 9);
            let mut format: [u8; 5] = bytes[4..9].try_into()?;
            let key = format[0] & 1;
            format[0] &= !1;
            if current.as_ref().is_none_or(|s| s.format != format) {
                if key == 0 {
                    continue;
                }
                if let Some(mut old) = current.take() {
                    old.finish()?;
                }
                let (codec, color) = VideoCodec::parse(format[0])?;
                let w = u16::from_be_bytes([format[1], format[2]]);
                let h = u16::from_be_bytes([format[3], format[4]]);
                ensure!(
                    crate::video::valid_frame(w.into(), h.into()),
                    "Neplatné rozměry videa."
                );
                let mp4 = mp4 && codec != VideoCodec::Vp8;
                let ext = if mp4 { "mp4" } else { "mkv" };
                part += 1;
                std::fs::create_dir_all(dir)?;
                path = dir.join(format!("{name}-{part:02}.{ext}"));
                let file = File::create_new(&path)?;
                let raw = unsafe {
                    open(
                        file.as_raw_handle(),
                        mp4 as u32,
                        codec as u32,
                        color as u32,
                        w.into(),
                        h.into(),
                        fps,
                        sound as u32,
                        bytes[9..].as_ptr(),
                        (bytes.len() - 9) as i32,
                    )
                };
                if raw.is_null() {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    anyhow::bail!("FFmpeg nemůže otevřít {ext} pro {}.", codec.label());
                }
                current = Some(Segment {
                    raw,
                    close,
                    _file: file,
                    start: at,
                    format,
                });
            }
            (&bytes[9..], key as i32)
        } else {
            (&bytes[..], 2)
        };
        let Some(s) = current.as_ref() else { continue };
        if at < s.start {
            continue;
        }
        ensure!(
            unsafe {
                write(
                    s.raw,
                    data.as_ptr(),
                    data.len() as i32,
                    (at - s.start) as i64,
                    flag,
                )
            } == 1,
            "Chyba zápisu do {}",
            path.file_name().unwrap_or_default().to_string_lossy()
        );
        if flag != 2 {
            let mut p = status.lock().unwrap();
            let now = std::time::Instant::now();
            p.first.get_or_insert(now);
            p.last = Some(now);
        }
    }
    if let Some(mut s) = current {
        s.finish()?;
        status.lock().unwrap().message = format!(
            "Uloženo · {} (částí {part})",
            path.file_name().unwrap_or_default().to_string_lossy()
        );
    } else {
        status.lock().unwrap().message = "Bez obrazu se záznam neuložil.".into();
    }
    Ok(())
}

struct Request {
    mp4: bool,
    dir: Option<PathBuf>,
    since: std::time::Instant,
    // The local claim expires with this click, even if the presenter never replies.
    turn: Option<u64>,
}

#[derive(Default)]
struct State {
    request: Option<Request>,
    occupied: bool,
    tx: Option<SyncSender<Packet>>,
    worker: Option<JoinHandle<()>>,
    status: Status,
    overflow: bool,
    receiver: Option<crate::app_sound::Track>,
    timeline: Timeline,
}

// Each client creates its own handle. Queued room snapshots for a finished
// stream share the same revocation, even if the next presenter is identical.
#[derive(Clone)]
pub struct Grant(pub Arc<Recording>);
impl Grant {
    pub fn new(sound: bool) -> Self {
        Self(Arc::new(Recording::new(sound, true)))
    }
}
impl PartialEq for Grant {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl std::fmt::Debug for Grant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Grant").field(&self.0.allowed()).finish()
    }
}

pub struct Recording {
    allowed: AtomicBool,
    sound: bool,
    key: AtomicBool,
    state: Mutex<State>,
}
impl Recording {
    pub fn new(sound: bool, allowed: bool) -> Self {
        Self {
            allowed: AtomicBool::new(allowed),
            sound,
            key: AtomicBool::new(false),
            state: Mutex::default(),
        }
    }
    pub fn allowed(&self) -> bool {
        self.allowed.load(Ordering::Acquire)
    }
    pub fn revoke(&self) {
        self.allowed.store(false, Ordering::Release);
        self.stop();
    }
    pub fn start(&self, mp4: bool) -> Option<Receipt> {
        let dir =
            std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("Videos/BitWave"));
        self.start_in(mp4, dir)
    }

    pub(crate) fn start_in(&self, mp4: bool, dir: Option<PathBuf>) -> Option<Receipt> {
        let mut state = self.state.lock().unwrap();
        if !self.allowed() || crate::net::media_blocked() {
            return None;
        }
        if state.request.is_some()
            || state.occupied
            || state.worker.as_ref().is_some_and(|w| !w.is_finished())
        {
            return None;
        }
        let status = Status::default();
        *state = State {
            request: Some(Request {
                mp4,
                dir,
                since: std::time::Instant::now(),
                turn: None,
            }),
            status: status.clone(),
            ..Default::default()
        };
        Some(Receipt(status))
    }

    pub fn requesting(&self) -> bool {
        self.state.lock().unwrap().request.is_some()
    }

    pub fn occupied(&self) -> bool {
        let s = self.state.lock().unwrap();
        s.occupied || s.request.as_ref().is_some_and(|r| r.turn.is_some())
    }

    fn cancel_request(state: &mut State, message: &str) {
        if state.request.take().is_some() {
            let mut p = state.status.lock().unwrap();
            p.message = message.into();
            p.done = true;
        }
    }

    // Only the room actor may accept a pending click. A state update never
    // starts a writer on its own, including after reconnect or cancellation.
    pub(crate) fn synchronize(&self, turn: u64, mine: Option<bool>) -> Option<RecordingAction> {
        let mut state = self.state.lock().unwrap();
        state.occupied = mine.is_some();
        let requested_turn = state.request.as_ref().and_then(|r| r.turn);
        if requested_turn.is_some_and(|old| old != turn) || mine == Some(false) {
            Self::cancel_request(&mut state, "Nahrávání už obsadil jiný účastník.");
        }
        if !self.allowed() || crate::net::media_blocked() {
            Self::cancel_request(&mut state, "Žádost o nahrávání byla zrušena.");
        } else if state
            .request
            .as_ref()
            .is_some_and(|r| r.since.elapsed().as_secs() >= 8)
        {
            Self::cancel_request(&mut state, "Potvrzení nahrávání nedorazilo včas.");
        }
        if mine != Some(true) {
            if state.tx.is_some() {
                state.tx.take();
                state.receiver = None;
                self.key.store(false, Ordering::Release);
            }
            if mine.is_none() && let Some(request) = &mut state.request {
                request.turn = Some(turn);
                return Some(RecordingAction::Request);
            }
            return None;
        }
        if requested_turn == Some(turn)
            && let Some(request) = state.request.take()
        {
            self.launch(&mut state, request);
        }
        if state.tx.is_some() && state.worker.as_ref().is_some_and(|w| !w.is_finished()) {
            let waiting = state
                .status
                .lock()
                .unwrap()
                .last
                .is_none_or(|t| t.elapsed().as_secs() >= 3);
            Some(RecordingAction::Waiting(waiting))
        } else {
            Some(RecordingAction::Release)
        }
    }

    fn launch(&self, state: &mut State, Request { mp4, dir, .. }: Request) {
        let (tx, rx) = mpsc::sync_channel(32);
        let sound = self.sound;
        let status = state.status.clone();
        let msg = status.clone();
        let worker = thread::Builder::new()
            .name("recording".into())
            .spawn(move || {
                let result = dir
                    .context("Chybí složka uživatele.")
                    .and_then(|dir| save(&dir, mp4, sound, rx, &msg));
                let mut progress = msg.lock().unwrap();
                if let Err(e) = result {
                    progress.message = format!("Nahrávání selhalo · {e}");
                }
                progress.done = true;
            });
        match worker {
            Ok(worker) => {
                state.tx = Some(tx);
                state.worker = Some(worker);
                self.key.store(true, Ordering::Release);
            }
            Err(e) => {
                let mut p = status.lock().unwrap();
                p.message = format!("Nahrávání selhalo · {e}");
                p.done = true;
            }
        }
    }
    pub fn take_key(&self) -> bool {
        self.key.swap(false, Ordering::AcqRel)
    }
    pub fn stop(&self) {
        let mut state = self.state.lock().unwrap();
        Self::cancel_request(&mut state, "Žádost o nahrávání byla zrušena.");
        state.tx.take();
        state.receiver = None;
        self.key.store(false, Ordering::Release);
    }
    pub fn active(&self) -> bool {
        let s = self.state.lock().unwrap();
        s.tx.is_some() && s.worker.as_ref().is_some_and(|w| !w.is_finished())
    }
    pub fn writing(&self) -> bool {
        let s = self.state.lock().unwrap();
        s.tx.is_some()
            && s.status
                .lock()
                .unwrap()
                .last
                .is_some_and(|t| t.elapsed().as_secs() < 3)
    }

    pub fn status(&self) -> (bool, String) {
        let s = self.state.lock().unwrap();
        let pending = s.worker.as_ref().is_some_and(|w| !w.is_finished()) && s.tx.is_none();
        let progress = s.status.lock().unwrap();
        let mut text = if s.request.is_some() {
            "Čekám na potvrzení nahrávání…".into()
        } else if !progress.done && s.tx.is_some() {
            match (progress.first, progress.last) {
                (Some(_), Some(t)) if t.elapsed().as_secs() >= 3 => "Bez nových snímků".into(),
                (Some(t), _) => {
                    let seconds = t.elapsed().as_secs();
                    format!(
                        "REC {:02}:{:02}:{:02}",
                        seconds / 3600,
                        seconds / 60 % 60,
                        seconds % 60
                    )
                }
                _ => "Čekám na první snímek…".into(),
            }
        } else {
            progress.message.clone()
        };
        if s.overflow {
            text = format!("Nahrávání zastaveno kvůli pomalému zápisu. {text}");
        }
        (pending, text)
    }
    fn enqueue(&self, data: &[u8], at: u64, fps: Option<u32>) {
        if !self.allowed() {
            return;
        }
        let mut s = self.state.lock().unwrap();
        Self::queue(&mut s, data, at, fps);
    }
    fn queue(s: &mut State, data: &[u8], at: u64, fps: Option<u32>) {
        if let Some(tx) = &s.tx
            && let Err(err) = tx.try_send(Packet {
                bytes: data.to_vec(),
                at,
                fps,
            })
        {
            s.tx = None;
            s.overflow = matches!(err, mpsc::TrySendError::Full(_));
            s.status.lock().unwrap().slow = s.overflow;
        }
    }
    pub fn video(&self, data: &[u8], fps: u32, at: u64) {
        if !data.is_empty() {
            self.enqueue(data, at, Some(fps));
        }
    }
    pub fn audio(&self, data: &[u8], at: u64) {
        if self.sound && data.len() == crate::app_sound::BYTES {
            self.enqueue(data, at, None);
        }
    }
    pub fn received_audio(&self, seq: Option<u16>, data: &[u8], at: u64) {
        let mut s = self.state.lock().unwrap();
        if !self.sound || s.tx.is_none() {
            return;
        }
        let track = s.receiver.get_or_insert_with(Default::default);
        if let Some((pcm, captured)) = track.record_block(seq, data) {
            let at = s.timeline.at(captured, at.saturating_sub(20_000));
            Self::queue(&mut s, &pcm, at, None);
        }
    }

    pub fn received_video(&self, frame: &Arc<Vec<u8>>, fps: u32, at: u64) {
        if !self.active() || frame.len() <= 9 {
            return;
        }
        let Ok((_, _, captured, _)) = crate::video::video_payload(frame) else {
            return;
        };
        let mut packet = frame.clone();
        crate::video::legacy_frame(&mut packet);
        let mut s = self.state.lock().unwrap();
        let at = s.timeline.at(captured, at);
        Self::queue(&mut s, &packet, at, Some(fps.clamp(1, 60)));
    }
}
impl Recording {
    // Share may be dropped before the capture threads release their Arcs.
    // Wait for the trailer before allowing the application to exit.
    pub fn finish(&self) {
        let worker = {
            let mut s = self.state.lock().unwrap();
            Self::cancel_request(&mut s, "Žádost o nahrávání byla zrušena.");
            s.tx.take();
            s.worker.take()
        };
        if let Some(worker) = worker {
            let _ = worker.join();
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.finish();
    }
}

#[test]
fn recording_requires_permission_and_a_separate_manual_start() {
    for allowed in [false, true] {
        for mp4 in [false, true] {
            let rec = Recording::new(true, allowed);
            assert_eq!(rec.allowed(), allowed);
            assert!(!rec.active() && !rec.take_key());
            assert!(rec.state.lock().unwrap().worker.is_none());
            rec.start(mp4);
            assert!(!rec.active() && !rec.take_key());
            assert_eq!(
                rec.synchronize(0, None),
                allowed.then_some(RecordingAction::Request)
            );
            rec.synchronize(0, Some(true));
            assert_eq!(rec.take_key(), allowed);
            assert_eq!(rec.state.lock().unwrap().worker.is_some(), allowed);
            rec.finish();
            assert!(!rec.active());
        }
    }
}

#[test]
fn recording_timeout_frees_the_click_without_waiting_for_a_new_turn() {
    for late_approval in [false, true] {
        let rec = Recording::new(false, true);
        let receipt = rec.start(false).unwrap();
        assert_eq!(rec.synchronize(5, None), Some(RecordingAction::Request));
        rec.state.lock().unwrap().request.as_mut().unwrap().since -=
            std::time::Duration::from_secs(9);
        assert_eq!(rec.synchronize(5, None), None);
        assert!(receipt.result().unwrap().contains("nedorazilo včas"));
        assert!(!rec.occupied() && !rec.requesting() && !rec.active());
        if late_approval {
            assert_eq!(rec.synchronize(5, Some(true)), Some(RecordingAction::Release));
            assert!(!rec.active() && !rec.take_key());
            assert!(rec.start(false).is_none());
            rec.synchronize(6, None);
        }
        let turn = if late_approval { 6 } else { 5 };
        assert!(rec.start(true).is_some());
        assert_eq!(rec.synchronize(turn, None), Some(RecordingAction::Request));
        rec.stop();
        assert!(!rec.occupied());
    }
}

#[test]
fn recording_canceled_request_never_starts_on_late_approval() {
    let rec = Recording::new(false, true);
    let receipt = rec.start(false).unwrap();
    assert_eq!(rec.synchronize(5, None), Some(RecordingAction::Request));
    assert!(!rec.active() && !rec.take_key());
    rec.stop();
    assert!(receipt.result().unwrap().contains("zrušena"));
    assert_eq!(
        rec.synchronize(5, Some(true)),
        Some(RecordingAction::Release)
    );
    assert!(!rec.active() && !rec.take_key());
    assert!(rec.start(false).is_none());
    rec.synchronize(6, None);
    assert!(!rec.active() && !rec.requesting() && !rec.occupied());
    let next = rec.start(true).unwrap();
    rec.synchronize(6, None);
    rec.synchronize(6, Some(false));
    assert!(next.result().unwrap().contains("jiný účastník"));
    rec.synchronize(7, None);
    assert!(!rec.active() && !rec.requesting() && !rec.take_key());
}

#[test]
fn recording_uses_one_timeline_across_delayed_bursts_and_legacy_frames() {
    let mut timeline = Timeline::default();
    assert_eq!(timeline.at(Some(500_000), 2_000_000), 2_000_000);
    assert_eq!(timeline.at(Some(533_333), 2_300_000), 2_033_333);
    assert_eq!(timeline.at(Some(566_666), 2_300_001), 2_066_666);
    assert_eq!(timeline.at(Some(540_000), 2_300_002), 2_040_000);
    assert_eq!(timeline.at(None, 2_320_000), 2_320_000);
    assert_eq!(timeline.at(Some(u64::MAX), 2_350_000), 2_350_000);
}

#[test]
fn recording_completion_survives_revocation_without_exposing_paths() {
    let rec = Recording::new(false, true);
    let receipt = rec.start_in(false, None).unwrap();
    rec.synchronize(0, None);
    rec.synchronize(0, Some(true));
    rec.revoke();
    rec.finish();
    drop(rec);
    assert!(receipt.result().unwrap().contains("Nahrávání selhalo"));
}

#[test]
fn recording_queue_stops_on_overflow() {
    let rec = Recording::new(false, true);
    let (tx, rx) = mpsc::sync_channel(1);
    rec.state.lock().unwrap().tx = Some(tx);
    rec.audio(&[0; 3840], 0);
    rec.video(&[1], 30, 10);
    rec.video(&[2], 30, 20);
    assert_eq!(rx.recv().unwrap().bytes, [1]);
    assert!(rx.recv().is_err());
    assert!(rec.state.lock().unwrap().overflow);
}

#[test]
#[ignore = "Requires BitWave.Media and D3D12"]
fn recording_containers() -> Result<()> {
    use crate::video::{Color, Compressor, Quality};
    let mut filter = super::Filter::default();
    let mut pictures = Vec::new();
    for effect in 0..4 {
        filter.effect = effect;
        pictures.push(
            filter
                .run(
                    std::ptr::null_mut(),
                    (1920, 1080),
                    1920,
                    1080,
                    false,
                    Color::Sdr8,
                )?
                .0
                .context("No GPU frame")?,
        );
    }
    for codec in VideoCodec::ALL {
        let mut enc = Compressor::new(Quality {
            codec,
            fps: 30,
            ..Default::default()
        })?;
        let mut frames = vec![];
        for i in 0..12 {
            frames.push(enc.encode(&pictures[i / 3], i == 0)?);
        }
        for mp4 in [false, true] {
            let dir = PathBuf::from("target/record-test").join(format!("{codec:?}-{mp4}"));
            let (tx, rx) = mpsc::channel();
            for i in 0..20 {
                if i % 5 < 3 {
                    let j = i / 5 * 3 + i % 5;
                    tx.send(Packet {
                        bytes: frames[j].clone(),
                        at: j as u64 * 33333,
                        fps: Some(30),
                    })
                    .unwrap();
                }
                tx.send(Packet {
                    bytes: (0..960)
                        .flat_map(|j| {
                            let sample = if j % 48 < 24 { 4096i16 } else { -4096i16 };
                            let [a, b] = sample.to_le_bytes();
                            [a, b, a, b]
                        })
                        .collect(),
                    at: i as u64 * 20000,
                    fps: None,
                })
                .unwrap();
            }
            drop(tx);
            let status = Status::default();
            save(&dir, mp4, true, rx, &status).with_context(|| format!("{codec:?} mp4={mp4}"))?;
            assert!(status.lock().unwrap().message.starts_with("Uloženo"));
        }
    }
    Ok(())
}
