//! Output-only ambience. All timing lives on the playback side, independent of UI FPS.
use super::*;
use std::sync::atomic::{AtomicU16, AtomicU64};

// Fixed IDs are persisted locally. Append new variants without reordering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum Soundscape {
    #[default]
    Drift,
    Rainfall,
    Tide,
    Ember,
    Grove,
    Orbit,
    Brook,
    Neon,
}
impl Soundscape {
    pub const ALL: [Self; 8] = [
        Self::Drift,
        Self::Rainfall,
        Self::Tide,
        Self::Ember,
        Self::Grove,
        Self::Orbit,
        Self::Brook,
        Self::Neon,
    ];
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Drift => ("Drift", "Jemné tóny"),
            Self::Rainfall => ("Rainfall", "Déšť za oknem"),
            Self::Tide => ("Tide", "Mořský příboj"),
            Self::Ember => ("Ember", "Praskání krbu"),
            Self::Grove => ("Grove", "Šumění lesa"),
            Self::Orbit => ("Orbit", "Hluboký vesmír"),
            Self::Brook => ("Brook", "Lesní potok"),
            Self::Neon => ("Neon", "Noční město"),
        }
    }
}
// The original assets are 16 kHz. Interpolate on the 48 kHz mixer clock.
const SAMPLES: usize = 18 * 16_000;
const BYTES: usize = SAMPLES * 2;
static LOOPS: [&[u8; BYTES]; 8] = [
    include_bytes!("drift.pcm"),
    include_bytes!("rainfall.pcm"),
    include_bytes!("tide.pcm"),
    include_bytes!("ember.pcm"),
    include_bytes!("grove.pcm"),
    include_bytes!("orbit.pcm"),
    include_bytes!("brook.pcm"),
    include_bytes!("neon.pcm"),
];
const CROSSFADE: usize = RATE as usize * 450 / 1000;
const HOLD_MS: u64 = 1500;
const FADE_OUT: usize = RATE as usize * 120 / 1000;
const FADE_IN: usize = RATE as usize * 1200 / 1000;

pub struct Ambient {
    pub(crate) level: Fader,
    origin: Instant,
    choice: AtomicU16,
    blocked: AtomicBool,
    sharing: AtomicBool,
    until: AtomicU64,
}
impl Default for Ambient {
    fn default() -> Self {
        Self {
            origin: Instant::now(),
            level: Fader::default(),
            choice: AtomicU16::new(0),
            blocked: AtomicBool::new(false),
            sharing: AtomicBool::new(false),
            until: AtomicU64::new(0),
        }
    }
}
impl Ambient {
    fn now(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }
    pub(super) fn speech(&self) {
        self.until
            .fetch_max(self.now() + HOLD_MS, Ordering::Relaxed);
    }
    // Set by the room worker even when video or the window event loop is busy.
    pub fn sharing(&self, active: bool) {
        if self.sharing.load(Ordering::Relaxed) && !active {
            self.speech();
        }
        self.sharing.store(active, Ordering::Release);
    }
    pub fn set(&self, track: Soundscape, volume: u8, blocked: bool) {
        if self.blocked.load(Ordering::Relaxed) && !blocked {
            self.speech();
        }
        self.blocked.store(blocked, Ordering::Release);
        self.choice.store(
            ((track as u16) << 8) | u16::from(volume.min(100)),
            Ordering::Release,
        );
    }
    fn selection(&self, now: u64) -> (usize, f32) {
        let choice = self.choice.load(Ordering::Acquire);
        let volume = choice as u8;
        let level = if volume == 0
            || self.blocked.load(Ordering::Acquire)
            || self.sharing.load(Ordering::Acquire)
            || now < self.until.load(Ordering::Relaxed)
        {
            0.
        } else {
            f32::from(volume) / 100. * self.level.gain()
        };
        (usize::from(choice >> 8), level)
    }
    pub fn audible(&self) -> bool {
        self.selection(self.now()).1 > 0.
    }
}

// Each sample block reads a single packed selection. Retargeting a fade starts
// at its current weights, even when the user clicks several cards in succession.
#[derive(Default)]
pub(super) struct Loop {
    cursor: usize,
    gain: f32,
    target: f32,
    remaining: usize,
    step: f32,
    selected: usize,
    weights: [f32; 8],
    from: [f32; 8],
    blend: usize,
}
impl Loop {
    pub(super) fn mix(&mut self, dst: &mut Block, bus: &Ambient, silent: bool) {
        if silent {
            *self = Self::default();
            return;
        }
        let (track, level) = bus.selection(bus.now());
        if self.gain == 0. && self.remaining == 0 && level == 0. {
            return;
        }
        self.select(track);
        self.render(dst, level);
    }
    fn select(&mut self, track: usize) {
        if self.gain == 0. {
            self.weights = [0.; 8];
            self.weights[track] = 1.;
            self.blend = 0;
        } else if self.selected != track {
            self.from = self.weights;
            self.blend = CROSSFADE;
        }
        self.selected = track;
    }
    fn sample(&self, index: usize) -> f32 {
        let pcm = LOOPS[index];
        let at = |i: usize| f32::from(i16::from_le_bytes([pcm[2 * i], pcm[2 * i + 1]]));
        let i = self.cursor / 3;
        let a = at(i);
        (a + (at((i + 1) % SAMPLES) - a) * (self.cursor % 3) as f32 / 3.) / 32768.
    }
    fn render(&mut self, dst: &mut Block, target: f32) {
        if self.target != target {
            self.target = target;
            self.remaining = if target == 0. {
                FADE_OUT
            } else if self.blend > 0 {
                CROSSFADE
            } else if target > self.gain {
                FADE_IN
            } else {
                FADE_OUT
            };
            self.step = (target - self.gain) / self.remaining as f32;
        }
        for sample in dst {
            if self.remaining > 0 {
                self.gain += self.step;
                self.remaining -= 1;
                if self.remaining == 0 {
                    self.gain = self.target;
                }
            } else if self.gain == 0. {
                break;
            }
            let value = if self.blend > 0 {
                self.blend -= 1;
                let frac = self.blend as f32 / CROSSFADE as f32;
                let mut value = 0.;
                for i in 0..LOOPS.len() {
                    let mix = self.from[i] * frac + if i == self.selected { 1. - frac } else { 0. };
                    self.weights[i] = mix;
                    if mix > 0. {
                        value += mix * self.sample(i);
                    }
                }
                value
            } else {
                self.sample(self.selected)
            };
            self.cursor = (self.cursor + 1) % (SAMPLES * 3);
            *sample = (*sample + self.gain * value).clamp(-0.99, 0.99);
        }
    }
}
struct Output {
    port: Port,
    active: Arc<Ambient>,
    speaker: Speaker,
    changes: mpsc::SyncSender<Arc<Ambient>>,
}
// While listening to a call the existing speaker mixes the selected ambience.
#[derive(Default)]
pub struct Background {
    device: Option<Output>,
    failed: Option<(Port, String)>,
}
impl Background {
    pub(crate) fn output(&self) -> Option<&super::Output> {
        self.device.as_ref().map(|d| &d.speaker.output)
    }

    pub fn running_on(&self, port: &Port) -> bool {
        self.device.as_ref().is_some_and(|d| d.port == *port)
    }
    pub fn error(&self) -> Option<&str> {
        self.failed.as_ref().map(|(_, msg)| msg.as_str())
    }
    pub fn update(&mut self, port: &Port, bus: Option<&Arc<Ambient>>, controls: &Arc<Controls>) {
        let Some(bus) = bus else {
            *self = Self::default();
            return;
        };
        if let Some(device) = &mut self.device
            && device.port == *port
        {
            if let Ok(error) = device.speaker.errors.try_recv() {
                self.failed = Some((port.clone(), error));
                self.device = None;
            } else if !Arc::ptr_eq(&device.active, bus)
                && device.changes.try_send(bus.clone()).is_ok()
            {
                device.active = bus.clone();
            }
            return;
        }
        if self.failed.as_ref().is_some_and(|(bad, _)| bad == port) {
            return;
        }
        self.device = None;
        let (changes, rx) = mpsc::sync_channel(1);
        match Speaker::open(port, Feed::Drift(bus.clone(), rx), controls.clone()) {
            Ok(speaker) => {
                self.device = Some(Output {
                    port: port.clone(),
                    active: bus.clone(),
                    speaker,
                    changes,
                });
                self.failed = None;
            }
            Err(e) => self.failed = Some((port.clone(), e.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn speech_and_sharing_hold_silence_then_resume() {
        let mixer = Mixer::default();
        let bus = &mixer.ambient;
        assert!(!bus.audible());
        bus.set(Soundscape::Drift, 28, false);
        mixer.push(4, None, &[0; VOICE_BYTES]);
        assert!(bus.audible());
        mixer.observe(1, &[64; VOICE_BYTES]);
        let deadline = bus.until.load(Ordering::Relaxed);
        assert!(deadline >= 1500);
        assert_eq!(bus.selection(deadline - 1).1, 0.);
        assert_eq!(bus.selection(deadline).1, 0.28);
        bus.set(Soundscape::Drift, 120, true);
        assert_eq!(bus.selection(u64::MAX).1, 0.);
        bus.set(Soundscape::Drift, 100, false);
        assert!(!bus.audible());
        assert_eq!(bus.selection(u64::MAX).1, 1.);
        mixer.push(2, None, &[48; VOICE_BYTES]);
        assert!(!bus.audible());
    }
    #[test]
    fn sharing_overrides_ui_and_ends_with_hold() {
        let bus = Ambient::default();
        bus.set(Soundscape::Drift, 28, false);
        bus.sharing(true);
        bus.set(Soundscape::Drift, 80, false);
        assert_eq!(bus.selection(u64::MAX).1, 0.);
        bus.sharing(false);
        let deadline = bus.until.load(Ordering::Relaxed);
        assert!(deadline >= 1500);
        assert_eq!(bus.selection(deadline - 1).1, 0.);
        assert_eq!(bus.selection(deadline).1, 0.8);
    }
    #[test]
    fn change_during_a_crossfade_keeps_the_mix_and_speech_has_priority() {
        let bus = Ambient::default();
        let mut player = Loop::default();
        let mut block = [0.; PACKET];
        bus.set(Soundscape::Rainfall, 32, false);
        for _ in 0..FADE_IN / PACKET {
            player.mix(&mut block, &bus, false);
        }
        bus.set(Soundscape::Tide, 22, false);
        player.mix(&mut block, &bus, false);
        assert!(player.weights[1] > 0. && player.weights[2] > 0.);
        let intermediate = player.weights;
        bus.set(Soundscape::Ember, 19, false);
        player.mix(&mut block, &bus, false);
        assert_eq!(intermediate, player.from);
        assert!((player.weights.iter().sum::<f32>() - 1.).abs() < 1e-5);
        for _ in 0..CROSSFADE.div_ceil(PACKET) {
            player.mix(&mut block, &bus, false);
        }
        assert_eq!(player.weights[3], 1.);
        assert_eq!(player.gain, 0.19);
        bus.set(Soundscape::Orbit, 70, true);
        for _ in 0..FADE_OUT / PACKET {
            player.mix(&mut block, &bus, false);
        }
        assert_eq!(player.gain, 0.);
        bus.set(Soundscape::Neon, 90, false);
        block.fill(0.);
        player.mix(&mut block, &bus, false);
        assert_eq!(block, [0.; PACKET]);
    }
    #[test]
    fn all_loops_are_non_silent_distinct_and_wrap_cleanly() {
        for (i, samples) in LOOPS.iter().enumerate() {
            assert!(samples.iter().any(|b| *b != 0));
            assert!(!LOOPS[..i].contains(samples));
            let sample = |j| i16::from_le_bytes([samples[j], samples[j + 1]]) as i32;
            let peak_delta = (2..BYTES)
                .step_by(2)
                .map(|p| (sample(p) - sample(p - 2)).abs())
                .max()
                .unwrap();
            assert!((sample(0) - sample(BYTES - 2)).abs() <= peak_delta);
        }
    }
    #[test]
    fn sample_accurate_fades_limit_and_loop() {
        let mut player = Loop::default();
        let mut block = [0.; PACKET];
        for _ in 0..FADE_IN / PACKET {
            block.fill(0.);
            player.render(&mut block, 0.28);
        }
        assert_eq!(player.gain, 0.28);
        assert!(block.iter().any(|v| v.abs() > 0.0001));
        for _ in 0..FADE_OUT / PACKET {
            block.fill(0.);
            player.render(&mut block, 0.);
        }
        assert_eq!(player.gain, 0.);
        let cursor = player.cursor;
        block.fill(0.5);
        player.render(&mut block, 0.);
        assert_eq!(block, [0.5; PACKET]);
        assert_eq!(player.cursor, cursor);
        for _ in 0..SAMPLES * 3 / PACKET {
            block.fill(0.98);
            player.render(&mut block, 1.);
            assert!(block.iter().all(|v| v.abs() <= 0.99));
        }
        assert_eq!(player.cursor, cursor);
        block.fill(0.);
        player.mix(&mut block, &Ambient::default(), true);
        assert_eq!(block, [0.; PACKET]);
        let sample = |i| i16::from_le_bytes([LOOPS[0][i], LOOPS[0][i + 1]]) as i32;
        assert!((sample(0) - sample(BYTES - 2)).abs() < 500);
    }
}
