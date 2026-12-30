use super::*;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};

const LENGTH: usize = 5 * RATE as usize / PACKET;
const DRAIN: usize = 8; // Flush the resampler and the output device's last buffers.

pub(super) struct Replay {
    blocks: Arc<Vec<Pcm>>,
    cursor: Arc<AtomicUsize>,
}
impl Replay {
    pub fn read(&self, out: &mut Block) {
        let index = self.cursor.fetch_add(1, Ordering::Relaxed);
        if let Some(frame) = self.blocks.get(index) {
            for (dst, s) in out.iter_mut().zip(frame) {
                *dst = f32::from(*s) / 32768.;
            }
            playout::limit(out);
        } else {
            out.fill(0.);
        }
    }
}

struct Recording {
    endpoint: Option<String>,
    rx: mpsc::Receiver<Pcm>,
    cancel: mpsc::Sender<()>,
    guard: Option<std::thread::JoinHandle<()>>,
    errors: mpsc::Receiver<String>,
}
impl Recording {
    fn new(mic: Mic, rx: mpsc::Receiver<Pcm>) -> Result<Self> {
        let endpoint = mic.endpoint.clone();
        let (cancel, stop) = mpsc::channel();
        let (report, errors) = mpsc::channel();
        // Own and close the input independently of UI repainting (minimized window).
        let guard = std::thread::Builder::new()
            .name("bitwave-local-test".into())
            .spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(8);
                loop {
                    if let Ok(e) = mic.errors.try_recv() {
                        let _ = report.send(format!("Mikrofon se odpojil. {e}"));
                        break;
                    }
                    if mic.worker.as_ref().is_none_or(|t| t.is_finished()) {
                        break;
                    }
                    if Instant::now() >= deadline {
                        let _ = report.send(
                            "Mikrofon nedodává zvuk. Zkontroluj oprávnění a zařízení.".into(),
                        );
                        break;
                    }
                    if !matches!(
                        stop.recv_timeout(Duration::from_millis(10)),
                        Err(mpsc::RecvTimeoutError::Timeout)
                    ) {
                        break;
                    }
                }
                drop(mic);
            })?;
        Ok(Self {
            endpoint,
            rx,
            cancel,
            guard: Some(guard),
            errors,
        })
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        let _ = self.cancel.send(());
        if let Some(guard) = self.guard.take() {
            let _ = guard.join();
        }
    }
}

#[derive(Default)]
pub struct Trial {
    recording: Option<Recording>,
    playback: Option<(Speaker, Arc<AtomicUsize>, Instant)>,
    clip: Arc<Vec<Pcm>>,
}
impl Trial {
    pub(crate) fn input_id(&self) -> Option<&str> {
        self.recording.as_ref()?.endpoint.as_deref()
    }
    pub(crate) fn output(&self) -> Option<&super::Output> {
        self.playback.as_ref().map(|(speaker, _, _)| &speaker.output)
    }
    pub fn recording(&self) -> bool {
        self.recording.is_some()
    }
    pub fn playing(&self) -> bool {
        self.playback.is_some()
    }
    pub fn active(&self) -> bool {
        self.recording() || self.playing()
    }
    pub fn ready(&self) -> bool {
        !self.active() && !self.clip.is_empty()
    }
    pub fn progress(&self) -> f32 {
        if let Some((_, cursor, _)) = &self.playback {
            return (cursor.load(Ordering::Relaxed) as f32 / self.clip.len() as f32).min(1.);
        }
        self.clip.len() as f32 / LENGTH as f32
    }
    pub fn record(
        &mut self,
        ports: &Routing,
        mixer: Option<&Mixer>,
        controls: Arc<Controls>,
    ) -> Result<()> {
        *self = Self::default();
        ports.speaker.output()?.default_output_config()?;
        let (sink, rx) = mpsc::sync_channel(LENGTH);
        let reference = mixer.map(|m| m.reference.clone()).unwrap_or_default();
        let mic = Mic::open(
            &ports.mic,
            Destination::Local {
                sink,
                remaining: LENGTH,
            },
            reference,
            controls,
        )?;
        self.recording = Some(Recording::new(mic, rx)?);
        Ok(())
    }
    pub fn play(&mut self, port: &Port, controls: Arc<Controls>) -> Result<()> {
        // Never monitor a live microphone through the speakers.
        self.recording = None;
        self.playback = None;
        anyhow::ensure!(!self.clip.is_empty(), "Mikrofon neposkytl žádný zvuk.");
        let cursor = Arc::new(AtomicUsize::new(0));
        let feed = Feed::Local(Replay {
            blocks: self.clip.clone(),
            cursor: cursor.clone(),
        });
        let speaker = Speaker::open(port, feed, controls)?;
        self.playback = Some((speaker, cursor, Instant::now()));
        Ok(())
    }
    pub fn poll(&mut self, port: &Port, controls: Arc<Controls>) -> Result<()> {
        if let Some(r) = &mut self.recording {
            let done = r.guard.as_ref().is_none_or(|g| g.is_finished());
            if let Ok(error) = r.errors.try_recv() {
                *self = Self::default();
                bail!("{error}");
            }
            Arc::make_mut(&mut self.clip).extend(r.rx.try_iter());
            if self.clip.len() == LENGTH {
                self.play(port, controls)?;
            } else if done {
                *self = Self::default();
                bail!("Mikrofon nedodává zvuk. Zkontroluj zařízení a přístup k mikrofonu.");
            }
        }
        if let Some((speaker, cursor, start)) = &self.playback {
            if let Ok(error) = speaker.errors.try_recv() {
                self.playback = None;
                bail!("Přehrávání se zastavilo. {error}");
            }
            if cursor.load(Ordering::Relaxed) >= self.clip.len() + DRAIN {
                self.playback = None;
            } else if start.elapsed() > Duration::from_secs(10) {
                self.playback = None;
                bail!("Výstupní zařízení nereaguje.");
            }
        }
        Ok(())
    }
}

#[test]
fn private_recording_is_bounded_and_replays_received_levels() {
    let (sink, rx) = mpsc::sync_channel(LENGTH);
    let mut local = Destination::Local {
        sink,
        remaining: LENGTH,
    };
    for i in 0..LENGTH {
        assert_eq!(local.deliver([16384; PACKET]), i + 1 < LENGTH);
    }
    assert!(!local.deliver([1000; PACKET]));
    let blocks: Vec<_> = rx.try_iter().collect();
    assert_eq!(blocks.len() * PACKET, 5 * RATE as usize);
    let replay = Replay {
        blocks: Arc::new(blocks),
        cursor: Default::default(),
    };
    let mut out = [0.; PACKET];
    for _ in 0..LENGTH {
        replay.read(&mut out);
        assert_eq!(out, [0.5; PACKET]);
    }
    replay.read(&mut out);
    assert_eq!(out, [0.; PACKET]);
}
#[test]
#[ignore = "requires a Windows output device, plays silence, never opens a microphone"]
fn windows_devices_and_local_playback() -> Result<()> {
    let ports = Routing::default();
    let inputs = List::scan(true, &ports.mic)?;
    let outputs = List::scan(false, &ports.speaker)?;
    println!(
        "{} inputs, {} outputs",
        inputs.ports.len() - 1,
        outputs.ports.len() - 1
    );
    for (input, list) in [(true, &inputs), (false, &outputs)] {
        assert_eq!(list.selected, 0);
        for (i, device) in list.ports.iter().enumerate().skip(1) {
            let bytes = serde_json::to_vec(device)?;
            let restored: Port = serde_json::from_slice(&bytes)?;
            assert_eq!(device, &restored);
            let found = List::scan(input, &restored)?;
            assert!(!found.missing);
            assert_eq!(found.selected, i);
        }
    }
    let c = Arc::new(Controls::default());
    c.volume.store(0, Ordering::Relaxed);
    let mut trial = Trial {
        clip: Arc::new(vec![[0; PACKET]; LENGTH]),
        ..Default::default()
    };
    trial.play(&ports.speaker, c.clone())?;
    let now = Instant::now();
    while trial.active() {
        trial.poll(&ports.speaker, c.clone())?;
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(trial.ready());
    println!(
        "5 second test finished in {:.2}s",
        now.elapsed().as_secs_f32()
    );
    assert!(now.elapsed().as_secs_f32() > 4.5);
    let mut call = Call::listen(Mixer::default(), c.clone(), &ports.speaker)?;
    assert!(!call.mic());
    let selected = outputs
        .ports
        .iter()
        .skip(1)
        .find(|p| outputs.ports[0].label().ends_with(p.label()))
        .unwrap_or(&ports.speaker);
    call.switch_output(selected)?;
    let track = crate::app_sound::Track::default();
    let playback = track.play(Tap::default(), selected, c)?;
    std::thread::sleep(Duration::from_millis(160));
    assert!(call.error().is_none() && playback.errors.try_recv().is_err());
    Ok(())
}
