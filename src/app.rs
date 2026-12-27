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
pub(crate) use alerts::{launch, remove_autostart};
mod bubbles;
mod endpoint;
mod endpoint_native;
mod endpoint_settings;
mod lock_media;
pub(crate) use endpoint::Endpoint;
mod find;
mod gallery;
mod history;
mod identity;
#[cfg(test)]
mod interaction;
mod media;
mod mentions;
mod message_actions;
mod monitor;
mod motion;
mod nodes;
mod panels;
mod personal;
mod pip;
mod portraits;
use crate::net::history::ambience::Personal;
mod preferences;
mod room_layout;
mod rooms;
mod search;
mod security;
mod settings_ui;
mod shortcuts;
mod social;
mod tabs;
use preferences::Tab;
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
    endpoint: Endpoint,
    hub: tabs::Hub,
    tab_id: u64,
    local: Personal,
    access: access::Access,
    alerts: alerts::Alerts,
    social: social::Social,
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
    keys: shortcuts::Keys,
    ports: crate::audio::Routing,
    voice: voice::Panel,
    sharing: Option<Share>,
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
    updating: bool,
    update_status: String,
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
                        self.alerts.notify(alerts::Kind::Joined, &m.name, "");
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
                self.keys.blocked = automatic;
                self.call = Some(call);
                self.sync_call();
                self.alerts.stop_ring();
                self.alerts.cue(alerts::Cue::Connect);
            }
            Err(e) => self.error = format!("Zvuk: {e}"),
        }
    }
    fn poll(&mut self, ctx: &Context) {
        // One desktop receives alerts for every tab, including background rooms.
        self.alerts.set_display_sharing(self.sharing_display());
        self.poll_rooms(ctx);
        self.poll_room(ctx, None);
        self.poll_social(ctx);
    }
    fn poll_room(&mut self, ctx: &Context, mut first: Option<Output>) {
        for _ in 0..if self.hub.background { 64 } else { 192 } {
            let Some(s) = &self.session else {
                return;
            };
            match first.take().map_or_else(|| s.rx.try_recv(), Ok) {
                Ok(Output::Social(key, signal)) => self.room_signal(key, signal),
                Ok(Output::Names(names)) => self.media.names = names,
                Ok(Output::Ledger(status)) => {
                    self.media.history.older |= status.records
                        > self.chat.iter().filter(|l| l.meta.is_some()).count()
                        && !self.media.history.newer;
                    self.ledger = *status;
                }
                Ok(Output::Page(page)) => self.media.apply(&mut self.chat, page),
                Ok(Output::ChatError(error)) => self.error = error,
                Ok(Output::Evicted(ids)) => self.released_images(ids),
                Ok(Output::Post(post)) => self.receive_post(post),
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
                    self.ticket = t;
                    self.find.dht_status = "Připojuji se k DHT…".into();
                    self.find.nat_status.clear();
                }
                Ok(Output::Volunteer(status)) => self.nodes.status = status,
                Ok(Output::Nat(status)) => self.find.nat_status = status,
                Ok(Output::Directory(status)) => self.find.dht_status = status,
                Ok(Output::PublicStatus(status)) => self.find.public_status = status,
                Ok(Output::LanError(error)) => self.error = error,
                Ok(Output::Report(event)) => match event {
                    Event::Welcome(id) => {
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

                Ok(Output::Update(result)) => {
                    if !self.hub.background && self.preferences.tab.is_none() {
                        self.open_tab(Tab::Updates);
                    }
                    self.updating = false;
                    self.update_status = match result {
                        Ok(v) => format!("Ověřený balíček {v} je uložený."),
                        Err(e) => e,
                    };
                    self.ready =
                        crate::updates::local_version().is_some_and(|v| crate::updates::newer(&v));
                }
                Ok(Output::Failed(e)) => {
                    self.reset(e);
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.reset("Spojení bylo ukončeno.".into());
                    return;
                }
                Err(_) => break,
            }
        }
        if !self.hub.background {
            self.poll_preview();
        }
        if !self.hub.background || self.pip_here() {
            let frame = self.session.as_mut().and_then(|s| {
                s.redraw.get_or_init(|| ctx.clone());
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
                if self.hub.background {
                    if let Some(pin) = &mut self.hub.pip
                        && pin.presenter == id
                    {
                        crate::av1::Texture::show(&mut pin.parked, &image);
                    }
                } else {
                    crate::av1::Texture::show(&mut self.texture, &image);
                }
            }
        }
        if let Some(call) = &self.call
            && let Some(e) = call.error()
        {
            self.call = None;
            self.sync_call();
            self.alerts.cue(alerts::Cue::Disconnect);
            self.error = format!("Chyba zvuku: {e}");
        }
        if let Some(sound) = &self.playback
            && let Ok(e) = sound.errors.try_recv()
        {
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
                self.stop_share();
                self.error = format!("Sdílení selhalo: {e}");
            }
        }
    }

    fn lobby(&mut self, ui: &mut Ui, r: Rect) {
        let split = (r.width() * 0.40).round().clamp(338., 520.);
        let p = ui.painter().clone();
        p.rect_filled(r, 0, PANEL);
        self.home_list(ui, rect(0., 0., split, r.height()));
        let w = (r.width() - split - 90.).min(428.);
        let x = (r.width() + split - w) / 2.;
        let y = (r.center().y - 255.).max(20.);
        let (heading, subtitle) = if self.session.is_some() {
            ("Připojení", "Navazuji zabezpečené spojení.")
        } else if self.find.active {
            (
                "Najít místnost",
                "Ověření přes QUIC odhalí protistraně tvou IP adresu.",
            )
        } else if self.join {
            (
                "Připojit se",
                if crate::net::needs_password(&self.invite) {
                    "Soukromá místnost · pozvánka s heslem"
                } else if crate::net::public_title(&self.invite).is_some() {
                    "Veřejná místnost · vstup bez schválení"
                } else {
                    "Vlož pozvánku od někoho z místnosti."
                },
            )
        } else if self.find.public {
            (
                "Nová místnost",
                "LAN a DHT · Vstup bez schválení až pro 10 lidí.",
            )
        } else {
            (
                "Nová místnost",
                if self.access.enabled {
                    "Pro vstup je potřeba pozvánka a heslo."
                } else {
                    "Soukromou místnost otevře jen ten, kdo má pozvánku."
                },
            )
        };
        text(&p, x - 16., y + 14., heading, 29., TEXT);
        text(&p, x - 16., y + 49., subtitle, 15., SUB);
        if self.session.is_some() {
            p.rect_filled(rect(x - 16., y + 82., w + 32., 307.), 14, CARD);
            ui.place(
                rect(x, y + 128., w, 44.),
                Spinner::new().size(32.).color(MINT),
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
                TEXT,
            );
            if self.join && !self.nodes.status.is_empty() {
                let area = rect(x, y + 226., w, 76.);
                let lines = p.layout(self.nodes.status.clone(), FontId::proportional(14.), SUB, w);
                p.with_clip_rect(area).galley(area.min, lines, SUB);
                ui.allocate_rect(area, Sense::hover())
                    .on_hover_text(&self.nodes.status);
            }
            if button(ui, rect(x, y + 317., w, 46.), "Zrušit", None, FIELD, SUB) {
                self.leave_room();
            }
            return;
        }
        let tabs = rect(x - 16., y + 78., w + 32., 48.);
        panel(&p, tabs, 12, INPUT, BORDER);
        let rw = (tabs.width() - 8.) / 3.;
        for (i, label) in ["Vytvořit", "Pozvánka", "Najít"].into_iter().enumerate() {
            let active = if self.find.active {
                i == 2
            } else {
                i == usize::from(self.join)
            };
            if button(
                ui,
                rect(tabs.left() + 4. + rw * i as f32, tabs.top() + 4., rw, 40.),
                label,
                None,
                if active { SELECTED } else { INPUT },
                if active { MINT } else { SUB },
            ) {
                if active {
                    continue;
                }
                self.join = i != 0;
                self.find.active = i == 2;
                self.access = Default::default();
                self.find.public = false;
                self.find.title.clear();
                self.find.browser = None;
                self.error.clear();
            }
        }
        let bottom = if self.find.active {
            r.bottom() - 23.
        } else if self.join {
            y + 382.
        } else {
            y + 442.
        };
        p.rect_filled(
            rect(x - 16., y + 140., w + 32., bottom - y - 140.),
            14,
            CARD,
        );
        text(&p, x, y + 168., "Tvoje přezdívka", 15., TEXT);
        let name = field(
            ui,
            rect(x, y + 186., w, 44.),
            &mut self.name,
            "Přezdívka v místnosti",
            24,
            false,
        );
        if self.find.active {
            self.discovery(ui, x, y + 242., w, bottom - 16.);
            return;
        }
        let mut submit = name.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if self.join {
            text(
                &p,
                x,
                y + 257.,
                if self.invite.trim().is_empty() {
                    "Kód pozvánky"
                } else if crate::net::live_only(&self.invite) {
                    "Pozvánka · jen zprávy od připojení"
                } else {
                    "Pozvánka · včetně sdílené historie"
                },
                14.,
                TEXT,
            );
            let code = field(
                ui,
                rect(x, y + 275., w, 44.),
                &mut self.invite,
                "Vlož kód pozvánky…",
                crate::net::epoch::MAX_CODE,
                true,
            );
            if self.error.is_empty() && crate::net::needs_password(&self.invite) {
                let saved =
                    crate::net::remembered(&self.invite, &self.find.saved().entries).is_some();
                center(
                    &p,
                    pos2(x + w / 2., y + 463.),
                    if saved {
                        "Přístup je uložený na tomto zařízení."
                    } else {
                        "Po kliknutí na Připojit se zadej heslo."
                    },
                    13.,
                    MINT,
                );
            } else if self.error.is_empty()
                && let Some(title) = crate::net::public_title(&self.invite)
            {
                fit_text(
                    &p,
                    rect(x, y + 453., w, 22.),
                    &format!("Veřejná · {title}"),
                    14.,
                    MINT,
                );
            }
            if code.changed()
                && let Some(nick) = self.find.nickname(&self.invite)
            {
                self.name = nick;
            }
            if submit {
                code.request_focus();
            }
            submit = code.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        } else {
            text(&p, x, y + 257., "Název místnosti", 15., TEXT);
            text(
                &p,
                x + 131.,
                y + 257.,
                if self.find.public {
                    "veřejně viditelný"
                } else {
                    "volitelné"
                },
                13.,
                SUB,
            );
            let title = field(
                ui,
                rect(x, y + 275., w, 44.),
                &mut self.find.title,
                "Například Herní večery",
                24,
                false,
            );
            submit |= title.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let half = (w - 6.) / 2.;
            for (public, label, symbol) in [
                (false, "Soukromá", Icon::Shield),
                (true, "Veřejná", Icon::Network),
            ] {
                let active = self.find.public == public;
                let start = if public { x + half + 6. } else { x };
                if button(
                    ui,
                    rect(start, y + 326., half, 34.),
                    label,
                    Some(symbol),
                    if active { SELECTED } else { INPUT },
                    if active { MINT } else { SUB },
                ) {
                    if public {
                        self.access = Default::default();
                    }
                    self.find.public = public;
                    self.error.clear();
                }
            }
            let history_width = if self.find.public { w } else { w - 145. };
            if !self.find.public {
                settings_ui::switch_at(
                    ui,
                    rect(x + w - 120., y + 362., 120., 30.),
                    &mut self.access.enabled,
                    "Heslo",
                )
                .on_hover_text("Po vytvoření pozvánky bude při prvním vstupu potřeba i heslo.");
            }
            settings_ui::switch_at(ui,rect(x,y+362.,history_width,30.),&mut self.find.live_only,"Jen zprávy od připojení")
                .on_hover_text("Zapnutím vyloučíš starší zprávy a obrázky. Podepsaná metadata historie se synchronizují. Volbu nelze později změnit.");
        }
        let action = bottom + 14.;
        settings_ui::switch_at(ui,rect(x,bottom-45.,w,30.),&mut self.find.ephemeral,"Tuto návštěvu neukládat")
            .on_hover_text("Tato návštěva se neuloží ani neobnoví po restartu. Identita zůstane stejná a ostatní členové mohou mít své kopie.");
        if button(
            ui,
            rect(x - 16., action, w + 32., 48.),
            if self.join {
                "Připojit se"
            } else if self.access.enabled && !self.find.public {
                "Pokračovat k heslu"
            } else {
                "Vytvořit místnost"
            },
            Some(if self.join { Icon::Arrow } else { Icon::Plus }),
            MINT,
            INK,
        ) || submit
        {
            if !valid_name(&self.name) {
                self.error = "Nejdřív zadej svoje jméno.".into();
            } else if !self.join
                && self.find.public
                && !crate::net::valid_title(self.find.title.trim())
            {
                self.error = "Zadej veřejný název o délce 1 až 24 znaků.".into();
            } else if !self.join
                && !self.find.title.trim().is_empty()
                && !valid_name(&self.find.title)
            {
                self.error = "Zkontroluj název místnosti.".into();
            } else if self.join && self.invite.trim().is_empty() {
                self.error = "Vlož pozvánku do místnosti.".into();
            } else {
                self.error.clear();
                self.find.title = self.find.title.trim().to_owned();
                self.submit_room();
            }
        }
        self.password_dialog(ui.ctx());
        if self.error.is_empty() && !self.join {
            let note = if self.find.public && !self.find.live_only {
                "Kdokoli může vstoupit a číst celou historii včetně příloh."
            } else if self.find.live_only {
                "Noví členové neuvidí starší zprávy."
            } else {
                "Noví členové získají i historii chatu."
            };
            center(
                &p,
                pos2(x + w / 2., action + 67.),
                note,
                13.,
                if self.find.public && !self.find.live_only {
                    ROSE
                } else {
                    SUB
                },
            );
        }
        if !self.error.is_empty() {
            let msg = p.layout(self.error.clone(), FontId::proportional(14.), ROSE, w);
            let res = ui.allocate_rect(
                rect(x, action + 55., w, (r.bottom() - action - 57.).min(60.)),
                Sense::hover(),
            );
            p.with_clip_rect(res.rect).galley(res.rect.min, msg, ROSE);
            res.on_hover_text(&self.error);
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
    fn dialog(id: &str) -> Modal {
        Modal::new(Id::new(id)).frame(
            Frame::new()
                .inner_margin(22)
                .corner_radius(16)
                .fill(PANEL)
                .stroke(Stroke::new(1.0_f32, BORDER)),
        )
    }
    fn dialog_style(ui: &mut Ui) {
        settings_ui::style(ui);
        ui.spacing_mut().item_spacing.y = 7.;
        ui.style_mut()
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(20.));
    }
    fn options(ui: &mut Ui, title: &str, values: &[u32], selected: &mut u32, suffix: &str) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            ui.add_sized(
                [108., 30.],
                Label::new(RichText::new(title).color(SUB)).halign(Align::Min),
            );
            let width = if values.len() > 5 { 53. } else { 76. };
            ui.spacing_mut().button_padding.x = 3.;
            for &value in values {
                let active = value == *selected;
                let label = RichText::new(if value == 2160 {
                    "4K".into()
                } else {
                    format!("{value}{suffix}")
                })
                .size(14.)
                .color(if active { MINT } else { TEXT });
                let item = Button::new(label)
                    .corner_radius(8)
                    .fill(if active {
                        Color32::from_rgb(35, 68, 71)
                    } else {
                        FIELD
                    })
                    .stroke(Stroke::new(1.0_f32, if active { MINT } else { BORDER }));
                if ui.add_sized([width, 32.], item).clicked() {
                    *selected = value;
                }
            }
        });
    }

    fn quality_ui(ui: &mut Ui, q: &mut crate::video::Quality, native: Option<(u32, u32)>) -> bool {
        use crate::video::{MIN_HEIGHT, RATES, fit};
        let (w, h) = native.unwrap_or_default();
        let top = (h & !1).min(8192);
        let ready = top >= MIN_HEIGHT;
        let mut height = q.height.clamp(MIN_HEIGHT, top.max(MIN_HEIGHT)) & !1;
        ui.horizontal(|ui| {
            ui.add_sized(
                [105., 32.],
                Label::new(RichText::new("Rozlišení").color(SUB)).halign(Align::Min),
            );
            ui.spacing_mut().slider_width = 286.;
            if ui
                .add_enabled(
                    top > MIN_HEIGHT,
                    Slider::new(&mut height, MIN_HEIGHT..=top.max(MIN_HEIGHT))
                        .step_by(2.)
                        .suffix("p"),
                )
                .changed()
                && ready
            {
                q.height = height & !1;
            }
        });
        Self::options(ui, "FPS", &RATES, &mut q.fps, "");
        ui.horizontal(|ui| {
            ui.add_sized(
                [105., 32.],
                Label::new(RichText::new("Datový tok").color(SUB)).halign(Align::Min),
            );
            ui.spacing_mut().slider_width = 286.;
            let mut mbps = q.kbps as f32 / 1000.;
            if ui
                .add(
                    Slider::new(&mut mbps, 0.5..=100.)
                        .step_by(0.5)
                        .fixed_decimals(1)
                        .suffix(" Mb/s"),
                )
                .changed()
            {
                q.kbps = (mbps * 1000.).round() as u32;
            }
        });
        ui.horizontal(|ui| {
            use crate::video::Color;
            ui.add_sized(
                [105., 32.],
                Label::new(RichText::new("Barvy").color(SUB)).halign(Align::Min),
            );
            for mode in [Color::Sdr8, Color::Sdr10, Color::Hdr10] {
                ui.selectable_value(&mut q.color, mode, mode.label());
            }
        });
        let (out_w, out_h) = fit(w, h, q.height);
        let valid = Self::valid_output(out_w, out_h);
        ui.horizontal(|ui| {
            ui.add_sized(
                [105., 32.],
                Label::new(RichText::new("Výstup").color(SUB)).halign(Align::Min),
            );
            let label = if native.is_none() {
                "Vyber zdroj obrazu".into()
            } else if !ready {
                "Zvětši okno alespoň na výšku 1080 px.".into()
            } else if !valid {
                "Sniž rozlišení výstupu.".into()
            } else {
                format!("{out_w} × {out_h}  ·  AV1  ·  DirectX 12")
            };
            ui.label(RichText::new(label).color(if valid { MINT } else { SUB }));
        });
        ui.separator();
        settings_ui::switch(
            ui,
            &mut q.adaptive,
            "Přizpůsobit datový tok síti až do nastaveného limitu",
        );
        let hint = if q.color == crate::video::Color::Hdr10 {
            "Pro HDR zapni HDR ve Windows. Náhled je SDR. Příjemce uvidí HDR přes F11 na HDR displeji.".into()
        } else if q.color == crate::video::Color::Sdr10 {
            "Obě zařízení potřebují podporu 10bitového AV1. Společný režim se nastaví automaticky."
                .into()
        } else if native.is_some() {
            format!("Zdroj {w} × {h}  ·  Rozlišení po 2 px se zachováním poměru stran.")
        } else {
            "Rozsah posuvníku určí vybraný monitor nebo okno.".into()
        };
        ui.label(RichText::new(hint).color(SUB).size(13.));
        valid
    }

    fn picker(&mut self, ctx: &Context) {
        let quality = self.local.quality(self.quality);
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
                    let native = gallery.native();
                    let (w, h) = native.unwrap_or_default();
                    let (out_w, out_h) = crate::video::fit(w, h, quality.height);
                    let valid = Self::valid_output(out_w, out_h);
                    let mut actual = quality;
                    actual.height = out_h;
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(348.);
                            ui.label(
                                RichText::new(if valid {
                                    actual.label()
                                } else if native.is_none() {
                                    "Čekám na náhled…".into()
                                } else if h < 1080 {
                                    "Zvětši okno alespoň na výšku 1080 px.".into()
                                } else {
                                    "Sniž rozlišení výstupu.".into()
                                })
                                .color(if valid { TEXT } else { SUB })
                                .size(16.),
                            );
                            ui.label(
                                RichText::new(format!("AV1  ·  {}", quality.color.label()))
                                    .color(MINT),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            edit = ui.button("Kvalita videa").clicked();
                        });
                    });
                    ui.add_space(12.);
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized([148., 40.], Button::new("Zrušit").corner_radius(9))
                            .clicked()
                        {
                            self.confirm = false;
                        }
                        accept = ui
                            .add_enabled(
                                valid && gallery.selected().is_some(),
                                Button::new(RichText::new("Spustit sdílení").color(INK))
                                    .min_size(vec2(360., 40.))
                                    .corner_radius(9)
                                    .fill(MINT),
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
            if !source.target.valid() {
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

    fn refresh_updates(&mut self) {
        if !self.updating {
            let v = crate::updates::local_version();
            self.ready = v.as_ref().is_some_and(crate::updates::newer);
            self.update_status = v.map_or_else(
                || "Zatím nemáš uložený balíček.".into(),
                |v| format!("Ověřený balíček · {v}"),
            );
        }
    }
    fn updates_ui(&mut self, ui: &mut Ui) {
        settings_ui::card(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(122., 40.), Sense::hover());
                brand(ui.painter(), r.left(), r.center().y);
                ui.colored_label(MINT, format!("Verze {}", crate::updates::CURRENT));
            });
            if !self.update_status.is_empty() {
                ui.label(RichText::new(&self.update_status).color(TEXT));
            }
        });
        settings_ui::card(ui, |ui| {
            settings_ui::heading(ui, "Aktualizace od členů místnosti");
            settings_ui::hint(
                ui,
                "BitWave ověří podpis stažené aktualizace před instalací.",
            );
            ui.label(format!("Soubor {} přetáhni do okna BitWave. Ověřenou aktualizaci můžeš sdílet s ostatními.",crate::updates::PACKAGE));
            if self.room.members.len() > 1
                && ui
                    .add_enabled(!self.updating, Button::new("Vyhledat aktualizaci u členů"))
                    .clicked()
            {
                if self
                    .session
                    .as_ref()
                    .unwrap()
                    .tx
                    .try_send(Input::Fetch)
                    .is_ok()
                {
                    self.updating = true;
                    self.update_status = "Stahuji a ověřuji podpis…".into();
                } else {
                    self.update_status = "Přenos se nepodařilo spustit.".into();
                }
            }
        });
        if self.ready {
            ui.label("Instalace ukončí aktuální spojení a restartuje BitWave.");
            if ui.button("Nainstalovat a restartovat").clicked()
                && let Err(e) = crate::updates::install()
            {
                self.update_status = format!("{e:#}");
            }
        }
    }

    fn sync_call(&mut self) {
        self.send(Action::Call {
            listening: self.call.is_some(),
            mic: self.call.as_ref().is_some_and(Call::mic),
        });
    }
    fn end_call(&mut self) {
        self.call = None;
        self.sync_call();
        self.alerts.cue(alerts::Cue::Disconnect);
    }
    fn stop_share(&mut self) {
        self.sharing = None;
        self.requesting = false;
        self.send(Action::Share(false));
    }
    fn conversation(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        // Keep both sides of the conversation in view on wide monitors.
        let w = (r.width() - 48.).min(1080.);
        let x = r.center().x - w * 0.5;
        let bottom = r.bottom() - 24.;
        let extra = self.reply_bar(ui, rect(x, bottom - 91., w, 36.));
        let mut list = ui.new_child(UiBuilder::new().max_rect(rect(
            x,
            r.top(),
            w,
            (r.height() - 92. - extra).max(0.),
        )));
        if self.chat.is_empty() && list.max_rect().height() > 113. {
            let at = list.max_rect().center();
            p.circle_filled(at - vec2(0., 30.), 26., SELECTED);
            icon(&p, at - vec2(0., 30.), Icon::Chat, MINT);
            center(&p, at + vec2(0., 15.), "Tady začíná váš chat", 21., TEXT);
            if r.height() > 255. {
                center(
                    &p,
                    at + vec2(0., 43.),
                    if self.room.members.len() == 1 {
                        "Napiš první zprávu nebo zkopíruj pozvánku pro přátele."
                    } else {
                        "Napiš první zprávu nebo se připoj k hovoru."
                    },
                    14.,
                    SUB,
                );
            }
        } else if !self.chat.is_empty() {
            self.bubble_list(&mut list, w);
        }
        let composer = rect(x, bottom - 54., w, 60.);
        let input_id = ui.make_persistent_id("Napiš zprávu…");
        let editable = ui.is_enabled() && !self.social.open;
        if !editable {
            ui.memory_mut(|m| m.surrender_focus(input_id));
        }
        let focus = ui.memory(|m| m.has_focus(input_id));
        self.mention_keys(ui, input_id, focus);
        panel(&p, composer, 15, CARD, if focus { MINT } else { BORDER });
        let draft = field(
            ui,
            rect(x + 3., bottom - 48., w - 160., 48.),
            &mut self.draft,
            "Napiš zprávu…",
            CHAT_LIMIT,
            false,
        );
        self.mention_picker(ui, composer, &draft);
        self.typing_line(ui, composer);
        if editable && std::mem::take(&mut self.media.focus) {
            draft.request_focus();
            if std::mem::take(&mut self.media.system) && !crate::emoji::open() {
                self.error = "Pro panel emoji stiskni Win + tečka.".into();
            }
        }
        self.media_buttons(ui, x + w - 146., bottom - 44.);
        p.vline(
            x + w - 56.,
            bottom - 38.0..=bottom - 10.,
            Stroke::new(1_f32, BORDER),
        );
        let enter = editable && draft.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if button(
            ui,
            rect(x + w - 48., bottom - 44., 40., 40.),
            "",
            Some(Icon::Send),
            MINT,
            INK,
        ) || enter
        {
            if !self.draft.trim().is_empty()
                && match self.media.reply {
                    Some(id) => self.send_change(crate::net::archive::Change::Reply(
                        id,
                        self.draft.clone(),
                        None,
                    )),
                    None => self.send(Action::Chat(self.draft.clone())),
                }
            {
                self.media.reply = None;
                self.draft.clear();
            }
            draft.request_focus();
        }
        self.room_typing(&draft);
    }

    fn room_dialog_open(&self) -> bool {
        self.find.rooms.blocks_chat()
            || self.social.open
            || self.preferences.tab.is_some()
            || self.confirm
            || self.media.search.open
            || self.media.menu.is_some()
            || self.media.reaction.is_some()
            || self.media.preview_open()
    }

    // Raw key events can still reach a Ui underneath an egui modal.
    fn room_shortcuts_enabled(&self, ctx: &Context) -> bool {
        !self.room_dialog_open()
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && !Popup::is_any_open(ctx)
    }

    fn room_ui(&mut self, ui: &mut Ui, r: Rect, me: Peer) {
        let p = ui.painter().clone();
        let layout = room_layout::RoomLayout::new(
            r,
            self.hub.members_hidden,
            self.hub.sidebar.is_collapsed(),
        );
        let was_covered = self.hub.sidebar.drawer;
        if self.room_sidebar(ui, &layout) {
            self.add_room();
            return;
        }
        // Keep the footer and sidebar interactive. The key that dismisses the
        // drawer must not reach the chat on the same frame.
        if was_covered || self.hub.sidebar.drawer {
            ui.disable();
            ui.set_opacity(1.0); // The foreground area already shades the chat.
        }
        let close = layout.members.is_some_and(|panel| {
            let mut list = ui.new_child(UiBuilder::new().id_salt("members").max_rect(panel));
            self.members_panel(&mut list, panel, me)
        });
        let r = layout.main;
        let x = r.left() + 24.;
        let w = r.width() - 48.;
        let unread = self.alerts.unread > 0;
        let h = room_layout::Header::new(r, unread);
        p.rect_filled(r.with_max_y(r.top() + 72.), 0, PANEL);
        p.hline(r.x_range(), r.top() + 72., Stroke::new(1_f32, BORDER));
        let title = if self.find.title.is_empty() {
            "Společný chat"
        } else {
            &self.find.title
        };
        if !unread || h.unread != h.room_icon {
            p.rect_filled(h.room_icon, 12, SELECTED);
            icon(&p, h.room_icon.center(), Icon::Chat, MINT);
        }
        fit_text(&p, h.title, title, 19., TEXT);
        ui.allocate_rect(h.title, Sense::hover())
            .on_hover_text(title);
        if personal::gear(ui, h.gear, "header", title) {
            self.open_tab(Tab::Room);
        }
        self.security_indicator(ui, me, h.security);
        if unread {
            let count = self.alerts.unread;
            let hint = format!("Nepřečtené zprávy · {count}\nPřejít na první nepřečtenou zprávu");
            let jump = button_response(ui, h.unread, &rooms::unread_label(count), None, MINT, INK);
            jump.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &hint));
            if jump.on_hover_text(hint).clicked() {
                self.alerts.jump = true;
                self.expanded = false;
            }
        }
        let visible = layout.members.is_some();
        let toggle = button_response(
            ui,
            h.toggle,
            &self.room.members.len().to_string(),
            Some(Icon::Members),
            if visible { SELECTED } else { FIELD },
            if visible { MINT } else { TEXT },
        );
        let hint = if visible {
            "Skrýt členy"
        } else {
            "Zobrazit členy"
        };
        toggle.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), hint));
        if toggle.on_hover_text(hint).clicked() || close {
            let input = ui.make_persistent_id("Napiš zprávu…");
            if ui.memory(|m| m.has_focus(input)) {
                self.media.focus = true;
            }
            self.hub.members_hidden = visible;
            ui.ctx().request_repaint();
        }
        if !self.ticket.is_empty() {
            let copied = self
                .copied
                .filter(|(t, _)| t.elapsed() < Duration::from_secs(3));
            let done = copied.is_some();
            let label = if copied.is_some_and(|(_, no_tcp)| no_tcp) {
                "Kopie bez TCP uzlu"
            } else if done {
                "Zkopírováno"
            } else {
                "Kopírovat pozvánku"
            };
            let glyph = if done { Icon::Check } else { Icon::Copy };
            let compact = h.invite.width() <= 40.;
            let copy = button_response(
                ui,
                h.invite,
                if compact { "" } else { label },
                Some(glyph),
                SELECTED,
                MINT,
            );
            copy.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
            if compact {
                if done {
                    // In particular, keep the warning about a missing TCP relay visible.
                    copy.show_tooltip_text(label);
                } else {
                    copy.clone().on_hover_text(label);
                }
            }
            if copy.clicked() {
                let Some(session) = self.session.as_ref() else {
                    return;
                };
                let Ok(code) = session.invitation(&self.ticket) else {
                    self.error = "Pozvánku nelze připravit.".into();
                    return;
                };
                let no_tcp = self.nodes.discover()
                    && self.ticket.starts_with("oz5-")
                    && session.public_relays() == 0;
                if !self.endpoint.copy_invite(code) {
                    self.error = "Schránka není dostupná. Zkus pozvánku zkopírovat znovu.".into();
                    return;
                }
                self.copied = Some((Instant::now(), no_tcp));
            }
        }
        let settings = button_response(
            ui,
            h.settings,
            if h.settings.width() <= 40. {
                ""
            } else {
                "Nastavení"
            },
            Some(Icon::AppSettings),
            FIELD,
            TEXT,
        );
        settings.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), "Nastavení aplikace")
        });
        if settings.on_hover_text("Nastavení aplikace").clicked() {
            self.open_tab(Tab::Voice);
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
            if icon_button(ui, area, glyph, label, FIELD, TEXT) {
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
        let mut y = r.top() + 86.;
        let issue = self
            .active_mic()
            .then(|| *self.voice_settings.health.lock().unwrap());
        if let Some(message) = issue.and_then(crate::audio::MicIssue::message) {
            let alert = rect(x, y, w, 38.);
            panel(&p, alert, 9, FIELD, ROSE);
            icon(&p, pos2(x + 20., y + 19.), Icon::Mic, ROSE);
            fit_text(&p, rect(x + 39., y, w - 122., 38.), message, 13., ROSE);
            center(&p, pos2(alert.right() - 42., y + 19.), "Zvuk", 14., TEXT);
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
            panel(&p, alert, 9, FIELD, ROSE);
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
                let codec = format!(
                    "AV1 · {} · DX12{}",
                    actual.color.label(),
                    if actual != quality {
                        " · přizpůsobeno místnosti"
                    } else {
                        ""
                    }
                );
                format!(
                    "{codec}{}  ·  {}  ·  {}",
                    if self.room.sound { " + zvuk" } else { "" },
                    actual.label(),
                    self.source.title
                )
            } else if !crate::av1::available() {
                "Chybí hardwarové dekódování AV1 přes DirectX 12.".to_owned()
            } else if self
                .session
                .as_ref()
                .is_some_and(|s| s.metrics.snapshot().video_error)
            {
                "Nelze dekódovat AV1. Zkus SDR 8 bitů nebo nižší rozlišení.".to_owned()
            } else {
                match self.texture.as_ref().map(|t| t.color) {
                    Some(crate::video::Color::Hdr10) => {
                        format!("{name} · HDR 10 bitů · náhled SDR")
                    }
                    Some(crate::video::Color::Sdr10) => format!("{name} · SDR 10 bitů"),
                    _ => format!("{name} sdílí obrazovku"),
                }
            };
            let paused = mine
                && self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.metrics.video.suspended());
            let summary = if paused {
                "Čekám na diváky · snímání pokračuje"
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
                    282.
                } else if self.room.sound {
                    339. + pip_width + 8.
                } else {
                    201. + pip_width + 8.
                },
                36.,
            );
            let tint = if paused { IRIS } else { MINT };
            icon(&p, pos2(x + 10., y + 18.), Icon::Display, tint);
            fit_text(&p, caption.with_min_x(x + 29.), summary, 15., tint);
            ui.allocate_rect(caption, Sense::hover())
                .on_hover_text(&label);
            if mine
                && self.sharing.is_some()
                && button(
                    ui,
                    rect(x + w - 130., y, 130., 36.),
                    "Kvalita videa",
                    None,
                    FIELD,
                    TEXT,
                )
            {
                self.open_tab(Tab::Sharing);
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
                    FIELD,
                    TEXT,
                )
            {
                self.set_share_sound_muted(self.playback.is_some());
            }
            if !mine
                && button(
                    ui,
                    rect(x + w - 42., y, 42., 36.),
                    "",
                    Some(Icon::Expand),
                    FIELD,
                    TEXT,
                )
            {
                self.expanded = !self.expanded;
            }
            if mine {
                if button(
                    ui,
                    rect(x + w - 275., y, 137., 36.),
                    if self.view.hidden {
                        "Ukázat náhled"
                    } else {
                        "Skrýt náhled"
                    },
                    None,
                    FIELD,
                    TEXT,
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
                    FIELD,
                    TEXT,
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
                let h = if self.expanded {
                    r.bottom() - y - 22.
                } else if mine {
                    (r.height() * 0.32).min(310.).min(r.bottom() - y - 170.)
                } else {
                    (r.bottom() - y - 166.).min(w * 0.5625)
                }
                .max(40.);
                let area = rect(x, y, w, h);
                p.rect_filled(area, 10, Color32::BLACK);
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
                    panel(&p, area, 12, INPUT, BORDER);
                    let offset = if h > 112. {
                        let at = area.center() - vec2(0., 18.);
                        p.circle_filled(at, 22., SELECTED);
                        icon(&p, at, Icon::Display, MINT);
                        22.
                    } else {
                        0.
                    };
                    center(
                        &p,
                        area.center() + vec2(0., offset),
                        "Čekám na obraz…",
                        15.,
                        SUB,
                    );
                }
                if mine {
                    let tag = rect(x + 10., y + 10., 119., 26.);
                    p.rect_filled(tag, 7, FIELD);
                    center(&p, tag.center(), "Živý náhled", 13., MINT);
                }
                y += h + 10.;
            }
        }
        if !self.expanded {
            self.conversation(ui, r.with_min_y(y));
        }
        if self.confirm && self.preferences.tab.is_none() {
            self.picker(ui.ctx());
        }
        if !self.confirm && self.preferences.tab.is_none() {
            if self.media.search.open {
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
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        crate::first_frame();
        self.begin_desktop(ctx);
        if self.endpoint_frame(ctx) {
            self.close_pip();
            return;
        }
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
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
        self.was_minimized = minimized;
        let background = self.alerts.hidden || (minimized && !self.view.fullscreen);
        self.effects.frame(
            !background
                && !self
                    .local
                    .reduced_motion
                    .unwrap_or(self.alerts.prefs.reduced_motion),
        );
        self.media.moving = self.effects.moving;
        self.alerts.reading = !background && self.reading_chat();
        self.load_social();
        self.poll(ctx);
        self.sync_room_audio();
        self.media_controls();
        if background {
            self.show_pip(ctx);
            self.flush_reads(ctx);
            if self.alerts.hidden {
                self.close_tabs();
            }
            self.effects.preview = false;
            self.sync_drift(ctx);
            self.notices(ctx);
            return;
        }
        if let Some(path) = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .find(|p| crate::updates::is_package(p))
        }) {
            self.open_tab(Tab::Updates);
            self.update_status = match crate::updates::import(&path) {
                Ok(v) => format!("Podpis ověřen. Máš uloženou verzi {v}."),
                Err(e) => format!("{e:#}"),
            };
            self.ready = crate::updates::local_version().is_some_and(|v| crate::updates::newer(&v));
        } else if self.me.is_some()
            && self.preferences.tab.is_none()
            && !self.confirm
            && !self.social.open
            && !self.hub.sidebar.drawer
        {
            self.drop_attachment(ctx);
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(BG))
            .show(ctx, |ui| {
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
                    let panels = (self.hub.sidebar.collapsed, self.hub.members_hidden);
                    self.room_ui(ui, r, me);
                    if panels != (self.hub.sidebar.collapsed, self.hub.members_hidden) {
                        self.save_panel_layout();
                    }
                } else {
                    self.lobby(ui, r);
                }
            });
        self.notices(ctx);
        self.room_dialogs(ctx);
        self.show_pip(ctx);
        self.detached(ctx);
        if self.nodes.service.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        self.settings_window(ctx);
        self.social_ui(ctx);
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
            let ms = if busy || self.effects.transitioning() {
                16
            } else if self.drift_audible() && self.effects.moving {
                50
            } else {
                100
            };
            ctx.request_repaint_after(Duration::from_millis(ms));
        }
    }
}
