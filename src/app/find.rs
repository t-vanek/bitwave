use super::*;
use crate::net::{
    history::History,
    nearby::{self, Browser},
};

#[derive(Default)]
pub(super) struct Finder {
    pub active: bool,
    query: String,
    free_only: bool,
    fastest: bool,
    requested: usize,
    pub public: bool,
    pub live_only: bool,
    pub title: String,
    pub dht_status: String,
    pub public_status: &'static str,
    pub nat_status: String,
    pub browser: Option<Browser>,
    pub ephemeral: bool,
    initialized: bool,
    pub(super) history: Option<History>,
    pub(super) rooms: rooms::Panel,
    pub(super) offline: Option<media::Offline>,
    confirm_forget: Option<nearby::Tag>,
    edit: String,
    disable_forward: bool,
    forward: bool,
}
impl Finder {
    pub(super) fn copy_forward_setting(&mut self, old: &Self) {
        self.disable_forward = old.disable_forward;
    }
    pub fn after_leave(&mut self) -> Self {
        Self {
            active: self.active,
            disable_forward: self.disable_forward,
            ephemeral: self.ephemeral,
            history: self.history.take(),
            ..Default::default()
        }
    }
    pub(super) fn saved(&mut self) -> &mut History {
        self.history.get_or_insert_with(History::load)
    }
    pub(super) fn nickname(&mut self, code: &str) -> Option<String> {
        if self.ephemeral {
            return None;
        }
        if crate::net::needs_password(code) {
            return crate::net::remembered(code, &self.saved().entries)?
                .nickname
                .clone();
        }
        let tag = nearby::room_tag(code.trim())?;
        self.saved()
            .entries
            .iter()
            .find(|e| e.tag() == Some(tag))?
            .nickname
            .clone()
    }
    fn restart(&mut self, volunteers: bool) {
        self.requested = 24;
        self.browser = None;
        self.browser = Some(Browser::configured(
            self.saved().entries.clone(),
            volunteers,
        ));
    }
}
impl BitWave {
    pub(super) fn on_connected(&mut self) {
        if self.find.initialized
            || self.ticket.is_empty()
            || (self.join
                && !self.ticket.starts_with("oz5-")
                && !self.room.members.values().any(|m| m.links > 0))
        {
            return;
        }
        self.find.initialized = true;
        if self.find.disable_forward
            && let Some(s) = &self.session
        {
            let _ = s.tx.try_send(Input::Forward(false));
        }
        let public_title = crate::net::public_title(&self.ticket);
        self.find.public = public_title.is_some();
        let Some(tag) = nearby::room_tag(&self.ticket) else {
            return;
        };
        if self.find.title.is_empty() {
            self.find.title = self
                .find
                .saved()
                .entries
                .iter()
                .find(|e| e.tag() == Some(tag))
                .map(|s| s.title.clone())
                .or(public_title)
                .unwrap_or_else(|| nearby::label(tag));
        }
        if !self.find.ephemeral {
            let title = self.find.title.clone();
            let history = self.find.saved();
            // Restored tabs already have up-to-date metadata. Avoid rewriting and
            // reordering the entire saved index as each session becomes ready.
            if !history.entries.iter().any(|e| {
                e.code == self.ticket
                    && e.title == title
                    && e.nickname.as_deref() == Some(self.name.trim())
            }) {
                history.remember(self.ticket.clone(), Some(title), Some(&self.name));
            }
            if let Some(id) = self.effects.room_key {
                history.resume.connected(id, !self.hub.background);
            }
            if let Some(error) = history.error.as_ref().or(history.resume.error.as_ref()) {
                self.error = error.clone();
            }
            self.resume_reading(tag);
        }
        self.prepare_badge();
    }

    pub(super) fn discovery(&mut self, ui: &mut Ui, x: f32, y: f32, w: f32, bottom: f32) {
        if self.find.browser.is_none() {
            self.find.restart(self.nodes.discover());
        }
        ui.ctx().request_repaint_after(Duration::from_millis(300));
        let snapshot = self.find.browser.as_ref().unwrap().snapshot();
        let p = ui.painter().clone();
        let search_w = w - 255.;
        field(
            ui,
            rect(x, y + 1., search_w, 34.),
            &mut self.find.query,
            "Hledat místnost…",
            48,
            false,
        );
        for (i, (label, toggle)) in [
            ("Volné", &mut self.find.free_only),
            ("Odezva", &mut self.find.fastest),
        ]
        .into_iter()
        .enumerate()
        {
            if button(
                ui,
                rect(x + search_w + 6. + i as f32 * 79., y + 1., 73., 34.),
                label,
                None,
                if *toggle { SELECTED } else { FIELD },
                if *toggle { MINT } else { SUB },
            ) {
                *toggle = !*toggle;
            }
        }
        if button(
            ui,
            rect(x + w - 91., y + 1., 91., 34.),
            "Obnovit",
            None,
            FIELD,
            SUB,
        ) {
            self.find.restart(self.nodes.discover());
        }
        let mut choices = Vec::new();
        let public_count = snapshot.rooms.len();
        let summary = |room: &nearby::Nearby| {
            let state = if let Some(ms) = room.latency {
                format!("{ms} ms")
            } else if room.unreachable {
                "Bez odezvy".into()
            } else if room.source() == "LAN" {
                "Online".into()
            } else {
                "Neověřeno".into()
            };
            format!(
                "{} · {}/{} · {state}",
                room.source(),
                room.count,
                crate::room::CAPACITY
            )
        };
        let mut rooms = snapshot.rooms;
        let index = self.find.saved();
        for entry in &index.entries {
            let Some(tag) = entry.tag() else { continue };
            let local = rooms.remove(&tag);
            let count = snapshot.known.get(&tag).copied().flatten();
            let retired = crate::net::epoch::expired(&entry.code);
            let kind = if retired {
                "Jen historie"
            } else if crate::net::protected(&entry.code) {
                "S heslem"
            } else if crate::net::public_title(&entry.code).is_some() {
                "Veřejná"
            } else {
                "Soukromá"
            };
            let (desc, color) = if retired {
                ("Neplatný přístup".into(), ROSE)
            } else if let Some(local) = &local {
                (summary(local), if local.unreachable { SUB } else { MINT })
            } else if entry.code.starts_with("oz4-") {
                ("Starší místnost".into(), SUB)
            } else if let Some(n) = count {
                (format!("Online · {n}/{}", crate::room::CAPACITY), MINT)
            } else if snapshot.volunteers.contains(&tag) {
                ("Uzel bez ověření".into(), SUB)
            } else if snapshot.nat.contains(&tag) {
                ("Čekám na ověření".into(), SUB)
            } else if snapshot.known.contains_key(&tag) {
                ("Offline · lze otevřít".into(), SUB)
            } else {
                ("Ověřuji dostupnost…".into(), SUB)
            };
            choices.push((
                tag,
                entry.title.clone(),
                format!("{kind} · {desc}"),
                color,
                index.reads.count(tag),
                Some(entry.code.clone()),
                local,
                count.is_some_and(|n| n >= crate::room::CAPACITY),
            ));
        }
        for (tag, room) in rooms {
            choices.push((
                tag,
                room.title().to_string(),
                format!(
                    "{} · {}",
                    summary(&room),
                    if room.live_only() {
                        "od vstupu"
                    } else {
                        "s historií"
                    }
                ),
                if room.unreachable {
                    SUB
                } else if room.latency.is_some() {
                    MINT
                } else {
                    IRIS
                },
                0,
                None,
                Some(room),
                false,
            ));
        }
        let query = self.find.query.trim().to_lowercase();
        choices.retain(|r| {
            let matches = r.1.to_lowercase().contains(&query)
                || r.6
                    .as_ref()
                    .is_some_and(|room| room.title().to_lowercase().contains(&query));
            matches
                && (!self.find.free_only
                    || r.6.as_ref().map_or(
                        !r.7 && snapshot.known.get(&r.0).is_some_and(Option::is_some),
                        |room| !room.unreachable && room.count < crate::room::CAPACITY,
                    ))
        });
        choices.sort_by_key(|r| {
            (
                r.3 == SUB,
                if self.find.fastest {
                    r.6.as_ref().and_then(|v| v.latency).unwrap_or(u64::MAX)
                } else {
                    0
                },
            )
        });
        let mut visible = Vec::new();
        let mut end_visible = false;
        let total = choices.len();
        let filtered = self.find.free_only || !query.is_empty();
        let status = if !self.error.is_empty() {
            Some(self.error.clone())
        } else {
            self.find
                .saved()
                .error
                .clone()
                .or_else(|| self.find.saved().resume.error.clone())
                .or_else(|| self.find.saved().reads.error.clone())
                .or(snapshot.error)
        };
        let end = bottom - if status.is_some() { 72. } else { 34. };
        let area = rect(x, y + 42., w, (end - y - 42.).max(60.));
        if choices.is_empty() {
            panel(&p, area, 12, INPUT, BORDER);
            center(
                &p,
                area.center() - vec2(0., 13.),
                if filtered {
                    "Žádná shoda v načtených místnostech"
                } else {
                    "Hledám v místní síti a DHT…"
                },
                16.,
                TEXT,
            );
            center(
                &p,
                area.center() + vec2(0., 14.),
                if filtered {
                    "Zkus jiný název nebo vypni filtr."
                } else {
                    "Soukromé místnosti otevřeš pozvánkou."
                },
                13.,
                SUB,
            );
        }
        let mut list = ui.new_child(UiBuilder::new().max_rect(area));
        let mut remove = None;
        ScrollArea::vertical()
            .id_salt("nearby")
            .show(&mut list, |ui| {
                ui.spacing_mut().item_spacing.y = 6.;
                for (i, (tag, title, desc, color, unread, saved, local, known_full)) in
                    choices.into_iter().enumerate()
                {
                    let (r, _) = ui.allocate_exact_size(vec2(w - 10., 56.), Sense::hover());
                    if !ui.clip_rect().intersects(r) {
                        continue;
                    }
                    if local.is_some() {
                        visible.push(tag);
                    }
                    end_visible = i + 3 >= total;
                    let ui = &mut ui.new_child(UiBuilder::new().id_salt(tag).max_rect(r));
                    let painter = ui.painter().clone();
                    panel(&painter, r, 11, INPUT, BORDER);
                    painter.circle_filled(pos2(r.left() + 14., r.center().y), 4., color);
                    let mut offset = if saved.is_some() { 168. } else { 132. };
                    offset += rooms::unread_badge(ui, r.right() - offset, r.center().y, unread);
                    let clipped =
                        painter.with_clip_rect(r.intersect(ui.clip_rect()).intersect(rect(
                            r.left(),
                            r.top(),
                            r.width() - offset,
                            r.height(),
                        )));
                    let title_box =
                        rect(r.left() + 26., r.top() + 7., r.width() - offset - 28., 22.);
                    fit_text(&clipped, title_box, &title, 15., TEXT);
                    fit_text(
                        &clipped,
                        title_box.translate(vec2(0., 20.)),
                        &desc,
                        12.,
                        color,
                    );
                    ui.interact(
                        title_box.expand2(vec2(0., 10.)),
                        ui.id().with("room-name"),
                        Sense::hover(),
                    )
                    .on_hover_text(format!("{title} · {desc}"));
                    let stored = saved.is_some();
                    let history_rect = rect(r.right() - 74., r.top() + 10., 34., 36.);
                    if let Some(code) = &saved
                        && button(ui, history_rect, "", Some(Icon::History), FIELD, MINT)
                    {
                        if let Some(id) = self.hub.by_tag(tag) {
                            self.hub.select(id);
                            continue;
                        }
                        match media::Offline::open(title.clone(), code, tag) {
                            Ok(chat) => self.find.offline = Some(chat),
                            Err(_) => self.error =
                                "Místní historii nelze načíst. Původní soubor zůstává zachovaný."
                                    .into(),
                        }
                    }
                    if stored {
                        ui.interact(history_rect, ui.id().with("read"), Sense::hover())
                            .on_hover_text("Otevřít místní historii bez připojení");
                    }
                    let online = self.hub.by_tag(tag);
                    let full =
                        online.is_none() && local.as_ref().map_or(known_full, nearby::Nearby::full);
                    let retired = saved.as_deref().is_some_and(crate::net::epoch::expired);
                    let label = if online.is_some() {
                        "Přejít"
                    } else if retired {
                        "Historie"
                    } else if full {
                        "Plno"
                    } else if saved.is_some() {
                        "Otevřít"
                    } else {
                        "Vstoupit"
                    };
                    if button(
                        ui,
                        rect(r.right() - offset + 4., r.top() + 10., 86., 36.),
                        label,
                        None,
                        FIELD,
                        if full { SUB } else { MINT },
                    ) && !full
                    {
                        if let Some(id) = self.hub.by_tag(tag) {
                            self.hub.select(id);
                            continue;
                        }
                        if retired && let Some(code) = saved.as_deref() {
                            match media::Offline::open(title.clone(), code, tag) {
                                Ok(chat) => self.find.offline = Some(chat),
                                Err(_) => self.error = "Nelze otevřít místní historii.".into(),
                            }
                            continue;
                        }
                        if let Some(nick) =
                            saved.as_deref().and_then(|code| self.find.nickname(code))
                        {
                            self.name = nick;
                        }
                        if !valid_name(&self.name) {
                            self.error = "Nejdřív zadej svoje jméno.".into();
                        } else {
                            self.error.clear();
                            self.join = true;
                            self.find.public = false;
                            self.find.title = title;

                            self.find.browser = None;
                            self.session = Some(Session::configured(
                                self.name.trim().to_owned(),
                                saved,
                                local,
                                self.nodes.fallback(),
                                !self.find.ephemeral,
                                crate::net::RoomOptions::Saved,
                            ));
                        }
                    }
                    if stored
                        && online.is_none()
                        && ui
                            .put(
                                rect(r.right() - 36., r.top() + 10., 30., 36.),
                                Button::new(RichText::new("×").size(21.).color(SUB)).frame(false),
                            )
                            .on_hover_text("Zapomenout místnost a smazat místní historii")
                            .clicked()
                    {
                        self.find.confirm_forget = Some(tag);
                    }
                }
            });
        self.find.requested = self.find.requested.max(24);
        let more = filtered
            || (end_visible && self.find.requested > 24 && public_count < self.find.requested);
        if more
            && button(
                ui,
                rect(x + w - 96., end + 3., 96., 30.),
                "Hledat dál",
                None,
                FIELD,
                MINT,
            )
            || !filtered && end_visible && public_count >= self.find.requested
        {
            self.find.requested += 24;
        }
        if let Some(browser) = &self.find.browser {
            browser.visible(visible, self.find.requested);
        }
        if let Some(tag) = self.find.confirm_forget {
            let modal=Self::dialog("forget-room").show(ui.ctx(),|ui|{
                Self::dialog_style(ui);
                ui.set_width(390.);
                ui.heading("Zapomenout místnost?");
                ui.label("Smažeš uloženou pozvánku a místní historii včetně obrázků. Identita zůstane uložená. Kopie ostatních členů zůstanou zachované.");
                ui.horizontal(|ui|{
                    if ui.button("Zrušit").clicked(){self.find.confirm_forget=None;}
                    if ui.button(RichText::new("Smazat místní kopii").color(ROSE)).clicked(){self.find.confirm_forget=None;remove=Some(tag);}
                });
            });
            if modal.should_close() {
                self.find.confirm_forget = None;
            }
        }
        if let Some(mut chat) = self.find.offline.take() {
            let remember = !self.find.ephemeral;
            if !chat.show(ui.ctx(), &mut self.find.saved().reads, remember) {
                self.find.offline = Some(chat);
            }
        }
        if let Some(tag) = remove {
            if self.hub.by_tag(tag).is_some() {
                self.error = "Nejdřív opusť připojenou místnost.".into();
                return;
            }
            if nearby::room_tag(&self.invite) == Some(tag) {
                self.invite.clear();
            }
            self.find.saved().forget(tag);
            self.find.restart(self.nodes.discover());
        }
        settings_ui::switch_at(
            ui,
            rect(x, end + 4., if more { w - 104. } else { w }, 30.),
            &mut self.find.ephemeral,
            "Tuto návštěvu neukládat",
        )
        .on_hover_text("Tato návštěva se neobnoví po restartu. Dostupnost starších zpráv závisí na nastavení místnosti.");
        if let Some(msg) = status {
            let galley = p.layout(msg.clone(), FontId::proportional(13.), ROSE, w);
            let area = rect(x, end + 32., w, 38.);
            p.with_clip_rect(area).galley(area.min, galley, ROSE);
            ui.allocate_rect(area, Sense::hover()).on_hover_text(msg);
        }
    }

    pub(super) fn room_settings(&mut self, ui: &mut Ui, area: Rect, remote: bool) {
        let kind = if self.find.public {
            "Veřejná"
        } else if crate::net::protected(&self.ticket) {
            "S heslem"
        } else {
            "Soukromá"
        };
        let hit = if remote {
            // The active room has no phone button while media is parked elsewhere.
            let voices = self.room.listener_count();
            let hit = button_response(ui, area, "", None, FIELD, TEXT);
            let label = format!("{kind} · Účastníci hovoru v otevřené místnosti · {voices}");
            hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &label));
            center(ui.painter(), area.center() - vec2(0., 8.), kind, 14., TEXT);
            center(
                ui.painter(),
                area.center() + vec2(0., 9.),
                &format!("Hovor · {voices}"),
                12.,
                if voices == 0 { SUB } else { MINT },
            );
            hit.on_hover_text(format!("{label}\nNastavení místnosti"))
        } else {
            button_response(
                ui,
                area,
                kind,
                Some(Icon::Settings),
                FIELD,
                if self.find.public { MINT } else { TEXT },
            )
            .on_hover_text("Nastavení místnosti")
        };
        if hit.clicked() {
            self.open_tab(Tab::Room);
        }
    }
    pub(super) fn prepare_room(&mut self) {
        self.prepare_personal();
        if self.preferences.editor.detached.is_some() {
            return;
        }
        self.prepare_badge();
        self.find.edit = self.find.title.clone();
        self.find.forward = !self.find.disable_forward;
    }
    pub(super) fn room_options(&mut self, ui: &mut Ui) {
        settings_ui::card(ui, |ui| {
            if let Some(title) = crate::net::public_title(&self.ticket) {
                settings_ui::heading(ui, "Veřejná místnost");
                ui.label(if self.find.public_status.is_empty() {
                    "Čekám na zveřejnění v DHT…"
                } else {
                    self.find.public_status
                });
                ui.label(format!("„{title}“ · LAN a internet přes DHT. Kdokoli může vstoupit bez schválení až do naplnění kapacity. Členové mohou vidět tvoji IP adresu."));
            } else if crate::net::protected(&self.ticket) {
                settings_ui::heading(ui, "Soukromá místnost s heslem");
                ui.label("Noví členové potřebují pozvánku i heslo. Tlačítko Kopírovat pozvánku zkopíruje pouze chráněný kód. Heslo předej zvlášť.");
                settings_ui::hint(
                    ui,
                    "Heslo se neukládá. Vlastník může vydat novou pozvánku a nastavit nové heslo.",
                );
            } else {
                settings_ui::heading(ui, "Soukromá místnost");
                ui.label("Vstup jen s pozvánkou. Místnost se nezobrazuje ve veřejném seznamu.");
            }
            if crate::net::live_only(&self.ticket) {
                ui.label("Jen zprávy od připojení. Starší texty ani přílohy se neposílají. Podpisy, otisky, typy událostí a vazby v grafu se synchronizují.");
            } else {
                ui.label("Každý nový člen může načíst celou dostupnou historii včetně příloh.");
            }
        });
        self.access_options(ui);
        settings_ui::card(ui, |ui| {
            settings_ui::heading(ui, "Můj profil a místnost");
            ui.label("Název pouze v mém seznamu");
            ui.add(
                TextEdit::singleline(&mut self.find.edit)
                    .margin(Margin::symmetric(10, 7))
                    .char_limit(24)
                    .desired_width(400.),
            );
            if !valid_name(&self.find.edit) {
                ui.colored_label(ROSE, "Zadej název místnosti o délce 1 až 24 znaků.");
            }
            self.badge_settings(ui);
        });
        settings_ui::card(ui, |ui| {
            ui.collapsing("Připojení a přeposílání dat", |ui| {
                if self.ticket.starts_with("oz5-") {
                    ui.colored_label(
                        MINT,
                        if self.nodes.enabled {
                            "P2P · síť uzlů povolena"
                        } else {
                            "P2P · bez veřejného relaye"
                        },
                    );
                    if self.nodes.enabled && self.room.members.len() == 1 {
                        ui.label(&self.nodes.status);
                    }
                    ui.label(&self.find.dht_status);
                    ui.label(&self.find.nat_status);
                    ui.separator();
                    settings_ui::switch(
                        ui,
                        &mut self.find.forward,
                        "Přeposílat data ostatních členů při výpadku přímé cesty",
                    );
                    ui.label(format!(
                        "Přeposláno v této místnosti   {:.2} MB   ·   limit 48 Mb/s",
                        self.room.forwarded_bytes as f64 / 1e6
                    ));
                    ui.label("Používá tvoje připojení. I po vypnutí můžeš využít pomoc ostatních.");
                    ui.separator();
                } else {
                    ui.label("Starší místnost oz4 může používat veřejný relay.");
                }
            });
            if let Some(me) = self.me {
                self.security_details(ui, me);
            }
        });
        if let Some(error) = &self.find.saved().resume.error {
            ui.colored_label(ROSE, error);
        }
        if self.find.saved().error.is_some() {
            ui.colored_label(ROSE, self.find.saved().error.as_deref().unwrap());
        }
    }
    pub(super) fn room_actions(&mut self, ui: &mut Ui) {
        let enabled = self.preferences.editor.detached.is_some()
            || !self.find.rooms.portrait.busy()
                && valid_name(&self.find.edit)
                && self.me.is_some_and(|id| {
                    self.room
                        .checked_name(id, &self.find.rooms.nickname)
                        .is_ok()
                });
        if ui
            .add_enabled(
                enabled,
                Button::new(RichText::new("Uložit").color(INK).size(15.))
                    .fill(MINT)
                    .corner_radius(9)
                    .min_size(vec2(124., 36.)),
            )
            .clicked()
        {
            self.save_room_options();
        }
        if ui.button("Zrušit změny").clicked() {
            self.prepare_room();
        }
    }
    pub(super) fn save_room_options(&mut self) {
        if let Err(e) = self.commit_personal() {
            self.preferences.editor.error = Some(format!("Nastavení se nepodařilo uložit. {e}"));
            return;
        }
        if let Err(e) = self.commit_room_profile() {
            self.preferences.editor.error = Some(format!("{e} Část změn už může být uložená."));
            return;
        }
        self.close_tabs();
    }

    fn commit_room_profile(&mut self) -> anyhow::Result<()> {
        if self.preferences.editor.detached.is_some()
            || (self.find.edit.trim() == self.find.title
                && self.find.forward != self.find.disable_forward
                && !self.profile_changed())
        {
            return Ok(());
        }
        if self.ticket.starts_with("oz5-")
            && self.find.forward == self.find.disable_forward
            && let Some(s) = &self.session
        {
            if s.tx.try_send(Input::Forward(self.find.forward)).is_err() {
                anyhow::bail!("Změnu přeposílání se nepodařilo odeslat.");
            }
            self.find.disable_forward = !self.find.forward;
        }
        let title = self.find.edit.trim().to_owned();
        if !self.find.ephemeral {
            let saved = self.find.saved();
            saved.remember(self.ticket.clone(), Some(title.clone()), None);
            if let Some(error) = &saved.error {
                anyhow::bail!("{error}");
            }
            self.save_badge()?;
        }
        self.find.title = title;
        if let Some(pixels) = &self.find.rooms.portrait.change {
            if !self
                .session
                .as_ref()
                .is_some_and(|s| s.tx.try_send(Input::Avatar(pixels.clone())).is_ok())
            {
                anyhow::bail!("Profilový obrázek se nepodařilo odeslat.");
            }
            self.find.rooms.portrait = Default::default();
        }
        let nick = self.find.rooms.nickname.trim();
        if nick != self.name.trim()
            && !self
                .session
                .as_ref()
                .is_some_and(|s| s.tx.try_send(Input::Rename(nick.to_owned())).is_ok())
        {
            anyhow::bail!("Změnu přezdívky se nepodařilo odeslat.");
        }
        Ok(())
    }
}
