use super::*;
type Members = Vec<(Id, u64)>;
struct Survey {
    adapter_epoch: u64,
    generation: u64,
    offer: Offer,
    probed: Offer,
    nonce: u64,
    members: Members,
    deadline: Instant,
    answers: BTreeMap<Id, Caps>,
    done: bool,
}
impl Survey {
    // Each answer covers every supported frame rate and several heights.
    // Re-index the masks by size/colour, never by their position in a new offer.
    fn cached(&self, me: Id, generation: u64, offer: Offer, members: &Members) -> Option<Offer> {
        if !self.done
            || self.adapter_epoch != crate::av1::adapter_epoch()
            || generation != self.generation.wrapping_add(1)
            || members != &self.members
            || self.answers.len() != members.len() + 1
            || self.probed.native != offer.native
            || self.probed.codec != offer.codec
            || self.probed.color != offer.color
            // The same adapter epoch and authenticated connection serials
            // are mandatory. Re-probe after a minute even if nothing changed.
            || Instant::now() >= self.deadline + Duration::from_secs(58)
        {
            return None;
        }
        offer.project(self.probed, self.common(me)?)
    }

    fn common(&self, me: Id) -> Option<Caps> {
        let encoder = *self.answers.get(&me)?;
        let viewers: Option<Vec<_>> = self
            .members
            .iter()
            .map(|(id, _)| self.answers.get(id).copied())
            .collect();
        Some(self.probed.common(encoder, &viewers?))
    }
}

#[derive(Default)]
pub(super) struct VideoControl {
    pub(super) reported_recording: Option<(u64, RecordingAction)>,
    pub(super) recording_deadline: Option<Instant>,
    #[cfg(test)]
    pub(super) held_recording_info: Option<Option<RecordingInfo>>,
    pub(super) received_fps: Option<u32>,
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
    // A queued H.26x packet can outlive an encoder restart, resize, or the
    // connection that confirmed support. Compare the live connection serials
    // with the same participants used by the capability survey.
    pub(super) fn confirmed_video_frame(
        &self,
        codec: crate::video::VideoCodec,
        color: crate::video::Color,
        size: (u32, u32),
    ) -> bool {
        let Some(s) = self.video_control.survey.as_ref().filter(|s| s.done) else {
            return false;
        };
        let Some(mode) = self.ui.metrics.video.agreed_for(s.generation) else {
            return false;
        };
        (mode.codec, mode.color, mode.dimensions()) == (codec, color, size)
            && self
                .peers
                .iter()
                .filter(|(id, p)| p.joined && self.room.members[id].av1)
                .map(|(&id, p)| (id, p.serial))
                .eq(s.members.iter().copied())
    }

    pub(super) fn media_clock(&mut self, who: Id, pulse: crate::metrics::clock::Pulse) {
        use crate::metrics::clock::{Pulse, micros};
        let now = micros();
        let Some(p) = self
            .peers
            .get_mut(&who)
            .filter(|p| p.joined && p.timed_media)
        else {
            return;
        };
        match pulse {
            Pulse::Probe { stream, sent }
                if self.room.sharing == Some(self.me)
                    && stream == self.distribution.stream
                    && due(p.last_clock, 300)
                    && p.link.ctrl.capacity() > 4 =>
            {
                p.last_clock = Some(Instant::now());
                let echo = Pulse::Echo {
                    stream,
                    sent,
                    received: now,
                    replied: micros(),
                };
                let _ = p
                    .link
                    .ctrl
                    .try_send((Wire::Roster(vec![]), Some(Extension::Clock(echo))));
            }
            Pulse::Echo { stream, .. }
                if self.room.sharing == Some(who) && stream == self.distribution.stream =>
            {
                let _ = self
                    .ui
                    .metrics
                    .clock
                    .lock()
                    .unwrap()
                    .accept(who, pulse, now);
            }
            _ => {}
        }
    }
    pub(super) fn probe_video(&mut self, who: Id, stream: u64, nonce: u64, offer: Offer) {
        if self.room.sharing != Some(who) || stream != self.distribution.stream || !offer.valid() {
            return;
        }
        if !due(self.video_control.last_probe, 80) {
            return;
        }
        self.video_control.last_probe = Some(Instant::now());
        self.video_control.received_fps = Some(offer.fps);
        let reply = self.peers[&who].link.ctrl.clone();
        tokio::task::spawn_blocking(move || {
            let epoch = crate::av1::adapter_epoch();
            let caps = offer.probe(false);
            if epoch != crate::av1::adapter_epoch() || crate::av1::device_lost() {
                return;
            }
            let extra = caps.additional.map(|(k, r)| Extension::CodecRates(k, r));
            let _ = reply.try_send((Wire::Support(stream, nonce, caps), extra));
        });
    }
    pub(super) fn video_support(&mut self, who: Id, stream: u64, nonce: u64, caps: Caps) {
        if self.room.sharing != Some(self.me) || self.distribution.stream != stream {
            return;
        }
        if let Some(s) = self.video_control.survey.as_mut()
            && !s.done
            && s.adapter_epoch == crate::av1::adapter_epoch()
            && s.nonce == nonce
            && (who == self.me
                || s.members.iter().any(|&(id, serial)| {
                    id == who && self.peers.get(&id).is_some_and(|p| p.serial == serial)
                }))
        {
            s.answers.entry(who).or_insert(caps);
        }
    }
    fn refresh_in_flight(&self) -> bool {
        self.distribution
            .last_refresh
            .is_some_and(|(at, bytes)| bytes >= 16_384 && at.elapsed() < Duration::from_millis(420))
            && self
                .peers
                .values()
                .any(|p| p.joined && p.link.writes.load().writing)
            && (self.ui.metrics.video.emergency().is_some()
                || self.peers.values().filter(|p| p.joined).all(|p| {
                    let load = p.link.writes.load();
                    load.slow.or(load.refresh).is_some()
                }))
    }
    pub(super) fn refresh_video(&mut self, who: Id, stream: u64) {
        if self.room.sharing == Some(self.me)
            && self.distribution.stream == stream
            && self.peers[&who].joined
            // A striped refresh can still be in flight on a slow hop.
            // Avoid adding a second large key while the first one drains.
            && !self.refresh_in_flight()
            && due(
                self.video_control.last_force,
                if self.ui.metrics.video.emergency().is_some()
                    || self.peers[&who].quality.economy.active
                {
                    750
                } else {
                    250
                },
            )
        {
            self.video_control.last_force = Some(Instant::now());
            self.ui.metrics.video.force_key();
        }
    }
    pub(super) fn video_tick(&mut self, periodic: bool) {
        let Some(owner) = self.room.sharing else {
            return;
        };
        if periodic {
            self.poll_recording(owner);
            if self.room.sharing != Some(owner) {
                return;
            }
        }
        let stream = self.distribution.stream;
        if owner == self.me {
            self.pace_video(periodic);
        }
        let shared = &self.ui.metrics.video;
        if owner != self.me {
            let wants = shared.take_repair() == Some(owner)
                || self.room.recording.as_ref().is_some_and(|grant| grant.0.take_key());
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
        let adapter_epoch = crate::av1::adapter_epoch();
        if self.video_control.survey.as_ref().is_none_or(|s| {
            s.adapter_epoch != adapter_epoch
                || s.generation != generation
                || s.offer != offer
                || s.members != members
        }) {
            if let Some(s) = self.video_control.survey.as_mut()
                && let Some(mode) = s.cached(self.me, generation, offer, &members)
                && shared.resolve_modes(
                    generation,
                    offer,
                    Some(Some(mode)),
                    s.common(self.me).map(|c| (s.probed, c)),
                )
            {
                s.generation = generation;
                s.offer = offer;
                shared.force_key();
                return;
            }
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
                self.peers[&id]
                    .link
                    .control_with(Wire::Probe(stream, nonce, offer), codec_request(offer));
            }
            let bus = self.net.bus.clone();
            tokio::task::spawn_blocking(move || {
                let _ = bus.blocking_send(Incoming::EncoderCaps(stream, nonce, offer.probe(true)));
            });
            self.video_control.last_survey = Some(Instant::now());
            self.video_control.retry = false;
            self.video_control.survey = Some(Survey {
                adapter_epoch,
                generation,
                offer,
                probed: offer,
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
                        self.peers[&id].link.control_with(
                            Wire::Probe(stream, s.nonce, offer),
                            codec_request(offer),
                        );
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
        if shared.resolve_modes(
            generation,
            offer,
            Some(agreed),
            s.common(self.me).map(|c| (s.probed, c)),
        ) {
            shared.force_key();
        }
    }
}

fn codec_request(offer: Offer) -> Option<Extension> {
    (offer.codec != crate::video::VideoCodec::Av1).then_some(Extension::PreferCodec(offer.codec))
}

#[test]
fn codec_extensions_reject_unknown_or_incomplete_capabilities() {
    use crate::video::VideoCodec;
    for kind in VideoCodec::ALL.into_iter().skip(1) {
        let request = postcard::to_allocvec(&(*b"VCP1", kind)).unwrap();
        assert!(matches!(Extension::decode(&request),Some(Extension::PreferCodec(k)) if k==kind));
        let response = postcard::to_allocvec(&(*b"VCR1", kind, [31u8; 8])).unwrap();
        assert!(
            matches!(Extension::decode(&response),Some(Extension::CodecRates(k,r)) if k==kind && r==[31;8])
        );
        assert!(Extension::decode(&response[..12]).is_none());
    }
    assert!(Extension::decode(b"VCP1\x05").is_none());
    assert!(Extension::decode(b"VCR1\x01abcdefgh").is_none());
}

#[test]
fn cached_survey_matches_masks_and_rejects_stale_members_or_adapter() {
    let offer = Offer::new(
        (3840, 2160),
        crate::video::Quality {
            height: 2160,
            color: crate::video::Color::Hdr10,
            ..Default::default()
        },
    );
    let all = Caps {
        rates: [31; 8],
        hdr_display: true,
        ..Default::default()
    };
    let sdr = Caps {
        rates: [0, 31, 0, 0, 0, 7, 0, 31],
        ..Default::default()
    };
    let members = vec![(2, 7)];
    let mut s = Survey {
        adapter_epoch: crate::av1::adapter_epoch(),
        generation: 1,
        offer,
        probed: offer,
        nonce: 0,
        members: members.clone(),
        deadline: Instant::now(),
        answers: BTreeMap::from([(1, all), (2, sdr)]),
        done: true,
    };
    let mode = s
        .cached(
            1,
            2,
            Offer {
                height: 1440,
                ..offer
            },
            &members,
        )
        .unwrap();
    assert_eq!(
        (mode.height, mode.fps, mode.color),
        (1440, 30, crate::video::Color::Sdr8)
    );
    assert_eq!(
        s.cached(1, 2, Offer { fps: 45, ..offer }, &members)
            .unwrap()
            .fps,
        45
    );
    assert!(
        s.cached(
            1,
            2,
            Offer {
                height: 1800,
                ..offer
            },
            &members
        )
        .is_none()
    );
    assert!(s.cached(1, 2, offer, &vec![(2, 8)]).is_none());
    assert!(s.cached(1, 3, offer, &members).is_none());
    s.adapter_epoch = s.adapter_epoch.wrapping_sub(1);
    assert!(s.cached(1, 2, offer, &members).is_none());
}
