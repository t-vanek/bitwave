//! Device-level mute is distinct from losing a network route. Never restore
//! capture from the previous room state, a reconnect or a stale share grant.
use super::*;

impl BitWave {
    pub(super) fn media_locked(&self) -> bool {
        self.hub.silent_before_lock.is_some()
    }

    pub(super) fn lock_media(&mut self) {
        let silent = self.voice_settings.silent();
        self.hub.silent_before_lock.get_or_insert(silent);
        self.voice_settings.set_silent(true);
        self.clear_pending_media();
        self.share_dialog = None;
        self.downloads_open = false;
        self.quick = Default::default();
        self.hub.navigation = Default::default();
        self.alerts.clear_center();
        self.preferences.transition = Default::default();
        self.members_drawer = false;
        self.close_social();
        self.close_pip();
        self.hub.floating = false;
        self.cancel_record();
        self.release_keys();

        // Revoke all outgoing media before waiting for any device to close.
        self.each_media_room(|a| {
            a.requesting = false;
            if let Some(grant) = &a.room.recording {
                grant.0.stop();
            }
            if let Some(session) = &a.session {
                session.lock_media();
            }
        });
        self.each_media_room(|a| {
            a.sharing = None;
            a.paused_share = None;
            a.presenter_preview = false;
            if let Some(call) = &mut a.call {
                call.mute();
            }
            a.call = None;
            a.playback = None;
            a.share_sound_muted = true;
            a.keys.blocked = true;
            a.source = Default::default();
            a.sound = false;
            a.media.cancel_files();
            a.media.pause_visuals();
            if let Some(me) = a.me {
                if a.room.sharing == Some(me) {
                    a.room.leave_share();
                }
                if let Some(member) = a.room.members.get_mut(&me) {
                    member.listening = false;
                    member.mic = false;
                }
            }
        });
        self.close_picker();
        self.voice = Default::default();
        self.effects.output = Default::default();
        self.effects.preview = false;
        self.effects.was_playing = false;
        self.effects.video = None;
        self.voice_settings.reset_ambience();
        self.texture = None;
        self.view = Default::default();
        self.expanded = false;
    }

    pub(super) fn unlock_media(&mut self) {
        let Some(silent) = self.hub.silent_before_lock.take() else {
            return;
        };
        // Flush keys which arrived before the native registration was removed.
        self.release_keys();
        self.each_media_room(|a| {
            if let Some(session) = &a.session {
                session.unlock_media();
            }
        });
        if let Some(session) = &self.session {
            session.video_visible(true);
        }
        self.voice_settings.set_silent(silent);
    }
}
