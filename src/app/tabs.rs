//! An open room owns its session and local chat state. The desktop, saved-room
//! index, audio controls and global shortcuts always stay on the main UI thread.
use super::*;
use crate::net::{archive::Cursor, nearby::Tag};
use std::mem::swap;

enum TabAction {
    Select,
    Settings,
    JumpToChat,
    ReturnFromPip,
}

#[derive(Default)]
pub(super) struct Hub {
    pub(super) members_hidden: bool,
    pub(super) sidebar: rooms::Sidebar,
    rooms: Vec<Slot>,
    pub(super) pip: Option<pip::Pinned>,
    pub background: bool,
    serial: u64,
    owner_controls: bool,
    pending: Option<(u64, TabAction)>,
    restore_audio: bool,
    pub(super) silent_before_lock: Option<bool>,
    protected_drafts:
        std::collections::BTreeMap<crate::net::archive::Hash, crate::net::LockedDraft>,
    draft_lost: bool,
}

// Swap only room-local fields. Reuse the same event handlers for visible and
// hidden rooms, without cloning secrets, the read index or an audio device.
macro_rules! room_fields {
    ($($field:ident: $ty:ty),* $(,)?) => {
        #[derive(Default)]
        struct Slot {
            $($field:$ty,)*
            unread: u32,
            initial_peers: bool,
            blocked: bool,
            status: String,
            choice: crate::net::history::ambience::Choice,
            room_key: Option<crate::net::archive::Hash>,
        }
        impl Slot {
            fn exchange(&mut self, a:&mut BitWave) {
                $(swap(&mut self.$field,&mut a.$field);)*
                swap(&mut self.find.history,&mut a.find.history);
                swap(&mut self.unread,&mut a.alerts.unread);
                swap(&mut self.initial_peers,&mut a.alerts.initial_peers);
                swap(&mut self.status,&mut a.nodes.status);
                if a.social.audio.is_none() {swap(&mut self.blocked,&mut a.keys.blocked);}
                swap(&mut self.choice,&mut a.effects.choice);
                swap(&mut self.room_key,&mut a.effects.room_key);
                a.alerts.room=a.local.notices;
            }
        }
    }
}
room_fields! {
    tab_id:u64, local:Personal, typing:social::Typing, session:Option<Session>, me:Option<Peer>, room:Room, ticket:String, ticket_tag:Option<Tag>,
    find:find::Finder, join:bool, name:String, invite:String,
    chat:VecDeque<Line>, draft:String, media:media::Panel, ledger:crate::net::identity::Status,
    read_room:Option<(Tag, Cursor)>, error:String, call:Option<Call>,
    sharing:Option<Share>, requesting:bool, source:screen::Source, sound:bool,
    share_sound_muted:bool, playback:Option<crate::app_sound::Playback>,
    updating:bool, update_status:String,
}
impl Slot {
    fn presenting(&self) -> bool {
        self.sharing.is_some() || (self.me.is_some() && self.room.sharing == self.me)
    }

    fn owns_media(&self) -> bool {
        self.call.is_some() || self.requesting || self.presenting()
    }
}
pub(super) struct Online<'a> {
    pub id: u64,
    pub title: &'a str,
    pub tag: Option<Tag>,
    pub room: &'a Room,
    pub unread: u32,
    pub calling: bool,
    pub requesting: bool,
    pub presenting: bool,
}

impl Hub {
    pub fn owner_has_call(&self) -> bool {
        self.owner().is_some_and(|i| self.rooms[i].call.is_some())
    }
    pub fn parked(&self) -> impl Iterator<Item = Online<'_>> {
        self.rooms.iter().map(|s| Online {
            id: s.tab_id,
            title: &s.find.title,
            tag: s.ticket_tag,
            room: &s.room,
            unread: s.unread,
            calling: s.call.is_some(),
            requesting: s.requesting,
            presenting: s.presenting(),
        })
    }
    pub fn connected(&self) -> bool {
        !self.rooms.is_empty()
    }
    pub fn owner(&self) -> Option<usize> {
        self.rooms.iter().position(Slot::owns_media)
    }
    pub fn by_tag(&self, tag: Tag) -> Option<u64> {
        self.rooms
            .iter()
            .find(|r| r.ticket_tag == Some(tag))
            .map(|r| r.tab_id)
    }
    pub fn by_code(&self, code: &str) -> Option<u64> {
        let id = crate::net::identity::room_id(code);
        self.rooms
            .iter()
            .find(|r| {
                r.ticket == code
                    || (id.is_some() && crate::net::identity::room_id(&r.ticket) == id)
                    || crate::net::matches_locked_invite(&r.ticket, code)
            })
            .map(|r| r.tab_id)
    }
    pub fn total(&self, current: u32) -> u32 {
        self.rooms
            .iter()
            .fold(current, |n, r| n.saturating_add(r.unread))
    }
    pub fn select(&mut self, id: u64) {
        self.pending = Some((id, TabAction::Select));
    }
    pub fn settings(&mut self, id: u64) {
        self.pending = Some((id, TabAction::Settings));
    }
    pub fn jump(&mut self, id: u64) {
        self.pending = Some((id, TabAction::JumpToChat));
    }
    pub fn controlling_other(&self) -> bool {
        self.owner_controls
    }
    pub fn next_id(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }
}
impl BitWave {
    pub(crate) fn open_home(
        &mut self,
        history: crate::net::history::History,
        plan: crate::net::history::Startup,
    ) {
        let mut warning = std::mem::take(&mut self.error);
        if let Some(e) = history.error.as_ref().or(history.resume.error.as_ref()) {
            warning = e.clone();
        }
        self.find.history = Some(history);
        let mut drafts = std::mem::take(&mut self.hub.protected_drafts);
        // Reserve each slot before polling any session. Completion order must
        // never decide tab order or which room gets keyboard focus.
        for entry in plan.rooms {
            self.name = entry.nickname.clone().expect("startup requires a nickname");
            self.ticket_tag = entry.tag();
            self.ticket.clone_from(&entry.code);
            self.connect_saved(entry);
            if self.media_locked() {
                self.share_sound_muted = true;
                if let Some(session) = &self.session {
                    session.lock_media();
                }
            }
            if let Some(encrypted) = self.effects.room_key.and_then(|id| drafts.remove(&id)) {
                match encrypted.open() {
                    Ok(text) => self.draft = text,
                    Err(_) => self.hub.draft_lost = true,
                }
            }
            if let Some(session) = &self.session {
                session.video_visible(false);
            }
            self.park();
        }
        if self.hub.connected() {
            self.exchange(plan.selected);
            self.hub.rooms.remove(plan.selected);
            if let Some(s) = &self.session {
                s.video_visible(true);
            }
        }
        if std::mem::take(&mut self.hub.draft_lost) || !drafts.is_empty() {
            if !warning.is_empty() {
                warning.push(' ');
            }
            warning.push_str("Některé rozepsané zprávy se po odemčení nepodařilo obnovit.");
        }
        self.error = warning;
    }

    pub(super) fn each_media_room(&mut self, f: impl Fn(&mut Self)) {
        f(self);
        for i in 0..self.hub.rooms.len() {
            self.exchange(i);
            f(self);
            self.exchange(i);
        }
    }

    pub(super) fn clear_pending_media(&mut self) {
        self.hub.pending = None;
        self.hub.restore_audio = false;
    }

    // Drop connections and decrypted room state without recording "leave".
    // Only DPAPI-protected text drafts survive in this process, keyed by room
    // identity, never by tab order, display name or a transferable invite.
    pub(super) fn drop_locked_rooms(&mut self) {
        use zeroize::Zeroize;
        if !self.media_locked() {
            self.lock_media();
        }
        self.each_media_room(|a| {
            if !a.find.ephemeral
                && !a.draft.is_empty()
                && let Some(id) = a.effects.room_key
            {
                match crate::net::LockedDraft::protect(&a.draft) {
                    Ok(draft) => {
                        a.hub.protected_drafts.insert(id, draft);
                    }
                    Err(_) => a.hub.draft_lost = true,
                }
            }
            a.draft.zeroize();
            a.invite.zeroize();
            a.ticket.zeroize();
            a.name.zeroize();
            for line in &mut a.chat {
                line.body.zeroize();
            }
        });
        if let Some(h) = &mut self.find.history {
            h.reads.flush();
            h.ambiences.flush();
        }
        self.hub.rooms.clear();
        let collapsed = self.hub.sidebar.collapsed;
        self.hub.sidebar = Default::default();
        self.hub.sidebar.collapsed = collapsed;
        self.reset(String::new());
        self.find.history = None;
        self.find.ephemeral = false;
        self.voice_settings.set_silent(true);
    }

    // A network failure, update or normal shutdown is not an explicit leave.
    pub(super) fn leave_room(&mut self) {
        let mut reason = String::new();
        if !self.find.ephemeral
            && let Some(id) = self.effects.room_key
        {
            let resume = &mut self.find.saved().resume;
            resume.leave(id);
            reason = resume.error.clone().unwrap_or_default();
        }
        self.reset(reason);
    }
    pub(super) fn return_from_pip(&mut self) {
        if self.pip_here() {
            self.close_pip();
        } else if let Some(pin) = &self.hub.pip {
            // Keep the parked decoder and texture alive until activate() has
            // transferred the frame. The current tab still has to be painted.
            self.hub.pending = Some((pin.tab, TabAction::ReturnFromPip));
        }
    }

    pub(super) fn close_pip(&mut self) {
        let Some(pin) = self.hub.pip.take() else {
            return;
        };
        // A parked tab only keeps decoding for as long as it is pinned.
        let parked = if pin.tab == self.tab_id {
            self.session.as_ref().filter(|_| self.hub.background)
        } else {
            self.hub
                .rooms
                .iter()
                .find(|r| r.tab_id == pin.tab)
                .and_then(|r| r.session.as_ref())
        };
        if let Some(session) = parked {
            session.video_visible(false);
        }
    }

    pub(super) fn send_to_contact(
        &self,
        peer: crate::net::social::Profile,
        msg: crate::net::social::Signal,
    ) -> bool {
        let routes = std::iter::once((&self.room, &self.session))
            .chain(self.hub.rooms.iter().map(|r| (&r.room, &r.session)));
        routes
            .filter(|(room, _)| room.members.values().any(|m| m.profile == Some(peer)))
            .any(|(_, s)| {
                s.as_ref().is_some_and(|s| {
                    s.tx.try_send(Input::Social(Some(peer), msg.clone()))
                        .is_ok()
                })
            })
    }
    pub(super) fn any_session(&self) -> bool {
        self.session.is_some() || self.hub.connected()
    }
    // Evaluate before draining any room's events. Cover the time between
    // accepting the picker and starting capture, including a parked owner.
    pub(super) fn sharing_display(&self) -> bool {
        let covers_desktop = |requesting: bool, active: bool, source: &screen::Source| {
            (requesting || active) && !source.target.is_window()
        };
        covers_desktop(self.requesting, self.sharing.is_some(), &self.source)
            || self
                .hub
                .rooms
                .iter()
                .any(|slot| covers_desktop(slot.requesting, slot.sharing.is_some(), &slot.source))
    }
    pub(super) fn active_mic(&self) -> bool {
        self.social.audio.as_ref().is_some_and(Call::mic)
            || self.call.as_ref().is_some_and(Call::mic)
            || self
                .hub
                .rooms
                .iter()
                .any(|slot| slot.call.as_ref().is_some_and(Call::mic))
    }
    pub(super) fn sync_room_audio(&self) {
        let audio = if self.social.audio.is_some() || self.voice.trial.active() {
            Default::default()
        } else if let Some(i) = self.hub.owner() {
            self.hub.rooms[i].local.audio
        } else {
            self.local.audio
        };
        self.voice_settings.apply_room(audio);
    }
    pub(super) fn remote_media(&self) -> bool {
        !self.hub.background && self.hub.owner().is_some()
    }
    pub(super) fn with_owner(&mut self, f: impl FnOnce(&mut Self)) {
        if let Some(i) = self.hub.owner() {
            self.exchange(i);
            self.hub.owner_controls = true;
            f(self);
            self.hub.owner_controls = false;
            self.exchange(i);
        } else {
            f(self);
        }
    }
    fn exchange(&mut self, i: usize) {
        // Keep the vector in place. No per-frame allocation or session restart.
        let mut rooms = std::mem::take(&mut self.hub.rooms);
        rooms[i].exchange(self);
        self.hub.rooms = rooms;
        self.alerts.tab = self.tab_id;
    }
    fn blur(&mut self) {
        self.hub.sidebar.clear();
        self.close_tabs();
        self.close_picker();
        self.access = Default::default();
        self.copied = None;
        self.expanded = false;
        self.view = Default::default();
        if let Some(pin) = &mut self.hub.pip
            && pin.tab == self.tab_id
        {
            pin.parked = self.texture.take();
        }
        self.texture = None;
        self.alerts.jump = false;
        self.alerts.reading = false;
        self.effects.video = None;
        self.effects.clear_presence();
        self.find.browser = None;
        self.find.offline = None;
        self.media.pause_visuals();
        if let Some(s) = &self.session {
            s.video_visible(self.pip_here());
            s.mixer.ambient.set(self.effects.choice.track, 0, false);
        }
        if self.call.is_none() {
            self.playback = None;
        }
        if let Some(share) = &self.sharing {
            share
                .video
                .preview_enabled
                .store(false, std::sync::atomic::Ordering::Relaxed);
            share.video.preview.lock().unwrap().take();
        }
    }
    pub(super) fn add_room(&mut self) {
        if !self.in_room() {
            return;
        }
        self.blur();
        self.park();
    }
    fn park(&mut self) {
        let mut saved = Slot::default();
        saved.exchange(self);
        self.name = saved.name.clone();
        self.find.ephemeral = saved.find.ephemeral;
        self.find.copy_forward_setting(&saved.find);
        self.hub.rooms.push(saved);
        self.tab_id = self.hub.next_id();
        self.alerts.tab = self.tab_id;
        self.alerts.context = None;
    }
    pub(super) fn activate(&mut self, id: u64) {
        let Some(i) = self.hub.rooms.iter().position(|r| r.tab_id == id) else {
            return;
        };
        if self.session.is_some() && !self.in_room() && self.ticket.is_empty() {
            self.error = "Nejdřív dokonči nebo zruš připojování.".into();
            return;
        }
        self.blur();
        self.exchange(i);
        if let Some(pin) = &mut self.hub.pip
            && pin.tab == self.tab_id
        {
            self.texture = pin.parked.take();
        }
        if self.hub.rooms[i].session.is_none() {
            self.hub.rooms.remove(i);
        }
        self.alerts.context = None;
        self.effects.switching = false;
        if let Some(id) = self.effects.room_key {
            let resume = &mut self.find.saved().resume;
            resume.select(id);
            if let Some(e) = &resume.error {
                self.error = e.clone();
            }
        }
        if let Some(s) = &self.session {
            s.video_visible(true);
        }
        self.restore_playback();
    }
    pub(super) fn restore_playback(&mut self) {
        if !self.media_locked()
            && self.session.is_some()
            && self.room.sound
            && self.room.sharing.is_some()
            && self.room.sharing != self.me
            && self.playback.is_none()
            && !self.remote_media()
        {
            self.play_sound();
        }
    }
    pub(super) fn poll_rooms(&mut self, ctx: &Context) {
        if let Some((id, action)) = self.hub.pending.take() {
            self.activate(id);
            if self.tab_id == id {
                match action {
                    TabAction::Settings => self.open_tab(Tab::Room),
                    TabAction::JumpToChat => self.alerts.jump = true,
                    TabAction::ReturnFromPip if self.pip_here() => self.close_pip(),
                    TabAction::Select | TabAction::ReturnFromPip => {}
                }
            }
        }
        let reading = self.alerts.reading;
        let mut lost = None;
        let occupied = self.remote_media();
        self.hub.background = true;
        self.alerts.reading = false;
        for i in (0..self.hub.rooms.len()).rev() {
            let slot = &self.hub.rooms[i];
            let first = match slot.session.as_ref().map(|s| s.rx.try_recv()) {
                Some(Ok(event)) => Some(event),
                Some(Err(std::sync::mpsc::TryRecvError::Empty))
                    if !slot.owns_media()
                        && self.hub.pip.as_ref().is_none_or(|p| p.tab != slot.tab_id) =>
                {
                    continue;
                }
                _ => None,
            };
            self.exchange(i);
            if first.is_some() {
                self.alerts.context = Some(self.find.title.clone());
            }
            self.poll_room(ctx, first);
            self.alerts.context = None;
            self.exchange(i);
            if self.hub.rooms[i].session.is_none() {
                let r = self.hub.rooms.remove(i);
                lost = Some(format!("{} · {}", r.find.title, r.error));
            }
        }
        self.hub.background = false;
        self.alerts.context = None;
        self.alerts.reading = reading;
        if let Some(e) = lost {
            self.error = e;
        }
        if (occupied || self.hub.restore_audio) && !self.remote_media() {
            self.hub.restore_audio = false;
            self.restore_playback();
        }
        if self.hub.connected() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn room_bar(&mut self, ui: &mut Ui, r: Rect) -> Rect {
        if !self.in_room() && !self.hub.connected() {
            return r;
        }
        let y = r.bottom() - 52.;
        let p = ui.painter().clone();
        p.rect_filled(r.with_min_y(y), 0, PANEL);
        p.hline(r.x_range(), y, Stroke::new(1_f32, BORDER));
        let b = |x, w| rect(x, y + 9., w, 34.);
        let current = self.in_room();
        let mut end = r.right() - 12.;
        if current {
            end -= 40.;
            if icon_button(ui, b(end, 40.), Icon::Exit, "Opustit místnost", FIELD, ROSE) {
                self.leave_room();
                return r.with_max_y(y);
            }
            end -= 124.;
            self.social_button(ui, b(end, 116.));
            end -= 8.;
        }
        let owner = self.hub.owner();
        if let Some(i) = owner {
            let slot = &self.hub.rooms[i];
            let has_call = slot.call.is_some();
            let reconnecting = slot.room.reconnecting;
            let mic = slot.call.as_ref().is_some_and(Call::mic);
            let ptt = slot.local.audio.ptt.unwrap_or(self.keys.config.ptt);
            let blocked = slot.blocked;
            let presenting = slot.presenting();
            let shares = presenting || slot.requesting;
            let name = slot.find.title.clone();
            let id = slot.tab_id;
            let mut stop = false;
            let mut leave = false;
            let mut toggle = false;
            let mut silent = false;
            if shares {
                stop = if current && has_call && r.width() < 1040. {
                    end -= 40.;
                    icon_button(ui, b(end, 40.), Icon::Stop, "Zastavit sdílení", FIELD, ROSE)
                } else {
                    end -= 126.;
                    button(ui, b(end, 126.), "Zastavit", Some(Icon::Stop), FIELD, ROSE)
                };
                end -= 6.;
            }
            if has_call {
                end -= 40.;
                leave = button(ui, b(end, 40.), "", Some(Icon::Phone), FIELD, ROSE);
                ui.allocate_rect(b(end, 40.), Sense::hover())
                    .on_hover_text("Odejít z hovoru");
                end -= 46.;
                silent = button(
                    ui,
                    b(end, 40.),
                    "",
                    Some(if self.voice_settings.silent() {
                        Icon::Silent
                    } else {
                        Icon::Speaker
                    }),
                    FIELD,
                    MINT,
                );
                ui.allocate_rect(b(end, 40.), Sense::hover())
                    .on_hover_text("Zapnout nebo vypnout poslech");
                end -= 46.;
                toggle = button(
                    ui,
                    b(end, 40.),
                    "",
                    Some(if mic {
                        Icon::Mic
                    } else if ptt && !blocked {
                        Icon::Push
                    } else {
                        Icon::Mute
                    }),
                    FIELD,
                    if mic || (ptt && !blocked) { MINT } else { ROSE },
                );
                ui.allocate_rect(b(end, 40.), Sense::hover())
                    .on_hover_text(if ptt && blocked {
                        "Povolit Push to Talk"
                    } else if ptt {
                        "Zablokovat Push to Talk"
                    } else if mic {
                        "Ztlumit mikrofon"
                    } else {
                        "Zapnout mikrofon"
                    });
                end -= 6.;
            }
            end -= 176.;
            let status = b(end, 176.);
            p.rect_filled(status, 9, SELECTED);
            icon(
                &p,
                status.left_center() + vec2(18., 0.),
                if shares { Icon::Display } else { Icon::Phone },
                if reconnecting || (shares && !presenting) {
                    IRIS
                } else if presenting {
                    AMBER
                } else {
                    MINT
                },
            );
            fit_text(
                &p,
                status.shrink(5.).with_min_x(end + 36.),
                &name,
                14.,
                TEXT,
            );
            if ui
                .interact(status, ui.id().with("owner"), Sense::click())
                .on_hover_text(format!(
                    "{} · {name}\nKliknutím se vrátíš do místnosti.",
                    if reconnecting {
                        "Obnovuji spojení v původní místnosti"
                    } else if shares && !presenting {
                        "Čekám na sdílení"
                    } else if shares && has_call {
                        "Hovor a sdílení"
                    } else if shares {
                        "Sdílíš obrazovku"
                    } else {
                        "Hovor"
                    }
                ))
                .clicked()
            {
                self.hub.select(id);
            }
            end -= 10.;
            if stop || leave || toggle || silent {
                self.with_owner(|a| {
                    if stop {
                        a.stop_share();
                    }
                    if toggle {
                        a.toggle_mic();
                    }
                    if silent {
                        a.toggle_sound();
                    }
                    if leave {
                        a.end_call();
                        a.playback = None;
                    }
                });
                self.hub.restore_audio = true;
            }
        }
        if current {
            let start = self.room_controls(ui, r.with_min_y(y), owner.is_some());
            if owner.is_some() {
                self.room_settings(ui, b(start, 110.), true);
            } else {
                end -= 110.;
                self.room_settings(ui, b(end, 110.), false);
                let (short, full, color) = self.connection_status();
                let width = (end - start - 8.).min(200.);
                let status = b(end - width, width);
                p.circle_filled(status.left_center() + vec2(10., 0.), 3.8, color);
                fit_text(
                    &p,
                    status.shrink2(vec2(8., 0.)).with_min_x(status.left() + 21.),
                    short,
                    13.,
                    color,
                );
                ui.allocate_rect(status, Sense::hover()).on_hover_text(full);
            }
            return r.with_max_y(y);
        }
        // The lobby has its own saved list. Keep all parked sessions reachable
        // there, including temporary rooms with no saved entry.
        center(&p, b(12., 131.).center(), "Připojeno", 14., SUB);
        let mut strip =
            ui.new_child(UiBuilder::new().max_rect(rect(153., y + 8., end - 153., 42.)));
        let mut tabs = self
            .hub
            .rooms
            .iter()
            .map(|t| (t.tab_id, t.find.title.as_str(), t.unread))
            .collect::<Vec<_>>();
        tabs.sort_by_key(|t| t.0);
        let mut target = None;
        let mut settings = None;
        ScrollArea::horizontal()
            .id_salt("online-tabs")
            .show(&mut strip, |ui| {
                ui.horizontal(|ui| {
                    for (id, name, n) in tabs {
                        let active = id == self.tab_id;
                        let name = if name.is_empty() { "Místnost" } else { name };
                        let (tile, _) = ui.allocate_exact_size(vec2(177., 34.), Sense::hover());
                        let hit = ui.interact(
                            tile.with_max_x(tile.right() - 32.),
                            ui.id().with(("room", id)),
                            Sense::click(),
                        );
                        if ui.is_rect_visible(tile) {
                            let p = ui.painter();
                            p.rect_filled(
                                tile,
                                9,
                                if active {
                                    SELECTED
                                } else if hit.hovered() {
                                    ACTION
                                } else {
                                    FIELD
                                },
                            );
                            p.circle_filled(
                                tile.left_center() + vec2(12., 0.),
                                3.5,
                                if active { MINT } else { IRIS },
                            );
                            let extra =
                                rooms::unread_badge(ui, tile.right() - 36., tile.center().y, n);
                            fit_text(
                                p,
                                tile.with_min_x(tile.left() + 21.)
                                    .with_max_x(tile.right() - 37. - extra),
                                name,
                                14.,
                                if active { MINT } else { TEXT },
                            );
                        }
                        let gear = tile.with_min_x(tile.right() - 32.).shrink(2.);
                        if personal::gear(ui, gear, id, name) {
                            settings = Some(id);
                        }
                        if hit
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(name)
                            .clicked()
                            && !active
                        {
                            target = Some(id);
                        }
                    }
                });
            });
        if let Some(id) = settings {
            self.hub.settings(id);
        } else if let Some(id) = target {
            self.hub.select(id);
        }
        r.with_max_y(y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wait(ctx: &Context, app: &mut BitWave, f: impl Fn(&BitWave) -> bool) {
        let start = Instant::now();
        while !f(app) {
            assert!(
                start.elapsed() < Duration::from_secs(14),
                "timeout {} {:?}",
                app.error,
                app.me
            );
            std::thread::sleep(Duration::from_millis(12));
            app.poll(ctx);
        }
    }
    fn create(ctx: &Context, a: &mut BitWave, title: &str) {
        a.name = title.into();
        a.find.title = title.into();
        a.session = Some(Session::start(title.into(), None));
        wait(ctx, a, |a| a.in_room() && !a.ticket.is_empty());
    }
    fn bar(ctx: &Context, a: &mut BitWave, events: Vec<EventInput>) -> FullOutput {
        ctx.run(
            RawInput {
                screen_rect: Some(rect(0., 0., 860., 590.)),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let area = a.room_bar(ui, ui.max_rect());
                    if a.in_room() {
                        let layout =
                            room_layout::RoomLayout::new(area, a.hub.members_hidden, false);
                        if a.room_sidebar(ui, &layout) {
                            a.add_room();
                        }
                    }
                });
            },
        )
    }
    use eframe::egui::Event as EventInput;
    fn click(ctx: &Context, a: &mut BitWave, x: f32, y: f32) {
        let pos = pos2(x, y);
        for pressed in [true, false] {
            bar(
                ctx,
                a,
                vec![
                    EventInput::PointerMoved(pos),
                    EventInput::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        a.poll(ctx);
    }
    #[test]
    fn gear_targets_parked_room_and_keeps_owner_audio_and_alerts_separate() {
        let ctx = Context::default();
        let mut a = BitWave::default();
        a.find.ephemeral = true;
        create(&ctx, &mut a, "Alfa");
        let first = a.tab_id;
        a.local.audio.volume = Some(29);
        a.local.notices.muted_until = u64::MAX;
        a.requesting = true;
        a.add_room();
        create(&ctx, &mut a, "Beta");
        assert_eq!(a.local, Personal::default());
        assert!(!a.alerts.room.muted());
        a.sync_room_audio();
        assert_eq!(a.voice_settings.output_gain(), 0.29);
        bar(&ctx, &mut a, vec![]);
        click(&ctx, &mut a, 32., 36.);
        bar(&ctx, &mut a, vec![]);
        bar(&ctx, &mut a, vec![]);
        click(&ctx, &mut a, 240., 218.);
        assert_eq!(a.tab_id, first);
        assert_eq!(a.preferences.tab, Some(Tab::Room));
        assert_eq!(a.preferences.editor.draft.audio.volume, Some(29));
        assert!(a.alerts.room.muted());
        a.close_tabs();
        assert!(a.requesting);
    }
    #[test]
    fn roster_follows_selected_chat_while_share_stays_with_owner() {
        let ctx = Context::default();
        let mut a = BitWave::default();
        a.me = Some(1);
        a.room.join(1, "Alice".into()).unwrap();
        a.room.join(2, "Bob".into()).unwrap();
        a.room.sharing = a.me;
        let original = a.tab_id;
        a.park();
        a.me = Some(1);
        a.room.join(1, "Eva".into()).unwrap();
        a.room.join(2, "Lukáš".into()).unwrap();
        let roster = |a: &mut BitWave| {
            let out = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    a.members_panel(ui, rect(20., 20., 240., 538.), 1);
                });
            });
            out.shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let names = roster(&mut a);
        assert!(names.iter().any(|name| name == "Lukáš"));
        assert!(!names.iter().any(|name| name == "Bob"));
        assert_eq!(a.hub.owner(), Some(0));
        assert!(a.room.sharing.is_none());
        a.activate(original);
        let names = roster(&mut a);
        assert!(names.iter().any(|name| name == "Bob"));
        assert!(!names.iter().any(|name| name == "Lukáš"));
        assert_eq!(a.room.sharing, a.me);
    }

    fn parked_pip() -> (BitWave, u64) {
        let mut a = BitWave::default();
        let original = a.tab_id;
        a.me = Some(1);
        a.room.sharing = Some(2);
        a.texture = Some(crate::av1::Texture::stub());
        a.hub.pip = Some(pip::Pinned {
            tab: original,
            presenter: 2,
            parked: None,
        });
        a.blur();
        a.park();
        (a, original)
    }

    #[test]
    fn pip_return_keeps_both_frames_until_activation() {
        use crate::video::Color;
        let (mut a, original) = parked_pip();
        let mut other = crate::av1::Texture::stub();
        other.color = Color::Hdr10;
        a.texture = Some(other);
        a.return_from_pip();
        assert_ne!(a.tab_id, original);
        assert!(a.hub.pip.as_ref().unwrap().parked.is_some());
        assert_eq!(a.texture.as_ref().unwrap().color, Color::Hdr10);

        a.poll_rooms(&Context::default());
        assert_eq!(a.tab_id, original);
        assert!(a.hub.pip.is_none());
        assert_eq!(a.texture.as_ref().unwrap().color, Color::Sdr8);
    }

    #[test]
    fn pip_tracks_its_original_tab_across_room_switches() {
        let (mut a, original) = parked_pip();
        a.room.sharing = Some(2); // peer numbers can coincide in different rooms
        assert!(!a.pip_here() && a.texture.is_none());
        assert!(a.hub.pip.as_ref().unwrap().parked.is_some());
        a.state(Room::default());
        assert!(a.hub.pip.is_some());
        a.activate(original);
        assert!(a.pip_here() && a.texture.is_some());
        assert!(a.hub.pip.as_ref().unwrap().parked.is_none());

        a.blur();
        a.park();
        a.hub.background = true;
        a.exchange(0);
        a.state(Room::default());
        a.exchange(0);
        a.hub.background = false;
        assert!(a.hub.pip.is_none());
    }

    #[test]
    fn locking_all_tabs_stops_media_even_with_full_queue_and_stale_grants() {
        let ctx = Context::default();
        let mut a = BitWave::default();
        create(&ctx, &mut a, "První");
        let me = a.me.unwrap();
        let tx = a.session.as_ref().unwrap().tx.clone();
        let call = || Action::Call {
            listening: true,
            mic: true,
        };
        // Exercise real room transitions with synthetic commands only. No
        // microphone or capture is opened because there is no picker request.
        assert!(a.send(call()));
        assert!(a.send(Action::ShareWithSound));
        wait(&ctx, &mut a, |a| {
            a.room.members[&me].mic && a.room.sharing == Some(me) && a.room.sound
        });
        let stale = a.room.clone();
        a.add_room();
        create(&ctx, &mut a, "Druhá");
        a.hub.rooms[0].requesting = true;
        a.keys.config.ptt = true;
        a.confirm = true;
        a.view.fullscreen = true;
        let reserved = tx.try_reserve_many(tx.max_capacity()).unwrap();
        a.lock_media();
        assert!(a.media_locked() && a.voice_settings.silent());
        assert!(!a.confirm && !a.view.fullscreen && !a.remote_media());
        assert!(a.keys.blocked && a.hub.rooms[0].blocked);
        assert!(a.hub.rooms[0].share_sound_muted && !a.hub.rooms[0].requesting);
        assert!(!a.session.as_ref().unwrap().action(call()));
        assert!(
            !a.hub.rooms[0]
                .session
                .as_ref()
                .unwrap()
                .action(Action::ShareWithSound)
        );
        // A state already enqueued before lock cannot open a capture source.
        a.exchange(0);
        a.state(stale);
        assert!(a.sharing.is_none());
        a.exchange(0);
        wait(&ctx, &mut a, |a| {
            let room = &a.hub.rooms[0].room;
            !room.members[&me].listening && !room.members[&me].mic && room.sharing.is_none()
        });
        drop(reserved);
        tx.try_send(Input::Do(call())).unwrap();
        tx.try_send(Input::Do(Action::ShareWithSound)).unwrap();
        tx.try_send(Input::RouteChanged).unwrap();
        tx.try_send(Input::Do(Action::Chat("Zamčeno".into())))
            .unwrap();
        wait(&ctx, &mut a, |a| {
            a.hub.rooms[0].chat.iter().any(|m| m.body == "Zamčeno")
        });
        a.unlock_media();
        assert!(!a.media_locked() && !a.voice_settings.silent());
        let room = &a.hub.rooms[0].room;
        assert!(room.sharing.is_none() && !room.members[&me].mic && !room.members[&me].listening);
        assert!(tx.same_channel(&a.hub.rooms[0].session.as_ref().unwrap().tx));
        assert!(a.call.is_none() && a.playback.is_none() && a.sharing.is_none());
        assert!(a.hub.rooms[0].session.as_ref().unwrap().action(call()));
        wait(&ctx, &mut a, |a| a.hub.rooms[0].room.members[&me].mic);
    }

    #[test]
    fn lock_during_outage_prevents_remote_media_resume_on_rejoin() {
        let ctx = Context::default();
        let mut a = BitWave::default();
        create(&ctx, &mut a, "Alice");
        let alice = a.me.unwrap();
        // Keep the receiver headless, including while application audio is
        // advertised. This test never creates any capture or playback device.
        let b = Session::start("Bob".into(), Some(a.ticket.clone()));
        crate::network_tests::full(&b, 2);
        wait(&ctx, &mut a, |v| {
            v.room.members.len() == 2 && v.room.members.values().all(|member| member.links == 1)
        });
        let bob = *a.room.members.keys().find(|&&id| id != alice).unwrap();
        let tx = a.session.as_ref().unwrap().tx.clone();
        let observe = |expect: &dyn Fn(&Room) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(14);
            loop {
                let event =
                    b.rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                        .unwrap();
                if let Output::Report(Event::State(r)) = event
                    && expect(&r)
                {
                    return;
                }
            }
        };
        assert!(a.send(Action::Call {
            listening: true,
            mic: true
        }));
        assert!(a.send(Action::ShareWithSound));
        observe(&|r| r.sharing == Some(alice) && r.sound && r.members[&alice].mic);
        tx.try_send(Input::BlockDirect(bob, true)).unwrap();
        b.tx.try_send(Input::BlockDirect(alice, true)).unwrap();
        wait(&ctx, &mut a, |v| v.room.reconnecting);
        observe(&|r| r.reconnecting && r.members.len() == 1);
        a.lock_media();
        // Unlock immediately to cover coalesced notifications.
        a.unlock_media();
        tx.try_send(Input::BlockDirect(bob, false)).unwrap();
        b.tx.try_send(Input::BlockDirect(alice, false)).unwrap();
        wait(&ctx, &mut a, |v| {
            v.room.members.len() == 2 && !v.room.reconnecting
        });
        observe(&|r| {
            r.members.len() == 2
                && !r.reconnecting
                && r.sharing.is_none()
                && !r.sound
                && !r.members[&alice].listening
                && !r.members[&alice].mic
        });
        assert!(a.send(Action::Chat("Po odemčení".into())));
        wait(&ctx, &mut a, |v| {
            v.chat.iter().any(|m| m.body == "Po odemčení")
        });
        assert!(!a.room.members[&alice].mic && !a.room.members[&alice].listening);
        assert!(a.room.sharing.is_none() && a.sharing.is_none() && a.call.is_none());
    }

    #[test]
    fn locked_profile_restores_only_saved_tabs_and_their_own_drafts() {
        use crate::net::history::History;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rooms.dpapi");
        let ctx = Context::default();
        let mut a = BitWave::default();
        a.open_home(History::open(path.clone()), Default::default());
        create(&ctx, &mut a, "Alfa");
        let tx = a.session.as_ref().unwrap().tx.clone();
        a.draft = "Alfa koncept".into();
        a.add_room();
        create(&ctx, &mut a, "Beta");
        a.draft = "Beta koncept".into();
        let ticket = a.ticket.clone();
        a.add_room();
        a.find.ephemeral = true;
        create(&ctx, &mut a, "Dočasná");
        a.draft = "Bez uložení".into();
        a.activate(a.hub.by_code(&ticket).unwrap());
        a.voice_settings.set_silent(true);
        a.lock_media();
        a.drop_locked_rooms();
        assert!(tx.is_closed());
        assert!(a.media_locked() && !a.any_session() && a.find.history.is_none());
        assert!(a.ticket.is_empty() && a.draft.is_empty() && a.chat.is_empty());
        assert_eq!(a.hub.protected_drafts.len(), 2);
        let history = History::open(path);
        let plan = history.startup();
        assert_eq!(plan.rooms.len(), 2);
        a.open_home(history, plan);
        a.unlock_media();
        assert!(a.voice_settings.silent() && a.hub.protected_drafts.is_empty());
        assert_eq!(a.ticket, ticket);
        assert_eq!(a.draft, "Beta koncept");
        assert_eq!(a.hub.rooms[0].draft, "Alfa koncept");
        assert!(a.hub.owner().is_none());
    }

    #[test]
    fn restart_rejoins_open_rooms_in_order_and_keeps_only_the_selected_chat_visible() {
        use crate::net::history::History;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rooms.dpapi");
        let ctx = Context::default();
        let boot = || {
            let history = History::open(path.clone());
            assert!(history.error.is_none() && history.resume.error.is_none());
            let plan = history.startup();
            let mut a = BitWave::default();
            a.open_home(history, plan);
            a
        };
        let mut a = boot();
        create(&ctx, &mut a, "Alfa");
        let first = a.ticket.clone();
        a.add_room();
        create(&ctx, &mut a, "Beta");
        let second = a.ticket.clone();
        a.add_room();
        create(&ctx, &mut a, "Gama");
        let third = a.ticket.clone();
        a.add_room();
        a.find.ephemeral = true;
        create(&ctx, &mut a, "Dočasná");
        a.activate(a.hub.by_code(&second).unwrap());
        a.draft = "Rozepsaná zpráva".into();
        assert_eq!(a.find.saved().entries.len(), 3);
        drop(a);

        let mut a = boot();
        assert_eq!(a.ticket, second);
        assert_eq!(a.hub.by_code(&first), Some(0));
        assert_eq!(a.hub.by_code(&third), Some(2));
        wait(&ctx, &mut a, |a| {
            a.in_room()
                && a.hub.rooms.len() == 2
                && a.hub
                    .rooms
                    .iter()
                    .all(|r| r.me.is_some_and(|id| r.room.members.contains_key(&id)))
        });
        assert_eq!(a.name, "Beta");
        assert!(a.draft.is_empty() && a.call.is_none() && a.sharing.is_none());
        assert!(a.hub.owner().is_none());
        assert_eq!(a.hub.rooms[0].name, "Alfa");
        assert_eq!(a.hub.rooms[1].name, "Gama");
        let mut friend = BitWave {
            session: Some(Session::start("Host".into(), Some(first.clone()))),
            join: true,
            name: "Host".into(),
            ..Default::default()
        };
        wait(&ctx, &mut friend, |v| v.room.members.len() == 2);
        assert!(friend.send(Action::Chat("Po restartu".into())));
        wait(&ctx, &mut a, |v| {
            v.hub.rooms[0].chat.iter().any(|m| m.body == "Po restartu")
        });
        assert_eq!(a.ticket, second);
        assert!(a.chat.iter().all(|m| m.body != "Po restartu"));
        drop(friend);
        a.leave_room();
        a.activate(a.hub.by_code(&first).unwrap());
        drop(a);

        let mut a = boot();
        assert_eq!(a.ticket, first);
        assert_eq!(a.hub.rooms.len(), 1);
        assert_eq!(a.hub.rooms[0].ticket, third);
        assert_eq!(a.find.saved().entries.len(), 3);
        // Cancelling a pending restore also removes that tab from the next boot.
        a.leave_room();
        a.activate(a.hub.by_code(&third).unwrap());
        a.leave_room();
        drop(a);
        let a = boot();
        assert!(!a.any_session());
    }

    #[test]
    fn both_live_tabs_reconnect_after_outage_without_losing_drafts_or_switching_rooms() {
        let ctx = Context::default();
        let mut a = BitWave::default();
        let join = |code: &str| {
            let mut guest = BitWave {
                session: Some(Session::start("Host".into(), Some(code.to_owned()))),
                join: true,
                name: "Host".into(),
                ..Default::default()
            };
            wait(&ctx, &mut guest, |g| {
                g.room.members.len() == 2 && g.room.members.values().all(|m| m.links == 1)
            });
            guest
        };
        a.name = "Alfa".into();
        a.session = Some(Session::configured(
            a.name.clone(),
            None,
            None,
            false,
            true,
            false,
        ));
        wait(&ctx, &mut a, |v| v.in_room());
        let mut first = join(&a.ticket);
        wait(&ctx, &mut a, |v| {
            v.room.members.len() == 2 && v.room.members.values().all(|m| m.links == 1)
        });
        let one = a.me.unwrap();
        let tx1 = a.session.as_ref().unwrap().tx.clone();
        a.draft = "První koncept".into();
        a.add_room();
        a.find.ephemeral = true;
        create(&ctx, &mut a, "Beta");
        let mut second = join(&a.ticket);
        wait(&ctx, &mut a, |v| {
            v.room.members.len() == 2 && v.room.members.values().all(|m| m.links == 1)
        });
        let two = a.me.unwrap();
        let tx2 = a.session.as_ref().unwrap().tx.clone();
        a.draft = "Druhý koncept".into();
        let block = |blocked| {
            tx1.try_send(Input::BlockDirect(first.me.unwrap(), blocked))
                .unwrap();
            first
                .session
                .as_ref()
                .unwrap()
                .tx
                .try_send(Input::BlockDirect(one, blocked))
                .unwrap();
            tx2.try_send(Input::BlockDirect(second.me.unwrap(), blocked))
                .unwrap();
            second
                .session
                .as_ref()
                .unwrap()
                .tx
                .try_send(Input::BlockDirect(two, blocked))
                .unwrap();
        };
        block(true);
        wait(&ctx, &mut a, |v| {
            v.room.reconnecting && v.hub.rooms[0].room.reconnecting
        });
        tx1.try_send(Input::Do(Action::Chat("Zpráva při výpadku".into())))
            .unwrap();
        wait(&ctx, &mut a, |v| {
            v.hub.rooms[0]
                .chat
                .iter()
                .any(|m| m.body == "Zpráva při výpadku")
        });
        // Keep both routes unavailable across at least one retry.
        std::thread::sleep(Duration::from_millis(1700));
        block(false);
        wait(&ctx, &mut a, |v| {
            [&v.room, &v.hub.rooms[0].room].iter().all(|room| {
                !room.reconnecting
                    && room.members.len() == 2
                    && room.members.values().all(|m| m.links == 1)
            })
        });
        assert_eq!(a.me, Some(two));
        assert_eq!(a.hub.rooms[0].me, Some(one));
        assert_eq!(a.draft, "Druhý koncept");
        assert_eq!(a.hub.rooms[0].draft, "První koncept");
        assert!(tx1.same_channel(&a.hub.rooms[0].session.as_ref().unwrap().tx));
        assert!(tx2.same_channel(&a.session.as_ref().unwrap().tx));
        wait(&ctx, &mut first, |g| {
            g.chat.iter().any(|m| m.body == "Zpráva při výpadku")
        });
        assert!(a.send(Action::Chat("Po obnově".into())));
        wait(&ctx, &mut second, |g| {
            g.chat.iter().any(|m| m.body == "Po obnově")
        });
        assert_eq!(a.find.saved().startup().rooms.len(), 1);

        // Leaving during the next outage cancels just the selected session.
        tx2.try_send(Input::BlockDirect(second.me.unwrap(), true))
            .unwrap();
        wait(&ctx, &mut a, |v| v.room.reconnecting);
        a.leave_room();
        assert!(tx2.is_closed());
        assert_eq!(a.hub.rooms.len(), 1);
        assert!(first.send(Action::Chat("Zbývající místnost".into())));
        wait(&ctx, &mut a, |v| {
            v.hub.rooms[0]
                .chat
                .iter()
                .any(|m| m.body == "Zbývající místnost")
        });
        assert!(a.session.is_none());
    }

    #[test]
    fn two_live_rooms_receive_independent_signed_chats_and_keep_drafts() {
        let ctx = Context::default();
        let mut a = BitWave::default();
        create(&ctx, &mut a, "Alfa");
        let first = a.ticket.clone();
        let tx = a.session.as_ref().unwrap().tx.clone();
        let mut friend = BitWave {
            session: Some(Session::start("Host".into(), Some(first.clone()))),
            join: true,
            name: "Host".into(),
            ..Default::default()
        };
        wait(&ctx, &mut friend, |a| a.room.members.len() == 2);
        wait(&ctx, &mut a, |a| a.room.members.len() == 2);
        a.draft = "Jen do první".into();
        a.alerts.focused = true;
        a.media.at_end = true;
        bar(&ctx, &mut a, vec![]);
        click(&ctx, &mut a, 32., 504.);
        assert!(a.session.is_none() && a.hub.connected());
        create(&ctx, &mut a, "Beta");
        let second = a.ticket.clone();
        assert_ne!(first, second);
        let mut b = BitWave {
            session: Some(Session::start("Host2".into(), Some(second.clone()))),
            join: true,
            name: "Host2".into(),
            ..Default::default()
        };
        wait(&ctx, &mut b, |a| a.room.members.len() == 2);
        wait(&ctx, &mut a, |a| a.room.members.len() == 2);
        a.draft = "Jen do druhé".into();
        assert!(friend.send(Action::Chat("Zpráva A".into())));
        assert!(b.send(Action::Chat("Zpráva B".into())));
        wait(&ctx, &mut a, |a| {
            a.hub.rooms[0].unread == 1 && a.chat.iter().any(|l| l.body == "Zpráva B")
        });
        assert!(!a.chat.iter().any(|l| l.body == "Zpráva A"));
        assert_eq!(a.hub.rooms[0].draft, "Jen do první");
        assert_eq!(a.hub.total(a.alerts.unread), 2);
        assert!(a.hub.rooms[0].media.unread.is_some());
        assert_eq!(a.hub.by_code(&first), Some(0));
        bar(&ctx, &mut a, vec![]);
        click(&ctx, &mut a, 32., 103.);
        assert_eq!(a.ticket, first);
        assert_eq!(a.draft, "Jen do první");
        assert!(a.chat.iter().any(|l| l.body == "Zpráva A"));
        assert!(!a.chat.iter().any(|l| l.body == "Zpráva B"));
        assert!(tx.same_channel(&a.session.as_ref().unwrap().tx));
        assert!(a.send(Action::Chat("Odpověď A".into())));
        wait(&ctx, &mut friend, |a| {
            a.chat.iter().any(|l| l.body == "Odpověď A")
        });
        a.reset(String::new());
        assert!(a.session.is_none() && a.hub.connected());
        assert!(b.send(Action::Chat("Stále online".into())));
        wait(&ctx, &mut a, |a| {
            a.hub.rooms[0].chat.iter().any(|l| l.body == "Stále online")
        });
        a.join = true;
        a.invite = second.clone();
        a.submit_room();
        a.poll(&ctx);
        assert_eq!(a.ticket, second);
        assert_eq!(a.draft, "Jen do druhé");
        assert!(!a.hub.connected());
        assert_eq!(a.room.members.len(), 2);
    }

    #[test]
    fn shared_audio_mute_survives_tab_switch_and_presenter_reconnect() {
        let ctx = Context::default();
        let mut a = BitWave::default();
        create(&ctx, &mut a, "Divák");
        let first = a.tab_id;
        let alone = a.room.clone();
        let mut live = alone.clone();
        let presenter = a.me.unwrap().wrapping_add(1);
        live.join(presenter, "Zdroj".into()).unwrap();
        live.apply(presenter, Action::ShareWithSound).unwrap();
        // Simulate the state just before clicking mute, without opening a device.
        a.room = live.clone();
        a.set_share_sound_muted(true);
        a.add_room();
        assert!(!a.share_sound_muted);
        a.activate(first);
        assert!(a.share_sound_muted && a.playback.is_none());

        a.state(alone.clone());
        a.state(live);
        assert!(a.share_sound_muted && a.playback.is_none());
        assert!(a.error.is_empty(), "{}", a.error);
        a.state(alone);
        a.set_share_sound_muted(false);
        assert!(!a.share_sound_muted);
        a.set_share_sound_muted(true);
        a.leave_room();
        assert!(!a.share_sound_muted);
    }

    #[test]
    fn background_screen_reaches_only_original_room_and_stops_from_bar() {
        let ctx = Context::default();
        let mut a = BitWave::default();
        create(&ctx, &mut a, "Zdroj");
        let sender = a.me.unwrap();
        let viewer = Session::start("Divák".into(), Some(a.ticket.clone()));
        crate::network_tests::full(&viewer, 2);
        wait(&ctx, &mut a, |a| {
            a.room.members.len() == 2 && a.room.members.values().all(|m| m.links == 1)
        });
        let receiver = *a.room.members.keys().find(|&&id| id != sender).unwrap();
        let metrics = a.session.as_ref().unwrap().metrics.clone();
        // Keep desktop capture off. Inject an encoded synthetic frame through
        // the same session sender used by the capture worker.
        let tx = a.session.as_ref().unwrap().tx.clone();
        assert!(a.send(Action::Share(true)));
        wait(&ctx, &mut a, |a| a.room.sharing == Some(sender));
        a.add_room();
        create(&ctx, &mut a, "Jiná místnost");
        let other = Session::start("Jiný člen".into(), Some(a.ticket.clone()));
        crate::network_tests::full(&other, 2);
        wait(&ctx, &mut a, |a| {
            a.room.members.len() == 2 && a.room.members.values().all(|m| m.links == 1)
        });
        assert!(a.remote_media());
        let mut encoder = crate::video::Compressor::new(crate::video::Quality::default()).unwrap();
        let image = crate::video::sample(1920, 1080);
        for _ in 0..6 {
            let frame = encoder.encode(&image, true).unwrap();
            if !frame.is_empty() {
                tx.try_send(Input::Screen(frame.into())).unwrap();
            }
            a.poll(&ctx);
            std::thread::sleep(Duration::from_millis(55));
        }
        wait(&ctx, &mut a, |_| viewer.latest.borrow().is_some());
        assert_eq!(viewer.latest.borrow().as_ref().unwrap().0, sender);
        assert!(other.latest.borrow().is_none());
        assert!(a.room.sharing.is_none());

        // Losing the last viewer must not migrate the source into the active tab.
        let _ = metrics.video.take_key();
        let block = |blocked| {
            tx.try_send(Input::BlockDirect(receiver, blocked)).unwrap();
            viewer
                .tx
                .try_send(Input::BlockDirect(sender, blocked))
                .unwrap();
        };
        block(true);
        wait(&ctx, &mut a, |a| {
            a.hub.rooms[0].room.reconnecting && viewer.latest.borrow().is_none()
        });
        assert!(metrics.video.suspended());
        assert!(a.remote_media());
        assert_eq!(a.hub.rooms[0].room.sharing, Some(sender));
        block(false);
        wait(&ctx, &mut a, |a| {
            let room = &a.hub.rooms[0].room;
            room.members.len() == 2
                && room.members.values().all(|m| m.links == 1)
                && !metrics.video.suspended()
        });
        assert!(metrics.video.take_key());
        for _ in 0..6 {
            let frame = encoder.encode(&image, true).unwrap();
            if !frame.is_empty() {
                tx.try_send(Input::Screen(frame.into())).unwrap();
            }
            std::thread::sleep(Duration::from_millis(55));
        }
        wait(&ctx, &mut a, |_| viewer.latest.borrow().is_some());
        assert_eq!(viewer.latest.borrow().as_ref().unwrap().0, sender);
        assert!(other.latest.borrow().is_none() && a.room.sharing.is_none());
        bar(&ctx, &mut a, vec![]);
        click(&ctx, &mut a, 612., 565.);
        wait(&ctx, &mut a, |a| {
            !a.remote_media() && viewer.latest.borrow().is_none()
        });
        assert_eq!(a.find.title, "Jiná místnost");
        assert!(other.latest.borrow().is_none());
    }

    #[test]
    fn pending_share_and_shortcuts_stay_with_owner() {
        let ctx = Context::default();
        let mut a = BitWave::default();
        create(&ctx, &mut a, "Zdroj");
        a.requesting = true;
        a.add_room();
        create(&ctx, &mut a, "Chat");
        let current = a.ticket.clone();
        assert!(a.remote_media());
        for hidden in [false, true] {
            a.hub.members_hidden = hidden;
            let out = bar(&ctx, &mut a, vec![]);
            for label in ["Soukromá", "Hovor · 0", "Zdroj"] {
                assert!(
                    out.shapes.iter().any(|entry| matches!(&entry.shape,
                    Shape::Text(t) if t.pos.y >= 538. && t.galley.text() == label)),
                    "{label}"
                );
            }
        }
        a.with_owner(|owner| {
            assert_eq!(owner.find.title, "Zdroj");
            owner.stop_share();
        });
        assert!(!a.remote_media());
        assert_eq!(a.ticket, current);
        a.hub.rooms[0].requesting = true;
        assert!(a.sharing_display());
        a.reset(String::new());
        assert!(a.remote_media());
        bar(&ctx, &mut a, vec![]);
        click(&ctx, &mut a, 800., 565.);
        assert!(!a.remote_media());
        assert!(!a.sharing_display());
    }

    #[test]
    #[ignore = "Uses a silent Windows output device, no microphone"]
    fn background_call_controls_preserve_original_connection() {
        let ctx = Context::default();
        let mut a = BitWave::default();
        create(&ctx, &mut a, "Hovor");
        let first = a.ticket.clone();
        a.voice_settings.set_silent(true);
        a.call = Some(
            Call::listen(
                a.session.as_ref().unwrap().mixer.clone(),
                a.voice_settings.clone(),
                &a.ports.speaker,
            )
            .unwrap(),
        );
        a.sync_call();
        let caller = a.me.unwrap();
        let friend = Session::start("Host".into(), Some(first.clone()));
        crate::network_tests::full(&friend, 2);
        wait(&ctx, &mut a, |a| {
            a.room.members.len() == 2 && a.room.members.values().all(|m| m.links == 1)
        });
        let peer = *a.room.members.keys().find(|&&id| id != caller).unwrap();
        let tx = a.session.as_ref().unwrap().tx.clone();
        a.add_room();
        create(&ctx, &mut a, "Druhý");
        tx.try_send(Input::BlockDirect(peer, true)).unwrap();
        friend
            .tx
            .try_send(Input::BlockDirect(caller, true))
            .unwrap();
        wait(&ctx, &mut a, |a| a.hub.rooms[0].room.reconnecting);
        tx.try_send(Input::BlockDirect(peer, false)).unwrap();
        friend
            .tx
            .try_send(Input::BlockDirect(caller, false))
            .unwrap();
        wait(&ctx, &mut a, |a| {
            let room = &a.hub.rooms[0].room;
            room.members.len() == 2
                && room.members.values().all(|m| m.links == 1)
                && room.members[&caller].listening
                && !room.members[&caller].mic
        });
        assert!(a.voice_settings.silent());
        a.poll(&ctx);
        assert!(a.call.is_none() && a.remote_media());
        assert!(a.hub.rooms[0].call.is_some());
        a.with_owner(|owner| {
            assert_eq!(owner.ticket, first);
            assert!(!owner.call.as_ref().unwrap().mic());
        });
        a.reset(String::new());
        assert!(a.remote_media());
        bar(&ctx, &mut a, vec![]);
        click(&ctx, &mut a, 828., 565.);
        assert!(a.hub.rooms[0].call.is_none());
        assert!(!a.remote_media());
    }
}
