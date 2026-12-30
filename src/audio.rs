use crate::{
    net::{Input, VOICE_BYTES},
    room::Id,
};
use anyhow::{Context, Result, bail};
mod devices;
mod drift;
pub use drift::{Ambient, Background, Soundscape};
mod trial;
use cpal::{
    Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
pub use devices::{List, Port, Routing};
pub(crate) use devices::{Output, OutputKind};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::Sender;
pub use trial::Trial;

const RATE: u32 = 48_000;
const PACKET: usize = VOICE_BYTES / 2;
const _: () = assert!(PACKET == RATE as usize / 50);
pub(crate) mod opus;

mod balance;
mod health;
pub use balance::{MixSettings, Placement};
pub use health::MicIssue;
mod controls;
mod dsp;
mod playout;
#[cfg(test)]
mod tests;
use controls::Reference;
pub use controls::{Controls, Noise, RoomAudio, Settings, Tap};
use dsp::{Converter, Processor};
use playout::{Block, Channels, Stereo};
use std::sync::atomic::{AtomicBool, Ordering};

type Pending = VecDeque<(Id, Option<u16>, Block)>;
const MAX_PENDING: usize = crate::room::CAPACITY * 8;
#[derive(Default)]
struct Inbox {
    streams: BTreeMap<Id, Arc<Mutex<opus::Stream>>>,
    legacy: BTreeMap<Id, Converter>,
    profiles: BTreeMap<Id, balance::Tag>,
    temporary: BTreeMap<balance::Tag, Placement>,
    speakers: BTreeSet<Id>,
    queued: Pending,
}
/// Session-local attenuation, independent of the output device and microphone.
pub(crate) struct Fader(std::sync::atomic::AtomicU8);
impl Default for Fader {
    fn default() -> Self {
        Self(std::sync::atomic::AtomicU8::new(100))
    }
}
impl Fader {
    pub fn percent(&self) -> u8 {
        self.0.load(Ordering::Relaxed)
    }
    pub fn set(&self, value: u8) {
        self.0.store(value.min(100), Ordering::Relaxed);
    }
    fn gain(&self) -> f32 {
        f32::from(self.percent()) / 100.
    }
}

#[derive(Clone, Default)]
pub struct Mixer {
    pub(crate) voices: Arc<Fader>,
    pub ambient: Arc<Ambient>,
    levels: Arc<Mutex<BTreeMap<Id, (Instant, f32)>>>,
    sources: Arc<Mutex<Inbox>>,
    reference: Reference,
}
impl Mixer {
    pub(crate) fn diagnostics(&self) -> Vec<(Id, Option<opus::Stats>)> {
        let Ok(inbox) = self.sources.try_lock() else {
            return Vec::new();
        };
        inbox
            .speakers
            .iter()
            .filter_map(|&id| {
                let stats = match inbox.streams.get(&id) {
                    Some(s) => Some(s.try_lock().ok()?.stats()),
                    None => None,
                };
                Some((id, stats))
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn stats(&self, id: Id) -> Option<opus::Stats> {
        let stream = self.sources.try_lock().ok()?.streams.get(&id)?.clone();
        Some(stream.try_lock().ok()?.stats())
    }

    pub(crate) fn push_opus(&self, id: Id, seq: u16, data: Vec<u8>) {
        let now = Instant::now();
        let mut inbox = self.sources.lock().unwrap();
        if inbox.speakers.len() >= crate::room::CAPACITY && !inbox.speakers.contains(&id) {
            return;
        }
        if let Some(stream) = inbox.streams.get(&id).cloned() {
            drop(inbox);
            stream.lock().unwrap().push(seq, data, now);
        } else if let Some(mut stream) = opus::Stream::new(opus::VOICE)
            && stream.push(seq, data, now)
        {
            inbox.queued.retain(|p| p.0 != id);
            inbox.legacy.remove(&id);
            inbox.speakers.insert(id);
            inbox.streams.insert(id, Arc::new(Mutex::new(stream)));
        }
    }

    pub(crate) fn push_legacy(&self, id: Id, seq: Option<u16>, pcm: &[u8]) {
        if pcm.len() != opus::LEGACY {
            return;
        }
        let mut inbox = self.sources.lock().unwrap();
        if inbox.streams.contains_key(&id)
            || (inbox.legacy.len() >= crate::room::CAPACITY && !inbox.legacy.contains_key(&id))
        {
            return;
        }
        if let std::collections::btree_map::Entry::Vacant(slot) = inbox.legacy.entry(id) {
            let Ok(converter) = Converter::new(16_000, RATE) else {
                return;
            };
            slot.insert(converter);
        }
        let mut input = [0.; opus::LEGACY / 2];
        for (x, b) in input.iter_mut().zip(pcm.as_chunks::<2>().0) {
            *x = f32::from(i16::from_le_bytes(*b)) / 32768.;
        }
        let mut block = [0.; PACKET];
        if inbox
            .legacy
            .get_mut(&id)
            .unwrap()
            .process(&input, &mut block)
            != (input.len(), PACKET)
        {
            return;
        }
        drop(inbox);
        self.enqueue(id, seq, block);
    }
    // Voice PCM after input processing, never microphone state or shared application audio.
    pub fn observe(&self, id: Id, pcm: &[u8]) {
        if pcm.len() != VOICE_BYTES {
            return;
        }
        let power = pcm
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| {
                let x = f32::from(i16::from_le_bytes(*b)) / 32768.;
                x * x
            })
            .sum::<f32>()
            / PACKET as f32;
        self.note_level(id, power.sqrt());
    }
    fn note_level(&self, id: Id, rms: f32) {
        if rms < 0.010 {
            return;
        }
        self.ambient.speech();
        let now = Instant::now();
        let Ok(mut levels) = self.levels.try_lock() else {
            return;
        };
        levels.retain(|_, (t, _)| now.saturating_duration_since(*t) < Duration::from_millis(300));
        if levels.len() < crate::room::CAPACITY || levels.contains_key(&id) {
            let previous = levels.get(&id).map_or(0., |(_, x)| *x * 0.75);
            levels.insert(id, (now, (rms * 8.).clamp(0.25, 1.).max(previous)));
        }
    }
    pub fn activity(&self, id: Id) -> f32 {
        self.levels
            .lock()
            .unwrap()
            .get(&id)
            .map_or(0., |(t, volume)| {
                volume * ((0.26 - t.elapsed().as_secs_f32()) / 0.16).clamp(0., 1.)
            })
    }
    #[cfg(test)]
    pub fn push(&self, id: Id, seq: Option<u16>, pcm: &[u8]) {
        if pcm.len() != VOICE_BYTES {
            return;
        }
        let mut block = [0.; PACKET];
        for (v, b) in block.iter_mut().zip(pcm.as_chunks::<2>().0) {
            *v = i16::from_le_bytes(*b) as f32 / 32768.;
        }
        self.enqueue(id, seq, block);
    }
    fn enqueue(&self, id: Id, seq: Option<u16>, block: Block) {
        self.note_level(
            id,
            (block.iter().map(|x| x * x).sum::<f32>() / PACKET as f32).sqrt(),
        );
        let mut sources = self.sources.lock().unwrap();
        if sources.speakers.len() < crate::room::CAPACITY || sources.speakers.contains(&id) {
            sources.speakers.insert(id);
            if sources.queued.len() >= MAX_PENDING {
                sources.queued.pop_front();
            }
            sources.queued.push_back((id, seq, block));
        }
    }
    pub(crate) fn bind(&self, id: Id, profile: &[u8; 32]) {
        let tag = balance::tag(profile);
        let mut inbox = self.sources.lock().unwrap();
        if inbox.profiles.insert(id, tag) != Some(tag) {
            inbox.remove(id);
            drop(inbox);
            self.levels.lock().unwrap().remove(&id);
        }
    }
    pub fn temporary(&self, profile: &[u8; 32]) -> Option<Placement> {
        self.sources
            .lock()
            .unwrap()
            .temporary
            .get(&balance::tag(profile))
            .copied()
    }
    pub fn set_temporary(&self, profile: &[u8; 32], value: Placement) {
        self.sources
            .lock()
            .unwrap()
            .temporary
            .insert(balance::tag(profile), value.valid());
    }
    fn render(
        &self,
        local: &mut Channels,
        pending: &mut Pending,
        dst: &mut Stereo,
        controls: &Controls,
        stereo: bool,
    ) {
        // Snapshot the settings of just the active peers. On contention the
        // device keeps playing the buffered frames with their previous gains.
        if let Ok(mut inbox) = self.sources.try_lock()
            && let Ok(settings) = controls.mix.try_lock()
        {
            local.retain(|id, ch| {
                inbox.speakers.contains(id) && ch.profile == inbox.profiles.get(id).copied()
            });
            for id in &inbox.speakers {
                let profile = inbox.profiles.get(id).copied();
                let ch = local.entry(*id).or_default();
                ch.stream = inbox.streams.get(id).cloned();
                ch.profile = profile;
                ch.voice.placement = profile
                    .map(|tag| {
                        inbox
                            .temporary
                            .get(&tag)
                            .copied()
                            .unwrap_or_else(|| settings.lookup(&tag))
                    })
                    .unwrap_or_default();
                (ch.voice.automatic, ch.voice.spatial) =
                    controls.mix_modes(settings.automatic, settings.spatial);
            }
            std::mem::swap(pending, &mut inbox.queued);
        }
        for (id, seq, data) in pending.drain(..) {
            if let Some(ch) = local.get_mut(&id) {
                ch.push(seq, data);
            }
        }
        playout::mix(local, dst, stereo);
        for (id, ch) in local {
            if let Some(level) = ch.level() {
                self.note_level(*id, level);
            }
        }
    }
    pub(crate) fn clear(&self) {
        self.levels.lock().unwrap().clear();
        let mut inbox = self.sources.lock().unwrap();
        inbox.speakers.clear();
        inbox.streams.clear();
        inbox.legacy.clear();
        inbox.queued.clear();
        drop(inbox);
        self.reference.reset();
    }
    pub fn forget_peer(&self, id: Id) {
        self.levels.lock().unwrap().remove(&id);
        let mut inbox = self.sources.lock().unwrap();
        inbox.profiles.remove(&id);
        inbox.remove(id);
    }
    pub(crate) fn stop_speaker(&self, id: Id) {
        self.sources.lock().unwrap().remove(id);
        self.levels.lock().unwrap().remove(&id);
    }
    pub fn app_tap(&self) -> Tap {
        self.reference.app.clone()
    }
    #[cfg(test)]
    pub fn first(&self, id: Id) -> Option<f32> {
        let inbox = self.sources.lock().unwrap();
        if let Some(stream) = inbox.streams.get(&id) {
            return stream.lock().unwrap().test_peak();
        }
        inbox
            .queued
            .iter()
            .find(|p| p.0 == id)
            .map(|p| p.2.iter().copied().map(f32::abs).fold(0., f32::max))
    }
}

impl Inbox {
    fn remove(&mut self, id: Id) {
        self.streams.remove(&id);
        self.legacy.remove(&id);
        self.speakers.remove(&id);
        self.queued.retain(|(who, _, _)| *who != id);
    }
}

struct Mic {
    endpoint: Option<String>,
    stream: Stream,
    errors: mpsc::Receiver<String>,
    stopped: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
    controls: Arc<Controls>,
}
impl Drop for Mic {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.controls.level.store(0, Ordering::Relaxed);
    }
}
pub struct Call {
    started: Instant,
    speaker: Speaker,
    input: Option<Mic>,
    interrupted_mic: bool,
    controls: Arc<Controls>,
    mixer: Mixer,
}
impl Call {
    pub(crate) fn output(&self) -> &Output {
        &self.speaker.output
    }
    pub(crate) fn input_id(&self) -> Option<&str> {
        self.input.as_ref()?.endpoint.as_deref()
    }

    pub fn listen(mixer: Mixer, controls: Arc<Controls>, port: &Port) -> Result<Self> {
        {
            // Profile bindings arrive during the handshake, before joining a call.
            let mut inbox = mixer.sources.lock().unwrap();
            inbox.speakers.clear();
            inbox.streams.clear();
            inbox.legacy.clear();
            inbox.queued = VecDeque::with_capacity(MAX_PENDING);
        }
        let speaker = Speaker::open(port, Feed::Room(mixer.clone()), controls.clone())?;
        Ok(Self {
            started: Instant::now(),
            speaker,
            input: None,
            interrupted_mic: false,
            controls,
            mixer,
        })
    }
    pub fn switch_output(&mut self, port: &Port) -> Result<()> {
        self.speaker = Speaker::open(port, Feed::Room(self.mixer.clone()), self.controls.clone())?;
        Ok(())
    }
    pub fn error(&self) -> Option<String> {
        self.output_error().or_else(|| self.input_error())
    }
    pub(crate) fn output_error(&self) -> Option<String> {
        self.speaker.errors.try_recv().ok()
    }
    pub(crate) fn input_error(&self) -> Option<String> {
        self.input.as_ref()?.errors.try_recv().ok()
    }
    pub fn mic(&self) -> bool {
        self.input.is_some()
    }
    // The timer belongs to the audio session, even when the room is parked,
    // the output device changes or the network connection is being restored.
    pub(crate) fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }
    // Closing the native window gates all media. Its worker may already
    // have exited or may still be waiting for the next input block. Dropping
    // Mic joins it before a replacement can touch the same recording device.
    // The intent lives only on this call, never on a room or global shortcut.
    pub(crate) fn suspend_microphone(&mut self) {
        self.interrupted_mic = self.input.take().is_some();
    }
    pub(crate) fn take_interrupted_mic(&mut self) -> bool {
        std::mem::take(&mut self.interrupted_mic)
    }
    pub fn mute(&mut self) {
        self.interrupted_mic = false;
        self.input = None;
    }
    pub fn enable(&mut self, tx: Sender<Input>, port: &Port, hold: Option<u32>) -> Result<()> {
        self.mute();
        self.input = Some(Mic::open(
            port,
            Destination::Room(tx, hold),
            self.mixer.reference.clone(),
            self.controls.clone(),
        )?);
        Ok(())
    }
    pub fn retain(&self, keep: impl Fn(Id) -> bool) {
        let mut inbox = self.mixer.sources.lock().unwrap();
        inbox.speakers.retain(|id| keep(*id));
        inbox.streams.retain(|id, _| keep(*id));
        inbox.legacy.retain(|id, _| keep(*id));
        inbox.queued.retain(|(id, _, _)| keep(*id));
    }
}

type Pcm = [i16; PACKET];
enum Destination {
    Room(Sender<Input>, Option<u32>),
    Local {
        sink: mpsc::SyncSender<Pcm>,
        remaining: usize,
    },
}
impl Destination {
    fn deliver(&mut self, output: Pcm) -> bool {
        self.deliver_if_held(output, |code| {
            unsafe extern "C" {
                fn wr_held(code: u32) -> i32;
            }
            unsafe { wr_held(code) != 0 }
        })
    }
    fn deliver_if_held(&mut self, output: Pcm, is_down: impl FnOnce(u32) -> bool) -> bool {
        match self {
            Self::Room(tx, hold) => {
                // UI timers can be delayed by a busy or hidden window. Check
                // the held chord again on the worker before every voice packet.
                if let Some(code) = *hold
                    && !is_down(code)
                {
                    return false;
                }
                let pcm = output.into_iter().flat_map(i16::to_le_bytes).collect();
                !matches!(
                    tx.try_send(Input::Voice(pcm)),
                    Err(tokio::sync::mpsc::error::TrySendError::Closed(_))
                )
            }
            Self::Local { sink, remaining } => {
                if *remaining == 0 || sink.try_send(output).is_err() {
                    return false;
                }
                *remaining -= 1;
                *remaining != 0
            }
        }
    }
}

impl Mic {
    fn open(
        port: &Port,
        dest: Destination,
        reference: Reference,
        controls: Arc<Controls>,
    ) -> Result<Self> {
        if crate::net::media_blocked() {
            bail!("Mikrofon je při uzamčení nedostupný.");
        }
        let device = port.input()?;
        let config = device.default_input_config()?;
        let mic = match config.sample_format() {
            SampleFormat::F32 => input::<f32>,
            SampleFormat::I16 => input::<i16>,
            SampleFormat::U16 => input::<u16>,
            SampleFormat::I32 => input::<i32>,
            _ => bail!("Nepodporovaný formát mikrofonu."),
        }(&device, &config.into(), dest, reference, controls)?;
        mic.stream.play()?;
        Ok(mic)
    }
}
enum Feed {
    Drift(Arc<Ambient>, mpsc::Receiver<Arc<Ambient>>),
    Room(Mixer),
    Local(trial::Replay),
}
impl Feed {
    fn fill_block(
        &mut self,
        sources: &mut Channels,
        pending: &mut Pending,
        src: &mut Stereo,
        controls: &Controls,
        stereo: bool,
    ) {
        match self {
            Feed::Room(mixer) => mixer.render(sources, pending, src, controls, stereo),
            Feed::Local(replay) => {
                replay.read(&mut src[0]);
                src[1] = src[0];
            }
            Feed::Drift(active, changes) => {
                if let Ok(next) = changes.try_recv() {
                    *active = next;
                }
                src.fill([0.; PACKET]);
            }
        }
        let bus = match self {
            Feed::Room(mixer) => Some(&mixer.ambient),
            Feed::Drift(bus, _) => Some(&*bus),
            Feed::Local(_) => None,
        };
        let mut bed = [0.; PACKET];
        if let Some(bus) = bus
            && let Ok(mut ambience) = controls.ambience.try_lock()
        {
            ambience.mix(&mut bed, bus, controls.silent() || controls.waiting_for_output());
        }
        let gain = controls.output_gain() * match self {
            Feed::Room(mixer) => mixer.voices.gain(),
            _ => 1.,
        };
        for channel in src.iter_mut() {
            for (s, bg) in channel.iter_mut().zip(&bed) {
                *s = (*s * gain + bg).clamp(-0.99, 0.99);
            }
        }
        if let Feed::Room(mixer) = self {
            let reference: Block = std::array::from_fn(|i| (src[0][i] + src[1][i]) * 0.5);
            mixer.reference.voices.push(&reference);
        }
    }
}
struct Speaker {
    output: Output,
    _stream: Stream,
    errors: mpsc::Receiver<String>,
}
impl Speaker {
    fn open(port: &Port, source: Feed, controls: Arc<Controls>) -> Result<Self> {
        let device = port.output()?;
        let config = device.default_output_config()?;
        let (error, errors) = mpsc::channel();
        let stream = match config.sample_format() {
            SampleFormat::F32 => output::<f32>,
            SampleFormat::I16 => output::<i16>,
            SampleFormat::U16 => output::<u16>,
            SampleFormat::I32 => output::<i32>,
            _ => bail!("Nepodporovaný formát reproduktorů."),
        }(&device, &config.into(), source, error, controls)?;
        stream.play()?;
        Ok(Self {
            output: Output::new(&device),
            _stream: stream,
            errors,
        })
    }
}

fn output<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: &StreamConfig,
    mut source: Feed,
    errors: mpsc::Sender<String>,
    controls: Arc<Controls>,
) -> Result<Stream> {
    let channels = config.channels as usize;
    let mut left = Converter::new(RATE, config.sample_rate.0)?;
    let mut right = (channels > 1)
        .then(|| Converter::new(RATE, config.sample_rate.0))
        .transpose()?;
    let mut sources = Channels::new();
    let mut pending = VecDeque::with_capacity(MAX_PENDING);
    let mut src = [[0.; PACKET]; 2];
    let mut index = PACKET;
    let mut converted = [0.; 512];
    let mut other = [0.; 512];
    Ok(device.build_output_stream(
        config,
        move |buf: &mut [T], _| {
            if crate::net::media_blocked() {
                buf.fill(T::EQUILIBRIUM);
                return;
            }
            let mut frames = buf.chunks_exact_mut(channels);
            while frames.len() > 0 {
                if index == PACKET {
                    source.fill_block(
                        &mut sources,
                        &mut pending,
                        &mut src,
                        &controls,
                        channels > 1,
                    );
                    index = 0;
                }
                let n = converted.len().min(frames.len());
                let (used, ready) = left.process(&src[0][index..], &mut converted[..n]);
                // Both resamplers run on the same clock, including while centred.
                let mismatch = right
                    .as_mut()
                    .is_some_and(|r| r.process(&src[1][index..], &mut other[..n]) != (used, ready));
                if mismatch || used + ready == 0 {
                    for f in frames {
                        f.fill(T::EQUILIBRIUM);
                    }
                    break;
                }
                index += used;
                for (i, dst) in frames.by_ref().take(ready).enumerate() {
                    dst[0] = T::from_sample(converted[i].clamp(-0.99, 0.99));
                    if channels > 1 {
                        dst[1] = T::from_sample(other[i].clamp(-0.99, 0.99));
                        dst[2..].fill(T::EQUILIBRIUM);
                    }
                }
            }
        },
        move |e| {
            let _ = errors.send(e.to_string());
        },
        None,
    )?)
}

fn input<T: SizedSample>(
    device: &Device,
    config: &StreamConfig,
    mut dest: Destination,
    reference: Reference,
    controls: Arc<Controls>,
) -> Result<Mic>
where
    f32: FromSample<T>,
{
    let channels = config.channels as usize;
    let mut converter = Converter::new(config.sample_rate.0, RATE)?;
    let mut processor = Processor::new()?;
    let (errors, status) = mpsc::channel();
    let (to_worker, from_device) = mpsc::sync_channel::<(Block, bool, bool)>(3);
    let mut clipped = 0usize;
    let mut invalid = false;
    *controls.health.lock().unwrap() = MicIssue::Ok;
    let stopped = Arc::new(AtomicBool::new(false));
    let stop = stopped.clone();
    let options = controls.clone();
    let mut block = [0.; PACKET];
    let mut fill = 0;
    let mut mono = [0.; 256];
    // Resampling may consume only part of this device chunk at the end of a
    // packet. Attribute input faults to the same packet as the consumed audio.
    let mut flags = [(false, false); 256];
    let stream = device.build_input_stream(
        config,
        move |buf: &[T], _| {
            if crate::net::media_blocked() {
                return;
            }
            for piece in buf.chunks(channels * mono.len()) {
                let n = piece.len() / channels;
                for ((dst, flag), frame) in mono
                    .iter_mut()
                    .zip(&mut flags)
                    .zip(piece.chunks_exact(channels))
                {
                    let mut sum = 0.;
                    let mut peak = false;
                    let mut bad = false;
                    for &value in frame {
                        let sample = value.to_sample::<f32>();
                        if sample.is_finite() {
                            sum += sample.clamp(-1., 1.);
                            peak |= sample.abs() >= 0.999;
                        } else {
                            bad = true;
                        }
                    }
                    *flag = (peak, bad);
                    *dst = sum / channels as f32;
                }
                let mut cursor = 0;
                while cursor < n {
                    let (used, ready) = converter.process(&mono[cursor..n], &mut block[fill..]);
                    if used + ready == 0 {
                        return;
                    }
                    for &(peak, bad) in &flags[cursor..cursor + used] {
                        clipped += usize::from(peak);
                        invalid |= bad;
                    }
                    cursor += used;
                    fill += ready;
                    if fill == PACKET {
                        let _ = to_worker.try_send((block, clipped >= 3, invalid));
                        clipped = 0;
                        invalid = false;
                        fill = 0;
                    }
                }
            }
        },
        move |e| {
            let _ = errors.send(e.to_string());
        },
        None,
    )?;
    reference.reset();
    let worker = std::thread::Builder::new()
        .name("bitwave-mic".into())
        .spawn(move || {
            let mut health = health::Detector::default();
            let local_test = matches!(dest, Destination::Local { .. });
            let mut result = MicIssue::Ok;
            while !stop.load(Ordering::Acquire) && !crate::net::media_blocked() {
                let (input, clipped, invalid) =
                    match from_device.recv_timeout(std::time::Duration::from_millis(10)) {
                        Ok(block) => block,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(_) => continue,
                    };
                let gain = options.input_gain();
                let issue = health.observe(&input, clipped, invalid, gain);
                result = if local_test {
                    result.during_test(issue)
                } else {
                    issue
                };
                *options.health.lock().unwrap() = result;
                let output = processor.with_gain(input, &reference.read(), options.filters(), gain);
                let level = output
                    .iter()
                    .map(|s| s.unsigned_abs())
                    .max()
                    .unwrap_or_default();
                options
                    .level
                    .store((level as u32 * 100 / 32768) as u8, Ordering::Relaxed);
                if stop.load(Ordering::Acquire) || crate::net::media_blocked() {
                    break;
                }
                if !dest.deliver(output) {
                    break;
                }
            }
        })?;
    Ok(Mic {
        endpoint: devices::endpoint(device),
        stream,
        errors: status,
        stopped,
        worker: Some(worker),
        controls,
    })
}
