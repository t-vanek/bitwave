use crate::net::Input;
use anyhow::{Result, bail, ensure};
use cpal::{
    Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, StreamTrait},
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};
use tokio::sync::mpsc::Sender;
use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};
use windows_capture::window::Window;

// 5 ms, 48 kHz stereo i16 fits into a single QUIC datagram.
pub const BYTES: usize = 960;
pub fn record(window: Window, pid: u32, cancel: Arc<AtomicBool>, tx: Sender<Input>) -> Result<()> {
    wasapi::initialize_mta().ok()?;
    let result = record_process(window, pid, &cancel, tx);
    // SAFETY: this dedicated capture thread successfully initialized COM above
    // and record_process has released all COM objects before this call.
    unsafe {
        wasapi::deinitialize();
    }
    result
}
fn record_process(window: Window, pid: u32, cancel: &AtomicBool, tx: Sender<Input>) -> Result<()> {
    let stopped =
        || cancel.load(Ordering::Acquire) || crate::net::media_blocked() || tx.is_closed();
    if stopped() {
        return Ok(());
    }
    ensure!(window.process_id()? == pid && pid != std::process::id());
    let mut client = AudioClient::new_application_loopback_client(pid, true)?;
    let format = WaveFormat::new(16, 16, SampleType::Int, 48000, 2, None);
    client.initialize_client(
        &format,
        Direction::Capture,
        StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: 200_000,
        },
        None,
    )?;
    let event = client.set_get_eventhandle()?;
    let input = client.get_audiocaptureclient()?;
    let mut bytes = VecDeque::with_capacity(16384);
    if stopped() {
        return Ok(());
    }
    client.start_stream()?;
    while !stopped() {
        if event.wait_for_event(100).is_err() {
            continue;
        }
        ensure!(window.process_id()? == pid, "Okno už není dostupné.");
        while !stopped() && input.get_next_packet_size()?.unwrap_or(0) > 0 {
            input.read_from_device_to_deque(&mut bytes)?;
            while bytes.len() >= BYTES && !stopped() {
                let packet = bytes.drain(..BYTES).collect();
                let _ = tx.try_send(Input::Sound(packet));
            }
        }
    }
    client.stop_stream()?;
    Ok(())
}

#[derive(Clone)]
pub struct Track(
    Arc<Mutex<VecDeque<[f32; 2]>>>,
    Arc<std::sync::atomic::AtomicU32>,
    Arc<std::sync::atomic::AtomicU8>,
);

impl Default for Track {
    fn default() -> Self {
        Self(
            Default::default(),
            Default::default(),
            Arc::new(std::sync::atomic::AtomicU8::new(100)),
        )
    }
}

// The voice mixer is separate. Only adapt the window's stereo playout.
// Small drift corrections avoid large queue trims when local video slows.
fn playback_rate(buffered: usize, target: usize) -> u32 {
    let delta = (buffered as i64 - target as i64).clamp(-2400, 2400);
    if delta.abs() <= 480 {
        48000
    } else {
        (48000 + delta / 10) as u32
    }
}
impl Track {
    pub fn volume(&self) -> u8 {
        self.2.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn set_volume(&self, percent: u8) {
        self.2
            .store(percent.min(100), std::sync::atomic::Ordering::Relaxed);
    }
    pub fn align(&self, age: std::time::Duration) -> u32 {
        use std::sync::atomic::Ordering;
        let old = self.1.load(Ordering::Relaxed);
        let old = if old == 0 { 40 } else { old };
        // The local clocks cover only the receiver. Keep at least 30 ms
        // for the capture packet cadence and clamp long video stalls.
        let observed = (age.as_millis().min(75) as u32 + 10).clamp(30, 85);
        let target = old.saturating_add_signed((observed as i32 - old as i32).clamp(-1, 1));
        self.1.store(target, Ordering::Relaxed);
        target
    }
    pub fn clear(&self) {
        self.1.store(0, std::sync::atomic::Ordering::Relaxed);
        self.0.lock().unwrap().clear();
    }
    pub fn push(&self, p: &[u8]) {
        let mut q = self.0.lock().unwrap();
        if q.len() > 7200 {
            let n = q.len() - 2400;
            q.drain(..n);
        }
        q.extend(p.as_chunks::<4>().0.iter().map(|[a, b, c, d]| {
            [
                i16::from_le_bytes([*a, *b]) as f32 / 32768.,
                i16::from_le_bytes([*c, *d]) as f32 / 32768.,
            ]
        }));
    }
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.0.lock().unwrap().len()
    }
    pub fn play(
        &self,
        tap: crate::audio::Tap,
        port: &crate::audio::Port,
        controls: Arc<crate::audio::Controls>,
    ) -> Result<Playback> {
        let device = port.output()?;
        let config = device.default_output_config()?;
        self.clear();
        let (error, errors) = mpsc::channel();
        let stream = match config.sample_format() {
            SampleFormat::F32 => speaker::<f32>,
            SampleFormat::I16 => speaker::<i16>,
            SampleFormat::U16 => speaker::<u16>,
            SampleFormat::I32 => speaker::<i32>,
            _ => bail!("Nepodporovaný formát zvuku."),
        }(&device, &config.into(), self.clone(), error, tap, controls)?;
        stream.play()?;
        Ok(Playback {
            _stream: stream,
            errors,
        })
    }
}
pub struct Playback {
    _stream: Stream,
    pub errors: mpsc::Receiver<String>,
}
fn speaker<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: &StreamConfig,
    track: Track,
    error: mpsc::Sender<String>,
    tap: crate::audio::Tap,
    controls: Arc<crate::audio::Controls>,
) -> Result<Stream> {
    let channels = config.channels as usize;
    let rate = config.sample_rate.0;
    let mut echo = [0f32; 160];
    let (mut filled, mut down) = (0, 0);
    let mut sum = 0.;
    let (mut phase, mut playing, mut value) = (rate, false, [0f32; 2]);
    Ok(device.build_output_stream(
        config,
        move |buf: &mut [T], _| {
            buf.fill(T::EQUILIBRIUM);
            if crate::net::media_blocked() {
                return;
            }
            let Ok(mut q) = track.0.try_lock() else {
                return;
            };
            let target = track.1.load(std::sync::atomic::Ordering::Relaxed) as usize;
            let target = if target == 0 { 1920 } else { target * 48 };
            if !playing && q.len() < target {
                return;
            }
            playing = true;
            let step = playback_rate(q.len(), target);
            let gain = controls.output_gain() * f32::from(track.volume()) / 100.;
            for frame in buf.chunks_exact_mut(channels) {
                while phase >= rate {
                    let Some(next) = q.pop_front() else {
                        playing = false;
                        return;
                    };
                    value = next.map(|sample| sample * gain);
                    // Downmix only the reference used by the local microphone.
                    // Playback and the transmitted application stream stay stereo.
                    sum += (value[0] + value[1]) * 0.5;
                    down += 1;
                    if down == 3 {
                        echo[filled] = sum / 3.;
                        down = 0;
                        sum = 0.;
                        filled += 1;
                        if filled == echo.len() {
                            tap.push(&echo);
                            filled = 0;
                        }
                    }
                    phase -= rate;
                }
                phase += step;
                if channels == 1 {
                    frame[0] = T::from_sample((value[0] + value[1]) * 0.5);
                } else {
                    frame[0] = T::from_sample(value[0]);
                    frame[1] = T::from_sample(value[1]);
                }
            }
        },
        move |e| {
            let _ = error.send(e.to_string());
        },
        None,
    )?)
}

#[test]
fn application_audio_tracks_only_bounded_local_video_delay() {
    use std::time::Duration;
    let track = Track::default();
    assert_eq!(track.align(Duration::from_secs(2)), 41);
    for _ in 0..100 {
        track.align(Duration::from_secs(2));
    }
    assert_eq!(track.align(Duration::from_secs(2)), 85);
    for _ in 0..100 {
        track.align(Duration::ZERO);
    }
    assert_eq!(track.align(Duration::ZERO), 30);
    assert_eq!(playback_rate(2400, 2300), 48000);
    assert_eq!(playback_rate(5000, 2000), 48240);
    assert_eq!(playback_rate(0, 3000), 47760);
    track.clear();
    assert_eq!(track.align(Duration::ZERO), 39);
}
