use super::{Id, PACKET};
use std::collections::{BTreeMap, VecDeque};

pub(super) type Block = [f32; PACKET];
pub(super) type Stereo = [Block; 2];
struct Frame {
    seq: u16,
    data: Block,
}
pub(super) struct Channel {
    pub stream: Option<std::sync::Arc<std::sync::Mutex<super::opus::Stream>>>,
    level: Option<f32>,
    pub profile: Option<super::balance::Tag>,
    pub voice: super::balance::Voice,
    queue: VecDeque<Frame>,
    expected: Option<u16>,
    legacy: u16,
    playing: bool,
    target: usize,
    last: Block,
    conceal: bool,
    fade: bool,
    good: usize,
}
impl Default for Channel {
    fn default() -> Self {
        Self {
            stream: None,
            level: None,
            profile: None,
            voice: Default::default(),
            queue: VecDeque::with_capacity(9),
            expected: None,
            legacy: 0,
            playing: false,
            target: 2,
            last: [0.; PACKET],
            conceal: false,
            fade: false,
            good: 0,
        }
    }
}
impl Channel {
    pub fn level(&self) -> Option<f32> {
        self.level
    }
    pub fn push(&mut self, seq: Option<u16>, data: Block) {
        let n = seq.unwrap_or(self.legacy);
        self.legacy = n.wrapping_add(1);
        let mut base = self.expected.unwrap_or(n);
        let distance = n.wrapping_sub(base) as i16;
        if distance < 0 {
            if self.playing || distance < -4 || self.conceal {
                return;
            }
            base = n;
        } else if distance > 32 {
            // New stream after a long pause or a sender restart.
            self.queue.clear();
            self.playing = false;
            self.fade = true;
            self.conceal = false;
            base = n;
        }
        self.expected = Some(base);
        let offset = n.wrapping_sub(base);
        let i = self
            .queue
            .partition_point(|p| p.seq.wrapping_sub(base) < offset);
        if self.queue.get(i).is_some_and(|p| p.seq == n) {
            return;
        }
        self.queue.insert(i, Frame { seq: n, data });
        if self.queue.len() > 8 {
            self.queue.drain(..self.queue.len() - self.target);
            self.expected = self.queue.front().map(|p| p.seq);
            self.fade = true;
        }
        self.playing |= self.queue.len() >= self.target;
    }

    fn next_block(&mut self) -> bool {
        self.level = None;
        if let Some(stream) = &self.stream {
            let Ok(mut stream) = stream.try_lock() else {
                return false;
            };
            let before = stream.stats().plc;
            if !stream.render_voice(&mut self.last) {
                return false;
            }
            self.conceal = stream.stats().plc != before;
            if !self.conceal {
                self.level =
                    Some((self.last.iter().map(|x| x * x).sum::<f32>() / PACKET as f32).sqrt());
            }
            return true;
        }
        if !self.playing {
            return false;
        }
        let Some(n) = self.expected else { return false };
        if self.queue.front().is_some_and(|f| f.seq == n) {
            let mut frame = self.queue.pop_front().unwrap().data;
            if self.fade || self.conceal {
                for (i, s) in frame[..64].iter_mut().enumerate() {
                    let r = i as f32 / 64.;
                    *s = *s * r + self.last[PACKET - 1] * (1. - r);
                }
            }
            self.fade = false;
            self.conceal = false;
            self.last = frame;
            self.good += 1;
            if self.good >= 500 {
                self.target = self.target.saturating_sub(1).max(2);
                self.good = 0;
            }
        } else if !self.conceal {
            // Cover only one missing packet. A very short fading tail avoids
            // both an abrupt click and a sustained synthetic/robotic tone.
            let previous = self.last;
            for (i, x) in self.last.iter_mut().enumerate() {
                let r = (1. - i as f32 / 192.).max(0.);
                let blend = (i as f32 / 20.).min(1.);
                *x = r
                    * r
                    * (previous[PACKET - 1] * (1. - blend)
                        + previous[PACKET - 80 + i % 80] * blend);
            }
            self.conceal = true;
            self.good = 0;
        } else {
            self.target = (self.target + 1).min(4);
            self.expected = self.queue.front().map(|p| p.seq);
            self.playing = self.queue.len() >= self.target;
            self.conceal = false;
            self.fade = true;
            self.last.fill(0.);
            return false;
        }
        self.expected = Some(n.wrapping_add(1));
        true
    }

    #[cfg(test)]
    fn mix(&mut self, output: &mut Block) {
        if self.next_block() {
            *output = self.last;
        }
    }
}

pub(super) type Channels = BTreeMap<Id, Channel>;

pub(super) fn mix(channels: &mut Channels, out: &mut Stereo, stereo: bool) {
    out.fill([0.; PACKET]);
    for ch in channels.values_mut() {
        if ch.next_block() {
            ch.voice.add(&ch.last, out, stereo, ch.conceal);
        }
    }
    for channel in out {
        limit(channel);
    }
}
pub(super) fn limit(out: &mut Block) {
    // Preserve normal levels, leave headroom for several concurrent voices.
    for s in out {
        let a = s.abs();
        if a > 0.72 {
            *s = s.signum() * (0.72 + 0.25 * (a - 0.72) / (a - 0.47));
        }
    }
}

#[test]
fn reorder_wrap_loss_and_recovery() {
    let mut ch = Channel::default();
    let mut out = [0.; PACKET];
    ch.push(Some(65535), [0.1; PACKET]);
    ch.mix(&mut out);
    assert_eq!(out[0], 0.);
    ch.push(Some(1), [0.3; PACKET]);
    ch.push(Some(0), [0.2; PACKET]);
    ch.push(Some(0), [0.7; PACKET]);
    for v in [0.1, 0.2, 0.3] {
        out.fill(0.);
        ch.mix(&mut out);
        assert_eq!(out[100], v);
    }
    ch.push(Some(4), [0.5; PACKET]);
    ch.push(Some(3), [0.4; PACKET]);
    out.fill(0.);
    ch.mix(&mut out);
    assert_eq!(out[0], 0.3);
    assert_eq!(out[319], 0.);
    ch.push(Some(2), [0.9; PACKET]);
    out.fill(0.);
    ch.mix(&mut out);
    assert_eq!(out[100], 0.4);
    for seq in 5..200 {
        ch.push(Some(seq), [0.1; PACKET]);
    }
    assert!(ch.queue.len() <= 8);
}

#[test]
fn multiple_speakers_and_rebuffer() {
    let mut channels = Channels::default();
    let mut out = [[0.; PACKET]; 2];
    for id in 0..5 {
        for _ in 0..2 {
            channels.entry(id).or_default().push(None, [0.65; PACKET]);
        }
    }
    mix(&mut channels, &mut out, true);
    assert!(out.iter().flatten().all(|v| *v > 0.8 && *v < 0.98));
    for _ in 0..5 {
        mix(&mut channels, &mut out, true);
    }
    assert_eq!(out, [[0.; PACKET]; 2]);
    assert!(channels.values().all(|c| !c.playing && c.target == 3));
}
