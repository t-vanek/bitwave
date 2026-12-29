use super::*;
use crate::net::archive::{Change, Hash};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq, Default, std::hash::Hash)]
pub(super) enum Tab {
    #[default]
    Emoji,
    Browse(Kind),
    Favorites,
    Settings,
}

struct Tile {
    item: Item,
    image: Option<Load<Rendered>>,
}

struct Gallery {
    client: Client,
    tiles: Vec<Tile>,
    more: bool,
}

impl Gallery {
    fn new(client: Client, page: Results) -> Self {
        Self {
            client,
            tiles: page
                .items
                .into_iter()
                .map(|item| Tile { item, image: None })
                .collect(),
            more: page.more,
        }
    }

    fn poll(&mut self, ctx: &Context) {
        let mut pending = 0;
        for tile in &mut self.tiles {
            if let Some(load) = &mut tile.image {
                load.poll();
                if matches!(load, Load::Pending(..)) {
                    pending += 1;
                }
            }
        }
        // Do not queue more work when the picker closes or changes pages.
        let slots = 5usize.saturating_sub(ACTIVE.load(Ordering::Relaxed));
        if slots == 0 && self.tiles.iter().any(|tile| tile.image.is_none()) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        for tile in self
            .tiles
            .iter_mut()
            .filter(|t| t.image.is_none())
            .take(2usize.saturating_sub(pending).min(slots))
        {
            let client = self.client.clone();
            let item = tile.item.clone();
            tile.image = Some(Load::start(ctx, move |_| download(&client, &item, true)));
        }
    }

    fn grid(&mut self, ui: &mut Ui) -> Option<Item> {
        self.poll(ui.ctx());
        if self.tiles.is_empty() {
            ui.label("Žádné výsledky. Zkus jiné slovo.");
        }
        let mut selected = None;
        let columns = if ui.available_width() >= 484. { 4 } else { 2 };
        let gap = ui.spacing().item_spacing.x;
        let w = (ui.available_width() + gap) / columns as f32 - gap;
        for row in self.tiles.chunks_mut(columns) {
            ui.horizontal_top(|ui| {
                for tile in row {
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        let (r, hit) = ui.allocate_exact_size(vec2(w, 96.), Sense::click());
                        let item = &tile.item;
                        let hot = hit.hovered() || hit.has_focus();
                        panel(
                            ui.painter(),
                            r,
                            8,
                            swatch().bg,
                            if hot {
                                swatch().accent
                            } else {
                                swatch().border
                            },
                        );
                        match &mut tile.image {
                            Some(Load::Done(image)) => {
                                image.paint(ui, r.shrink(3.));
                            }
                            Some(Load::Error(_)) => {
                                center(ui.painter(), r.center(), "Bez náhledu", 13., swatch().sub);
                            }
                            _ => {
                                center(ui.painter(), r.center(), "Načítám…", 13., swatch().sub);
                            }
                        }
                        hit.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &item.title)
                        });
                        if hit
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(&item.title)
                            .clicked()
                        {
                            selected = Some(item.clone());
                        }
                        let title = if item.attribution.is_empty() {
                            &item.title
                        } else {
                            &item.attribution
                        };
                        ui.add(
                            Label::new(RichText::new(title).size(12.).color(swatch().sub))
                                .truncate(),
                        )
                        .on_hover_text(title);
                    });
                }
            });
        }
        selected
    }
}

struct Selection {
    id: MediaId,
    player: Load<Player>,
    reply: Option<Hash>,
}

pub(super) struct Picker {
    tab: Tab,
    store: Result<Store, String>,
    temporary: bool,
    enabled: bool,
    query: String,
    search: String,
    page: u32,
    results: Option<Load<Gallery>>,
    selected: Option<Selection>,
    notice: String,
    error: String,
}

impl Picker {
    fn new(tab: Tab, temporary: bool) -> Self {
        let mut store = Store::load();
        if temporary && let Ok(store) = &mut store {
            store.favorites.clear();
        }
        let enabled = store.as_ref().is_ok_and(|s| s.enabled);
        Self {
            tab,
            store,
            temporary,
            enabled,
            query: String::new(),
            search: String::new(),
            page: 1,
            results: None,
            selected: None,
            notice: String::new(),
            error: String::new(),
        }
    }

    fn key(&self) -> Result<&'static str, String> {
        self.store.as_ref().map_err(Clone::clone)?.api_key()
    }

    fn load(&mut self, ctx: &Context, page: u32) {
        let Tab::Browse(kind) = self.tab else { return };
        self.error.clear();
        self.page = page;
        let query = self.search.clone();
        self.results = Some(match self.key() {
            Ok(key) => Load::start(ctx, move |_| {
                let client = Client::new(key)?;
                let page = client.list(kind, &query, page)?;
                Ok(Gallery::new(client, page))
            }),
            Err(message) => Load::Error(message),
        });
    }

    fn switch(&mut self, ctx: &Context, tab: Tab) {
        self.tab = tab;
        self.page = 1;
        self.results = None;
        self.error.clear();
        self.notice.clear();
        self.enabled = self.store.as_ref().is_ok_and(|s| s.enabled);
        if let Tab::Browse(_) = tab {
            self.search = self.query.trim().to_owned();
            self.load(ctx, 1);
        }
    }

    fn update(&mut self, edit: impl FnOnce(&mut Store) -> Result<(), String>) -> bool {
        self.error.clear();
        self.notice.clear();
        let result = self.store.clone().and_then(|mut s| {
            edit(&mut s)?;
            if !self.temporary {
                s.save()?;
            }
            Ok(s)
        });
        match result {
            Ok(s) => {
                self.store = Ok(s);
                true
            }
            Err(e) => {
                self.error = e;
                false
            }
        }
    }

    fn settings(&mut self, ui: &mut Ui, app: &mut BitWave) {
        settings_ui::heading(ui, "Nastavení KLIPY");
        settings_ui::hint(
            ui,
            "Dotazy a načítání obrázků směřují přímo na KLIPY. Ostatním členům se posílá jen označení položky a tvůj popisek.",
        );
        if let Err(e) = &self.store {
            ui.colored_label(ROSE, e);
            return;
        }
        if self.temporary {
            ui.label("V dočasné místnosti nelze měnit nastavení ani oblíbené položky.");
            return;
        }
        settings_ui::switch(ui, &mut self.enabled, "Povolit online obsah KLIPY");
        settings_ui::hint(
            ui,
            "Přijaté obrázky se načtou, až když v chatu vybereš Načíst z KLIPY.",
        );
        if ui.button("Uložit nastavení").clicked() {
            let enabled = self.enabled;
            if self.update(|store| {
                store.enabled = enabled;
                Ok(())
            }) {
                app.media.online.card = None;
                self.notice = "Nastavení KLIPY bylo uloženo.".into();
            }
        }
    }

    fn preview(&mut self, ctx: &Context, item: Option<Item>, id: MediaId, reply: Option<Hash>) {
        self.error.clear();
        let player = Player::request(ctx, self.key(), id.clone(), item);
        self.selected = Some(Selection { id, player, reply });
    }

    fn browse(&mut self, ui: &mut Ui, reply: Option<Hash>) {
        if !matches!(self.results, Some(Load::Done(_)))
            && let Err(e) = self.key()
        {
            ui.label(e);
            return;
        }
        let mut search = false;
        ui.horizontal(|ui| {
            let input = ui.add(
                TextEdit::singleline(&mut self.query)
                    .hint_text("Search KLIPY")
                    .char_limit(128)
                    .desired_width((ui.available_width() - 192.).max(60.)),
            );
            search = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            search |= ui.button("Hledat").clicked();
            if ui.button("Populární").clicked() {
                self.query.clear();
                search = true;
            }
        });
        if search {
            self.search = self.query.trim().to_string();
            self.load(ui.ctx(), 1);
        }
        let mut more = false;
        let mut selected = None;
        let mut retry = false;
        if let Some(list) = &mut self.results {
            list.poll();
            match list {
                Load::Pending(..) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Načítám KLIPY…");
                    });
                }
                Load::Error(e) => {
                    ui.colored_label(ROSE, e.as_str());
                    retry = ui.button("Zkusit znovu").clicked();
                }
                Load::Done(gallery) => {
                    selected = gallery.grid(ui);
                    more = gallery.more;
                }
            }
        } else {
            settings_ui::hint(ui, "Zadej hledaný výraz nebo vyber Populární.");
        }
        if let Some(item) = selected {
            let id = item.id.clone();
            self.preview(ui.ctx(), Some(item), id, reply);
        } else if retry {
            self.load(ui.ctx(), self.page);
        }
        if self.page > 1 || more {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.page > 1, Button::new("Předchozí"))
                    .clicked()
                {
                    self.load(ui.ctx(), self.page - 1);
                }
                ui.label(format!("Strana {}", self.page));
                if ui.add_enabled(more, Button::new("Další")).clicked() {
                    self.load(ui.ctx(), self.page + 1);
                }
            });
        }
    }

    fn favorites(&mut self, ui: &mut Ui, reply: Option<Hash>) {
        if self.temporary {
            ui.label("V dočasné místnosti jsou oblíbené položky skryté.");
            return;
        }
        let store = match &self.store {
            Ok(s) => s,
            Err(e) => {
                ui.colored_label(ROSE, e);
                return;
            }
        };
        if store.favorites.is_empty() {
            ui.label("V náhledu položky klikni na Přidat do oblíbených.");
        }
        let mut pick = None;
        let mut remove = None;
        for id in &store.favorites {
            ui.horizontal(|ui| {
                let label = format!("{} · {}", id.kind.label(), id.name().replace('-', " "));
                if ui
                    .add_sized(
                        [ui.available_width() - 100., 32.],
                        Button::new(&label).truncate(),
                    )
                    .on_hover_text(&label)
                    .clicked()
                {
                    pick = Some(id.clone());
                }
                if ui.button("Odebrat").clicked() {
                    remove = Some(id.clone());
                }
            });
        }
        if let Some(id) = pick {
            self.preview(ui.ctx(), None, id, reply);
        }
        if let Some(id) = remove {
            self.update(|s| s.toggle(&id));
        }
    }

    fn confirm(&mut self, ui: &mut Ui, app: &mut BitWave) -> bool {
        let chosen = self.selected.as_mut().unwrap();
        let id = chosen.id.clone();
        let room = if app.find.title.is_empty() {
            "Společný chat"
        } else {
            &app.find.title
        };
        ui.add(
            Label::new(
                RichText::new(format!("{} z KLIPY · {room}", id.kind.label()))
                    .size(17.)
                    .strong(),
            )
            .truncate(),
        );
        let changed = chosen.reply != app.media.reply;
        if changed {
            ui.colored_label(ROSE, "Odpověď byla zrušena. Vrať se k výběru.");
        } else if let Some(target) = chosen.reply {
            ui.add(
                Label::new(message_actions::quote(&app.chat, target, &app.media.names)).truncate(),
            );
        }
        chosen.player.poll();
        let mut ready = false;
        let mut retry = false;
        match &mut chosen.player {
            Load::Done(p) => {
                let height = (ui.ctx().content_rect().height() * 0.36).min(300.);
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                p.paint(ui, r, app.media.moving);
                ui.add(Label::new(&p.item.title).truncate())
                    .on_hover_text(&p.item.title);
                if !p.item.attribution.is_empty() {
                    settings_ui::hint(ui, &p.item.attribution);
                }
                ready = true;
            }
            Load::Pending(..) => {
                ui.spinner();
            }
            Load::Error(e) => {
                ui.colored_label(ROSE, e.as_str());
                retry = ui.button("Zkusit znovu").clicked();
            }
        }
        if retry && !changed {
            self.preview(ui.ctx(), None, id.clone(), app.media.reply);
        }
        settings_ui::hint(
            ui,
            "Do historie se uloží odkaz. Každý člen si obrázek načte přímo z KLIPY.",
        );
        let submit = app.preferences.chat.dialog(
            ui,
            ui.make_persistent_id(("klipy-caption", app.tab_id)),
            &mut app.draft,
            "Popisek (volitelný)",
            ui.available_width(),
            crate::app::spell::Input::room(&mut app.spellbook, app.tab_id, &app.room)
                .in_room(app.effects.room_key),
        );
        let message = id.message(&app.draft);
        let count = message.chars().count();
        if count > CHAT_LIMIT {
            ui.colored_label(
                ROSE,
                format!("Zkrať popisek o {} znaků.", count - CHAT_LIMIT),
            );
        }
        let can_send = ready
            && !changed
            && count <= CHAT_LIMIT
            && app.session.is_some()
            && !app.media_locked();
        let mut send = submit && can_send;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Zpět").clicked() {
                self.selected = None;
                self.error.clear();
            }
            if !self.temporary && ready {
                let saved = self
                    .store
                    .as_ref()
                    .is_ok_and(|s| s.favorites.iter().any(|item| item.same_item(&id)));
                let label = if saved {
                    "Odebrat z oblíbených"
                } else {
                    "Přidat do oblíbených"
                };
                if ui.button(label).clicked() {
                    self.update(|s| s.toggle(&id));
                }
            }
            send |= ui
                .add_enabled(
                    can_send,
                    Button::new(RichText::new("Odeslat").color(swatch().ink)).fill(swatch().accent),
                )
                .clicked();
        });
        if send {
            let ok = match app.media.reply {
                Some(target) => app.send_change(Change::Reply(target, message, None)),
                None => app.send(Action::Chat(message)),
            };
            if ok {
                app.media.reply = None;
                app.draft.clear();
                return true;
            }
            self.error = app.error.clone();
        }
        false
    }

    fn emoji(ui: &mut Ui, app: &mut BitWave) -> bool {
        let mut close = false;
        ui.spacing_mut().button_padding = vec2(4., 4.);
        let cursor = &mut app.media.emoji_index;
        let mut accept = false;
        if ui.is_enabled() && ui.memory(|m| m.focused().is_none()) {
            ui.input_mut(|input| {
                input.events.retain(|event| {
                    let eframe::egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        repeat,
                        ..
                    } = event
                    else {
                        return true;
                    };
                    if !modifiers.is_none() {
                        return true;
                    }
                    let offset = match key {
                        Key::ArrowUp => 24,
                        Key::ArrowDown => 8,
                        Key::ArrowLeft => 31,
                        Key::ArrowRight => 1,
                        Key::Enter if cursor.is_some() => {
                            accept = !*repeat;
                            return false;
                        }
                        _ => return true,
                    };
                    *cursor = Some(cursor.map_or(0, |index| (index + offset) % 32));
                    false
                });
            });
        }
        let mut index = 0;
        for row in [
            "😀😄😂🤣😊😍😎🥳",
            "😉😅🤔😮😢😭😡😴",
            "👍👎👏🙌🙏👌💪👋",
            "❤💚💜🔥🎉🎮🚀⭐",
        ] {
            ui.horizontal(|ui| {
                for ch in row.chars() {
                    let selected = *cursor == Some(index);
                    index += 1;
                    if (crate::emoji::button(ui, &ch.to_string(), selected) || (accept && selected))
                        && !close
                        && app.draft.chars().count() < CHAT_LIMIT
                    {
                        app.draft.push(ch);
                        close = true;
                    }
                }
            });
        }
        if ui
            .button(RichText::new("Emoji Windows   ·   Win + .").color(swatch().accent))
            .clicked()
        {
            app.media.system = true;
            close = true;
        }
        close
    }

    fn show(&mut self, ui: &mut Ui, app: &mut BitWave) -> bool {
        let mut close = false;
        if self.selected.is_some() {
            close = self.confirm(ui, app);
        } else {
            ui.horizontal_wrapped(|ui| {
                for (tab, label, width) in [
                    (Tab::Emoji, "Emoji", 68.),
                    (Tab::Browse(Kind::Gif), "GIFy", 60.),
                    (Tab::Browse(Kind::Meme), "Memy", 72.),
                    (Tab::Browse(Kind::Sticker), "Samolepky", 106.),
                    (Tab::Favorites, "Oblíbené", 96.),
                ] {
                    let hit = if swatch().fluent {
                        tab_button(ui, width, label, tab == self.tab)
                    } else {
                        ui.selectable_label(tab == self.tab, label)
                    };
                    if hit.clicked() {
                        self.switch(ui.ctx(), tab);
                    }
                }
            });
            ui.separator();
            match self.tab {
                Tab::Emoji => close = Self::emoji(ui, app),
                Tab::Browse(_) => self.browse(ui, app.media.reply),
                Tab::Favorites => self.favorites(ui, app.media.reply),
                Tab::Settings => self.settings(ui, app),
            }
        }
        if !self.error.is_empty() {
            ui.colored_label(ROSE, &self.error);
        }
        if !self.notice.is_empty() {
            ui.label(&self.notice);
        }
        close
    }

    fn footer(&mut self, ui: &mut Ui) -> bool {
        let mut close = false;
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button("Zavřít").clicked() {
                close = true;
            }
            if self.selected.is_none()
                && self.tab != Tab::Settings
                && ui.button("Nastavení KLIPY").clicked()
            {
                self.switch(ui.ctx(), Tab::Settings);
            }
            settings_ui::hint(ui, "Online obsah · KLIPY");
        });
        close
    }
}

impl BitWave {
    pub(in crate::app::media) fn emoji_dialog(&mut self, ctx: &Context) {
        // The caption edits the existing draft. A separate online selection
        // would send another message and consume the reply target.
        if self.media.has_attachment() {
            let modal = Self::dialog("attachment-emoji").show(ctx, |ui| {
                Self::dialog_style(ui);
                Picker::emoji(ui, self)
            });
            if modal.inner || modal.should_close() {
                self.media.emoji = false;
                self.media.focus = true;
            }
            return;
        }
        let mut picker =
            self.media.online.picker.take().unwrap_or_else(|| {
                Box::new(Picker::new(self.media.online.last, self.find.ephemeral))
            });
        let modal = Self::dialog("emoji").show(ctx, |ui| {
            Self::dialog_style(ui);
            ui.set_width((ctx.content_rect().width() - 72.).clamp(280., 560.));
            let height = (ctx.content_rect().height() - 136.).clamp(180., 438.);
            let done = ScrollArea::vertical()
                .id_salt(("klipy", picker.tab, picker.selected.is_some()))
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // Keep the tab bar and footer stationary as results arrive.
                    ui.set_min_height(height);
                    picker.show(ui, self)
                })
                .inner;
            picker.footer(ui) || done
        });
        let mut close = modal.inner;
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        if modal.should_close() {
            if picker.selected.is_some() && escape {
                picker.selected = None;
                picker.error.clear();
            } else {
                close = true;
            }
        }
        if close {
            self.media.emoji = false;
            self.media.focus = true;
            if picker.tab != Tab::Settings {
                self.media.online.last = picker.tab;
            }
        } else {
            self.media.online.picker = Some(picker);
        }
    }
}
