//! Resolve actions against the verified identity in the selected room.
use super::*;

#[derive(Default)]
pub(in crate::app) struct MemberInfo {
    pub(in crate::app) profile: bool,
    pub(in crate::app) friend: bool,
    pub(in crate::app) call: bool,
    pub(in crate::app) presence: Option<Presence>,
}

impl BitWave {
    pub(in crate::app) fn roster_info(&self, member: &crate::room::Member) -> MemberInfo {
        let (Some(key), Some(owner)) = (member.profile, self.room_profile()) else {
            return MemberInfo::default();
        };
        if self.media_locked() || self.social.failed || self.social.book.owner != Some(owner) {
            return MemberInfo::default();
        }
        let friend = key != owner
            && self
                .social
                .book
                .people
                .get(&key)
                .is_some_and(|contact| contact.relation == Relation::Friend);
        let presence = if key == owner {
            Some(self.social.book.status)
        } else if friend {
            self.social
                .links
                .get(&key)
                .filter(|chat| chat.connected)
                .and_then(|chat| chat.presence.as_ref().map(|(state, _)| *state))
        } else {
            None
        }
        .filter(|status| *status != Presence::Invisible);
        MemberInfo {
            profile: key != owner,
            friend,
            call: friend
                && matches!(presence, Some(Presence::Online | Presence::Away))
                && self.social.call.is_none()
                && !self.line_busy(),
            presence,
        }
    }

    pub(in crate::app) fn open_roster_peer(&mut self, peer: Peer, call: bool) {
        self.show_roster_peer(peer, call, true);
    }

    pub(in crate::app) fn open_roster_contact(&mut self, peer: Peer) {
        self.show_roster_peer(peer, false, false);
    }

    fn show_roster_peer(&mut self, peer: Peer, call: bool, conversation: bool) {
        let Some(member) = self.room.members.get(&peer) else {
            return;
        };
        let Some(key) = member.profile else { return };
        let info = self.roster_info(member);
        if !info.profile || call && !info.call {
            return;
        }
        self.social.choose(key);
        self.social.conversations = conversation && info.friend;
        self.social.open = true;
        if call {
            self.dial(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_actions_respect_the_room_identity_and_friendship() {
        let mut app = BitWave {
            me: Some(1),
            ..Default::default()
        };
        for id in [1, 2] {
            app.room.join(id, format!("Člen {id}")).unwrap();
            app.room.members.get_mut(&id).unwrap().profile = Some([id as u8; 32]);
        }
        app.refresh_contacts();
        app.open_roster_peer(1, false);
        app.open_roster_peer(2, true);
        assert!(!app.social.open);
        app.open_roster_peer(2, false);
        assert_eq!(app.social.chosen, Some([2; 32]));
        assert!(!app.social.conversations);
        app.social.book.people.insert(
            [2; 32],
            Contact {
                name: "Člen 2".into(),
                secret: [7; 24],
                relation: Relation::Friend,
            },
        );
        app.open_roster_peer(2, false);
        assert!(app.social.conversations);
        app.open_roster_contact(2);
        assert!(app.social.open && !app.social.conversations);
        assert_eq!(app.social.chosen, Some([2; 32]));
        assert!(!app.roster_info(&app.room.members[&2]).call);
        app.social.open = false;
        app.social.book.owner = Some([3; 32]);
        app.open_roster_peer(2, false);
        assert!(!app.social.open);
    }
}
