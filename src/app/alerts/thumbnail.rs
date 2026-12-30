//! Quick actions below the primary window's taskbar thumbnail. A click
//! must still apply to the same call and room after network events are polled.
use super::*;

unsafe extern "C" {
    fn bw_thumbnail(buttons: *const u8);
    fn bw_take_tool() -> u32;
}

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Tool {
    #[default]
    None,
    Inbox,
    Unread,
    Friends,
    Join,
    Answer,
    Decline,
    Mute,
    Unmute,
    BlockPtt,
    EnablePtt,
    Silence,
    Listen,
    Pick,
    Stop,
    HangUp,
    Cancel,
    OpenRoom,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Toolbar {
    buttons: [Tool; 7],
    owner: u64,
    direct: Option<Instant>,
}

impl Toolbar {
    fn action(&self, current: Self, code: u32) -> Option<Tool> {
        if code == 0 || current.owner != self.owner || current.direct != self.direct {
            return None;
        }
        self.buttons
            .iter()
            .zip(current.buttons)
            .find_map(|(&then, now)| (then == now && then as u32 == code).then_some(now))
    }
}

impl BitWave {
    fn thumbnail(&self) -> Toolbar {
        use Tool::*;
        if !self.alerts.prefs.thumbnail_actions
            || self.alerts.private
            || self.media_locked()
            || self.endpoint.updating()
            || crate::net::media_blocked()
        {
            return Toolbar::default();
        }
        let remote = self
            .hub
            .parked()
            .find(|r| r.calling || r.presenting || r.requesting);
        let direct = self.social.call.as_ref();
        let talking =
            self.social.audio.is_some() || self.call.is_some() || self.hub.owner_has_call();
        let presenting = self.sharing.is_some()
            || self.requesting
            || self.me.is_some() && self.me == self.room.sharing
            || remote
                .as_ref()
                .is_some_and(|r| r.presenting || r.requesting);
        let mut tools = Toolbar {
            owner: remote.as_ref().map_or(self.tab_id, |r| r.id),
            direct: direct.map(|c| c.started()),
            ..Default::default()
        };
        let buttons = &mut tools.buttons;
        let free = !self.room_dialog_open()
            && !self.voice.trial.active()
            && !self.view.fullscreen
            && !self.hub.sidebar.drawer
            && !self.members_drawer;
        if free {
            buttons[0] = if self.alerts.prefs.visuals
                && !self.alerts.quiet
                && self.unread_target().is_some()
            {
                Unread
            } else {
                Inbox
            };
            if !talking && !presenting && direct.is_none() {
                buttons[1] = Friends;
            }
        }
        if let Some(call) = direct {
            if call.incoming() {
                buttons[2] = Answer;
                buttons[6] = Decline;
            } else if !talking {
                buttons[6] = Cancel;
            }
        } else if free {
            if !talking && remote.is_none() {
                if let Some((Target::Room(id), _)) = self.alerts.ringing
                    && id != self.tab_id
                {
                    tools.owner = id;
                    buttons[2] = OpenRoom;
                } else if self.in_room() && !self.room.reconnecting {
                    buttons[2] = Join;
                }
            }
            if self.in_room()
                && !self.social.open
                && self.role_allows_share()
                && remote.is_none()
                && !self.room.reconnecting
                && self.room.sharing.is_none()
            {
                buttons[5] = Pick;
            }
        }
        if talking {
            let (ptt, blocked) = self.owner_ptt();
            buttons[3] = if ptt {
                if self.unavailable() {
                    None
                } else if blocked {
                    EnablePtt
                } else {
                    BlockPtt
                }
            } else if self.active_mic() {
                Mute
            } else {
                Unmute
            };
            buttons[4] = if self.voice_settings.silent() {
                Listen
            } else {
                Silence
            };
            buttons[6] = HangUp;
        }
        if presenting {
            buttons[5] = Stop;
        }
        tools
    }

    pub(super) fn sync_thumbnail(&mut self) {
        if !self.alerts.attached {
            return;
        }
        let tools = self.thumbnail();
        if self.alerts.tools != Some(tools) {
            // SAFETY: repr(u8), seven contiguous action codes copied synchronously.
            unsafe { bw_thumbnail(tools.buttons.as_ptr().cast()) };
            self.alerts.tools = Some(tools);
        }
    }

    pub(in crate::app) fn thumbnail_click(&mut self) {
        if !self.alerts.attached {
            return;
        }
        // SAFETY: the main thread consumes one queued button, never a pointer.
        let code = unsafe { bw_take_tool() };
        if code == 0 {
            return;
        }
        self.apply_thumbnail(code);
    }

    fn apply_thumbnail(&mut self, code: u32) {
        let Some(old) = self.alerts.tools else { return };
        let Some(action) = old.action(self.thumbnail(), code) else {
            return;
        };
        match action {
            Tool::None => {}
            Tool::Inbox => self.alerts.center_open = true,
            Tool::Unread => {
                if let Some(target) = self.unread_target() {
                    self.alerts.read_latest(target, Kind::Message);
                    self.follow_notice(target);
                }
            }
            Tool::Friends => self.open_people(),
            Tool::OpenRoom => self.hub.jump(old.owner),
            Tool::Join => self.listen_to_room(false),
            Tool::Answer => {
                self.answer_direct();
                if let Some(peer) = self.direct_peer() {
                    self.follow_notice(Target::Social(DirectCall(peer)));
                }
            }
            Tool::Decline | Tool::Cancel => self.finish_direct(true),
            Tool::HangUp if self.social.call.is_some() => self.finish_direct(true),
            Tool::HangUp => {
                let parked = self.remote_media();
                self.with_owner(|a| {
                    a.end_call();
                    if parked {
                        a.playback = None;
                    }
                });
                self.hub.restore_audio |= parked;
            }
            Tool::Mute | Tool::Unmute | Tool::BlockPtt | Tool::EnablePtt => {
                self.with_owner(Self::toggle_mic);
            }
            Tool::Silence | Tool::Listen => self.toggle_sound(),
            Tool::Pick => {
                self.expanded = false;
                self.choose_source();
            }
            Tool::Stop => {
                let parked = self.remote_media();
                self.with_owner(Self::stop_share);
                self.hub.restore_audio |= parked;
            }
        }
    }
}

#[cfg(test)]
impl BitWave {
    pub(in crate::app) fn test_thumbnail_click(&mut self, slot: usize) {
        let tools = self.thumbnail();
        self.alerts.tools = Some(tools);
        self.apply_thumbnail(tools.buttons[slot] as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_commands_cannot_answer_a_different_call_or_control_a_different_room() {
        let mut old = Toolbar {
            owner: 5,
            direct: Some(Instant::now()),
            ..Default::default()
        };
        old.buttons[2] = Tool::Answer;
        let code = Tool::Answer as u32;
        assert_eq!(old.action(old, code), Some(Tool::Answer));
        assert_eq!(old.action(old, 0), None);
        assert_eq!(old.action(old, u32::MAX), None);
        let mut now = old;
        now.direct = old.direct.map(|t| t + Duration::from_secs(1));
        assert_eq!(old.action(now, code), None);
        now = old;
        now.owner += 1;
        assert_eq!(old.action(now, code), None);
        now = old;
        now.buttons[2] = Tool::Join;
        assert_eq!(old.action(now, code), None);
    }

    #[test]
    fn thumbnail_follows_unread_and_hides_when_disabled_or_locked() {
        let mut a = BitWave::default();
        assert_eq!(a.thumbnail().buttons[..2], [Tool::Inbox, Tool::Friends]);
        a.alerts.notify(Kind::Message, "Eva", "Ahoj");
        assert_eq!(a.thumbnail().buttons[0], Tool::Unread);
        a.alerts.prefs.thumbnail_actions = false;
        assert_eq!(a.thumbnail(), Toolbar::default());
        a.alerts.prefs.thumbnail_actions = true;
        a.alerts.tools = Some(a.thumbnail());
        a.alerts.protect_notices(true);
        a.apply_thumbnail(Tool::Unread as u32);
        assert!(!a.alerts.jump);
        assert_eq!(a.thumbnail(), Toolbar::default());
    }
}
