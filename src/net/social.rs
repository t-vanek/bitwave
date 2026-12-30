//! Ephemeral controls on a single authenticated mesh link. They never enter
//! the replicated chat log and carry neither sender nor destination identity.
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

pub type Profile = [u8; 32];
pub const STATUS_LIMIT: usize = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Presence {
    #[default]
    Online,
    Away,
    Busy,
    Invisible,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Signal {
    Offer([u8; 24]),
    Accept([u8; 24]),
    Decline([u8; 24]),
    Presence(Presence, String),
    Typing(bool),
    Ring(u64),
    Answer(u64, bool),
    Hangup(u64),
    Cancel([u8; 24]),
}

impl Signal {
    pub fn valid(&self) -> bool {
        match self {
            Self::Offer(secret)
            | Self::Accept(secret)
            | Self::Decline(secret)
            | Self::Cancel(secret) => *secret != [0; 24],
            Self::Presence(Presence::Invisible, text) => text.is_empty(),
            Self::Presence(_, text) => {
                text.len() <= STATUS_LIMIT * 4
                    && text.chars().count() <= STATUS_LIMIT
                    && !text.chars().any(|ch| {
                        ch.is_control()
                            || matches!(ch, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                    })
            }
            _ => true,
        }
    }

    pub(super) fn decode(tail: &[u8]) -> Option<Self> {
        let payload = tail.strip_prefix(b"SOC1")?;
        // Two one-byte discriminants, a two-byte length and 100 UTF-8 scalars.
        if payload.len() > 4 + 4 * STATUS_LIMIT {
            return None;
        }
        let (signal, rest) = postcard::take_from_bytes::<Self>(payload).ok()?;
        (rest.is_empty() && signal.valid()).then_some(signal)
    }
}

// Separate budgets keep frequent typing updates from suppressing call control.
#[derive(Default)]
pub(super) struct Rate {
    start: Option<Instant>,
    requests: u8,
    presence: u8,
    typing: u8,
    calls: u8,
}

impl Rate {
    pub(super) fn allow(&mut self, signal: &Signal, now: Instant) -> bool {
        if self
            .start
            .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(10))
        {
            *self = Self {
                start: Some(now),
                ..Self::default()
            };
        }
        let (used, limit) = match signal {
            Signal::Offer(_) | Signal::Accept(_) | Signal::Decline(_) | Signal::Cancel(_) => {
                (&mut self.requests, 6)
            }
            Signal::Presence(..) => (&mut self.presence, 12),
            Signal::Typing(_) => (&mut self.typing, 32),
            Signal::Ring(_) | Signal::Answer(..) | Signal::Hangup(_) => (&mut self.calls, 18),
        };
        if *used >= limit {
            return false;
        }
        *used += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        net::{Input, Output, RoomOptions, Session, VOICE_BYTES, identity},
        network_tests::full,
        room::{Action, Event},
    };

    fn encoded(signal: &Signal) -> Vec<u8> {
        postcard::to_allocvec(&(*b"SOC1", signal)).unwrap()
    }

    #[test]
    fn controls_are_bounded_and_unambiguous() {
        for signal in [
            Signal::Offer([1; 24]),
            Signal::Accept([2; 24]),
            Signal::Decline([3; 24]),
            Signal::Cancel([1; 24]),
            Signal::Presence(Presence::Online, "🌊".repeat(STATUS_LIMIT)),
            Signal::Presence(Presence::Away, "Oběd".into()),
            Signal::Presence(Presence::Busy, "Nerušit".into()),
            Signal::Presence(Presence::Invisible, String::new()),
            Signal::Typing(true),
            Signal::Ring(u64::MAX),
            Signal::Answer(u64::MAX, false),
            Signal::Hangup(u64::MAX),
        ] {
            let mut bytes = encoded(&signal);
            assert_eq!(Signal::decode(&bytes), Some(signal));
            assert_eq!(Signal::decode(&bytes[..bytes.len() - 1]), None);
            bytes.push(0);
            assert_eq!(Signal::decode(&bytes), None);
        }
        for signal in [
            Signal::Offer([0; 24]),
            Signal::Accept([0; 24]),
            Signal::Decline([0; 24]),
            Signal::Cancel([0; 24]),
            Signal::Presence(Presence::Invisible, "secret".into()),
            Signal::Presence(Presence::Busy, "\n".into()),
            Signal::Presence(Presence::Online, "\u{202e}".into()),
            Signal::Presence(Presence::Away, "á".repeat(STATUS_LIMIT + 1)),
        ] {
            assert!(!signal.valid());
            assert_eq!(Signal::decode(&encoded(&signal)), None);
        }
        assert_eq!(Signal::decode(b"SOC2\x04\x00"), None);
    }

    #[test]
    fn typing_budget_does_not_consume_call_or_presence_budget() {
        let mut rate = Rate::default();
        let now = Instant::now();
        let typing = Signal::Typing(true);
        for _ in 0..32 {
            assert!(rate.allow(&typing, now));
        }
        assert!(!rate.allow(&typing, now));
        assert!(rate.allow(&Signal::Hangup(42), now));
        assert!(rate.allow(&Signal::Presence(Presence::Invisible, String::new()), now));
        assert!(rate.allow(&typing, now + Duration::from_secs(10)));
    }

    fn wait<T>(session: &Session, select: impl Fn(Output) -> Option<T>) -> T {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            match session
                .rx
                .recv_timeout(end.saturating_duration_since(Instant::now()))
                .unwrap()
            {
                Output::Failed(err) => panic!("social session: {err}"),
                event => {
                    if let Some(value) = select(event) {
                        return value;
                    }
                }
            }
        }
    }

    #[test]
    fn only_the_target_receives_private_controls_in_a_three_way_mesh() {
        let alice = Session::start("Alice".into(), None);
        let invite = wait(&alice, |out| match out {
            Output::Invite(code) => Some(code),
            _ => None,
        });
        let bob = Session::start("Bob".into(), Some(invite.clone()));
        full(&bob, 2);
        let carol = Session::start("Carol".into(), Some(invite));
        full(&bob, 3);
        full(&carol, 3);
        let room = wait(&alice, |out| match out {
            Output::Report(Event::State(r))
                if r.members.len() == 3
                    && r.members
                        .values()
                        .all(|m| m.links == 2 && m.profile.is_some()) =>
            {
                Some(r)
            }
            _ => None,
        });
        let key = |name| {
            room.members
                .values()
                .find(|m| m.name == name)
                .unwrap()
                .profile
                .unwrap()
        };
        let sender = key("Alice");
        let target = key("Bob");
        assert_ne!(target, key("Carol"));

        let send = |to, msg| alice.tx.try_send(Input::Social(to, msg)).unwrap();
        let next = |session: &Session| {
            wait(session, |out| match out {
                Output::Post(_) => panic!("social control entered room history"),
                Output::Social(from, signal) => {
                    assert_eq!(from, sender);
                    Some(signal)
                }
                _ => None,
            })
        };
        send(None, Signal::Offer([8; 24]));
        send(None, Signal::Ring(8));
        send(
            Some(target),
            Signal::Presence(Presence::Invisible, "secret".into()),
        );
        let private = [
            Signal::Offer([9; 24]),
            Signal::Presence(Presence::Busy, "Pracuji".into()),
            Signal::Presence(Presence::Invisible, String::new()),
            Signal::Ring(9),
        ];
        for signal in &private {
            send(Some(target), signal.clone());
        }
        // The ordered control stream delivers this only after any earlier
        // signals. No timeout or sleep is needed to prove Carol saw none.
        send(None, Signal::Typing(true));
        for signal in private {
            assert_eq!(next(&bob), signal);
        }
        assert_eq!(next(&bob), Signal::Typing(true));
        assert_eq!(next(&carol), Signal::Typing(true));
    }

    #[test]
    fn paired_friends_exchange_messages_and_a_direct_call() {
        use std::{sync::mpsc, thread};
        // Test signers are thread-local. Exchange only public keys before
        // launching both independent clients, without loading a real profile.
        let secret = rand::random();
        let start = |name: &'static str, tx: mpsc::Sender<Profile>, rx: mpsc::Receiver<Profile>| {
            thread::spawn(move || {
                let owner = *identity::profile_key().unwrap().public().as_bytes();
                tx.send(owner).unwrap();
                let peer = rx.recv_timeout(Duration::from_secs(10)).unwrap();
                let options = RoomOptions::Pair {
                    secret,
                    owner,
                    peer,
                };
                let session = Session::configured(name.into(), None, None, false, true, options);
                (session, owner)
            })
        };
        let (a_tx, a_rx) = mpsc::channel();
        let (b_tx, b_rx) = mpsc::channel();
        let a = start("Alice", a_tx, b_rx);
        let b = start("Bob", b_tx, a_rx);
        let (alice, ka) = a.join().unwrap();
        let (bob, kb) = b.join().unwrap();
        assert_ne!(ka, kb);
        for session in [&alice, &bob] {
            wait(session, |out| match out {
                Output::Invite(_) => panic!("pair issued a room invitation"),
                Output::Report(Event::State(r))
                    if r.members.len() == 2 && r.members.values().all(|m| m.links == 1) =>
                {
                    for member in r.members.values() {
                        assert_eq!(
                            member.profile,
                            Some(if member.name == "Alice" { ka } else { kb })
                        );
                    }
                    Some(())
                }
                _ => None,
            });
        }

        for (from, to, signer, text) in [
            (&alice, &bob, ka, "Soukromá zpráva"),
            (&bob, &alice, kb, "Soukromá odpověď"),
        ] {
            assert!(from.action(Action::Chat(text.into())));
            wait(to, |out| match out {
                Output::Post(post) if !post.mine && post.body == text => {
                    assert_eq!(post.key, signer);
                    Some(())
                }
                _ => None,
            });
        }
        let control = |from: &Session, to: &Session, sender, target, signal: Signal| {
            from.tx
                .try_send(Input::Social(Some(target), signal.clone()))
                .unwrap();
            wait(to, |out| match out {
                Output::Social(key, received) => {
                    assert_eq!(key, sender);
                    assert_eq!(received, signal);
                    Some(())
                }
                _ => None,
            });
        };
        control(&alice, &bob, ka, kb, Signal::Ring(42));
        control(&bob, &alice, kb, ka, Signal::Answer(42, true));

        // No physical input or output device is opened by a Session.
        for session in [&alice, &bob] {
            assert!(session.action(Action::Call {
                listening: true,
                mic: true
            }));
        }
        let in_call = |session: &Session| {
            wait(session, |out| match out {
                Output::Report(Event::State(r))
                    if r.members.len() == 2 && r.members.values().all(|m| m.mic) =>
                {
                    Some(r)
                }
                _ => None,
            })
        };
        in_call(&alice);
        let room = in_call(&bob);
        let caller = room
            .members
            .values()
            .find(|m| m.profile == Some(ka))
            .unwrap()
            .id;
        alice
            .tx
            .try_send(Input::Voice(vec![42; VOICE_BYTES]))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(6);
        while bob.mixer.first(caller).is_none() {
            assert!(Instant::now() < deadline, "missing paired voice");
            thread::sleep(Duration::from_millis(10));
        }
        assert!(bob.mixer.first(caller).unwrap() > 0.01);
        assert!(bob.mixer.stats(caller).is_some());
        control(&bob, &alice, kb, ka, Signal::Hangup(42));
    }
}
