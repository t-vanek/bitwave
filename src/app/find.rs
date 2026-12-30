use super::*;
use crate::net::{
    history::History,
    nearby::{self, Browser},
};

#[derive(Default)]
pub(super) struct Finder {
    pub(super) home: home::State,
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
    pub(super) fn local_changes(&self) -> bool {
        self.edit.trim() != self.title || self.forward == self.disable_forward
    }
    pub(super) fn copy_forward_setting(&mut self, old: &Self) {
        self.disable_forward = old.disable_forward;
    }
    pub fn after_leave(&mut self) -> Self {
        Self {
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
        let search_w = w - 291.;
        search_field(
            ui,
            rect(x, y + 1., search_w, 34.),
            &mut self.find.query,
            if search_w < 194. {
                "Hledat…"
            } else {
                "Hledat místnost…"
            },
            48,
            None,
        );
        for (i, (label, toggle)) in [
            ("Jen volné", &mut self.find.free_only),
            ("Dle odezvy", &mut self.find.fastest),
        ]
        .into_iter()
        .enumerate()
        {
            if button(
                ui,
                rect(x + search_w + 6. + i as f32 * 97., y + 1., 91., 34.),
                label,
                None,
                if *toggle {
                    swatch().selected
                } else {
                    swatch().field
                },
                if *toggle {
                    swatch().accent
                } else {
                    swatch().sub
                },
            ) {
                *toggle = !*toggle;
            }
        }
        if button(
            ui,
            rect(x + w - 91., y + 1., 91., 34.),
            "Obnovit",
            None,
            swatch().field,
            swatch().sub,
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
                (
                    summary(local),
                    if local.unreachable {
                        swatch().sub
                    } else {
                        swatch().accent
                    },
                )
            } else if entry.code.starts_with("oz4-") {
                ("Starší místnost".into(), swatch().sub)
            } else if let Some(n) = count {
                (
                    format!("Online · {n}/{}", crate::room::CAPACITY),
                    swatch().accent,
                )
            } else if snapshot.volunteers.contains(&tag) {
                ("Uzel bez ověření".into(), swatch().sub)
            } else if snapshot.nat.contains(&tag) {
                ("Čekám na ověření".into(), swatch().sub)
            } else if snapshot.known.contains_key(&tag) {
                ("Offline · lze otevřít".into(), swatch().sub)
            } else {
                ("Ověřuji dostupnost…".into(), swatch().sub)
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
                    swatch().sub
                } else if room.latency.is_some() {
                    swatch().accent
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
                r.3 == swatch().sub,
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
            panel(&p, area, 12, swatch().input, swatch().border);
            center(
                &p,
                area.center() - vec2(0., 13.),
                if filtered {
                    "Žádná shoda v načtených místnostech"
                } else {
                    "Hledám v místní síti a na internetu…"
                },
                16.,
                swatch().text,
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
                swatch().sub,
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
                    panel(&painter, r, 11, swatch().input, swatch().border);
                    painter.circle_filled(pos2(r.left() + 14., r.center().y), 4., color);
                    let actions = if saved.is_some() { 168. } else { 132. };
                    let offset = actions
                        + rooms::unread_badge(ui, r.right() - actions, r.center().y, unread);
                    let clipped =
                        painter.with_clip_rect(r.intersect(ui.clip_rect()).intersect(rect(
                            r.left(),
                            r.top(),
                            r.width() - offset,
                            r.height(),
                        )));
                    let title_box =
                        rect(r.left() + 26., r.top() + 7., r.width() - offset - 28., 22.);
                    fit_text(&clipped, title_box, &title, 15., swatch().text);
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
                        && icon_button(
                            ui,
                            history_rect,
                            Icon::History,
                            "Otevřít místní historii bez připojení",
                            if swatch().fluent {
                                Color32::TRANSPARENT
                            } else {
                                swatch().field
                            },
                            swatch().accent,
                        )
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
                        rect(r.right() - actions + 4., r.top() + 10., 86., 36.),
                        label,
                        None,
                        swatch().field,
                        if full { swatch().sub } else { swatch().accent },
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
                            self.find.home.name_error = true;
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
                        && icon_button(
                            ui,
                            rect(r.right() - 36., r.top() + 10., 30., 36.),
                            Icon::Close,
                            "Zapomenout místnost a smazat místní historii",
                            Color32::TRANSPARENT,
                            swatch().sub,
                        )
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
                swatch().field,
                swatch().accent,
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
                    if ui.action_button("Zrušit").clicked(){self.find.confirm_forget=None;}
                    if ui.action_button(RichText::new("Smazat místní kopii").color(ROSE)).clicked(){self.find.confirm_forget=None;remove=Some(tag);}
                });
            });
            if modal.should_close() {
                self.find.confirm_forget = None;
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
        let mut remember = !self.find.ephemeral;
        if settings_ui::switch_at(
            ui,
            rect(x, end + 4., if more { w - 104. } else { w }, 30.),
            &mut remember,
            "Zapamatovat místnost na tomto zařízení",
        )
        .on_hover_text("Po vypnutí se návštěva neuloží ani neobnoví po restartu.")
        .changed()
        {
            self.find.ephemeral = !remember;
        }
        if let Some(msg) = status {
            let galley = p.layout(msg.clone(), FontId::proportional(13.), ROSE, w);
            let area = rect(x, end + 32., w, 38.);
            p.with_clip_rect(area).galley(area.min, galley, ROSE);
            ui.allocate_rect(area, Sense::hover()).on_hover_text(msg);
        }
    }

    pub(super) fn show_offline_history(&mut self, ui: &Ui) {
        if let Some(mut chat) = self.find.offline.take() {
            let remember = !self.find.ephemeral;
            if !chat.show(ui.ctx(), &mut self.find.saved().reads, remember) {
                self.find.offline = Some(chat);
            }
        }
    }

    pub(super) fn prepare_room(&mut self) {
        self.prepare_personal();
        self.preferences.editor.studio.clear();
        if self.preferences.editor.detached.is_some() {
            return;
        }
        self.prepare_badge();
        self.find.edit = self.find.title.clone();
        self.find.forward = !self.find.disable_forward;
    }
    pub(super) fn room_access(&mut self, ui: &mut Ui) {
        settings_ui::card(ui, |ui| {
            settings_ui::heading(ui, "Kdo může vstoupit");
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
            settings_ui::heading(ui, "Co členové uvidí");
            if crate::net::live_only(&self.ticket) {
                ui.label("Jen zprávy od připojení. Starší texty ani přílohy se neposílají. Podpisy, otisky, typy událostí a vazby v grafu se synchronizují.");
            } else {
                ui.label("Každý nový člen může načíst celou dostupnou historii včetně příloh.");
            }
        });
        if std::mem::take(&mut self.preferences.access_jump) {
            ui.scroll_to_cursor(Some(Align::Min));
        }
        if let Some(me) = self.me {
            settings_ui::card(ui, |ui| self.security_details(ui, me));
        }
        self.access_options(ui);
    }
    pub(super) fn room_options(&mut self, ui: &mut Ui) {
        settings_ui::card(ui, |ui| {
            settings_ui::heading(ui, "Místnost v mém seznamu");
            let name = ui.label("Název");
            ui.add(TextBox::new(&mut self.find.edit, 24))
                .labelled_by(name.id);
            if !valid_name(&self.find.edit) {
                ui.colored_label(ROSE, "Zadej název místnosti o délce 1 až 24 znaků.");
            }
            self.local_badge(ui);
        });
        settings_ui::card(ui, |ui| {
            ui.collapsing("Připojení a přeposílání dat", |ui| {
                if self.ticket.starts_with("oz5-") {
                    ui.colored_label(
                        swatch().accent,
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
                    ui.label("Tato starší místnost může používat veřejný relay.");
                }
            });
        });
        if let Some(error) = &self.find.saved().resume.error {
            ui.colored_label(ROSE, error);
        }
        if self.find.saved().error.is_some() {
            ui.colored_label(ROSE, self.find.saved().error.as_deref().unwrap());
        }
    }
    pub(super) fn invalid_local_name(&self) -> bool {
        self.preferences.editor.detached.is_none()
            && self.find.local_changes()
            && !valid_name(&self.find.edit)
    }
    pub(super) fn room_actions(&mut self, ui: &mut Ui, dirty: bool) {
        if self.preferences.editor.section == personal::Section::Shared {
            self.studio_actions(ui);
            return;
        }
        let public_profile = self.preferences.editor.section == personal::Section::Badge;
        let enabled = if public_profile {
            !self.find.rooms.portrait.busy()
                && self.me.is_some_and(|id| {
                    self.room
                        .checked_name(id, &self.find.rooms.nickname)
                        .is_ok()
                })
        } else {
            !self.invalid_local_name()
        };
        if ui
            .add_enabled(
                dirty && enabled && !self.preferences.editor.image.busy(),
                settings_ui::primary(if public_profile {
                    "Zveřejnit"
                } else {
                    "Uložit"
                })
                .min_size(vec2(124., TEXT_BOX_HEIGHT)),
            )
            .clicked()
        {
            if public_profile {
                self.save_room_options();
            } else if self.save_local_settings() {
                self.preferences.nav.saved = Some(Instant::now());
            }
        }
        if ui
            .add_enabled(dirty, controls::secondary("Zahodit změny"))
            .clicked()
        {
            self.request_room_action(room_settings::Action::Reset);
        }
    }
    pub(super) fn save_local_settings(&mut self) -> bool {
        if self.invalid_local_name() {
            return false;
        }
        if let Err(e) = self
            .commit_personal()
            .and_then(|_| self.commit_local_room())
        {
            self.preferences.editor.error = Some(format!("{e} Zkontroluj uložené změny."));
            return false;
        }
        self.prepare_personal();
        true
    }
    pub(super) fn save_room_options(&mut self) {
        let result = match self.preferences.editor.section {
            personal::Section::Badge if self.preferences.editor.detached.is_none() => {
                self.commit_public_profile()
            }
            personal::Section::Shared | personal::Section::Access => return,
            _ => {
                if self.save_local_settings() {
                    self.close_tabs();
                }
                return;
            }
        };
        if let Err(e) = result {
            self.preferences.editor.error = Some(format!("{e} Zkontroluj uložené změny."));
            return;
        }
        self.close_tabs();
    }

    fn commit_local_room(&mut self) -> anyhow::Result<()> {
        if self.preferences.editor.detached.is_some()
            || (!self.find.local_changes() && !self.local_badge_changed())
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
        Ok(())
    }

    // Only the explicit name/avatar page may publish a profile update.
    pub(super) fn badge_dirty(&self) -> bool {
        self.find.rooms.portrait.busy()
            || self.find.rooms.portrait.change.is_some()
            || self.find.rooms.nickname.trim() != self.name.trim()
    }
    pub(super) fn commit_public_profile(&mut self) -> anyhow::Result<()> {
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
