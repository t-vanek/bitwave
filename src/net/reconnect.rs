//! Room-local recovery. Addresses are short-lived hints, never authorization.
//! All attempts use the normal authenticated handshake and archive exchange.
use super::*;

const QUIET: Duration = Duration::from_secs(24);
const GRACE: Duration = Duration::from_secs(10);
const RETAIN: Duration = Duration::from_secs(90);

struct Contact {
    addr: EndpointAddr,
    expires: Instant,
    next: Instant,
    attempt: u32,
}

#[derive(Default)]
pub(super) struct Recovery {
    contacts: BTreeMap<Id, Contact>,
    last_tick: Option<Instant>,
    grace_until: Option<Instant>,
    // After an interruption even a temporary room must keep seeking peers.
    pub(super) interrupted: bool,
}

impl Recovery {
    pub(super) fn missing(&self) -> bool {
        !self.contacts.is_empty()
    }

    pub(super) fn restored(&mut self, who: Id) {
        self.contacts.remove(&who);
        self.interrupted = !self.contacts.is_empty();
    }

    fn remember(&mut self, addr: EndpointAddr, now: Instant) {
        self.interrupted = true;
        if self.contacts.len() >= CAPACITY
            && let Some((&oldest, _)) = self.contacts.iter().min_by_key(|(_, c)| c.expires)
        {
            self.contacts.remove(&oldest);
        }
        self.contacts.insert(
            id(addr.id),
            Contact {
                addr,
                expires: now + RETAIN,
                next: now + Duration::from_millis(rand::random_range(400..950)),
                attempt: 0,
            },
        );
    }

    pub(super) fn lost(&mut self, peer: &Peer) {
        if !peer.joined {
            return;
        }
        if let Some(iroh::endpoint::ConnectionError::ApplicationClosed(close)) =
            peer.link.conn.close_reason()
            && (close.reason.as_ref() == b"left" || close.error_code == 35u32.into())
        {
            return;
        }
        self.remember(peer.address.clone(), Instant::now());
    }

    pub(super) fn refresh(&mut self, now: Instant) {
        self.grace_until = Some(now + GRACE);
        for c in self.contacts.values_mut() {
            c.next = now + Duration::from_millis(rand::random_range(200..750));
            c.attempt = 0;
        }
    }

    fn in_grace(&mut self, now: Instant) -> bool {
        if self
            .last_tick
            .replace(now)
            .is_some_and(|last| now.duration_since(last) >= GRACE)
        {
            self.grace_until = Some(now + GRACE);
        }
        self.grace_until.is_some_and(|until| now < until)
    }

    fn due(&mut self, now: Instant, dialing: &BTreeSet<Id>) -> Vec<EndpointAddr> {
        self.contacts.retain(|_, c| c.expires > now);
        let mut due = Vec::new();
        for (who, c) in &mut self.contacts {
            if now >= c.next && !dialing.contains(who) {
                let seconds = (2u64 << c.attempt.min(4)).min(30);
                c.next = now
                    + Duration::from_secs(seconds)
                    + Duration::from_millis(rand::random_range(0..500));
                c.attempt += 1;
                due.push(c.addr.clone());
            }
        }
        due
    }
}

// An already saved room can start before Windows has brought up a socket.
// Retry only transport setup. Ticket, storage and access errors are final.
pub(super) fn retry_bind(error: &anyhow::Error) -> bool {
    use iroh::endpoint::BindError;
    use std::io::ErrorKind;
    match error.downcast_ref::<BindError>() {
        Some(BindError::Sockets { source, .. }) => !matches!(
            source.kind(),
            ErrorKind::PermissionDenied
                | ErrorKind::AddrInUse
                | ErrorKind::InvalidInput
                | ErrorKind::Unsupported
        ),
        Some(BindError::CreateNetmonMonitor { .. }) => true,
        _ => false,
    }
}

impl Mesh {
    pub(super) fn apply_media(&mut self, mut old: MediaIntent, next: MediaIntent) {
        if old.lock_epoch != next.lock_epoch {
            // Always revoke an outstanding grant, even when the watch channel
            // coalesced a lock, an unlock and a subsequent explicit request.
            let me = &self.room.members[&self.me];
            if me.listening || me.mic {
                self.input(Input::Do(Action::Call {
                    listening: false,
                    mic: false,
                }));
            }
            self.input(Input::Do(Action::Share(false)));
            old = MediaIntent::default();
            if next.locked {
                return;
            }
        }
        if (old.listening, old.mic) != (next.listening, next.mic) {
            self.input(Input::Do(Action::Call {
                listening: next.listening,
                mic: next.mic,
            }));
        }
        if old.share_revision != next.share_revision {
            match next.share {
                Some((sound, allowed)) if !media_blocked() && !next.locked => {
                    self.propose(sound, allowed);
                }
                Some(_) => {}
                None => self.input(Input::Do(Action::Share(false))),
            }
        }
        if old.recording_change != next.recording_change
            && let Some((stream, revision, allowed)) = next.recording_change
        {
            self.set_recording_allowed(stream, revision, allowed);
        }
    }

    // Only the session owning the live devices knows what to advertise.
    // Rejoining must never open the microphone, issue a new share request,
    // change the capture source or take ownership from another presenter.
    pub(super) fn resume_media(&mut self, rejoined: Option<Id>) {
        if media_blocked() || self.ui.media.borrow().locked {
            if let Some(who) = rejoined {
                self.tell(who, Wire::Call(false, false));
            }
            return;
        }
        let me = &self.room.members[&self.me];
        let call = Wire::Call(me.listening, me.listening && me.mic);
        if let Some(who) = rejoined {
            self.tell(who, call);
        } else {
            self.all(call);
        }
        match self.room.sharing {
            Some(owner) if owner == self.me => {
                if rejoined.is_none() {
                    // A migrated path keeps its existing token and sequence.
                    self.announce_live();
                }
                if self.peers.values().any(|p| p.joined) {
                    self.ui.metrics.video.resume();
                }
            }
            Some(owner) if rejoined.is_none_or(|id| id == owner) => {
                self.ui.metrics.video.request_repair(owner);
                self.video_control.reported_recording = None;
            }
            _ => {}
        }
    }

    pub(super) fn route_changed(&mut self, now: Instant) {
        self.recovery.refresh(now);
        self.resume_media(None);
        self.net.directory.refresh();
        let ep = self.net.ep.clone();
        tokio::spawn(async move {
            ep.network_change().await;
        });
        for p in self.peers.values_mut() {
            p.next_direct = now;
        }
    }

    pub(super) fn recover_links(&mut self, now: Instant, can_dial: bool) -> Result<()> {
        // Authenticated rosters normally arrive every four seconds, even in
        // silent rooms. Time asleep must not count as a missed heartbeat.
        let grace = self.recovery.in_grace(now);
        let mut stale = Vec::new();
        for (&who, p) in &self.peers {
            if !grace && now.duration_since(p.last_seen) >= QUIET {
                p.link.conn.close(1u32.into(), b"inactive");
                stale.push(who);
            }
        }
        for who in stale {
            self.lost(who)?;
        }
        if self.recovery.missing() {
            let due = self.recovery.due(now, &self.dialing);
            if can_dial {
                self.learn(due);
            }
            if !self.recovery.missing() {
                self.state();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wake_gives_existing_links_time_to_respond_but_never_masks_a_stall_forever() {
        let start = Instant::now();
        let wake = start + Duration::from_secs(3600);
        let mut r = Recovery::default();
        assert!(!r.in_grace(start));
        assert!(r.in_grace(wake));
        assert!(r.in_grace(wake + Duration::from_secs(9)));
        assert!(!r.in_grace(wake + GRACE));
        let changed = wake + GRACE + Duration::from_secs(1);
        r.refresh(changed);
        assert!(r.in_grace(changed + Duration::from_secs(1)));
        assert!(!r.in_grace(changed + GRACE));
    }

    #[test]
    fn retries_are_bounded_and_new_route_resets_delay_without_extending_lifetime() {
        let now = Instant::now();
        let addr = EndpointAddr::new(iroh::SecretKey::from_bytes(&rand::random()).public());
        let who = id(addr.id);
        let mut r = Recovery::default();
        r.remember(addr.clone(), now);
        let empty = BTreeSet::new();
        assert!(r.due(now, &empty).is_empty());
        let at = now + Duration::from_secs(1);
        assert!(r.due(at, &BTreeSet::from([who])).is_empty());
        assert_eq!(r.due(at, &empty), vec![addr.clone()]);
        assert!(r.due(at + Duration::from_secs(1), &empty).is_empty());
        r.refresh(at);
        assert_eq!(
            r.due(at + Duration::from_secs(1), &empty),
            vec![addr.clone()]
        );
        assert!(r.due(now + RETAIN, &empty).is_empty());
        assert!(!r.missing());
        r.remember(addr, now);
        r.restored(who);
        assert!(r.due(at, &empty).is_empty());
    }
}
