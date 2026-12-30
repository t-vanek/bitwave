use crate::{
    audio::Call,
    design::*,
    net::{Input, Output, Session},
    room::{Action, CHAT_LIMIT, Event, Id as Peer, Room, valid_name},
    screen::{self, Share},
};
use eframe::egui::*;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

mod access;
mod alerts;
mod ambience;
mod appearance;
mod attachment_tile;
mod blocks;
mod caption;
mod call_tools;
mod chat_render;
mod composer;
mod context_menu;
mod delivery;
#[cfg(test)]
mod fluent_review;
mod formatting;
mod import;
mod paste;
mod quick_find;
mod reading;
mod rich;
mod selection;
pub(crate) use alerts::launch;
mod bubbles;
mod endpoint;
mod endpoint_native;
mod endpoint_settings;
mod lock_media;
mod logging;
use logging::Category;
pub(crate) use endpoint::Endpoint;
mod find;
mod gallery;
mod history;
mod home;
mod identity;
#[cfg(test)]
mod interaction;
mod media;
pub(crate) fn benchmark_image() -> Option<std::path::PathBuf> {
    media::choose()
}
mod mentions;
mod message_actions;
mod monitor;
mod motion;
mod nodes;
mod panels;
mod personal;
mod pip;
mod portraits;
mod room_settings;
mod studio;
use crate::net::history::ambience::Personal;
pub(crate) mod display_survey;
mod download_center;
mod fluent;
mod navigation;
mod performance;
mod preferences;
mod recovery;
pub(crate) mod resolution;
mod room_icon;
mod room_layout;
mod rooms;
mod search;
mod security;
mod settings_nav;
mod settings_ui;
mod shared_files;
mod shortcuts;
mod social;
mod spell;
mod tabs;
use preferences::Tab;
mod update_center;
mod viewer;
mod voice;

struct Line {
    entered: Option<Instant>,
    stamp: u64,
    meta: Option<media::Meta>,
    day: Option<chrono::NaiveDate>,
    time: String,
    author: Option<(Peer, String)>,
    body: String,
}
#[derive(Default)]
pub struct BitWave {
    last_log_sample: Option<Instant>,
    endpoint: Endpoint,
    hub: tabs::Hub,
    tab_id: u64,
    local: Personal,
    access: access::Access,
    alerts: alerts::Alerts,
    social: social::Social,
    downloads_open: bool,
    quick: quick_find::Palette,
    spellbook: spell::Book,
    members_drawer: bool,
    typing: social::Typing,
    effects: motion::Effects,
    name: String,
    invite: String,
    join: bool,
    find: find::Finder,
    nodes: nodes::Nodes,
    session: Option<Session>,
    room: Room,
    me: Option<Peer>,
    ticket: String,
    ticket_tag: Option<crate::net::nearby::Tag>,
    read_room: Option<(crate::net::nearby::Tag, crate::net::archive::Cursor)>,
    copied: Option<(Instant, bool)>,
    chat: VecDeque<Line>,
    draft: String,
    media: media::Panel,
    ledger: crate::net::identity::Status,
    identity: identity::Panel,
    error: String,
    call: Option<Call>,
    voice_settings: std::sync::Arc<crate::audio::Controls>,
    preferences: preferences::Panel,
    performance: performance::Panel,
    keys: shortcuts::Keys,
    ports: crate::audio::Routing,
    voice: voice::Panel,
    sharing: Option<Share>,
    // Kept only in this tab, never persisted or resumed by reconnect.
    paused_share: Option<(screen::Target, bool)>,
    pause_request: Option<std::sync::Weak<screen::VideoControls>>,
    gallery: Option<gallery::Gallery>,
    source: screen::Source,
    quality: crate::video::Quality,
    draft_quality: crate::video::Quality,
    ready: bool,
    was_minimized: bool,
    sound: bool,
    // Per visit. Parking a tab or losing the presenter only drops the device.
    share_sound_muted: bool,
    playback: Option<crate::app_sound::Playback>,
    center: update_center::Center,
    update_status: String,
    publisher_status: String,
    publisher_revision: u64,
    texture: Option<crate::av1::Texture>,
    confirm: bool,
    expanded: bool,
    view: monitor::View,
    requesting: bool,
}
impl BitWave {
    pub fn video_problem(&mut self, msg: String) {
        self.error = msg;
    }
    fn reset(&mut self, reason: String) {
        self.sync_room_draft(true);
        if self.pip_here() {
            self.close_pip();
        }
        if self.hub.background {
            self.session = None;
            self.error = reason;
            return;
        }
        if let Some(history) = self.find.history.as_mut() {
            history.reads.flush();
        }
        self.hub.sidebar.clear();
        self.close_tabs();
        let keep = self.remote_media() || self.social.audio.is_some();
        if !keep {
            self.release_keys();
            self.voice_settings.set_silent(false);
            self.voice_settings.reset_ambience();
        }
        let tab_id = self.hub.next_id();
        self.alerts.tab = tab_id;
        let retry = self.me.is_none() && !reason.is_empty() && self.join && !self.invite.is_empty();
        *self = Self {
            tab_id,
            endpoint: std::mem::take(&mut self.endpoint),
            hub: std::mem::take(&mut self.hub),
            keys: if keep {
                std::mem::take(&mut self.keys)
            } else {
                shortcuts::Keys::with_config(self.keys.config)
            },
            preferences: std::mem::take(&mut self.preferences),
            alerts: self.alerts.reset(),
            social: std::mem::take(&mut self.social),
            name: std::mem::take(&mut self.name),
            join: self.join,
            find: self.find.after_leave(),
            quick: self.quick.after_leave(),
            nodes: nodes::Nodes {
                status: String::new(),
                ..std::mem::take(&mut self.nodes)
            },
            quality: self.quality,
            voice_settings: self.voice_settings.clone(),
            ports: self.ports.clone(),
            invite: std::mem::take(&mut self.invite),
            error: reason,
            ..Self::default()
        };
        if retry {
            self.find.home.retry_invite();
        }
    }
    fn send(&mut self, action: Action) -> bool {
        if self.session.as_ref().is_some_and(|s| s.action(action)) {
            return true;
        }
        self.error = "Zprávu se nepodařilo odeslat. Zkus to znovu.".into();
        false
    }
    fn add(&mut self, author: Option<(Peer, String)>, body: String) {
        if self.chat.len() >= 500 {
            self.chat.pop_front();
        }
        let stamp = crate::net::archive::now();
        let (day, time) = bubbles::local_time(stamp);
        self.chat.push_back(Line {
            entered: (author.is_some() && self.effects.moving).then(Instant::now),
            stamp,
            meta: None,
            author,
            body,
            day,
            time,
        });
    }
    fn state(&mut self, next: Room) {
        if self.room.reconnecting != next.reconnecting {
            Category::Network.record(if next.reconnecting {
                "Obnovování spojení s místností"
            } else {
                "Ukončeno obnovování spojení"
            });
        }
        if let Some(me) = self.me.and_then(|id| next.members.get(&id))
            && me.name != self.name.trim()
        {
            self.name = me.name.clone();
            if !self.find.ephemeral
                && let Err(e) = self.find.saved().set_nickname(&self.ticket, &self.name)
            {
                self.error = format!("Přezdívka se změnila, ale nepodařilo se ji uložit. {e}");
            }
        }
        let initial = self.join && !self.alerts.initial_peers;
        if !self.hub.background {
            self.effects.presence(&self.room, &next, self.me, initial);
        }
        if next.members.len() > 1 {
            if next
                .members
                .keys()
                .any(|id| !self.room.members.contains_key(id))
            {
                self.media.downloads.retry_waiting();
            }
            self.alerts.initial_peers = true;
        }
        if !self.room.members.is_empty() {
            for (&id, m) in &next.members {
                let receiving =
                    next.sharing == self.me && self.me.is_some() && self.me != Some(id) && m.av1;
                if receiving
                    && let Some(key) = m.profile
                    && self.room.members.get(&id).and_then(|member| member.profile) != Some(key)
                {
                    // Authenticated membership allows receiving the stream. It
                    // does not imply that a human has actually viewed a frame.
                    let fp = crate::net::identity::combined(&key).unwrap_or(key);
                    self.alerts.notify(
                        alerts::Kind::Viewer,
                        &m.name,
                        &crate::net::identity::short(&fp),
                    );
                }
                if !self.room.members.contains_key(&id) && self.me != Some(id) {
                    if !initial && !receiving {
                        self.alerts.entry_chime = self.join_chime(m.profile);
                        self.alerts.notify(alerts::Kind::Joined, &m.name, "");
                        self.alerts.entry_chime = None;
                    }
                    self.add(None, format!("{} je v místnosti.", m.name));
                }
            }
            let gone: Vec<_> = self
                .room
                .members
                .values()
                .filter(|m| !next.members.contains_key(&m.id) && self.me != Some(m.id))
                .map(|m| m.name.clone())
                .collect();
            for name in gone {
                self.alerts.notify(alerts::Kind::Left, &name, "");
                self.add(None, format!("{name} opouští místnost."));
            }
        }
        if !self.media_locked() && self.hub.owner().is_none() {
            self.room_sounds(&next, initial);
        }
        if self.pip_here() && (self.room.sharing != next.sharing || next.reconnecting) {
            self.close_pip();
        }
        if self.room.sharing != next.sharing || self.room.sound != next.sound {
            if self.room.sharing != next.sharing {
                Category::Video.record(match (self.room.sharing, next.sharing) {
                    (_, None) => "Sdílení obrazovky skončilo",
                    (None, _) => "Sdílení obrazovky začalo",
                    _ => "Změnil se zdroj sdílení obrazovky",
                });
            }
            if next.sharing.is_some() {
                self.paused_share = None;
            }
            self.playback = None;
            if next.sound
                && next.sharing != self.me
                && ((!self.hub.background && !self.remote_media()) || self.call.is_some())
            {
                self.play_sound();
            }
            if !self.hub.background {
                self.texture = None;
                self.effects.video = None;
                self.expanded = false;
                self.view = Default::default();
                self.close_picker();
            }
            if let Some(session) = &self.session {
                session.metrics.new_stream();
            }
            if !self.media_locked() && next.sharing == self.me && self.requesting {
                let tx = self.session.as_ref().unwrap().tx.clone();
                self.sharing = Some(Share::start(
                    tx,
                    self.source.clone(),
                    next.sound,
                    self.local.quality(self.quality),
                    self.session.as_ref().unwrap().metrics.clone(),
                ));
            } else {
                self.sharing = None;
            }
            self.requesting = false;
        }
        if let Some(call) = &self.call {
            call.retain(|id| next.members.get(&id).is_some_and(|m| m.mic));
        }
        let listen = self.should_listen(&next);
        self.room = next;
        if listen {
            self.listen_to_room(true);
        }
    }
    fn should_listen(&self, next: &Room) -> bool {
        self.local
            .auto_listen
            .unwrap_or(self.preferences.auto_listen)
            && !self.hub.background
            && self.hub.owner().is_none()
            && self.in_room()
            && self.me.is_some_and(|id| next.members.contains_key(&id))
            && !self.alerts.hidden
            && self.alerts.focused
            && !self.alerts.quiet
            && !self.local.notices.muted()
            && !self.room.reconnecting
            && !next.reconnecting
            && self.call.is_none()
            && self.social.call.is_none()
            && !self.media_locked()
            && !crate::net::media_blocked()
            && !self.voice.trial.active()
            && !self.requesting
            && self.sharing.is_none()
            && !self.confirm
            && self.preferences.tab.is_none()
            && !self.social.open
            && !self.downloads_open
            && !self.quick.open
            && !self.alerts.center_open
            && !self.members_drawer
            && !self.room.members.values().any(|m| m.listening)
            && next
                .members
                .values()
                .any(|m| Some(m.id) != self.me && m.listening)
    }
    fn listen_to_room(&mut self, automatic: bool) {
        let Some(session) = &self.session else { return };
        self.voice_settings.apply_room(self.local.audio);
        match Call::listen(
            session.mixer.clone(),
            self.voice_settings.clone(),
            &self.ports.speaker,
        ) {
            Ok(call) => {
                Category::Audio.record("Připojeno ke zvuku místnosti");
                self.keys.blocked = automatic;
                self.call = Some(call);
                self.sync_call();
                self.alerts.stop_ring();
                self.alerts.cue(alerts::Cue::Connect);
            }
            Err(e) => {
                Category::Audio.error("Připojení ke zvuku místnosti selhalo");
                self.error = format!("Zvuk: {e}");
            }
        }
    }
    fn poll(&mut self, ctx: &Context) {
        if let Some(session) = &self.session
            && self.last_log_sample.is_none_or(|t| t.elapsed() >= Duration::from_secs(5))
        {
            self.last_log_sample = Some(Instant::now());
            let counters = session.metrics.snapshot();
            if counters.gpu_recovering {
                Category::Performance.warn("Probíhá obnova grafického zařízení");
            }
            crate::event_log::performance(counters);
        }
        // One desktop receives alerts for every tab, including background rooms.
        self.alerts.set_display_sharing(self.sharing_display());
        self.poll_rooms(ctx);
        self.poll_room(ctx, None);
        self.poll_social(ctx);
    }
    fn poll_room(&mut self, ctx: &Context, mut first: Option<Output>) {
        self.advance_attachments(ctx);
        let policy = self.receipt_policy(self.find.public);
        for _ in 0..if self.hub.background { 64 } else { 192 } {
            let Some(s) = &self.session else {
                return;
            };
            match first.take().map_or_else(|| s.rx.try_recv(), Ok) {
                Ok(Output::Social(key, signal)) => self.room_signal(key, signal),
                Ok(Output::Settings(board)) => self.accept_board(board),
                Ok(Output::Names(names)) => self.media.names = names,
                Ok(Output::Receipt(e)) => self.media.delivery.event(e),
                Ok(Output::Ledger(status)) => {
                    self.media.history.older |= status.records
                        > self.chat.iter().filter(|l| l.meta.is_some()).count()
                        && !self.media.history.newer;
                    self.ledger = *status;
                }
                Ok(Output::Page(page)) => self.media.apply(&mut self.chat, page),
                Ok(Output::ChatError(error)) => {
                    Category::Chat.error("Operace chatu nebo přenosu souboru selhala");
                    self.media.delivery.sending = None;
                    self.board_failed(&error);
                    self.media.files.change_error(&error);
                    self.error = error;
                }
                Ok(Output::Evicted(ids)) => self.released_images(ids),
                Ok(Output::Post(post)) => {
                    self.media.delivery.arrived(&post, policy);
                    self.receive_post(post);
                }
                Ok(Output::Rotated(code)) => {
                    if self.hub.background {
                        if let Some(h) = &mut self.find.history {
                            h.reads.flush();
                            h.ambiences.flush();
                        }
                        self.find.history = Some(crate::net::history::History::load());
                        self.reset("Přístup se změnil. Otevři místnost znovu.".into());
                        return;
                    }
                    self.reset(String::new());
                    let h = crate::net::history::History::load();
                    let entry = h.entries.iter().find(|e| e.code == code).cloned();
                    self.find.history = Some(h);
                    if let Some(e) = entry {
                        self.enter_saved(e);
                    } else {
                        self.error="Změna přístupu čeká na zápis. Zkontroluj místo na disku a restartuj BitWave.".into();
                    }
                    return;
                }
                Ok(Output::Invite(t)) => {
                    if !cfg!(test) && !self.find.ephemeral && crate::net::protected(&t) {
                        if let Some(h) = &mut self.find.history {
                            h.reads.flush();
                            h.ambiences.flush();
                        }
                        self.find.history = Some(crate::net::history::History::load());
                    }
                    if self.ticket != t {
                        self.load_ambience(&t);
                    }
                    self.ticket_tag = crate::net::nearby::room_tag(&t);
                    self.media.delivery.live_only = crate::net::live_only(&t);
                    self.ticket = t;
                    self.find.dht_status = "Připojuji se k DHT…".into();
                    self.find.nat_status.clear();
                }
                Ok(Output::Volunteer(status)) => self.nodes.status = status,
                Ok(Output::Nat(status)) => self.find.nat_status = status,
                Ok(Output::Directory(status)) => self.find.dht_status = status,
                Ok(Output::PublicStatus(status)) => self.find.public_status = status,
                Ok(Output::LanError(error)) => {
                    Category::Network.error("Chyba místní sítě");
                    self.error = error;
                }
                Ok(Output::Report(event)) => match event {
                    Event::Welcome(id) => {
                        Category::Network.record("Navázáno spojení s místností");
                        self.me = Some(id);
                    }
                    Event::Message(id, name, msg) => self.incoming_chat(id, name, msg),
                    Event::State(r) => {
                        self.state(r);
                        self.refresh_contacts();
                        self.on_connected();
                    }
                    Event::Notice(reason) => {
                        self.requesting = false;
                        self.error = reason;
                    }
                },

                Ok(Output::Failed(e)) => {
                    Category::Network.error("Síťová relace selhala");
                    self.reset(e);
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Category::Network.warn("Spojení se síťovou vrstvou skončilo");
                    self.reset("Spojení bylo ukončeno.".into());
                    return;
                }
                Err(_) => break,
            }
        }
        if let Some(session) = self.session.as_ref() {
            self.media.delivery.pump(ctx, session, policy, |k| {
                self.room.members.values().any(|m| m.profile == Some(k))
            });
        }
        if let Some(session) = self.session.as_ref()
            && !self.media_locked()
            && !crate::net::media_blocked()
            && self.ledger.room != [0; 32]
            && self.ledger.own != [0; 32]
        {
            self.media.downloads.bind(
                self.ledger.room,
                self.ledger.own,
                self.ledger.persistent && !self.find.ephemeral,
            );
            self.media.downloads.tick(
                session,
                ctx,
                !self.room.reconnecting && !self.room.members.is_empty(),
            );
        }
        if !self.hub.background {
            self.poll_preview();
        }
        if (!self.hub.background && !self.social.open) || self.pip_here() {
            let frame = self.session.as_mut().and_then(|s| {
                s.redraw.lock().unwrap().get_or_insert_with(|| ctx.clone());
                if s.latest.has_changed().unwrap_or(false) {
                    s.latest.borrow_and_update().clone()
                } else {
                    None
                }
            });
            if let Some((id, image)) = frame
                && self.room.sharing == Some(id)
                && self.me != Some(id)
            {
                let target = if self.hub.background {
                    self.hub
                        .pip
                        .as_mut()
                        .filter(|pin| pin.presenter == id)
                        .map(|pin| &mut pin.parked)
                } else {
                    Some(&mut self.texture)
                };
                if let (Some(target), Some(session)) = (target, &self.session) {
                    crate::av1::Texture::show(target, &image);
                    let age = image.received.map(|at| at.elapsed()).unwrap_or_default();
                    let audio = if self.room.sound && self.playback.is_some() {
                        session.track.align_video(age, image.captured)
                    } else {
                        0
                    };
                    session.metrics.handed_to_ui(age, audio, image.captured);
                }
            }
        }
        if let Some(call) = &self.call
            && let Some(e) = call.error()
        {
            Category::Audio.error("Chyba zvuku hovoru");
            self.call = None;
            self.sync_call();
            self.alerts.cue(alerts::Cue::Disconnect);
            self.error = format!("Chyba zvuku: {e}");
        }
        if let Some(sound) = &self.playback
            && let Ok(e) = sound.errors.try_recv()
        {
            Category::Audio.error("Chyba přehrávání zvuku přenosu");
            self.error = format!("Zvuk přenosu: {e}");
            self.playback = None;
        }
        if let Some(share) = &self.sharing {
            share.set_absence_timeout(self.endpoint.policy().absence_minutes);
            if share.absence_expired() {
                self.stop_share();
                self.error =
                    "Sdílení skončilo po uplynutí nastavené doby bez ostatních členů.".into();
            } else if let Ok(e) = share.errors.try_recv() {
                Category::Video.error("Sdílení obrazovky selhalo");
                self.stop_share();
                self.error = format!("Sdílení selhalo: {e}");
            }
        }
    }

    fn lobby(&mut self, ui: &mut Ui, r: Rect) {
        let split = rooms::lobby_width(r.width());
        let p = ui.painter().clone();
        p.rect_filled(r, 0, swatch().bg);
        self.home_list(ui, r.with_max_x(r.left() + split));
        let body = r.with_min_x(r.left() + split);
        if self.session.is_none() {
            self.home_body(ui, body);
            self.show_offline_history(ui);
            return;
        }
        let w = (body.width() - 90.).min(428.);
        let x = body.center().x - w / 2.;
        let y = (body.center().y - 235.).max(body.top() + 16.);
        text(&p, x - 16., y + 14., "Připojení", 28., swatch().text);
        text(
            &p,
            x - 16.,
            y + 49.,
            "Navazuji zabezpečené spojení.",
            15.,
            swatch().sub,
        );
        p.rect_filled(
            rect(x - 16., y + 82., w + 32., 307.),
            radius(14),
            swatch().card,
        );
        ui.place(
            rect(x, y + 128., w, 44.),
            Spinner::new().size(32.).color(swatch().accent),
        );
        center(
            &p,
            pos2(x + w / 2., y + 201.),
            if self.join {
                "Připojuji se k místnosti…"
            } else {
                "Zakládám místnost…"
            },
            17.,
            swatch().text,
        );
        if self.join && !self.nodes.status.is_empty() {
            let area = rect(x, y + 226., w, 76.);
            let lines = p.layout(
                self.nodes.status.clone(),
                FontId::proportional(14.),
                swatch().sub,
                w,
            );
            p.with_clip_rect(area).galley(area.min, lines, swatch().sub);
            ui.allocate_rect(area, Sense::hover())
                .on_hover_text(&self.nodes.status);
        }
        if button(
            ui,
            rect(x, y + 317., w, 46.),
            "Zrušit",
            None,
            swatch().field,
            swatch().sub,
        ) {
            self.leave_room();
        }
    }

    fn set_share_sound_muted(&mut self, muted: bool) {
        self.share_sound_muted = muted;
        if muted {
            self.playback = None;
        } else if self.room.sound && self.room.sharing != self.me {
            self.play_sound();
        }
    }
    fn play_sound(&mut self) {
        if self.media_locked()
            || self.social.audio.is_some()
            || self.share_sound_muted
            || self.playback.is_some()
        {
            return;
        }
        self.voice_settings.apply_room(self.local.audio);
        let session = self.session.as_ref().unwrap();
        match session.track.play(
            session.mixer.app_tap(),
            &self.ports.speaker,
            self.voice_settings.clone(),
        ) {
            Ok(playback) => self.playback = Some(playback),
            Err(e) => self.error = format!("Zvuk přenosu: {e}"),
        }
    }
    fn dialog(id: &str) -> Dialog {
        Dialog(Id::new(id))
    }
    fn dialog_style(ui: &mut Ui) {
        settings_ui::style(ui);
        ui.spacing_mut().item_spacing.y = 7.;
        ui.style_mut()
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(20.));
    }
    fn options(
        ui: &mut Ui,
        title: &str,
        values: &[u32],
        selected: &mut u32,
        suffix: &str,
        enabled: impl Fn(u32) -> bool,
    ) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            ui.add_sized(
                [108., 30.],
                Label::new(RichText::new(title).color(swatch().sub)).halign(Align::Min),
            );
            let width = if values.len() > 5 { 53. } else { 76. };
            ui.spacing_mut().button_padding.x = 3.;
            for &value in values {
                let active = value == *selected;
                let label = if value == 2160 {
                    "4K".to_owned()
                } else {
                    format!("{value}{suffix}")
                };
                let item = settings_ui::choice(label, active);
                if ui
                    .add_enabled_ui(enabled(value), |ui| {
                        ui.add_sized([width, TEXT_BOX_HEIGHT], item)
                    })
                    .inner
                    .on_disabled_hover_text("Frekvenci omezuje zdroj nebo enkodér.")
                    .clicked()
                {
                    *selected = value;
                }
            }
        });
    }

    fn encoder_options(ui: &mut Ui, codec: crate::video::VideoCodec, value: &mut crate::video::EncoderChoice) {
        use crate::video::EncoderChoice::*;
        let native = crate::av1::native_encoder();
        for choice in [Some(Auto), Some(D3d12), native, Some(Cpu)].into_iter().flatten() {
            if choice.supports(codec) {
                settings_ui::choose(ui, value, choice, choice.label());
            }
        }
        let hint = if !value.supports(codec) || (matches!(*value, Nvenc | Amf | Qsv) && Some(*value) != native) {
            format!("{} není pro tento kodek nebo adaptér dostupný. Použije se automatická volba.", value.label())
        } else if matches!(codec, crate::video::VideoCodec::Vp8 | crate::video::VideoCodec::Vp9) {
            "VP8 a VP9 kóduje procesor v SDR do 1080p při 30 FPS.".into()
        } else if *value == Cpu {
            "CPU používá AV1 v SDR do 1080p při 30 FPS. Původní nastavení obrazu zůstane uložené.".into()
        } else if *value == Auto {
            "BitWave porovná dostupné enkodéry na aktivní grafické kartě.".into()
        } else {
            "Pokud se vybraný enkodér nespustí, BitWave zkusí dostupnou zálohu.".into()
        };
        ui.end_row();
        settings_ui::hint(ui, &hint);
    }

    fn picture_size(ui: &mut Ui, q: &mut crate::video::Quality, profile: &display_survey::Profile) {
        ui.horizontal(|ui| {
            let title = ui.add_sized(
                [105., 32.],
                Label::new(RichText::new("Rozlišení").color(swatch().sub)).halign(Align::Min),
            );
            ui.spacing_mut().slider_width = 286.;
            resolution::slider(ui, &mut q.height, profile).labelled_by(title.id);
        });
        Self::options(ui, "FPS", &crate::video::RATES, &mut q.fps, "", |fps| {
            let color = if q.codec.supports(q.color) {
                q.color
            } else {
                crate::video::Color::Sdr8
            };
            profile.rate_ok(q.height, color, fps)
        });
    }

    fn quality_ui(
        ui: &mut Ui,
        q: &mut crate::video::Quality,
        profile: &display_survey::Profile,
    ) -> bool {
        let native = profile.native;
        ui.horizontal_wrapped(|ui| {
            ui.add_sized(
                [105., 32.],
                Label::new(RichText::new("Kodek").color(swatch().sub)).halign(Align::Min),
            );
            for kind in crate::video::VideoCodec::ALL {
                settings_ui::choose(ui, &mut q.codec, kind, kind.label()).on_hover_text(
                    match kind {
                        crate::video::VideoCodec::Av1 => {
                            "AV1 · včetně záložního režimu na procesoru"
                        }
                        crate::video::VideoCodec::H264 => "H.264 (AVC) · SDR 8 bitů",
                        crate::video::VideoCodec::Vp8 => "VP8 · CPU · SDR do 1080p30",
                        crate::video::VideoCodec::Vp9 => "VP9 · CPU · příjem přes DX12 nebo CPU · SDR do 1080p30",
                        crate::video::VideoCodec::Hevc => {
                            "H.265 (HEVC) · včetně 10bitového SDR a HDR"
                        }
                    },
                );
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add_sized(
                [105., 32.],
                Label::new(RichText::new("Enkodér").color(swatch().sub)).halign(Align::Min),
            );
            Self::encoder_options(ui, q.codec, &mut q.encoder);
        });
        if q.codec != crate::video::VideoCodec::Av1 {
            settings_ui::hint(
                ui,
                "Když vybraný kodek někdo nepodporuje, místnost použije AV1.",
            );
        }
        let mut mode = q.mode();
        ui.strong("Režim datového toku");
        performance::modes(ui, &mut mode);
        if mode != q.mode() {
            q.set_mode(mode);
        }
        settings_ui::hint(ui, mode.hint());
        Self::picture_size(ui, q, profile);
        ui.horizontal(|ui| {
            let title = ui.add_sized(
                [105., 32.],
                Label::new(RichText::new("Datový tok").color(swatch().sub)).halign(Align::Min),
            );
            ui.spacing_mut().slider_width = 286.;
            performance::bitrate_slider(ui, &mut q.kbps, title.id);
        });
        ui.horizontal(|ui| {
            use crate::video::Color;
            ui.add_sized(
                [105., 32.],
                Label::new(RichText::new("Barvy").color(swatch().sub)).halign(Align::Min),
            );
            for mode in [Color::Sdr8, Color::Sdr10, Color::Hdr10] {
                let mut selected = if q.codec.supports(q.color) {
                    q.color
                } else {
                    Color::Sdr8
                };
                ui.add_enabled_ui(
                    q.codec.supports(mode) && profile.color_ok(q.height, mode),
                    |ui| {
                        let response = settings_ui::choose(ui, &mut selected, mode, mode.label());
                        if response.clicked() {
                            q.color = selected;
                        }
                        response
                    },
                )
                .inner
                .on_disabled_hover_text(
                    "Tento kodek používá SDR 8 bitů. Další režimy závisí na GPU a nastavení HDR.",
                );
            }
        });
        let output = profile.output(*q);
        let valid = output.is_ok();
        if native.is_some() {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [105., 32.],
                    Label::new(RichText::new("Výstup").color(swatch().sub)).halign(Align::Min),
                );
                let label = match output {
                    Ok(offer) => {
                        let (out_w, out_h) = offer.dimensions();
                        format!(
                            "{out_w} × {out_h}  ·  {}  ·  DirectX 12",
                            offer.codec.label()
                        )
                    }
                    Err(reason) => reason.into(),
                };
                ui.label(RichText::new(label).color(if valid {
                    swatch().accent
                } else {
                    swatch().sub
                }));
            });
        }
        ui.separator();
        if let Ok(offer) = output
            && let Some(suggested) = performance::recommend(ui, offer, q.kbps)
        {
            q.kbps = suggested;
        }
        let Some((w, h)) = native else {
            return valid;
        };
        profile.details(ui, *q);
        let hint = if !q.codec.supports(crate::video::Color::Sdr10) {
            "Tento kodek používá SDR 8 bitů. Volba barev pro ostatní kodeky zůstane uložená.".into()
        } else if q.color == crate::video::Color::Hdr10 {
            if profile.limits().hdr_possible() {
                "Náhled je SDR. Příjemce uvidí HDR přes F11 na HDR displeji.".into()
            } else {
                "Na tomto monitoru není HDR aktivní. BitWave dočasně použije SDR a tvoji volbu HDR zachová.".into()
            }
        } else if q.color == crate::video::Color::Sdr10 {
            "Obě zařízení potřebují podporu 10bitového videa. Společný režim se nastaví automaticky."
                .into()
        } else {
            format!("Zdroj {w} × {h}  ·  Poměr stran zůstane zachovaný.")
        };
        ui.label(RichText::new(hint).color(swatch().sub).size(13.));
        valid
    }

    fn picker(&mut self, ctx: &Context) {
        let profiles_enabled = !self.performance.benchmark.running()
            && self.sharing.is_none() && !self.remote_media();
        let mut selected = self.preferences.profile;
        let mut presets = self.preferences.presets.clone();
        let mut priority = self.preferences.priority;
        let mut proposed = self.quality;
        let mut accept = false;
        let mut edit = false;
        Self::dialog("choose-source").show(ctx, |ui| {
            Self::dialog_style(ui);
            ui.set_width(757.);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 20.;
                let Some(gallery) = &mut self.gallery else {
                    return;
                };
                ui.vertical(|ui| {
                    Self::dialog_style(ui);
                    gallery.list(ui, &mut self.sound);
                });
                ui.vertical(|ui| {
                    Self::dialog_style(ui);
                    ui.set_width(516.);
                    gallery.detail(ui, &mut self.sound);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if profiles_enabled {
                            selected = gallery.profile.unwrap_or(selected);
                        }
                        ui.add_enabled_ui(profiles_enabled, |ui| {
                            performance::profile_buttons(ui, &mut selected);
                        });
                        settings_ui::hint(ui, "Profil se uloží při spuštění");
                    });
                    gallery.profile = (selected != self.preferences.profile).then_some(selected);
                    presets.switch(self.preferences.profile, selected, &mut proposed, &mut priority);
                    let quality = self.local.quality(proposed);
                    let native = gallery.native();
                    let profile = if let Some(source) = gallery.selected() {
                        self.preferences
                            .detector
                            .inspect(ui.ctx(), source.target, native, quality)
                    } else {
                        display_survey::Profile::default()
                    };
                    let window = profile.window;
                    let output = native.map(|_| profile.output(quality));
                    let valid = matches!(output, Some(Ok(_)));
                    let effective = output
                        .and_then(Result::ok)
                        .map_or(quality, |m| m.apply(quality));
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(348.);
                            ui.label(
                                RichText::new(match output {
                                    Some(Ok(mode)) if window => {
                                        let (w, h) = mode.dimensions();
                                        let size = if mode.height == mode.native.1 & !1 {
                                            "nativní"
                                        } else {
                                            "zmenšeno"
                                        };
                                        format!("{w} × {h}  ·  {size}  ·  {} FPS", mode.fps)
                                    }
                                    Some(Ok(mode)) => {
                                        let (w, h) = mode.dimensions();
                                        format!(
                                            "{w} × {h}  ·  {} FPS  ·  {} Mb/s",
                                            mode.fps,
                                            quality.kbps as f32 / 1000.
                                        )
                                    }
                                    Some(Err(reason)) => reason.into(),
                                    None => "Čekám na náhled…".into(),
                                })
                                .color(if valid { swatch().text } else { swatch().sub })
                                .size(16.),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{}  ·  {}  ·  {}",
                                    effective.codec.label(),
                                    effective.color.label(),
                                    profile.signal()
                                ))
                                .size(13.)
                                .color(swatch().accent),
                            )
                            .on_hover_ui(|ui| profile.details(ui, quality));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            edit = ui.action_button("Kvalita videa").clicked();
                        });
                    });
                    ui.add_space(12.);
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized([148., 40.], controls::secondary("Zrušit"))
                            .clicked()
                        {
                            self.confirm = false;
                        }
                        accept = ui
                            .add_enabled(
                                valid && gallery.selected().is_some(),
                                settings_ui::primary(if self.paused_share.is_some() {
                                    "Obnovit sdílení"
                                } else {
                                    "Spustit sdílení"
                                }).min_size(vec2(360., 40.)),
                            )
                            .clicked();
                    });
                });
            });
        });
        if edit {
            self.open_tab(Tab::Sharing);
        }
        if accept && let Some(source) = self.gallery.as_ref().and_then(gallery::Gallery::selected) {
            if self.media_locked() || self.remote_media() || !self.role_allows_share()
                || self.social.call.is_some() || self.room.sharing.is_some()
                || !source.target.valid() {
                self.error = "Zdroj už není dostupný. Obnov seznam a zkus to znovu.".into();
                self.close_picker();
                return;
            }
            self.source = source.clone();
            self.sound &= self.source.target.is_window();
            self.requesting = self.send(if self.sound {
                Action::ShareWithSound
            } else {
                Action::Share(true)
            });
            if self.requesting && selected != self.preferences.profile {
                self.preferences.presets = presets;
                self.preferences.priority = priority;
                self.preferences.profile = selected;
                selected.configure(priority);
                self.quality = proposed;
                self.draft_quality = proposed;
                self.save_panel_layout();
            }
            self.confirm = false;
        }
        if !self.confirm || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.close_picker();
        }
    }

    fn close_picker(&mut self) {
        self.confirm = false;
        self.gallery = None;
    }

    fn sync_call(&mut self) {
        self.send(Action::Call {
            listening: self.call.is_some(),
            mic: self.call.as_ref().is_some_and(Call::mic),
        });
    }
    fn end_call(&mut self) {
        if self.call.is_some() {
            Category::Audio.record("Odpojeno od zvuku místnosti");
        }
        self.call = None;
        self.sync_call();
        self.alerts.cue(alerts::Cue::Disconnect);
    }
    fn stop_share(&mut self) {
        self.paused_share = None;
        self.sharing = None;
        self.requesting = false;
        self.send(Action::Share(false));
    }
    fn conversation(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let fluent = swatch().fluent;
        // Keep long lines readable on wide monitors.
        let gutter = if self.watching() {
            20.
        } else if fluent {
            32.
        } else {
            48.
        };
        let w = (r.width() - gutter).min(if fluent { 900. } else { 1080. });
        let x = r.center().x - w * 0.5;
        let bottom = r.bottom() - composer::FOOTER;
        let input_id = ui.make_persistent_id("Napiš zprávu…");
        let layout = composer::Controls::for_width(w);
        let insets = layout.insets(fluent);
        let reserved = if self.media.has_attachment() {
            attachment_tile::HEIGHT + 7.
        } else {
            0.
        } + if self.media.reply.is_some() { 36. } else { 0. }
            + self.media.transfer_height();
        let mut editor = self.preferences.chat.measure_frame(
            ui,
            input_id,
            &self.draft,
            vec2(w, r.height() - 142. - reserved),
            insets,
            self.room.sharing.is_some() || self.sharing.is_some(),
        );
        let attachment = if self.media.has_attachment() {
            let base = rect(
                x,
                bottom - 59. - attachment_tile::HEIGHT,
                w,
                attachment_tile::HEIGHT,
            );
            self.attachment_bar(ui, editor.attachment_row(ui, base))
        } else {
            0.
        };
        let growth = editor.extra;
        let extra =
            attachment + self.reply_bar(ui, rect(x, bottom - growth - 91. - attachment, w, 36.));
        let extra = extra
            + self
                .media
                .file_bar(ui, rect(x, bottom - growth - 102. - extra, w, 44.));
        let mut list = ui.new_child(UiBuilder::new().max_rect(rect(
            x,
            r.top(),
            w,
            (r.height() - if fluent { 80. } else { 92. } - extra - growth).max(0.),
        )));
        if self.chat.is_empty()
            && (list.max_rect().height() > 113.
                || (list.max_rect().height() >= 52. && self.welcome_invite()))
        {
            if self.watching() {
                let at = list.max_rect().center();
                icon(
                    list.painter(),
                    at - vec2(0., 22.),
                    Icon::Chat,
                    swatch().accent,
                );
                center(
                    list.painter(),
                    at + vec2(0., 12.),
                    "Napiš první zprávu",
                    16.,
                    swatch().sub,
                );
            } else {
                self.welcome(&mut list);
            }
        } else if !self.chat.is_empty() {
            self.bubble_list(&mut list, w);
        }
        let composer = rect(
            x,
            bottom - composer::ROW - growth,
            w,
            composer::ROW + growth,
        );
        let controls = editor.controls(composer);
        let editable = ui.is_enabled() && !self.room_dialog_open();
        if !editable {
            ui.memory_mut(|m| m.surrender_focus(input_id));
        }
        let focus = ui.memory(|m| m.has_focus(input_id));
        self.mention_keys(ui, input_id, focus);
        editor.paint_frame(ui, composer);
        let allow_send = editable && self.room_shortcuts_enabled(ui.ctx());
        let mut paste = false;
        let allow_paste = editable && self.paste_available();
        let activity = if self.preferences.chat.spell.use_activity && !self.room.reconnecting {
            let mine = self.me.and_then(|id| self.room.members.get(&id));
            spell::Activity {
                call: self.room.members.values().any(|m| m.listening)
                    && !mine.is_some_and(|m| m.listening),
                muted: mine.is_some_and(|m| m.listening && !m.mic),
                viewing: self.room.sharing.is_some() && self.me != self.room.sharing,
                sharing: self.me.is_some() && self.me == self.room.sharing,
                downloading: self.media.downloads.receiving_now(),
            }
        } else {
            Default::default()
        };
        let spelling = spell::Input::room(&mut self.spellbook, self.tab_id, &self.room)
            .with_activity(activity)
            .in_room(self.effects.room_key)
            .with_paste(allow_paste.then_some(&mut paste));
        let (draft, enter) = editor.show(
            ui,
            composer,
            &mut self.draft,
            "Napiš zprávu…",
            allow_send,
            spelling,
        );
        if paste {
            self.paste_from_menu(ui.ctx());
        }
        self.mention_picker(ui, composer, &draft);
        if editable && std::mem::take(&mut self.media.focus) {
            draft.request_focus();
            if std::mem::take(&mut self.media.system) && !crate::emoji::open() {
                self.error = "Pro panel emoji stiskni Win + tečka.".into();
            }
        }
        self.media_buttons(ui, controls, &layout);
        p.vline(
            if fluent || layout.compact {
                x + layout.attach
            } else {
                x + w - 56.
            },
            controls.center().y - 14.0..=controls.center().y + 14.,
            Stroke::new(1_f32, swatch().border),
        );
        let count = self.media.attachment_count();
        let ready = composer::can_send(
            &self.draft,
            count,
            editable
                && !self.media_locked()
                && !crate::net::media_blocked()
                && (!self.media.has_attachment() || self.media.can_append()),
        );
        let send = composer::send_button(
            ui,
            controls.with_min_x(controls.right() - layout.send),
            ready,
            "",
            &self.media.send_hint(self.preferences.chat),
        );
        if count > 1 {
            let at = pos2(x + w - layout.send + 10., controls.top() + 9.);
            p.circle_filled(at, 10., swatch().ink);
            center(&p, at, &count.to_string(), 12., swatch().accent);
        }
        if editable && !self.room_dialog_open() && self.draft.chars().count() > CHAT_LIMIT {
            let allowed = !self.media.has_attachment()
                && self.media.reply.is_none()
                && self.media.can_append()
                && !self.media_locked()
                && !crate::net::media_blocked();
            match formatting::overflow(ui, &draft, &self.draft, allowed) {
                formatting::Overflow::Split => {
                    let session = self.session.as_ref();
                    if !formatting::split(&mut self.draft, |s| {
                        session.is_some_and(|session| session.action(Action::Chat(s)))
                    }) {
                        self.error = "Zbývající části zprávy zůstaly v editoru.".into();
                    }
                }
                formatting::Overflow::File(path) => {
                    self.media.open(ui.ctx(), vec![path]);
                    self.draft.clear()
                }
                formatting::Overflow::Error(e) => self.error = e,
                formatting::Overflow::Keep => {}
            }
        } else if ready && (send || enter) && !self.room_dialog_open() {
            if self.media.has_attachment() {
                self.send_attachment(ui.ctx());
            } else if match self.media.reply {
                Some(id) => self.send_change(crate::net::archive::Change::Reply(
                    id,
                    self.draft.clone(),
                    None,
                )),
                None => self.send(Action::Chat(self.draft.clone())),
            } {
                self.media.delivery.sending = Some(Instant::now());
                self.media.reply = None;
                self.draft.clear();
            }
            draft.request_focus();
        }
        if self
            .media
            .delivery
            .sending
            .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
            && w > 440.
        {
            self.media.delivery.spinner(ui, pos2(x + 6., bottom + 11.));
            text(&p, x + 19., bottom + 11., "Odesílám…", 13., swatch().accent);
        } else {
            self.typing_line(ui, rect(x, bottom, w, composer::FOOTER), &draft);
        }
        if editable
            && ui.input(|i| {
                !i.raw.hovered_files.is_empty()
                    && !i.raw.hovered_files.iter().any(|f| {
                        f.path
                            .as_ref()
                            .is_some_and(|p| crate::updates::is_package(p))
                    })
            })
            && !self.media_locked()
            && !self.room_dialog_open()
        {
            let p = ui
                .ctx()
                .layer_painter(LayerId::new(Order::Foreground, input_id.with("drop")));
            p.rect_filled(r.shrink(5.), 8, swatch().bg.gamma_multiply(0.90));
            p.rect_stroke(
                r.shrink(5.),
                8,
                Stroke::new(1.6_f32, swatch().accent),
                StrokeKind::Inside,
            );
            icon(&p, r.center() - vec2(0., 24.), Icon::Plus, swatch().accent);
            center(
                &p,
                r.center() + vec2(0., 8.),
                "Přetáhni přílohy do zprávy",
                16.,
                swatch().text,
            );
            if w > 340. {
                center(
                    &p,
                    r.center() + vec2(0., 35.),
                    "Před odesláním uvidíš náhledy",
                    14.,
                    swatch().sub,
                );
            }
        }
        self.room_typing(&draft);
        self.sync_room_draft(false);
    }

    fn room_dialog_open(&self) -> bool {
        self.pause_request.is_some()
            || self.find.rooms.blocks_chat()
            || self.downloads_open
            || self.quick.open
            || self.alerts.center_open
            || self.preferences.tab.is_some()
            || self.confirm
            || (!self.social.open
                && (self.media.info_open
                    || self.media.files.open
                    || self.media.search.open
                    || self.media.menu.is_some()
                    || self.media.reaction.is_some()
                    || self.media.modal_open()))
    }

    // Raw key events can still reach a Ui underneath an egui modal.
    fn room_shortcuts_enabled(&self, ctx: &Context) -> bool {
        !self.room_dialog_open()
            && !self.hub.sidebar.sections_expanded
            && !self.members_drawer
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && !Popup::is_any_open(ctx)
    }

    fn room_warnings(&mut self, ui: &mut Ui, x: f32, mut y: f32, w: f32) -> f32 {
        let p = ui.painter().clone();
        let issue = self
            .active_mic()
            .then(|| *self.voice_settings.health.lock().unwrap());
        if let Some(message) = issue.and_then(crate::audio::MicIssue::message) {
            let alert = rect(x, y, w, 38.);
            panel(&p, alert, 9, swatch().field, ROSE);
            icon(&p, pos2(x + 20., y + 19.), Icon::Mic, ROSE);
            fit_text(&p, rect(x + 39., y, w - 122., 38.), message, 13., ROSE);
            center(
                &p,
                pos2(alert.right() - 42., y + 19.),
                "Zvuk",
                14.,
                swatch().text,
            );
            if ui
                .allocate_rect(alert, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(message)
                .clicked()
            {
                self.open_tab(Tab::Voice);
            }
            y += 46.;
        }
        if !self.error.is_empty() {
            let alert = rect(x, y, w, 42.);
            panel(&p, alert, 9, swatch().field, ROSE);
            text(
                &p.with_clip_rect(alert.shrink2(vec2(36., 0.))),
                x + 36.,
                y + 20.,
                &self.error,
                14.,
                ROSE,
            );
            let res = ui
                .allocate_rect(alert, Sense::click())
                .on_hover_text(&self.error);
            center(
                &p,
                pos2(alert.right() - 20., alert.center().y),
                "×",
                22.,
                ROSE,
            );
            if res.clicked() {
                self.error.clear();
            }
            y += 52.;
        }
        y
    }

    fn room_ui(&mut self, ui: &mut Ui, r: Rect, me: Peer) {
        self.remember_room();
        self.sync_room_draft(false);
        if self.watching() {
            self.watch_room(ui, r, me);
            self.chat_dialogs(ui);
            return;
        }
        let p = ui.painter().clone();
        if self.focused_video()
            && self.room_shortcuts_enabled(ui.ctx())
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.expanded = false;
        }
        let narrow = r.width() < 1000.;
        let layout = self.room_layout(r);
        if layout.can_dock || self.focused_video() || self.room_dialog_open() {
            self.members_drawer = false;
        }
        let was_covered =
            self.hub.sidebar.drawer || self.hub.sidebar.sections_expanded || self.members_drawer;
        if self.members_drawer {
            ui.disable();
            ui.set_opacity(1.);
        }
        if swatch().fluent && !self.focused_video() {
            self.fluent_navigation(ui, r, &layout, me);
            self.resize_chat_panels(ui, r, &layout);
        }
        if !self.focused_video() && self.room_sidebar(ui, &layout) {
            return;
        }
        let roster_opacity =
            self.roster_opacity(ui.ctx(), self.members_drawer || layout.members.is_some());
        if self.members_drawer {
            // An overlay should not permanently override the desktop panel preference.
            self.roster_drawer(ui.ctx(), r, me, roster_opacity);
        }
        let covered = was_covered || self.hub.sidebar.drawer || self.hub.sidebar.sections_expanded;
        let close = layout.members.is_some_and(|panel| {
            let mut list = ui.new_child(UiBuilder::new().id_salt("members").max_rect(panel));
            list.multiply_opacity(roster_opacity);
            let close = self.members_panel(&mut list, panel, me);
            if self.hub.sidebar.sections_expanded
                && ui.input(|i| {
                    i.pointer.any_click()
                        && i.pointer
                            .interact_pos()
                            .is_some_and(|pos| panel.contains(pos))
                })
            {
                self.hub.sidebar.dismiss();
            }
            close
        });
        if ui.is_enabled() && covered {
            ui.disable();
            ui.set_opacity(1.0);
        }
        let r = layout.main;
        self.room_transition(ui);
        let x = r.left() + 24.;
        let w = r.width() - 48.;
        let unread = self.alerts.unread > 0;
        let fluent = swatch().fluent;
        let visible = layout.members.is_some() || self.members_drawer;
        let tools = self.has_call_tools();
        let mut h = if fluent {
            let header = if tools { r.with_max_x(r.right() - 44.) } else { r };
            room_layout::Header::fluent(header, unread, visible)
        } else {
            room_layout::Header::new(r, unread)
        };
        let back = if fluent { swatch().bg } else { swatch().panel };
        let fill = if fluent {
            Color32::TRANSPARENT
        } else {
            swatch().field
        };
        p.rect_filled(r.with_max_y(r.top() + 72.), 0, back);
        self.shared_header(ui, r.with_max_y(r.top() + 72.));
        if tools {
            let mixer = if fluent {
                rect(r.right() - 52., r.top() + 16., 40., 40.)
            } else {
                let area = h.invite.with_min_x(h.invite.right() - 44.);
                h.invite.max.x = area.left() - 6.;
                area
            };
            self.mixer_button(ui, mixer, false);
        }
        let show_call = self.header_phone(ui, h.phone, visible);
        p.hline(
            if fluent {
                r.shrink(16.).x_range()
            } else {
                r.x_range()
            },
            r.top() + 72.,
            Stroke::new(1_f32, swatch().border),
        );
        if fluent {
            if self.draw_room_icon(ui, h.room_icon) {
                h.title.min.x += 54.;
                h.security.min.x += 54.;
            }
        } else if (!unread || h.unread != h.room_icon) && !self.draw_room_icon(ui, h.room_icon) {
            p.rect_filled(h.room_icon, radius(12), swatch().selected);
            icon(&p, h.room_icon.center(), Icon::Chat, swatch().accent);
        }
        if self.room_title_menu(ui, &h, visible) {
            return;
        }
        self.security_indicator(ui, me, h.security);
        if unread {
            let count = self.alerts.unread;
            let hint = format!("Nepřečtené zprávy · {count}\nPřejít na první nepřečtenou zprávu");
            let jump = button_response(
                ui,
                h.unread,
                &rooms::unread_label(count),
                None,
                swatch().accent,
                swatch().ink,
            );
            jump.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &hint));
            if jump.on_hover_text(hint).clicked() {
                self.alerts.jump = true;
                self.expanded = false;
            }
        }
        let toggle = if fluent {
            !visible
                && icon_button(
                    ui,
                    h.toggle,
                    Icon::Members,
                    "Členové a hovor",
                    fill,
                    swatch().text,
                )
        } else {
            let toggle = button_response(
                ui,
                h.toggle,
                &self.room.members.len().to_string(),
                Some(Icon::Members),
                if visible {
                    swatch().selected
                } else {
                    swatch().field
                },
                if visible {
                    swatch().accent
                } else {
                    swatch().text
                },
            );
            let hint = if visible {
                "Skrýt členy"
            } else {
                "Zobrazit členy"
            };
            toggle.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), hint));
            toggle.on_hover_text(hint).clicked()
        };
        if toggle || close || show_call {
            let input = ui.make_persistent_id("Napiš zprávu…");
            if ui.memory(|m| m.has_focus(input)) {
                self.media.focus = true;
            }
            self.expanded = false;
            if narrow {
                self.members_drawer = !visible;
            } else {
                self.hub.members_hidden = visible;
                self.hub.members_shown = !visible;
            }
            ui.ctx().request_repaint();
        }
        if !fluent && !self.ticket.is_empty() {
            self.invite_button(ui, h.invite, false);
        }
        let files = button_response(
            ui,
            h.files,
            if h.files.width() > 40. { "Soubory" } else { "" },
            Some(Icon::Folder),
            fill,
            swatch().text,
        );
        files.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), "Sdílené soubory")
        });
        if files.on_hover_text("Sdílené soubory").clicked() {
            self.media.files.begin();
            self.expanded = false;
        }
        for (area, glyph, label, pins) in [
            (
                h.search,
                Icon::Search,
                "Hledat ve zprávách  ·  Ctrl + F",
                false,
            ),
            (h.pins, Icon::Pin, "Připnuté zprávy", true),
        ] {
            if icon_button(ui, area, glyph, label, fill, swatch().text) {
                self.media.search.begin(pins);
                self.expanded = false;
            }
        }
        if ui.is_enabled()
            && ui.input(|i| i.modifiers.ctrl && i.key_pressed(Key::F))
            && self.room_shortcuts_enabled(ui.ctx())
        {
            self.media.search.begin(false);
            self.expanded = false;
        }
        let mut y = r.top()
            + if fluent && self.room.sharing.is_none() {
                76.
            } else {
                86.
            };
        y = self.room_warnings(ui, x, y, w);
        if self.paused_share.is_some() && self.room.sharing.is_none() && !self.requesting {
            self.pause_banner(ui, rect(x, y, w, 38.));
            y += 46.;
        }
        if let Some(id) = self.room.sharing {
            let mine = id == me;
            let name = self.room.members.get(&id).map_or("Host", |m| &m.name);
            let label = if mine {
                let quality = self.local.quality(self.quality);
                let actual = self
                    .session
                    .as_ref()
                    .and_then(|s| s.metrics.video.applied().flatten())
                    .map_or(quality, |v| v.apply(quality));
                let backend = self.session.as_ref().map_or("Auto", |s| {
                    crate::av1::backend_label(s.metrics.encoder_backend.load(std::sync::atomic::Ordering::Relaxed))
                });
                let codec = format!(
                    "{} · {} · {backend}{}",
                    actual.codec.label(),
                    actual.color.label(),
                    if actual != quality {
                        " · přizpůsobeno místnosti"
                    } else {
                        ""
                    }
                );
                format!(
                    "{}{codec}{}  ·  {}  ·  {}",
                    if self.sharing.as_ref().is_some_and(|s|s.video.recording.active()) {"● REC · "}else{""},
                    if self.room.sound { " + zvuk" } else { "" },
                    actual.label(),
                    self.source.title
                )
            } else if !crate::av1::available() {
                "Dekódování AV1 není dostupné.".to_owned()
            } else if self
                .session
                .as_ref()
                .is_some_and(|s| s.metrics.snapshot().video_error)
            {
                "Nelze dekódovat obraz. Zkus SDR 8 bitů nebo nižší rozlišení.".to_owned()
            } else {
                match self.texture.as_ref() {
                    Some(t) => format!(
                        "{name} · {} · {}{}",
                        t.codec.label(),
                        t.color.label(),
                        if t.color == crate::video::Color::Hdr10 {
                            " · náhled SDR"
                        } else {
                            ""
                        }
                    ),
                    None => format!("{name} sdílí obrazovku"),
                }
            };
            let paused = mine
                && self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.metrics.video.suspended());
            let window_pause = self
                .sharing
                .as_ref()
                .and_then(|s| s.video.window_pause(self.source.target));
            // Report the dimensions of the last transmitted frame, even when
            // the next size is still being negotiated with the viewers.
            let window_size = if mine && self.source.target.is_window() {
                self.session.as_ref().and_then(|session| {
                    let (w, h) = session.metrics.snapshot().size;
                    (w > 0 && h > 0).then(|| format!("Sdílíš okno · {w} × {h}"))
                })
            } else {
                None
            };
            let summary = if paused {
                "Čekám na diváky · snímání pokračuje"
            } else if let Some(reason) = window_pause {
                reason
            } else if let Some(size) = &window_size {
                size
            } else if mine {
                "Sdílíš obrazovku"
            } else {
                &label
            };
            let pip_width = if w >= 704. { 153. } else { 42. };
            let caption = rect(
                x,
                y,
                w - if mine {
                    398.
                } else if self.room.sound {
                    339. + pip_width + 8.
                } else {
                    201. + pip_width + 8.
                },
                36.,
            );
            let tint = if paused || window_pause.is_some() {
                IRIS
            } else {
                swatch().accent
            };
            icon(&p, pos2(x + 10., y + 18.), Icon::Display, tint);
            fit_text(&p, caption.with_min_x(x + 29.), summary, 15., tint);
            ui.allocate_rect(caption, Sense::hover())
                .on_hover_text(window_pause.unwrap_or(&label));
            if mine && self.sharing.is_some() {
                self.live_profiles(ui, rect(x + w - 130., y, 130., 36.));
            }
            if !mine
                && self.room.sound
                && self.social.audio.is_none()
                && button(
                    ui,
                    rect(x + w - 180., y, 130., 36.),
                    if self.playback.is_some() {
                        "Ztlumit zvuk"
                    } else {
                        "Zapnout zvuk"
                    },
                    None,
                    swatch().field,
                    swatch().text,
                )
            {
                self.set_share_sound_muted(self.playback.is_some());
            }
            if !mine
                && icon_button(
                    ui,
                    rect(x + w - 42., y, 42., 36.),
                    Icon::Expand,
                    if self.expanded {
                        "Zobrazit chat a panely  ·  Esc"
                    } else {
                        "Soustředit se na sdílenou obrazovku"
                    },
                    swatch().field,
                    swatch().text,
                )
            {
                self.expanded = !self.view.viewer.regular && !self.expanded;
                self.view.viewer.regular = false;
            }
            if mine {
                if self.sharing.is_some() && button_response(
                    ui, rect(x + w - 390., y, 107., 36.), "Pozastavit", None,
                    swatch().field, swatch().accent,
                ).on_hover_text(call_tools::PAUSE_HINT).clicked() {
                    self.request_pause();
                }
                if button(
                    ui,
                    rect(x + w - 275., y, 137., 36.),
                    if self.view.hidden {
                        "Ukázat náhled"
                    } else {
                        "Skrýt náhled"
                    },
                    None,
                    swatch().field,
                    swatch().text,
                ) {
                    self.view.hidden = !self.view.hidden;
                    self.effects.video = None;
                    if self.view.hidden {
                        self.texture = None;
                    }
                }
            } else {
                let end = if self.room.sound { 188. } else { 50. };
                self.pip_button(
                    ui,
                    rect(x + w - end - 152. - pip_width, y, pip_width, 36.),
                    id,
                );
                if button(
                    ui,
                    rect(x + w - end - 144., y, 144., 36.),
                    "Celá obrazovka",
                    None,
                    swatch().field,
                    swatch().text,
                ) || (ui.is_enabled()
                    && ui.input(|i| i.key_pressed(Key::F11))
                    && self.room_shortcuts_enabled(ui.ctx()))
                {
                    self.view.fullscreen = self.texture.is_some() && !self.view.fullscreen;
                }
            }
            y += 38.;
            self.telemetry(ui, rect(x, y, w, 24.), mine);
            y += 30.;
            if !mine || !self.view.hidden {
                let reserve = if self.media.has_attachment() {
                    attachment_tile::HEIGHT + 8.
                } else {
                    0.
                };
                let h = if self.expanded {
                    r.bottom() - y - 22.
                } else if mine {
                    (r.height() * 0.32)
                        .min(310.)
                        .min(r.bottom() - y - 170. - reserve)
                } else {
                    (r.bottom() - y - 166. - reserve).min(w * 0.5625)
                }
                .max(40.);
                let area = rect(x, y, w, h);
                p.rect_filled(area, radius(10), Color32::BLACK);
                if let Some(t) = &self.texture {
                    let start = *self.effects.video.get_or_insert_with(Instant::now);
                    let f = if self.effects.moving {
                        motion::progress(start, 240.)
                    } else {
                        1.
                    };
                    let mut painter = p.clone();
                    painter.multiply_opacity(f);
                    monitor::draw_frame(
                        &painter,
                        Rect::from_center_size(area.center(), area.size() * (0.97 + 0.03 * f)),
                        t,
                    );
                    if !mine && ui.allocate_rect(area, Sense::click()).double_clicked() {
                        self.view.fullscreen = true;
                    }
                } else {
                    panel(&p, area, 12, swatch().input, swatch().border);
                    let offset = if h > 112. {
                        let at = area.center() - vec2(0., 18.);
                        p.circle_filled(at, 22., swatch().selected);
                        icon(&p, at, Icon::Display, swatch().accent);
                        22.
                    } else {
                        0.
                    };
                    center(
                        &p,
                        area.center() + vec2(0., offset),
                        "Čekám na obraz…",
                        15.,
                        swatch().sub,
                    );
                }
                if mine {
                    let tag = rect(x + 10., y + 10., 119., 26.);
                    p.rect_filled(tag, radius(7), swatch().field);
                    center(&p, tag.center(), "Živý náhled", 13., swatch().accent);
                }
                y += h + 10.;
            }
        }
        if !self.expanded {
            self.conversation(ui, r.with_min_y(y));
        }
        self.chat_dialogs(ui);
    }

    fn chat_dialogs(&mut self, ui: &mut Ui) {
        if self.confirm && self.preferences.tab.is_none() {
            self.picker(ui.ctx());
        }
        if !self.confirm && self.preferences.tab.is_none() {
            if self.media.files.open {
                self.show_shared_files(ui.ctx());
            } else if self.media.search.open {
                if let Some(target) = self.media.search.show(ui.ctx(), &self.media.names, |scan| {
                    self.session
                        .as_ref()
                        .is_some_and(|s| s.tx.try_send(Input::Scan(scan)).is_ok())
                }) {
                    self.media.seek = Some(target);
                    ui.ctx().request_repaint();
                }
            } else if self.media.menu.is_some() || self.media.reaction.is_some() {
                self.message_dialogs(ui.ctx());
            } else {
                self.media_dialogs(ui.ctx());
            }
        }
    }
}

impl eframe::App for BitWave {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        // Drain even on the lock screen, in the tray or while changing rooms.
        let paste = self
            .social
            .route_paste(media::take_shortcut())
            .map(|sequence| (self.tab_id, sequence));
        crate::first_frame();
        crate::updates::heartbeat(ctx);
        self.begin_desktop(ctx);
        self.apply_appearance(ctx);
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let background = self.alerts.hidden || (minimized && !self.view.fullscreen);
        let exposed = !background && motion::exposed(ctx, ctx.content_rect());
        let system_motion = self.effects.windows_motion();
        self.effects.frame(
            system_motion
                && exposed
                && ctx.input(|i| i.focused)
                && self.sharing.is_none()
                && self.room.sharing.is_none()
                && self.hub.video_stats().is_none()
                && !self
                    .local
                    .reduced_motion
                    .unwrap_or(self.alerts.prefs.reduced_motion),
        );
        let appearance = self.room_appearance();
        let pause_light = !exposed
            || minimized
            || self.performance.benchmark.running()
            || self.media_locked()
            || self.alerts.private
            || self.endpoint.updating()
            || !system_motion;
        self.update_aurora(ctx, appearance, pause_light);
        set_aurora_phase(ctx, self.effects.aurora_phase);
        self.caption(ctx, frame);
        if self.endpoint_frame(ctx) {
            self.performance.benchmark.cancel();
            if !cfg!(test) {
                crate::updates::suspend();
            }
            self.close_pip();
            return;
        }
        if minimized
            && !self.was_minimized
            && !self.alerts.hidden
            && !self.view.fullscreen
            && self.hub.pip.is_none()
            && self.local.auto_pip.unwrap_or(self.preferences.auto_pip)
            && let Some(id) = self.room.sharing
            && Some(id) != self.me
        {
            self.toggle_pip(id);
        }
        if self.performance.benchmark.running()
            && (minimized
                || self.alerts.hidden
                || self.preferences.tab != Some(Tab::Performance)
                || self.media_busy())
        {
            self.performance.benchmark.cancel();
        }
        if minimized && !self.was_minimized && !self.alerts.hidden && self.can_float() {
            self.hub.floating = true;
        }
        self.was_minimized = minimized;
        self.media.moving = self.effects.moving && self.chat_exposed();
        let animation_time = if self.effects.moving { 0.16 } else { 0. };
        if ctx.style().animation_time != animation_time {
            ctx.style_mut(|style| style.animation_time = animation_time);
        }
        if !background {
            self.quick_shortcut(ctx);
        }
        self.alerts.reading = !background && self.reading_chat();
        self.load_social();
        self.poll(ctx);
        self.sync_room_audio();
        self.media_controls();
        self.update_tick(ctx);
        if background {
            self.show_call_bar(ctx);
            self.show_pip(ctx);
            self.flush_reads(ctx);
            if self.alerts.hidden
                && self.preferences.tab != Some(Tab::Room)
                && !(self.preferences.tab == Some(Tab::Security)
                    && self.preferences.protection.changed())
                && !self.preferences.nav.confirm_quality
            {
                self.close_tabs();
            }
            self.effects.preview = false;
            self.sync_drift(ctx);
            self.notices(ctx);
            return;
        }
        if let Some(path) = ctx.input(|i| match i.raw.dropped_files.as_slice() {
            [file] => file.path.clone().filter(|p| crate::updates::is_package(p)),
            _ => None,
        }) {
            self.guard_settings(settings_nav::Destination::Page(Tab::Updates, 0, ""));
            let imported = crate::updates::import(&path);
            self.refresh_updates();
            self.center.after_import();
            self.update_status = match imported {
                Ok(v) => v,
                Err(e) => format!("{e:#}"),
            };
            self.publisher_status = crate::updates::trust_label();
            self.ready = crate::updates::local_version().is_some_and(|v| crate::updates::newer(&v));
        } else if self.me.is_some()
            && self.preferences.tab.is_none()
            && !self.confirm
            && self.pause_request.is_none()
            && !self.social.open
            && !self.downloads_open
            && !self.quick.open
            && !self.alerts.center_open
            && !self.hub.sidebar.drawer
            && !self.hub.sidebar.sections_expanded
            && !self.members_drawer
        {
            self.drop_attachment(ctx);
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(swatch().bg))
            .show(ctx, |ui| {
                if self.social.open {
                    self.people_page(ui);
                    return;
                }
                let r = self.room_bar(ui, ui.max_rect());
                let mut area = ui.new_child(
                    UiBuilder::new()
                        .max_rect(r)
                        .id_salt(("room-content", self.tab_id)),
                );
                area.set_clip_rect(r);
                let ui = &mut area;
                if let Some(me) = self.me
                    && self.room.members.contains_key(&me)
                {
                    let panels = (
                        self.hub.sidebar.collapsed,
                        self.hub.members_hidden,
                        self.hub.members_shown,
                    );
                    if let Some((tab, sequence)) = paste
                        && tab == self.tab_id
                    {
                        self.paste_shortcut(ui, sequence);
                    }
                    self.room_ui(ui, r, me);
                    if panels
                        != (
                            self.hub.sidebar.collapsed,
                            self.hub.members_hidden,
                            self.hub.members_shown,
                        )
                    {
                        self.save_panel_layout();
                    }
                } else {
                    self.lobby(ui, r);
                }
            });
        self.notices(ctx);
        self.room_dialogs(ctx);
        self.confirm_pause(ctx);
        self.show_call_bar(ctx);
        self.show_pip(ctx);
        self.detached(ctx);
        if self.nodes.service.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        self.settings_window(ctx);
        self.downloads_dialog(ctx);
        paste::show_feedback(ctx);
        self.quick_ui(ctx);
        if self.endpoint.pending_screen() {
            ctx.request_repaint();
        }
        self.sync_drift(ctx);
        self.flush_reads(ctx);
        if self.session.is_some() {
            // Voice and live video need quick polling. Idle chat can sleep between events.
            let busy = self.call.is_some()
                || self.room.sharing.is_some()
                || self.requesting
                || self.confirm;
            // Network events wake this window via wr_wake, independently of
            // the slow fallback for timers and jobs without a notification.
            ctx.request_repaint_after(Duration::from_millis(if busy { 16 } else { 500 }));
        }
    }
}
