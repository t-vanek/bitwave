//! Input diagnostics before echo cancellation, denoising and the limiter.
//! Keep only counters, never a recording. One observation is 20 ms of audio.
use super::PACKET;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MicIssue {
    #[default]
    Ok,
    Clipping,
    Gain,
    Quiet,
    NoSignal,
    Invalid,
}

impl MicIssue {
    // A five-second test can end on silence after a loud first phrase.
    // Keep sustained faults visible during replay, but let a silent start
    // recover when the user actually speaks.
    pub(super) fn during_test(self, now: Self) -> Self {
        match (self, now) {
            (Self::Invalid, _) | (_, Self::Invalid) => Self::Invalid,
            (Self::Clipping, _) | (_, Self::Clipping) => Self::Clipping,
            (Self::Gain, _) | (_, Self::Gain) => Self::Gain,
            _ => now,
        }
    }

    pub fn message(self) -> Option<&'static str> {
        Some(match self {
            Self::Ok => return None,
            Self::Clipping => {
                "Mikrofon je přebuzený. Sniž vstupní hlasitost ve Windows nebo se trochu vzdal od mikrofonu."
            }
            Self::Gain => "Zesílení může zkreslit hlas. Sniž hlasitost mikrofonu v BitWave.",
            Self::Quiet => {
                "Signál je velmi slabý. Pokud mluvíš, přibliž mikrofon nebo přidej hlasitost."
            }
            Self::NoSignal => {
                "Z mikrofonu přichází jen ticho. Pokud mluvíš, zkontroluj ztlumení a vybraný vstup."
            }
            Self::Invalid => {
                "Mikrofon posílá neplatné vzorky zvuku. Zkus ho znovu připojit nebo vyber jiný vstup."
            }
        })
    }
}

#[derive(Default)]
struct Alert {
    score: u16,
    hold: u16,
}

impl Alert {
    fn update(&mut self, hit: bool, frames: u16) -> bool {
        // Brief gaps between syllables should not erase repeated overshoots.
        // Conversely a single click must not trigger a warning.
        if hit {
            self.score += 3;
            if self.score >= frames * 3 {
                self.score = frames * 3;
                self.hold = 100;
            }
        } else {
            self.score = self.score.saturating_sub(1);
            self.hold = self.hold.saturating_sub(1);
        }
        self.hold > 0
    }
}

#[derive(Default)]
pub(super) struct Detector {
    invalid: Alert,
    clipping: Alert,
    gain: Alert,
    quiet: Alert,
    silence: u16,
    heard: bool,
}

impl Detector {
    pub(super) fn observe(
        &mut self,
        block: &[f32; PACKET],
        clipped: bool,
        invalid: bool,
        gain: f32,
    ) -> MicIssue {
        if gain <= 0. {
            *self = Self::default();
            return MicIssue::Ok;
        }
        let mut bad = invalid || !gain.is_finite();
        let mut peak = 0f32;
        let mut sum = 0.;
        let mut power = 0.;
        let mut hot = 0;
        for &sample in block {
            if !sample.is_finite() {
                bad = true;
                continue;
            }
            let x = sample.clamp(-1., 1.);
            peak = peak.max(x.abs());
            sum += x;
            power += x * x;
            hot += usize::from(gain > 1. && x.abs() * gain >= 1.);
        }
        // Ignore DC offset and the tiny noise floor of an idle audio interface.
        let n = PACKET as f32;
        let ac = (power / n - (sum / n).powi(2)).max(0.).sqrt();
        self.heard |= ac >= 0.001;
        self.silence = if peak == 0. && !bad && !clipped {
            self.silence.saturating_add(1)
        } else {
            0
        };
        // A noise gate can supply digital silence during pauses in a call.
        let no_signal = self.silence >= if self.heard { 400 } else { 200 };
        let invalid = self.invalid.update(bad, 2);
        // Only device-side clipping is authoritative. Resampling can overshoot.
        let clipping = self.clipping.update(clipped && !bad, 3);
        if gain <= 1. {
            self.gain = Alert::default();
        }
        let boosted = self.gain.update(hot >= 3 && !bad && !clipped, 4);
        let quiet = self
            .quiet
            .update(!bad && !clipped && ac >= 0.001 && ac * gain < 0.008, 80);
        if invalid {
            MicIssue::Invalid
        } else if clipping {
            MicIssue::Clipping
        } else if boosted {
            MicIssue::Gain
        } else if no_signal {
            MicIssue::NoSignal
        } else if quiet {
            MicIssue::Quiet
        } else {
            MicIssue::Ok
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signal(level: f32) -> [f32; PACKET] {
        std::array::from_fn(|i| if i % 2 == 0 { level } else { -level })
    }

    #[test]
    fn replay_remembers_distortion_but_allows_a_silent_start() {
        use MicIssue::*;
        assert_eq!(NoSignal.during_test(Ok), Ok);
        assert_eq!(Gain.during_test(Clipping).during_test(Ok), Clipping);
        assert_eq!(Invalid.during_test(Quiet), Invalid);
    }

    #[test]
    fn repeated_device_clipping_and_software_gain_are_distinct() {
        let mut d = Detector::default();
        let loud = signal(0.7);
        assert_eq!(d.observe(&loud, true, false, 1.), MicIssue::Ok);
        for _ in 0..4 {
            d.observe(&loud, false, false, 2.);
        }
        assert_eq!(d.observe(&loud, false, false, 2.), MicIssue::Gain);
        assert_eq!(d.observe(&loud, false, false, 1.), MicIssue::Ok);
        for _ in 0..3 {
            d.observe(&loud, true, false, 0.5);
        }
        assert_eq!(d.observe(&loud, false, false, 0.5), MicIssue::Clipping);
        for _ in 0..100 {
            d.observe(&loud, false, false, 0.5);
        }
        assert_eq!(d.observe(&loud, false, false, 0.5), MicIssue::Ok);
    }

    #[test]
    fn digital_silence_is_debounced_and_recovers_on_voice() {
        let mut d = Detector::default();
        let zeros = [0.; PACKET];
        for _ in 0..199 {
            assert_eq!(d.observe(&zeros, false, false, 1.), MicIssue::Ok);
        }
        assert_eq!(d.observe(&zeros, false, false, 1.), MicIssue::NoSignal);
        assert_eq!(d.observe(&signal(0.2), false, false, 1.), MicIssue::Ok);
        for _ in 0..250 {
            assert_eq!(d.observe(&zeros, false, false, 1.), MicIssue::Ok);
        }
    }

    #[test]
    fn quiet_requires_sustained_signal_above_the_noise_floor() {
        let mut d = Detector::default();
        for block in [signal(0.0001), [0.003; PACKET]] {
            for _ in 0..250 {
                assert_eq!(d.observe(&block, false, false, 1.), MicIssue::Ok);
            }
        }
        for _ in 0..79 {
            assert_eq!(d.observe(&signal(0.003), false, false, 1.), MicIssue::Ok);
        }
        assert_eq!(d.observe(&signal(0.003), false, false, 1.), MicIssue::Quiet);
        assert_eq!(d.observe(&signal(0.003), false, false, 0.), MicIssue::Ok);
    }

    #[test]
    fn invalid_input_has_priority_and_keeps_no_bad_sample() {
        let mut d = Detector::default();
        let mut bad = signal(0.3);
        bad[0] = f32::NAN;
        assert_eq!(d.observe(&bad, true, false, 1.), MicIssue::Ok);
        assert_eq!(d.observe(&[0.; PACKET], true, true, 1.), MicIssue::Invalid);
        assert!(MicIssue::Invalid.message().is_some());
        assert!(MicIssue::Ok.message().is_none());
    }
}
