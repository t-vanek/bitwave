use super::*;
type Members = Vec<(Id, u64)>;
struct Survey {
    generation: u64,
    offer: Offer,
    nonce: u64,
    members: Members,
    deadline: Instant,
    answers: BTreeMap<Id, Caps>,
    done: bool,
}
#[derive(Default)]
pub(super) struct VideoControl {
    survey: Option<Survey>,
    last_request: Option<Instant>,
    last_force: Option<Instant>,
    last_probe: Option<Instant>,
    last_survey: Option<Instant>,
    retry: bool,
}
fn due(last: Option<Instant>, millis: u64) -> bool {
    last.is_none_or(|t| t.elapsed() >= Duration::from_millis(millis))
}

impl Mesh {
    pub(super) fn probe_video(&mut self, who: Id, stream: u64, nonce: u64, offer: Offer) {
        if self.room.sharing != Some(who) || stream != self.distribution.stream || !offer.valid() {
            return;
        }
        if !due(self.video_control.last_probe, 80) {
            return;
        }
        self.video_control.last_probe = Some(Instant::now());
        let reply = self.peers[&who].link.ctrl.clone();
        tokio::task::spawn_blocking(move || {
            let caps = offer.probe(false);
            let _ = reply.try_send((Wire::Support(stream, nonce, caps), None));
        });
    }
    pub(super) fn video_support(&mut self, who: Id, stream: u64, nonce: u64, caps: Caps) {
        if self.room.sharing != Some(self.me) || self.distribution.stream != stream {
            return;
        }
        if let Some(s) = self.video_control.survey.as_mut()
            && !s.done
            && s.nonce == nonce
            && (who == self.me
                || s.members.iter().any(|&(id, serial)| {
                    id == who && self.peers.get(&id).is_some_and(|p| p.serial == serial)
                }))
        {
            s.answers.entry(who).or_insert(caps);
        }
    }
    pub(super) fn refresh_video(&mut self, who: Id, stream: u64) {
        if self.room.sharing == Some(self.me)
            && self.distribution.stream == stream
            && self.peers[&who].joined
            && due(self.video_control.last_force, 250)
        {
            self.video_control.last_force = Some(Instant::now());
            self.ui.metrics.video.force_key();
        }
    }
    pub(super) fn video_tick(&mut self) {
        let Some(owner) = self.room.sharing else {
            return;
        };
        let stream = self.distribution.stream;
        let shared = &self.ui.metrics.video;
        if owner != self.me {
            let wants = shared.take_repair() == Some(owner);
            let stalled = self.distribution.stalled();
            if (wants || stalled)
                && due(self.video_control.last_request, 250)
                && self.peers.get(&owner).is_some_and(|p| p.joined)
            {
                self.video_control.last_request = Some(Instant::now());
                self.tell(owner, Wire::Keyframe(stream));
            }
            return;
        }
        // Preserve the last agreed mode across an outage. A new viewer's
        // connection serial will trigger a fresh capability negotiation.
        if shared.suspended() && matches!(shared.applied(), Some(Some(_))) {
            return;
        }
        let Some((generation, offer)) = shared.proposal() else {
            return;
        };
        let members: Members = self
            .peers
            .iter()
            .filter(|(id, p)| p.joined && self.room.members[id].av1)
            .map(|(&id, p)| (id, p.serial))
            .collect();
        if self
            .video_control
            .survey
            .as_ref()
            .is_none_or(|s| s.generation != generation || s.offer != offer || s.members != members)
        {
            // The receiver rate-limits probes to 80 ms. Pace live resizes so
            // dragging a window does not force the 500 ms resend path.
            if self
                .video_control
                .survey
                .as_ref()
                .is_some_and(|s| s.offer.native != offer.native)
                && !due(self.video_control.last_survey, 100)
            {
                return;
            }
            if !shared.resolve(generation, offer, None) {
                return;
            }
            let nonce = rand::random();
            let answers = BTreeMap::new();
            for &(id, _) in &members {
                self.tell(id, Wire::Probe(stream, nonce, offer));
            }
            let bus = self.net.bus.clone();
            tokio::task::spawn_blocking(move || {
                let _ = bus.blocking_send(Incoming::EncoderCaps(stream, nonce, offer.probe(true)));
            });
            self.video_control.last_survey = Some(Instant::now());
            self.video_control.retry = false;
            self.video_control.survey = Some(Survey {
                generation,
                offer,
                nonce,
                members,
                deadline: Instant::now() + Duration::from_secs(2),
                answers,
                done: false,
            });
            return;
        }
        let s = self.video_control.survey.as_mut().unwrap();
        if s.done {
            return;
        }
        if s.answers.len() != s.members.len() + 1 && Instant::now() < s.deadline {
            if !self.video_control.retry
                && s.deadline.saturating_duration_since(Instant::now())
                    < Duration::from_millis(1500)
            {
                self.video_control.retry = true;
                for &(id, _) in &s.members {
                    if !s.answers.contains_key(&id) {
                        self.peers[&id]
                            .link
                            .control(Wire::Probe(stream, s.nonce, offer));
                    }
                }
            }
            return;
        }
        let viewers: Vec<_> = s
            .members
            .iter()
            .map(|(id, _)| s.answers.get(id).copied().unwrap_or_else(|| offer.legacy()))
            .collect();
        let agreed = s
            .answers
            .get(&self.me)
            .and_then(|c| offer.select(*c, &viewers));
        s.done = true;
        if shared.resolve(generation, offer, Some(agreed)) {
            shared.force_key();
        }
    }
}
