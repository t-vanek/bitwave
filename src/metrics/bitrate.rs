//! Sender policy. One decision per fresh network sample. The capture and
//! decoder drop counters deliberately never enter network congestion control.
use super::Counters;
use crate::video::{Color, Quality, negotiation::Offer};
use std::time::{Duration, Instant};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RateMode {
    #[default]
    Quality,
    Balanced,
    Smooth,
    Manual,
}

impl RateMode {
    pub const ALL: [Self; 4] = [Self::Quality, Self::Balanced, Self::Smooth, Self::Manual];
    pub fn label(self) -> &'static str {
        match self {
            Self::Quality => "Kvalita",
            Self::Balanced => "Vyvážený",
            Self::Smooth => "Plynulost",
            Self::Manual => "Manuální",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Self::Quality => "Upřednostní ostrost. Při nedostatku datového toku nejdřív sníží FPS.",
            Self::Balanced => "Při delším nedostatku datového toku střídá nižší FPS a menší obraz.",
            Self::Smooth => "Upřednostní snímky za sekundu. Nejdřív sníží rozlišení.",
            Self::Manual => {
                "Síť nebude měnit cílový tok, rozlišení ani FPS. Skutečný tok závisí na obsahu."
            }
        }
    }
    fn tuning(self) -> (u32, u32, u32) {
        // Mild reduction, critical reduction and recovery in percent.
        match self {
            Self::Quality => (5, 25, 20),
            Self::Balanced => (7, 30, 15),
            Self::Smooth => (8, 35, 10),
            Self::Manual => (0, 0, 0),
        }
    }
}

// Piecewise-linear pixel budgets at 60 FPS. Scale smoothly for odd-sized
// windows. These are quality guides, never guarantees of available bandwidth.
pub fn guide(offer: Offer) -> (u32, u32) {
    let (w, h) = offer.dimensions();
    let pixels = (u64::from(w) * u64::from(h)).min(7680 * 4320);
    let hdr = offer.color == Color::Hdr10;
    let levels = [
        (0u64, 0u64, 0u64),
        (1920 * 1080, 10_000, 4_000),
        (2560 * 1440, 18_000, 8_000),
        (3440 * 1440, 25_000, 10_000),
        (
            3840 * 2160,
            if hdr { 45_000 } else { 36_000 },
            if hdr { 20_000 } else { 16_000 },
        ),
        (7680 * 4320, 100_000, if hdr { 72_000 } else { 60_000 }),
    ];
    let mut lower = levels[0];
    for upper in &levels[1..] {
        if pixels <= upper.0 {
            let at = |a: u64, b: u64| {
                let rate = a + (b - a) * (pixels - lower.0) / (upper.0 - lower.0);
                ((rate * (30 + u64::from(offer.fps)) / 90 + 250) / 500 * 500).clamp(500, 100_000)
                    as u32
            };
            return (at(lower.1, upper.1), at(lower.2, upper.2));
        }
        lower = *upper;
    }
    (100_000, if hdr { 72_000 } else { 60_000 })
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct RateStatus {
    pub mode: RateMode,
    pub limit: u32,
    pub cap: u32,
    pub target: u32,
    pub floor: u32,
    pub actual: Option<u32>,
    pub tick: u64,
    pub sample_target: u32,
    pub capacity: Option<u32>,
    pub received: Option<u32>,
    pub capacity_limited: bool,
    pub recovery_ceiling: Option<u32>,
    pub network: &'static str,
    pub last_change: &'static str,
    pub previous: u32,
    pub changed_at: Option<Instant>,
}
impl RateStatus {
    pub fn constrained(self) -> bool {
        self.mode != RateMode::Manual && self.target > 0 && self.target < self.floor.min(self.limit)
    }
    fn change(&mut self, now: Instant, target: u32, reason: &'static str) {
        if target != self.target {
            self.previous = self.target;
            self.target = target;
            self.last_change = reason;
            self.changed_at = Some(now);
        }
    }
}

// A starting probe for an unknown relay is replaced by the measured
// video budget. Never let a peer set a target by reporting its own speed.
#[derive(Default)]
struct RelayBudget {
    copies: u32,
    generation: u64,
    cap: u32,
    healthy: u8,
    confirmed: u8,
    strained: u8,
}
impl RelayBudget {
    fn update(
        &mut self,
        link: super::LinkSample,
        limit: u32,
        fresh: bool,
        traffic: Option<u32>,
        previous: RateStatus,
        enabled: bool,
    ) -> u32 {
        if !enabled || !link.volunteer {
            *self = Self::default();
            return limit;
        }
        let copies = link.relay_fanout.max(1);
        if copies != self.copies || self.generation != link.relay_generation {
            *self = Self {
                copies,
                generation: link.relay_generation,
                // Leave headroom for audio and control until local writes
                // and receiver feedback give us evidence for a new probe.
                cap: (24_000 / copies).max(500).min(limit),
                ..Default::default()
            };
            return self.cap;
        }
        self.cap = self.cap.min(limit);
        if !fresh {
            return self.cap;
        }
        let busy = link.isolated_paths == 0
            && link.relay_offered >= 32768
            && link.backlogged()
            && link.relay_written < link.relay_offered * 9 / 10;
        let flow = traffic.is_some_and(|kbps| kbps >= (previous.target / 4).min(1500))
            && link.relay_offered >= 32768
            && link.relay_written >= link.relay_offered * 95 / 100
            && link.isolated_paths == 0
            && !link.busy
            && !link.downstream
            && link.network_drops == 0
            && link.paced_ticks < 3
            && !link.delay_rising
            && link.video_loss.is_none_or(|v| v < 1.);
        let corroborated = traffic.is_some_and(|kbps| kbps >= previous.target / 2)
            && link.receivers == link.viewers
            && link.viewers > 0
            && link
                .min_received_kbps
                .is_some_and(|v| v >= previous.target / 2)
            && link.min_received_fps.is_some_and(|v| v >= 8);
        self.confirmed = if flow && corroborated {
            self.confirmed.saturating_add(1)
        } else {
            0
        };
        self.healthy = if flow {
            self.healthy.saturating_add(1)
        } else {
            0
        };
        self.strained = if busy {
            self.strained.saturating_add(1)
        } else {
            0
        };
        if self.strained >= 2 {
            let measured = (u128::from(traffic.unwrap_or(previous.target).min(previous.target))
                * u128::from(link.relay_written)
                / u128::from(link.relay_offered)) as u32;
            self.cap = (measured * 11 / 10)
                .max(self.cap * 75 / 100)
                .max(500)
                .min(self.cap);
            self.strained = 0;
        } else if (self.confirmed >= 2 || self.healthy >= 4) && previous.target >= self.cap * 4 / 5
        {
            self.cap = (self.cap + (self.cap / if self.confirmed >= 2 { 4 } else { 10 }).max(500))
                .min(limit);
            self.healthy = 0;
            self.confirmed = 0;
        }
        self.cap
    }
}
// Remember a recent, working encoder setting, never an inferred line speed.
// The reference is usable only with the same participants and relay session.
#[derive(Default)]
struct Recovery {
    scope: (u32, u64, u64),
    reference: Option<(u32, Instant)>,
    clean: u8,
    last_probe: Option<Instant>,
    cooldown: Option<Instant>,
}
impl Recovery {
    fn observe(
        &mut self,
        now: Instant,
        link: super::LinkSample,
        target: u32,
        moving: bool,
        reset: bool,
    ) -> Option<u32> {
        let scope = (link.viewers, link.viewer_generation, link.relay_generation);
        if reset || scope != self.scope || link.viewers == 0 {
            *self = Self {
                scope,
                ..Default::default()
            };
            return None;
        }
        if link.backlogged()
            && self
                .last_probe
                .take()
                .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(4))
        {
            self.cooldown = Some(now + Duration::from_secs(10));
            self.reference = None;
        }
        if self
            .reference
            .is_some_and(|(_, t)| now.saturating_duration_since(t) > Duration::from_secs(75))
        {
            self.reference = None;
        }
        let clear = moving
            && !link.backlogged()
            && !link.downstream
            && !link.delay_rising
            && link.isolated_paths == 0
            && link.paced_ticks < 3
            && link.active_paths > 0
            && link.measured_paths == link.active_paths
            && link.offered_bytes >= 32768
            && link.served_bytes >= link.offered_bytes * 95 / 100
            && link.complete_video_feedback();
        self.clean = if clear {
            self.clean.saturating_add(1)
        } else {
            0
        };
        if self.clean < 2 || self.cooldown.is_some_and(|until| now < until) {
            return None;
        }
        if self.reference.is_none_or(|(ceiling, _)| target >= ceiling) {
            self.reference = Some((target, now));
            return None;
        }
        self.reference.map(|(ceiling, _)| ceiling)
    }
}

#[derive(Default)]
pub struct Rate {
    recovery: Recovery,
    relay: RelayBudget,
    status: RateStatus,
    tick: Option<u64>,
    mixed_interval: bool,
    rescue: bool,
    emergency_change: bool,
    last_sample: Option<(Instant, u64, u64)>,
    bad: u8,
    good: u8,
    remote: u8,
    shortfall: u8,
    clean_writes: u8,
    paths: (u32, u32, u32),
    // Filter the magnitude of background loss, not queue failures.
    loss: Option<f32>,
}

impl Rate {
    pub fn update(&mut self, q: Quality, actual: Offer, s: Counters, now: Instant) -> RateStatus {
        let mode = q.mode();
        let limit = q.kbps;
        let link = s.link;
        let fresh = self.tick != Some(s.network_tick);
        // Slider and policy changes can arrive many times between samples.
        // Consume the mixed interval only when the network clock advances.
        let edited =
            self.last_sample.is_some() && (self.status.limit != limit || self.status.mode != mode);
        let user_edit = edited || self.mixed_interval;
        if user_edit {
            self.relay.healthy = 0;
            self.relay.confirmed = 0;
            self.relay.strained = 0;
        }
        let motion = if fresh && link.volunteer && !user_edit {
            self.last_sample.and_then(|(at, frames, bytes)| {
                let dt = now.saturating_duration_since(at).as_secs_f64();
                ((0.5..=3.).contains(&dt) && s.frames.saturating_sub(frames) as f64 >= 8. * dt)
                    .then(|| (s.bytes.saturating_sub(bytes) as f64 * 0.008 / dt).round() as u32)
            })
        } else {
            None
        };
        let cap = self.relay.update(
            link,
            limit,
            fresh && !user_edit,
            motion,
            self.status,
            mode != RateMode::Manual,
        );
        let st = &mut self.status;
        let first = self.last_sample.is_none();
        if first || (st.mode == RateMode::Manual) != (mode == RateMode::Manual) {
            *st = RateStatus {
                mode,
                limit,
                target: limit,
                cap,
                network: if mode == RateMode::Manual {
                    "Manuální"
                } else {
                    "Měření"
                },
                last_change: if first {
                    "Zahájení přenosu"
                } else {
                    "Změna režimu"
                },
                ..Default::default()
            };
            self.recovery = Recovery::default();
            self.bad = 0;
            self.good = 0;
            self.remote = 0;
            self.loss = None;
            self.clean_writes = 0;
            self.shortfall = 0;
            self.mixed_interval = false;
            self.tick = Some(s.network_tick);
            self.last_sample = Some((now, s.frames, s.bytes));
        }
        if edited || first || mode == RateMode::Manual {
            self.rescue = false;
            self.emergency_change = false;
        }
        if edited {
            self.recovery = Recovery::default();
            st.recovery_ceiling = None;
        }
        st.tick = s.network_tick;
        st.received = link.received_kbps;
        let previous_target = st.target;
        if !fresh && edited {
            self.mixed_interval = true;
        }
        st.mode = mode;
        st.limit = limit;
        st.floor = guide(actual).1;
        if st.cap != cap {
            st.cap = cap;
            self.good = 0;
        }
        if st.target > cap || mode == RateMode::Manual {
            st.change(
                now,
                cap,
                if cap < limit {
                    "Limit dobrovolného relay"
                } else {
                    "Limit uživatele"
                },
            );
        }
        if mode != RateMode::Manual
            && !user_edit
            && let Some(k) = s.emergency
            && st.target > k.saturating_mul(2).max(4000)
            && st
                .changed_at
                .is_none_or(|t| now.saturating_duration_since(t) > Duration::from_millis(750))
        {
            st.change(
                now,
                k.saturating_mul(11)
                    .div_ceil(10)
                    .max(500)
                    .max(st.target / 15)
                    .min(st.target),
                "Přetížení všech cest",
            );
            self.good = 0;
            self.clean_writes = 0;
            self.emergency_change = true;
            self.rescue = true;
            st.recovery_ceiling = None;
        }
        if self.tick == Some(s.network_tick) {
            return *st;
        }
        self.tick = Some(s.network_tick);
        let (previous, frames, bytes) = self.last_sample.replace((now, s.frames, s.bytes)).unwrap();
        let dt = now.saturating_duration_since(previous);
        let active = s.frames > frames && s.bytes >= bytes;
        st.sample_target = if std::mem::take(&mut self.emergency_change) || self.mixed_interval {
            0
        } else {
            previous_target
        };
        self.mixed_interval = false;
        st.actual = (active && dt >= Duration::from_millis(250) && dt <= Duration::from_secs(3))
            .then(|| {
                (s.bytes.saturating_sub(bytes) as f64 * 0.008 / dt.as_secs_f64()).round() as u32
            });
        // An empirical video budget, not the physical uplink speed. Normalise
        // replicated frames and never infer spare capacity from a still image.
        let paths = (link.active_paths, link.measured_paths, link.relay_fanout);
        if paths != self.paths || user_edit || dt > Duration::from_secs(3) {
            self.shortfall = 0;
            self.clean_writes = 0;
            self.paths = paths;
            st.capacity = None;
        }
        st.capacity = st
            .actual
            .filter(|&kbps| !user_edit && link.offered_bytes > 0 && kbps >= previous_target * 2 / 3)
            .map(|kbps| {
                let value = (u128::from(kbps)
                    * u128::from(link.served_bytes.min(link.offered_bytes))
                    / u128::from(link.offered_bytes)) as u32;
                st.capacity.map_or(value, |old| {
                    ((u64::from(old) * 2 + u64::from(value)) / 3) as u32
                })
            });
        // A sustained deficit in completed video writes limits the size
        // of a probe. Never infer congestion from a static or undersized frame.
        let deficit = mode != RateMode::Manual
            && !user_edit
            && link.isolated_paths == 0
            && link.active_paths > 0
            && link.measured_paths == link.active_paths
            && link.offered_bytes >= 32_768
            && dt >= Duration::from_millis(500)
            && link.served_bytes < link.offered_bytes.saturating_mul(85) / 100
            && st.capacity.is_some_and(|v| v < previous_target * 9 / 10);
        self.shortfall = if deficit {
            self.shortfall.saturating_add(1)
        } else {
            0
        };
        st.capacity_limited = self.shortfall >= 3;
        let fps = s.frames.saturating_sub(frames) as f64 / dt.as_secs_f64().max(0.001);
        let moving = st.actual.is_some_and(|kbps| kbps > 0) && fps >= 8.;
        // Low-cadence sources may probe slowly when viewers actually
        // receive changing frames. A periodic key refresh does not qualify.
        let slow_motion = fps >= 3.
            && st.actual.is_some_and(|v| v > 0)
            && link.min_received_fps.is_some_and(|v| v >= 3)
            && link.receivers == link.viewers
            && link.viewers > 0
            && link.offered_bytes > 0
            && link.served_bytes >= link.offered_bytes * 97 / 100;
        // Freeze upward probes while every path is measurably slow.
        let draining_slow = self.rescue
            && (s.emergency.is_some() || link.slow_write_kbps.is_some_and(|k| k < 4500));
        if st.target >= cap {
            self.rescue = false;
        }
        let probe_pending = self
            .recovery
            .last_probe
            .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(4));
        st.recovery_ceiling = self
            .recovery
            .observe(
                now,
                link,
                previous_target,
                moving
                    && !draining_slow
                    && !st.capacity_limited
                    && st.actual.is_some_and(|k| k >= 250),
                user_edit
                    || dt < Duration::from_millis(500)
                    || dt > Duration::from_secs(3)
                    || mode == RateMode::Manual,
            )
            .map(|v| v.min(cap))
            .filter(|&v| v > st.target);
        let clean = !user_edit && mode != RateMode::Manual
            // A periodic refresh keyframe on a static desktop cannot prove
            // that a sustained stream will fit after motion resumes.
            && moving
            && st.actual.is_some_and(|kbps| kbps >= (previous_target/4).min(1_500))
            && link.offered_bytes >= 32_768
            && link.active_paths > 0
            && link.measured_paths == link.active_paths
            && link.strained_paths == 0
            && link.isolated_paths == 0
            && link.paced_ticks < 3
            && !link.busy
            && !link.downstream
            && !link.delay_rising
            && link.network_drops == 0
            && link.complete_video_feedback()
            && link.served_bytes >= link.offered_bytes.saturating_mul(97) / 100;
        self.clean_writes = if clean {
            self.clean_writes.saturating_add(1)
        } else {
            0
        };
        if mode == RateMode::Manual {
            return *st;
        }
        if dt > Duration::from_secs(3) || (!active && !link.backlogged()) {
            self.good = 0;
            self.bad = 0;
            self.remote = 0;
            self.loss = None;
            st.network = "Čekám na data";
            return *st;
        }
        let (mild, critical, grow) = mode.tuning();
        let ready = st
            .changed_at
            .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(2));
        // A single missing reference can retire a whole run of deltas.
        // Never feed that percentage directly into a packet-loss curve or
        // charge it twice when a full local queue already triggered a cut.
        let raw = link.video_loss.unwrap_or(0.).clamp(0., 100.);
        let raw = if link.viewers == 0 {
            raw
        } else if link.isolated_paths > 0
            || !link.backlogged()
                && link.active_paths > 1
                && link
                    .min_received_fps
                    .is_some_and(|v| v >= actual.fps * 2 / 3)
                && !link.delay_rising
                && !link.downstream
        {
            // A working alternate can already be carrying the requested
            // cadence. Keep the gaps visible without cutting all viewers.
            0.
        } else if !link.backlogged()
            && link.affected_viewers >= 2
            && link.coverage_viewers == link.viewers
            && link
                .min_received_fps
                .is_some_and(|fps| fps < actual.fps * 2 / 3)
        {
            raw.min(2.8)
        } else {
            raw.min(2.)
        };
        let loss = match link.video_loss {
            None => {
                self.loss = None;
                0.
            }
            Some(_) => {
                let measured = self.loss.map_or(raw, |avg| avg * 0.55 + raw * 0.45);
                self.loss = Some(measured);
                // Improvements take effect immediately. Waiting for the average
                // to decay would penalise precisely the first clean intervals.
                measured.min(raw)
            }
        };
        let pressure = link.backlogged();
        let remote_only = link.downstream && !pressure;
        self.remote = if remote_only {
            self.remote.saturating_add(1)
        } else {
            0
        };
        let severe = link.network_drops >= 5 || link.paced_ticks >= 18 || raw >= 10.;
        // Congestion confirmed by a queue is allowed to spend the full reserve.
        // On uncorroborated loss use an absolute, continuous discount from the
        // ceiling. Applying a multiplicative cut every second caused collapse.
        let penalty = loss_discount(if severe { raw } else { loss }, mild, critical);
        let advisory = if self.remote >= 2 { mild as f32 } else { 0. };
        let soft =
            (cap - ((cap as f32 * penalty.max(advisory) / 100.).round() as u32).min(cap)).max(500);
        let soft = if st.capacity_limited && !pressure {
            // Bound any correction to 5% per interval and leave 10% probe
            // headroom above the observed budget. Queue failures take priority.
            let budget = st.capacity.unwrap_or(st.target);
            // The estimate depends on our own output. A persistent ratio
            // error alone must never compound down to the minimum bitrate.
            let cautious = (budget.saturating_mul(11) / 10)
                .max(st.target * 95 / 100)
                .max(cap * 80 / 100)
                .max(500);
            soft.min(cautious.min(st.target))
        } else {
            soft
        };
        let noisy = penalty > 0.0 || remote_only || st.capacity_limited;
        let cut = pressure || st.target > soft;
        if cut {
            self.good = 0;
            self.bad = self.bad.saturating_add(1);
            let reason = if link.network_drops >= 5 {
                "Výpadky odesílání"
            } else if link.paced_ticks >= 6 {
                "Všechny cesty jsou vytížené"
            } else if link.queue_delay {
                "Růst fronty a odezvy"
            } else if pressure {
                "Síťová fronta"
            } else if st.capacity_limited {
                "Nedostatečný odtok videa"
            } else if advisory >= penalty && remote_only {
                "Zpětná vazba pomocníka"
            } else {
                "Vynechané snímky u diváků"
            };
            st.network = if link.paced_ticks >= 6 {
                "Čekání na odtok videa"
            } else if severe {
                "Vysoké ztráty"
            } else if pressure {
                "Tlak na frontu"
            } else if st.capacity_limited {
                "Omezená kapacita videa"
            } else if remote_only {
                "Omezený pomocník"
            } else {
                "Kolísání sítě"
            };
            let failed_probe = pressure && probe_pending;
            if failed_probe || ready && (severe || self.bad >= 2 || self.remote >= 2) {
                let next = if pressure {
                    let decrease = if severe {
                        critical
                    } else if link.network_drops >= 2 || link.queue_delay {
                        15
                    } else {
                        mild
                    };
                    let ordinary =
                        (st.target * (100 - decrease.max(penalty.round() as u32)) / 100).max(500);
                    if let Some(budget) = link.slow_write_kbps.filter(|_| {
                        link.paced_ticks >= 18
                            && link.viewers > 0
                            && link.active_paths > 0
                            && !user_edit
                            && dt >= Duration::from_millis(500)
                            && dt <= Duration::from_secs(2)
                    }) {
                        // Only local, sustained, all-route pressure warrants
                        // a fast cut. Leave room for content-dependent CQP.
                        ordinary.min((budget.saturating_mul(13) / 10).max(st.target / 4).max(500))
                    } else {
                        ordinary
                    }
                } else {
                    soft
                };
                // Ignore tiny changes in the loss estimate. They would discard
                // useful quantizer samples at each GOP.
                if pressure || st.target - next >= (st.target / 100).max(1) {
                    st.change(now, next, reason);
                }
            }
        } else {
            self.bad = 0;
            // A second sample at the same impaired ceiling is not evidence
            // that a higher target is safe. Count only real room for growth.
            self.good =
                if !draining_slow && st.target < soft && !user_edit && (moving || slow_motion) {
                    self.good.saturating_add(1)
                } else {
                    0
                };
            st.network = if !moving && !slow_motion && st.target < soft {
                "Čekám na pohyb obrazu"
            } else if severe {
                "Vysoké ztráty"
            } else if remote_only {
                "Omezený pomocník"
            } else if link.isolated_paths > 0 {
                "Přesměrování videa"
            } else if st.capacity_limited {
                "Omezená kapacita videa"
            } else if noisy {
                "Ztráty bez růstu fronty"
            } else if link.delay_rising {
                "Vyšší odezva"
            } else if link.video_loss.is_none() {
                "Bez vzorku ztrát"
            } else {
                "Stabilní"
            };
            // Keep probing under advisory warnings. A weak helper must not
            // keep the stream at the previous relay budget after a path change.
            let required = if noisy || !moving { 3 } else { 2 };
            // At most one bounded probe per second. New pressure cancels
            // this path immediately and disables retries during the cooldown.
            let probe = st.recovery_ceiling.filter(|_| {
                !noisy
                    && self.good > 0
                    && st.changed_at.is_none_or(|t| {
                        now.saturating_duration_since(t) >= Duration::from_millis(950)
                    })
            });
            if let Some(ceiling) = probe {
                let step = if self.rescue && link.complete_video_feedback() {
                    st.target.min(cap / 4).max(500)
                } else {
                    (st.target * (grow + 20) / 100).min(cap * 15 / 100).max(500)
                };
                let next = (st.target + step).min(ceiling).min(soft);
                if next > st.target {
                    st.change(now, next, "Návrat k ověřenému cíli");
                    self.recovery.last_probe = Some(now);
                    self.good = 0;
                }
            } else if ready && self.good >= required {
                let pct = if !moving || noisy || link.delay_rising || link.video_loss.is_none() {
                    10
                } else {
                    grow
                };
                // After a deep cut, percentage-only growth can strand 4K
                // below its guide for half a minute even after queues drain.
                // Require consecutive measured writes, cap probes by mode
                // and never accelerate on partial feedback or an idle screen.
                let extra = if self.clean_writes >= 3 && !noisy {
                    (cap / 10).min(st.target * (grow + 15) / 100)
                } else {
                    0
                };
                let next = (st.target + (st.target * pct / 100).max(500).max(extra)).min(soft);
                if soft == cap || next - st.target >= (st.target / 100).max(1) {
                    st.change(
                        now,
                        next,
                        if noisy {
                            "Zkouška vyššího toku"
                        } else if extra > (st.target * pct / 100).max(500) {
                            "Obnova po uvolnění front"
                        } else {
                            "Obnova kvality"
                        },
                    );
                }
                self.good = 0;
            }
        }
        *st
    }
}

// Piecewise-linear percent loss -> percent reserve. Matching endpoints on
// both sides of each breakpoint avoids treating 3.99% and 4% differently.
fn loss_discount(loss: f32, mild: u32, critical: u32) -> f32 {
    let mut lower = (1., 0.);
    for upper in [
        (2., mild as f32),
        (4., 15.),
        (12., critical as f32),
        (35., 65.),
        (100., 98.),
    ] {
        if loss <= upper.0 {
            let progress = ((loss - lower.0) / (upper.0 - lower.0)).clamp(0., 1.);
            return lower.1 + progress * (upper.1 - lower.1);
        }
        lower = upper;
    }
    98.
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        metrics::LinkSample, metrics::Metrics, metrics::Priority, video::adapt::Adaptation,
    };

    fn mode() -> Offer {
        Offer::new(
            (3440, 1440),
            Quality {
                height: 1440,
                ..Default::default()
            },
        )
    }
    fn prefs(limit: u32, mode: RateMode) -> Quality {
        let mut q = Quality {
            height: 1440,
            kbps: limit,
            ..Default::default()
        };
        q.set_mode(mode);
        q
    }
    fn tick(r: &mut Rate, q: Quality, start: Instant, t: u64, link: LinkSample) -> RateStatus {
        r.update(
            q,
            mode(),
            Counters {
                network_tick: t,
                frames: t * 60,
                bytes: t * 2_500_000,
                link,
                ..Default::default()
            },
            start + Duration::from_secs(t),
        )
    }

    fn flowing() -> LinkSample {
        LinkSample {
            viewers: 2,
            receivers: 2,
            coverage_viewers: 2,
            viewer_generation: 73,
            active_paths: 2,
            measured_paths: 2,
            min_received_fps: Some(58),
            min_received_kbps: Some(2800),
            video_loss: Some(0.),
            served_bytes: 420_000,
            offered_bytes: 420_000,
            ..Default::default()
        }
    }

    #[test]
    fn fast_brake_needs_all_paths_and_local_pacing_and_respects_manual() {
        for (auto, ticks, speed, expected) in [
            (true, 30, Some(2000), 6250),
            (true, 30, None, 18750),
            (true, 0, Some(2000), 25000),
            (false, 30, Some(2000), 25000),
        ] {
            let q = prefs(
                25000,
                if auto {
                    RateMode::Quality
                } else {
                    RateMode::Manual
                },
            );
            let mut rate = Rate::default();
            let start = Instant::now();
            for t in 0..4 {
                tick(&mut rate, q, start, t, flowing());
            }
            let status = tick(
                &mut rate,
                q,
                start,
                4,
                LinkSample {
                    paced_ticks: ticks,
                    slow_write_kbps: speed,
                    ..flowing()
                },
            );
            assert_eq!(status.target, expected);
        }
    }

    #[test]
    fn fast_return_is_bounded_and_stops_immediately_on_a_failed_probe() {
        let start = Instant::now();
        let q = prefs(25_000, RateMode::Quality);
        let mut r = Rate::default();
        let mut reduced = 0;
        for t in 0..=8 {
            let mut l = flowing();
            if t >= 4 {
                l.paced_ticks = 40;
            }
            reduced = tick(&mut r, q, start, t, l).target;
        }
        let first = tick(&mut r, q, start, 9, flowing());
        assert_eq!(first.recovery_ceiling, None);
        let probe = tick(&mut r, q, start, 10, flowing());
        assert_eq!(probe.recovery_ceiling, Some(25_000));
        assert_eq!(probe.last_change, "Návrat k ověřenému cíli");
        assert!(probe.target > reduced && probe.target <= reduced * 14 / 10);
        let mut blocked = flowing();
        blocked.paced_ticks = 25;
        let failed = tick(&mut r, q, start, 11, blocked);
        assert!(failed.target < probe.target);
        for t in 12..=20 {
            let st = tick(&mut r, q, start, t, flowing());
            assert!(st.recovery_ceiling.is_none() && st.target <= q.kbps);
        }
    }

    #[test]
    fn prolonged_write_deficit_suspends_but_does_not_erase_the_reference() {
        let start = Instant::now();
        let q = prefs(25_000, RateMode::Quality);
        let mut r = Rate::default();
        for t in 0..=20 {
            let mut l = flowing();
            if t >= 6 {
                l.paced_ticks = 40;
                l.served_bytes = 12_000;
            }
            let s = tick(&mut r, q, start, t, l);
            if t == 20 {
                assert!(s.capacity_limited && s.recovery_ceiling.is_none());
            }
        }
        tick(&mut r, q, start, 21, flowing());
        assert_eq!(
            tick(&mut r, q, start, 22, flowing()).recovery_ceiling,
            Some(25000)
        );
    }

    #[test]
    fn recovery_needs_fresh_local_writes_and_complete_evidence_on_the_same_route() {
        for case in 0..9 {
            let mut recovery = Recovery::default();
            let start = Instant::now();
            let mut l = flowing();
            for t in 0..4 {
                recovery.observe(start + Duration::from_secs(t), l, 25_000, true, false);
            }
            l.paced_ticks = 50;
            recovery.observe(start + Duration::from_secs(5), l, 18_000, true, false);
            let mut l = flowing();
            match case {
                0 => l.coverage_viewers = 1,
                1 => l.served_bytes = 900,
                2 => l.min_received_fps = Some(0),
                3 => l.viewer_generation += 1,
                4 => l.relay_generation += 1,
                5 => l.video_loss = Some(2.),
                _ => {}
            }
            for t in 6..10 {
                let elapsed = if case == 8 { t + 90 } else { t };
                let limit = recovery.observe(
                    start + Duration::from_secs(elapsed),
                    l,
                    8000,
                    case != 6,
                    case == 7,
                );
                assert_eq!(limit, None, "case {case}");
            }
        }
    }

    #[test]
    fn unrelated_quic_loss_does_not_change_video_budget() {
        let start = Instant::now();
        let q = prefs(25_000, RateMode::Quality);
        let mut r = Rate::default();
        let mut l = flowing();
        l.loss = Some(75.);
        for t in 0..=10 {
            assert_eq!(tick(&mut r, q, start, t, l).target, 25_000);
        }
        l.video_loss = Some(45.);
        l.affected_viewers = 1;
        for t in 11..=20 {
            assert!(tick(&mut r, q, start, t, l).target >= 23_750);
        }
        l.affected_viewers = 2;
        l.min_received_fps = Some(14);
        for t in 21..=25 {
            tick(&mut r, q, start, t, l);
        }
        let target = tick(&mut r, q, start, 26, l).target;
        assert!((22_500..23_750).contains(&target));
    }

    #[test]
    fn incomplete_video_feedback_never_enables_either_fast_path() {
        let q = prefs(25_000, RateMode::Quality);
        let start = Instant::now();
        for case in 0..4 {
            let mut r = Rate::default();
            let mut previous = q.kbps;
            for t in 0..=24 {
                let mut l = flowing();
                if (5..=16).contains(&t) {
                    l.paced_ticks = 40;
                }
                if t >= 17 {
                    match case {
                        0 => l.coverage_viewers = 1,
                        1 => l.receivers = 1,
                        2 => l.min_received_fps = Some(0),
                        _ => l.min_received_kbps = Some(0),
                    }
                }
                let s = tick(&mut r, q, start, t, l);
                if t >= 17 {
                    assert!(s.recovery_ceiling.is_none());
                    assert!(
                        s.target <= previous + (previous / 5).max(500),
                        "case {case}, t={t}"
                    );
                }
                previous = s.target;
            }
        }
    }

    #[test]
    fn confirmed_writes_speed_recovery_without_trusting_an_idle_path() {
        let q = prefs(25_000, RateMode::Quality);
        let start = Instant::now();
        for (measured, fps) in [(true, 60), (false, 60), (true, 1)] {
            let mut r = Rate::default();
            let mut s = Counters::default();
            let mut rate = RateStatus::default();
            for t in 0..=32 {
                s.network_tick = t;
                s.frames += fps;
                s.bytes += u64::from(rate.target) * 125;
                s.link = LinkSample {
                    video_loss: Some(0.),
                    viewers: 1,
                    receivers: 1,
                    coverage_viewers: 1,
                    min_received_fps: Some(fps as u32),
                    min_received_kbps: Some(rate.target),
                    active_paths: 1,
                    measured_paths: u32::from(measured),
                    network_drops: if t <= 14 { 6 } else { 0 },
                    offered_bytes: if measured {
                        u64::from(rate.target) * 125
                    } else {
                        0
                    },
                    served_bytes: if measured {
                        u64::from(rate.target) * 125
                    } else {
                        0
                    },
                    ..Default::default()
                };
                rate = r.update(q, mode(), s, start + Duration::from_secs(t));
            }
            if measured && fps >= 8 {
                assert!(rate.target >= 20_000);
            } else {
                assert!(rate.target < 20_000);
            }
        }
    }

    #[test]
    fn sustained_video_write_deficit_limits_growth_then_releases() {
        let start = Instant::now();
        let mut r = Rate::default();
        let q = prefs(25_000, RateMode::Quality);
        let mut link = LinkSample {
            offered_bytes: 2_500_000,
            served_bytes: 1_000_000,
            active_paths: 1,
            measured_paths: 1,
            video_loss: Some(0.),
            ..Default::default()
        };
        for t in 0..=6 {
            let status = tick(&mut r, q, start, t, link);
            if t < 3 {
                assert!(!status.capacity_limited);
                assert_eq!(status.target, 25_000);
            }
        }
        assert!(r.status.capacity_limited && r.status.target < 25_000);
        for t in 7..=100 {
            tick(&mut r, q, start, t, link);
        }
        assert!(r.status.target >= 20_000);
        link.served_bytes = link.offered_bytes;
        for t in 101..=108 {
            tick(&mut r, q, start, t, link);
        }
        assert!(!r.status.capacity_limited);
        assert_eq!(r.status.target, 25_000);
    }

    #[test]
    fn background_loss_is_continuous_and_recovers_without_a_perfect_network() {
        let start = Instant::now();
        let q = prefs(25000, RateMode::Quality);
        let mut minima = vec![];
        for loss in [3.99, 4.0, 4.01] {
            let mut r = Rate::default();
            for sec in 0..=50 {
                tick(
                    &mut r,
                    q,
                    start,
                    sec,
                    LinkSample {
                        video_loss: Some(loss),
                        ..Default::default()
                    },
                );
            }
            minima.push(r.status.target);
            assert!(r.status.target > 21_000);
            for sec in 51..=80 {
                tick(
                    &mut r,
                    q,
                    start,
                    sec,
                    LinkSample {
                        video_loss: Some(2.),
                        ..Default::default()
                    },
                );
            }
            assert_eq!(r.status.target, 23_750);
        }
        assert!(minima[0].abs_diff(minima[2]) < 40);
        let high = Offer {
            native: (7680, 4320),
            height: 4320,
            fps: 15,
            ..mode()
        };
        assert_eq!(
            guide(high),
            guide(Offer {
                native: (7682, 4320),
                ..high
            })
        );
        assert_eq!(guide(high), (50_000, 30_000));
    }

    #[test]
    fn auto_edits_keep_congestion_and_measure_against_previous_target() {
        let mut r = Rate::default();
        let start = Instant::now();
        let busy = LinkSample {
            network_drops: 6,
            offered_bytes: 10,
            served_bytes: 8,
            ..Default::default()
        };
        let q = prefs(25000, RateMode::Quality);
        for t in 0..=3 {
            tick(&mut r, q, start, t, busy);
        }
        let prior = r.status;
        assert_eq!(prior.target, 14062);
        assert_eq!(prior.capacity, Some(16000));
        assert_eq!(prior.sample_target, 18750);
        let edited = tick(&mut r, prefs(24500, RateMode::Balanced), start, 3, busy);
        assert_eq!(edited.target, prior.target);
        assert_eq!(edited.changed_at, prior.changed_at);
        assert_eq!(
            tick(&mut r, prefs(9000, RateMode::Balanced), start, 3, busy).target,
            9000
        );
        assert_eq!(
            tick(&mut r, prefs(24500, RateMode::Manual), start, 3, busy).target,
            24500
        );
    }

    #[test]
    fn mid_interval_limit_edits_skip_one_sample_and_recover() {
        let start = Instant::now();
        let mut r = Rate::default();
        let first = prefs(25_000, RateMode::Quality);
        let edited = prefs(15_000, RateMode::Balanced);
        let link = LinkSample {
            offered_bytes: 1_000_000,
            served_bytes: 900_000,
            ..Default::default()
        };
        tick(&mut r, first, start, 0, link);
        assert_eq!(tick(&mut r, first, start, 1, link).capacity, Some(18_000));
        assert_eq!(tick(&mut r, edited, start, 1, link).target, 15_000);
        tick(&mut r, edited, start, 1, link);
        let mixed = tick(&mut r, edited, start, 2, link);
        assert_eq!((mixed.capacity, mixed.sample_target), (None, 0));
        let next = tick(&mut r, edited, start, 3, link);
        assert_eq!((next.capacity, next.sample_target), (Some(18_000), 15_000));
    }

    #[test]
    fn ongoing_helper_reports_allow_growth_after_relay_exit() {
        let mut r = Rate::default();
        let start = Instant::now();
        let q = prefs(45_000, RateMode::Quality);
        for sec in 0..=100 {
            let s = tick(
                &mut r,
                q,
                start,
                sec,
                LinkSample {
                    volunteer: sec <= 6,
                    relay_fanout: 3,
                    downstream: sec > 6,
                    ..Default::default()
                },
            );
            if sec <= 6 {
                assert_eq!(s.target, 8000);
            }
        }
        assert_eq!(r.status.target, 42750);
    }

    #[test]
    fn relay_probes_require_local_bytes_and_survive_missing_feedback() {
        let start = Instant::now();
        let q = prefs(45000, RateMode::Quality);
        let mut rate = Rate::default();
        let mut link = LinkSample {
            volunteer: true,
            relay_fanout: 2,
            viewers: 2,
            receivers: 2,
            min_received_kbps: Some(12_000),
            min_received_fps: Some(30),
            received_kbps: Some(12_000),
            received_fps: Some(30),
            ..Default::default()
        };
        for t in 0..=9 {
            assert_eq!(tick(&mut rate, q, start, t, link).cap, 12_000);
        }
        link.relay_offered = 1_000_000;
        link.relay_written = 1_000_000;
        for t in 10..=11 {
            tick(&mut rate, q, start, t, link);
        }
        assert_eq!(rate.status.cap, 15_000);
        link.received_kbps = None;
        link.receivers = 0;
        for t in 12..=65 {
            tick(&mut rate, q, start, t, link);
        }
        assert_eq!(rate.status.target, 45000);
        link.busy = true;
        link.relay_written = 400000;
        for t in 66..=67 {
            tick(&mut rate, q, start, t, link);
        }
        assert!(rate.status.cap < 45000);
        link.relay_generation = 11;
        assert_eq!(tick(&mut rate, q, start, 67, link).cap, 12_000);
        link.relay_fanout = 1;
        assert_eq!(tick(&mut rate, q, start, 68, link).cap, 24000);
        assert_eq!(
            tick(&mut rate, prefs(45000, RateMode::Manual), start, 69, link).target,
            45000
        );
    }

    #[test]
    fn fast_probe_requires_every_viewer_twice() {
        let start = Instant::now();
        let q = prefs(45000, RateMode::Quality);
        let mut r = Rate::default();
        for t in 0..=3 {
            let link = LinkSample {
                volunteer: true,
                relay_fanout: 1,
                viewers: 3,
                receivers: 3,
                relay_offered: 2_500_000,
                relay_written: 2_500_000,
                received_kbps: Some(15000),
                received_fps: Some(60),
                min_received_kbps: Some(if t == 1 { 0 } else { 14000 }),
                min_received_fps: Some(60),
                ..Default::default()
            };
            assert_eq!(
                tick(&mut r, q, start, t, link).cap,
                if t == 3 { 30000 } else { 24000 }
            );
        }
    }
    #[test]
    fn refresh_frames_hold_target_until_motion_resumes() {
        let start = Instant::now();
        let q = prefs(25_000, RateMode::Quality);
        let mut r = Rate::default();
        tick(&mut r, q, start, 0, Default::default());
        let reduced = tick(
            &mut r,
            q,
            start,
            1,
            LinkSample {
                network_drops: 6,
                ..Default::default()
            },
        )
        .target;
        for t in 2..=13 {
            let s = Counters {
                network_tick: t,
                frames: 59 + t + (t.saturating_sub(11)) * 59,
                bytes: t * 2_500_000,
                ..Default::default()
            };
            let rate = r.update(q, mode(), s, start + Duration::from_secs(t));
            if t <= 12 {
                assert_eq!(rate.target, reduced);
            } else {
                assert!(rate.target > reduced);
            }
        }
    }

    #[test]
    fn slow_source_probes_only_with_evidence_of_delivery() {
        let mut rate = Rate::default();
        let q = prefs(25_000, RateMode::Quality);
        let start = Instant::now();
        for t in 0..=7 {
            let link = LinkSample {
                network_drops: if t == 1 { 6 } else { 0 },
                viewers: 1,
                receivers: 1,
                min_received_fps: Some(if t < 5 { 1 } else { 4 }),
                offered_bytes: 50000,
                served_bytes: 50000,
                ..Default::default()
            };
            let s = Counters {
                network_tick: t,
                frames: t * 4,
                bytes: t * 50000,
                link,
                ..Default::default()
            };
            let result = rate.update(q, mode(), s, start + Duration::from_secs(t));
            if (1..=6).contains(&t) {
                assert_eq!(result.target, 18750);
            }
            if t == 7 {
                assert_eq!(result.target, 20625);
            }
        }
    }

    #[test]
    fn idle_relay_and_late_samples_cannot_probe_the_ceiling() {
        let q = prefs(45000, RateMode::Quality);
        let mut r = Rate::default();
        let start = Instant::now();
        for t in 0..=15 {
            let link = LinkSample {
                volunteer: true,
                relay_fanout: 1,
                relay_written: 425000,
                relay_offered: 425000,
                received_kbps: Some(100000),
                received_fps: Some(60),
                viewers: 1,
                receivers: 1,
                ..Default::default()
            };
            let (seconds, frames) = if t < 8 { (t, t) } else { (4 * t, 60 * t) };
            let s = Counters {
                network_tick: t,
                frames,
                bytes: t * 4_000_000,
                link,
                ..Default::default()
            };
            assert_eq!(
                r.update(q, mode(), s, start + Duration::from_secs(seconds))
                    .cap,
                24000
            );
        }
    }

    #[test]
    fn history_is_bounded_even_for_constant_video_and_resets_per_stream() {
        let m = Metrics::default();
        let mut r = Rate::default();
        let start = Instant::now();
        for n in 0..=100 {
            let status = tick(
                &mut r,
                prefs(25_000, RateMode::Quality),
                start,
                n,
                LinkSample::default(),
            );
            m.rate_status(status);
            m.rate_status(status);
        }
        let history = m.rate_history();
        assert_eq!(history.len(), 60);
        assert_eq!((history[0].tick, history[59].tick), (41, 100));
        m.new_stream();
        assert!(m.rate_history().is_empty());
    }

    #[test]
    fn guides_depend_on_size_color_and_frame_rate() {
        for ((w, h), color, expected) in [
            ((1920, 1080), Color::Sdr8, (10000, 4000)),
            ((2560, 1440), Color::Sdr10, (18000, 8000)),
            ((3440, 1440), Color::Sdr8, (25000, 10000)),
            ((3840, 2160), Color::Sdr8, (36000, 16000)),
            ((3840, 2160), Color::Hdr10, (45000, 20000)),
        ] {
            let at60 = Offer {
                native: (w, h),
                height: h,
                color,
                ..mode()
            };
            assert_eq!(guide(at60), expected);
            assert!(guide(Offer { fps: 30, ..at60 }).1 < expected.1);
        }
    }

    #[test]
    fn rate_responds_to_congestion_then_recovers() {
        let start = Instant::now();
        for (strategy, mild, critical, recovery) in [
            (RateMode::Quality, 5, 25, 20),
            (RateMode::Balanced, 7, 30, 15),
            (RateMode::Smooth, 8, 35, 10),
        ] {
            let q = prefs(25000, strategy);
            for (loss, cut) in [(2., mild), (4., 15), (12., critical)] {
                let mut rate = Rate::default();
                let event = LinkSample {
                    video_loss: Some(loss),
                    ..Default::default()
                };
                let ok = LinkSample {
                    video_loss: Some(0.6),
                    ..Default::default()
                };
                tick(&mut rate, q, start, 0, ok);
                let first = tick(&mut rate, q, start, 1, event);
                if cut != critical {
                    assert_eq!(first.target, q.kbps);
                }
                let bad = tick(&mut rate, q, start, 2, event);
                assert_eq!(bad.target, q.kbps * (100 - cut) / 100);
                assert_eq!(tick(&mut rate, q, start, 2, event), bad);
                assert_eq!(tick(&mut rate, q, start, 3, ok).target, bad.target);
                let recovered = tick(&mut rate, q, start, 4, ok);
                assert_eq!(
                    recovered.target,
                    (bad.target * (100 + recovery) / 100).min(q.kbps)
                );
                assert_eq!(recovered.actual, Some(20000));
                for n in 5..=18 {
                    tick(&mut rate, q, start, n, ok);
                }
                assert_eq!(rate.status.target, q.kbps);
            }
        }
    }
    #[test]
    fn relay_budget_and_remote_congestion() {
        let start = Instant::now();
        let q = prefs(45000, RateMode::Quality);
        let mut rate = Rate::default();
        let relay = LinkSample {
            volunteer: true,
            relay_fanout: 3,
            ..Default::default()
        };
        assert_eq!(tick(&mut rate, q, start, 0, relay).target, 8000);
        let advisory = LinkSample {
            downstream: true,
            ..relay
        };
        for n in 1..=35 {
            tick(&mut rate, q, start, n, advisory);
        }
        assert_eq!(rate.status.target, 7600);
        for n in 36..=75 {
            tick(&mut rate, q, start, n, Default::default());
        }
        assert_eq!(rate.status.target, q.kbps);
        assert_eq!(
            tick(&mut rate, prefs(500, RateMode::Quality), start, 76, relay).target,
            500
        );
    }

    #[test]
    fn gpu_and_decode_skips_cannot_create_network_drops() {
        let m = Metrics::default();
        m.gpu_skip();
        m.skip();
        let s = m.snapshot();
        assert_eq!((s.skipped, s.gpu_skips, s.network_drops), (2, 1, 0));
        m.network_drop();
        let s = m.snapshot();
        assert_eq!((s.skipped, s.gpu_skips, s.network_drops), (3, 1, 1));
        m.new_stream();
        assert_eq!(m.snapshot().gpu_skips, 0);
    }
    #[test]
    fn overload_never_escapes_bounds_and_manual_wins_immediately() {
        let mut rate = Rate::default();
        let start = Instant::now();
        let q = prefs(25000, RateMode::Smooth);
        let event = LinkSample {
            network_drops: 10,
            busy: true,
            ..Default::default()
        };
        for t in 0..=45 {
            let status = tick(&mut rate, q, start, t, event);
            assert!((500..=q.kbps).contains(&status.target));
        }
        assert_eq!(rate.status.target, 500);
        for t in 46..60 {
            let status = tick(&mut rate, prefs(18000, RateMode::Manual), start, t, event);
            assert_eq!(status.target, 18000);
            assert!(!status.constrained());
        }
    }
    #[test]
    fn moderate_background_loss_does_not_collapse_the_stream() {
        let start = Instant::now();
        let mut rate = Rate::default();
        let q = prefs(25000, RateMode::Quality);
        for t in 0..=60 {
            tick(
                &mut rate,
                q,
                start,
                t,
                LinkSample {
                    video_loss: Some(2.),
                    ..Default::default()
                },
            );
        }
        assert!(rate.status.target >= q.kbps * 85 / 100);
    }
    #[test]
    fn pause_and_duplicate_ticks_are_not_evidence_of_recovery() {
        let start = Instant::now();
        let q = prefs(25_000, RateMode::Quality);
        let mut r = Rate::default();
        tick(&mut r, q, start, 0, Default::default());
        let a = tick(
            &mut r,
            q,
            start,
            1,
            LinkSample {
                network_drops: 10,
                ..Default::default()
            },
        );
        for t in 2..40 {
            let b = r.update(
                q,
                mode(),
                Counters {
                    network_tick: t,
                    frames: 60,
                    bytes: 2_500_000,
                    ..Default::default()
                },
                start + Duration::from_secs(t),
            );
            assert_eq!(a.target, b.target);
            assert!(b.actual.is_none());
        }
        assert_eq!(
            tick(&mut r, q, start, 90, Default::default()).target,
            a.target
        );
    }

    // Same 12 time series as the 0.89.5 review, including the two 8 Mb/s
    // cases. Capture misses go to the GPU counter, not a network flag.
    #[test]
    fn replay_bitrate_scenarios() {
        let trace = std::env::var_os("BITWAVE_RATE_TRACE").is_some();
        let durations = [40, 35, 40, 35, 110, 90, 90, 30, 40, 105, 60, 60];
        for (idx, end) in durations.into_iter().enumerate() {
            let limit = match idx {
                1 | 2 => 8000,
                9 => 45000,
                _ => 25000,
            };
            let q = prefs(limit, RateMode::Quality);
            let mut r = Rate::default();
            let mut adapt = Adaptation::default();
            let mut actual = mode();
            let mut c = Counters::default();
            let start = Instant::now();
            let mut min = limit;
            let mut changed = 0;
            let mut old = limit;
            for t in 0..=end {
                let ms = match idx {
                    0 => 85,
                    2 | 8 if t >= 2 => 85,
                    7 if t == 3 => 85,
                    _ => 10,
                };
                let loss = match idx {
                    5 if t > 3 => Some(0.6),
                    6 if t > 3 => None,
                    _ => Some(0.),
                };
                let gpu = match idx {
                    1 | 3 | 5 | 6 => t == 3,
                    4 => t > 0 && t <= 12 && t % 3 == 0,
                    _ => false,
                };
                c.gpu_skips += u64::from(gpu);
                c.skipped = c.gpu_skips;
                c.frames = t * 60;
                c.bytes = t * 1_000_000;
                c.network_tick = t + 1;
                c.link = LinkSample {
                    rtt_ms: Some(ms),
                    delay_rising: ms == 85 && idx != 0 && t <= 4,
                    loss,
                    video_loss: loss,
                    volunteer: idx == 9 && t <= 6,
                    relay_fanout: 3,
                    downstream: idx == 10 && (2..=7).contains(&t),
                    ..Default::default()
                };
                let now = start + Duration::from_secs(t);
                c.rate = r.update(q, actual, c, now);
                actual = adapt.update(now, mode(), Some(actual), Priority::Smooth, c, false);
                min = min.min(c.rate.target);
                if old != c.rate.target {
                    changed = t;
                    old = c.rate.target;
                }
                if trace {
                    println!(
                        "RATE896;{idx};{t};{limit};{};{};{}",
                        c.rate.target, actual.height, actual.fps
                    );
                }
            }
            println!("CASE896 {idx} min={min} last={old} changed={changed}");
            assert_eq!(old, limit);
            assert_eq!(actual, mode());
            match idx {
                9 => {
                    assert_eq!(min, 8000);
                    assert!(changed <= 28);
                }
                10 => assert_eq!(min, 23750),
                _ => assert_eq!(min, limit),
            }
        }
    }
}
