//! Inter-arrival measurements use the local clock at the packet boundary.
//! Never skip between predictive pictures, even with a very old backlog.
use super::{Duration, Instant, Packet, VecDeque};

const CAPACITY: usize = 5;

struct Arrival {
    packet: Packet,
    at: Instant,
}

impl Arrival {
    fn is_key(&self) -> bool {
        let data = &self.packet.1;
        data.len() > 9 && data[4] & 1 != 0
    }
}

pub(super) struct Waiting {
    pub packet: Packet,
    pub at: Instant,
    pub jitter: Duration,
    pub limit: usize,
    pub skipped: usize,
}

pub(super) struct ReceiveQueue {
    frames: VecDeque<Arrival>,
    last: Option<Instant>,
    period: Duration,
    jitter: Duration,
    skipped: usize,
}

impl Default for ReceiveQueue {
    fn default() -> Self {
        Self {
            frames: VecDeque::new(),
            last: None,
            period: Duration::from_secs_f64(1. / 60.),
            jitter: Duration::ZERO,
            skipped: 0,
        }
    }
}

impl ReceiveQueue {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    fn observe(&mut self, now: Instant) {
        let Some(last) = self.last.replace(now) else {
            return;
        };
        let gap = now.saturating_duration_since(last);
        if gap > Duration::from_millis(250) {
            // A static screen is not a continuous stream of late packets.
            self.jitter = Duration::ZERO;
            return;
        }
        let error = gap.abs_diff(self.period).min(Duration::from_millis(100));
        self.jitter = (self.jitter * 7 + error) / 8;
        self.period = ((self.period * 7 + gap) / 8)
            .clamp(Duration::from_millis(16), Duration::from_millis(67));
    }

    fn limit(&self) -> usize {
        // Two pictures on a steady connection. Permit bursts of up to
        // five, without waiting to fill the queue before decoding.
        let extra = (self.jitter * 2).as_micros() / self.period.as_micros();
        (2 + extra as usize).min(CAPACITY)
    }

    fn behind(&self, now: Instant) -> bool {
        self.frames.len() > self.limit()
            || self.frames.front().is_some_and(|first| {
                now.saturating_duration_since(first.at) > self.period * 2 + self.jitter * 2
            })
    }

    // Let the GPU catch up on every required reference if no new key is
    // available. The hardware window and user preference remain hard bounds.
    pub(super) fn admissions(&self, now: Instant, hardware_limit: usize) -> usize {
        if self.behind(now) {
            hardware_limit
        } else {
            hardware_limit.min(self.limit())
        }
    }

    fn trim_to_key(&mut self) {
        if let Some(position) = self.frames.iter().rposition(Arrival::is_key) {
            self.frames.drain(..position);
            self.skipped += position;
        }
    }

    pub(super) fn push(&mut self, packet: Packet, now: Instant) -> Result<(), Packet> {
        self.observe(now);
        let frame = Arrival { packet, at: now };
        if self.frames.len() == CAPACITY {
            if frame.is_key() {
                self.skipped += self.frames.len();
                self.frames.clear();
            } else {
                self.trim_to_key();
                if self.frames.len() == CAPACITY {
                    return Err(frame.packet);
                }
            }
        }
        self.frames.push_back(frame);
        Ok(())
    }

    pub(super) fn pop(&mut self, now: Instant) -> Option<Waiting> {
        if self.behind(now) {
            self.trim_to_key();
        }
        let Arrival { packet, at } = self.frames.pop_front()?;
        Some(Waiting {
            packet,
            at,
            jitter: self.jitter,
            limit: self.limit(),
            skipped: std::mem::take(&mut self.skipped),
        })
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.frames.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn packet(seq: u8, key: bool) -> Packet {
        let mut bytes = vec![0; 10];
        bytes[3] = seq;
        bytes[4] = u8::from(key);
        (7, Arc::new(bytes))
    }

    #[test]
    fn backlog_drains_every_reference_until_an_independent_picture_arrives() {
        let mut q = ReceiveQueue::default();
        let now = Instant::now();
        for i in 0..5 {
            q.push(packet(i, i == 0), now).unwrap();
        }
        assert!(q.push(packet(5, false), now).is_err());
        assert_eq!(q.pop(now + Duration::from_secs(1)).unwrap().packet.1[3], 0);
        assert_eq!(q.pop(now + Duration::from_secs(1)).unwrap().packet.1[3], 1);
        q.push(packet(6, true), now).unwrap();
        q.push(packet(7, false), now).unwrap();
        let key = q.pop(now + Duration::from_secs(1)).unwrap();
        assert_eq!((key.packet.1[3], key.skipped), (6, 3));
        assert_eq!(q.pop(now).unwrap().packet.1[3], 7);
    }

    #[test]
    fn a_recovery_key_can_always_replace_a_full_inbox() {
        let mut q = ReceiveQueue::default();
        let now = Instant::now();
        for i in 0..5 {
            q.push(packet(i, false), now).unwrap();
        }
        q.push(packet(5, true), now).unwrap();
        let key = q.pop(now).unwrap();
        assert_eq!((key.packet.1[3], key.skipped), (5, 5));
    }

    #[test]
    fn jitter_increases_burst_tolerance_without_delaying_single_frames() {
        let mut q = ReceiveQueue::default();
        let mut now = Instant::now();
        for i in 0..32 {
            now += Duration::from_millis(17);
            q.push(packet(i, false), now).unwrap();
            assert_eq!(q.pop(now).unwrap().limit, 2);
        }
        for i in 0..32 {
            now += Duration::from_millis(if i % 2 == 0 { 1 } else { 45 });
            q.push(packet(i, false), now).unwrap();
            q.pop(now).unwrap();
        }
        assert!(q.limit() > 2);
        q.push(packet(33, true), now + Duration::from_secs(1))
            .unwrap();
        assert_eq!(q.limit(), 2);
    }
}
