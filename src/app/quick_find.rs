//! Ctrl+K overlays the active chat or home screen. Only opaque room ids
//! survive a dismissal. No titles, queries, chat text or tickets go to disk.
use super::*;
use crate::net::{archive::Cursor, nearby::Tag, social::Profile};
use std::collections::{HashMap, HashSet};

pub(super) fn fold(name: &str) -> String {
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

const RECENT: usize = 8;
const INPUT_HINT: &str = "Hledat místnost, člověka, zprávu nebo funkci…";

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Scope {
    #[default]
    All,
    Rooms,
    People,
    Messages,
    Tools,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Room(u64),
    Saved(Tag),
    Peer(Peer, Profile),
    Message(Profile),
    Seek(Cursor),
    Archive,
    Contacts(bool),
    AddRoom,
    Downloads,
    Notices,
    PinWindow,
    Settings(Tab),
    Files,
    Pins,
}

struct Row {
    rank: (usize, usize),
    title: String,
    note: String,
    glyph: Icon,
    target: Target,
}

#[derive(Default)]
pub(super) struct Palette {
    pub(super) open: bool,
    recent: VecDeque<Tag>,
    tab: u64,
    query: String,
    scope: Scope,
    focus: bool,
    selected: usize,
    // Limit invitation decoding to once per entry while the palette is open.
    tags: HashMap<Id, Option<Tag>>,
}

impl Palette {
    pub(super) fn after_leave(&mut self) -> Self {
        Self {
            recent: std::mem::take(&mut self.recent),
            ..Self::default()
        }
    }

    pub(super) fn rank(&self, tag: Option<Tag>) -> Option<usize> {
        let tag = tag?;
        self.recent.iter().position(|k| *k == tag)
    }

    fn rows(&mut self, app: &BitWave, active: bool) -> Vec<Row> {
        let q = fold(self.query.trim());
        let mut rows = Vec::new();
        let show = |s| self.scope == Scope::All || self.scope == s;
        let mut push = |rank, title: &str, note: &str, glyph, target, aliases: &str| {
            let priority = if q.is_empty() {
                0
            } else {
                let name = fold(title);
                if name == q {
                    0
                } else if name.starts_with(&q) {
                    1
                } else if name.contains(&q) || aliases.contains(&q) {
                    2
                } else {
                    return;
                }
            };
            rows.push(Row {
                rank: (priority, rank),
                title: title.to_owned(),
                note: note.to_owned(),
                glyph,
                target,
            });
        };
        let mut live = HashSet::new();
        if show(Scope::Rooms) {
            if active {
                if let Some(tag) = app.ticket_tag {
                    live.insert(tag);
                }
                push(
                    RECENT + 1,
                    &app.find.title,
                    "Aktivní místnost",
                    Icon::Chat,
                    Target::Room(app.tab_id),
                    "",
                );
            }
            for room in app.hub.parked() {
                if let Some(tag) = room.tag {
                    live.insert(tag);
                }
                let rank = self.rank(room.tag);
                let subtitle = if rank.is_some() {
                    "Nedávné · Připojeno"
                } else {
                    "Připojeno"
                };
                push(
                    rank.unwrap_or(RECENT),
                    room.title,
                    subtitle,
                    Icon::Chat,
                    Target::Room(room.id),
                    "",
                );
            }
            if !app.find.ephemeral
                && let Some(history) = app.find.history.as_ref()
            {
                for saved in &history.entries {
                    let Some(tag) = *self
                        .tags
                        .entry(Id::new(&saved.code))
                        .or_insert_with(|| saved.tag())
                    else {
                        continue;
                    };
                    if !live.insert(tag) {
                        continue;
                    }
                    let rank = self.rank(Some(tag));
                    let note = if rank.is_some() {
                        "Nedávné · Uložená místnost"
                    } else if saved.pinned {
                        "Oblíbená místnost"
                    } else {
                        "Uložená místnost"
                    };
                    push(
                        rank.unwrap_or(RECENT + if saved.pinned { 2 } else { 7 }),
                        &saved.title,
                        note,
                        Icon::History,
                        Target::Saved(tag),
                        "",
                    );
                }
            }
        }
        if show(Scope::People) {
            let mut profiles = HashSet::new();
            for member in app.room.members.values() {
                let Some(profile) = member.profile else {
                    continue;
                };
                let info = app.roster_info(member);
                if !info.profile {
                    continue;
                }
                let target = if info.friend {
                    Target::Message(profile)
                } else {
                    Target::Peer(member.id, profile)
                };
                let note = if info.friend {
                    "Přítel · Napsat zprávu"
                } else {
                    "Člen místnosti · Zobrazit profil"
                };
                push(RECENT + 6, &member.name, note, Icon::Members, target, "");
                profiles.insert((profile, fold(&member.name)));
            }
            for (key, name) in app.quick_friends() {
                if profiles.insert((key, fold(name))) {
                    push(
                        RECENT + 6,
                        name,
                        "Přítel · Napsat zprávu",
                        Icon::Members,
                        Target::Message(key),
                        "",
                    );
                }
            }
            // Outside the selected room, only offer a switch. Never resolve a
            // profile by its display name or by a peer number from another room.
            for room in app.hub.parked() {
                for m in room.room.members.values().filter(|m| m.profile.is_some()) {
                    push(
                        RECENT + 8,
                        &m.name,
                        &format!("Přejít do místnosti · {}", room.title),
                        Icon::Chat,
                        Target::Room(room.id),
                        "",
                    );
                }
            }
        }
        if show(Scope::Tools) {
            let rank = RECENT + 3;
            push(
                rank,
                "Přátelé",
                "Kontakty a žádosti",
                Icon::Members,
                Target::Contacts(false),
                "kontakty",
            );
            push(
                rank,
                "Soukromé zprávy",
                "Konverzace s přáteli",
                Icon::Chat,
                Target::Contacts(true),
                "dm",
            );
            push(
                rank,
                "Stahování",
                "Fronty ze všech místností",
                Icon::Download,
                Target::Downloads,
                "prenosy soubory",
            );
            push(
                rank,
                "Centrum oznámení",
                "Poslední upozornění",
                Icon::Bell,
                Target::Notices,
                "notifikace zvonek",
            );
            push(
                rank,
                app.pin_label(),
                "Hlavní okno BitWave",
                Icon::Pin,
                Target::PinWindow,
                "pripnout odepnout vzdy navrchu",
            );
            if active {
                push(
                    rank,
                    "Přidat místnost",
                    "Otevřít úvodní obrazovku",
                    Icon::Plus,
                    Target::AddRoom,
                    "pripojit",
                );
                push(
                    rank,
                    "Nastavení místnosti",
                    "Upravit aktuální místnost",
                    Icon::Settings,
                    Target::Settings(Tab::Room),
                    "prezdivka obrazek",
                );
                push(
                    rank,
                    "Sdílené soubory",
                    "Soubory v tomto chatu",
                    Icon::Folder,
                    Target::Files,
                    "",
                );
                push(
                    rank,
                    "Připnuté zprávy",
                    "Připnuté v tomto chatu",
                    Icon::Pin,
                    Target::Pins,
                    "",
                );
            }
            for (tab, label, glyph, words) in [
                (
                    Tab::Look,
                    "Vzhled",
                    Icon::Image,
                    "pismo velikost barvy motivy typografie navigace",
                ),
                (
                    Tab::Voice,
                    "Zvuk",
                    Icon::Speaker,
                    "mikrofon sluchatka hlasitost",
                ),
                (
                    Tab::Sharing,
                    "Sdílení obrazovky",
                    Icon::Display,
                    "rozliseni fps video",
                ),
                (
                    Tab::Notifications,
                    "Oznámení a pohyb",
                    Icon::Bell,
                    "notifikace animace",
                ),
                (
                    Tab::Chat,
                    "Chat a zprávy",
                    Icon::Chat,
                    "enter odstavce odeslani psani koncepty",
                ),
                (Tab::Shortcuts, "Klávesové zkratky", Icon::Keyboard, ""),
                (Tab::Identity, "Identita", Icon::Shield, ""),
                (Tab::Security, "Zabezpečení", Icon::Shield, ""),
                (Tab::Network, "Síť uzlů", Icon::Network, ""),
                (Tab::Storage, "Úložiště", Icon::Storage, ""),
                (Tab::Updates, "Aktualizace", Icon::Update, ""),
                (Tab::Performance, "Výkon videa", Icon::Performance, ""),
            ] {
                push(
                    RECENT + 5,
                    label,
                    "Nastavení aplikace",
                    glyph,
                    Target::Settings(tab),
                    words,
                );
            }
        }
        if active && show(Scope::Messages) {
            if !q.is_empty() {
                // Instant matches in the already verified chat. The archive
                // action below always remains available for older messages.
                for line in app
                    .chat
                    .iter()
                    .rev()
                    .take(crate::net::archive::PAGE)
                    .filter(|line| search::matches(line, &app.media.names, &q))
                    .take(4)
                {
                    let Some(cursor) = history::cursor(line) else {
                        continue;
                    };
                    let author = line.display_name(&app.media.names);
                    let title = if app.sharing_display() || !app.alerts.prefs.previews {
                        format!("Zpráva · {author}")
                    } else {
                        search::preview(&line.body, &self.query)
                    };
                    rows.push(Row {
                        rank: (3, 0),
                        title,
                        note: format!("Aktuální chat · {author} · {}", line.time),
                        glyph: Icon::Chat,
                        target: Target::Seek(cursor),
                    });
                }
            }
            rows.push(Row {
                rank: if q.is_empty() {
                    (0, RECENT + 3)
                } else {
                    (4, 0)
                },
                title: "Prohledat všechny zprávy".into(),
                note: "Celá dostupná historie této místnosti".into(),
                glyph: Icon::Search,
                target: Target::Archive,
            });
        }
        rows.sort_by_key(|r| r.rank);
        rows
    }

    fn show(&mut self, app: &BitWave, ctx: &Context, active: bool) -> Option<Target> {
        let mut pick = None;
        let modal = BitWave::dialog("quick-find").show(ctx, |ui| {
            BitWave::dialog_style(ui);
            let area = ctx.content_rect();
            let width = (area.width() - 96.).min(612.);
            ui.set_width(width);
            let (head, _) = ui.allocate_exact_size(vec2(width, 34.), Sense::hover());
            icon(
                ui.painter(),
                head.left_center() + vec2(12., 0.),
                Icon::Search,
                swatch().accent,
            );
            text(
                ui.painter(),
                head.left() + 36.,
                head.center().y,
                "Rychlé hledání",
                20.,
                swatch().text,
            );
            text(
                ui.painter(),
                head.right() - 110.,
                head.center().y,
                "Ctrl + K",
                13.,
                swatch().sub,
            );
            if icon_button(
                ui,
                head.with_min_x(head.right() - 34.),
                Icon::Close,
                "Zavřít",
                swatch().field,
                swatch().sub,
            ) {
                ui.close();
                return;
            }

            // Consume navigation before the text edit, including on the very
            // first arrow after typing. Escape is handled by the modal.
            let (up, down, enter) = ui.input_mut(|i| {
                (
                    i.consume_key(Modifiers::NONE, Key::ArrowUp),
                    i.consume_key(Modifiers::NONE, Key::ArrowDown),
                    i.consume_key(Modifiers::NONE, Key::Enter),
                )
            });
            let (input, _) = ui.allocate_exact_size(vec2(width, 44.), Sense::hover());
            let response = field(ui, input, &mut self.query, INPUT_HINT, 128, false);
            let fresh = std::mem::take(&mut self.focus);
            if fresh {
                response.request_focus();
            }
            if let Some(mut state) = TextEdit::load_state(ctx, response.id) {
                state.clear_undoer();
                TextEdit::store_state(ctx, response.id, state);
            }
            let mut reset = response.changed() || fresh;
            ui.horizontal(|ui| {
                for (s, label) in [
                    (Scope::All, "Vše"),
                    (Scope::Rooms, "Místnosti"),
                    (Scope::People, "Lidé"),
                    (Scope::Messages, "Zprávy"),
                    (Scope::Tools, "Funkce"),
                ] {
                    if s == Scope::Messages && !active {
                        continue;
                    }
                    if ui.selectable_label(self.scope == s, label).clicked() {
                        self.scope = s;
                        self.focus = true;
                        reset = true;
                    }
                }
            });
            let rows = self.rows(app, active);
            let last = rows.len().saturating_sub(1);
            if reset {
                self.selected = 0;
            }
            self.selected = self.selected.min(last);
            if down {
                self.selected = if self.selected == last {
                    0
                } else {
                    self.selected + 1
                };
            }
            if up {
                self.selected = self.selected.checked_sub(1).unwrap_or(last);
            }
            if enter {
                pick = rows.get(self.selected).map(|row| row.target);
            }
            let height = (area.height() - 263.).clamp(160., 382.);
            ScrollArea::vertical()
                .id_salt("quick-find-list")
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if rows.is_empty() {
                        ui.add_space(18.);
                        ui.colored_label(
                            swatch().sub,
                            "Nic nenalezeno. Zkus jiné slovo nebo změň filtr.",
                        );
                    }
                    ui.spacing_mut().item_spacing.y = 4.;
                    for (n, row) in rows.iter().enumerate() {
                        let (r, hit) =
                            ui.allocate_exact_size(vec2(width - 16., 50.), Sense::click());
                        if (reset || up || down || self.focus) && n == self.selected {
                            hit.scroll_to_me(None);
                        }
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
                        if hit.hovered()
                            && !up
                            && !down
                            && ui.input(|i| i.pointer.delta() != Vec2::ZERO)
                        {
                            self.selected = n;
                        }
                        let selected = n == self.selected;
                        hit.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &row.title)
                        });
                        if hit.clicked() {
                            pick = Some(row.target);
                        }
                        let p = ui.painter();
                        if selected || hit.has_focus() || hit.hovered() {
                            p.rect_filled(
                                r,
                                radius(9),
                                if selected {
                                    swatch().selected
                                } else {
                                    swatch().field
                                },
                            );
                        }
                        let color = if selected {
                            swatch().accent
                        } else {
                            swatch().sub
                        };
                        icon(p, r.left_center() + vec2(22., 0.), row.glyph, color);
                        let name = rect(r.left() + 45., r.top() + 5., r.width() - 90., 21.);
                        fit_text(
                            p,
                            name,
                            &row.title,
                            15.,
                            if selected {
                                swatch().accent
                            } else {
                                swatch().text
                            },
                        );
                        fit_text(
                            p,
                            name.translate(vec2(0., 19.)),
                            &row.note,
                            12.5,
                            swatch().sub,
                        );
                        if selected {
                            icon(
                                p,
                                r.right_center() - vec2(19., 0.),
                                Icon::Arrow,
                                swatch().accent,
                            );
                        }
                    }
                });
            ui.separator();
            settings_ui::hint(ui, "↑ ↓   Výběr       Enter   Otevřít       Esc   Zavřít");
        });
        if modal.should_close() {
            self.open = false;
            return None;
        }
        pick
    }
}

impl BitWave {
    pub(super) fn remember_room(&mut self) {
        let Some(tag) = self.ticket_tag else {
            return;
        };
        let ids = &mut self.quick.recent;
        if self.find.ephemeral || ids.front() == Some(&tag) {
            return;
        }
        ids.retain(|t| *t != tag);
        ids.push_front(tag);
        ids.truncate(RECENT);
    }

    pub(super) fn open_quick(&mut self) {
        if self.media_locked()
            || self.alerts.private
            || self.endpoint.updating()
            || self.room_dialog_open()
            || self.find.offline.is_some()
            || (self.session.is_some() && !self.in_room())
        {
            return;
        }
        self.quick = Palette {
            open: true,
            focus: true,
            tab: self.tab_id,
            ..self.quick.after_leave()
        };
    }

    pub(super) fn quick_ui(&mut self, ctx: &Context) {
        if !self.quick.open {
            return;
        }
        let mut palette = std::mem::take(&mut self.quick);
        if self.media_locked()
            || self.alerts.private
            || self.endpoint.updating()
            || self.room_dialog_open()
            || self.tab_id != palette.tab
            || self.find.offline.is_some()
        {
            self.quick = palette.after_leave();
            return;
        }
        let active = self
            .me
            .is_some_and(|id| self.room.members.contains_key(&id));
        let target = palette.show(self, ctx, active);
        if let Some(target) = target {
            self.quick = palette.after_leave();
            self.run_quick(target, palette.query);
            ctx.request_repaint();
        } else if palette.open {
            self.quick = palette;
        } else {
            self.quick = palette.after_leave();
        }
    }

    fn run_quick(&mut self, target: Target, query: String) {
        match target {
            Target::Room(id) if id == self.tab_id => {
                self.expanded = false;
                self.media.focus = true;
            }
            Target::Room(id) => self.hub.select(id),
            Target::Saved(tag) => {
                if let Some(e) = self
                    .find
                    .history
                    .as_ref()
                    .and_then(|h| h.entries.iter().find(|e| e.tag() == Some(tag)))
                {
                    self.find.rooms.next = Some(e.clone());
                }
            }
            Target::Peer(id, key) => {
                if self
                    .room
                    .members
                    .get(&id)
                    .is_some_and(|m| m.profile == Some(key))
                {
                    self.open_roster_peer(id, false);
                }
            }
            Target::Message(key) => self.quick_message(key),
            Target::Seek(cursor) => {
                if self.chat.iter().any(|line| {
                    history::cursor(line) == Some(cursor)
                        && line.meta.as_ref().is_some_and(|m| !m.details.deleted)
                }) {
                    self.expanded = false;
                    self.media.seek = Some(cursor);
                }
            }
            Target::Archive => {
                self.expanded = false;
                self.media.search.start_query(query);
            }
            Target::Contacts(messages) => self.open_friends(messages),
            Target::AddRoom => self.add_room(),
            Target::Downloads => self.open_downloads(),
            Target::Notices => self.alerts.center_open = true,
            Target::PinWindow => self.toggle_pin(),
            Target::Settings(tab) => self.open_tab(tab),
            Target::Files => {
                self.expanded = false;
                self.media.files.begin();
            }
            Target::Pins => {
                self.expanded = false;
                self.media.search.begin(true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::history::{History, Saved};
    use eframe::egui::Event as E;

    fn frame(a: &mut BitWave, c: &Context, events: Vec<E>) {
        let _ = c.run(
            RawInput {
                screen_rect: Some(rect(0., 0., 860., 590.)),
                events,
                ..Default::default()
            },
            |ctx| a.quick_ui(ctx),
        );
    }
    fn key(k: Key) -> Vec<E> {
        [true, false]
            .into_iter()
            .map(|pressed| E::Key {
                key: k,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
            .collect()
    }
    #[test]
    fn keyboard_navigation_and_dismissal_leave_the_chat_alone() {
        let c = Context::default();
        let mut a = BitWave {
            draft: "Rozepsaný text".into(),
            ..Default::default()
        };
        a.open_quick();
        assert!(a.quick.open);
        for _ in 0..3 {
            frame(&mut a, &c, vec![]);
        }
        frame(&mut a, &c, key(Key::ArrowDown));
        assert_eq!(a.quick.selected, 1);
        frame(&mut a, &c, key(Key::ArrowUp));
        assert_eq!(a.quick.selected, 0);
        frame(&mut a, &c, vec![E::Text("stahovani".into())]);
        assert_eq!(a.quick.query, "stahovani");
        frame(&mut a, &c, key(Key::Enter));
        assert!(a.downloads_open && !a.quick.open && a.quick.query.is_empty());
        a.downloads_open = false;
        a.open_quick();
        for _ in 0..3 {
            frame(&mut a, &c, vec![]);
        }
        frame(&mut a, &c, key(Key::Escape));
        assert!(!a.quick.open && !a.downloads_open);
        assert_eq!(a.draft, "Rozepsaný text");
    }

    #[test]
    fn recent_rooms_only_keep_identifiers_and_current_access_is_required() {
        let mut a = BitWave::default();
        for n in 1..=12 {
            a.ticket_tag = Some([n; 16]);
            a.remember_room();
        }
        a.ticket_tag = Some([9; 16]);
        a.remember_room();
        let mut p = a.quick.after_leave();
        assert_eq!(p.recent.len(), RECENT);
        assert_eq!(p.recent.front(), Some(&[9; 16]));
        assert!(!p.recent.contains(&[1; 16]));
        let mut h = History::default();
        for n in [12, 9] {
            let code = format!("mock-{n}");
            p.tags.insert(Id::new(&code), Some([n; 16]));
            h.entries.push(Saved {
                title: format!("Výprava {n}"),
                code,
                ..Default::default()
            });
        }
        a.find.history = Some(h);
        p.scope = Scope::Rooms;
        p.query = "vyprava".into();
        let result = p.rows(&a, false);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].target, Target::Saved([9; 16]));
        a.find.title = "Výprava 9".into();
        assert_eq!(p.rows(&a, true).len(), 2);
        a.find.history = None;
        assert!(p.rows(&a, false).is_empty());
        a.run_quick(result[0].target, String::new());
        assert!(a.find.rooms.next.is_none());
    }

    #[test]
    fn room_change_blocks_search_or_a_stale_jump() {
        let mut a = BitWave {
            me: Some(1),
            ..Default::default()
        };
        a.room.join(1, "Eva".into()).unwrap();
        a.open_quick();
        a.quick.query = "příloha".into();
        a.tab_id = 123;
        frame(&mut a, &Context::default(), key(Key::Enter));
        assert!(!a.quick.open && !a.media.search.open);
        a.run_quick(Target::Seek((1, [1; 32])), String::new());
        assert!(a.media.seek.is_none());
        a.run_quick(Target::Archive, "příloha".into());
        assert!(a.media.search.open);
    }
}
