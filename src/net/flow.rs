//! Local video-stream writes. Waiting on the peer's stream (including
//! backpressure) is useful for scheduling, not a physical bandwidth test.
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

pub(super) type Message = (super::Id, super::Frame, Option<u64>);
pub(super) struct Queue(tokio::sync::mpsc::Sender<Message>);
const BURST_RESERVE: usize = 12;
impl Queue {
    pub fn channel() -> (Self, tokio::sync::mpsc::Receiver<Message>) {
        let (tx, rx) = tokio::sync::mpsc::channel(6 + BURST_RESERVE);
        (Self(tx), rx)
    }
    pub fn capacity(&self) -> usize {
        self.0.capacity().saturating_sub(BURST_RESERVE)
    }
    pub fn try_send(&self, msg: Message) -> Result<(), ()> {
        // Only small, locally encoded secondary packets can use this
        // reserve behind a refresh. Ordinary and relay depth stays six.
        if self.capacity() == 0
            && !(msg.2.is_some() && msg.1.first() == Some(&2) && msg.1.len() <= 4096)
        {
            return Err(());
        }
        self.0.try_send(msg).map_err(|_| ())
    }
}
#[test]
fn secondary_burst_has_a_fixed_byte_and_frame_budget() {
    let (queue, _rx) = Queue::channel();
    let large = std::sync::Arc::new(vec![2u8; 4097]);
    let small = std::sync::Arc::new(vec![2u8; 100]);
    for _ in 0..6 {
        queue.try_send((1, large.clone(), Some(7))).unwrap();
    }
    assert!(queue.try_send((1, large, Some(7))).is_err());
    assert!(queue.try_send((1, small.clone(), None)).is_err());
    for _ in 0..BURST_RESERVE {
        queue.try_send((1, small.clone(), Some(7))).unwrap();
    }
    assert!(queue.try_send((1, small, Some(7))).is_err());
}
#[derive(Default)]
pub(super) struct Writes(Mutex<Window>);
#[derive(Default)]
struct Window {
    started: Option<Instant>,
    slow: Option<(Instant, u32)>,
    sustained: u8,
    recent: Option<(Instant, u32, u8)>,
}
#[derive(Clone, Copy, Default)]
pub(super) struct Load {
    pub writing: bool,
    pub slow: Option<u32>,
    pub urgent: Option<u32>,
    // Fastest of three or more recent serialized writes on this path.
    pub refresh: Option<u32>,
}
impl Writes {
    pub fn begin(&self) {
        self.0.lock().unwrap().started = Some(Instant::now());
    }
    pub fn finish(&self, bytes: usize) {
        self.0.lock().unwrap().finish(Instant::now(), bytes);
    }
    pub fn load(&self) -> Load {
        self.0.lock().unwrap().load(Instant::now())
    }
}
impl Window {
    fn finish(&mut self, now: Instant, bytes: usize) {
        let Some(t) = self.started.take() else { return };
        let dt = now.saturating_duration_since(t);
        if bytes == 0 {
            return;
        }
        let kbps = (bytes as f64 * 0.008 / dt.as_secs_f64()).clamp(1., 100_000.) as u32;
        // A path that can sustain deltas can still stall on a periodic
        // intra picture. Require repeated substantial writes. Forget
        // the estimate as soon as the path drains at normal speed.
        if bytes >= 512 {
            // A 512-byte delta takes just 2.73 ms at 1.5 Mbit/s.
            // Discarding every sub-5 ms write hides a sustained slow path
            // until the next large keyframe is already on the wire.
            self.recent = if dt < Duration::from_millis(2) || kbps > 4000 {
                None
            } else {
                let (peak, n) = self
                    .recent
                    .filter(|(at, _, count)| {
                        *count < 6
                            && now.saturating_duration_since(*at) < Duration::from_millis(140)
                    })
                    .map_or((0, 0), |(_, rate, n)| (rate, n));
                Some((now, peak.max(kbps), n + 1))
            };
        }
        if dt >= Duration::from_millis(12) {
            self.sustained = if kbps > 4000 {
                0
            } else if self
                .slow
                .is_some_and(|(t, _)| now.saturating_duration_since(t) < Duration::from_millis(300))
            {
                self.sustained.saturating_add(1)
            } else {
                1
            };
            self.slow = Some((now, kbps));
        } else if dt < Duration::from_millis(4) && bytes >= 1024 {
            self.sustained = 0;
            self.slow = None;
        }
    }
    fn load(&self, now: Instant) -> Load {
        Load {
            writing: self.started.is_some(),
            refresh: self
                .recent
                .filter(|(at, _, n)| {
                    *n >= 3 && now.saturating_duration_since(*at) < Duration::from_millis(140)
                })
                .map(|(_, rate, _)| rate),
            urgent: self
                .slow
                .filter(|(t, _)| {
                    self.sustained >= 2
                        && now.saturating_duration_since(*t) < Duration::from_millis(180)
                })
                .map(|(_, k)| k),
            slow: self
                .slow
                .filter(|(at, _)| now.saturating_duration_since(*at) < Duration::from_millis(1700))
                .map(|(_, n)| n),
        }
    }
}
// An intra picture is indivisible. A recent large key at the last
// confirmed speed of the fastest path must miss its 250 ms deadline.
// Use the sum for striped media only after every path has provided data.
pub(super) fn refresh_risk(loads: impl Iterator<Item = Load>, key_bytes: usize) -> Option<u32> {
    let mut fastest = 0;
    let mut total = 0u32;
    let mut paths = 0;
    for load in loads {
        // Two long writes can already occupy most of the time left
        // before a periodic key. Do not wait for a third frame or a
        // full queue when every path has sustained this slowdown.
        let rate = load.refresh.or(load.urgent)?;
        fastest = fastest.max(rate);
        total = total.saturating_add(rate);
        paths += 1;
    }
    (paths >= 2 && total <= 4000 && (key_bytes as u64) * 8 > u64::from(fastest) * 250)
        .then_some(total)
}
#[test]
fn short_serialized_deltas_warn_before_a_large_refresh() {
    let t = Instant::now();
    let mut path = Window::default();
    for i in 0..3 {
        let start = t + Duration::from_millis(i * 16);
        path.started = Some(start);
        path.finish(start + Duration::from_millis(3), 540);
    }
    let load = path.load(t + Duration::from_millis(36));
    assert_eq!(refresh_risk([load, load].into_iter(), 86_000), Some(2880));
    assert_eq!(
        refresh_risk([load, Load::default()].into_iter(), 86_000),
        None
    );
    assert_eq!(refresh_risk([load, load].into_iter(), 20_000), None);
}
#[test]
fn refresh_pressure_needs_recent_evidence_from_every_path_and_an_oversized_key() {
    let mut w = Window::default();
    let t = Instant::now();
    for n in 0..3 {
        w.started = Some(t + Duration::from_millis(n * 20));
        let end = t + Duration::from_millis(n * 20 + 8);
        w.finish(end, 1500);
        let sample = w.load(end);
        assert_eq!(
            refresh_risk([sample, sample].into_iter(), 60000),
            (n == 2).then_some(3000)
        );
        assert_eq!(refresh_risk([sample, sample].into_iter(), 30000), None);
        assert_eq!(
            refresh_risk([sample, Load::default()].into_iter(), 60000),
            None
        );
    }
    assert!(w.load(t + Duration::from_millis(200)).refresh.is_none());
    w.started = Some(t + Duration::from_millis(55));
    w.finish(t + Duration::from_millis(56), 1500);
    assert!(w.load(t + Duration::from_millis(57)).refresh.is_none());
}
// Keep the weighted path scheduler for comparably fast links. A blocked
// helper is probed again with a small delta instead of a large keyframe.
pub(super) fn prefer_ready<T: Copy>(
    paths: &mut Vec<(T, u32)>,
    load: impl Fn(T) -> Load,
    key: bool,
    bytes: usize,
) {
    if paths.len() < 2 {
        return;
    }
    let priority = |id: T| {
        let q = load(id);
        let delay = q
            .slow
            .or(q.refresh.filter(|_| key))
            .map_or(0, |kbps| bytes as u64 * 8 / u64::from(kbps.max(1)));
        // Avoid pinning a 200 ms key to a slower link just because the
        // faster one has a small delta in flight.
        if key {
            delay + u64::from(q.writing) * 18
        } else {
            u64::from(q.writing) * 2 + u64::from(delay > 35)
        }
    };
    let best = paths.iter().map(|p| priority(p.0)).min().unwrap();
    paths.retain(|p| priority(p.0) == best);
}
#[test]
fn emergency_needs_repeated_slow_writes_and_expires() {
    let mut w = Window::default();
    let t = Instant::now();
    for i in 1..=2 {
        w.started = Some(t + Duration::from_millis(40 * (i - 1)));
        let now = t + Duration::from_millis(40 * i);
        w.finish(now, 5000);
        assert_eq!(w.load(now).urgent, (i == 2).then_some(1000));
        let loads = [w.load(now); 2];
        assert_eq!(
            refresh_risk(loads.into_iter(), 140_000),
            (i == 2).then_some(2000)
        );
    }
    assert!(w.load(t + Duration::from_millis(300)).urgent.is_none());
}
#[test]
fn choose_idle_helper_then_probe_small_deltas_and_expire_slow_writes() {
    let now = Instant::now();
    let mut w = Window {
        started: Some(now),
        ..Default::default()
    };
    w.finish(now + Duration::from_millis(80), 10_000);
    assert_eq!(w.load(now + Duration::from_millis(80)).slow, Some(1000));
    let candidates = vec![(0, 512), (1, 512)];
    for (ms, bytes, n) in [(100, 50_000, 1), (100, 1024, 2), (2000, 50_000, 2)] {
        let mut paths = candidates.clone();
        let loads = [w.load(now + Duration::from_millis(ms)), Load::default()];
        prefer_ready(&mut paths, |i| loads[i], bytes > 10000, bytes);
        assert_eq!(paths.len(), n);
    }
    // Even sub-12ms deltas on a slower path can precede a large key.
    let mut keys = candidates.clone();
    prefer_ready(
        &mut keys,
        |id| Load {
            refresh: (id == 0).then_some(1500),
            ..Default::default()
        },
        true,
        100_000,
    );
    assert_eq!(keys, vec![(1, 512)]);
    let mut busy = candidates;
    prefer_ready(
        &mut busy,
        |i| Load {
            writing: i == 0,
            urgent: None,
            refresh: None,
            slow: None,
        },
        false,
        256,
    );
    assert_eq!(busy, [(1, 512)]);
}
