//! Suspend only resources owned by the expired device. Keep room sessions,
//! calls, PTT settings, history and drafts in the same process.
use super::*;
use std::sync::atomic::Ordering;
#[cfg(test)]
mod fixture;

impl BitWave {
    // At teardown WM_NCDESTROY has already closed the process-wide gate.
    // The local grant is checked here and checked again after the native
    // endpoint has decided whether the new window can use media.
    fn presenter_still_authorized(&self, suspended: bool) -> bool {
        !self.media_locked()
            && !self.room.reconnecting
            && !suspended
            && self.me.is_some()
            && self.me == self.room.sharing
    }

    pub(crate) fn suspend_graphics(&mut self) {
        self.alerts.attached = false;
        self.cancel_record();
        self.release_keys();
        self.with_owner(Self::suspend_call_input);
        self.close_picker();
        self.close_tabs();
        self.close_pip();
        self.texture = None;
        let hidden = self.view.hidden;
        self.view = Default::default();
        self.view.hidden = hidden;
        self.performance = Default::default();
        self.effects.video = None;
        self.hub.sidebar.clear();
        self.each_media_room(|a| {
            a.media.pause_visuals();
            let share = a.sharing.take();
            let mut granted = false;
            if let Some(s) = &a.session {
                s.video_visible(false);
                s.metrics.video_epoch.fetch_add(1, Ordering::AcqRel);
                *s.redraw.lock().unwrap() = None;
                if let Some(share) = share {
                    granted = a.presenter_still_authorized(s.metrics.video.suspended())
                        && !share.absence_expired()
                        && !s.tx.is_closed();
                    drop(share);
                    s.metrics.video.invalidate_adapter();
                }
                if !granted && (a.requesting || a.me.is_some() && a.me == a.room.sharing) {
                    // Cancellation must still work while the gate is closed.
                    s.cancel_share();
                }
            }
            a.requesting = granted;
        });
    }

    pub(crate) fn restore_graphics(&mut self, cc: &eframe::CreationContext<'_>, video: bool) {
        self.restore_window(cc);
        self.restore_endpoint();
        if video {
            self.error =
                "Grafické zařízení bylo obnoveno. Dostupnost sdílení závisí na původním zdroji."
                    .into();
        }
        self.with_owner(Self::restore_call_input);
        let visible = self.tab_id;
        self.each_media_room(|a| {
            let granted = std::mem::take(&mut a.requesting);
            let Some(session) = &a.session else { return };
            let allowed = video
                && !a.media_locked()
                && !crate::net::media_blocked()
                && !session.tx.is_closed();
            session.video_visible(allowed && visible == a.tab_id);
            if a.me.is_some() && a.room.sharing == a.me {
                if allowed
                    && granted
                    && a.presenter_still_authorized(session.metrics.video.suspended())
                    && a.source.target.valid()
                {
                    session.metrics.new_stream();
                    session.metrics.video.force_key();
                    let share = Share::start(
                        session.tx.clone(),
                        a.source.clone(),
                        a.room.sound,
                        a.local.quality(a.quality),
                        session.metrics.clone(),
                    );
                    share.set_absence_timeout(a.endpoint.policy().absence_minutes);
                    share
                        .video
                        .preview_enabled
                        .store(visible == a.tab_id && !a.view.hidden, Ordering::Relaxed);
                    a.sharing = Some(share);
                } else {
                    session.cancel_share();
                }
            }
        });
    }
}

#[test]
fn renderer_recovery_requires_the_original_active_presenter() {
    let mut a = BitWave::default();
    assert!(!a.presenter_still_authorized(false));
    a.me = Some(7);
    a.room.sharing = Some(8);
    assert!(!a.presenter_still_authorized(false));
    a.room.sharing = a.me;
    assert!(a.presenter_still_authorized(false));
    assert!(!a.presenter_still_authorized(true));
    a.room.reconnecting = true;
    assert!(!a.presenter_still_authorized(false));
    a.room.reconnecting = false;
    a.hub.silent_before_lock = Some(false);
    assert!(!a.presenter_still_authorized(false));
}

#[test]
fn reset_abandons_an_unconfirmed_source_and_keeps_chat_state() {
    let mut a = BitWave {
        requesting: true,
        draft: "koncept".into(),
        ..Default::default()
    };
    a.suspend_graphics();
    assert!(!a.requesting);
    assert_eq!(a.draft, "koncept");
    assert!(a.sharing.is_none());
}

#[test]
fn renderer_reset_keeps_private_preview_and_saved_input_preferences() {
    let mut a = BitWave::default();
    a.view.hidden = true;
    a.view.fullscreen = true;
    a.keys.blocked = true;
    a.keys.config.ptt = true;
    a.alerts.hidden = true;
    a.alerts.prefs.visuals = false;
    a.alerts.prefs.presence_sound = false;
    let shortcuts = a.keys.config;
    let notices = a.alerts.prefs;
    a.suspend_graphics();
    assert!(a.alerts.hidden && a.view.hidden && !a.view.fullscreen);
    assert!(a.keys.blocked && a.keys.config == shortcuts);
    assert_eq!(a.alerts.prefs, notices);
}
