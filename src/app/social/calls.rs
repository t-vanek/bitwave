use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Incoming,
    Outgoing,
    Active,
}

pub(in crate::app) struct Direct {
    pub(super) peer: Profile,
    id: u64,
    pub(super) phase: Phase,
    pub(super) since: Instant,
    last: Instant,
    sent: Instant,
}

impl Direct {
    fn new(peer: Profile, id: u64, phase: Phase) -> Self {
        let since = Instant::now();
        Self {
            peer,
            id,
            phase,
            since,
            last: since,
            sent: since,
        }
    }
    pub(in crate::app) fn incoming(&self) -> bool {
        self.phase == Phase::Incoming
    }
    pub(in crate::app) fn started(&self) -> Instant {
        self.since
    }
    fn expired(&self) -> bool {
        if self.phase == Phase::Active {
            self.last.elapsed() > Duration::from_secs(20)
        } else {
            self.since.elapsed() > Duration::from_secs(35)
        }
    }
}

impl Social {
    pub(in crate::app) fn audio_friend(&self) -> Option<(Profile, &str)> {
        let call = self.call.as_ref()?;
        self.audio.as_ref()?;
        Some((call.peer, &self.book.people.get(&call.peer)?.name))
    }
    pub(in crate::app) fn audio_target(&self) -> Option<&Session> {
        let call = self.call.as_ref()?;
        if call.phase != Phase::Active {
            return None;
        }
        self.links.get(&call.peer).map(|chat| &chat.session)
    }
    pub(in crate::app) fn sync_audio(&self) {
        if let Some(session) = self.audio_target() {
            session.action(Action::Call {
                listening: self.audio.is_some(),
                mic: self.audio.as_ref().is_some_and(Call::mic),
            });
        }
    }
}

impl BitWave {
    pub(super) fn line_busy(&self) -> bool {
        self.call.is_some()
            || self.remote_media()
            || self.sharing.is_some()
            || self.requesting
            || self.confirm
            || self.voice.trial.active()
            || self.media_locked()
            || crate::net::media_blocked()
    }
    pub(super) fn dial(&mut self, peer: Profile) {
        if self.social.call.is_some() || self.line_busy() {
            self.social.error =
                "Nejdřív ukonči probíhající hovor, sdílení nebo test mikrofonu.".into();
            return;
        }
        let id = rand::random();
        if self.social.send(peer, Signal::Ring(id)) {
            self.social.error.clear();
            self.social.call = Some(Direct::new(peer, id, Phase::Outgoing));
        } else {
            self.social.error = "Kamarád není dostupný.".into();
        }
    }
    pub(in crate::app) fn answer_direct(&mut self) {
        let Some(call) = self.social.call.as_ref() else {
            return;
        };
        if call.phase != Phase::Incoming || call.expired() {
            return;
        }
        self.connect_direct(call.peer, call.id);
    }
    fn connect_direct(&mut self, peer: Profile, id: u64) {
        if self.line_busy() || !self.social.links.get(&peer).is_some_and(|c| c.connected) {
            self.finish_direct(true);
            self.social.error = "Hovor už není dostupný nebo se používá zvukové zařízení.".into();
            return;
        }
        self.alerts.stop_direct_ring();
        let session = &self.social.links[&peer].session;
        self.voice_settings.apply_room(Default::default());
        match Call::listen(
            session.mixer.clone(),
            self.voice_settings.clone(),
            self.playback_port(),
        ) {
            Ok(audio) => {
                // A ring or an accepted invitation never opens the microphone.
                self.keys.blocked = true;
                self.playback = None;
                self.social.call = Some(Direct::new(peer, id, Phase::Active));
                self.social.audio = Some(audio);
                self.social.sync_audio();
                if self.social.send(peer, Signal::Answer(id, true)) {
                    self.alerts.direct_cue(alerts::Cue::Connect);
                } else {
                    self.finish_direct(true);
                    self.social.error = "Nepodařilo se potvrdit hovor.".into();
                }
            }
            Err(e) => {
                self.finish_direct(true);
                self.social.error = format!("Zvuk hovoru se nepodařilo spustit. {e}");
            }
        }
    }
    pub(in crate::app) fn finish_direct(&mut self, tell: bool) {
        let Some(call) = self.social.call.take() else {
            return;
        };
        if let Some(chat) = self.social.links.get(&call.peer) {
            chat.session.action(Action::Call {
                listening: false,
                mic: false,
            });
            chat.session.mixer.clear();
        }
        self.social.audio = None;
        self.alerts.stop_direct_ring();
        if tell {
            self.social.send(
                call.peer,
                if call.phase == Phase::Incoming {
                    Signal::Answer(call.id, false)
                } else {
                    Signal::Hangup(call.id)
                },
            );
        }
        if call.phase == Phase::Active {
            self.release_keys();
            self.restore_playback();
            self.alerts.direct_cue(alerts::Cue::Disconnect);
        }
    }
    pub(super) fn direct_signal(&mut self, peer: Profile, signal: Option<Signal>) {
        if let Some(Signal::Ring(id)) = signal {
            if self.social.call.is_some()
                || self.line_busy()
                || matches!(
                    self.social.book.status,
                    Presence::Busy | Presence::Invisible
                )
                || !self.social.links.get(&peer).is_some_and(|c| c.connected)
            {
                self.social.send(peer, Signal::Answer(id, false));
                return;
            }
            self.social.call = Some(Direct::new(peer, id, Phase::Incoming));
            self.alerts.direct_notice(peer, true);
            return;
        }
        let Some(call) = &mut self.social.call else {
            return;
        };
        if call.peer != peer {
            return;
        }
        match signal {
            None => self.finish_direct(false),
            Some(Signal::Hangup(id)) if id == call.id => self.finish_direct(false),
            Some(Signal::Answer(id, ok)) if id == call.id => match call.phase {
                Phase::Outgoing if ok && !call.expired() => self.connect_direct(peer, id),
                Phase::Outgoing => {
                    self.finish_direct(false);
                    self.social.error = "Hovor nebyl přijat.".into();
                }
                Phase::Active if ok => call.last = Instant::now(),
                _ => {}
            },
            _ => {}
        }
    }
    pub(super) fn tick_direct(&mut self) {
        let recover = self.social.audio.is_some() && self.can_recover_audio();
        if recover {
            self.recover_call_devices(true);
        }
        let Some(call) = &mut self.social.call else {
            return;
        };
        if call.expired() {
            self.finish_direct(true);
            self.social.error = "Hovor vypršel.".into();
        } else if !recover && let Some(e) = self.social.audio.as_ref().and_then(Call::error) {
            self.finish_direct(true);
            self.social.error = format!("Chyba zvuku. {e}");
        } else if call.phase == Phase::Active && call.sent.elapsed() >= Duration::from_secs(5) {
            call.sent = Instant::now();
            let (peer, id) = (call.peer, call.id);
            self.social.send(peer, Signal::Answer(id, true));
        }
    }
}
