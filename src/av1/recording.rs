use super::{Handle, api};
use crate::video::VideoCodec;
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
type Status = Arc<Mutex<String>>;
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
                *status.lock().unwrap() = format!("Nahrávám do {}", path.display());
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
            path.display()
        );
    }
    if let Some(mut s) = current {
        s.finish()?;
        *status.lock().unwrap() = format!("Uloženo · {} (částí {part})", path.display());
    } else {
        *status.lock().unwrap() = "Bez obrazu se záznam neuložil.".into();
    }
    Ok(())
}

#[derive(Default)]
struct State {
    tx: Option<SyncSender<Packet>>,
    worker: Option<JoinHandle<()>>,
    status: Status,
    overflow: bool,
}
pub struct Recording {
    sound: bool,
    key: AtomicBool,
    state: Mutex<State>,
}
impl Recording {
    pub fn new(sound: bool) -> Self {
        Self {
            sound,
            key: AtomicBool::new(false),
            state: Mutex::default(),
        }
    }
    pub fn start(&self, mp4: bool) {
        let mut state = self.state.lock().unwrap();
        if state.worker.as_ref().is_some_and(|w| !w.is_finished()) {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(32);
        let sound = self.sound;
        let status = Arc::new(Mutex::new("Čekám na první snímek…".to_string()));
        let msg = status.clone();
        let worker = thread::Builder::new()
            .name("recording".into())
            .spawn(move || {
                let result = std::env::var_os("USERPROFILE")
                    .context("Chybí složka uživatele.")
                    .and_then(|home| {
                        save(
                            &PathBuf::from(home).join("Videos/BitWave"),
                            mp4,
                            sound,
                            rx,
                            &msg,
                        )
                    });
                if let Err(e) = result {
                    *msg.lock().unwrap() = format!("Nahrávání selhalo · {e}");
                }
            });
        match worker {
            Ok(w) => {
                *state = State {
                    tx: Some(tx),
                    worker: Some(w),
                    status,
                    overflow: false,
                };
                self.key.store(true, Ordering::Release);
            }
            Err(e) => *state.status.lock().unwrap() = e.to_string(),
        }
    }
    pub fn take_key(&self) -> bool {
        self.key.swap(false, Ordering::AcqRel)
    }
    pub fn stop(&self) {
        self.state.lock().unwrap().tx.take();
    }
    pub fn active(&self) -> bool {
        let s = self.state.lock().unwrap();
        s.tx.is_some() && s.worker.as_ref().is_some_and(|w| !w.is_finished())
    }
    pub fn status(&self) -> (bool, String) {
        let s = self.state.lock().unwrap();
        let pending = s.worker.as_ref().is_some_and(|w| !w.is_finished()) && s.tx.is_none();
        let mut text = s.status.lock().unwrap().clone();
        if s.overflow {
            text = format!("Nahrávání zastaveno kvůli pomalému zápisu. {text}");
        }
        (pending, text)
    }
    fn enqueue(&self, data: &[u8], at: u64, fps: Option<u32>) {
        let mut s = self.state.lock().unwrap();
        if let Some(tx) = &s.tx
            && let Err(err) = tx.try_send(Packet {
                bytes: data.to_vec(),
                at,
                fps,
            })
        {
            s.tx = None;
            s.overflow = matches!(err, mpsc::TrySendError::Full(_));
        }
    }
    pub fn video(&self, data: &[u8], fps: u32, at: u64) {
        if !data.is_empty() {
            self.enqueue(data, at, Some(fps));
        }
    }
    pub fn audio(&self, data: &[u8], at: u64) {
        if self.sound {
            self.enqueue(data, at, None);
        }
    }
}
impl Recording {
    // Share may be dropped before the capture threads release their Arcs.
    // Wait for the trailer before allowing the application to exit.
    pub fn finish(&self) {
        let worker = {
            let mut s = self.state.lock().unwrap();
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
fn recording_queue_stops_on_overflow() {
    let rec = Recording::new(false);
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
            assert!(status.lock().unwrap().starts_with("Uloženo"));
        }
    }
    Ok(())
}
