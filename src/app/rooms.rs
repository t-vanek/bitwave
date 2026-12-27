//! Local room preferences, quick switching, and portable encrypted snapshots.
use super::*;
use crate::net::{
    archive::backup,
    history::{Folders, History, Saved},
};
use std::sync::mpsc;
use zeroize::Zeroizing;

#[derive(Default)]
pub(super) struct Panel {
    pinned: bool,
    pub(super) nickname: String,
    pub(super) portrait: portraits::Editor,
    auto: bool,
    icon: String,
    pub(super) next: Option<Saved>,
    transfer: Option<Transfer>,
    filter: RoomFilter,
    folders: Option<FolderEditor>,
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
        ui.set_width(448.);
        ui.heading("Složky místností");
        settings_ui::hint(
            ui,
            "Složky vidíš jen na tomto zařízení. Každá místnost může být v jedné složce a zároveň mezi oblíbenými.",
        );
        if let Some(message) = saved.folders.error {
            ui.colored_label(ROSE, message);
            return ui.button("Zavřít").clicked();
        }
        settings_ui::card(ui, |ui| {
            ComboBox::from_id_salt("manage-folders")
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
            ui.add(
                TextEdit::singleline(&mut self.draft)
                    .hint_text("Název složky")
                    .desired_width(f32::INFINITY)
                    .char_limit(24)
                    .margin(Margin::symmetric(10, 7)),
            );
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
                    .add_enabled(
                        changed,
                        Button::new(RichText::new(label).color(INK)).fill(MINT),
                    )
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
                            .button(RichText::new("Zrušit složku").color(ROSE))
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
                        } else if ui.button("Zpět").clicked() {
                            self.confirm = false;
                        }
                    } else if ui.button("Zrušit složku…").clicked() {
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
                        ComboBox::from_id_salt(("room-folder", &entry.code))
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
        ui.button("Hotovo").clicked()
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
fn badge(e: &Saved) -> String {
    if e.icon.is_empty() {
        e.title.chars().take(1).collect::<String>().to_uppercase()
    } else {
        e.icon.clone()
    }
}
pub(super) fn unread_badge(ui: &Ui, right: f32, y: f32, count: u32) -> f32 {
    if count == 0 {
        return 0.;
    }
    let label = if count > 999 {
        "999+".to_owned()
    } else {
        count.to_string()
    };
    let width = (label.len() as f32 * 8. + 14.).max(24.);
    let r = rect(right - width, y - 11., width, 22.);
    ui.painter().rect_filled(r, 11, MINT);
    center(ui.painter(), r.center(), &label, 13., INK);
    ui.interact(r, ui.id().with("unread-count"), Sense::hover())
        .on_hover_text(format!("Nepřečtené zprávy · {count}"));
    width + 8.
}
impl BitWave {
    pub(super) fn enter_saved(&mut self, e: Saved) {
        if let Some(id) = self.hub.by_code(&e.code) {
            self.hub.select(id);
            return;
        }
        if crate::net::epoch::expired(&e.code) {
            self.find.active = true;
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
            self.error = "Zadej vpravo přezdívku a otevři místnost.".into();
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
        ui.add(
            TextEdit::singleline(&mut panel.nickname)
                .margin(Margin::symmetric(10, 7))
                .desired_width(400.)
                .char_limit(24),
        );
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
                    ui.colored_label(MINT, "Po uložení uvidí nové jméno všichni v místnosti.");
                }
            }
        }
        if self.find.ephemeral {
            ui.label("Profil se na tomto počítači neuloží. Ostatní mohou mít svou kopii.");
            return;
        }
        ui.horizontal(|ui| {
            ui.label("Ikona");
            ui.add(
                TextEdit::singleline(&mut panel.icon)
                    .desired_width(68.)
                    .char_limit(3)
                    .hint_text("ABC"),
            );
            for icon in ["★", "♫", "♥", "☀", "☕"] {
                if ui.button(icon).clicked() {
                    panel.icon = icon.into();
                }
            }
            ui.checkbox(&mut panel.pinned, "Oblíbená")
                .on_hover_text("Zobrazovat nahoře v seznamu a v liště pro rychlé přepnutí.");
        });
        settings_ui::switch(ui, &mut panel.auto, "Po restartu obnovit připojení")
            .on_hover_text("Platí pro tuto místnost i při startu do oznamovací oblasti. Volbou Opustit místnost ji z obnovy odebereš. Hovor ani sdílení se nespustí.");
        if self.find.public && panel.auto {
            ui.label("Po spuštění bude místnost opět viditelná v místní síti i v DHT.");
        }
    }
    pub(super) fn profile_changed(&mut self) -> bool {
        if self.find.rooms.nickname.trim() != self.name.trim()
            || self.find.rooms.portrait.change.is_some()
        {
            return true;
        }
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
    pub(super) fn home_list(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0, INPUT);
        p.vline(r.right(), r.y_range(), Stroke::new(1_f32, BORDER));
        brand(&p, 25., 40.);
        self.social_button(ui, rect(r.right() - 139., 23., 116., 34.));
        if r.width() >= 404.
            && button(
                ui,
                rect(r.right() - 241., 24., 94., 32.),
                concat!("v", env!("CARGO_PKG_VERSION")),
                None,
                FIELD,
                SUB,
            )
        {
            self.open_tab(Tab::Updates);
        }
        let w = r.width() - 44.;
        let end = r.bottom() - 124.;
        let saved = self.find.saved();
        let empty = saved.entries.is_empty() && saved.folders.names().next().is_none();
        if empty {
            hero(&p, rect(0., 74., r.width() - 1., end - 88.));
        } else {
            let mut filter = self.find.rooms.filter.clone();
            let mut picker = ui.new_child(UiBuilder::new().max_rect(rect(22., 121., w - 88., 28.)));
            picker.spacing_mut().interact_size.y = 28.;
            filter.picker(&mut picker, &self.find.saved().folders);
            self.find.rooms.filter.clone_from(&filter);
            if button(
                ui,
                rect(r.right() - 102., 121., 80., 28.),
                "Složky",
                None,
                FIELD,
                TEXT,
            ) {
                let selected = match &filter {
                    RoomFilter::Named(name) => Some(name.as_str()),
                    _ => None,
                };
                self.find.rooms.folders = Some(FolderEditor::select(selected));
            }
            let hub = &self.hub;
            let saved = self.find.saved();
            let entries: Vec<_> = saved
                .entries
                .iter()
                .filter(|s| filter.matches(s.pinned, || saved.folders.for_code(&s.code)))
                .collect();
            let count = entries.len();
            text(&p, 24., 103., "Moje místnosti", 22., TEXT);
            let badge_rect = rect(r.right() - 67., 90., 40., 26.);
            p.rect_filled(badge_rect, 8, SELECTED);
            center(&p, badge_rect.center(), &count.to_string(), 14., MINT);
            let area = rect(22., 155., w, end - 162.);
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
                            let hit = ui
                                .interact(
                                    row.with_max_x(row.right() - 123.),
                                    ui.id().with("enter"),
                                    Sense::click(),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand);
                            let p = ui.painter();
                            p.rect_filled(row, 10, if hit.hovered() { ACTION } else { CARD });
                            let at = pos2(row.left() + 28., row.center().y);
                            let tint = if e.pinned { MINT } else { IRIS };
                            let tile = Rect::from_center_size(at, vec2(38., 38.));
                            p.rect_filled(
                                tile,
                                12,
                                if e.pinned {
                                    SELECTED
                                } else {
                                    Color32::from_rgb(50, 47, 78)
                                },
                            );
                            center(
                                &p.with_clip_rect(tile.intersect(ui.clip_rect())),
                                at,
                                &badge(e),
                                16.,
                                tint,
                            );
                            let tag = e.tag();
                            let count = tag.map_or(0, |t| saved.reads.count(t));
                            let space = unread_badge(ui, row.right() - 126., row.center().y, count);
                            let name = rect(
                                row.left() + 58.,
                                row.top() + 10.,
                                (row.width() - 184. - space).max(10.),
                                21.,
                            );
                            fit_text(p, name, &e.title, 15., TEXT);
                            let online = tag.is_some_and(|tag| hub.by_tag(tag).is_some());
                            let room = crate::net::identity::room_id(&e.code);
                            let folder = room.and_then(|id| saved.folders.get(id));
                            let status = if room.is_some_and(|id| saved.resume.contains(id)) {
                                "Po spuštění"
                            } else if e.pinned {
                                "Oblíbená"
                            } else {
                                "Uložená"
                            };
                            let kind = if crate::net::epoch::expired(&e.code) {
                                "Jen historie"
                            } else if crate::net::protected(&e.code) {
                                "S heslem"
                            } else if crate::net::public_title(&e.code).is_some() {
                                "Veřejná"
                            } else {
                                "Soukromá"
                            };
                            let subtitle = if online {
                                format!("Připojeno · {kind}")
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
                                if online { MINT } else { SUB },
                            );
                            let mut hint = e.title.clone();
                            if let Some(name) = folder {
                                hint.push_str(&format!("\nSložka · {name}"));
                            }
                            hint.push_str("\nPravým tlačítkem změníš složku.");
                            let hit = hit.on_hover_text(hint);
                            hit.context_menu(|ui| {
                                ui.set_width(216.);
                                settings_ui::heading(ui, "Přesunout do složky");
                                ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                                    if let Some(name) = folder_choices(ui, &saved.folders, folder) {
                                        assign = Some((e.code.clone(), name));
                                        ui.close();
                                    }
                                });
                                if ui.button("Spravovat složky…").clicked() {
                                    edit = Some(FolderEditor::select(folder));
                                    ui.close();
                                }
                            });
                            if hit.clicked() {
                                open = Some(e.clone());
                            }
                            if ui
                                .put(
                                    rect(row.right() - 84., row.top() + 15., 34., 34.),
                                    Button::new(
                                        RichText::new(if e.pinned { "★" } else { "☆" })
                                            .size(20.)
                                            .color(if e.pinned { MINT } else { SUB }),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text(if e.pinned {
                                    "Odebrat z oblíbených"
                                } else {
                                    "Přidat k oblíbeným"
                                })
                                .clicked()
                            {
                                pin = Some(e.clone());
                            }
                            let gear = rect(row.right() - 122., row.top() + 15., 34., 34.);
                            if personal::gear(ui, gear, "home", &e.title) {
                                settings = Some(e.clone());
                            }
                            let backup = rect(row.right() - 44., row.top() + 15., 34., 34.);
                            ui.interact(backup, ui.id().with("backup-help"), Sense::hover())
                                .on_hover_text("Zálohovat místnost");
                            if button(ui, backup, "", Some(Icon::Storage), FIELD, SUB) {
                                transfer = Some(e.clone());
                            }
                        });
                        ui.add_space(4.);
                    }
                });
            if let Some((code, folder)) = assign
                && let Err(e) = saved.assign_folder(&code, folder.as_deref())
            {
                self.error = e.to_string();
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
        p.hline(22.0..=r.right() - 22., end, Stroke::new(1_f32, BORDER));
        if self.session.is_none()
            && button(
                ui,
                rect(22., end + 14., w, 40.),
                "Obnovit ze zálohy místnosti",
                Some(Icon::History),
                FIELD,
                TEXT,
            )
        {
            if self.hub.connected() {
                self.error = "Před obnovou zálohy opusť připojené místnosti.".into();
            } else {
                self.find.rooms.transfer = Some(Transfer::default());
            }
        }
        let running = self.nodes.service.as_ref().is_some_and(|s| s.active());
        let node = running || self.nodes.enabled;
        if button(
            ui,
            rect(22., end + 62., if node { (w - 8.) / 2. } else { w }, 40.),
            "Nastavení",
            Some(Icon::Settings),
            FIELD,
            TEXT,
        ) {
            self.open_tab(Tab::Voice);
        }
        if node
            && button(
                ui,
                rect(26. + w / 2., end + 62., (w - 8.) / 2., 40.),
                if running {
                    "Uzel běží"
                } else {
                    "Síť uzlů"
                },
                Some(Icon::Network),
                SELECTED,
                MINT,
            )
        {
            self.open_tab(Tab::Network);
        }
    }
    pub(super) fn pinned_strip(&mut self, ui: &mut Ui, area: Rect) {
        if self.find.ephemeral || area.height() < 1. {
            return;
        }
        let mut list = ui.new_child(UiBuilder::new().max_rect(area));
        list.set_clip_rect(area.intersect(ui.clip_rect()));
        let mut switch = None;
        let mut settings = None;
        ScrollArea::vertical()
            .id_salt("pinned")
            .auto_shrink([false, false])
            .show(&mut list, |ui| {
                let saved = self.find.saved();
                ui.spacing_mut().item_spacing.y = 8.;
                for e in saved.entries.iter().filter(|e| e.pinned) {
                    let selected = e.code == self.ticket;
                    let count = e.tag().map_or(0, |t| saved.reads.count(t));
                    let size = vec2(ui.available_width(), if count > 0 { 58. } else { 40. });
                    let (tile, _) = ui.allocate_exact_size(size, Sense::hover());
                    if !ui.is_rect_visible(tile) {
                        continue;
                    }
                    let gear = tile
                        .with_min_x(tile.right() - 22.)
                        .with_max_y(tile.top() + 40.);
                    let hit = ui
                        .interact(
                            tile.with_max_x(gear.left()),
                            ui.id().with(("pin", &e.code)),
                            Sense::click(),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(if count > 0 {
                            format!("{} · Nepřečtené zprávy · {count}", e.title)
                        } else {
                            e.title.clone()
                        });
                    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &e.title));
                    let bg = if selected {
                        SELECTED
                    } else if hit.hovered() {
                        ACTION
                    } else {
                        FIELD
                    };
                    panel(
                        ui.painter(),
                        tile,
                        10,
                        bg,
                        if hit.has_focus() { IRIS } else { bg },
                    );
                    let label = badge(e);
                    center(
                        ui.painter(),
                        hit.rect.with_max_y(gear.bottom()).center(),
                        &label,
                        if label.chars().count() > 2 { 11. } else { 15. },
                        if selected || count > 0 { MINT } else { TEXT },
                    );
                    if count > 0 {
                        let label = if count > 999 {
                            "999+".to_owned()
                        } else {
                            count.to_string()
                        };
                        center(
                            ui.painter(),
                            pos2(tile.center().x, tile.bottom() - 12.),
                            &label,
                            12.,
                            MINT,
                        );
                    }
                    if personal::gear(ui, gear, &e.code, &e.title) {
                        settings = Some(e.clone());
                    }
                    if hit.clicked() && !selected {
                        switch = Some(e.clone());
                    }
                }
            });
        if let Some(e) = settings {
            self.edit_saved(&e);
        }
        if let Some(e) = switch {
            self.find.rooms.next = Some(e);
        }
    }
    pub(super) fn room_dialogs(&mut self, ctx: &Context) {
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
                self.add_room();
                self.enter_saved(e);
            }
        }
        if let Some(mut t) = self.find.rooms.transfer.take() {
            let mut close = false;
            let modal=Self::dialog("room-backup").show(ctx,|ui|{
                Self::dialog_style(ui);
                ui.set_width(422.);
                let save=t.room.is_some();
                ui.heading(if let Some(e)=&t.room{format!("Záloha · {}",e.title)}else{"Obnovit místnost".into()});
                settings_ui::card(ui,|ui|{
                ui.label("Soubor .wrroom obsahuje přístup do místnosti i bez zadání jejího hesla, místní historii a uložené přílohy. Soukromé klíče zálohuj zvlášť v části Identita.");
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
                if !t.message.is_empty(){ui.colored_label(if t.done{MINT}else{ROSE},&t.message);}
                if !t.done{
                    ui.add(TextEdit::singleline(&mut *t.password).password(true).margin(Margin::symmetric(10,8)).desired_width(f32::INFINITY).hint_text("Heslo · alespoň 12 znaků").char_limit(256));
                    if save{ui.add(TextEdit::singleline(&mut *t.confirm).password(true).margin(Margin::symmetric(10,8)).desired_width(f32::INFINITY).hint_text("Zopakuj heslo").char_limit(256));}
                }
                ui.horizontal(|ui|{
                    close=ui.button("Zavřít").clicked();
                    if t.done && ui.button("Kopírovat otisk").clicked(){ui.ctx().copy_text(t.fingerprint.clone());}
                    let valid=t.password.chars().count()>=12 && (!save || t.password==t.confirm);
                    let check=!save && !t.done && ui.add_enabled(valid,Button::new("Ověřit bez přidání…")).clicked();
                    let go=!t.done && ui.add_enabled(valid,Button::new(RichText::new(if save{"Uložit zálohu…"}else{"Obnovit…"}).color(INK)).fill(MINT)).clicked();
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
