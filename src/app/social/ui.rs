use super::*;

const RECIPIENT_HINT: &str = "Hledat příjemce";

fn state(p: Presence) -> (&'static str, Color32) {
    match p {
        Presence::Online => ("Online", swatch().accent),
        Presence::Away => ("Pryč", Color32::from_rgb(248, 192, 103)),
        Presence::Busy => ("Nerušit", ROSE),
        Presence::Invisible => ("Neviditelný", swatch().sub),
    }
}
fn remote(chat: Option<&Chat>) -> (&'static str, Color32) {
    match chat.and_then(|c| c.presence.as_ref()) {
        Some((Presence::Invisible, _)) | None => ("Offline", swatch().sub),
        Some((s, _)) => state(*s),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Incoming,
    Friends,
    Room,
    Sent,
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Self::Incoming => "Žádosti",
            Self::Friends => "Moji přátelé",
            Self::Room => "V této místnosti",
            Self::Sent => "Odeslané žádosti",
        }
    }

    fn state(self, chat: Option<&Chat>) -> (&'static str, Color32) {
        match self {
            Self::Incoming => ("Žádost o přátelství", swatch().accent),
            Self::Friends => remote(chat),
            Self::Room => ("Ve společné místnosti", swatch().sub),
            Self::Sent => ("Odeslaná žádost", IRIS),
        }
    }
}

struct PersonRow {
    key: Profile,
    name: String,
    group: Group,
    stamp: Option<u64>,
}

fn badge(p: &Painter, right: Pos2, count: u32, color: Color32) {
    if count == 0 {
        return;
    }
    let label = if count > 99 {
        "99+".into()
    } else {
        count.to_string()
    };
    let width = if count > 99 {
        32.
    } else if count > 9 {
        24.
    } else {
        18.
    };
    let bounds = rect(right.x - width, right.y - 9., width, 18.);
    p.rect_filled(bounds, 9, color);
    center(p, bounds.center(), &label, 11., swatch().ink);
}

fn people_tab(ui: &mut Ui, r: Rect, label: &str, active: bool, count: u32, color: Color32) -> bool {
    let c = swatch();
    let hit = ui
        .interact(r, ui.id().with(label), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    hit.widget_info(|| {
        WidgetInfo::selected(WidgetType::SelectableLabel, hit.enabled(), active, label)
    });
    let p = ui.painter();
    let (fill, edge) = controls::interaction(&hit, Color32::TRANSPARENT, Color32::TRANSPARENT);
    panel(p, r, 2, fill, edge);
    controls::reveal(p, &hit, r);
    let at = r.center() - vec2(if count > 0 { 14. } else { 0. }, 1.);
    center(p, at, label, 15., if active { c.accent } else { c.text });
    badge(p, r.right_center() - vec2(5., 1.), count, color);
    if active {
        p.rect_filled(r.with_min_y(r.bottom() - 3.), 0, c.accent);
    }
    hit.clicked()
}

fn centered_line(ui: &mut Ui, r: Rect, label: &str, size: f32, color: Color32) {
    let p = ui.painter();
    let width = p
        .layout_no_wrap(label.to_owned(), display_font(p, size), color)
        .size()
        .x;
    if width <= r.width() {
        center(p, r.center(), label, size, color);
    } else {
        fit_text(p, r, label, size, color);
        ui.allocate_rect(r, Sense::hover()).on_hover_text(label);
    }
}

impl BitWave {
    fn set_status(&mut self, status: Presence) {
        let note = self.social.note.trim().to_owned();
        if !Signal::Presence(Presence::Online, note.clone()).valid() {
            self.social.error = "Stavová zpráva může mít až 100 znaků bez řídicích znaků.".into();
            return;
        }
        if self.social.store(|b| {
            b.status = status;
            b.note = note;
        }) {
            self.alerts.quiet = status == Presence::Busy;
            if matches!(status, Presence::Busy | Presence::Invisible)
                && self
                    .social
                    .call
                    .as_ref()
                    .is_some_and(|c| c.phase == Phase::Incoming)
            {
                self.finish_direct(true);
            }
            for chat in self.social.links.values_mut() {
                chat.announced = None;
            }
        }
    }

    fn status_bar(&mut self, ui: &mut Ui, r: Rect) {
        let mut status = self.social.book.status;
        let mut bar = ui.new_child(
            UiBuilder::new()
                .max_rect(r)
                .layout(Layout::left_to_right(Align::Center)),
        );
        bar.spacing_mut().interact_size.y = 34.;
        controls::combo("my-status")
            .width(134.)
            .selected_text(RichText::new(state(status).0).color(state(status).1))
            .show_ui(&mut bar, |ui| {
                for p in [
                    Presence::Online,
                    Presence::Away,
                    Presence::Busy,
                    Presence::Invisible,
                ] {
                    ui.selectable_value(&mut status, p, state(p).0);
                }
            });
        let changed = status != self.social.book.status;
        let edit = bar.add(
            TextBox::new(&mut self.social.note, crate::net::social::STATUS_LIMIT)
                .width(bar.available_width() - 90. - bar.spacing().item_spacing.x)
                .hint("Moje zpráva pro přátele"),
        );
        if bar
            .add_sized([90., 34.], controls::secondary("Uložit"))
            .clicked()
            || changed
            || (edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
        {
            self.set_status(status);
        }
    }

    pub(super) fn people_ui(&mut self, ui: &mut Ui, r: Rect, side: Rect) {
        let mut page = ui.new_child(UiBuilder::new().id_salt("people-page").max_rect(r));
        page.set_clip_rect(r.intersect(ui.clip_rect()));
        let ui = &mut page;
        settings_ui::style(ui);
        let c = swatch();
        let p = ui.painter().clone();
        let header = side.with_max_y(side.top() + PEOPLE_HEADER_HEIGHT);
        let content = r.with_min_x(side.right() + 1.).with_max_y(side.bottom());
        p.vline(side.right(), side.y_range(), Stroke::new(1_f32, c.border));
        let mut title_left = r.left() + 12.;
        if caption::reserved(ui.ctx()) == 0. {
            let back = rect(title_left, r.top() + 12., 34., 34.);
            if icon_button(ui, back, Icon::Back, "Zpět", Color32::TRANSPARENT, c.sub) {
                self.people_back();
                return;
            }
            title_left = back.right() + 9.;
        }
        fit_text(
            &p,
            header.with_min_x(title_left).with_max_x(side.right() - 12.),
            "Přátelé a zprávy",
            21.,
            c.text,
        );
        let status = content.with_max_y(header.bottom()).shrink2(vec2(17., 11.));
        self.status_bar(
            ui,
            status.with_min_x(status.left().max(status.right() - 607.)),
        );
        let mut top = header.bottom();
        p.hline(content.x_range(), top, Stroke::new(1_f32, c.border));
        if self.social.call.is_some() {
            self.direct_bar(
                ui,
                rect(content.left() + 17., top + 6., content.width() - 34., 48.),
            );
            top += 60.;
        }
        let body = content.with_min_y(top + 1.);
        let list = side.with_min_y(header.bottom() + 1.).shrink2(vec2(12., 6.));
        let tabs = list.with_max_y(list.top() + 42.);
        p.hline(tabs.x_range(), tabs.bottom(), Stroke::new(1_f32, c.border));
        let messages = self.social.conversations;
        let inbox = people_tab(
            ui,
            tabs.with_max_x(tabs.center().x - 2.),
            "Zprávy",
            messages,
            self.social.unread(),
            c.accent,
        );
        let friends = people_tab(
            ui,
            tabs.with_min_x(tabs.center().x + 2.),
            "Přátelé",
            !messages,
            self.friend_requests() as u32,
            Color32::from_rgb(255, 203, 134),
        );
        if (inbox && !messages) || (friends && messages) {
            self.open_friends(inbox);
        }

        let messages = self.social.conversations;
        let search = rect(
            list.left(),
            tabs.bottom() + 12.,
            list.width(),
            TEXT_BOX_HEIGHT,
        );
        let mut focus_picker = false;
        let input = if messages {
            let new = search.with_min_x(search.right() - TEXT_BOX_HEIGHT);
            if self.social.recipient_query.is_some() {
                if icon_button(
                    ui,
                    new,
                    Icon::Close,
                    "Zrušit výběr příjemce · Esc",
                    c.field,
                    c.sub,
                ) || (ui.is_enabled()
                    && self.room_shortcuts_enabled(ui.ctx())
                    && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)))
                {
                    self.social.recipient_query = None;
                }
            } else if icon_button(ui, new, Icon::Edit, "Nová zpráva", c.field, c.accent) {
                self.social.recipient_query = Some(String::new());
                self.social.paste = None;
                self.social.images.park();
                if let Some(key) = self.social.editing
                    && let Some(chat) = self.social.links.get_mut(&key)
                {
                    chat.typing.update(&chat.session, Some(key), false, false);
                }
                focus_picker = true;
            }
            search.with_max_x(new.left() - 7.)
        } else {
            search
        };
        let picking = self.social.recipient_query.is_some();
        let recipient_id = ui.make_persistent_id(RECIPIENT_HINT);
        let confirm_recipient = picking
            && ui.is_enabled()
            && self.room_shortcuts_enabled(ui.ctx())
            && ui.memory(|m| m.has_focus(recipient_id))
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let (query, hint) = match &mut self.social.recipient_query {
            Some(query) => (query, RECIPIENT_HINT),
            None => (&mut self.social.query, "Hledat podle jména"),
        };
        let filter = search_field(ui, input, query, hint, 96, None);
        if confirm_recipient && let [recipient] = self.people_rows().as_slice() {
            self.quick_message(recipient.key);
        } else if focus_picker {
            filter.request_focus();
        }
        let has_rows = self.friend_list(ui, list.with_min_y(search.bottom() + 10.));
        let detail = body.shrink2(vec2(17., 10.));
        self.contact_detail(ui, detail, has_rows);
        if picking
            && self.social.recipient_query.is_none()
            && let Some(key) = self.social.chosen
        {
            let editor = ui.make_persistent_id(("dm-edit", key));
            ui.memory_mut(|m| m.request_focus(editor));
        }

        let (message, color) = if !self.social.error.is_empty() {
            (self.social.error.as_str(), ROSE)
        } else if self.social.book.status == Presence::Invisible {
            (
                "Pro přátele jsi offline. Členové společné místnosti tě dál vidí.",
                c.sub,
            )
        } else if self.alerts.quiet {
            (
                "Nerušit je zapnuté. Příchozí hovory se odmítnou a zprávy přijdou tiše.",
                c.sub,
            )
        } else {
            (
                "Stav vidí jen přátelé. Kontakty se ukládají na tomto zařízení.",
                c.sub,
            )
        };
        let info = r.with_min_y(body.bottom()).shrink2(vec2(15., 0.));
        p.hline(r.x_range(), body.bottom(), Stroke::new(1_f32, c.border));
        fit_text(&p, info, message, 13., color);
        ui.allocate_rect(info, Sense::hover())
            .on_hover_text(message);
    }

    fn people_rows(&self) -> Vec<PersonRow> {
        let mut rows = Vec::new();
        let messages = self.social.conversations;
        let picking = self.social.recipient_query.is_some();
        for (&key, person) in &self.social.book.people {
            let group = match person.relation {
                Relation::Incoming => Group::Incoming,
                Relation::Sent => Group::Sent,
                Relation::Friend => Group::Friends,
            };
            let chat = self.social.links.get(&key);
            let stamp = chat.and_then(|chat| chat.pages.latest_stamp(&chat.messages));
            if messages {
                let active = self.social.chosen == Some(key) || stamp.is_some();
                let pending = chat.is_some_and(|chat| {
                    chat.unread > 0
                        || !chat.draft.is_empty()
                        || chat.attachment.count() > 0
                        || chat.opening.is_some()
                });
                if group != Group::Friends || !(active || pending || picking) {
                    continue;
                }
            }
            let name = self
                .room
                .members
                .values()
                .find(|m| m.profile == Some(key))
                .map_or_else(|| person.name.clone(), |m| m.name.clone());
            rows.push(PersonRow {
                key,
                name,
                group,
                stamp,
            });
        }
        if picking {
            rows.sort_by(|a, b| a.name.cmp(&b.name));
        } else if messages {
            rows.sort_by(|a, b| b.stamp.cmp(&a.stamp).then_with(|| a.name.cmp(&b.name)));
        } else {
            for (&id, m) in &self.room.members {
                if let Some(key) = m.profile
                    && Some(id) != self.me
                    && Some(key) != self.social.book.owner
                    && !rows.iter().any(|e| e.key == key)
                {
                    rows.push(PersonRow {
                        key,
                        name: m.name.clone(),
                        group: Group::Room,
                        stamp: None,
                    });
                }
            }
            rows.sort_by(|a, b| (a.group, &a.name).cmp(&(b.group, &b.name)));
        }
        let query = quick_find::fold(self.social.list_query());
        if !query.is_empty() {
            rows.retain(|row| {
                quick_find::fold(&row.name).contains(&query)
                    || self
                        .social
                        .book
                        .people
                        .get(&row.key)
                        .is_some_and(|p| quick_find::fold(&p.name).contains(&query))
            });
        }
        rows
    }

    fn person_avatar(
        &mut self,
        ui: &Ui,
        at: Pos2,
        size: f32,
        key: Profile,
        name: &str,
        dot: Color32,
    ) {
        let picture = self
            .social
            .links
            .get(&key)
            .and_then(|chat| chat.names.avatar(&key))
            .or_else(|| self.media.names.avatar(&key));
        if !self.media.portraits.draw(ui, at, size, picture) {
            avatar_sized(ui.painter(), at, name, u32::from(key[0]), size);
        }
        let corner = at + Vec2::splat(size * 0.43);
        ui.painter().circle_filled(corner, 6., swatch().bg);
        ui.painter().circle_filled(corner, 4.5, dot);
    }

    fn can_dial_contact(&self, key: Profile) -> bool {
        self.social.call.is_none()
            && !self.line_busy()
            && self.social.links.get(&key).is_some_and(|c| {
                c.connected && matches!(c.presence, Some((Presence::Online | Presence::Away, _)))
            })
    }

    fn friend_list(&mut self, ui: &mut Ui, r: Rect) -> bool {
        let rows = self.people_rows();
        let has_rows = !rows.is_empty();
        let messages = self.social.conversations;
        let picking = self.social.recipient_query.is_some();
        let searching = !self.social.list_query().is_empty();
        // Filtering contacts must never switch the recipient of an open chat.
        let selected = if messages {
            self.social.chosen.is_some_and(|key| {
                self.social
                    .book
                    .people
                    .get(&key)
                    .is_some_and(|person| person.relation == Relation::Friend)
            })
        } else {
            rows.iter().any(|row| Some(row.key) == self.social.chosen)
        };
        if !selected {
            self.social.chosen = None;
            self.social.removing = None;
            self.social.stopping = None;
            if !messages && let Some(row) = rows.first() {
                self.social.choose(row.key);
            }
        }
        let previews = messages
            && !picking
            && self.alerts.prefs.previews
            && !self.sharing_display()
            && !self.alerts.private;
        let mut list = ui.new_child(UiBuilder::new().max_rect(r));
        list.spacing_mut().item_spacing.y = 2.;
        let reveal = std::mem::take(&mut self.social.reveal_chosen);
        ScrollArea::vertical()
            .id_salt(("friend-list", messages, picking))
            .auto_shrink([false, false])
            .show(&mut list, |ui| {
                let mut last = None;
                if rows.is_empty() {
                    let hint = if searching {
                        "Nikdo neodpovídá hledání."
                    } else if messages && !picking {
                        "Zatím žádné konverzace."
                    } else {
                        "Přátele přidáš ze společné místnosti."
                    };
                    ui.add_space(8.);
                    settings_ui::hint(ui, hint);
                }
                for row in rows {
                    if !messages && last != Some(row.group) {
                        ui.add_space(7.);
                        ui.label(
                            RichText::new(row.group.title().to_uppercase())
                                .size(12.)
                                .color(swatch().sub),
                        );
                        last = Some(row.group);
                    }
                    let (tile, _) = ui
                        .allocate_exact_size(vec2(ui.available_width() - 6., 58.), Sense::hover());
                    if reveal && self.social.chosen == Some(row.key) {
                        ui.scroll_to_rect(tile, None);
                    }
                    if ui.is_rect_visible(tile) {
                        self.person_row(ui, tile, &row, previews);
                    }
                }
            });
        has_rows
    }

    fn person_row(&mut self, ui: &mut Ui, tile: Rect, row: &PersonRow, previews: bool) {
        let picking = self.social.recipient_query.is_some();
        let messages = self.social.conversations && !picking;
        let key = row.key;
        let c = swatch();
        let active = !picking && self.social.chosen == Some(key);
        let callable = messages && !active && self.can_dial_contact(key);
        let r = if callable {
            tile.with_max_x(tile.right() - 34.)
        } else {
            tile
        };
        let hit = ui
            .interact(r, ui.id().with(("person", key)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(identity::fingerprint(&key));
        hit.widget_info(|| {
            WidgetInfo::selected(
                WidgetType::SelectableLabel,
                hit.enabled(),
                active,
                &row.name,
            )
        });
        let p = ui.painter();
        navigation_row(p, r, &hit, active);
        let chat = self.social.links.get(&key);
        let (status, dot) = row.group.state(chat);
        let unread = if messages {
            chat.map_or(0, |chat| chat.unread)
        } else {
            0
        };
        let preview = if previews {
            chat.and_then(|chat| chat.pages.latest_preview(&chat.messages))
        } else {
            None
        };
        let subtitle = if messages && row.stamp.is_none() {
            "Nová konverzace"
        } else {
            preview.as_deref().unwrap_or(status)
        };
        self.person_avatar(
            ui,
            r.left_center() + vec2(25., 0.),
            34.,
            key,
            &row.name,
            dot,
        );
        let title = rect(r.left() + 51., r.top() + 7., r.width() - 59., 22.);
        let mut name = title;
        if messages && let Some(stamp) = row.stamp {
            let (_, time) = bubbles::local_time(stamp);
            name = title.with_max_x(title.right() - 43.);
            center(p, title.right_center() - vec2(16., 0.), &time, 12., c.sub);
        }
        fit_text(p, name, &row.name, 15., c.text);
        let line = title.translate(vec2(0., 21.));
        let content = if unread > 0 {
            badge(p, line.right_center(), unread, c.accent);
            line.with_max_x(line.right() - 36.)
        } else {
            line
        };
        fit_text(
            p,
            content,
            subtitle,
            13.,
            if previews { c.sub } else { dot },
        );
        if hit.clicked() && picking {
            self.quick_message(key);
        } else if hit.clicked() {
            self.social.choose(key);
        }
        if callable {
            let mut action = ui.new_child(UiBuilder::new().id_salt(("dial", key)).max_rect(tile));
            let call =
                Rect::from_center_size(tile.right_center() - vec2(16., 0.), Vec2::splat(32.));
            let hint = format!("Volat · {}", row.name);
            let dial = button_response(&mut action, call, "", None, Color32::TRANSPARENT, c.accent);
            dial.widget_info(|| WidgetInfo::labeled(WidgetType::Button, dial.enabled(), &hint));
            if hit.hovered() || hit.has_focus() || dial.hovered() || dial.has_focus() {
                icon(action.painter(), call.center(), Icon::Phone, c.accent);
            }
            if dial.on_hover_text(hint).clicked() {
                // Touchscreens cannot reveal the hover action before the tap.
                // Open the chat and let the visible header button start a call.
                if ui.input(|i| {
                    i.events
                        .iter()
                        .any(|e| matches!(e, eframe::egui::Event::Touch { .. }))
                }) {
                    self.social.choose(key);
                } else {
                    self.dial(key);
                }
            }
        }
    }

    fn contact_detail(&mut self, ui: &mut Ui, r: Rect, has_rows: bool) {
        let c = swatch();
        let p = ui.painter().clone();
        let messages = self.social.conversations;
        let picking = self.social.recipient_query.is_some();
        let Some(key) = self.social.chosen.filter(|_| !picking) else {
            let at = r.center();
            icon(
                &p,
                at - vec2(0., 52.),
                if messages { Icon::Chat } else { Icon::Members },
                c.accent,
            );
            let has_contacts = self.quick_friends().next().is_some();
            center(
                &p,
                at - vec2(0., 15.),
                if picking || (messages && has_contacts && !has_rows) {
                    "Nová zpráva"
                } else if messages && has_contacts {
                    "Vyber konverzaci"
                } else if messages {
                    "Soukromé zprávy"
                } else {
                    "Najdi přátele v místnosti"
                },
                20.,
                c.text,
            );
            let hint = if !messages || !has_contacts {
                "V místnosti můžeš požádat o přátelství."
            } else if picking {
                "Vlevo vyber příjemce."
            } else {
                "Novou zprávu začneš tužkou vedle hledání."
            };
            center(&p, at + vec2(0., 18.), hint, 14., c.sub);
            return;
        };
        let current = self.room.members.values().find(|m| m.profile == Some(key));
        let person = self.social.book.people.get(&key).cloned();
        let name = current
            .map(|m| m.name.clone())
            .or_else(|| person.as_ref().map(|e| e.name.clone()))
            .unwrap_or_default();
        let chat = self.social.links.get(&key);
        let (status, dot) = match person.as_ref().map(|person| person.relation) {
            Some(Relation::Friend) => remote(chat),
            Some(Relation::Incoming) => Group::Incoming.state(chat),
            Some(Relation::Sent) => Group::Sent.state(chat),
            None => Group::Room.state(chat),
        };
        let center_x = r.center().x;
        let y = if messages {
            r.top()
        } else {
            r.center().y - 134.
        };
        let label = if messages {
            let right = if self.can_dial_contact(key) {
                let call = rect(r.right() - 98., y + 4., 98., 36.);
                if button(ui, call, "Volat", Some(Icon::Phone), c.selected, c.accent) {
                    self.dial(key);
                }
                call.left() - 10.
            } else {
                r.right()
            };
            self.person_avatar(ui, pos2(r.left() + 19., y + 22.), 36., key, &name, dot);
            rect(r.left() + 48., y, right - r.left() - 48., 24.)
        } else {
            let note = chat
                .and_then(|chat| chat.presence.as_ref())
                .filter(|(state, note)| *state != Presence::Invisible && !note.is_empty())
                .map_or_else(
                    || status.to_owned(),
                    |(_, note)| format!("{status} · {note}"),
                );
            self.person_avatar(ui, pos2(center_x, y + 32.), 64., key, &name, dot);
            let line = rect(r.left(), y + 110., r.width(), 22.);
            centered_line(ui, line, &note, 14., dot);
            rect(r.left(), y + 78., r.width(), 27.)
        };
        if messages {
            fit_text(&p, label, &name, 19., c.text);
        } else {
            centered_line(ui, label, &name, 21., c.text);
        }
        let id = if messages {
            rect(label.left(), y + 25., label.width().min(166.), 20.)
        } else {
            rect(center_x - 81., y + 138., 162., 24.)
        };
        let fp = identity::fingerprint(&key);
        let copy = ui
            .interact(id, ui.id().with(("profile", key)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("{fp}\nKliknutím zkopíruješ veřejný klíč."));
        copy.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                copy.enabled(),
                "Zkopírovat veřejný klíč",
            )
        });
        let (fill, edge) = controls::interaction(&copy, Color32::TRANSPARENT, Color32::TRANSPARENT);
        panel(&p, id.expand2(vec2(2., 0.)), 6, fill, edge);
        controls::reveal(&p, &copy, id);
        let short = format!("ID · {}", identity::short(&key));
        if messages {
            fit_text(&p, id, &short, 12., c.sub);
        } else {
            center(&p, id.center(), &short, 12., c.sub);
        }
        if copy.clicked() {
            ui.ctx().copy_text(fp);
        }
        if messages {
            if self.social.links.contains_key(&key) {
                self.private_chat(ui, r.with_min_y(y + 48.), key);
            } else {
                center(&p, r.center(), "Připravuji konverzaci…", 15., c.sub);
            }
            return;
        }
        let b = |dx, width| rect(center_x - 137.5 + dx, y + 180., width, 36.);
        match person {
            None => {
                if button(
                    ui,
                    b(50.5, 174.),
                    "Poslat žádost",
                    Some(Icon::Plus),
                    c.accent,
                    c.ink,
                ) {
                    let secret = rand::random();
                    if self.social.store(|book| {
                        book.people.insert(
                            key,
                            Contact {
                                name,
                                secret,
                                relation: Relation::Sent,
                            },
                        );
                    }) {
                        self.send_to_contact(key, Signal::Offer(secret));
                    }
                }
            }
            Some(person) if person.relation != Relation::Friend => {
                let incoming = person.relation == Relation::Incoming;
                if button(
                    ui,
                    b(0., 135.),
                    if incoming {
                        "Přijmout"
                    } else {
                        "Znovu poslat"
                    },
                    None,
                    swatch().accent,
                    swatch().ink,
                ) {
                    if incoming {
                        if self.social.store(|book| {
                            book.people.get_mut(&key).unwrap().relation = Relation::Friend;
                        }) {
                            self.send_to_contact(key, Signal::Accept(person.secret));
                        }
                    } else if !self.send_to_contact(key, Signal::Offer(person.secret)) {
                        self.social.error =
                            "Žádost se odešle, až budete ve společné místnosti.".into();
                    }
                }
                if button(
                    ui,
                    b(145., 130.),
                    if incoming {
                        "Odmítnout"
                    } else {
                        "Zrušit žádost"
                    },
                    None,
                    swatch().field,
                    ROSE,
                ) && self.social.store(|b| {
                    b.people.remove(&key);
                }) {
                    self.send_to_contact(
                        key,
                        if incoming {
                            Signal::Decline(person.secret)
                        } else {
                            Signal::Cancel(person.secret)
                        },
                    );
                    self.social.chosen = None;
                }
            }
            Some(person) => {
                if self.social.removing == Some(key) {
                    centered_line(
                        ui,
                        rect(r.left(), y + 172., r.width(), 26.),
                        "Odebrat kontakt a zavřít soukromé spojení?",
                        15.,
                        swatch().text,
                    );
                    if button(
                        ui,
                        b(0., 128.).translate(vec2(0., 47.)),
                        "Odebrat",
                        None,
                        swatch().field,
                        ROSE,
                    ) && self.social.store(|b| {
                        b.people.remove(&key);
                    }) {
                        if self.social.call.as_ref().is_some_and(|c| c.peer == key) {
                            self.finish_direct(true);
                        }
                        self.social.send(key, Signal::Decline(person.secret));
                        if let Some(mut chat) = self.social.links.remove(&key)
                            && let Err(error) = chat.downloads.clear()
                        {
                            self.social.error = error;
                        }
                        self.social.chosen = None;
                        self.social.removing = None;
                    }
                    if button(
                        ui,
                        b(140., 104.).translate(vec2(0., 47.)),
                        "Zpět",
                        None,
                        swatch().field,
                        swatch().sub,
                    ) {
                        self.social.removing = None;
                    }
                    return;
                }
                let call = self.can_dial_contact(key);
                if button(
                    ui,
                    b(if call { 9. } else { 72.5 }, 130.),
                    "Napsat",
                    Some(Icon::Edit),
                    c.accent,
                    c.ink,
                ) {
                    self.quick_message(key);
                }
                if call
                    && button(
                        ui,
                        b(148., 118.),
                        "Volat",
                        Some(Icon::Phone),
                        c.field,
                        c.text,
                    )
                {
                    self.dial(key);
                }
                if button(
                    ui,
                    b(48., 179.).translate(vec2(0., 51.)),
                    "Odebrat z přátel",
                    Some(Icon::Trash),
                    Color32::TRANSPARENT,
                    c.sub,
                ) {
                    self.social.removing = Some(key);
                    self.social.stopping = None;
                }
            }
        }
    }
}

#[test]
fn people_rows_keep_requests_out_of_messages_and_filter_czech_names() {
    let mut app = BitWave::default();
    for (id, name, relation) in [
        (1, "Žaneta", Relation::Friend),
        (2, "Řehoř", Relation::Incoming),
        (3, "Přemek", Relation::Sent),
    ] {
        app.social.book.people.insert(
            [id; 32],
            Contact {
                name: name.into(),
                secret: [id; 24],
                relation,
            },
        );
    }
    let names = |app: &BitWave| {
        app.people_rows()
            .into_iter()
            .map(|row| row.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&app), ["Řehoř", "Žaneta", "Přemek"]);
    app.social.query = " REHOR ".into();
    assert_eq!(names(&app), ["Řehoř"]);
    app.social.query.clear();
    app.social.conversations = true;
    assert!(names(&app).is_empty());
    app.social.choose([1; 32]);
    app.social.query = "zane".into();
    assert_eq!(names(&app), ["Žaneta"]);
}

#[test]
fn people_rows_sort_by_latest_message_and_respect_preview_privacy() {
    let mut app = BitWave::direct_fixture();
    let bob = app.social.chosen.take().unwrap();
    let eva = [7; 32];
    app.social.book.people.insert(
        eva,
        Contact {
            name: "Eva".into(),
            secret: rand::random(),
            relation: Relation::Friend,
        },
    );
    assert_eq!(app.people_rows().len(), 1);
    app.ensure_links();
    let older = app.social.links.get_mut(&bob).unwrap();
    older.unread = 2;
    let mut next = older.messages.pop_back().unwrap();
    next.body = "Ukázka".into();
    next.mine = false;
    next.key = eva;
    let newer = app.social.links.get_mut(&eva).unwrap();
    newer.pages.receive(&mut newer.messages, next, eva, false);
    let rows = app.people_rows();
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].key, rows[1].key), (eva, bob));
    app.alerts.private = false;
    let ctx = Context::default();
    let draw = |app: &mut BitWave| {
        ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                app.friend_list(ui, rect(10., 10., 320., 360.));
            });
        })
        .shapes
        .iter()
        .any(|shape| matches!(&shape.shape, Shape::Text(t) if t.galley.text() == "Ukázka"))
    };
    app.alerts.prefs.previews = true;
    assert!(draw(&mut app));
    app.alerts.prefs.previews = false;
    assert!(!draw(&mut app));
    assert!(app.social.chosen.is_none());
    assert_eq!(app.private_unread(), 2);
}

impl BitWave {
    fn private_chat(&mut self, ui: &mut Ui, r: Rect, key: Profile) {
        let p = ui.painter().clone();
        let info = r.with_max_y(r.top() + 24.);
        let options = self.preferences.chat;
        let policy = self.receipt_policy(false);
        let exposed = self.exposed_conversation() == Some(key) && ui.is_enabled();
        let visible = exposed && self.alerts.focused;
        self.social.editing(Some(key), options.keep_drafts);
        let chat = self.social.links.get_mut(&key).unwrap();
        if let Some(id) = self.social.stopping {
            if !chat.confirm_stop(ui, r, id) {
                self.social.stopping = None;
                ui.ctx().request_repaint();
            }
            return;
        }
        chat.typing.prune();
        let (label, color) = remote(Some(chat));
        let subtitle = match &chat.presence {
            Some((_, note)) if !note.is_empty() => format!("{label}  ·  {note}"),
            _ if label == "Offline" => "Offline  ·  Zprávy se doručí po spojení.".into(),
            _ => format!("{label}  ·  Soukromá konverzace"),
        };
        let title = chat.pages.header(ui, info, &chat.session, chat.unread);
        fit_text(&p, title, &subtitle, 13., color);
        ui.allocate_rect(title, Sense::hover())
            .on_hover_text(subtitle);
        let downloads_height = if chat.downloads.is_empty() { 0. } else { 50. };
        let available = chat.attachment.available() && chat.opening.is_none();
        let count = chat.attachment.count();
        let pending = count > 0;
        let layout = composer::Controls::for_width(r.width());
        let wide = r.width() >= 410.;
        let send_width = if pending && wide { 166. } else { layout.send };
        let left = if !available {
            0.
        } else if pending || !wide {
            layout.attach
        } else {
            104.
        };
        let editor_id = ui.make_persistent_id(("dm-edit", key));
        let smile_width = if r.width() - send_width - left >= 174. {
            layout.emoji
        } else {
            0.
        };
        let bottom = r.bottom() - composer::FOOTER;
        let mut editor = options.measure_frame(
            ui,
            editor_id,
            &chat.draft,
            vec2(
                r.width(),
                r.height() - 160. - chat.attachment.height() - downloads_height,
            ),
            if layout.compact && available && smile_width > 0. {
                layout.insets(true)
            } else {
                vec2(left + 10., send_width + smile_width + 6.)
            },
            self.room.sharing.is_some() || self.sharing.is_some(),
        );
        let attachment_row = (chat.attachment.height() > 0.).then(|| {
            let base = r
                .with_min_y(bottom - composer::ROW - chat.attachment.height())
                .with_max_y(bottom - composer::ROW - 6.);
            editor.attachment_row(ui, base)
        });
        let edit = r
            .with_min_y(bottom - composer::ROW - editor.extra)
            .with_max_y(bottom);
        let controls = editor.controls(edit);
        let list = r
            .with_min_y(info.bottom() + 7.)
            .with_max_y(edit.top() - 6. - chat.attachment.height() - downloads_height);
        p.hline(
            r.x_range(),
            info.bottom() + 3.,
            Stroke::new(1_f32, swatch().border),
        );
        let mut body = ui.new_child(UiBuilder::new().max_rect(list));
        body.set_clip_rect(list);
        if chat.messages.is_empty() {
            center(
                &p,
                list.center(),
                "Napiš první soukromou zprávu",
                16.,
                swatch().sub,
            );
        }
        let reading = visible && list.is_positive() && ui.is_rect_visible(list);
        chat.delivery.begin(ui, policy, reading);
        let mut date = None;
        let mut save = None;
        let mut stop = None;
        let start = Instant::now();
        let layouts = &mut self.social.layouts;
        layouts.begin(ui);
        let images = &mut self.social.images;
        chat.pages
            .show(&mut body, key, &chat.session, &chat.messages, |ui, m| {
                let (day, at) = bubbles::local_time(m.stamp);
                if day != date {
                    date = day;
                    if let Some(d) = day {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(d.format("%d. %m. %Y").to_string())
                                    .size(12.)
                                    .color(swatch().sub),
                            );
                        });
                    }
                }
                let mine = m.key != key;
                let file = m.details.file.as_ref().filter(|_| !m.details.deleted);
                let picture = m
                    .image
                    .as_ref()
                    .filter(|_| !m.details.deleted && file.is_none());
                let content = if m.details.deleted {
                    "Zpráva byla smazána".into()
                } else if m.details.missing_image && picture.is_none() {
                    format!("Obrázek není dostupný\n{}", m.body)
                } else if file.is_none()
                    && picture.is_none()
                    && let Some((old, caption)) = media::legacy_caption(&m.body)
                {
                    if caption.is_empty() {
                        old.label().to_owned()
                    } else {
                        format!("{}\n{caption}", old.label())
                    }
                } else {
                    m.body.clone()
                };
                let galley = layouts
                    .get(
                        ui,
                        ui.id().with(("dm-body", m.details.id)),
                        &content,
                        swatch().text,
                        list.width() * 0.72 - 24.,
                        options.format,
                        m.details.markdown && !m.details.deleted,
                    )
                    .chat(ui);
                let ver = crate::net::receipts::Revision::of(m);
                let fw = chat.delivery.width(ver, mine && !m.details.deleted);
                let expanded = if mine && !m.details.deleted {
                    chat.delivery.height(ver)
                } else {
                    0.
                };
                let inline = picture.is_none()
                    && file.is_none()
                    && galley.size().y <= swatch().message_size * 1.72
                    && !content.contains('\n')
                    && galley.size().x + fw + 36. <= list.width() * 0.72;
                let photo_size = picture.map(|bytes| {
                    let max_width = list.width() * 0.72;
                    let max_height = (list.height() - 110.).clamp(88., 210.);
                    images.preview_size(
                        bytes,
                        vec2(
                            (max_width - 24.).max(1.),
                            (max_width * 0.56).clamp(88., max_height),
                        ),
                    )
                });
                let width = if let Some(size) = photo_size {
                    size.x.max(galley.size().x).max(fw) + 24.
                } else if file.is_some() {
                    list.width() * 0.72
                } else if inline {
                    galley.size().x + fw + 36.
                } else {
                    (galley.size().x + 24.).max(fw + 24.)
                };
                let caption = if content.is_empty() {
                    0.
                } else {
                    galley.size().y
                };
                let can_stop = attachments::can_stop(m);
                let extra = if let Some(size) = photo_size {
                    size.y + 6.
                } else if can_stop {
                    60.
                } else if file.is_some() {
                    48.
                } else {
                    0.
                };
                let (line, _) = ui.allocate_exact_size(
                    vec2(
                        list.width() - 12.,
                        caption + extra + expanded + if inline { 18. } else { 41. },
                    ),
                    Sense::hover(),
                );
                if ui.is_rect_visible(line) {
                    let tile = crate::app::bubbles::message_bounds(
                        line.with_max_y(line.bottom() - expanded),
                        width,
                        mine,
                        0.,
                    );
                    let x = tile.left();
                    let p = ui.painter().clone();
                    p.rect_filled(
                        tile,
                        8,
                        if swatch().chat_style == ChatStyle::Minimal {
                            Color32::TRANSPARENT
                        } else if mine {
                            swatch().selected
                        } else {
                            swatch().field
                        },
                    );
                    if caption > 0. {
                        let pos = tile.min + vec2(12., 9.);
                        galley.show(ui, pos, &content, None);
                    }
                    if let (Some(bytes), Some(size)) = (picture, photo_size) {
                        let x = if mine {
                            tile.right() - size.x - 12.
                        } else {
                            tile.left() + 12.
                        };
                        let area = Rect::from_min_size(pos2(x, tile.top() + caption + 9.), size);
                        if ui.is_rect_visible(area) {
                            images.paint(
                                ui,
                                area,
                                bytes,
                                mine,
                                Some(Id::new(("dm-photo", key, m.details.id))),
                                exposed,
                            );
                        }
                    }
                    let y = if inline {
                        tile.center().y
                    } else {
                        tile.bottom() - 14.
                    };
                    let mut profiles = delivery::Profiles {
                        names: &chat.names,
                        cache: &mut chat.portraits,
                    };
                    chat.delivery.rows(
                        ui,
                        rect(line.left(), tile.bottom(), line.width() - 9., expanded),
                        ver,
                        &mut profiles,
                    );
                    chat.delivery.footer(
                        ui,
                        rect(tile.right() - fw - 9., y - 11., fw, 22.),
                        ver,
                        mine && !m.details.deleted,
                        &at,
                        &mut profiles,
                    );
                    if !mine && !m.details.deleted {
                        chat.delivery
                            .observe(ui, ver, m.key, tile, galley.is_folded());
                    }
                    if let Some(file) = file {
                        let row = rect(x + 6., tile.top() + caption + 9., width - 12., 44.);
                        let mut child = ui.new_child(
                            UiBuilder::new()
                                .id_salt((key, m.details.id))
                                .max_rect(row.with_max_y(tile.bottom())),
                        );
                        let queued = chat.downloads.has(m.details.id);
                        if attachments::offer(&mut child, row, file, !queued) {
                            save = Some((m.details.id, file.clone()));
                        }
                        if can_stop
                            && button(
                                &mut child,
                                rect(row.left(), row.bottom() + 6., 144., 28.),
                                "Ukončit sdílení",
                                None,
                                swatch().input,
                                ROSE,
                            )
                        {
                            stop = Some(m.details.id);
                        }
                    }
                }
                line
            });
        layouts.finish(ui, start);
        if reading && chat.pages.at_end() {
            chat.unread = 0;
        }
        let notice = r.with_min_y(bottom);
        let mut show_hint = false;
        let problem = chat.pages.error().unwrap_or(&chat.problem);
        if !problem.is_empty() {
            fit_text(&p, notice, problem, 12., ROSE);
            ui.allocate_rect(notice, Sense::hover())
                .on_hover_text(problem);
        } else if chat.opening.is_some() {
            fit_text(&p, notice, "Připravuji náhled…", 12., swatch().sub);
        } else if chat.attachment.image_only() {
            fit_text(
                &p,
                notice,
                if count > 1 {
                    "Popisek patří k prvnímu obrázku."
                } else {
                    "Obrázek se odešle přímo ve zprávě."
                },
                12.,
                swatch().sub,
            );
        } else if count > 1 {
            fit_text(
                &p,
                notice,
                &format!(
                    "Přílohy: {count}  ·  Popisek patří k první příloze. Pro stažení zůstaň online."
                ),
                12.,
                swatch().sub,
            );
        } else if pending {
            fit_text(
                &p,
                notice,
                "Pro stažení zůstaň online a původní soubor nepřesouvej ani neměň.",
                12.,
                swatch().sub,
            );
        } else if chat
            .delivery
            .sending
            .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
        {
            chat.delivery
                .spinner(ui, pos2(r.left() + 6., notice.center().y));
            text(
                &p,
                r.left() + 19.,
                notice.center().y,
                "Odesílám…",
                13.,
                swatch().accent,
            );
        } else if chat.typing.remote.contains_key(&key) {
            text(
                &p,
                r.left(),
                notice.center().y,
                "Píše…",
                13.,
                swatch().accent,
            );
        } else {
            show_hint = true;
        }
        let ui = &mut ui.new_child(UiBuilder::new().id_salt(("dm-controls", key)).max_rect(r));
        if downloads_height > 0. {
            let row = rect(r.left(), list.bottom() + 3., r.width(), 44.);
            chat.downloads.bar(ui, row);
        }
        if let Some(row) = attachment_row {
            chat.attachment_row(ui, row, exposed);
        }
        editor.paint_frame(ui, edit);
        let send = controls.with_min_x(r.right() - send_width);
        let attach_slot = controls.with_max_x(controls.left() + left).shrink(4.);
        let attach = available
            && if pending || !wide {
                icon_button(
                    ui,
                    attach_slot,
                    Icon::Plus,
                    if pending {
                        "Přidat další přílohy"
                    } else {
                        "Přiložit soubory"
                    },
                    swatch().card,
                    swatch().sub,
                )
            } else {
                button(
                    ui,
                    attach_slot,
                    "Soubor",
                    Some(Icon::Plus),
                    swatch().card,
                    swatch().sub,
                )
            };
        if available {
            p.vline(
                controls.left() + left,
                controls.center().y - 14.0..=controls.center().y + 14.,
                Stroke::new(1_f32, swatch().border),
            );
        }
        let smile = rect(
            send.left() - smile_width,
            controls.top() + 4.,
            smile_width,
            40.,
        );
        let mut menu_paste = false;
        let mut paste = self.social.paste.take().filter(|(peer, _)| {
            *peer == key
                && visible
                && ui.is_enabled()
                && ui.memory(|m| m.has_focus(editor_id))
                && ui.input(|i| i.focused)
                && !crate::net::media_blocked()
        });
        if let Some((_, seq)) = paste {
            if available {
                media::prefer_media(ui.ctx(), seq);
            }
            if ui.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, eframe::egui::Event::Paste(_)))
            }) {
                paste = None;
            }
        }
        let (draft, enter) = editor.show(
            ui,
            edit,
            &mut chat.draft,
            if pending {
                "Popisek (nepovinný)…"
            } else {
                "Soukromá zpráva…"
            },
            exposed && chat.opening.is_none(),
            spell::Input::new(
                &mut self.spellbook,
                self.tab_id,
                std::iter::once(self.name.clone())
                    .chain(self.social.book.people.get(&key).map(|p| p.name.clone()))
                    .collect(),
            )
            .with_paste((available && visible).then_some(&mut menu_paste)),
        );
        if show_hint && exposed {
            options.paint_hint(ui, notice, &draft, &chat.draft);
        }
        if menu_paste && visible {
            paste = Some((key, media::clipboard_sequence()));
        }
        if smile_width > 0.
            && icon_button(
                ui,
                smile,
                Icon::Smile,
                "Emoji a GIFy Windows · Win + .",
                swatch().card,
                swatch().sub,
            )
            && visible
        {
            draft.request_focus();
            if !crate::emoji::open() {
                chat.problem = "Panel Windows otevřeš přes Win + .".into();
            }
        }
        let drop = ui.input_mut(|i| {
            if exposed && i.pointer.hover_pos().is_some_and(|p| r.contains(p)) {
                std::mem::take(&mut i.raw.dropped_files)
            } else {
                Vec::new()
            }
        });
        if let Some(id) = stop {
            self.social.stopping = Some(id);
        } else if let Some((id, meta)) = save {
            chat.save_file(id, &meta);
        } else if (paste.is_some() || !drop.is_empty())
            && ui.is_enabled()
            && !crate::net::media_blocked()
        {
            if !available {
                chat.problem = "Počkej na dokončení odesílání příloh.".into();
            } else if let Some((_, sequence)) = paste {
                chat.prepare(ui.ctx(), move |cap| media::read_clipboard(sequence, cap));
            } else {
                match drop
                    .into_iter()
                    .map(|item| item.path)
                    .collect::<Option<Vec<_>>>()
                {
                    Some(paths) if !paths.iter().any(|p| crate::updates::is_package(p)) => {
                        chat.prepare_files(ui.ctx(), paths)
                    }
                    _ => chat.problem = "Přetáhni soubory bez balíčků aktualizací.".into(),
                }
            }
            draft.request_focus();
        } else if attach {
            match crate::files::choose_many() {
                Ok(paths) if !crate::net::media_blocked() => chat.prepare_files(ui.ctx(), paths),
                Err(error) => chat.problem = error.to_string(),
                _ => {}
            }
        } else if chat.opening.is_some() {
            ui.put(send, eframe::egui::Spinner::new());
        } else if chat.draft.chars().count() > CHAT_LIMIT {
            match formatting::overflow(
                ui,
                &draft,
                &chat.draft,
                !pending && available && !crate::net::media_blocked(),
            ) {
                formatting::Overflow::Split => {
                    if !formatting::split(&mut chat.draft, |s| chat.session.action(Action::Chat(s)))
                    {
                        chat.problem = "Zbývající části zprávy zůstaly v editoru.".into();
                    }
                }
                formatting::Overflow::File(path) => {
                    chat.stage_files(vec![path]);
                    if chat.attachment.count() > 0 {
                        chat.draft.clear()
                    }
                }
                formatting::Overflow::Error(e) => chat.problem = e,
                formatting::Overflow::Keep => {}
            }
        } else {
            let count = chat.attachment.count();
            let ready = composer::can_send(
                &chat.draft,
                count,
                exposed && ui.is_enabled() && !crate::net::media_blocked(),
            );
            let label = if count > 1 {
                "Odeslat vše"
            } else if chat.attachment.image_only() {
                "Odeslat obrázek"
            } else if count > 0 {
                "Odeslat soubor"
            } else {
                "Odeslat zprávu"
            };
            let clicked = composer::send_button(
                ui,
                send,
                ready,
                if count > 0 && wide { label } else { "" },
                label,
            );
            if ready && (clicked || enter) {
                if count > 0 {
                    chat.confirm_file();
                } else if chat.session.action(Action::Chat(chat.draft.clone())) {
                    chat.delivery.sending = Some(Instant::now());
                    chat.draft.clear();
                    chat.problem.clear();
                } else {
                    chat.problem = "Zprávu se nepodařilo odeslat. Zkus to znovu.".into();
                }
                draft.request_focus();
            }
        }
        if !chat.delivery.retry(Some(&chat.session)) {
            chat.problem = "Odeslání opakuj později.".into();
        }
        chat.typing.update(
            &chat.session,
            Some(key),
            chat.connected
                && visible
                && self.social.book.status != Presence::Invisible
                && draft.has_focus()
                && composer::has_text(&chat.draft),
            draft.changed(),
        );
    }

    pub(in crate::app) fn direct_bar(&mut self, ui: &mut Ui, r: Rect) {
        let Some(call) = &self.social.call else {
            return;
        };
        let phase = call.phase;
        let peer = call.peer;
        let name = &self.social.book.people[&peer].name;
        let elapsed = call.since.elapsed().as_secs();
        let title = match phase {
            Phase::Incoming => format!("Volá {name}"),
            Phase::Outgoing => format!("Vyzvánění · {name}"),
            Phase::Active => format!("{name}  ·  {}:{:02}", elapsed / 60, elapsed % 60),
        };
        ui.painter().rect_filled(r, radius(10), swatch().selected);
        let reserve = if phase == Phase::Active { 416. } else { 360. };
        let title_rect = rect(r.left() + 15., r.top(), (r.width() - reserve).max(0.), r.height());
        let hit = ui
            .allocate_rect(title_rect, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, hit.enabled(), &title));
        let (fill, edge) = controls::interaction(&hit, Color32::TRANSPARENT, Color32::TRANSPARENT);
        panel(
            ui.painter(),
            title_rect.expand2(vec2(5., 0.)),
            8,
            fill,
            edge,
        );
        controls::reveal(ui.painter(), &hit, title_rect);
        fit_text(ui.painter(), title_rect, &title, 16., swatch().text);
        if hit.clicked() {
            self.quick_message(peer);
        }
        let b = |dx, width| rect(r.right() - dx, r.top() + 7., width, 34.);
        if phase == Phase::Incoming
            && button(
                ui,
                b(238., 106.),
                "Přijmout",
                Some(Icon::Phone),
                swatch().accent,
                swatch().ink,
            )
        {
            self.answer_direct();
        }
        if phase == Phase::Active {
            self.mixer_button(ui, b(392., 40.), false);
            let mic = self.active_mic();
            let text = if self.keys.config.ptt {
                if self.unavailable() {
                    "Nastavit PTT"
                } else if self.keys.blocked {
                    "Povolit PTT"
                } else {
                    "Blokovat PTT"
                }
            } else if mic {
                "Ztlumit"
            } else {
                "Zapnout mikrofon"
            };
            if button(
                ui,
                b(345., 164.),
                text,
                Some(if mic { Icon::Mic } else { Icon::Mute }),
                swatch().field,
                if mic { swatch().accent } else { swatch().text },
            ) {
                if self.keys.config.ptt && self.unavailable() {
                    self.open_tab(Tab::Shortcuts);
                } else {
                    self.toggle_mic();
                }
            }
            let silent = self.voice_settings.silent();
            if button(
                ui,
                b(174., 40.),
                "",
                Some(if silent { Icon::Silent } else { Icon::Speaker }),
                swatch().field,
                if silent { ROSE } else { swatch().text },
            ) {
                self.toggle_sound();
            }
        }
        if button(
            ui,
            b(126., 118.),
            if phase == Phase::Incoming {
                "Odmítnout"
            } else {
                "Ukončit"
            },
            Some(Icon::Phone),
            swatch().field,
            ROSE,
        ) {
            self.finish_direct(true);
        }
    }
}
