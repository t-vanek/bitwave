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
    PrivateMessage(Profile, Cursor),
    Seek(Cursor),
    Archive,
    People,
    Friends,
    Conversations,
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
    people: bool,
    recipient: Option<Profile>,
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
        // A room may stay connected under the People page. Only explicit
        // room destinations may leave a private chat, never a local action.
        let room_chat = active && !app.social.open;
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
                    if room_chat {
                        "Aktivní místnost"
                    } else {
                        "Přejít do místnosti"
                    },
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
                if !info.profile || !profiles.insert(profile) {
                    continue;
                }
                if info.friend {
                    // A room nickname and a saved name address the same
                    // verified recipient. Keep both searchable as one row.
                    let Some(name) = app.quick_friend_name(profile) else {
                        continue;
                    };
                    let alias = fold(name);
                    let note = if alias == fold(&member.name) {
                        "Přítel · Napsat zprávu".to_owned()
                    } else {
                        format!("Napsat zprávu · V kontaktech {name}")
                    };
                    push(
                        RECENT + 6,
                        &member.name,
                        &note,
                        Icon::Members,
                        Target::Message(profile),
                        &alias,
                    );
                } else {
                    push(
                        RECENT + 6,
                        &member.name,
                        &format!("Zobrazit profil · {}", app.find.title),
                        Icon::Members,
                        Target::Peer(member.id, profile),
                        "",
                    );
                }
            }
            for (key, name) in app.quick_friends() {
                if profiles.contains(&key) {
                    continue;
                }
                push(
                    RECENT + 6,
                    name,
                    "Přítel · Napsat zprávu",
                    Icon::Members,
                    Target::Message(key),
                    "",
                );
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
            let (people, hint) = if q.is_empty() || q == "pratele a zpravy" {
                (Target::People, "Konverzace, kontakty a žádosti")
            } else if "soukrome zpravy konverzace dm".contains(&q) {
                (Target::Conversations, "Otevřít záložku Zprávy")
            } else {
                (Target::Friends, "Otevřít záložku Přátelé")
            };
            push(
                rank,
                "Přátelé a zprávy",
                hint,
                Icon::Members,
                people,
                "kontakty zadosti soukrome zpravy konverzace dm",
            );
            push(
                rank,
                "Stahování",
                "Ze všech místností a soukromých zpráv",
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
                Icon::WindowTop,
                Target::PinWindow,
                "pripnout odepnout vzdy navrchu",
            );
            push(
                rank,
                "Přidat místnost",
                "Vytvořit místnost, zadat pozvánku nebo najít veřejnou místnost",
                Icon::Plus,
                Target::AddRoom,
                "pripojit vytvorit pozvanka verejna",
            );
            if room_chat {
                push(
                    rank,
                    "Nastavení místnosti",
                    &app.find.title,
                    Icon::Settings,
                    Target::Settings(Tab::Room),
                    "prezdivka obrazek",
                );
                push(
                    rank,
                    "Sdílené soubory",
                    &app.find.title,
                    Icon::Folder,
                    Target::Files,
                    "",
                );
                push(
                    rank,
                    "Připnuté zprávy",
                    &app.find.title,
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
                    "Oznámení",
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
                (
                    Tab::General,
                    "Obecné",
                    Icon::AppSettings,
                    "Spuštění po přihlášení",
                ),
                (Tab::Network, "Síť a připojení", Icon::Network, ""),
                (Tab::Storage, "Úložiště", Icon::Storage, ""),
                (Tab::Updates, "Aktualizace", Icon::Update, ""),
                (Tab::Performance, "Výkon videa", Icon::Performance, ""),
                (Tab::Logging, "Logování", Icon::History, "protokoly diagnostika BitWave.log události"),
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
        if room_chat && show(Scope::Messages) {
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
                        note: format!("{} · {author} · {}", app.find.title, line.time),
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
                note: format!("Celá dostupná historie · {}", app.find.title),
                glyph: Icon::Search,
                target: Target::Archive,
            });
        } else if show(Scope::Messages)
            && !q.is_empty()
            && let Some(social::SearchConversation {
                peer,
                name,
                messages,
            }) = app.quick_conversation()
        {
            for post in messages
                .iter()
                .rev()
                .filter(|post| {
                    !post.details.deleted
                        && (fold(&post.body).contains(&q)
                            || post
                                .details
                                .file
                                .as_ref()
                                .is_some_and(|file| fold(&file.name).contains(&q)))
                })
                .take(4)
            {
                let title = if app.sharing_display() || !app.alerts.prefs.previews {
                    "Soukromá zpráva".to_owned()
                } else if post.body.contains("||") {
                    "Skrytý obsah".to_owned()
                } else if let Some(file) = &post.details.file {
                    file.name.clone()
                } else {
                    search::preview(&post.body, &self.query)
                };
                let (_, at) = bubbles::local_time(post.stamp);
                rows.push(Row {
                    rank: (3, 0),
                    title,
                    note: format!("Načtené zprávy · {name} · {at}"),
                    glyph: Icon::Chat,
                    target: Target::PrivateMessage(peer, (post.stamp, post.details.id)),
                });
            }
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

            // Only the editor drives the highlighted result. Tab can move to
            // the clear button, filters or a different result with its own Enter.
            let editor = ui.make_persistent_id(INPUT_HINT);
            let navigating = self.focus || ui.memory(|m| m.has_focus(editor));
            let (up, down, enter) = ui.input_mut(|i| {
                (
                    navigating && i.consume_key(Modifiers::NONE, Key::ArrowUp),
                    navigating && i.consume_key(Modifiers::NONE, Key::ArrowDown),
                    navigating && i.consume_key(Modifiers::NONE, Key::Enter),
                )
            });
            let (input, _) = ui.allocate_exact_size(vec2(width, 44.), Sense::hover());
            let response = search_field(ui, input, &mut self.query, INPUT_HINT, 128, None);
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
                    if s == Scope::Messages
                        && !(active && !app.social.open || app.quick_conversation().is_some())
                    {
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
                            if self.scope == Scope::Messages && app.social.open {
                                if self.query.trim().is_empty() {
                                    "Hledej v načtených zprávách této soukromé konverzace."
                                } else {
                                    "V načtených zprávách této konverzace nebyla nalezena shoda."
                                }
                            } else {
                                "Nic nenalezeno. Zkus jiné slovo nebo změň filtr."
                            },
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
                        let base = if selected {
                            swatch().selected
                        } else {
                            Color32::TRANSPARENT
                        };
                        let (fill, edge) = controls::interaction(&hit, base, Color32::TRANSPARENT);
                        panel(p, r, 9, fill, edge);
                        controls::reveal(p, &hit, r);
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

    pub(super) fn open_rooms_search(&mut self) {
        if self.quick.open {
            return;
        }
        self.open_quick();
        if self.quick.open {
            self.quick.scope = Scope::Rooms;
        }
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
            people: self.social.open,
            recipient: self.quick_conversation().map(|c| c.peer),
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
            || self.social.open != palette.people
            || self.quick_conversation().map(|c| c.peer) != palette.recipient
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
        if self.social.open
            && matches!(
                target,
                Target::Seek(_)
                    | Target::Archive
                    | Target::Files
                    | Target::Pins
                    | Target::Settings(Tab::Room)
            )
        {
            return;
        }
        if matches!(target, Target::Room(_) | Target::Saved(_)) {
            self.leave_people();
        }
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
            Target::PrivateMessage(key, cursor) => self.seek_private_message(key, cursor),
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
            Target::People => self.open_people(),
            Target::Friends => self.open_friends(false),
            Target::Conversations => self.open_friends(true),
            Target::AddRoom => self.show_add_room_menu(),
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
    fn home_rooms_search_opens_a_clean_rooms_filter() {
        let mut a = BitWave::default();
        a.quick.query = "Původní hledání".into();
        a.open_rooms_search();
        assert!(a.quick.open && a.quick.scope == Scope::Rooms && a.quick.query.is_empty());
        assert!(a.quick.rows(&BitWave::default(), false).is_empty());
    }

    #[test]
    fn private_palette_never_targets_hidden_room_actions_or_old_recipients() {
        let mut a = BitWave::direct_fixture();
        a.alerts.private = false;
        a.find.title = "Šikulové".into();
        let mut palette = Palette::default();
        let rows = palette.rows(&a, true);
        assert!(rows.iter().any(|r| r.target == Target::Room(a.tab_id)
            && r.title == "Šikulové"
            && r.note == "Přejít do místnosti"));
        for action in [
            Target::Files,
            Target::Pins,
            Target::Archive,
            Target::Settings(Tab::Room),
        ] {
            assert!(!rows.iter().any(|r| r.target == action));
            a.run_quick(action, String::new());
            assert!(
                a.social.open
                    && !a.media.files.open
                    && !a.media.search.open
                    && a.preferences.tab.is_none()
            );
        }
        palette.scope = Scope::Messages;
        palette.query = "pozvanku".into();
        a.alerts.prefs.previews = false;
        let hits = palette.rows(&a, true);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Soukromá zpráva");
        assert!(hits[0].note.contains("Bob"));
        assert!(matches!(hits[0].target, Target::PrivateMessage(peer, _) if peer == [2; 32]));
        a.alerts.prefs.previews = true;
        assert!(palette.rows(&a, true)[0].title.contains("pozvánku"));
        a.open_quick();
        assert!(a.quick.open);
        a.open_friends(false);
        frame(&mut a, &Context::default(), key(Key::Enter));
        assert!(!a.quick.open);
        a.run_quick(hits[0].target, String::new());
        assert!(a.social.open && !a.social.conversations);
        assert!(palette.rows(&a, true).is_empty());
        a.leave_people();
        assert!(
            palette
                .rows(&a, true)
                .iter()
                .any(|row| row.target == Target::Archive && row.note.contains("Šikulové"))
        );
    }

    #[test]
    fn friend_has_one_message_target_searchable_by_room_and_saved_names() {
        let mut a = BitWave::direct_fixture();
        a.alerts.private = false;
        a.room.members.get_mut(&2).unwrap().name = "Šimon".into();
        let mut palette = Palette {
            scope: Scope::People,
            ..Default::default()
        };
        for query in ["", "simon", "Bob"] {
            palette.query = query.into();
            let rows = palette.rows(&a, true);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].target, Target::Message([2; 32]));
            assert!(rows[0].note.contains("Bob"));
        }
    }

    #[test]
    fn one_people_destination_preserves_search_shortcuts_and_room_drafts() {
        let mut a = BitWave {
            draft: "Rozepsáno".into(),
            ..Default::default()
        };
        let mut palette = Palette {
            scope: Scope::Tools,
            ..Default::default()
        };
        for (q, target) in [
            ("", Target::People),
            ("dm", Target::Conversations),
            ("soukromé zprávy", Target::Conversations),
            ("zadosti", Target::Friends),
            ("Přátelé", Target::Friends),
        ] {
            palette.query = q.into();
            let hits: Vec<_> = palette
                .rows(&a, false)
                .into_iter()
                .filter(|row| {
                    matches!(
                        row.target,
                        Target::People | Target::Friends | Target::Conversations
                    )
                })
                .collect();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].target, target);
            a.run_quick(target, q.into());
            assert!(a.social.open);
            assert_eq!(a.social.conversations, target == Target::Conversations);
        }
        a.run_quick(Target::Room(a.tab_id), String::new());
        assert!(!a.social.open);
        assert_eq!(a.draft, "Rozepsáno");
    }

    #[test]
    fn enter_on_clear_does_not_open_the_first_result() {
        let c = Context::default();
        let mut a = BitWave::default();
        a.open_quick();
        for _ in 0..3 {
            frame(&mut a, &c, vec![]);
        }
        frame(&mut a, &c, vec![E::Text("stahovani".into())]);
        frame(&mut a, &c, vec![]);
        frame(&mut a, &c, key(Key::Tab));
        frame(&mut a, &c, vec![]);
        frame(&mut a, &c, key(Key::Enter));
        assert!(a.quick.open && a.quick.query.is_empty() && !a.downloads_open);
        frame(&mut a, &c, vec![E::Text("zvuk".into())]);
        assert_eq!(a.quick.query, "zvuk");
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
