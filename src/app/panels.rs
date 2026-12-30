//! Navigation and media controls stay available with the roster closed.
use super::*;
use crate::net::social::Presence;
mod member_card;

mod voice_panel;
pub(super) use voice_panel::{call_clock, signal, signal_bars, voice_control};

impl BitWave {
    pub(super) fn connection_status(&self) -> (&'static str, &'static str, Color32) {
        let status = if self.ledger.failed {
            "Chyba ukládání"
        } else if self.room.reconnecting {
            match (self.call.is_some(), self.room.sharing == self.me) {
                (true, true) => "Obnovuji hovor a sdílení…",
                (true, false) => "Obnovuji hovor…",
                (false, true) => "Obnovuji sdílení…",
                _ => "Obnovuji spojení…",
            }
        } else if self.ledger.repairing.is_some()
            || self.ledger.missing > 0
            || self.ledger.remaining > 0
            || self.ledger.syncing
        {
            "Synchronizuji historii…"
        } else if self.room.members.len() == 1 {
            if crate::net::live_only(&self.ticket) {
                "Offline · jen pro mě"
            } else if self.find.ephemeral {
                "Offline · bez uložení"
            } else {
                "Čekám na účastníky"
            }
        } else if self.ticket.starts_with("oz5-") {
            if self.room.members.values().any(|m| m.volunteer) {
                "Online · dobrovolný uzel"
            } else if self.room.members.values().any(|m| m.via.is_some()) {
                "Online · P2P relay"
            } else {
                "Online · přímé spojení"
            }
        } else {
            "Starší místnost"
        };
        let online = status.starts_with("Online");
        let (short, tint) = if self.ledger.failed {
            (status, ROSE)
        } else if online {
            ("V místnosti", swatch().accent)
        } else {
            (status, IRIS)
        };
        (short, status, tint)
    }

    pub(super) fn members_panel(&mut self, ui: &mut Ui, r: Rect, me: Peer) -> bool {
        let p = ui.painter().clone();
        let colors = swatch();
        let fluent = colors.fluent;
        let fill = if fluent { colors.panel } else { colors.input };
        let count = self.room.members.len();
        let cy = r.top() + if fluent { 28. } else { 36. };
        p.rect_filled(r, 0, fill);
        p.vline(r.left(), r.y_range(), Stroke::new(1_f32, colors.border));
        let close = if self.watching() {
            false
        } else {
            text(
                &p,
                r.left() + 16.,
                cy,
                "Členové",
                if fluent { 22. } else { 17. },
                colors.text,
            );
            text(
                &p,
                r.left() + if fluent { 110. } else { 88. },
                cy,
                &format!("{count} / {}", crate::room::CAPACITY),
                if fluent { 15. } else { 14. },
                colors.sub,
            );
            icon_button(
                ui,
                rect(
                    r.right() - if fluent { 40. } else { 46. },
                    cy - 18.,
                    36.,
                    36.,
                ),
                Icon::Close,
                "Skrýt členy",
                fill,
                if fluent { colors.text } else { colors.sub },
            )
        };
        let area = if self.watching() {
            r.shrink2(vec2(12., 6.))
        } else if fluent {
            let foot = r.with_min_y(r.bottom() - self.voice_panel_height(r));
            self.fluent_voice_panel(ui, foot);
            Rect::from_min_max(
                pos2(r.left() + 10., r.top() + 54.),
                pos2(r.right() - 10., foot.top() - 5.),
            )
        } else {
            p.hline(
                r.x_range(),
                r.top() + 72.,
                Stroke::new(1_f32, colors.border),
            );
            r.with_min_y(r.top() + 72.).shrink2(vec2(12., 6.))
        };
        let mut list = ui.new_child(UiBuilder::new().max_rect(area));
        list.set_clip_rect(area.intersect(ui.clip_rect()));
        let mut selected = None;
        let mut card = None;
        ScrollArea::vertical()
            .id_salt(("people", self.tab_id))
            .show(&mut list, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let mut counts = [0; 3];
                let mut rows = Vec::with_capacity(count);
                for member in self.room.members.values() {
                    let info = self.roster_info(member);
                    let group = if member.listening {
                        0
                    } else if info.presence == Some(Presence::Away) {
                        2
                    } else {
                        1
                    };
                    counts[group] += 1;
                    rows.push((group, member, info));
                }
                rows.sort_by_key(|row| (row.0, fluent && row.1.id != me));
                let sections = counts.iter().filter(|&&n| n > 0).count();
                let height = if fluent {
                    if r.height() < 495. { 52. } else { 60. }
                } else {
                    ((area.height() - 26. * sections as f32) / count.max(1) as f32)
                        .floor()
                        .clamp(42., 56.)
                };
                let w = ui.available_width();
                let mut section = None;
                for (group, m, info) in rows {
                    if section != Some(group) {
                        section = Some(group);
                        let (header, _) = ui.allocate_exact_size(vec2(w, 26.), Sense::hover());
                        let title = ["V HOVORU", "ONLINE", "PRYČ"][group];
                        text(
                            ui.painter(),
                            header.left() + if fluent { 7. } else { 4. },
                            header.center().y,
                            &format!("{title}  ·  {}", counts[group]),
                            if fluent { 14. } else { 12. },
                            swatch().sub,
                        );
                    }
                    let (rr, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
                    if !ui.is_rect_visible(rr) {
                        continue;
                    }
                    let x = rr.left();
                    let cy = rr.center().y;
                    let hover = ui.rect_contains_pointer(rr);
                    let sharing = self.room.sharing == Some(m.id);
                    let volume = self
                        .session
                        .as_ref()
                        .filter(|_| m.listening && m.mic)
                        .map_or(0., |s| s.mixer.activity(m.id));
                    let actions = !fluent && hover && info.friend;
                    let reserved = if actions {
                        if info.call { 76. } else { 38. }
                    } else if fluent && sharing {
                        if volume > 0. { 50. } else { 28. }
                    } else if m.listening {
                        28.
                    } else {
                        0.
                    };
                    let clickable = m.id == me || info.profile;
                    let hit = if actions {
                        rr.with_max_x(rr.right() - reserved)
                    } else {
                        rr
                    };
                    let member = ui.interact(
                        hit,
                        ui.id().with(("peer", self.tab_id, m.id, m.profile)),
                        if clickable {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    let open = fluent
                        && info.profile
                        && Popup::is_id_open(ui.ctx(), Popup::default_response_id(&member));
                    if fluent && clickable {
                        member_card::highlight(ui, &member, self.effects.moving, open);
                    } else if clickable {
                        let (fill, edge) = controls::interaction(
                            &member,
                            Color32::TRANSPARENT,
                            Color32::TRANSPARENT,
                        );
                        panel(ui.painter(), rr.shrink(1.), 9, fill, edge);
                        controls::reveal(ui.painter(), &member, hit.shrink(1.));
                    }
                    let member = if clickable {
                        member.on_hover_cursor(CursorIcon::PointingHand)
                    } else {
                        member
                    };
                    if fluent && info.profile && (member.clicked() || open && card.is_none()) {
                        card = Some((m.id, member.clone()));
                    } else if member.clicked() {
                        selected = Some((m.id, false));
                    }
                    let at = pos2(x + if fluent { 27. } else { 20. }, cy);
                    let size = if fluent {
                        colors.avatar_size.min(height - 8.)
                    } else {
                        34.
                    };
                    self.effects.ripple(ui, at, m.id);
                    if volume > 0. && fluent {
                        member_card::speaking(
                            ui,
                            at,
                            size,
                            rr.right(),
                            volume,
                            self.effects.moving,
                        );
                    } else if volume > 0. {
                        if self.effects.moving && motion::visible(ui, rr) {
                            let wave = ui.input(|i| (i.time * 8.0).sin() as f32 * 0.5 + 0.5);
                            let p = ui.painter();
                            let pulse = volume.sqrt();
                            p.circle_filled(
                                at,
                                19. + (2. + wave * 3.) * pulse,
                                swatch().accent.gamma_multiply(0.09 * pulse),
                            );
                            p.circle_stroke(
                                at,
                                18.5 + wave * pulse * 2.5,
                                Stroke::new(1.6 + pulse, swatch().accent.gamma_multiply(pulse)),
                            );
                            ui.ctx().request_repaint_after(Duration::from_millis(16));
                        } else {
                            ui.painter().circle_stroke(
                                at,
                                19.,
                                Stroke::new(2_f32, swatch().accent),
                            );
                        }
                    }
                    if !self.media.portraits.draw(
                        ui,
                        at,
                        size,
                        m.profile.and_then(|key| self.media.names.avatar(&key)),
                    ) {
                        avatar_sized(ui.painter(), at, &m.name, m.id, size);
                    }
                    if fluent {
                        let dot = at + vec2(size * 0.45, size * 0.40);
                        let tint = match info.presence {
                            _ if self.room.reconnecting => colors.sub,
                            Some(Presence::Away) => AMBER,
                            Some(Presence::Busy) => ROSE,
                            _ => colors.accent,
                        };
                        ui.painter().circle_filled(dot, 7.5, fill);
                        ui.painter().circle_filled(dot, 5.5, tint);
                    }
                    let route = if m.volunteer {
                        "Přes dobrovolný uzel".into()
                    } else if let Some(via) = m.via {
                        self.room.members.get(&via).map_or_else(
                            || "Hledám cestu…".into(),
                            |hop| format!("Přes člena {}", hop.name),
                        )
                    } else if m.id == me {
                        format!("Spojení {} z {}", m.links, count - 1)
                    } else if m.links == count - 1 {
                        "Přímé spojení".into()
                    } else {
                        format!("Propojuji · {}/{}", m.links, count - 1)
                    };
                    let microphone = if !m.listening {
                        "Mimo hovor"
                    } else if m.mic {
                        "Mikrofon zapnutý"
                    } else {
                        "Mikrofon ztlumený"
                    };
                    let hint = if m.id == me {
                        "\nOtevřít můj profil"
                    } else if info.friend && !fluent {
                        "\nOtevřít soukromé zprávy"
                    } else if info.profile {
                        "\nZobrazit profil"
                    } else {
                        ""
                    };
                    let indent = if fluent { 59. } else { 46. };
                    let name = rect(x + indent, cy - 20., w - indent - 2. - reserved, 20.);
                    let name_size = if fluent { 16. } else { 15. };
                    let title = if m.id == me {
                        format!("{}  ·  Ty", m.name)
                    } else {
                        m.name.clone()
                    };
                    if m.id == me
                        && ui
                            .painter()
                            .layout_no_wrap(
                                title.clone(),
                                display_font(ui.painter(), name_size),
                                swatch().text,
                            )
                            .size()
                            .x
                            > name.width()
                    {
                        let suffix = name.right() - 23.;
                        fit_text(
                            ui.painter(),
                            name.with_max_x(suffix - 4.),
                            &m.name,
                            name_size,
                            swatch().text,
                        );
                        text(
                            ui.painter(),
                            suffix,
                            name.center().y,
                            "Ty",
                            13.,
                            swatch().accent,
                        );
                    } else {
                        let tint = m
                            .profile
                            .filter(|_| !self.local.ignore_style)
                            .map_or(swatch().text, |key| self.media.board.member_tint(key));
                        fit_text(ui.painter(), name, &title, name_size, tint);
                    }
                    let role = if fluent && self.room.reconnecting {
                        "Obnovování spojení…"
                    } else if sharing && (volume == 0. || !fluent) {
                        "Sdílí obrazovku"
                    } else if volume > 0. {
                        "Mluví"
                    } else if m.listening && !m.mic {
                        "Ztlumeno"
                    } else if m.listening {
                        "V hovoru"
                    } else if !fluent && m.links + 1 < count {
                        "Připojování…"
                    } else if info.presence == Some(Presence::Busy) {
                        "Nerušit"
                    } else if info.presence == Some(Presence::Away) {
                        "Pryč"
                    } else if fluent {
                        "V místnosti"
                    } else {
                        "V chatu"
                    };
                    let role_name = m
                        .profile
                        .map(|key| self.media.board.role_label(key))
                        .unwrap_or_default();
                    let role = if role_name.is_empty() {
                        role.to_owned()
                    } else {
                        format!("{role} · {role_name}")
                    };
                    if clickable {
                        member.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Button,
                                ui.is_enabled(),
                                format!("{title} · {role}{hint}"),
                            )
                        });
                    }
                    if !open {
                        member.on_hover_text(format!(
                            "{} · {role} · {microphone}\n{route}{hint}",
                            m.name
                        ));
                    }
                    fit_text(
                        ui.painter(),
                        name.translate(vec2(0., 20.)),
                        &role,
                        if fluent { 14. } else { 12.5 },
                        if (m.listening && m.mic || sharing) && !self.room.reconnecting {
                            swatch().accent
                        } else {
                            swatch().sub
                        },
                    );
                    if actions {
                        let mut tools = ui.new_child(
                            UiBuilder::new()
                                .id_salt(("quick-actions", self.tab_id, m.id))
                                .max_rect(rr),
                        );
                        let action = |x| rect(x, cy - 17., 34., 34.);
                        if icon_button(
                            &mut tools,
                            action(hit.right() + 2.),
                            Icon::Chat,
                            "Soukromá zpráva",
                            swatch().action,
                            swatch().text,
                        ) {
                            selected = Some((m.id, false));
                        }
                        if info.call
                            && icon_button(
                                &mut tools,
                                action(rr.right() - 36.),
                                Icon::Phone,
                                "Zavolat",
                                swatch().selected,
                                swatch().accent,
                            )
                        {
                            selected = Some((m.id, true));
                        }
                    } else if fluent && sharing {
                        icon(
                            ui.painter(),
                            pos2(rr.right() - reserved + 13., cy),
                            Icon::Display,
                            colors.accent,
                        );
                    } else if m.listening && (!fluent || volume == 0.) {
                        icon(
                            ui.painter(),
                            pos2(rr.right() - 13., cy),
                            if m.mic { Icon::Mic } else { Icon::Mute },
                            if m.mic { swatch().accent } else { swatch().sub },
                        );
                    }
                }
                for id in self.effects.departures() {
                    self.effects.leaving(ui, id, w, height);
                }
                if fluent && !self.welcome_invite() && self.can_offer_invite() {
                    self.fluent_invite(ui, w);
                }
            });
        if let Some((id, hit)) = card {
            self.member_card(ui, &hit, id);
        }
        if let Some((id, call)) = selected {
            if id == me {
                self.open_tab(Tab::Room);
                self.preferences.editor.section = personal::Section::Badge;
            } else {
                self.open_roster_peer(id, call);
            }
        }
        close
    }

    fn fluent_invite(&mut self, ui: &mut Ui, w: f32) {
        let c = swatch();
        let copied = self
            .copied
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(3));
        let warn = copied.is_some_and(|(_, no_tcp)| no_tcp);
        let label = if warn {
            "Kopie bez TCP uzlu"
        } else if copied.is_some() {
            "Zkopírováno"
        } else {
            "Kopírovat pozvánku"
        };
        let tint = if warn { AMBER } else { c.accent };
        let (r, hit) = ui.allocate_exact_size(vec2(w, 50.), Sense::click());
        if !ui.is_rect_visible(r) {
            return;
        }
        let p = ui.painter();
        p.hline(
            r.shrink(6.).x_range(),
            r.top() + 1.,
            Stroke::new(1_f32, c.border),
        );
        let (fill, edge) =
            controls::interaction_tinted(&hit, Color32::TRANSPARENT, Color32::TRANSPARENT, tint);
        p.rect(
            r.shrink2(vec2(0., 6.)),
            3,
            fill,
            Stroke::new(1_f32, edge),
            StrokeKind::Inside,
        );
        controls::reveal(p, &hit, r.shrink2(vec2(0., 6.)));
        let at = r.left_center() + vec2(17., 0.);
        icon(
            p,
            at,
            if copied.is_some() {
                Icon::Check
            } else {
                Icon::Copy
            },
            tint,
        );
        fit_text(p, r.with_min_x(r.left() + 35.), label, 15., tint);
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
        let hint = if crate::net::protected(&self.ticket) {
            "Kopírovat pozvánku. Heslo předej zvlášť."
        } else {
            "Kopírovat pozvánku"
        };
        if hit
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(hint)
            .clicked()
        {
            self.copy_room_invite(ui.ctx());
        }
    }

    pub(super) fn role_allows_share(&self) -> bool {
        self.my_room_key()
            .is_none_or(|key| self.media.board.rights(&key) & crate::net::custom::SHARE != 0)
    }

    fn return_from_people(&mut self, ui: &Ui, r: Rect, in_call: bool) {
        let back = if in_call {
            "Zpět k hovoru"
        } else {
            "Zpět do místnosti"
        };
        let label = if self.sharing_display() {
            back.to_owned()
        } else {
            format!("{back} · {}", self.display_room_title())
        };
        let hit = ui.interact(
            r,
            ui.id().with(("return-to-room", self.tab_id)),
            Sense::click(),
        );
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &label));
        let p = ui.painter();
        let (fill, edge) = controls::interaction(&hit, swatch().selected, Color32::TRANSPARENT);
        panel(p, r, 8, fill, edge);
        controls::reveal(p, &hit, r);
        icon(
            p,
            r.left_center() + vec2(17., 0.),
            Icon::Back,
            swatch().accent,
        );
        fit_text(
            p,
            r.shrink2(vec2(8., 0.)).with_min_x(r.left() + 34.),
            &label,
            14.,
            swatch().accent,
        );
        if hit
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(label)
            .clicked()
        {
            self.leave_people();
        }
    }

    pub(super) fn room_controls(&mut self, ui: &mut Ui, r: Rect, remote: bool) -> f32 {
        let p = ui.painter().clone();
        let me = self.me.expect("active room");
        let y = r.center().y;
        let x = r.left() + 12.;
        let profile = rect(x, y - 20., 144., 40.);
        let (_, status, tint) = self.connection_status();
        let hit = ui
            .interact(profile, ui.id().with("room-profile"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("{} · Profil v místnosti\n{status}", self.name));
        let (fill, edge) = controls::interaction(&hit, Color32::TRANSPARENT, Color32::TRANSPARENT);
        panel(&p, profile, 9, fill, edge);
        controls::reveal(&p, &hit, profile);
        let at = pos2(x + 19., y);
        let picture = self.room.members[&me]
            .profile
            .and_then(|key| self.media.names.avatar(&key));
        if !self.media.portraits.draw(ui, at, 34., picture) {
            avatar(&p, at, &self.name, me);
        }
        let dot = at + vec2(12., 12.);
        p.circle_filled(dot, 6., swatch().panel);
        p.circle_filled(dot, 4., tint);
        fit_text(
            &p,
            rect(x + 44., y - 19., 98., 20.),
            &self.name,
            14.,
            swatch().text,
        );
        text(&p, x + 44., y + 10., "Můj profil", 13., swatch().sub);
        if hit.clicked() {
            self.open_tab(Tab::Room);
            self.preferences.editor.section = personal::Section::Badge;
        }
        // The People page already has its own global settings entry.
        if !self.social.open
            && icon_button(
                ui,
                rect(profile.right() + 12., y - 18., 40., 36.),
                Icon::AppSettings,
                "Nastavení aplikace",
                swatch().field,
                swatch().text,
            )
        {
            self.open_app_settings();
        }
        let mut start = profile.right() + if self.social.open { 12. } else { 58. };
        if !remote || !self.hub.owner_has_call() {
            let muted = self.voice_settings.silent();
            if icon_button(
                ui,
                rect(start, y - 18., 40., 36.),
                if muted { Icon::Silent } else { Icon::Speaker },
                if muted {
                    "Zapnout poslech"
                } else {
                    "Vypnout poslech hovoru, sdílení a pozadí"
                },
                swatch().field,
                if muted {
                    swatch().danger
                } else {
                    swatch().text
                },
            ) {
                self.toggle_sound();
            }
            start += 46.;
        }
        p.vline(
            start + 2.,
            y - 13. ..=y + 13.,
            Stroke::new(1_f32, swatch().border),
        );
        start += 12.;
        if !remote {
            let compact = r.width() < 960.;
            let direct = self.dm_calling();
            let return_to_room = self.social.open && !direct;
            let phone_width = if compact { 160. } else { 192. };
            let call = self.social.audio.as_ref().or(self.call.as_ref());
            let in_call = call.is_some();
            if let Some(call) = call {
                let live = call.mic();
                let ptt = self.use_ptt();
                let (glyph, name) = if ptt && self.unavailable() {
                    (Icon::Keyboard, "Nastavit PTT")
                } else if live {
                    (Icon::Mic, "Ztlumit mikrofon")
                } else if ptt && !self.keys.blocked {
                    (Icon::Push, "PTT · připraveno")
                } else if ptt {
                    (Icon::Mute, "Povolit PTT")
                } else {
                    (Icon::Mute, "Zapnout mikrofon")
                };
                if icon_button(
                    ui,
                    rect(start, y - 18., 40., 36.),
                    glyph,
                    &format!("{name} · {}", self.mic_hint()),
                    if live {
                        swatch().selected
                    } else {
                        swatch().field
                    },
                    if live {
                        swatch().accent
                    } else if ptt && !self.keys.blocked {
                        swatch().text
                    } else {
                        swatch().danger
                    },
                ) {
                    if ptt && self.unavailable() {
                        self.open_tab(Tab::Shortcuts);
                    } else {
                        self.toggle_mic();
                    }
                }
                start += 46.;
            }
            if !direct {
                let share = rect(start, y - 18., if compact { 161. } else { 174. }, 36.);
                let presenting = self.sharing.is_some() || self.room.sharing == Some(me);
                if presenting || self.requesting {
                    let label = if presenting {
                        "Ukončit sdílení"
                    } else {
                        "Zrušit žádost"
                    };
                    if button(
                        ui,
                        share,
                        label,
                        Some(Icon::Stop),
                        swatch().field,
                        swatch().danger,
                    ) {
                        self.stop_share();
                    }
                    start = share.right() + 8.;
                } else if !return_to_room && self.room.sharing.is_some() {
                    p.rect_filled(share, radius(10), swatch().field);
                    icon(&p, share.left_center() + vec2(20., 0.), Icon::Display, IRIS);
                    text(&p, share.left() + 38., y, "Sdílení běží", 14., swatch().sub);
                    ui.allocate_rect(share, Sense::hover())
                        .on_hover_text("Probíhá sdílení obrazovky");
                    start = share.right() + 8.;
                } else if !return_to_room && self.role_allows_share() {
                    if button(
                        ui,
                        share,
                        "Sdílet obrazovku",
                        (!compact).then_some(Icon::Display),
                        swatch().action,
                        swatch().text,
                    ) {
                        self.choose_source();
                    }
                    start = share.right() + 8.;
                }
                if return_to_room {
                    // Keep the room identifiable even with a native title bar.
                    // Reserve space for the hang-up button and a long call timer.
                    let reserve = if in_call { phone_width + 108. } else { 20. };
                    let width = (r.right() - start - reserve).min(248.);
                    self.return_from_people(ui, rect(start, y - 18., width, 36.), in_call);
                    start += width + 8.;
                    if !in_call {
                        return start;
                    }
                }
            }
            let phone = rect(start, y - 18., phone_width, 36.);
            let voices = if direct {
                0
            } else {
                self.room.listener_count()
            };
            let (label, fill, ink) = if in_call {
                (
                    "Ukončit hovor",
                    Color32::from_rgb(74, 38, 53),
                    swatch().danger,
                )
            } else if direct {
                ("Otevřít hovor", swatch().selected, swatch().accent)
            } else {
                ("Připojit k hovoru", swatch().selected, swatch().accent)
            };
            // A role update can remove the share button between press and release.
            // Its pointer action must never migrate to Join or Hang up.
            let mut phone_ui =
                ui.new_child(UiBuilder::new().id_salt("call-action").max_rect(phone));
            let phone_hit = button_response(
                &mut phone_ui,
                phone,
                label,
                (!compact).then_some(Icon::Phone),
                fill,
                ink,
            );
            phone_hit
                .widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
            let hint = if in_call || direct {
                label
            } else {
                "Připojit k hovoru se ztlumeným mikrofonem"
            };
            if phone_hit.on_hover_text(hint).clicked() {
                if direct && in_call {
                    self.finish_direct(true);
                } else if direct {
                    self.open_direct_call();
                } else if in_call {
                    self.end_call();
                } else {
                    self.listen_to_room(false);
                }
            }
            if voices > 0 {
                let at = phone.right_top() + vec2(-3., 3.);
                p.circle_filled(at, 10., swatch().action);
                center(&p, at, &voices.to_string(), 12., swatch().text);
            }
            start = phone.right() + 12.;
            if let Some(call) = self.social.audio.as_ref().or(self.call.as_ref()) {
                let clock = call_clock(ui.ctx(), call);
                if direct || (!return_to_room && r.width() >= 1040.) {
                    let title = self
                        .social
                        .audio_friend()
                        .map_or(self.find.title.as_str(), |(_, name)| name);
                    fit_text(
                        &p,
                        rect(start, y - 19., 125., 20.),
                        title,
                        14.,
                        swatch().accent,
                    );
                    text(&p, start, y + 10., &clock, 13., swatch().sub);
                    start += 134.;
                } else {
                    text(&p, start, y, &clock, 13., swatch().text);
                    start += if clock.len() > 5 { 75. } else { 50. };
                }
            }
        }
        if self.drift_audible() && self.room.sharing.is_none() && start + 52. <= r.right() {
            let waves = rect(start, y - 13., 46., 26.);
            start += 52.;
            let hit = ui
                .allocate_rect(waves, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let (fill, edge) =
                controls::interaction(&hit, Color32::TRANSPARENT, Color32::TRANSPARENT);
            panel(&p, waves, 5, fill, edge);
            controls::reveal(&p, &hit, waves);
            motion::waves(
                ui,
                waves,
                self.effects.moving && self.preferences.tab.is_none(),
            );
            let (sound, _) = self.playing_choice().track.label();
            if hit
                .on_hover_text(format!("{sound} · Nastavit zvukové pozadí"))
                .clicked()
            {
                self.guard_settings(settings_nav::Destination::Page(Tab::Voice, 1, ""));
            }
        }
        start
    }
}

#[cfg(test)]
mod fluent_tests {
    use super::*;

    #[test]
    fn restricted_member_cannot_start_sharing_but_can_always_stop() {
        use crate::net::custom::{Policy, Value, fixture};
        let ctx = Context::default();
        let mut app = BitWave {
            me: Some(1),
            ..Default::default()
        };
        app.room.join(1, "Eva".into()).unwrap();
        app.room.members.get_mut(&1).unwrap().profile = Some([9; 32]);
        app.media.board = std::sync::Arc::new(fixture(vec![Value::Policy(Policy {
            default: 3,
            ..Default::default()
        })]));
        let labels = |app: &mut BitWave| {
            let output = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    app.fluent_voice_panel(ui, rect(0., 0., 264., 156.));
                    app.room_controls(ui, rect(0., 180., 860., 52.), false);
                });
            });
            output
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let idle = labels(&mut app);
        assert!(
            !idle
                .iter()
                .any(|s| s == "Sdílet" || s == "Sdílet obrazovku")
        );
        app.choose_source();
        assert!(!app.confirm && app.gallery.is_none());
        assert_eq!(app.error, "Tvoje role nepovoluje sdílení obrazovky.");
        app.room.sharing = app.me;
        let live = labels(&mut app);
        assert!(live.iter().any(|s| s == "Zastavit"));
        assert!(live.iter().any(|s| s == "Ukončit sdílení"));
    }

    #[test]
    fn people_footer_names_the_room_and_never_starts_its_share() {
        use eframe::egui::Event as InputEvent;
        let ctx = Context::default();
        let mut app = BitWave {
            me: Some(1),
            ..Default::default()
        };
        app.room.join(1, "Eva".into()).unwrap();
        app.find.title = "Alfa".into();
        app.social.open = true;
        let area = rect(0., 0., 860., 52.);
        let frame = |app: &mut BitWave, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(area),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        assert!(app.room_controls(ui, area, false) <= area.right());
                    });
                },
            )
        };
        let output = frame(&mut app, vec![]);
        let mut point = None;
        for s in output.shapes {
            if let Shape::Text(t) = s.shape {
                assert_ne!(t.galley.text(), "Sdílet obrazovku");
                if t.galley.text() == "Zpět do místnosti · Alfa" {
                    point = Some(t.pos + t.galley.size() * 0.5);
                }
            }
        }
        let pos = point.expect("named return to the original room");
        for pressed in [true, false] {
            frame(
                &mut app,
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
        assert!(!app.social.open);
        assert!(!app.confirm && app.gallery.is_none() && app.preferences.tab.is_none());
    }

    #[test]
    fn member_actions_fit_small_drawer_and_voice_stays_visible_when_full() {
        let ctx = Context::default();
        let mut a = BitWave {
            me: Some(1),
            ticket: "sample".to_owned(),
            members_drawer: true,
            ..Default::default()
        };
        a.room.join(1, "Eva".into()).unwrap();
        activate(Appearance {
            scheme: Scheme::Fluent,
            ..Default::default()
        });
        let render = |a: &mut BitWave, w: f32, h: f32| {
            let area = rect(0., 0., w, h);
            ctx.run(
                RawInput {
                    screen_rect: Some(area),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        a.members_panel(ui, area, 1);
                    });
                },
            )
        };
        let shows = |out: &FullOutput, label: &str| {
            out.shapes.iter().any(|entry| {
                let Shape::Text(t) = &entry.shape else {
                    return false;
                };
                t.galley.text() == label
                    && entry
                        .clip_rect
                        .expand(1.)
                        .contains_rect(Rect::from_min_size(t.pos, t.galley.size()))
            })
        };
        let small = render(&mut a, 220., 365.);
        assert!(shows(&small, "Hlasový chat"));
        assert!(shows(&small, "Kopírovat pozvánku"));
        a.alerts.private = true;
        assert!(!shows(&render(&mut a, 220., 365.), "Kopírovat pozvánku"));
        a.alerts.private = false;
        for id in 2..=crate::room::CAPACITY {
            a.room.join(id as Peer, format!("Host {id}")).unwrap();
        }
        let full = render(&mut a, 264., 860.);
        assert!(shows(&full, "Hlasový chat"));
        assert!(!shows(&full, "Kopírovat pozvánku"));
        activate(Appearance {
            scheme: Scheme::Emerald,
            ..Default::default()
        });
    }
}
