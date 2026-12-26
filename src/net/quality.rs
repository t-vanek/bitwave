use super::*;
use crate::metrics::{Edge, LinkSample};

#[derive(Default)]
pub(super) struct LinkQuality {
    previous: Option<(u64, u64, u64, u64)>,
    cost: Option<u32>,
    report: Option<(Instant, Feedback)>,
    rate: u32,
    bad: u8,
    proposal: Option<Instant>,
    stream: u64,
}

impl LinkQuality {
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
            return 1024;
        };
        // A floor gives slow or idle helpers fresh samples. Limit the effect of
        // self-reported capacity and avoid starving the other participants.
        let rate = if self.rate == 0 {
            1024
        } else {
            self.rate.clamp(512, 32_768)
        };
        let penalty =
            1 + u32::from(r.busy) * 7 + u32::from(r.loss) / 15 + self.cost.unwrap_or(0) / 150;
        (rate / penalty).max(128)
    }
}

impl Mesh {
    pub(super) fn sample_links(&mut self, dt: Duration, forwarded: &mut u64, drops: &mut u64) {
        let mut sample = LinkSample::default();
        let skipped = self.ui.metrics.snapshot().skipped;
        let missed = skipped > *drops;
        *drops = skipped;
        let sharing = self.room.sharing == Some(self.me);
        sample.busy = sharing && missed;
        let mut topology = vec![];
        let mut report = Feedback {
            stream: self.distribution.stream,
            forwarding: self.distribution.forwarded > *forwarded,
            ..Default::default()
        };
        *forwarded = self.distribution.forwarded;
        for (&who, p) in &mut self.peers {
            let stats = p.link.conn.stats();
            sample.volunteer |= p.volunteer;
            sample.relay_fanout += u32::from(p.volunteer);
            let busy = p.link.video.capacity() <= 1;
            sample.busy |= busy;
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
                report.upload = report.upload.saturating_add(upload).min(1_000_000);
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
            let remote = q.recent();
            if sharing
                && let Some(r) = remote
                && r.stream == report.stream
                && (r.forwarding || r.busy)
            {
                sample.downstream |= r.busy || r.loss >= 20;
            }
            topology.push(Edge {
                id: who,
                ms,
                loss,
                upload,
                remote: remote.map(|r| r.upload),
                tcp: tcp.map(|(n, _)| n),
            });
        }
        report.busy = sample.busy || (missed && self.room.sharing.is_some());
        report.loss = (sample.loss.unwrap_or_default() * 10.) as u16;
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
