use super::*;
use crate::metrics::{Edge, LinkSample};

#[derive(Default)]
pub(super) struct LinkQuality {
    pub(super) economy_support: Option<u64>,
    pub(super) economy: ViewerTier,
    previous: Option<(u64, u64, u64, u64)>,
    baseline_ms: Option<f64>,
    video_active: bool,
    direct: bool,
    reroute: bool,
    cooldown: u8,
    offered_bytes: u64,
    path_penalty: u32,
    drops: u64,
    fresh_report: bool,
    delivery: Option<(Instant, Delivery)>,
    pending_delivery: bool,
    cursor: Option<VideoCursor>,
    coverage: Option<(u64, u64)>,
    cost: Option<u32>,
    report: Option<(Instant, Feedback)>,
    rate: u32,
    bad: u8,
    proposal: Option<Instant>,
    stream: u64,
}

// Require agreement between receiver progress and local evidence.
// A slow helper on its own does not imply a slow viewer.
#[derive(Default)]
pub(super) struct ViewerTier {
    stream: Option<u64>,
    weak: u8,
    good: u8,
    missing: u8,
    pub wanted: bool,
    pub active: bool,
}
impl ViewerTier {
    pub fn observe(
        &mut self,
        stream: u64,
        capable: bool,
        delivery: Option<(u32, u32)>,
        best: u32,
        congested: bool,
    ) {
        if self.stream != Some(stream) {
            *self = Self {
                stream: Some(stream),
                ..Default::default()
            };
        }
        let Some((_, fps)) = delivery.filter(|_| capable) else {
            self.missing = self.missing.saturating_add(1);
            if !capable || self.missing >= 2 {
                self.weak = 0;
                self.good = 0;
                self.wanted = false;
            }
            return;
        };
        self.missing = 0;
        if best >= 12 && fps * 2 < best && congested {
            self.weak = self.weak.saturating_add(1);
            self.good = 0;
            // A near-stalled viewer with independent congestion evidence
            // should not spend a second extra feedback interval at 1 FPS.
            if self.weak >= 2 || (fps <= 3 && best >= 24) {
                self.wanted = true;
            }
        } else {
            self.weak = 0;
            self.good = if !congested && fps >= 8 && fps * 4 >= best * 3 {
                self.good.saturating_add(1)
            } else {
                0
            };
            if self.good >= 4 {
                self.wanted = false;
            }
        }
    }
}
#[test]
fn secondary_requires_capability_and_independent_local_pressure() {
    let mut tier = ViewerTier::default();
    for _ in 0..3 {
        tier.observe(5, true, Some((800, 5)), 50, false);
        assert!(!tier.wanted);
    }
    for _ in 0..2 {
        tier.observe(5, true, Some((800, 5)), 50, true);
    }
    assert!(tier.wanted);
    for _ in 0..4 {
        tier.observe(5, true, Some((1200, 50)), 50, false);
    }
    assert!(!tier.wanted);
    for _ in 0..2 {
        tier.observe(5, true, Some((800, 5)), 50, true);
    }
    tier.observe(6, true, None, 50, true);
    assert!(!tier.wanted);
    for _ in 0..3 {
        tier.observe(6, false, Some((800, 5)), 50, true);
    }
    assert!(!tier.wanted);
}
impl LinkQuality {
    // Each transport has its own moving reference. A stable path change
    // converges even when the new RTT is much higher than the old one.
    fn delay_rising(&mut self, ms: u64) -> bool {
        if ms == 0 {
            return false;
        }
        let ms = ms.min(60_000) as f64;
        let reference = self.baseline_ms.get_or_insert(ms);
        let elevated = ms > *reference * 1.35 + 15.;
        *reference += (ms - *reference) * 0.25;
        elevated
    }

    pub(super) fn video_attempt(&mut self, sent: bool, bytes: usize) {
        self.direct = true;
        self.route_attempt(sent, bytes);
    }

    pub(super) fn route_attempt(&mut self, sent: bool, bytes: usize) {
        self.offered_bytes = self.offered_bytes.saturating_add(bytes as u64);
        self.video_active = true;
        self.drops = self.drops.saturating_add(u64::from(!sent));
    }

    pub(super) fn available(&self, stream: u64) -> bool {
        self.cooldown == 0
            && !self
                .recent()
                .is_some_and(|r| r.stream == stream && r.forwarding && r.busy)
    }

    fn observe_video(
        &mut self,
        sample: &mut LinkSample,
        ms: u64,
        busy: bool,
        span: u64,
        missing: u64,
        delivered: Option<u64>,
    ) {
        // End-to-end gaps are counted once per viewer even if this viewer
        // was reached through a helper. General QUIC counters stay separate.
        if span > 0 && missing <= span {
            sample.expected_frames += span;
            sample.skipped_frames += missing;
            sample.coverage_viewers += 1;
            sample.affected_viewers += u32::from(missing > 0);
            if sample.expected_frames >= 8 {
                sample.video_loss =
                    Some(100. * sample.skipped_frames as f32 / sample.expected_frames as f32);
            }
        }
        let rising = self.delay_rising(ms);
        let active = std::mem::take(&mut self.video_active);
        let offered = std::mem::take(&mut self.offered_bytes);
        let dropped = std::mem::take(&mut self.drops);
        let direct = std::mem::take(&mut self.direct);
        let alternate = std::mem::take(&mut self.reroute);
        self.cooldown = self.cooldown.saturating_sub(1);
        // Draining a queue to which no new frame was assigned is not a
        // repeated failure of the stream. Direct recipients remain mandatory.
        if !active {
            self.path_penalty = self.path_penalty.saturating_sub(1);
            return;
        }
        sample.active_paths += 1;
        let isolate = alternate && !direct && (busy || dropped > 0);
        if isolate {
            self.cooldown = 2;
            sample.isolated_paths += 1;
        }
        if !isolate && let Some(bytes) = delivered {
            sample.offered_bytes = sample.offered_bytes.saturating_add(offered);
            sample.served_bytes = sample.served_bytes.saturating_add(bytes.min(offered));
        }
        let measured = direct && span >= 8 && offered > 0;
        let loss = if measured {
            100. * missing as f32 / span as f32
        } else {
            0.
        };
        let strained = dropped > 0 || busy || (measured && loss >= 2.);
        sample.strained_paths += u32::from(strained);
        // A gap observed after forwarding cannot be attributed to an
        // individual helper. Only direct paths receive this penalty.
        self.path_penalty = if strained {
            (1 + u32::from(busy || dropped > 0) * 4 + if measured { (loss / 3.) as u32 } else { 0 })
                .min(12)
        } else {
            self.path_penalty.saturating_sub(1)
        };
        // Failed routing is still visible in the drop counter and repair
        // path. Do not penalise other links before trying a healthy relay.
        if isolate {
            return;
        }
        sample.network_drops = sample.network_drops.max(dropped);
        sample.busy |= busy;
        sample.delay_rising |= rising;
        sample.queue_delay |= busy && rising;
        if delivered.is_some() && offered > 0 {
            sample.measured_paths += 1;
        }
    }

    pub(super) fn receive_delivery(&mut self, r: Delivery) {
        if self.delivery.is_some_and(|(at, old)| {
            old.stream == r.stream
                && (r.sample <= old.sample || at.elapsed() < Duration::from_millis(300))
        }) {
            return;
        }
        self.coverage = None;
        self.delivery = Some((Instant::now(), r));
        self.pending_delivery = true;
    }
    pub(super) fn receive_cursor(&mut self, c: VideoCursor, sent: u64) {
        let Some((at, r)) = self.delivery else { return };
        if c.stream != r.stream
            || c.sample != r.sample
            || c.next > sent
            || c.next < u64::from(r.frames)
            || at.elapsed() > Duration::from_secs(2)
        {
            return;
        }
        if let Some(old) = self.cursor.filter(|old| old.stream == c.stream) {
            if old.sample >= c.sample || old.next > c.next {
                return;
            }
            let span = c.next - old.next;
            // Do not infer loss across join, skipped reports, an unknown
            // baseline, or an interval that has already been consumed.
            if self.pending_delivery
                && old.sample.checked_add(1) == Some(c.sample)
                && span <= 600
                && span >= u64::from(r.frames)
            {
                self.coverage = Some((span, span - u64::from(r.frames)));
            }
        }
        self.cursor = Some(c);
    }

    fn take_delivery(&mut self, stream: u64) -> Option<(u32, u32)> {
        if !std::mem::take(&mut self.pending_delivery) {
            return None;
        }
        let (at, r) = self.delivery?;
        if r.stream != stream || at.elapsed() > Duration::from_secs(2) {
            return None;
        }
        let ms = u64::from(r.millis);
        Some((
            ((r.bytes * 8 + ms / 2) / ms).min(1_000_000) as u32,
            ((u64::from(r.frames) * 1000 + ms / 2) / ms) as u32,
        ))
    }
    fn take_downstream(&mut self, stream: u64) -> bool {
        std::mem::take(&mut self.fresh_report)
            && self
                .recent()
                .is_some_and(|r| r.stream == stream && r.forwarding && r.busy)
    }

    pub(super) fn receive(&mut self, report: Feedback) {
        if self
            .report
            .as_ref()
            .is_some_and(|(at, _)| at.elapsed() < Duration::from_millis(300))
        {
            return;
        }
        if self.stream != report.stream || self.recent().is_none() {
            self.rate = 0;
            self.stream = report.stream;
        }
        if report.forwarding {
            let new = report.upload.clamp(250, 100_000);
            self.rate = if self.rate == 0 {
                new
            } else {
                (self.rate * 3 + new) / 4
            };
        }
        self.fresh_report = true;
        self.report = Some((Instant::now(), report));
    }
    fn recent(&self) -> Option<&Feedback> {
        self.report
            .as_ref()
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(5))
            .map(|(_, r)| r)
    }
    // A lower-ID endpoint proposes switching after sustained degradation.
    // The other endpoint must confirm over the authenticated existing link.
    fn favor_tcp(&mut self, lower: bool, alternative: Option<u32>, cost: u32) {
        let Some(tcp) = alternative else {
            self.bad = 0;
            self.proposal = None;
            return;
        };
        if self.proposal.is_some_and(|t| t > Instant::now()) {
            return;
        }
        let agreed = self.recent().is_some_and(|r| r.prefer_tcp);
        self.bad = if tcp + 65 < cost * 3 / 4 {
            self.bad.saturating_add(1)
        } else {
            0
        };
        if (lower && self.bad >= 5) || (!lower && agreed) {
            self.proposal = Some(Instant::now() + Duration::from_secs(18));
            self.bad = 0;
        }
    }
    fn requested(&self) -> bool {
        self.proposal.is_some_and(|t| t > Instant::now())
    }
    pub(super) fn ready(&self) -> bool {
        self.requested() && self.recent().is_some_and(|r| r.prefer_tcp)
    }
    pub(super) fn path_cost(&self, to: Id) -> u32 {
        let second = self
            .recent()
            .and_then(|r| r.costs.iter().find(|(id, _)| *id == to));
        self.cost.unwrap_or(200) + second.map_or(200, |(_, n)| u32::from(*n))
    }
    pub(super) fn weight(&self, stream: u64) -> u32 {
        let Some(r) = self.recent().filter(|r| r.stream == stream) else {
            return (1024 / (1 + self.path_penalty)).max(128);
        };
        // A floor gives slow or idle helpers fresh samples. Limit the effect of
        // self-reported capacity and avoid starving the other participants.
        let rate = if self.rate == 0 {
            1024
        } else {
            self.rate.clamp(512, 32_768)
        };
        let penalty = 1
            + self.path_penalty
            + u32::from(r.busy) * 7
            + u32::from(r.loss) / 15
            + self.cost.unwrap_or(0) / 150;
        (rate / penalty).max(128)
    }
}

fn aggregate_delivery(sample: &mut LinkSample, receipts: &mut [(u32, u32)]) {
    // Median for display only. Do not mask a stalled minority during a probe.
    receipts.sort_unstable();
    sample.receivers = receipts.len() as u32;
    sample.min_received_kbps = receipts.first().map(|r| r.0);
    sample.min_received_fps = receipts.iter().map(|r| r.1).min();
    let median = receipts.get(receipts.len().saturating_sub(1) / 2);
    sample.received_kbps = median.map(|r| r.0);
    sample.received_fps = median.map(|r| r.1);
}

#[test]
fn median_is_for_display_only() {
    let mut sample = LinkSample::default();
    aggregate_delivery(&mut sample, &mut [(16000, 1), (0, 10), (15000, 55)]);
    assert_eq!(
        (sample.received_kbps, sample.received_fps),
        (Some(15000), Some(55))
    );
    assert_eq!(
        (sample.min_received_kbps, sample.min_received_fps),
        (Some(0), Some(1))
    );
    aggregate_delivery(&mut sample, &mut []);
    assert_eq!(
        (sample.received_kbps, sample.min_received_fps),
        (None, None)
    );
}

fn forwarding_report(distribution: &mut Distribution) -> Feedback {
    Feedback {
        stream: distribution.stream,
        forwarding: std::mem::take(&mut distribution.attempted_forward),
        ..Default::default()
    }
}
impl Mesh {
    pub(super) fn sample_links(&mut self, dt: Duration) {
        let mut sample = LinkSample::default();
        let sharing = self.room.sharing == Some(self.me);
        let mut topology = vec![];
        let mut report = forwarding_report(&mut self.distribution);
        let mut written = 0u64;
        sample.paced_ticks = std::mem::take(&mut self.distribution.paced_ticks);
        let mut receipts = Vec::new();
        let mut delivery_by_viewer = BTreeMap::new();
        if let Some(owner) = self.room.sharing
            && owner != self.me
            && let Some(delivered) = self.distribution.delivery(dt)
            && let Some(p) = self.peers.get(&owner).filter(|p| p.joined)
        {
            // Diagnostics may be dropped when room controls need the channel.
            let ctrl = &p.link.ctrl;
            if p.timed_media && ctrl.capacity() > 5 {
                let probe = self.ui.metrics.clock.lock().unwrap().probe(
                    owner,
                    delivered.stream,
                    crate::metrics::clock::micros(),
                );
                let _ = ctrl.try_send((Wire::Roster(vec![]), Some(Extension::Clock(probe))));
            }
            if (delivered.sample <= 3 || delivered.sample % 10 == 0) && ctrl.capacity() > 4 {
                let _ = ctrl.try_send((
                    Wire::Roster(vec![]),
                    Some(Extension::Economy(delivered.stream)),
                ));
            }
            if ctrl
                .try_send((Wire::Roster(vec![]), Some(Extension::Delivery(delivered))))
                .is_ok()
                && ctrl.capacity() > 2
                && let Some(cursor) = self.distribution.cursor()
            {
                let _ = ctrl.try_send((Wire::Roster(vec![]), Some(Extension::VideoCursor(cursor))));
            }
        }
        let healthy: Vec<_> = self
            .peers
            .iter()
            .filter(|(_, p)| {
                sharing && self.can_forward(p) && p.quality.drops == 0 && p.quality.path_penalty < 5
            })
            .map(|(&id, _)| id)
            .collect();
        for (&who, p) in &mut self.peers {
            let stats = p.link.conn.stats();
            if p.joined {
                sample.voice_yields += p
                    .link
                    .voice_priority
                    .yields
                    .swap(0, std::sync::atomic::Ordering::Relaxed);
                if self.room.members.get(&who).is_some_and(|m| !m.av1) {
                    sample.unsupported_video += 1;
                } else if !p.timed_media {
                    sample.legacy_timing += 1;
                    sample.unconfirmed_video += u32::from(!p.opus);
                }
            }
            sample.volunteer |= p.joined && p.volunteer;
            sample.relay_fanout += u32::from(p.joined && p.volunteer);
            if p.joined && p.volunteer {
                sample.relay_generation = sample.relay_generation.rotate_left(11) ^ p.serial;
            }
            let busy = p.link.video.capacity() <= 1;
            let mut frame_window = (0, 0);
            let video_bytes = p
                .link
                .video_written
                .swap(0, std::sync::atomic::Ordering::Relaxed);
            if p.joined {
                written = written.saturating_add(video_bytes);
            }
            let ms = p
                .link
                .conn
                .paths()
                .iter()
                .find(|p| p.is_selected())
                .map_or(0, |p| p.rtt().as_millis() as u64);
            sample.rtt_ms = Some(sample.rtt_ms.unwrap_or_default().max(ms));
            let q = &mut p.quality;
            let mut loss = 0.;
            let mut upload = 0;
            if let Some((packets, lost, bytes, dropped)) = q.previous.replace((
                stats.sent_packets,
                stats.lost_packets,
                stats.sent_bytes,
                stats.lost_bytes,
            )) {
                let sent = stats.sent_packets.saturating_sub(packets);
                if sent > 0 {
                    loss = (stats.lost_packets.saturating_sub(lost) as f32 * 100. / sent as f32)
                        .min(100.);
                    sample.loss = Some(sample.loss.unwrap_or_default().max(loss));
                }
                let delivered = stats
                    .sent_bytes
                    .saturating_sub(bytes)
                    .saturating_sub(stats.lost_bytes.saturating_sub(dropped));
                upload = (delivered as f64 * 8. / dt.as_secs_f64() / 1000.) as u32;
            }
            let score = ms.min(5000) as u32 + (loss * 20.) as u32 + u32::from(busy) * 300;
            #[cfg(test)]
            let score = if !p.relayed
                && self
                    .ui
                    .metrics
                    .simulate_slow_direct
                    .load(std::sync::atomic::Ordering::Relaxed)
            {
                500
            } else {
                score
            };
            let cost = q.cost.map_or(score, |old| (3 * old + score) / 4);
            q.cost = Some(cost);
            if !p.relayed {
                report.costs.push((who, cost as u16));
            }
            let tcp = self.net.tcp_routes.lock().unwrap().get(&who).copied();
            let reverse = q
                .recent()
                .and_then(|r| r.costs.iter().find(|(id, _)| *id == self.me))
                .map_or(0, |(_, n)| *n as u32);
            q.favor_tcp(
                self.me < who,
                tcp.filter(|_| !p.volunteer).map(|(_, n)| n),
                cost.max(reverse),
            );
            let warning = q.take_downstream(report.stream);
            if p.joined {
                if sharing {
                    sample.viewers += 1;
                    sample.viewer_generation = sample.viewer_generation.rotate_left(11) ^ p.serial;
                    if let Some(values) = q.take_delivery(report.stream) {
                        frame_window = q.coverage.take().unwrap_or_default();
                        receipts.push(values);
                        delivery_by_viewer.insert(
                            who,
                            (
                                values,
                                busy || q.drops > 0 || p.link.writes.load().slow.is_some(),
                            ),
                        );
                    }
                    if p.volunteer {
                        sample.relay_offered = sample.relay_offered.saturating_add(q.offered_bytes);
                        sample.relay_written = sample
                            .relay_written
                            .saturating_add(video_bytes.min(q.offered_bytes));
                    }
                }
                q.reroute = healthy.iter().any(|id| *id != who);
                let mut secondary = LinkSample::default();
                let economy = sharing && q.economy.active;
                q.observe_video(
                    if economy { &mut secondary } else { &mut sample },
                    ms,
                    busy,
                    frame_window.0,
                    frame_window.1,
                    Some(video_bytes),
                );
                if economy {
                    sample.economy_viewers += 1;
                    sample.economy_drops += secondary.network_drops;
                    sample.coverage_viewers += secondary.coverage_viewers;
                    sample.expected_frames += secondary.expected_frames;
                    sample.skipped_frames += secondary.skipped_frames;
                    sample.affected_viewers += secondary.affected_viewers;
                }
                sample.downstream |= sharing && warning;
            }
            let remote = q.recent();
            topology.push(Edge {
                id: who,
                ms,
                loss,
                upload,
                remote: remote.map(|r| r.upload),
                tcp: tcp.map(|(n, _)| n),
            });
        }
        // Use the sum only when every path is serialising a share of the
        // stream. Direct recipients each need a complete copy.
        if sharing && sample.viewers > 0 && sample.economy_viewers == 0 {
            let mut speeds = self
                .peers
                .values()
                .filter(|p| p.joined)
                .map(|p| p.link.writes.load().slow);
            sample.slow_write_kbps = if self.peers.values().all(|p| self.connected_helper(p)) {
                speeds
                    .sum::<Option<u32>>()
                    .filter(|v| *v <= 4000 || sample.paced_ticks >= 18)
            } else {
                speeds.try_fold(100_000u32, |low, k| Some(low.min(k?)))
            };
        }
        if sample.economy_viewers > 0 && sample.expected_frames >= 8 {
            sample.video_loss =
                Some(100. * sample.skipped_frames as f32 / sample.expected_frames as f32);
        }
        if sharing {
            let best = receipts
                .iter()
                .map(|(_, fps)| *fps)
                .max()
                .unwrap_or_default();
            let mut budget = None;
            let allow = sample.viewers >= 2
                && sample.paced_ticks < 6
                && !sample.volunteer
                && (sample.viewers == 2 || !self.peers.values().any(|p| self.connected_helper(p)));
            for (&id, p) in &mut self.peers {
                let q = &mut p.quality;
                let evidence = delivery_by_viewer.get(&id).copied();
                let capable = allow && p.joined && q.economy_support == Some(report.stream);
                q.economy.observe(
                    report.stream,
                    capable,
                    evidence.map(|(v, _)| v),
                    best,
                    evidence.is_some_and(|(_, blocked)| blocked || sample.downstream),
                );
                if q.economy.wanted {
                    let rate = evidence.map_or(1500, |((k, _), _)| k.clamp(750, 5000));
                    budget = Some(rate.min(budget.unwrap_or(rate)));
                }
            }
            self.ui.metrics.video.request_economy(budget.unwrap_or(0));
        }
        aggregate_delivery(&mut sample, &mut receipts);
        report.upload =
            (written as f64 * 0.008 / dt.as_secs_f64().max(0.001)).min(1_000_000.) as u32;
        sample.total_video_kbps = report.upload;
        report.busy = sample.busy || sample.network_drops > 0;
        report.loss = (sample.video_loss.unwrap_or_default() * 10.) as u16;
        for p in self.peers.values().filter(|p| p.joined) {
            report.prefer_tcp = p.quality.requested();
            p.link.control_with(
                Wire::Roster(vec![]),
                Some(Extension::Quality(report.clone())),
            );
        }
        *self.ui.metrics.topology.lock().unwrap() = topology;
        self.ui.metrics.link(sample);
    }
}

#[test]
fn cursor_needs_a_matching_contiguous_receipt_and_a_plausible_signed_index() {
    let mut q = LinkQuality::default();
    let receipt = |sample| Delivery {
        stream: 7,
        sample,
        millis: 1000,
        frames: 58,
        bytes: 58000,
    };
    let cursor = |sample, next| VideoCursor {
        stream: 7,
        sample,
        next,
    };
    let mut data = postcard::to_allocvec(&cursor(2, 160)).unwrap();
    assert_eq!(VideoCursor::decode(&data), Some(cursor(2, 160)));
    data.push(0);
    assert!(VideoCursor::decode(&data).is_none());
    assert!(VideoCursor::decode(&[0; 31]).is_none());
    q.receive_delivery(receipt(1));
    q.receive_cursor(cursor(1, 100), 100);
    assert!(q.coverage.is_none()); // late join
    q.take_delivery(7);
    let next = |q: &mut LinkQuality, sample| {
        q.delivery.as_mut().unwrap().0 -= Duration::from_secs(1);
        q.receive_delivery(receipt(sample));
    };
    next(&mut q, 2);
    q.receive_cursor(cursor(2, 200), 160);
    q.receive_cursor(cursor(1, 160), 160);
    q.receive_cursor(
        VideoCursor {
            stream: 8,
            ..cursor(2, 160)
        },
        160,
    );
    assert!(q.coverage.is_none());
    q.receive_cursor(cursor(2, 160), 160);
    q.receive_cursor(cursor(2, 161), 161);
    assert_eq!(q.coverage.take(), Some((60, 2)));
    q.take_delivery(7);
    next(&mut q, 4);
    q.receive_cursor(cursor(4, 280), 280);
    assert!(q.coverage.is_none()); // skipped report
    next(&mut q, 5);
    q.receive_cursor(cursor(5, 281), 340);
    assert!(q.coverage.is_none()); // more frames than the index advance
    next(&mut q, 6);
    q.take_delivery(7);
    q.receive_cursor(cursor(6, 400), 400);
    assert!(q.coverage.is_none()); // already consumed
    next(&mut q, 7);
    q.delivery.as_mut().unwrap().0 -= Duration::from_secs(3);
    q.receive_cursor(cursor(7, 460), 460);
    assert!(q.coverage.is_none());
}

#[test]
fn receiver_window_checks_length_range_order_expiry_and_stream() {
    let r = Delivery {
        stream: 9,
        sample: 1,
        millis: 1000,
        bytes: 2_000_000,
        frames: 60,
    };
    let encode = |r: Delivery| postcard::to_allocvec(&r).unwrap();
    let mut data = encode(r);
    assert_eq!(Delivery::decode(&data), Some(r));
    data.push(1);
    assert!(Delivery::decode(&data).is_none());
    for bad in [
        Delivery { millis: 0, ..r },
        Delivery { frames: 0, ..r },
        Delivery {
            bytes: u64::MAX,
            ..r
        },
        Delivery { sample: 0, ..r },
    ] {
        assert!(Delivery::decode(&encode(bad)).is_none());
    }
    let mut q = LinkQuality::default();
    q.receive_delivery(r);
    assert_eq!(q.take_delivery(9), Some((16000, 60)));
    assert!(q.take_delivery(9).is_none());
    q.delivery.as_mut().unwrap().0 -= Duration::from_secs(3);
    q.receive_delivery(r);
    assert!(!q.pending_delivery);
    q.receive_delivery(Delivery { sample: 2, ..r });
    assert!(q.take_delivery(10).is_none());
    q.receive_delivery(Delivery { stream: 11, ..r });
    q.delivery.as_mut().unwrap().0 -= Duration::from_secs(3);
    assert!(q.take_delivery(11).is_none());
}

#[test]
fn delay_and_loss_are_local_to_active_video_paths() {
    let mut q = LinkQuality::default();
    for t in 0..15 {
        let mut sample = LinkSample::default();
        q.video_attempt(true, 1000);
        q.observe_video(
            &mut sample,
            if t == 0 { 10 } else { 85 },
            false,
            100,
            0,
            None,
        );
        assert!(!sample.busy && !sample.queue_delay);
        if t == 1 {
            assert!(sample.delay_rising);
        }
        if t > 10 {
            assert!(!sample.delay_rising);
        }
    }
    let mut a = LinkSample::default();
    q.observe_video(&mut a, 10, false, 0, 0, None);
    assert_eq!(a.video_loss, None);
    q.video_attempt(false, 1000);
    q.observe_video(&mut a, 10, false, 0, 0, None);
    assert_eq!((a.network_drops, a.video_loss), (1, None));
    let mut b = LinkSample::default();
    q.observe_video(&mut b, 10, false, 0, 0, None);
    assert_eq!((b.network_drops, b.video_loss), (0, None));
    q.video_attempt(true, 1000);
    q.observe_video(&mut b, 250, true, 1000, 30, None);
    assert!(b.queue_delay && b.busy);
    assert_eq!(b.video_loss, Some(3.));
}

#[test]
fn only_fresh_forwarding_feedback_counts() {
    for (forwarding, stream, expected) in [(true, 11, true), (false, 11, false), (true, 12, false)]
    {
        let mut q = LinkQuality::default();
        q.receive(Feedback {
            stream,
            forwarding,
            busy: true,
            ..Default::default()
        });
        assert_eq!(q.take_downstream(11), expected);
        assert!(!q.take_downstream(11));
    }
}

#[test]
fn failed_forwarding_still_warns_the_source() {
    let mut distribution = Distribution::new(95);
    let mut path = LinkQuality::default();
    distribution.record_forward(false, 1000);
    path.video_attempt(false, 1000);
    let mut link = LinkSample::default();
    path.observe_video(&mut link, 20, true, 0, 0, Some(0));
    let report = forwarding_report(&mut distribution);
    assert!(report.forwarding);
    assert_eq!(distribution.forwarded, 0);
    assert!(!forwarding_report(&mut distribution).forwarding);
    let mut remote = LinkQuality::default();
    remote.receive(Feedback {
        busy: link.busy || link.network_drops > 0,
        ..report
    });
    assert!(remote.take_downstream(95));
    assert!(!remote.take_downstream(95));
}

#[test]
fn frame_gaps_are_weighted_and_rerouting_preserves_required_viewers() {
    let mut a = LinkQuality::default();
    let mut b = LinkQuality::default();
    let mut link = LinkSample::default();
    a.route_attempt(true, 100_000);
    a.observe_video(&mut link, 20, false, 10, 2, Some(100_000));
    b.route_attempt(true, 9_900_000);
    b.observe_video(&mut link, 20, false, 990, 0, Some(9_900_000));
    assert!((link.video_loss.unwrap() - 0.2).abs() < 0.001);
    for direct in [false, true] {
        let mut sample = LinkSample::default();
        a.reroute = true;
        if direct {
            a.video_attempt(false, 1000);
        } else {
            a.route_attempt(false, 1000);
        }
        a.observe_video(&mut sample, 20, true, 100, 5, Some(0));
        assert_eq!(sample.busy, direct);
        assert_eq!(sample.network_drops, u64::from(direct));
        assert_eq!(sample.isolated_paths, u32::from(!direct));
        if !direct {
            assert!(!a.available(1));
        }
    }
    let mut idle = LinkSample::default();
    a.observe_video(&mut idle, 20, true, 0, 0, Some(1000));
    assert!(!idle.busy && idle.video_loss.is_none());
}

#[test]
fn poor_video_path_loses_weight_before_healthy_viewer() {
    let mut paths = [LinkQuality::default(), LinkQuality::default()];
    let mut sample = LinkSample::default();
    for (q, loss) in paths.iter_mut().zip([8, 0]) {
        q.video_attempt(true, 10000);
        q.observe_video(&mut sample, 10, false, 100, loss, Some(9500));
    }
    assert_eq!(sample.video_loss, Some(4.));
    assert_eq!((sample.active_paths, sample.strained_paths), (2, 1));
    assert_eq!((sample.offered_bytes, sample.served_bytes), (20000, 19000));
    assert!(paths[0].weight(90) < paths[1].weight(90));
}

#[test]
#[ignore = "Synthetic DX12 encode/decode with two measured path samples"]
fn hardware_av1_two_path_control() -> anyhow::Result<()> {
    use crate::{
        metrics::{Counters, Metrics, Rate},
        video::{Admission, Compressor, Player, Quality, negotiation::Offer},
    };
    let q = Quality {
        kbps: 25_000,
        ..Default::default()
    };
    let mut moving = crate::av1::benchmark::moving_video(q)?;
    let mut encoder = Compressor::new(q)?;
    let mut decoder = Player::default();
    let mut paths = [LinkQuality::default(), LinkQuality::default()];
    let mut rate = Rate::default();
    let start = std::time::Instant::now();
    let m = Metrics::default();
    let mut sent = 0;
    for t in 0..=8u64 {
        let mut link = LinkSample::default();
        for (i, p) in paths.iter_mut().enumerate() {
            p.video_attempt(true, 10_000);
            let loss = if i == 0 && (1..=4).contains(&t) { 8 } else { 0 };
            p.observe_video(&mut link, 20, false, 100, loss, Some(10_000));
        }
        let state = rate.update(
            q,
            Offer::new((1920, 1080), q),
            Counters {
                frames: 10 * t,
                bytes: sent,
                network_tick: t,
                link,
                ..Default::default()
            },
            start + Duration::from_secs(t),
        );
        if t == 4 {
            assert_eq!(state.target, 21_250);
        }
        if t == 8 {
            assert_eq!(state.target, 25_000);
        }
        assert!(encoder.reconfigure(Quality {
            kbps: state.target,
            ..q
        })?);
        // Each simulated second includes motion, not just an idle refresh.
        for i in 0..10 {
            let raw = moving(t as u32 * 10 + i)?;
            let bytes = encoder.encode(&raw, i == 0)?;
            sent += bytes.len() as u64;
            assert!(matches!(decoder.submit(1, &bytes)?, Admission::Submitted));
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                if let Some((_, surface)) = decoder.poll(&m)? {
                    assert_eq!(surface.size, [1920, 1080]);
                    break;
                }
                assert!(Instant::now() < deadline);
                decoder.arm()?;
                std::thread::park_timeout(Duration::from_millis(5));
            }
        }
    }
    Ok(())
}

#[test]
fn helper_backpressure_and_expiry() {
    let mut q = LinkQuality::default();
    let mut r = Feedback {
        stream: 44,
        upload: 8000,
        forwarding: true,
        costs: vec![(7, 20)],
        ..Default::default()
    };
    q.receive(r.clone());
    assert_eq!(q.weight(44), 8000);
    assert_eq!(q.path_cost(7), 220);
    q.report.as_mut().unwrap().0 -= Duration::from_secs(1);
    r.busy = true;
    q.receive(r);
    assert!(q.weight(44) < 2000);
    q.report.as_mut().unwrap().0 -= Duration::from_secs(6);
    assert_eq!(q.weight(44), 1024);
}

#[test]
fn switch_requires_sustained_advantage_and_consent() {
    let mut q = LinkQuality::default();
    for _ in 0..4 {
        q.favor_tcp(true, Some(40), 300);
    }
    assert!(!q.requested());
    q.favor_tcp(true, Some(40), 300);
    assert!(q.requested() && !q.ready());
    q.receive(Feedback {
        prefer_tcp: true,
        ..Default::default()
    });
    assert!(q.ready());
    q.favor_tcp(true, None, 300);
    assert!(!q.ready());
}
