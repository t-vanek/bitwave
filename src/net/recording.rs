//! The presenter serializes all requests (including its own) for a single
//! recorder. Only the authenticated holder may update or release its turn.
use super::*;

impl Mesh {
    pub(super) fn announce_live(&self) {
        if self.room.sharing != Some(self.me) {
            return;
        }
        for peer in self.peers.values() {
            peer.link.control_with(
                Wire::Live(self.distribution.stream, self.room.sound),
                Some(Extension::RecordingInfo(self.room.recording_info.clone())),
            );
        }
    }

    pub(super) fn set_recording_allowed(&mut self, stream: u64, revision: u64, allowed: bool) {
        let info = &self.room.recording_info;
        if self.room.sharing != Some(self.me)
            || stream != self.distribution.stream
            || info.revision != revision
            || !self.room.recording_pending.is_empty()
            || info.allowed == allowed
            || (allowed && (self.ui.media.borrow().locked || media_blocked()))
        {
            return;
        }
        self.room.update_recording(
            RecordingInfo {
                stream,
                revision: revision + 1,
                allowed,
                ..Default::default()
            },
            self.room.sound,
        );
        if !allowed {
            // Control, relayed video and datagrams can overtake each other.
            // Fence *all* outgoing screen data, including helper stripes.
            self.room.recording_pending = self
                .peers
                .iter()
                .filter(|(_, peer)| peer.recording_ready || !peer.joined)
                .map(|(&id, _)| id)
                .collect();
            if !self.room.recording_pending.is_empty() {
                self.video_control.recording_deadline =
                    Some(Instant::now() + Duration::from_secs(8));
            }
        }
        self.video_control.reported_recording = None;
        self.announce_live();
        self.state();
    }

    pub(super) fn confirm_recording_stopped(&self, owner: Id) {
        let info = &self.room.recording_info;
        if !info.allowed && info.revision != 0 && self.room.recording.is_none() {
            self.peers[&owner].link.control_with(
                Wire::Roster(Vec::new()),
                Some(Extension::RecordingStopped(info.stream, info.revision)),
            );
        }
    }

    pub(super) fn recording_peer_done(&mut self, who: Id) {
        if self.room.sharing == Some(self.me) && self.room.recording_pending.remove(&who) {
            if self.room.recording_pending.is_empty() {
                self.video_control.recording_deadline = None;
                self.ui.metrics.video.force_key();
            }
            self.state();
        }
    }

    pub(super) fn receive_recording_info(&mut self, info: RecordingInfo) {
        let old = &self.room.recording_info;
        if info.stream != old.stream || info.revision < old.revision || *old == info {
            return;
        }
        if old.revision != info.revision {
            self.video_control.reported_recording = None;
        } else if old.allowed != info.allowed || info.turn < old.turn {
            return;
        }
        self.room.update_recording(info, self.room.sound);
        self.sync_recorder();
        self.state();
    }

    pub(super) fn sync_recorder(&self) -> Option<RecordingAction> {
        let info = &self.room.recording_info;
        self.room
            .recording
            .as_ref()?
            .0
            .synchronize(info.turn, info.recorder.map(|id| id == self.me))
    }

    pub(super) fn recording_activity(
        &mut self,
        who: Id,
        stream: u64,
        revision: u64,
        turn: u64,
        action: RecordingAction,
    ) {
        let info = &mut self.room.recording_info;
        if self.room.sharing != Some(self.me)
            || stream != info.stream
            || revision != info.revision
            || !info.apply(who, turn, action)
        {
            return;
        }
        // Publish each transition in order, even a release followed immediately
        // by another claim. A competing click is never queued for the next turn.
        self.sync_recorder();
        self.announce_live();
        self.state();
    }

    pub(super) fn poll_recording(&mut self, owner: Id) {
        if owner == self.me
            && self
                .video_control
                .recording_deadline
                .is_some_and(|t| Instant::now() >= t)
        {
            self.input(Input::Do(Action::Share(false)));
            self.report(Event::Notice(
                "Sdílení skončilo, protože se nepodařilo potvrdit zákaz nahrávání.".into(),
            ));
            return;
        }
        let Some(action) = self.sync_recorder() else {
            self.video_control.reported_recording = None;
            return;
        };
        let info = &self.room.recording_info;
        let turn = info.turn;
        if owner == self.me {
            self.recording_activity(self.me, info.stream, info.revision, turn, action);
        } else if self.video_control.reported_recording != Some((turn, action))
            && let Some(peer) = self.peers.get(&owner).filter(|p| p.joined)
        {
            peer.link.control_with(
                Wire::Roster(Vec::new()),
                Some(Extension::RecordingActivity(
                    info.stream,
                    info.revision,
                    turn,
                    action,
                )),
            );
            self.video_control.reported_recording = Some((turn, action));
        }
    }
}
