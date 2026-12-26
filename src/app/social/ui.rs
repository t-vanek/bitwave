use super::*;

fn state(p: Presence) -> (&'static str, Color32) {
    match p {
        Presence::Online => ("Online", MINT),
        Presence::Away => ("Pryč", Color32::from_rgb(248, 192, 103)),
        Presence::Busy => ("Nerušit", ROSE),
        Presence::Invisible => ("Neviditelný", SUB),
    }
}
fn remote(chat: Option<&Chat>) -> (&'static str, Color32) {
    match chat.and_then(|c| c.presence.as_ref()) {
        Some((Presence::Invisible, _)) | None => ("Offline", SUB),
        Some((s, _)) => state(*s),
    }
}

impl BitWave {
    pub(in crate::app) fn social_button(&mut self, ui: &mut Ui, r: Rect) {
        let n = self.social.count();
        let (title, glyph, color) = match self.social.call.as_ref().map(|c| c.phase) {
            Some(Phase::Incoming) => ("Volá ti".to_owned(), Icon::Phone, MINT),
            Some(Phase::Outgoing) => ("Volám…".to_owned(), Icon::Phone, IRIS),
            Some(Phase::Active) if self.active_mic() => ("Mluvím".into(), Icon::Mic, MINT),
            Some(Phase::Active) => ("Hovor".into(), Icon::Mute, ROSE),
            None if n > 0 => (format!("Přátelé · {}", n.min(99)), Icon::Chat, MINT),
            None => (
                "Přátelé".into(),
                Icon::Chat,
                if self.social.failed { ROSE } else { TEXT },
            ),
        };
        if button(ui, r, &title, Some(glyph), SELECTED, color) {
            self.social.open = true;
            if let Some(k) = self.social.call.as_ref().map(|c| c.peer).or_else(|| {
                self.social
                    .links
                    .iter()
                    .find(|(_, c)| c.unread > 0)
                    .map(|(k, _)| *k)
            }) {
                self.social.choose(k);
            }
        }
        ui.allocate_rect(r, Sense::hover())
            .on_hover_text("Přátelé, soukromé zprávy a hovory");
    }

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
        ComboBox::from_id_salt("my-status")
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
        let edit = bar.add_sized(
            [bar.available_width() - 102., 34.],
            TextEdit::singleline(&mut self.social.note)
                .hint_text("Moje zpráva pro přátele")
                .char_limit(crate::net::social::STATUS_LIMIT),
        );
        if bar.add_sized([90., 34.], Button::new("Uložit")).clicked()
            || changed
            || (edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
        {
            self.set_status(status);
        }
    }

    pub(in crate::app) fn social_ui(&mut self, ctx: &Context) {
        if !self.social.open || self.preferences.tab.is_some() || self.confirm {
            return;
        }
        let mut close = false;
        let response = Modal::new(Id::new("friends"))
            .frame(
                Frame::new()
                    .fill(PANEL)
                    .corner_radius(16)
                    .stroke(Stroke::new(1_f32, BORDER)),
            )
            .show(ctx, |ui| {
                settings_ui::style(ui);
                let size = (ctx.content_rect().size() - vec2(40., 40.)).min(vec2(960., 678.));
                let (all, _) = ui.allocate_exact_size(size, Sense::hover());
                let p = ui.painter().clone();
                let x = all.left() + 20.;
                let y = all.top();
                let w = size.x - 40.;
                text(&p, x, y + 32., "Přátelé", 23., TEXT);
                close = button(
                    ui,
                    rect(x + w - 82., y + 15., 82., 34.),
                    "Zavřít",
                    None,
                    FIELD,
                    SUB,
                );
                self.status_bar(ui, rect(x + 132., y + 14., w - 230., 36.));
                let mut top = y + 71.;
                let bottom = all.bottom() - 46.;
                if self.social.call.is_some() {
                    self.direct_bar(ui, rect(x, top, w, 48.));
                    top += 60.;
                }
                let left = (w * 0.32).clamp(242., 294.);
                let list = rect(x, top, left, bottom - top);
                let detail = rect(x + left + 16., top, w - left - 16., bottom - top);
                p.rect_filled(list, 12, INPUT);
                p.rect_filled(detail, 12, CARD);
                self.friend_list(ui, list.shrink(10.));
                self.contact_detail(ui, detail.shrink(15.));
                let (message, color) = if !self.social.error.is_empty() {
                    (&*self.social.error, ROSE)
                } else if self.social.book.status == Presence::Invisible {
                    (
                        "Pro přátele jsi offline. Členové společné místnosti tě dál vidí.",
                        SUB,
                    )
                } else if self.alerts.quiet {
                    (
                        "Nerušit je zapnuté. Příchozí hovory se odmítnou a zprávy přijdou tiše.",
                        SUB,
                    )
                } else {
                    (
                        "Stav vidí jen přátelé. Kontakty se ukládají na tomto zařízení.",
                        SUB,
                    )
                };
                let info = rect(x, bottom + 5., w, 34.);
                fit_text(&p, info, message, 13., color);
                ui.allocate_rect(info, Sense::hover())
                    .on_hover_text(message);
            });
        if close || response.should_close() {
            self.social.open = false;
            self.social.removing = None;
        }
    }

    fn friend_list(&mut self, ui: &mut Ui, r: Rect) {
        let mut rows = Vec::new();
        for (&key, person) in &self.social.book.people {
            let chat = self.social.links.get(&key);
            let (category, subtitle, color) = match person.relation {
                Relation::Incoming => (0, "Čeká na potvrzení", MINT),
                Relation::Sent => (3, "Odeslaná žádost", IRIS),
                Relation::Friend => {
                    let (label, color) = remote(chat);
                    (1, label, color)
                }
            };
            rows.push((
                category,
                self.room
                    .members
                    .values()
                    .find(|m| m.profile == Some(key))
                    .map(|m| &m.name)
                    .unwrap_or(&person.name)
                    .clone(),
                key,
                subtitle,
                color,
                chat.map_or(0, |c| c.unread),
            ));
        }
        for (&id, m) in &self.room.members {
            if let Some(key) = m.profile
                && Some(id) != self.me
                && Some(key) != self.social.book.owner
                && !rows.iter().any(|e| e.2 == key)
            {
                rows.push((2, m.name.clone(), key, "Přidat do přátel", SUB, 0));
            }
        }
        rows.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        if !rows.iter().any(|e| Some(e.2) == self.social.chosen) {
            self.social.chosen = rows.first().map(|e| e.2);
        }
        let mut panel = ui.new_child(UiBuilder::new().max_rect(r));
        ScrollArea::vertical()
            .id_salt("friend-list")
            .auto_shrink([false, false])
            .show(&mut panel, |ui| {
                let mut last = None;
                if rows.is_empty() {
                    ui.add_space(9.);
                    settings_ui::heading(ui, "Moji přátelé");
                }
                for (category, name, key, subtitle, color, unread) in rows {
                    if last != Some(category) {
                        ui.add_space(5.);
                        settings_ui::heading(
                            ui,
                            ["Žádosti", "Moji přátelé", "V této místnosti", "Odeslané"][category],
                        );
                        last = Some(category);
                    }
                    let (tile, hit) =
                        ui.allocate_exact_size(vec2(r.width() - 10., 55.), Sense::click());
                    let p = ui.painter();
                    if self.social.chosen == Some(key) || hit.hovered() {
                        p.rect_filled(tile, 9, if hit.hovered() { ACTION } else { SELECTED });
                    }
                    let avatar = tile.left_center() + vec2(24., 0.);
                    p.circle_filled(avatar, 16., FIELD);
                    center(
                        p,
                        avatar,
                        &name.chars().take(1).collect::<String>().to_uppercase(),
                        15.,
                        TEXT,
                    );
                    p.circle_filled(avatar + vec2(11., 11.), 5., color);
                    let label = rect(
                        tile.left() + 49.,
                        tile.top() + 5.,
                        tile.width() - 56. - if unread > 0 { 34. } else { 0. },
                        23.,
                    );
                    fit_text(p, label, &name, 15., TEXT);
                    fit_text(p, label.translate(vec2(0., 20.)), subtitle, 12., color);
                    if unread > 0 {
                        center(
                            p,
                            tile.right_center() - vec2(20., 0.),
                            &unread.min(999).to_string(),
                            14.,
                            MINT,
                        );
                    }
                    if hit
                        .on_hover_text(identity::fingerprint(&key))
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.social.choose(key);
                    }
                }
            });
    }

    fn contact_detail(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let Some(key) = self.social.chosen else {
            icon(&p, r.center() - vec2(0., 44.), Icon::Chat, MINT);
            center(
                &p,
                r.center() - vec2(0., 7.),
                "Najdi přátele v místnosti",
                20.,
                TEXT,
            );
            center(
                &p,
                r.center() + vec2(0., 26.),
                "Otevři Přátele v místnosti, kde jste oba.",
                14.,
                SUB,
            );
            return;
        };
        let current = self.room.members.values().find(|m| m.profile == Some(key));
        let person = self.social.book.people.get(&key).cloned();
        let name = current
            .map(|m| m.name.clone())
            .or_else(|| person.as_ref().map(|e| e.name.clone()))
            .unwrap_or_default();
        let x = r.left();
        let y = r.top();
        let w = r.width();
        let title = rect(x, y, w - 166., 24.);
        fit_text(&p, title, &name, 19., TEXT);
        let fp = identity::fingerprint(&key);
        let id = rect(x, y + 24., w - 172., 20.);
        fit_text(&p, id, &format!("ID · {}", identity::short(&key)), 12., SUB);
        if ui
            .interact(id, ui.id().with(("profile", key)), Sense::click())
            .on_hover_text(format!("{fp}\nKliknutím zkopíruješ veřejný klíč."))
            .clicked()
        {
            ui.ctx().copy_text(fp);
        }
        let b = |dx, width| rect(x + dx, y + 70., width, 36.);
        match person {
            None => {
                text(
                    &p,
                    x,
                    y + 57.,
                    "Přátelství musí potvrdit druhá strana.",
                    14.,
                    SUB,
                );
                if button(
                    ui,
                    b(0., 174.),
                    "Poslat žádost",
                    Some(Icon::Plus),
                    MINT,
                    INK,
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
                    MINT,
                    INK,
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
                    FIELD,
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
                    fit_text(
                        &p,
                        b(0., w),
                        "Odebrat kontakt a zavřít soukromé spojení?",
                        15.,
                        TEXT,
                    );
                    if button(
                        ui,
                        b(0., 128.).translate(vec2(0., 47.)),
                        "Odebrat",
                        None,
                        FIELD,
                        ROSE,
                    ) && self.social.store(|b| {
                        b.people.remove(&key);
                    }) {
                        if self.social.call.as_ref().is_some_and(|c| c.peer == key) {
                            self.finish_direct(true);
                        }
                        self.social.send(key, Signal::Decline(person.secret));
                        self.social.links.remove(&key);
                        self.social.chosen = None;
                        self.social.removing = None;
                    }
                    if button(
                        ui,
                        b(140., 104.).translate(vec2(0., 47.)),
                        "Zpět",
                        None,
                        FIELD,
                        SUB,
                    ) {
                        self.social.removing = None;
                    }
                    return;
                }
                if button(
                    ui,
                    rect(r.right() - 37., y + 4., 37., 34.),
                    "",
                    Some(Icon::Trash),
                    FIELD,
                    ROSE,
                ) {
                    self.social.removing = Some(key);
                }
                let Some(chat) = self.social.links.get(&key) else {
                    return;
                };
                if matches!(chat.presence, Some((Presence::Online | Presence::Away, _)))
                    && self.social.call.is_none()
                    && button(
                        ui,
                        rect(r.right() - 145., y + 4., 100., 34.),
                        "Volat",
                        Some(Icon::Phone),
                        MINT,
                        INK,
                    )
                {
                    self.dial(key);
                }
                self.private_chat(ui, r.with_min_y(y + 50.), key);
            }
        }
    }
}

impl BitWave {
    fn private_chat(&mut self, ui: &mut Ui, r: Rect, key: Profile) {
        let p = ui.painter().clone();
        let info = r.with_max_y(r.top() + 24.);
        let chat = self.social.links.get_mut(&key).unwrap();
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
        let list = r
            .with_min_y(info.bottom() + 7.)
            .with_max_y(r.bottom() - 68.);
        p.hline(r.x_range(), info.bottom() + 3., Stroke::new(1_f32, BORDER));
        let mut body = ui.new_child(UiBuilder::new().max_rect(list));
        body.set_clip_rect(list);
        if chat.messages.is_empty() {
            center(&p, list.center(), "Napiš první soukromou zprávu", 16., SUB);
        }
        let mut date = None;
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
                                    .color(SUB),
                            );
                        });
                    }
                }
                let right = m.key != key;
                let content = if m.details.deleted {
                    "Zpráva byla smazána".into()
                } else {
                    m.body.clone()
                };
                let galley = ui.painter().layout(
                    content,
                    FontId::proportional(15.),
                    TEXT,
                    list.width() * 0.76 - 24.,
                );
                let width = (galley.size().x + 24.).max(77.);
                let (line, _) = ui.allocate_exact_size(
                    vec2(list.width() - 12., galley.size().y + 38.),
                    Sense::hover(),
                );
                if ui.is_rect_visible(line) {
                    let x = if right {
                        line.right() - width
                    } else {
                        line.left()
                    };
                    let tile = rect(x, line.top(), width, line.height());
                    let p = ui.painter();
                    p.rect_filled(tile, 12, if right { SELECTED } else { FIELD });
                    p.galley(tile.min + vec2(12., 9.), galley, TEXT);
                    p.text(
                        tile.right_bottom() - vec2(10., 6.),
                        Align2::RIGHT_BOTTOM,
                        at,
                        FontId::proportional(11.),
                        if right { MINT } else { SUB },
                    );
                }
                line
            });
        if self.alerts.focused && !self.alerts.hidden && chat.pages.at_end() {
            chat.unread = 0;
        }
        let notice = rect(r.left(), list.bottom(), r.width(), 23.);
        let problem = chat.pages.error().unwrap_or(&chat.problem);
        if !problem.is_empty() {
            fit_text(&p, notice, problem, 12., ROSE);
            ui.allocate_rect(notice, Sense::hover())
                .on_hover_text(problem);
        } else if chat.typing.remote.contains_key(&key) {
            text(&p, r.left(), notice.center().y, "Píše…", 13., MINT);
        }
        let edit = r.with_min_y(r.bottom() - 42.).with_max_x(r.right() - 51.);
        let draft = ui.place(
            edit,
            TextEdit::singleline(&mut chat.draft)
                .id_salt(("dm-edit", key))
                .hint_text("Soukromá zpráva…")
                .char_limit(CHAT_LIMIT),
        );
        let enter = draft.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if button(
            ui,
            rect(r.right() - 42., r.bottom() - 42., 42., 42.),
            "",
            Some(Icon::Send),
            MINT,
            INK,
        ) || enter
        {
            if !chat.draft.trim().is_empty() {
                if chat.session.action(Action::Chat(chat.draft.clone())) {
                    chat.draft.clear();
                    chat.problem.clear();
                } else {
                    chat.problem = "Zprávu se nepodařilo odeslat. Zkus to znovu.".into();
                }
            }
            draft.request_focus();
        }
        chat.typing.update(
            &chat.session,
            Some(key),
            chat.connected
                && self.social.book.status != Presence::Invisible
                && draft.has_focus()
                && !chat.draft.trim().is_empty(),
            draft.changed(),
        );
    }

    fn direct_bar(&mut self, ui: &mut Ui, r: Rect) {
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
        ui.painter().rect_filled(r, 10, SELECTED);
        let title_rect = rect(r.left() + 15., r.top(), r.width() - 360., r.height());
        fit_text(ui.painter(), title_rect, &title, 16., TEXT);
        if ui.allocate_rect(title_rect, Sense::click()).clicked() {
            self.social.choose(peer);
        }
        let b = |dx, width| rect(r.right() - dx, r.top() + 7., width, 34.);
        if phase == Phase::Incoming
            && button(ui, b(238., 106.), "Přijmout", Some(Icon::Phone), MINT, INK)
        {
            self.answer_direct();
        }
        if phase == Phase::Active {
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
                FIELD,
                if mic { MINT } else { TEXT },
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
                FIELD,
                if silent { ROSE } else { TEXT },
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
            FIELD,
            ROSE,
        ) {
            self.finish_direct(true);
        }
    }
}
