use super::PACKET;
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
    },
};

#[derive(Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Debug)]
pub enum Noise {
    Off,
    Mild,
    #[default]
    Normal,
    Strong,
    #[serde(rename = "RNNoise")]
    Neural,
}
impl Noise {
    pub fn db(self) -> i32 {
        match self {
            // RNNoise replaces Speex's noise reduction. Keep its residual
            // echo suppression available when cancellation is enabled.
            Self::Off | Self::Neural => 0,
            Self::Mild => -8,
            Self::Normal => -15,
            Self::Strong => -24,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Debug)]
pub struct Settings {
    pub echo: bool,
    pub peaks: bool,
    pub noise: Noise,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            echo: true,
            peaks: true,
            noise: Noise::Normal,
        }
    }
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct RoomAudio {
    pub volume: Option<u8>,
    pub microphone: Option<u8>,
    pub noise: Option<Noise>,
    pub echo: Option<bool>,
    pub peaks: Option<bool>,
    pub spatial: Option<bool>,
    pub automatic: Option<bool>,
    pub ptt: Option<bool>,
}

pub struct Controls {
    // Separate from the editable global values. Device callbacks never take a new lock.
    room_output: AtomicU8,
    room_input: AtomicU8,
    room_mix: AtomicU8,
    room_filters: AtomicU8,
    // Shared only by local output callbacks so a device/call change keeps the fade.
    pub(super) ambience: Mutex<super::drift::Loop>,
    pub(crate) mix: Mutex<super::MixSettings>,
    pub(crate) health: Mutex<super::MicIssue>,
    silent: std::sync::atomic::AtomicBool,
    waiting_for_output: std::sync::atomic::AtomicBool,
    flags: AtomicU8,
    pub level: AtomicU8,
    pub microphone: AtomicU8,
    pub volume: AtomicU8,
}
impl Default for Controls {
    fn default() -> Self {
        Self {
            room_output: AtomicU8::new(u8::MAX),
            room_input: AtomicU8::new(u8::MAX),
            room_mix: AtomicU8::new(0),
            room_filters: AtomicU8::new(u8::MAX),
            ambience: Default::default(),
            health: Mutex::default(),
            mix: Mutex::default(),
            silent: Default::default(),
            waiting_for_output: Default::default(),
            flags: AtomicU8::new(0),
            level: AtomicU8::new(0),
            microphone: AtomicU8::new(100),
            volume: AtomicU8::new(100),
        }
    }
}
impl Controls {
    pub fn reset_ambience(&self) {
        *self.ambience.lock().unwrap() = Default::default();
    }
    pub fn silent(&self) -> bool {
        self.silent.load(Ordering::Relaxed)
    }
    pub fn set_silent(&self, mute: bool) {
        self.silent.store(mute, Ordering::Relaxed);
    }
    // Keep an unavailable route separate from the user's mute switch.
    pub(crate) fn wait_for_output(&self, waiting: bool) {
        self.waiting_for_output.store(waiting, Ordering::Release);
    }
    pub(crate) fn waiting_for_output(&self) -> bool {
        self.waiting_for_output.load(Ordering::Acquire)
    }
    pub(crate) fn apply_room(&self, room: RoomAudio) {
        let store = |value: &AtomicU8, next| {
            if value.load(Ordering::Relaxed) != next {
                value.store(next, Ordering::Relaxed);
            }
        };
        store(&self.room_input, room.microphone.unwrap_or(u8::MAX));
        store(&self.room_output, room.volume.unwrap_or(u8::MAX));
        let flag = |x: Option<bool>| x.map_or(0, |v| 1 + u8::from(v));
        store(
            &self.room_mix,
            flag(room.automatic) | flag(room.spatial) << 2,
        );
        let base = self.get();
        let filters = Settings {
            noise: room.noise.unwrap_or(base.noise),
            echo: room.echo.unwrap_or(base.echo),
            peaks: room.peaks.unwrap_or(base.peaks),
        };
        store(
            &self.room_filters,
            if filters == base {
                u8::MAX
            } else {
                Self::pack(filters)
            },
        );
    }
    pub(super) fn mix_modes(&self, automatic: bool, spatial: bool) -> (bool, bool) {
        let bits = self.room_mix.load(Ordering::Relaxed);
        let pick = |bits: u8, base| match bits & 3 {
            1 => false,
            2 => true,
            _ => base,
        };
        (pick(bits, automatic), pick(bits >> 2, spatial))
    }
    pub(crate) fn filters(&self) -> Settings {
        match self.room_filters.load(Ordering::Relaxed) {
            u8::MAX => self.get(),
            n => Self::unpack(n),
        }
    }
    fn gain(local: &AtomicU8, global: &AtomicU8) -> u8 {
        match local.load(Ordering::Relaxed) {
            u8::MAX => global.load(Ordering::Relaxed),
            n => n,
        }
    }
    pub fn output_gain(&self) -> f32 {
        if self.silent() || self.waiting_for_output() {
            return 0.;
        }
        f32::from(Self::gain(&self.room_output, &self.volume).min(100)) / 100.
    }
    pub(super) fn input_gain(&self) -> f32 {
        f32::from(Self::gain(&self.room_input, &self.microphone).min(200)) / 100.
    }
    pub fn set(&self, s: Settings) {
        self.flags.store(Self::pack(s), Ordering::Relaxed);
    }
    fn pack(s: Settings) -> u8 {
        let noise = match s.noise {
            Noise::Normal => 0,
            Noise::Off => 1,
            Noise::Mild => 2,
            Noise::Strong => 3,
            Noise::Neural => 4,
        };
        noise | (u8::from(!s.echo) << 3) | (u8::from(!s.peaks) << 4)
    }
    pub fn get(&self) -> Settings {
        Self::unpack(self.flags.load(Ordering::Relaxed))
    }
    fn unpack(flags: u8) -> Settings {
        Settings {
            noise: match flags & 7 {
                0 => Noise::Normal,
                1 => Noise::Off,
                2 => Noise::Mild,
                3 => Noise::Strong,
                _ => Noise::Neural,
            },
            echo: flags & 8 == 0,
            peaks: flags & 16 == 0,
        }
    }
}

// One reference queue per output stream. The playback callback never waits
// on the microphone. Bound stale audio even while muted or not in a call.
#[derive(Clone, Default)]
pub struct Tap(Arc<Mutex<VecDeque<f32>>>);
impl Tap {
    pub fn push(&self, pcm: &[f32]) {
        if let Ok(mut q) = self.0.try_lock() {
            if q.capacity() < PACKET * 5 {
                q.reserve(PACKET * 5);
            }
            q.extend(pcm);
            let discard = q.len().saturating_sub(PACKET * 4);
            q.drain(..discard);
        }
    }
    fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
    fn add(&self, dst: &mut [f32; PACKET]) {
        let mut q = self.0.lock().unwrap();
        // Keep at most one spare frame. Playback callbacks often arrive in
        // 10 ms chunks while microphone processing consumes 20 ms frames.
        let skip = q.len().saturating_sub(PACKET * 2);
        q.drain(..skip);
        let take = q.len().min(PACKET);
        for (x, v) in dst[PACKET - take..].iter_mut().zip(q.drain(..take)) {
            *x += v;
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Reference {
    pub voices: Tap,
    pub app: Tap,
}
impl Reference {
    pub fn reset(&self) {
        self.voices.clear();
        self.app.clear();
    }
    pub fn read(&self) -> [i16; PACKET] {
        let mut sum = [0.; PACKET];
        self.voices.add(&mut sum);
        self.app.add(&mut sum);
        sum.map(|v| (v * 32767.) as i16)
    }
}
