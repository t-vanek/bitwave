//! Relative monotonic clocks, scoped to one authenticated presenter and stream.
use std::sync::OnceLock;
use std::time::Instant;

pub(crate) fn micros() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as u64
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize, Debug, PartialEq)]
pub(crate) enum Pulse {
    Probe {
        stream: u64,
        sent: u64,
    },
    Echo {
        stream: u64,
        sent: u64,
        received: u64,
        replied: u64,
    },
}
impl Pulse {
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let (pulse, tail) = postcard::take_from_bytes(bytes).ok()?;
        tail.is_empty().then_some(pulse)
    }
}
#[derive(Default)]
pub(crate) struct Clock {
    source: Option<(crate::room::Id, u64)>,
    pending: Option<u64>,
    best: Option<(u64, i128, u64)>,
}

impl Clock {
    pub fn probe(&mut self, peer: crate::room::Id, stream: u64, now: u64) -> Pulse {
        if self.source != Some((peer, stream)) {
            *self = Self {
                source: Some((peer, stream)),
                ..Default::default()
            };
        }
        self.pending = Some(now);
        Pulse::Probe { stream, sent: now }
    }
    pub fn accept(&mut self, peer: crate::room::Id, pulse: Pulse, now: u64) -> Option<()> {
        let Pulse::Echo {
            stream,
            sent,
            received,
            replied,
        } = pulse
        else {
            return None;
        };
        if self.source != Some((peer, stream)) || self.pending != Some(sent) {
            return None;
        }
        let elapsed = now.checked_sub(sent)?;
        let trip = elapsed.checked_sub(replied.checked_sub(received)?)?;
        if elapsed > 500_000 {
            return None;
        }
        self.pending = None;
        let offset =
            (i128::from(received) - i128::from(sent) + i128::from(replied) - i128::from(now)) / 2;
        if self
            .best
            .is_none_or(|(at, _, cost)| now.saturating_sub(at) >= 5_000_000 || cost >= trip)
        {
            self.best = Some((now, offset, trip));
        }
        Some(())
    }
    // Offset assumes symmetric transit. Half the round trip is the path uncertainty.
    pub fn latency(&self, captured: u64, now: u64) -> Option<(u64, u64)> {
        let (at, offset, trip) = self.best?;
        let delay = i128::from(now) + offset - i128::from(captured);
        (now.checked_sub(at)? < 8_000_000 && (0..=3_000_000).contains(&delay))
            .then_some((delay as u64, trip.div_ceil(2)))
    }
}

#[test]
fn latency_uses_the_right_presenter_subtracts_processing_and_expires() {
    let mut c = Clock::default();
    c.probe(5, 2, 100_000);
    let echo = Pulse::Echo {
        stream: 2,
        sent: 100_000,
        received: 1_110_000,
        replied: 1_112_000,
    };
    let mut data = postcard::to_allocvec(&echo).unwrap();
    assert_eq!(Pulse::decode(&data), Some(echo));
    data.push(0);
    assert_eq!(Pulse::decode(&data), None);
    assert!(c.accept(4, echo, 122_000).is_none());
    assert!(c.accept(5, echo, 100_001).is_none());
    c.accept(5, echo, 122_000).unwrap();
    assert!(c.accept(5, echo, 122_000).is_none());
    assert_eq!(c.latency(1_120_000, 160_000), Some((40_000, 10_000)));
    assert_eq!(c.latency(u64::MAX, 160_000), None);
    assert_eq!(c.latency(10_000_000, 9_100_000), None);
    c.probe(5, 3, 200_000);
    assert_eq!(c.latency(1_200_000, 220_000), None);
    assert!(c.accept(5, echo, 222_000).is_none());
}
