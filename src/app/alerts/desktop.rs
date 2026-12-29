//! A single desktop state, computed after polling both active and parked rooms.
use super::*;
use crate::net::history::ambience::{Messages, Notices};

unsafe extern "C" {
    fn bw_attention(messages: u32, requests: u32, flags: u32);
    fn bw_notify(title: *const u16, body: *const u16, call: i32, popup: i32, pulse: i32);
    fn bw_clear_notice();
}

// Keep in sync with desktop_notifications.h.
const TASKBAR: u32 = 1;
const TRAY: u32 = 2;
const RINGING: u32 = 4;
const RING_TIMEOUT: Duration = Duration::from_secs(35);

#[derive(Default, Debug, PartialEq, Eq)]
struct Badges {
    messages: u32,
    requests: u32,
    flags: u32,
}

impl Alerts {
    fn masked(&self) -> bool {
        self.private || self.quiet || !self.prefs.visuals
    }

    fn room_count(&self, n: Notices, unread: u32, mentions: u32) -> u32 {
        if unread == 0 || !n.visuals.unwrap_or(self.prefs.visuals) || n.muted() {
            return 0;
        }
        match n.messages.unwrap_or(self.prefs.messages) {
            Messages::All => unread,
            Messages::Mentions => mentions.min(unread),
            Messages::None => 0,
        }
    }

    pub(super) fn system_notice(&mut self, target: Target, kind: Kind, title: &str, body: &str) {
        if self.masked() {
            return;
        }
        let call = kind == Kind::Call;
        let pulse = self.prefs.taskbar_badge
            && !self.prefs.reduced_motion
            && (call || kind == Kind::Message && target != Target::Updates);
        if !self.prefs.windows_toasts && !pulse {
            return;
        }
        if self.prefs.windows_toasts {
            self.system_target = Some((target, kind));
        }
        let title = wide(title);
        let body = wide(body);
        // SAFETY: the desktop bridge copies these NUL-terminated strings synchronously.
        unsafe {
            bw_notify(
                title.as_ptr(),
                body.as_ptr(),
                call.into(),
                self.prefs.windows_toasts.into(),
                pulse.into(),
            );
        }
    }

    pub(super) fn clear_system(&mut self) {
        if self.system_target.take().is_some() && self.attached {
            // SAFETY: only the main window thread owns the pending notification.
            unsafe { bw_clear_notice() };
        }
    }

    pub(super) fn end_ringing(&mut self, target: Target) {
        if self.ringing.is_none_or(|(active, _)| active != target) {
            return;
        }
        self.ringing = None;
        if self.system_target == Some((target, Kind::Call)) {
            self.clear_system();
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|t| t.kind == Kind::Call && t.target == target)
        {
            self.toast = None;
        }
        self.finish_call_notice(target);
    }
}

impl BitWave {
    fn room_badges(&self) -> impl Iterator<Item = (u64, u32)> + '_ {
        let a = &self.alerts;
        std::iter::once((
            self.tab_id,
            a.room_count(a.room, a.unread, a.unread_mentions),
        ))
        .chain(
            self.hub
                .parked()
                .map(|r| (r.id, a.room_count(r.notices, r.unread, r.unread_mentions))),
        )
    }

    pub(super) fn unread_target(&self) -> Option<Target> {
        self.room_badges()
            .find(|(_, count)| *count != 0)
            .map(|(id, _)| Target::Room(id))
            .or_else(|| (self.private_unread() != 0).then_some(Target::Friends))
    }

    fn badges(&self) -> Badges {
        let a = &self.alerts;
        if a.masked() || self.media_locked() {
            return Badges::default();
        }
        let mut flags = 0;
        if a.prefs.taskbar_badge {
            flags |= TASKBAR;
        }
        if a.prefs.tray_badge {
            flags |= TRAY;
        }
        if a.ringing.is_some() {
            flags |= RINGING;
        }
        Badges {
            messages: self
                .room_badges()
                .fold(self.private_unread() as u32, |sum, (_, n)| {
                    sum.saturating_add(n)
                }),
            requests: self.friend_requests() as u32,
            flags,
        }
    }

    pub(super) fn sync_desktop_alerts(&mut self, ctx: &Context) {
        if let Some((target, since)) = self.alerts.ringing {
            let gone = match target {
                Target::Room(id) if id == self.tab_id => {
                    self.alerts.room.muted() || !self.alerts.room.visuals.unwrap_or(true)
                }
                Target::Room(id) => !self
                    .hub
                    .parked()
                    .any(|r| r.id == id && !r.notices.muted() && r.notices.visuals.unwrap_or(true)),
                _ => false,
            };
            let remaining = RING_TIMEOUT.saturating_sub(since.elapsed());
            if gone || remaining.is_zero() || self.alerts.masked() || self.media_locked() {
                self.alerts.end_ringing(target);
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
        if let Some((target, kind)) = self.alerts.system_target {
            let done = match (target, kind) {
                (Target::Room(id), Kind::Message) => {
                    !self.room_badges().any(|(t, n)| t == id && n != 0)
                }
                (Target::Friends, Kind::Message) => self.private_unread() == 0,
                (_, Kind::Call) => self.alerts.ringing.is_none(),
                _ => self.alerts.focused,
            };
            if done || self.alerts.masked() || !self.alerts.prefs.windows_toasts {
                self.alerts.clear_system();
            }
        }
        if self.alerts.attached {
            let state = self.badges();
            // SAFETY: only scalar state crosses the UI-thread boundary.
            unsafe { bw_attention(state.messages, state.requests, state.flags) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_takes_priority_without_losing_messages() {
        let mut a = BitWave::default();
        a.alerts.focused = true;
        a.alerts.notify(Kind::Message, "Eva", "první");
        assert_eq!(a.badges().messages, 1);
        a.alerts.direct_notice(true);
        a.alerts.notify(Kind::Message, "Eva", "druhá");
        a.alerts.stop_ring();
        assert_eq!(a.badges().flags, TASKBAR | TRAY | RINGING);
        assert!(
            a.alerts
                .toast
                .as_ref()
                .is_some_and(|t| t.kind == Kind::Call)
        );
        a.alerts.stop_direct_ring();
        assert_eq!(a.badges().messages, 2);
        assert_eq!(a.badges().flags, TASKBAR | TRAY);
        assert!(a.alerts.toast.is_none());
    }

    #[test]
    fn message_badges_respect_room_filters_and_local_privacy() {
        let mut a = BitWave::default();
        a.alerts.room.messages = Some(Messages::Mentions);
        a.alerts.notify(Kind::Message, "Eva", "ahoj");
        assert_eq!(a.unread_target(), None);
        a.alerts.notify_inner(Kind::Message, "Eva", "zmínka", true);
        assert_eq!(a.badges().messages, 1);
        a.alerts.prefs.tray_badge = false;
        assert_eq!(a.badges().flags, TASKBAR);
        a.alerts.prefs.taskbar_badge = false;
        assert_eq!(a.badges().flags, 0);
        a.alerts.quiet = true;
        assert_eq!(a.badges(), Badges::default());
        a.alerts.quiet = false;
        a.alerts.protect_notices(true);
        assert_eq!(a.badges(), Badges::default());
        assert_eq!(a.alerts.unread, 2);
    }

    #[test]
    fn desktop_notice_clears_on_read_share_or_ring_timeout() {
        let mut a = BitWave::default();
        let ctx = Context::default();
        let target = Target::Room(a.tab_id);
        a.alerts.unread = 1;
        a.alerts.system_target = Some((target, Kind::Message));
        a.sync_desktop_alerts(&ctx);
        assert!(a.alerts.system_target.is_some());
        a.alerts.unread = 0;
        a.sync_desktop_alerts(&ctx);
        assert!(a.alerts.system_target.is_none());
        a.alerts.system_target = Some((target, Kind::Message));
        a.alerts.set_display_sharing(true);
        assert!(a.alerts.system_target.is_none());
        a.alerts.focused = true;
        a.alerts.prefs.previews = true;
        a.alerts.notify(Kind::Call, "Soukromá místnost", "");
        assert!(!a.alerts.toast.as_ref().unwrap().text.contains("Soukromá"));
        a.alerts.ringing = Some((target, Instant::now() - RING_TIMEOUT));
        a.alerts.system_target = Some((target, Kind::Call));
        a.sync_desktop_alerts(&ctx);
        assert!(a.alerts.system_target.is_none() && a.alerts.ringing.is_none());
        assert!(a.alerts.toast.is_none());
    }

    #[test]
    fn room_ring_starts_only_for_live_transition_and_ends_with_caller() {
        let mut a = BitWave {
            me: Some(1),
            ..Default::default()
        };
        a.room.join(1, "Eva".into()).unwrap();
        a.room.join(2, "Jan".into()).unwrap();
        let before = a.room.clone();
        let mut next = before.clone();
        next.members.get_mut(&2).unwrap().listening = true;
        a.room_sounds(&next, true);
        assert!(a.alerts.ringing.is_none());
        a.room_sounds(&next, false);
        assert_ne!(a.badges().flags & RINGING, 0);
        a.room = next;
        a.room_sounds(&before, false);
        assert!(a.alerts.ringing.is_none());
    }
}
