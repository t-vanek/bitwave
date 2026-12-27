//! One navigation list for the current chat, parked sessions and saved rooms.
use super::*;
use crate::net::nearby::Tag;
use tabs::Online;

#[derive(Default)]
pub(in crate::app) struct Sidebar {
    pub collapsed: bool,
    // "/" can reveal a collapsed list without changing the saved preference.
    temporary: bool,
    pub drawer: bool,
    query: String,
    filter: RoomFilter,
    focus: bool,
    revealed: Option<(u64, bool)>,
    // Only cache display labels. enter_saved still checks access on every join.
    kinds: std::collections::HashMap<Id, &'static str>,
    // Do not decode every invitation on every video frame.
    tags: std::collections::HashMap<Id, Option<Tag>>,
}

impl Sidebar {
    pub fn is_collapsed(&self) -> bool {
        self.collapsed && !self.temporary
    }

    fn expand(&mut self, can_dock: bool) {
        // A temporary drawer must not change the preferred desktop layout.
        if can_dock {
            self.collapsed = false;
        }
        self.drawer = !can_dock;
        self.focus = true;
    }

    pub fn clear(&mut self) {
        self.query.clear();
        self.temporary = false;
        self.kinds.clear();
        self.revealed = None;
        self.drawer = false;
        self.focus = false;
        self.filter = RoomFilter::All;
    }
}

fn fold(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| !matches!(c, '\u{300}'..='\u{36f}'))
        .map(|c| match c {
            'á' | 'ä' => 'a',
            'č' => 'c',
            'ď' => 'd',
            'é' | 'ě' => 'e',
            'í' => 'i',
            'ľ' | 'ĺ' => 'l',
            'ň' => 'n',
            'ó' | 'ô' | 'ö' => 'o',
            'ř' | 'ŕ' => 'r',
            'š' => 's',
            'ť' => 't',
            'ú' | 'ů' | 'ü' => 'u',
            'ý' => 'y',
            'ž' => 'z',
            c => c,
        })
        .collect()
}

struct Entry<'a> {
    live: Option<Online<'a>>,
    saved: Option<&'a Saved>,
    tag: Option<Tag>,
}

impl Entry<'_> {
    fn title(&self) -> &str {
        self.live
            .as_ref()
            .map(|s| s.title)
            .filter(|s| !s.is_empty())
            .or_else(|| self.saved.map(|s| s.title.as_str()))
            .unwrap_or("Místnost")
    }
    fn pinned(&self) -> bool {
        self.saved.is_some_and(|s| s.pinned)
    }
    fn subtitle(&self, nav: &mut Sidebar) -> (String, Color32) {
        if let Some(s) = &self.live {
            let count = s.room.members.len();
            if s.room.reconnecting {
                return ("Obnovuji spojení…".into(), IRIS);
            }
            if s.presenting {
                return ("Sdílíš obrazovku".into(), AMBER);
            }
            if s.requesting {
                return ("Čekám na sdílení…".into(), IRIS);
            }
            if s.calling {
                let n = s.room.listener_count();
                return (format!("V hovoru · {n}"), MINT);
            }
            if count == 0 {
                return ("Připojuji…".into(), IRIS);
            }
            (format!("{count} / {} členů", crate::room::CAPACITY), SUB)
        } else {
            let saved = self.saved.expect("offline rows come from history");
            let label = nav
                .kinds
                .entry(Id::new(&saved.code))
                .or_insert_with(|| room_kind(saved));
            ((*label).into(), SUB)
        }
    }

    fn open(&self) -> Action {
        match &self.live {
            Some(s) => Action::Select(s.id),
            None => Action::Join(self.saved.unwrap().clone()),
        }
    }
}

enum Action {
    Select(u64),
    Join(Saved),
    Settings(u64),
    Edit(Saved),
    Pin(Saved),
    Assign(String, Option<String>),
    Folders(FolderEditor),
    Add,
}

impl Sidebar {
    fn entries<'a>(
        &mut self,
        live: impl Iterator<Item = Online<'a>>,
        history: Option<&'a History>,
        mini: bool,
    ) -> Vec<Entry<'a>> {
        let mut rows: Vec<_> = live
            .map(|s| Entry {
                tag: s.tag,
                live: Some(s),
                saved: None,
            })
            .collect();
        rows.sort_by_key(|r| r.live.as_ref().unwrap().id);
        let connected = rows.len();
        if let Some(h) = history {
            if self.tags.len() > h.entries.len() * 2 {
                self.tags.clear();
            }
            for e in &h.entries {
                let tag = *self.tags.entry(Id::new(&e.code)).or_insert_with(|| e.tag());
                if tag.is_some()
                    && let Some(r) = rows[..connected].iter_mut().find(|r| r.tag == tag)
                {
                    r.saved = Some(e);
                } else if !mini || e.pinned {
                    rows.push(Entry {
                        live: None,
                        saved: Some(e),
                        tag,
                    });
                }
            }
        }
        if !mini {
            let query = fold(self.query.trim());
            rows.retain(|r| {
                self.filter
                    .matches(r.pinned(), || history?.folders.for_code(&r.saved?.code))
                    && (query.is_empty() || fold(r.title()).contains(&query))
            });
        }
        rows
    }

    fn filters(&mut self, ui: &mut Ui, area: Rect, folders: &Folders) -> Option<Action> {
        if let RoomFilter::Named(name) = &self.filter
            && !folders.names().any(|n| n == name)
        {
            self.filter = RoomFilter::All;
        }
        let mut result = None;
        let x = area.left();
        let chip = |ui: &mut Ui, a, b, label, active| {
            button_response(
                ui,
                rect(x + a, area.top(), b, 29.),
                label,
                None,
                if active { SELECTED } else { INPUT },
                if active { MINT } else { SUB },
            )
        };
        if chip(ui, 0., 40., "Vše", self.filter == RoomFilter::All).clicked() {
            self.filter = RoomFilter::All;
        }
        if chip(
            ui,
            42.,
            88.,
            "★ Oblíbené",
            self.filter == RoomFilter::Favorites,
        )
        .clicked()
        {
            self.filter = RoomFilter::Favorites;
        }
        let (name, active) = match &self.filter {
            RoomFilter::Unfiled => ("Bez složky", true),
            RoomFilter::Named(name) => (name.as_str(), true),
            _ => ("Složky", false),
        };
        let menu = chip(ui, 132., area.width() - 132., "", active).on_hover_text(name);
        let tint = if active { MINT } else { SUB };
        fit_text(
            ui.painter(),
            menu.rect
                .shrink2(vec2(5., 0.))
                .with_max_x(menu.rect.right() - 18.),
            name,
            13.,
            tint,
        );
        let at = menu.rect.right_center() - vec2(10., 0.);
        ui.painter().add(Shape::line(
            vec![at - vec2(4., 2.), at + vec2(0., 2.), at + vec2(4., -2.)],
            Stroke::new(1.5_f32, tint),
        ));
        Popup::menu(&menu).show(|ui| {
            ui.set_width(190.);
            ScrollArea::vertical().max_height(225.).show(ui, |ui| {
                for choice in std::iter::once(RoomFilter::Unfiled)
                    .chain(folders.names().map(|n| RoomFilter::Named(n.into())))
                {
                    if ui
                        .selectable_label(self.filter == choice, choice.label())
                        .clicked()
                    {
                        self.filter = choice;
                        ui.close();
                    }
                }
            });
            ui.separator();
            if ui.button("Spravovat složky…").clicked() {
                result = Some(Action::Folders(FolderEditor::default()));
                ui.close();
            }
        });
        result
    }

    fn show(&mut self, ui: &mut Ui, area: Rect, app: &BitWave, can_dock: bool) -> Option<Action> {
        let mini = area.width() < 100.;
        let p = ui.painter().clone();
        p.rect_filled(area, 0, INPUT);
        p.vline(area.right(), area.y_range(), Stroke::new(1_f32, BORDER));
        p.hline(area.x_range(), area.top() + 72., Stroke::new(1_f32, BORDER));
        let inner = area.shrink2(vec2(if mini { 4. } else { 12. }, 0.));
        let top = area.top();
        let history = if app.find.ephemeral {
            None
        } else {
            app.find.history.as_ref()
        };
        let mut action = None;
        let mut enter = false;
        let mut start = top + 80.;
        let toggle = rect(inner.right() - 37., top + 18., 36., 36.);
        if mini {
            if icon_button(
                ui,
                rect(area.center().x - 19., top + 17., 38., 38.),
                Icon::Sidebar,
                "Zobrazit místnosti  ·  /",
                SELECTED,
                MINT,
            ) {
                self.expand(can_dock);
            }
        } else {
            brand(&p, inner.left() + 4., top + 36.);
            if icon_button(
                ui,
                toggle,
                Icon::Sidebar,
                "Sbalit seznam místností",
                INPUT,
                SUB,
            ) {
                if can_dock {
                    self.collapsed = true;
                }
                self.clear();
            }
            text(&p, inner.left() + 4., top + 96., "Místnosti", 19., TEXT);
            let search = rect(inner.left(), top + 116., inner.width(), 36.);
            let id = Id::new("sidebar-room-query");
            if ui.is_visible() && std::mem::take(&mut self.focus) {
                ui.memory_mut(|m| m.request_focus(id));
            }
            panel(
                &p,
                search,
                10,
                FIELD,
                if ui.memory(|m| m.has_focus(id)) {
                    MINT
                } else {
                    FIELD
                },
            );
            icon(&p, search.left_center() + vec2(17., 0.), Icon::Search, SUB);
            let input = ui.place(
                search.shrink2(vec2(32., 5.)),
                TextEdit::singleline(&mut self.query)
                    .id(id)
                    .char_limit(64)
                    .frame(false)
                    .vertical_align(Align::Center)
                    .desired_width(f32::INFINITY)
                    .hint_text(RichText::new("Hledat místnost").color(SUB)),
            );
            enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if self.query.is_empty() {
                center(&p, search.right_center() - vec2(15., 0.), "/", 14., SUB);
            } else if icon_button(
                ui,
                rect(search.right() - 30., search.top() + 4., 28., 28.),
                Icon::Close,
                "Vymazat hledání",
                FIELD,
                SUB,
            ) {
                self.query.clear();
                input.request_focus();
            }
            start = top + 162.;
            if let Some(h) = history {
                action = self.filters(
                    ui,
                    rect(inner.left(), start, inner.width(), 29.),
                    &h.folders,
                );
                start += 36.;
            }
        }
        let add = inner
            .with_min_y(area.bottom() - 54.)
            .with_max_y(area.bottom() - 14.);
        let adding = if mini {
            icon_button(
                ui,
                add.shrink2(vec2(8., 0.)),
                Icon::Plus,
                "Přidat místnost",
                FIELD,
                MINT,
            )
        } else {
            button(ui, add, "Přidat místnost", Some(Icon::Plus), FIELD, TEXT)
        };
        if adding {
            return Some(Action::Add);
        }
        let current = Online {
            id: app.tab_id,
            title: &app.find.title,
            tag: app.ticket_tag,
            room: &app.room,
            unread: app.alerts.unread,
            calling: app.call.is_some(),
            requesting: app.requesting,
            presenting: app.sharing.is_some()
                || app.room.sharing.is_some() && app.room.sharing == app.me,
        };
        let rows = self.entries(
            app.hub.parked().chain(std::iter::once(current)),
            history,
            mini,
        );
        if enter && let Some(row) = rows.first() {
            return Some(row.open());
        }
        let view = inner.with_min_y(start).with_max_y(add.top() - 6.);
        let mut list = ui.new_child(UiBuilder::new().max_rect(view));
        list.set_clip_rect(view.intersect(ui.clip_rect()));
        if rows.is_empty() {
            if enter {
                ui.memory_mut(|m| m.request_focus(Id::new("sidebar-room-query")));
            }
            center(
                &p,
                view.center() - vec2(0., 20.),
                "Žádné výsledky",
                14.,
                SUB,
            );
            if button(
                &mut list,
                Rect::from_center_size(view.center() + vec2(0., 20.), vec2(148., 32.)),
                "Zrušit filtry",
                None,
                FIELD,
                MINT,
            ) {
                self.filter = RoomFilter::All;
                self.query.clear();
            }
            return action;
        }
        let selected = (app.tab_id, mini);
        let reveal = self.revealed.replace(selected) != Some(selected);
        let split = rows.partition_point(|r| r.live.is_some());
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt(("rooms", mini, &self.query, &self.filter))
            .show(&mut list, |ui| {
                ui.spacing_mut().item_spacing.y = 3.;
                for (label, group) in [("PŘIPOJENÉ", &rows[..split]), ("ULOŽENÉ", &rows[split..])]
                {
                    if group.is_empty() {
                        continue;
                    }
                    if !mini {
                        let (r, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
                        text(
                            ui.painter(),
                            r.left() + 4.,
                            r.center().y,
                            &format!("{label}   {}", group.len()),
                            12.,
                            SUB,
                        );
                    }
                    for row in group {
                        let (tile, _) = ui.allocate_exact_size(
                            vec2(ui.available_width() - 4., if mini { 46. } else { 50. }),
                            Sense::hover(),
                        );
                        if reveal && row.live.as_ref().is_some_and(|s| s.id == app.tab_id) {
                            ui.scroll_to_rect(tile, None);
                        }
                        if !ui.is_rect_visible(tile) {
                            continue;
                        }
                        let key = row
                            .live
                            .as_ref()
                            .map(|s| Id::new(("tab", s.id)))
                            .unwrap_or_else(|| Id::new(&row.saved.unwrap().code));
                        let mut item = ui.new_child(UiBuilder::new().id_salt(key).max_rect(tile));
                        if let Some(a) = row.paint(&mut item, tile, app.tab_id, history, mini, self)
                        {
                            action = Some(a);
                        }
                    }
                }
            });
        action
    }
}

impl Entry<'_> {
    fn paint(
        &self,
        ui: &mut Ui,
        tile: Rect,
        current: u64,
        history: Option<&History>,
        mini: bool,
        nav: &mut Sidebar,
    ) -> Option<Action> {
        let active = self.live.as_ref().is_some_and(|s| s.id == current);
        let n = self.live.as_ref().map_or_else(
            || history.zip(self.tag).map_or(0, |(h, t)| h.reads.count(t)),
            |s| s.unread,
        );
        let title = self.title();
        let (subtitle, tint) = self.subtitle(nav);
        let main = if mini {
            tile
        } else {
            tile.with_max_x(tile.right() - 29.)
        };
        let hit = ui
            .interact(main, ui.id().with("open"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, title));
        let show_tools = ui.rect_contains_pointer(tile) || hit.has_focus();
        let p = ui.painter();
        let bg = if active {
            SELECTED
        } else if show_tools {
            FIELD
        } else {
            INPUT
        };
        panel(p, tile, 10, bg, if hit.has_focus() { IRIS } else { bg });
        let y = tile.center().y;
        if active {
            p.rect_filled(rect(tile.left(), y - 11., 3., 22.), 2, MINT);
        }
        let at = if mini {
            tile.center()
        } else {
            pos2(tile.left() + 25., y)
        };
        let presenting = self.live.as_ref().is_some_and(|s| s.presenting);
        let mark = self
            .saved
            .map(badge)
            .unwrap_or_else(|| title.chars().take(1).collect::<String>().to_uppercase());
        let badge_box = Rect::from_center_size(at, vec2(35., 35.));
        let ink = if presenting {
            AMBER
        } else if active {
            MINT
        } else {
            color(title.bytes().map(u32::from).sum())
        };
        p.rect_filled(badge_box, 10, ink.gamma_multiply(0.14));
        center(
            &p.with_clip_rect(badge_box.intersect(ui.clip_rect())),
            at,
            &mark,
            if mark.chars().count() > 2 { 12. } else { 15. },
            ink,
        );
        if presenting {
            // Keep the room icon and the top-right unread counter visible.
            let screen = rect(at.x + 5., at.y + 8., 15., 10.);
            p.rect_filled(screen.expand(2.), 3, bg);
            panel(p, screen, 2, INK, AMBER);
            p.rect_filled(rect(at.x + 9., at.y + 19., 7., 2.), 1, AMBER);
        }
        if mini {
            if n > 0 {
                let label = if n > 99 { "99+".into() } else { n.to_string() };
                let width = if n > 9 { 25. } else { 17. };
                let r = rect(tile.right() - width, tile.top(), width, 17.);
                p.rect_filled(r, 9, MINT);
                center(p, r.center(), &label, 11., INK);
            }
        } else {
            let extra = unread_badge(ui, main.right() - 3., y, n);
            let name = rect(tile.left() + 50., y - 20., main.width() - 53. - extra, 21.);
            fit_text(p, name, title, 15., if active { MINT } else { TEXT });
            fit_text(p, name.translate(vec2(0., 20.)), &subtitle, 12., tint);
        }
        let mut action = hit.clicked().then(|| self.open());
        let mut hint = format!("{title} · {subtitle}");
        if n > 0 {
            hint.push_str(&format!("\nNepřečtené zprávy · {n}"));
        }
        if let Some((e, h)) = self.saved.zip(history)
            && let Some(folder) = h.folders.for_code(&e.code)
        {
            hint.push_str(&format!("\nSložka · {folder}"));
        }
        hint.push_str("\nPravé tlačítko · Další možnosti");
        let settings = || match &self.live {
            Some(s) => Action::Settings(s.id),
            None => Action::Edit(self.saved.unwrap().clone()),
        };
        hit.on_hover_text(hint).context_menu(|ui| {
            ui.set_width(204.);
            if ui.button("Nastavení místnosti").clicked() {
                action = Some(settings());
                ui.close();
            }
            if let Some((e, h)) = self.saved.zip(history) {
                if ui
                    .button(if e.pinned {
                        "Odebrat z oblíbených"
                    } else {
                        "Přidat k oblíbeným"
                    })
                    .clicked()
                {
                    action = Some(Action::Pin(e.clone()));
                    ui.close();
                }
                let folder = h.folders.for_code(&e.code);
                ui.separator();
                settings_ui::heading(ui, "Přesunout do složky");
                ScrollArea::vertical().max_height(180.).show(ui, |ui| {
                    if let Some(choice) = folder_choices(ui, &h.folders, folder) {
                        action = Some(Action::Assign(e.code.clone(), choice));
                        ui.close();
                    }
                });
                if ui.button("Spravovat složky…").clicked() {
                    action = Some(Action::Folders(FolderEditor::select(folder)));
                    ui.close();
                }
            }
        });
        if !mini {
            let mut gear = rect(tile.right() - 28., y - 13., 26., 26.);
            if let Some(e) = self.saved {
                let star = rect(tile.right() - 28., tile.top(), 26., 25.);
                let hit = ui
                    .interact(star, ui.id().with("star"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(if e.pinned {
                        "Odebrat z oblíbených"
                    } else {
                        "Přidat k oblíbeným"
                    });
                let tint = if e.pinned || hit.hovered() || hit.has_focus() {
                    color(2)
                } else {
                    SUB
                };
                if show_tools || hit.has_focus() || e.pinned {
                    center(
                        ui.painter(),
                        star.center(),
                        if e.pinned { "★" } else { "☆" },
                        17.,
                        tint,
                    );
                }
                if hit.clicked() {
                    action = Some(Action::Pin(e.clone()));
                }
                gear = star.translate(vec2(0., 25.));
            }
            if personal::gear_when(ui, gear, "list", title, show_tools) {
                action = Some(settings());
            }
        }
        action
    }
}

impl BitWave {
    pub(in crate::app) fn room_sidebar(
        &mut self,
        ui: &mut Ui,
        layout: &room_layout::RoomLayout,
    ) -> bool {
        let ctx = ui.ctx();
        let mut nav = std::mem::take(&mut self.hub.sidebar);
        if layout.can_dock {
            nav.temporary |= nav.drawer && nav.collapsed;
            nav.drawer = false;
        } else if nav.temporary {
            nav.drawer = true;
        }
        if self.room_shortcuts_enabled(ctx) {
            if !ctx.wants_keyboard_input()
                && ctx.input_mut(|i| {
                    let shortcut = i.consume_key(Modifiers::NONE, Key::Slash);
                    // Czech layouts can produce the character via Shift + 7.
                    let before = i.events.len();
                    i.events
                        .retain(|e| !matches!(e, eframe::egui::Event::Text(s) if s == "/"));
                    shortcut || before != i.events.len()
                })
            {
                nav.temporary = nav.collapsed;
                nav.drawer = !layout.can_dock;
                nav.focus = true;
            }
            if (nav.drawer
                || nav.temporary
                || ctx.memory(|m| m.has_focus(Id::new("sidebar-room-query")))
                || (!ctx.wants_keyboard_input()
                    && (!nav.query.is_empty() || nav.filter != RoomFilter::All)))
                && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            {
                nav.clear();
                ctx.memory_mut(|m| m.surrender_focus(Id::new("sidebar-room-query")));
            }
        }
        let action = if nav.drawer {
            let area = ui.max_rect().with_max_y(layout.rail.bottom());
            Area::new(Id::new("rooms-drawer"))
                .order(Order::Foreground)
                .movable(false)
                .fixed_pos(area.min)
                .constrain(false)
                .fade_in(false)
                .show(ctx, |ui| {
                    ui.set_min_size(area.size());
                    let drawer = area.with_max_x(area.left() + 272.);
                    let shade = area.with_min_x(drawer.right());
                    ui.painter()
                        .rect_filled(shade, 0, Color32::from_black_alpha(140));
                    if ui
                        .interact(shade, ui.id().with("close"), Sense::click())
                        .clicked()
                    {
                        nav.clear();
                    }
                    nav.show(ui, drawer, self, false)
                })
                .inner
        } else {
            let mut list =
                ui.new_child(UiBuilder::new().id_salt("room-rail").max_rect(layout.rail));
            nav.show(&mut list, layout.rail, self, layout.can_dock)
        };
        self.hub.sidebar = nav;
        let Some(action) = action else {
            return false;
        };
        match action {
            Action::Select(id) => {
                self.hub.sidebar.clear();
                if self.tab_id != id {
                    self.hub.select(id);
                }
            }
            Action::Join(e) => {
                self.hub.sidebar.clear();
                self.find.rooms.next = Some(e);
            }
            Action::Add => return true,
            Action::Settings(id) => {
                self.hub.sidebar.clear();
                if self.tab_id == id {
                    self.open_tab(Tab::Room);
                } else {
                    self.hub.settings(id);
                }
            }
            Action::Edit(e) => {
                self.hub.sidebar.clear();
                self.edit_saved(&e);
            }
            Action::Pin(e) => {
                if let Err(err) = self
                    .find
                    .saved()
                    .preferences(&e.code, e.icon, !e.pinned, e.nickname)
                {
                    self.error = err.to_string();
                }
            }
            Action::Assign(code, name) => {
                if let Err(err) = self.find.saved().assign_folder(&code, name.as_deref()) {
                    self.error = err.to_string();
                }
            }
            Action::Folders(editor) => {
                self.hub.sidebar.clear();
                self.find.rooms.folders = Some(editor);
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Event as E;

    #[test]
    fn search_matches_czech_titles_and_decomposed_letters() {
        assert_eq!(fold("Žluťoučký kůň"), "zlutoucky kun");
        assert_eq!(fold("VečeřE"), fold("Vec\u{30c}er\u{30c}e"));
    }

    #[test]
    fn connected_rooms_merge_by_tag_and_keep_tab_order() {
        let room = Room::default();
        let live = |id| Online {
            id,
            title: "Herní večer",
            tag: Some([id as u8; 16]),
            room: &room,
            unread: 3,
            calling: false,
            requesting: false,
            presenting: false,
        };
        let mut h = History::default();
        let mut nav = Sidebar::default();
        for id in 1..=4 {
            let code = format!("saved-{id}");
            nav.tags.insert(Id::new(&code), Some([id; 16]));
            h.entries.push(Saved {
                code,
                title: "Herní večer".into(),
                pinned: id == 2 || id == 3,
                ..Default::default()
            });
        }
        let open = || [live(2), live(1)].into_iter();
        let rows = nav.entries(open(), Some(&h), false);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].live.as_ref().unwrap().id, 1);
        assert!(!rows[0].pinned() && rows[1].pinned());
        assert_eq!(rows[1].live.as_ref().unwrap().unread, 3);
        assert_eq!(nav.entries(open(), Some(&h), true).len(), 3);
        nav.filter = RoomFilter::Favorites;
        nav.query = "herni vecer".into();
        let rows = nav.entries(open(), Some(&h), false);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].live.is_some() && rows[1].live.is_none());
        nav.query = "nic".into();
        assert!(nav.entries(open(), Some(&h), false).is_empty());
        assert_eq!(nav.entries(open(), None, true).len(), 2);
    }

    #[test]
    fn narrow_drawer_search_and_dismiss_keep_both_panels_independent() {
        let ctx = Context::default();
        let mut a = BitWave::default();
        a.me = Some(1);
        a.room.join(1, "Eva".into()).unwrap();
        a.find.title = "Výpravy".into();
        a.draft = "Koncept".into();
        a.find.ephemeral = true;
        let frame = |app: &mut BitWave, w, events| {
            let area = rect(0., 0., w, 538.);
            ctx.run(
                RawInput {
                    screen_rect: Some(area),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let layout = room_layout::RoomLayout::new(
                            area,
                            app.hub.members_hidden,
                            app.hub.sidebar.is_collapsed(),
                        );
                        app.room_sidebar(ui, &layout);
                    });
                },
            )
        };
        let key = |key| {
            [true, false]
                .into_iter()
                .map(|pressed| E::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect()
        };
        let click = |app: &mut BitWave, width, x, y| {
            let pos = pos2(x, y);
            for pressed in [true, false] {
                frame(
                    app,
                    width,
                    vec![
                        E::PointerMoved(pos),
                        E::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        frame(&mut a, 860., vec![]);
        click(&mut a, 860., 32., 36.);
        assert!(a.hub.sidebar.drawer);
        for _ in 0..3 {
            frame(&mut a, 860., vec![]);
        }
        frame(&mut a, 860., vec![E::Text("vypravyy".into())]);
        frame(&mut a, 860., key(Key::Enter));
        assert!(a.hub.sidebar.drawer);
        frame(&mut a, 860., key(Key::Backspace));
        assert_eq!(a.hub.sidebar.query, "vypravy");
        click(&mut a, 860., 500., 230.);
        assert!(!a.hub.sidebar.drawer && a.hub.sidebar.query.is_empty());
        frame(&mut a, 1040., vec![]);
        frame(&mut a, 1040., vec![]);
        click(&mut a, 1040., 201., 36.);
        assert!(a.hub.sidebar.collapsed && !a.hub.members_hidden);
        frame(&mut a, 860., vec![]);
        click(&mut a, 860., 32., 36.);
        assert!(a.hub.sidebar.drawer && a.hub.sidebar.collapsed);
        for _ in 0..3 {
            frame(&mut a, 860., vec![]);
        }
        click(&mut a, 860., 240., 36.);
        assert!(!a.hub.sidebar.drawer && a.hub.sidebar.collapsed);
        frame(&mut a, 1040., vec![]);
        frame(&mut a, 1040., vec![E::Text("/".into())]);
        assert!(a.hub.sidebar.collapsed && !a.hub.sidebar.is_collapsed());
        assert!(!a.hub.sidebar.drawer);
        frame(&mut a, 1040., vec![]);
        frame(&mut a, 1040., key(Key::Escape));
        assert!(a.hub.sidebar.is_collapsed());
        assert_eq!(a.draft, "Koncept");
    }
}
