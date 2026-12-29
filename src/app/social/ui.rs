use super::*;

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

impl BitWave {
    pub(in crate::app) fn social_button(&mut self, ui: &mut Ui, r: Rect) {
        let n = self.social.count();
        let (title, glyph, color) = match self.social.call.as_ref().map(|c| c.phase) {
            Some(Phase::Incoming) => ("Volá ti".to_owned(), Icon::Phone, swatch().accent),
            Some(Phase::Outgoing) => ("Volám…".to_owned(), Icon::Phone, IRIS),
            Some(Phase::Active) if self.active_mic() => {
                ("Mluvím".into(), Icon::Mic, swatch().accent)
            }
            Some(Phase::Active) => ("Hovor".into(), Icon::Mute, ROSE),
            None if n > 0 => (
                format!("Přátelé · {}", n.min(99)),
                Icon::Chat,
                swatch().accent,
            ),
            None => (
                "Přátelé".into(),
                Icon::Chat,
                if self.social.failed {
                    ROSE
                } else {
                    swatch().text
                },
            ),
        };
        if button(ui, r, &title, Some(glyph), swatch().selected, color) {
            self.open_friends(self.dm_calling() || self.private_unread() > 0);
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
        let response = window_modal(Id::new("friends"), 0).show(ctx, |ui| {
            settings_ui::style(ui);
            let size = (ctx.content_rect().size() - vec2(40., 40.)).min(vec2(960., 678.));
            let (all, _) = ui.allocate_exact_size(size, Sense::hover());
            let p = ui.painter().clone();
            let x = all.left() + 20.;
            let y = all.top();
            let w = size.x - 40.;
            text(
                &p,
                x,
                y + 32.,
                if self.social.conversations {
                    "Zprávy"
                } else {
                    "Přátelé"
                },
                23.,
                swatch().text,
            );
            close = icon_button(
                ui,
                rect(x + w - 34., y + 15., 34., 34.),
                Icon::Close,
                "Zavřít",
                swatch().field,
                swatch().sub,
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
            if swatch().fluent {
                acrylic_panel(ui, list);
                p.rect_filled(list, 0, Color32::from_black_alpha(55));
                p.rect_filled(detail, 2, swatch().panel);
            } else {
                p.rect_filled(list, 12, swatch().input);
                p.rect_filled(detail, 12, swatch().card);
            }
            self.friend_list(ui, list.shrink(10.));
            self.contact_detail(ui, detail.shrink(15.));
            let (message, color) = if !self.social.error.is_empty() {
                (&*self.social.error, ROSE)
            } else if self.social.book.status == Presence::Invisible {
                (
                    "Pro přátele jsi offline. Členové společné místnosti tě dál vidí.",
                    swatch().sub,
                )
            } else if self.alerts.quiet {
                (
                    "Nerušit je zapnuté. Příchozí hovory se odmítnou a zprávy přijdou tiše.",
                    swatch().sub,
                )
            } else {
                (
                    "Stav vidí jen přátelé. Kontakty se ukládají na tomto zařízení.",
                    swatch().sub,
                )
            };
            let info = rect(x, bottom + 5., w, 34.);
            fit_text(&p, info, message, 13., color);
            ui.allocate_rect(info, Sense::hover())
                .on_hover_text(message);
        });
        if close || response.should_close() {
            self.social.editing(None, self.preferences.chat.keep_drafts);
            self.social.open = false;
            self.social.conversations = false;
            self.social.removing = None;
            self.social.stopping = None;
        }
    }

    fn friend_list(&mut self, ui: &mut Ui, r: Rect) {
        let mut rows = Vec::new();
        for (&key, person) in &self.social.book.people {
            let chat = self.social.links.get(&key);
            let (category, subtitle, color) = match person.relation {
                Relation::Incoming => (0, "Čeká na potvrzení", swatch().accent),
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
                rows.push((2, m.name.clone(), key, "Přidat do přátel", swatch().sub, 0));
            }
        }
        let conversations = self.social.conversations;
        if conversations {
            rows.retain(|row| row.0 == 1);
            rows.sort_by(|a, b| (a.5 == 0, &a.1).cmp(&(b.5 == 0, &b.1)));
        } else {
            rows.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        }
        let friends = if conversations {
            "Soukromé zprávy"
        } else {
            "Moji přátelé"
        };
        if !rows.iter().any(|e| Some(e.2) == self.social.chosen) {
            self.social.chosen = rows.first().map(|e| e.2);
            self.social.stopping = None;
        }
        let mut panel = ui.new_child(UiBuilder::new().max_rect(r));
        ScrollArea::vertical()
            .id_salt(("friend-list", conversations))
            .auto_shrink([false, false])
            .show(&mut panel, |ui| {
                let mut last = None;
                if rows.is_empty() {
                    ui.add_space(9.);
                    settings_ui::heading(ui, friends);
                    if conversations && ui.button("Přejít k přátelům").clicked() {
                        self.open_friends(false);
                    }
                }
                for (category, name, key, subtitle, color, unread) in rows {
                    if last != Some(category) {
                        ui.add_space(5.);
                        settings_ui::heading(
                            ui,
                            ["Žádosti", friends, "V této místnosti", "Odeslané"][category],
                        );
                        last = Some(category);
                    }
                    let (tile, hit) =
                        ui.allocate_exact_size(vec2(r.width() - 10., 55.), Sense::click());
                    let p = ui.painter();
                    if swatch().fluent {
                        navigation_row(p, tile, &hit, self.social.chosen == Some(key));
                    } else if self.social.chosen == Some(key) || hit.hovered() {
                        p.rect_filled(
                            tile,
                            9,
                            if hit.hovered() {
                                swatch().action
                            } else {
                                swatch().selected
                            },
                        );
                    }
                    let avatar = tile.left_center() + vec2(24., 0.);
                    if swatch().fluent {
                        p.rect_filled(
                            Rect::from_center_size(avatar, Vec2::splat(32.)),
                            2,
                            swatch().field,
                        );
                    } else {
                        p.circle_filled(avatar, 16., swatch().field);
                    }
                    center(
                        p,
                        avatar,
                        &name.chars().take(1).collect::<String>().to_uppercase(),
                        15.,
                        swatch().text,
                    );
                    p.circle_filled(avatar + vec2(11., 11.), 5., color);
                    let label = rect(
                        tile.left() + 49.,
                        tile.top() + 5.,
                        tile.width() - 56. - if unread > 0 { 34. } else { 0. },
                        23.,
                    );
                    fit_text(p, label, &name, 15., swatch().text);
                    fit_text(p, label.translate(vec2(0., 20.)), subtitle, 12., color);
                    if unread > 0 {
                        center(
                            p,
                            tile.right_center() - vec2(20., 0.),
                            &unread.min(999).to_string(),
                            14.,
                            swatch().accent,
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
            icon(&p, r.center() - vec2(0., 44.), Icon::Chat, swatch().accent);
            center(
                &p,
                r.center() - vec2(0., 7.),
                "Najdi přátele v místnosti",
                20.,
                swatch().text,
            );
            center(
                &p,
                r.center() + vec2(0., 26.),
                if self.social.conversations {
                    "Soukromou zprávu můžeš poslat příteli."
                } else {
                    "Otevři Přátele v místnosti, kde jste oba."
                },
                14.,
                swatch().sub,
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
        fit_text(&p, title, &name, 19., swatch().text);
        let fp = identity::fingerprint(&key);
        let id = rect(x, y + 24., w - 172., 20.);
        fit_text(
            &p,
            id,
            &format!("ID · {}", identity::short(&key)),
            12.,
            swatch().sub,
        );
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
                    swatch().sub,
                );
                if button(
                    ui,
                    b(0., 174.),
                    "Poslat žádost",
                    Some(Icon::Plus),
                    swatch().accent,
                    swatch().ink,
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
                    fit_text(
                        &p,
                        b(0., w),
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
                if button(
                    ui,
                    rect(r.right() - 37., y + 4., 37., 34.),
                    "",
                    Some(Icon::Trash),
                    swatch().field,
                    ROSE,
                ) {
                    self.social.removing = Some(key);
                    self.social.stopping = None;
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
                        swatch().accent,
                        swatch().ink,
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
        let options = self.preferences.chat;
        let policy = self.receipt_policy(false);
        let visible = self.social.open
            && self.social.chosen == Some(key)
            && self.alerts.focused
            && !self.alerts.hidden
            && self.preferences.tab.is_none()
            && !self.alerts.center_open
            && self.social.removing.is_none()
            && !self.media_locked();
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
        let available = chat.attachment.available();
        let count = chat.attachment.count();
        let pending = count > 0;
        let send_width = if pending { 166. } else { 42. };
        let left = if pending {
            51.
        } else if available {
            109.
        } else {
            0.
        };
        let editor = options.measure(
            ui,
            ui.make_persistent_id(("dm-edit", key)),
            &chat.draft,
            r.width() - send_width - 9. - left - 20.,
            r.height() - 150. - chat.attachment.height() - downloads_height,
            self.room.sharing.is_some() || self.sharing.is_some(),
        );
        let growth = editor.extra;
        let list = r
            .with_min_y(info.bottom() + 7.)
            .with_max_y(r.bottom() - 68. - growth - chat.attachment.height() - downloads_height);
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
        chat.delivery.begin(ui, policy, visible);
        let mut date = None;
        let mut save = None;
        let mut stop = None;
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
                let content = if m.details.deleted {
                    "Zpráva byla smazána".into()
                } else {
                    m.body.clone()
                };
                let galley = rich::Document::new(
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
                let inline = file.is_none()
                    && galley.size().y <= swatch().message_size * 1.72
                    && !content.contains('\n')
                    && galley.size().x + fw + 36. <= list.width() * 0.72;
                let width = if file.is_some() {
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
                let extra = if can_stop {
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
        if self.alerts.focused && !self.alerts.hidden && chat.pages.at_end() {
            chat.unread = 0;
        }
        let notice = rect(r.left(), list.bottom(), r.width(), 23.);
        let problem = chat.pages.error().unwrap_or(&chat.problem);
        if !problem.is_empty() {
            fit_text(&p, notice, problem, 12., ROSE);
            ui.allocate_rect(notice, Sense::hover())
                .on_hover_text(problem);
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
        } else if options.hint {
            options.paint_hint(
                &p,
                notice.right_center(),
                notice.width(),
                Align2::RIGHT_CENTER,
            );
        }
        let ui = &mut ui.new_child(UiBuilder::new().id_salt(("dm-controls", key)).max_rect(r));
        if downloads_height > 0. {
            let row = rect(r.left(), list.bottom() + 26., r.width(), 44.);
            chat.downloads.bar(ui, row);
        }
        if chat.attachment.height() > 0. {
            let row = r
                .with_min_y(list.bottom() + 26. + downloads_height)
                .with_max_y(r.bottom() - growth - 48.);
            chat.attachment_row(ui, row);
        }
        let mut edit = r.with_min_y(r.bottom() - 42.);
        let send = edit.with_min_x(r.right() - send_width);
        edit = edit.with_max_x(send.left() - 9.);
        let attach = if pending {
            icon_button(
                ui,
                edit.with_max_x(edit.left() + 42.),
                Icon::Plus,
                "Přidat další přílohy",
                swatch().field,
                swatch().text,
            )
        } else {
            available
                && button(
                    ui,
                    edit.with_max_x(edit.left() + 100.),
                    "Soubor",
                    Some(Icon::Plus),
                    swatch().field,
                    swatch().text,
                )
        };
        edit = edit
            .with_min_x(edit.left() + left)
            .with_min_y(edit.top() - growth);
        panel(&p, edit, 6, swatch().input, swatch().control_border());
        let (draft, enter) = editor.show(
            ui,
            edit.shrink2(vec2(10., 0.)),
            &mut chat.draft,
            if pending {
                "Popisek (nepovinný)…"
            } else {
                "Soukromá zpráva…"
            },
            true,
            spell::Input::new(
                &mut self.spellbook,
                self.tab_id,
                std::iter::once(self.name.clone())
                    .chain(self.social.book.people.get(&key).map(|p| p.name.clone()))
                    .collect(),
            ),
        );
        let paste = self.social.paste.take().filter(|(peer, _)| {
            *peer == key
                && draft.has_focus()
                && self.alerts.focused
                && !self.alerts.hidden
                && ui.input(|i| {
                    i.focused
                        && !i
                            .events
                            .iter()
                            .any(|e| matches!(e, eframe::egui::Event::Paste(_)))
                })
        });
        let drop = ui.input_mut(|i| {
            if i.pointer.hover_pos().is_some_and(|p| r.contains(p)) {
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
                match media::private_files(sequence) {
                    Ok(paths) => chat.stage_files(paths),
                    Err(error) => chat.problem = error.to_string(),
                }
            } else {
                match drop
                    .into_iter()
                    .map(|item| item.path)
                    .collect::<Option<Vec<_>>>()
                {
                    Some(paths) if !paths.iter().any(|p| crate::updates::is_package(p)) => {
                        chat.stage_files(paths)
                    }
                    _ => chat.problem = "Přetáhni soubory bez balíčků aktualizací.".into(),
                }
            }
            draft.request_focus();
        } else if attach {
            match crate::files::choose_many() {
                Ok(paths) if !crate::net::media_blocked() => chat.stage_files(paths),
                Err(error) => chat.problem = error.to_string(),
                _ => {}
            }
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
        } else if pending {
            if button(
                ui,
                send,
                if count > 1 {
                    "Odeslat vše"
                } else {
                    "Odeslat soubor"
                },
                Some(Icon::Send),
                swatch().accent,
                swatch().ink,
            ) || enter
            {
                chat.confirm_file();
                draft.request_focus();
            }
        } else if icon_button(
            ui,
            send,
            Icon::Send,
            "Odeslat zprávu",
            swatch().accent,
            swatch().ink,
        ) || enter
        {
            if !chat.draft.trim().is_empty() {
                if chat.session.action(Action::Chat(chat.draft.clone())) {
                    chat.delivery.sending = Some(Instant::now());
                    chat.draft.clear();
                    chat.problem.clear();
                } else {
                    chat.problem = "Zprávu se nepodařilo odeslat. Zkus to znovu.".into();
                }
            }
            draft.request_focus();
        }
        if !chat.delivery.retry(Some(&chat.session)) {
            chat.problem = "Odeslání opakuj později.".into();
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
        ui.painter().rect_filled(r, radius(10), swatch().selected);
        let title_rect = rect(r.left() + 15., r.top(), r.width() - 360., r.height());
        fit_text(ui.painter(), title_rect, &title, 16., swatch().text);
        if ui.allocate_rect(title_rect, Sense::click()).clicked() {
            self.social.choose(peer);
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
