//! Local room preferences, quick switching, and portable encrypted snapshots.
use super::*;
mod exit;
mod menu;
pub(super) use exit::{Exit, exit_rows};
pub(super) use menu::favorite_label;
mod sidebar;
use crate::net::{
    archive::backup,
    history::{Folders, History, Saved},
};
pub(super) use sidebar::Sidebar;
use std::sync::mpsc;
use zeroize::Zeroizing;

pub(super) fn lobby_width(width: f32) -> f32 {
    (width * 0.38).round().clamp(338., 408.)
}

#[derive(Default)]
pub(super) struct Panel {
    pinned: bool,
    pub(super) nickname: String,
    pub(super) portrait: portraits::Editor,
    pub(super) temporary_icon: Option<std::sync::Arc<[u8]>>,
    auto: bool,
    icon: String,
    pub(super) next: Option<Saved>,
    pub(super) exit: Option<Exit>,
    transfer: Option<Transfer>,
    filter: RoomFilter,
    folders: Option<FolderEditor>,
    pub(super) adding: bool,
}

impl Panel {
    pub(super) fn blocks_chat(&self) -> bool {
        self.adding
            || self.next.is_some()
            || self.exit.is_some()
            || self.folders.is_some()
            || self.transfer.is_some()
    }
}

#[derive(Clone, Default, PartialEq, Eq, Hash)]
enum RoomFilter {
    #[default]
    All,
    Favorites,
    Unfiled,
    Named(String),
}

impl RoomFilter {
    fn label(&self) -> String {
        match self {
            Self::All => "Všechny místnosti".into(),
            Self::Favorites => "★ Oblíbené".into(),
            Self::Unfiled => "Bez složky".into(),
            Self::Named(name) => format!("Složka · {name}"),
        }
    }

    fn matches<'a>(&self, pinned: bool, folder: impl FnOnce() -> Option<&'a str>) -> bool {
        match self {
            Self::All => true,
            Self::Favorites => pinned,
            Self::Unfiled => folder().is_none(),
            Self::Named(name) => folder() == Some(name.as_str()),
        }
    }

    fn picker(&mut self, ui: &mut Ui, folders: &Folders) {
        if let Self::Named(name) = self
            && !folders.names().any(|n| n == name.as_str())
        {
            *self = Self::All;
        }
        ComboBox::from_id_salt("saved-filter")
            .width(ui.available_width())
            .selected_text(self.label())
            .truncate()
            .show_ui(ui, |ui| {
                for filter in [Self::All, Self::Favorites, Self::Unfiled]
                    .into_iter()
                    .chain(folders.names().map(|n| Self::Named(n.to_owned())))
                {
                    if ui
                        .selectable_label(*self == filter, filter.label())
                        .clicked()
                    {
                        *self = filter;
                    }
                }
            });
    }
}

#[derive(Default)]
struct FolderEditor {
    selected: Option<String>,
    draft: String,
    confirm: bool,
    error: String,
}

impl FolderEditor {
    fn select(name: Option<&str>) -> Self {
        Self {
            selected: name.map(str::to_owned),
            draft: name.unwrap_or_default().into(),
            ..Default::default()
        }
    }

    fn show(&mut self, ui: &mut Ui, saved: &mut History, filter: &mut RoomFilter) -> bool {
        BitWave::dialog_style(ui);
        settings_ui::control_style(ui);
        ui.set_width(448.);
        ui.heading("Složky místností");
        settings_ui::hint(
            ui,
            "Složky vidíš jen na tomto zařízení. Každá místnost může být v jedné složce a zároveň mezi oblíbenými.",
        );
        if let Some(message) = saved.folders.error {
            ui.colored_label(ROSE, message);
            return ui.action_button("Zavřít").clicked();
        }
        settings_ui::card(ui, |ui| {
            settings_ui::combo("manage-folders")
                .width(ui.available_width())
                .selected_text(self.selected.as_deref().unwrap_or("+ Nová složka"))
                .truncate()
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(self.selected.is_none(), "+ Nová složka")
                        .clicked()
                    {
                        *self = Self::default();
                    }
                    for name in saved.folders.names() {
                        if ui
                            .selectable_label(self.selected.as_deref() == Some(name), name)
                            .clicked()
                        {
                            *self = Self::select(Some(name));
                        }
                    }
                });
            ui.add(TextBox::new(&mut self.draft, 24).hint("Název složky"));
            ui.horizontal(|ui| {
                let old = self.selected.as_deref();
                let name = self.draft.trim();
                let label = if old.is_some() {
                    "Přejmenovat"
                } else {
                    "Vytvořit"
                };
                let changed = valid_name(name) && Some(name) != old;
                if ui
                    .add_enabled(changed, settings_ui::primary(label))
                    .clicked()
                {
                    match saved.folders.save_name(old, name) {
                        Ok(()) => {
                            if matches!(filter, RoomFilter::Named(n) if Some(n.as_str()) == old) {
                                *filter = RoomFilter::Named(name.into());
                            }
                            *self = Self::select(Some(name));
                        }
                        Err(e) => self.error = e.to_string(),
                    }
                } else if let Some(old) = old {
                    if self.confirm {
                        if ui
                            .action_button(RichText::new("Zrušit složku").color(ROSE))
                            .clicked()
                        {
                            match saved.folders.remove(old) {
                                Ok(()) => {
                                    if matches!(filter, RoomFilter::Named(n) if n.as_str() == old) {
                                        *filter = RoomFilter::All;
                                    }
                                    *self = Self::default();
                                }
                                Err(e) => self.error = e.to_string(),
                            }
                        } else if ui.action_button("Zpět").clicked() {
                            self.confirm = false;
                        }
                    } else if ui.action_button("Zrušit složku…").clicked() {
                        self.confirm = true;
                    }
                }
            });
            if self.confirm {
                settings_ui::hint(ui, "Místnosti i jejich historie zůstanou zachované.");
            }
        });
        settings_ui::heading(ui, "Zařazení místností");
        let mut change = None;
        ScrollArea::vertical()
            .id_salt("folder-rooms")
            .max_height(190.)
            .show(ui, |ui| {
                for entry in &saved.entries {
                    ui.horizontal(|ui| {
                        let label = if entry.pinned {
                            format!("★ {}", entry.title)
                        } else {
                            entry.title.clone()
                        };
                        ui.add_sized([210., 30.], Label::new(label).truncate().halign(Align::Min))
                            .on_hover_text(&entry.title);
                        let current = saved.folders.for_code(&entry.code);
                        settings_ui::combo(("room-folder", &entry.code))
                            .width(ui.available_width())
                            .selected_text(current.unwrap_or("Bez složky"))
                            .truncate()
                            .show_ui(ui, |ui| {
                                if let Some(name) = folder_choices(ui, &saved.folders, current) {
                                    change = Some((entry.code.clone(), name));
                                }
                            });
                    });
                }
            });
        if let Some((code, folder)) = change {
            self.error = saved
                .assign_folder(&code, folder.as_deref())
                .err()
                .map(|e| e.to_string())
                .unwrap_or_default();
        }
        if !self.error.is_empty() {
            ui.colored_label(ROSE, &self.error);
        }
        ui.action_button("Hotovo").clicked()
    }
}

fn folder_choices(ui: &mut Ui, folders: &Folders, current: Option<&str>) -> Option<Option<String>> {
    for folder in std::iter::once(None).chain(folders.names().map(Some)) {
        if ui
            .selectable_label(current == folder, folder.unwrap_or("Bez složky"))
            .clicked()
            && current != folder
        {
            return Some(folder.map(str::to_owned));
        }
    }
    None
}
#[derive(Default)]
struct Transfer {
    room: Option<Saved>,
    password: Zeroizing<String>,
    confirm: Zeroizing<String>,
    task: Option<mpsc::Receiver<anyhow::Result<backup::Receipt>>>,
    message: String,
    done: bool,
    checking: bool,
    fingerprint: String,
}
fn room_kind(e: &Saved) -> &'static str {
    if crate::net::epoch::expired(&e.code) {
        "Jen historie"
    } else if crate::net::protected(&e.code) {
        "S heslem"
    } else if crate::net::public_title(&e.code).is_some() {
        "Veřejná"
    } else {
        "Soukromá"
    }
}
fn badge(e: &Saved) -> String {
    if e.icon.is_empty() {
        e.title.chars().take(1).collect::<String>().to_uppercase()
    } else {
        e.icon.clone()
    }
}
pub(super) fn unread_label(count: u32) -> String {
    if count > 999 {
        "999+".into()
    } else {
        count.to_string()
    }
}

pub(super) fn unread_badge(ui: &Ui, right: f32, y: f32, count: u32) -> f32 {
    if count == 0 {
        return 0.;
    }
    let label = unread_label(count);
    let width = (label.len() as f32 * 8. + 14.).max(24.);
    let r = rect(right - width, y - 11., width, 22.);
    ui.painter().rect_filled(r, 11, swatch().accent);
    center(ui.painter(), r.center(), &label, 13., swatch().ink);
    ui.interact(r, ui.id().with("unread-count"), Sense::hover())
        .on_hover_text(format!("Nepřečtené zprávy · {count}"));
    width + 8.
}
impl BitWave {
    pub(super) fn backup_from_settings(&mut self, entry: Saved) {
        if self.session.is_none() && self.hub.by_code(&entry.code).is_none() {
            self.close_tabs();
            self.find.rooms.transfer = Some(Transfer {
                room: Some(entry),
                ..Default::default()
            });
        }
    }
    pub(super) fn enter_saved(&mut self, e: Saved) {
        if let Some(id) = self.hub.by_code(&e.code) {
            self.hub.select(id);
            return;
        }
        if crate::net::epoch::expired(&e.code) {
            if let Some(tag) = e.tag()
                && let Ok(chat) = media::Offline::open(e.title, &e.code, tag)
            {
                self.find.offline = Some(chat);
            } else {
                self.error = "Přístup je neplatný. Vyžádej si novou pozvánku.".into();
            }
            return;
        }
        if !self.find.ephemeral
            && let Some(nick) = &e.nickname
        {
            self.name.clone_from(nick);
        }
        if !valid_name(&self.name) {
            if let Some(tag) = e.tag() {
                self.home_saved_name(tag);
            } else {
                self.error = "Přístup je neplatný. Vyžádej si novou pozvánku.".into();
            }
            return;
        }
        self.connect_saved(e);
    }
    // Callers check access and choose the room nickname before launching.
    pub(super) fn connect_saved(&mut self, e: Saved) {
        self.error.clear();
        self.join = true;
        self.find.active = false;
        self.find.public = crate::net::public_title(&e.code).is_some();
        self.find.title = e.title;
        self.load_ambience(&e.code);
        self.find.browser = None;
        self.session = Some(Session::configured(
            self.name.trim().to_owned(),
            Some(e.code),
            None,
            self.nodes.fallback(),
            !self.find.ephemeral,
            crate::net::RoomOptions::Saved,
        ));
    }
    pub(super) fn prepare_badge(&mut self) {
        let saved = self
            .find
            .saved()
            .entries
            .iter()
            .find(|s| s.code == self.ticket)
            .cloned()
            .unwrap_or_default();
        let auto = self
            .effects
            .room_key
            .is_some_and(|id| self.find.saved().resume.contains(id));
        let panel = &mut self.find.rooms;
        panel.nickname = self.name.clone();
        panel.portrait = Default::default();
        panel.icon = saved.icon;
        panel.auto = auto;
        panel.pinned = saved.pinned;
    }
    pub(super) fn badge_settings(&mut self, ui: &mut Ui) {
        let panel = &mut self.find.rooms;
        let current = self
            .me
            .and_then(|id| self.room.members.get(&id))
            .and_then(|m| m.profile)
            .and_then(|k| self.media.names.avatar(&k));
        panel.portrait.ui(
            ui,
            &mut self.media.portraits,
            current,
            &panel.nickname,
            self.me.unwrap_or_default(),
        );
        ui.label("Moje přezdívka v této místnosti");
        ui.add(TextBox::new(&mut panel.nickname, 24));
        if !valid_name(&panel.nickname) {
            ui.colored_label(ROSE, "Zadej přezdívku o délce 1 až 24 znaků.");
        } else if panel.nickname.trim() != self.name.trim() {
            match self
                .me
                .and_then(|id| self.room.checked_name(id, &panel.nickname).err())
            {
                Some(reason) => {
                    ui.colored_label(ROSE, reason);
                }
                None => {
                    ui.colored_label(swatch().accent, "Přezdívka je dostupná.");
                }
            }
        }
        if self.find.ephemeral {
            ui.label("Po odchodu si toto zařízení profil pro příští návštěvu nezapamatuje. Ostatní si mohou ponechat kopii.");
        }
    }
    pub(super) fn local_badge(&mut self, ui: &mut Ui) {
        if self.find.ephemeral {
            return;
        }
        let panel = &mut self.find.rooms;
        ui.horizontal_wrapped(|ui| {
            ui.label("Značka")
                .on_hover_text("Použije se, když v části Můj vzhled nevybereš obrázek místnosti.");
            ui.add(TextBox::new(&mut panel.icon, 3).width(68.).hint("ABC"));
            for icon in ["★", "♫", "♥", "☀", "☕"] {
                if ui
                    .add(settings_ui::choice(icon, panel.icon == icon))
                    .clicked()
                {
                    panel.icon = icon.into();
                }
            }
            settings_ui::inline_switch(ui, &mut panel.pinned, "Oblíbená")
                .on_hover_text("Zobrazovat mezi oblíbenými a ve sbaleném panelu místností.");
        });
        settings_ui::switch(ui, &mut panel.auto, "Po restartu obnovit připojení")
            .on_hover_text("Platí pro tuto místnost i při startu do oznamovací oblasti. Volbou Opustit místnost ji z obnovy odebereš. Hovor ani sdílení se nespustí.");
        if self.find.public && panel.auto {
            ui.label("Po spuštění bude místnost opět viditelná v místní síti i v DHT.");
        }
    }
    pub(super) fn local_badge_changed(&mut self) -> bool {
        let Some(key) = self.effects.room_key else {
            return false;
        };
        let saved = self.find.saved();
        let auto = saved.resume.contains(key);
        let badge = saved
            .entries
            .iter()
            .find(|e| e.code == self.ticket)
            .map(|e| (e.pinned, e.icon.clone()))
            .unwrap_or_default();
        let panel = &self.find.rooms;
        auto != panel.auto || badge.0 != panel.pinned || badge.1 != panel.icon
    }
    pub(super) fn save_badge(&mut self) -> anyhow::Result<()> {
        let icon = self.find.rooms.icon.trim().to_owned();
        let pinned = self.find.rooms.pinned;
        let auto = self.find.rooms.auto;
        // Save the candidate only after all peers accept it (see BitWave::state).
        let nickname = self.name.trim().to_owned();
        self.find
            .saved()
            .preferences(&self.ticket, icon, pinned, Some(nickname))?;
        if let Some(id) = self.effects.room_key {
            let resume = &mut self.find.saved().resume;
            resume.enable(id, auto);
            if let Some(error) = &resume.error {
                anyhow::bail!("{error}");
            }
        }
        Ok(())
    }
    pub(super) fn people_rail(&mut self, ui: &mut Ui, r: Rect) {
        let c = swatch();
        let p = ui.painter();
        p.rect_filled(r, 0, if c.fluent { c.rail_bg } else { c.input });
        if !c.fluent {
            p.vline(r.right(), r.y_range(), Stroke::new(1_f32, c.border));
        }
        self.main_rail(ui, r, sidebar::Section::People);
    }

    fn main_rail(&mut self, ui: &mut Ui, r: Rect, current: sidebar::Section) {
        use sidebar::Section::*;
        let room = self
            .me
            .is_some_and(|id| self.room.members.contains_key(&id));
        let connecting = !room && self.session.is_some();
        let parked = self.hub.parked().last();
        let target = if room {
            Some(self.find.title.as_str())
        } else {
            parked.as_ref().map(|row| row.title)
        };
        let return_hint = match target {
            Some(name) if !name.is_empty() => format!("Vrátit se do místnosti · {name}"),
            _ => "Vrátit se do místnosti".into(),
        };
        let parked = parked.map(|row| row.id);
        let saved = self
            .find
            .history
            .as_ref()
            .is_some_and(|h| !h.entries.is_empty());
        for section in sidebar::Section::ORDER {
            let y = section.center_y(r, false, true);
            let hint = match section {
                Recent => "Rychlé hledání  ·  Ctrl + K",
                Rooms if room || parked.is_some() => &return_hint,
                Rooms if saved => "Hledat v místnostech",
                Rooms => "Přidat místnost",
                _ => section.label(),
            };
            let area = rect(r.left(), y - 19., 60., 38.);
            if section == current {
                ui.painter()
                    .rect_filled(rect(r.left(), y - 16., 4., 32.), 2, swatch().accent);
            }
            if connecting && matches!(section, Rooms | Recent) {
                continue;
            }
            if !section.rail_link(ui, area, self, current, hint, false) {
                continue;
            }
            match section {
                Home if connecting => self.leave_people(),
                Home => self.go_home(),
                Rooms if room => self.leave_people(),
                Rooms => {
                    if let Some(id) = parked {
                        self.hub.select(id);
                    } else if saved {
                        self.open_rooms_search();
                    } else {
                        self.show_add_room_menu();
                    }
                }
                People if current != People => self.open_people(),
                People => (),
                Transfers => self.open_downloads(),
                Recent => self.open_quick(),
                Preferences => self.open_app_settings(),
            }
        }
    }

    fn room_management(&mut self, ui: &mut Ui, area: Rect) {
        let hint = "Správa místností";
        let hit = sidebar::flat_action(ui, area, ui.id().with("room-management"), hint);
        icon(ui.painter(), area.center(), Icon::More, swatch().text);
        let hit = hit.on_hover_text(hint);
        context_menu::surface(ui, Popup::menu(&hit), 244., |ui| {
            if context_menu::item(ui, Icon::Edit, "Spravovat složky…") {
                self.find.rooms.folders = Some(FolderEditor::default());
                ui.close();
            }
            ui.separator();
            let connected = self.hub.connected() || self.session.is_some();
            let restore = ui
                .add_enabled_ui(!connected, |ui| {
                    context_menu::row(ui, Icon::Storage, "Obnovit místnost ze zálohy", false)
                })
                .inner;
            if connected {
                settings_ui::hint(ui, "Před obnovou opusť připojené místnosti.");
            } else if restore.clicked() {
                self.find.rooms.transfer = Some(Transfer::default());
                ui.close();
            }
        });
    }

    pub(super) fn social_button(&mut self, ui: &mut Ui, r: Rect) {
        if sidebar::Section::People.quick_link(ui, r, self) {
            self.open_people();
        }
    }

    fn home_toolbar(&mut self, ui: &mut Ui, r: Rect) {
        let top = r.top();
        if r.width() >= 382. {
            brand(ui.painter(), r.left() + 20., top + 40.);
        } else {
            brand_mark(ui.painter(), r.left() + 22., top + 40.);
        }
        self.social_button(ui, rect(r.right() - 200., top + 23., 184., 34.));
        let pending = self.pending_downloads();
        let downloads = rect(r.right() - 246., top + 23., 38., 34.);
        if icon_button(
            ui,
            downloads,
            Icon::Download,
            &format!("Stahování · Nedokončeno {pending}"),
            swatch().field,
            if pending > 0 {
                swatch().accent
            } else {
                swatch().text
            },
        ) {
            self.open_downloads();
        }
        if r.width() >= 499.
            && button(
                ui,
                rect(r.right() - 348., top + 24., 94., 32.),
                concat!("v", env!("CARGO_PKG_VERSION")),
                None,
                swatch().field,
                swatch().sub,
            )
        {
            self.open_tab(Tab::Updates);
        }
    }

    pub(super) fn home_list(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let fluent = swatch().fluent;
        let top = r.top();
        let (r, inset) = if fluent {
            self.room_surface(ui, r, fluent::Strip::List);
            self.main_rail(ui, r, sidebar::Section::Home);
            let sheet = r.with_min_x(r.left() + 60.);
            text(
                &p,
                sheet.left() + 14.,
                top + 32.,
                "Místnosti",
                22.,
                swatch().text,
            );
            self.room_management(ui, rect(sheet.right() - 52., top + 13., 38., 38.));
            (sheet, 14.)
        } else {
            p.rect_filled(r, 0, swatch().input);
            self.home_toolbar(ui, r);
            (r, 22.)
        };
        p.vline(r.right(), r.y_range(), Stroke::new(1_f32, swatch().border));
        let left = r.left() + inset;
        let w = r.width() - 2. * inset;
        let running = self.nodes.service.as_ref().is_some_and(|s| s.active());
        let node = running || self.nodes.enabled;
        let saved = self.find.saved();
        let empty = saved.entries.is_empty() && saved.folders.names().next().is_none();
        let first_restore = empty && self.session.is_none() && !self.hub.connected();
        let end = r.bottom()
            - if !fluent {
                124.
            } else {
                12. + if first_restore { 56. } else { 0. } + if node { 56. } else { 0. }
            };
        if empty {
            let art = rect(r.left(), top + 74., r.width() - 1., end - top - 88.);
            let moving = self.effects.moving && !self.room_dialog_open();
            if fluent {
                let at = art.center();
                welcome_wave(ui, at - vec2(0., 48.), moving);
                center(&p, at + vec2(0., 6.), "Na jedné vlně", 24., swatch().text);
                center(
                    &p,
                    at + vec2(0., 37.),
                    "Chat, hlas a sdílení obrazovky",
                    15.,
                    swatch().text,
                );
            } else {
                hero(&p, art, hover_phase(ui, "hero-wave", art, moving));
            }
        } else {
            let mut filter = self.find.rooms.filter.clone();
            let filter_y = top + if fluent { 68. } else { 121. };
            let mut picker =
                ui.new_child(UiBuilder::new().max_rect(rect(left, filter_y, w - 88., 28.)));
            picker.spacing_mut().interact_size.y = 28.;
            filter.picker(&mut picker, &self.find.saved().folders);
            self.find.rooms.filter.clone_from(&filter);
            if button(
                ui,
                rect(left + w - 80., filter_y, 80., 28.),
                "Složky",
                None,
                swatch().field,
                swatch().text,
            ) {
                let selected = match &filter {
                    RoomFilter::Named(name) => Some(name.as_str()),
                    _ => None,
                };
                self.find.rooms.folders = Some(FolderEditor::select(selected));
            }
            let hub = &self.hub;
            let icons = &self.media.room_icons;
            let saved = self.find.saved();
            let entries: Vec<_> = saved
                .entries
                .iter()
                .filter(|s| filter.matches(s.pinned, || saved.folders.for_code(&s.code)))
                .collect();
            let count = entries.len();
            let list_y = if fluent {
                text(
                    &p,
                    left,
                    top + 121.,
                    &format!("ULOŽENÉ   {count}"),
                    13.,
                    swatch().text,
                );
                top + 139.
            } else {
                text(
                    &p,
                    left + 2.,
                    top + 103.,
                    "Moje místnosti",
                    22.,
                    swatch().text,
                );
                let badge_rect = rect(r.right() - 67., top + 90., 40., 26.);
                p.rect_filled(badge_rect, 8, swatch().selected);
                center(
                    &p,
                    badge_rect.center(),
                    &count.to_string(),
                    14.,
                    swatch().accent,
                );
                top + 155.
            };
            let area = rect(left, list_y, w, end - list_y - 7.);
            let mut list = ui.new_child(UiBuilder::new().max_rect(area));
            list.set_clip_rect(area);
            if entries.is_empty() {
                let msg = match filter {
                    RoomFilter::Favorites => "Oblíbenou místnost označíš hvězdičkou.",
                    RoomFilter::Named(_) => "Místnosti přidáš přes tlačítko Složky.",
                    _ => "Žádné místnosti k zobrazení.",
                };
                settings_ui::hint(&mut list, msg);
            }
            let mut open = None;
            let mut settings = None;
            let mut transfer = None;
            let mut exit = None;
            let mut pin = None;
            let mut assign = None;
            let mut edit = None;
            ScrollArea::vertical()
                .id_salt(("saved-list", &filter))
                .show(&mut list, |ui| {
                    for e in entries
                        .iter()
                        .filter(|s| s.pinned)
                        .chain(entries.iter().filter(|s| !s.pinned))
                        .copied()
                    {
                        let (row, _) = ui.allocate_exact_size(vec2(w - 7., 64.), Sense::hover());
                        if !ui.is_rect_visible(row) {
                            continue;
                        }
                        ui.push_id(&e.code, |ui| {
                            let actions = if fluent { 102. } else { 123. };
                            let hit = ui
                                .interact(
                                    row.with_max_x(row.right() - actions),
                                    ui.id().with("enter"),
                                    Sense::click(),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand);
                            let p = &ui.painter().clone();
                            let tag = e.tag();
                            let parked =
                                tag.and_then(|tag| hub.parked().find(|room| room.tag == Some(tag)));
                            let online = parked.is_some();
                            let kind = room_kind(e);
                            let base = if menu::is_open(ui) {
                                swatch().selected
                            } else if fluent {
                                Color32::from_black_alpha(42)
                            } else {
                                swatch().card
                            };
                            let (fill, edge) =
                                controls::interaction(&hit, base, Color32::TRANSPARENT);
                            panel(p, row, 10, fill, edge);
                            controls::reveal(p, &hit, hit.rect);
                            let at =
                                pos2(row.left() + if fluent { 21. } else { 28. }, row.center().y);
                            let tint = if e.pinned || fluent && online {
                                swatch().accent
                            } else if fluent {
                                swatch().text
                            } else {
                                IRIS
                            };
                            let tile = Rect::from_center_size(
                                at,
                                Vec2::splat(if fluent { 32. } else { 38. }),
                            );
                            if !icons.draw_saved(ui, tile, Some(saved), Some(e)) {
                                if fluent && e.icon.is_empty() {
                                    sidebar::room_symbol(p, at, kind != "Veřejná", tint);
                                } else {
                                    p.rect_filled(
                                        tile,
                                        radius(12),
                                        if e.pinned || fluent {
                                            swatch().selected
                                        } else {
                                            Color32::from_rgb(50, 47, 78)
                                        },
                                    );
                                    center(
                                        &p.with_clip_rect(tile.intersect(ui.clip_rect())),
                                        at,
                                        &badge(e),
                                        if fluent && e.icon.chars().count() > 2 {
                                            12.
                                        } else {
                                            16.
                                        },
                                        tint,
                                    );
                                }
                            }
                            let count = parked.as_ref().map_or_else(
                                || tag.map_or(0, |t| saved.reads.count(t)),
                                |room| room.unread,
                            );
                            let right = row.right() - actions - 3.;
                            let space = unread_badge(ui, right, row.center().y, count);
                            let x = row.left() + if fluent { 42. } else { 58. };
                            let name = rect(x, row.top() + 10., (right - x - space).max(10.), 21.);
                            fit_text(p, name, &e.title, 15., swatch().text);
                            let room = crate::net::identity::room_id(&e.code);
                            let folder = room.and_then(|id| saved.folders.get(id));
                            let resume = room.is_some_and(|id| saved.resume.contains(id));
                            let status = if resume {
                                "Po spuštění"
                            } else if e.pinned {
                                "Oblíbená"
                            } else {
                                "Uložená"
                            };
                            let hot = hit.hovered() || hit.has_focus();
                            let subtitle = if hot {
                                if online {
                                    "Otevřít →"
                                } else if kind == "Jen historie" {
                                    "Zobrazit historii →"
                                } else {
                                    "Připojit se →"
                                }
                                .to_owned()
                            } else if let Some(room) = &parked {
                                home::room_status(room.room)
                            } else if fluent {
                                if name.width() < 130. {
                                    kind.to_owned()
                                } else if resume {
                                    format!("{kind} · {status}")
                                } else {
                                    e.nickname.as_ref().map_or_else(
                                        || kind.to_owned(),
                                        |n| format!("{kind} · {n}"),
                                    )
                                }
                            } else {
                                e.nickname.as_ref().map_or_else(
                                    || format!("{kind} · {status}"),
                                    |n| format!("{kind} · {n} · {status}"),
                                )
                            };
                            fit_text(
                                p,
                                name.translate(vec2(0., 22.)),
                                &subtitle,
                                13.,
                                if online || hot {
                                    swatch().accent
                                } else {
                                    swatch().sub
                                },
                            );
                            let mut hint = format!("{} · {kind}", e.title);
                            if let Some(nick) = &e.nickname {
                                hint.push_str(&format!("\nPřezdívka · {nick}"));
                            }
                            if resume {
                                hint.push_str("\nObnovit po spuštění");
                            }
                            if let Some(room) = &parked {
                                hint.push_str(&format!("\n{}", home::room_status(room.room)));
                            }
                            hit.widget_info(|| {
                                WidgetInfo::labeled(
                                    WidgetType::Button,
                                    ui.is_enabled(),
                                    format!("Otevřít · {}", e.title),
                                )
                            });
                            if let Some(name) = folder {
                                hint.push_str(&format!("\nSložka · {name}"));
                            }
                            hint.push_str("\nPravé tlačítko · Další možnosti");
                            let hit = hit.on_hover_text(hint);
                            if hit.clicked() {
                                open = Some(e.clone());
                            }
                            let favorite = menu::favorite_label(e.pinned);
                            let star = rect(
                                row.right() - if fluent { 68. } else { 84. },
                                row.top() + 15.,
                                34.,
                                34.,
                            );
                            let pin_hit =
                                sidebar::flat_action(ui, star, ui.id().with("star"), favorite);
                            let tint = if e.pinned || pin_hit.hovered() || pin_hit.has_focus() {
                                swatch().accent
                            } else {
                                swatch().sub
                            };
                            if fluent {
                                icon(p, star.center(), Icon::Star, tint);
                            } else {
                                center(
                                    p,
                                    star.center(),
                                    if e.pinned { "★" } else { "☆" },
                                    20.,
                                    tint,
                                );
                            }
                            if pin_hit.on_hover_text(favorite).clicked() {
                                pin = Some(e.clone());
                            }
                            let gear = rect(
                                row.right() - if fluent { 102. } else { 122. },
                                row.top() + 15.,
                                34.,
                                34.,
                            );
                            if personal::gear(ui, gear, "home", &e.title) {
                                settings = Some(e.clone());
                            }
                            let backup = rect(
                                row.right() - if fluent { 34. } else { 44. },
                                row.top() + 15.,
                                34.,
                                34.,
                            );
                            let menu = sidebar::flat_action(
                                ui,
                                backup,
                                ui.id().with("more"),
                                "Další možnosti",
                            );
                            for offset in [-6., 0., 6.] {
                                p.circle_filled(
                                    backup.center() + vec2(offset, 0.),
                                    1.65,
                                    if menu.hovered() || menu.has_focus() {
                                        swatch().accent
                                    } else {
                                        swatch().sub
                                    },
                                );
                            }
                            if let Some(choice) = menu::show(
                                ui,
                                row,
                                Some((e, saved)),
                                parked.as_ref(),
                                menu::Location::Home { more: &menu },
                            ) {
                                match choice {
                                    menu::Choice::Settings => settings = Some(e.clone()),
                                    menu::Choice::Exit(action) => exit = Some(action),
                                    menu::Choice::Favorite => pin = Some(e.clone()),
                                    menu::Choice::Move(name) => {
                                        assign = Some((e.code.clone(), name))
                                    }
                                    menu::Choice::Manage(editor) => edit = Some(editor),
                                    menu::Choice::Backup => transfer = Some(e.clone()),
                                    menu::Choice::Reorder(..) => {
                                        unreachable!("only the sidebar sorts favorites")
                                    }
                                }
                            }
                            menu.on_hover_text("Další možnosti");
                        });
                        ui.add_space(4.);
                    }
                });
            if let Some((code, folder)) = assign
                && let Err(e) = saved.assign_folder(&code, folder.as_deref())
            {
                self.error = e.to_string();
            }
            if let Some(exit) = exit {
                self.find.rooms.exit = Some(exit);
            }
            if let Some(e) = settings {
                self.edit_saved(&e);
            }
            if let Some(editor) = edit {
                self.find.rooms.folders = Some(editor);
            }
            if let Some(e) = pin
                && let Err(err) = self
                    .find
                    .saved()
                    .preferences(&e.code, e.icon, !e.pinned, e.nickname)
            {
                self.error = err.to_string();
            }
            if let Some(e) = open
                && self.session.is_none()
            {
                self.enter_saved(e);
            }
            if let Some(e) = transfer
                && self.session.is_none()
            {
                if self.hub.by_code(&e.code).is_some() {
                    self.error = "Před zálohováním opusť tuto místnost.".into();
                    return;
                }
                self.find.rooms.transfer = Some(Transfer {
                    room: Some(e),
                    ..Default::default()
                });
            }
        }
        if !fluent || first_restore || node {
            p.hline(left..=left + w, end, Stroke::new(1_f32, swatch().border));
        }
        if first_restore
            && button(
                ui,
                rect(left, end + 10., w, 40.),
                "Obnovit místnost ze zálohy",
                Some(Icon::History),
                Color32::TRANSPARENT,
                swatch().text,
            )
        {
            self.find.rooms.transfer = Some(Transfer::default());
        } else if !fluent && !first_restore {
            self.room_management(ui, rect(left, end + 14., 40., 40.));
        }
        if !fluent
            && button(
                ui,
                rect(left, end + 62., if node { (w - 8.) / 2. } else { w }, 40.),
                "Nastavení",
                Some(Icon::Settings),
                swatch().field,
                swatch().text,
            )
        {
            self.open_app_settings();
        }
        if node
            && button(
                ui,
                if fluent {
                    rect(left, r.bottom() - 58., w, 40.)
                } else {
                    rect(left + 4. + w / 2., end + 62., (w - 8.) / 2., 40.)
                },
                if running {
                    "Uzel běží"
                } else {
                    "Síť uzlů"
                },
                Some(Icon::Network),
                swatch().selected,
                swatch().accent,
            )
        {
            self.open_tab(Tab::Network);
        }
    }
    pub(super) fn room_dialogs(&mut self, ctx: &Context) {
        if let Some(exit) = self.find.rooms.exit.take() {
            self.room_exit_dialog(ctx, exit);
            return;
        }
        self.add_room_dialog(ctx);
        self.custom_dialog(ctx);
        if let Some(mut editor) = self.find.rooms.folders.take() {
            let mut filter = std::mem::take(&mut self.find.rooms.filter);
            let modal = Self::dialog("room-folders")
                .show(ctx, |ui| editor.show(ui, self.find.saved(), &mut filter));
            self.find.rooms.filter = filter;
            if !modal.inner && !modal.should_close() {
                self.find.rooms.folders = Some(editor);
            }
        }
        if let Some(e) = self.find.rooms.next.take() {
            if let Some(id) = self.hub.by_code(&e.code) {
                self.hub.select(id);
            } else if crate::net::identity::room_id(&e.code)
                != crate::net::identity::room_id(&self.ticket)
            {
                self.park_active_room();
                self.enter_saved(e);
            }
        }
        if let Some(mut t) = self.find.rooms.transfer.take() {
            let mut close = false;
            let modal=Self::dialog("room-backup").show(ctx,|ui|{
                Self::dialog_style(ui);
                settings_ui::control_style(ui);
                ui.set_width(422.);
                let save=t.room.is_some();
                ui.heading(if let Some(e)=&t.room{format!("Záloha · {}",e.title)}else{"Obnovit místnost".into()});
                settings_ui::card(ui,|ui|{
                ui.label("Záloha místnosti BitWave obsahuje přístup i bez zadání hesla místnosti, místní historii a uložené přílohy. Soukromé klíče zálohuj zvlášť v části Identita.");
                if save{ui.label("Před uložením proběhne zkušební obnova v dočasném profilu.");}else{ui.label("Zkušební obnova ověří zálohu v prázdném profilu bez přidání místnosti. Porovnej otisk s původním počítačem.");}
                });
                if let Some(rx)=&t.task{
                    match rx.try_recv(){
                        Ok(Ok(n))=>{
                            t.done=true;
                            let action=if save{"Záloha uložena a ověřena"}else if t.checking{"Obnova ověřena i po restartu. Místnost nebyla přidána"}else{"Místnost obnovena"};
                            t.message=format!("{action}.\n{} zpráv · {} událostí · {} trvalých skupin\nOtisk historie (SHA-256)\n{}",n.records,n.events,n.permanent,n.fingerprint);
                            t.fingerprint=n.fingerprint;
                            if !save && !t.checking{self.find.history=Some(History::load());self.find.browser=None;}
                        }
                        Ok(Err(e))=>t.message=format!("{e:#}"),
                        Err(mpsc::TryRecvError::Disconnected)=>t.message="Zpracování bylo přerušeno.".into(),
                        Err(mpsc::TryRecvError::Empty)=>{ui.spinner();ui.label("Ověřuji a zpracovávám archiv…");ctx.request_repaint_after(Duration::from_millis(100));return;}
                    }
                    t.task=None;
                }
                if !t.message.is_empty(){ui.colored_label(if t.done{swatch().accent}else{ROSE},&t.message);}
                if !t.done{
                    settings_ui::password(ui, &mut t.password, "Heslo zálohy", "Alespoň 12 znaků");
                    if save {
                        settings_ui::password(ui, &mut t.confirm, "Potvrzení hesla", "Zopakuj heslo");
                    }
                }
                ui.horizontal(|ui|{
                    close=ui.action_button("Zavřít").clicked();
                    if t.done && ui.action_button("Kopírovat otisk").clicked(){ui.ctx().copy_text(t.fingerprint.clone());}
                    let valid=t.password.chars().count()>=12 && (!save || t.password==t.confirm);
                    let check=!save && !t.done && ui.add_enabled(valid,controls::secondary("Ověřit bez přidání…")).clicked();
                    let go=!t.done && ui.add_enabled(valid,settings_ui::primary(if save{"Uložit zálohu…"}else{"Obnovit…"})).clicked();
                    if (go || check) && let Some(file)=identity::choose_file(if save{3}else{2}){
                        t.checking=check;
                        let password=std::mem::take(&mut t.password);
                        t.confirm=Default::default();
                        let room=t.room.clone();
                        let (tx,rx)=mpsc::channel();
                        t.task=Some(rx);
                        let label=if save {"Exportovat zálohu místnosti"} else if check {"Ověřit zálohu místnosti"} else {"Obnovit místnost ze zálohy"};
                        self.authorize(label,move|_|{
                            std::thread::spawn(move||{
                                let res=if let Some(e)=room {backup::export(&file,&password,e)}else if check{backup::verify(&file,&password)}else{backup::import(&file,&password,&mut History::load())};
                                let _=tx.send(res);
                            });
                        });
                    }
                });
            });
            if !close && (t.task.is_some() || !modal.should_close()) {
                self.find.rooms.transfer = Some(t);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fluent_lobby_keeps_navigation_and_invitation_reachable_at_minimum_size() {
        use eframe::egui::Event as InputEvent;
        let ctx = Context::default();
        let mut app = BitWave::default();
        app.find.history = Some(History::default());
        app.effects.aurora_phase = Some(1.);
        activate(Appearance::default());
        let frame = |app: &mut BitWave, events| {
            let input = RawInput {
                screen_rect: Some(rect(0., 0., 860., 590.)),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let r = ui.max_rect();
                    if app.social.open {
                        app.people_rail(ui, r.with_max_x(60.));
                    } else {
                        app.lobby(ui, r);
                    }
                    assert!(ui.min_rect().right() <= r.right() + 1.);
                    assert!(ui.min_rect().bottom() <= r.bottom() + 1.);
                });
            })
        };
        let first = frame(&mut app, vec![]);
        assert!(
            first
                .textures_delta
                .set
                .iter()
                .any(|(_, delta)| delta.image.size() == [208, 672])
        );
        let click = |app: &mut BitWave, pos: Pos2| {
            for pressed in [true, false] {
                let _ = frame(
                    app,
                    vec![
                        InputEvent::PointerMoved(pos),
                        InputEvent::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        click(&mut app, pos2(602., 220.));
        assert!(app.join && !app.find.active);
        app.find.rooms.filter = RoomFilter::Favorites;
        click(&mut app, pos2(30., 136.));
        assert!(app.social.open);
        frame(&mut app, vec![]);
        click(&mut app, pos2(30., 32.));
        assert!(!app.social.open && !app.join);
        assert!(matches!(app.find.rooms.filter, RoomFilter::Favorites));
        frame(&mut app, vec![]);
        click(&mut app, pos2(30., 136.));
        frame(&mut app, vec![]);
        click(&mut app, pos2(30., 454.));
        assert!(app.downloads_open && app.social.open && !app.join);
        activate(Appearance {
            scheme: Scheme::Emerald,
            ..Default::default()
        });
    }

    #[test]
    fn folder_editor_blocks_reading_and_room_shortcuts() {
        let ctx = Context::default();
        let mut app = BitWave::default();
        app.alerts.focused = true;
        app.media.at_end = true;
        assert!(app.reading_chat() && app.room_shortcuts_enabled(&ctx));
        app.find.rooms.folders = Some(FolderEditor::default());
        let msg = (1, [1; 32]);
        app.track_unread(msg);
        assert_eq!(app.media.unread, Some(msg));
        assert!(!app.chat_visible() && !app.room_shortcuts_enabled(&ctx));
        app.find.rooms.folders = None;
        assert!(app.reading_chat() && app.room_shortcuts_enabled(&ctx));
    }

    #[test]
    fn unread_badge_marks_overflow_only_above_the_limit() {
        assert_eq!(unread_label(999), "999");
        assert_eq!(unread_label(1000), "999+");
        assert_eq!(unread_label(u32::MAX), "999+");
    }

    #[test]
    fn folder_editor_fits_the_minimum_window_with_many_rooms() {
        let ctx = Context::default();
        let mut app = BitWave::default();
        let saved = app.find.saved();
        saved.folders.save_name(None, "Práce").unwrap();
        for i in 0..30 {
            saved.entries.push(Saved {
                title: format!("Pracovní místnost {i}"),
                code: i.to_string(),
                pinned: i == 0,
                ..Default::default()
            });
        }
        app.find.rooms.folders = Some(FolderEditor::select(Some("Práce")));
        let render = |app: &mut BitWave| {
            let input = RawInput {
                screen_rect: Some(rect(0., 0., 860., 590.)),
                ..Default::default()
            };
            ctx.run(input, |ctx| app.room_dialogs(ctx))
        };
        for _ in 0..3 {
            let _ = render(&mut app);
        }
        let output = render(&mut app);
        for expected in [
            "Složky místností",
            "Přejmenovat",
            "Zařazení místností",
            "Hotovo",
        ] {
            assert!(
                output.shapes.iter().any(|entry| {
                    matches!(&entry.shape, Shape::Text(t) if t.galley.text() == expected
                    && t.pos.y >= 0. && t.pos.y + t.galley.size().y <= 590.)
                }),
                "Chybí {expected}"
            );
        }
    }

    #[test]
    fn favorite_rooms_still_appear_in_their_folder() {
        let in_folder = RoomFilter::Named("Hry".into());
        for pinned in [false, true] {
            assert!(RoomFilter::All.matches(pinned, || None));
            assert_eq!(
                RoomFilter::Favorites.matches(pinned, || Some("Hry")),
                pinned
            );
            assert!(in_folder.matches(pinned, || Some("Hry")));
            assert!(!in_folder.matches(pinned, || Some("Jiná")));
            assert!(!in_folder.matches(pinned, || None));
            assert!(RoomFilter::Unfiled.matches(pinned, || None));
            assert!(!RoomFilter::Unfiled.matches(pinned, || Some("Hry")));
        }
    }
}
