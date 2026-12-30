//! Local listening preferences. Room IDs are short-lived, only a verified
//! profile may select a saved mix. No nicknames, room addresses or public keys
//! are written to media.json.
use super::playout::{Block, Stereo};
use serde::{Deserialize, Serialize};

pub(super) type Tag = [u8; 32];

pub(super) fn tag(profile: &[u8; 32]) -> Tag {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    hash.update(b"BitWave/voice-level/v1\0");
    hash.update(profile);
    hash.finish().as_ref().try_into().unwrap()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Placement {
    pub volume: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) restore_volume: Option<u8>,
    pub pan: i8,
    pub distance: u8,
}
impl Default for Placement {
    fn default() -> Self {
        Self {
            volume: 100,
            restore_volume: None,
            pan: 0,
            distance: 0,
        }
    }
}
impl Placement {
    pub(crate) fn toggle_mute(&mut self) {
        if self.volume == 0 {
            self.volume = self.restore_volume.take().unwrap_or(100);
        } else {
            self.restore_volume = Some(self.volume);
            self.volume = 0;
        }
    }

    pub(super) fn valid(self) -> Self {
        Self {
            volume: self.volume.min(200),
            restore_volume: self
                .restore_volume
                .filter(|v| self.volume == 0 && (1..=200).contains(v)),
            pan: self.pan.clamp(-100, 100),
            distance: self.distance.min(100),
        }
    }
    fn levels(self, spatial: bool, stereo: bool) -> [f32; 2] {
        let volume = f32::from(self.volume.min(200)) / 100.;
        if !spatial {
            return [volume; 2];
        }
        // Equal power panning, with unity at the centre. Mono devices keep
        // distance but never attenuate a speaker just for being off-centre.
        let gain = volume / (1. + f32::from(self.distance.min(100)) * 0.015);
        let x = if stereo {
            f32::from(self.pan.clamp(-100, 100)) * 0.0095
        } else {
            0.
        };
        [gain * (1. - x).sqrt(), gain * (1. + x).sqrt()]
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixSettings {
    pub automatic: bool,
    pub spatial: bool,
    users: Vec<(Tag, Placement)>,
}
impl Default for MixSettings {
    fn default() -> Self {
        Self {
            automatic: true,
            spatial: false,
            users: Vec::new(),
        }
    }
}
impl MixSettings {
    pub(crate) fn normalize(&mut self) {
        self.users.sort_unstable_by_key(|x| x.0);
        self.users.dedup_by_key(|x| x.0);
        self.users.retain_mut(|(_, v)| {
            *v = v.valid();
            *v != Placement::default()
        });
    }
    pub(super) fn lookup(&self, key: &Tag) -> Placement {
        self.users
            .binary_search_by_key(key, |x| x.0)
            .map(|i| self.users[i].1)
            .unwrap_or_default()
    }
    pub fn get(&self, profile: &[u8; 32]) -> Placement {
        self.lookup(&tag(profile))
    }
    pub fn set(&mut self, profile: &[u8; 32], value: Placement) {
        let key = tag(profile);
        let value = value.valid();
        match self.users.binary_search_by_key(&key, |x| x.0) {
            Ok(i) if value == Placement::default() => {
                self.users.remove(i);
            }
            Ok(i) => self.users[i].1 = value,
            Err(i) if value != Placement::default() => self.users.insert(i, (key, value)),
            Err(_) => (),
        }
    }
}

// One per speaker, before the room sum and independent of the manual fader.
#[derive(Default)]
pub(super) struct Voice {
    rms: f32,
    active: u8,
    correction: Option<f32>,
    last: Option<[f32; 2]>,
    pub placement: Placement,
    pub automatic: bool,
    pub spatial: bool,
}
impl Voice {
    fn adjust(&mut self, frame: &Block) -> f32 {
        if !self.automatic {
            self.active = 0;
            self.rms = 0.;
            self.correction = None;
            return 1.;
        }
        let energy = frame.iter().map(|x| x * x).sum::<f32>() / frame.len() as f32;
        let rms = energy.sqrt();
        let mut gain = self.correction.unwrap_or(1.);
        // Freeze during pauses and quiet backgrounds. Require sustained audio
        // before controlling gain and react faster to loud than to soft speech.
        if rms >= 0.009 {
            self.active = self.active.saturating_add(1);
            self.rms = if self.rms == 0. {
                rms
            } else {
                self.rms + 0.12 * (rms - self.rms)
            };
            if self.active >= 4 {
                let target = (0.105 / self.rms).clamp(0.25, 2.25);
                gain += (target - gain) * if target < gain { 0.21 } else { 0.024 };
            }
        } else {
            self.active = 0;
            // Do not retain a large boost throughout a silent interval.
            gain = 1. + (gain - 1.) * 0.96;
        }
        self.correction = Some(gain);
        gain
    }
    pub fn add(&mut self, frame: &Block, out: &mut Stereo, stereo: bool, conceal: bool) {
        let gain = if conceal {
            self.correction.unwrap_or(1.)
        } else {
            self.adjust(frame)
        };
        let next = self
            .placement
            .levels(self.spatial, stereo)
            .map(|v| v * gain);
        let prev = self.last.replace(next).unwrap_or(next);
        if self.placement.volume == 0 {
            return;
        }
        for (c, dst) in out.iter_mut().enumerate() {
            let step = (next[c] - prev[c]) / frame.len() as f32;
            for (i, (y, x)) in dst.iter_mut().zip(frame).enumerate() {
                *y += x * (prev[c] + (i + 1) as f32 * step);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::PACKET;

    #[test]
    fn mute_survives_reload_and_manual_volume_replaces_the_restore_level() {
        let mut p: Placement =
            serde_json::from_str(r#"{"volume":23,"pan":14,"distance":32}"#).unwrap();
        let original = p;
        p.toggle_mute();
        assert_eq!(p.volume, 0);
        let bytes = serde_json::to_vec(&p).unwrap();
        let mut loaded = serde_json::from_slice::<Placement>(&bytes).unwrap().valid();
        loaded.toggle_mute();
        assert_eq!(loaded, original);
        p.volume = 42;
        p = p.valid();
        assert_eq!(p.restore_volume, None);
        p.toggle_mute();
        p.toggle_mute();
        assert_eq!(p.volume, 42);
    }
    #[test]
    fn leveling_is_bounded_and_manual_faders_still_apply() {
        let level = |input: f32, volume: u8| {
            let mut voice = Voice {
                automatic: true,
                placement: Placement {
                    volume,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut sample = 0.;
            for _ in 0..250 {
                let mut out = [[0.; PACKET]; 2];
                voice.add(&[input; PACKET], &mut out, true, false);
                sample = out[0][PACKET - 1];
            }
            sample
        };
        assert!((level(0.05, 100) - level(0.35, 100)).abs() < 0.003);
        assert!(level(0.05, 50) < 0.054);
        assert_eq!(level(0.3, 0), 0.);
        assert_eq!(level(0.002, 100), 0.002);
        assert!(level(0.01, 100) <= 0.0226);
    }
    #[test]
    fn pan_distance_and_mono_fallback() {
        let p = Placement {
            volume: 100,
            pan: -100,
            distance: 0,
            ..Default::default()
        };
        let [l, r] = p.levels(true, true);
        assert!(l > 1. && r < 0.25 && (l * l + r * r - 2.).abs() < 0.0001);
        assert_eq!(p.levels(true, false), [1.; 2]);
        assert_eq!(p.levels(false, true), [1.; 2]);
        assert!(Placement { distance: 100, ..p }.levels(true, false)[0] < 0.41);
    }
}
