//! Navigation and media controls stay available with the roster closed.
use super::*;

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
                "Hledám další členy"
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
            ("Připojeno", MINT)
        } else {
            (status, IRIS)
        };
        (short, status, tint)
    }

    pub(super) fn members_panel(&mut self, ui: &mut Ui, r: Rect, me: Peer) -> bool {
        let p = ui.painter().clone();
        p.rect_filled(r, 0, INPUT);
        p.vline(r.left(), r.y_range(), Stroke::new(1_f32, BORDER));
        p.hline(r.x_range(), r.top() + 72., Stroke::new(1_f32, BORDER));
        let count = self.room.members.len();
        text(&p, r.left() + 16., r.top() + 36., "Členové", 17., TEXT);
        text(
            &p,
            r.left() + 88.,
            r.top() + 36.,
            &format!("{count} / {}", crate::room::CAPACITY),
            14.,
            SUB,
        );
        let close = icon_button(
            ui,
            rect(r.right() - 46., r.top() + 18., 36., 36.),
            Icon::Close,
            "Skrýt členy",
            INPUT,
            SUB,
        );
        let area = r.with_min_y(r.top() + 72.).shrink2(vec2(12., 6.));
        let mut list = ui.new_child(UiBuilder::new().max_rect(area));
        list.set_clip_rect(area.intersect(ui.clip_rect()));
        ScrollArea::vertical()
            .id_salt("people")
            .show(&mut list, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let height = (area.height() / crate::room::CAPACITY as f32)
                    .floor()
                    .clamp(45., 54.);
                let w = ui.available_width();
                let mut leaving = self.effects.departures().peekable();
                for m in self.room.members.values() {
                    while let Some(id) = leaving.next_if(|id| *id < m.id) {
                        self.effects.leaving(ui, id, w, height);
                    }
                    let (rr, member) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
                    if !ui.is_rect_visible(rr) {
                        continue;
                    }
                    let x = rr.left();
                    let cy = rr.center().y;
                    let at = pos2(x + 20., cy);
                    self.effects.ripple(ui.painter(), at, m.id);
                    let volume = self
                        .session
                        .as_ref()
                        .filter(|_| m.mic)
                        .map_or(0., |s| s.mixer.activity(m.id));
                    if volume > 0. {
                        if self.effects.moving {
                            let wave = ui.input(|i| (i.time * 8.0).sin() as f32 * 0.5 + 0.5);
                            let p = ui.painter();
                            let pulse = volume.sqrt();
                            p.circle_filled(
                                at,
                                19. + (2. + wave * 3.) * pulse,
                                MINT.gamma_multiply(0.09 * pulse),
                            );
                            p.circle_stroke(
                                at,
                                18.5 + wave * pulse * 2.5,
                                Stroke::new(1.6 + pulse, MINT.gamma_multiply(pulse)),
                            );
                            ui.ctx().request_repaint_after(Duration::from_millis(16));
                        } else {
                            ui.painter()
                                .circle_stroke(at, 19., Stroke::new(2_f32, MINT));
                        }
                    }
                    if !self.media.portraits.draw(
                        ui,
                        at,
                        34.,
                        m.profile.and_then(|key| self.media.names.avatar(&key)),
                    ) {
                        avatar(ui.painter(), at, &m.name, m.id);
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
                    member.on_hover_text(format!("{} · {microphone}\n{route}", m.name));
                    let name = rect(
                        x + 46.,
                        cy - 20.,
                        w - if m.listening { 76. } else { 48. },
                        20.,
                    );
                    let title = if m.id == me {
                        format!("{}  ·  Ty", m.name)
                    } else {
                        m.name.clone()
                    };
                    if m.id == me
                        && ui
                            .painter()
                            .layout_no_wrap(title.clone(), FontId::proportional(15.), TEXT)
                            .size()
                            .x
                            > name.width()
                    {
                        let suffix = name.right() - 23.;
                        fit_text(
                            ui.painter(),
                            name.with_max_x(suffix - 4.),
                            &m.name,
                            15.,
                            TEXT,
                        );
                        text(ui.painter(), suffix, name.center().y, "Ty", 13., MINT);
                    } else {
                        fit_text(ui.painter(), name, &title, 15., TEXT);
                    }
                    let role = if self.room.sharing == Some(m.id) {
                        "Sdílí obrazovku"
                    } else if volume > 0. {
                        "Mluví"
                    } else if m.listening && !m.mic {
                        "Ztlumeno"
                    } else if m.listening {
                        "V hovoru"
                    } else if m.links + 1 < count {
                        "Připojování…"
                    } else {
                        "V chatu"
                    };
                    text(
                        ui.painter(),
                        x + 46.,
                        cy + 10.,
                        role,
                        12.5,
                        if m.listening && m.mic || self.room.sharing == Some(m.id) {
                            MINT
                        } else {
                            SUB
                        },
                    );
                    if m.listening {
                        icon(
                            ui.painter(),
                            pos2(rr.right() - 13., cy),
                            if m.mic { Icon::Mic } else { Icon::Mute },
                            if m.mic { MINT } else { SUB },
                        );
                    }
                }
                for id in leaving {
                    self.effects.leaving(ui, id, w, height);
                }
            });
        close
    }

    pub(super) fn room_controls(&mut self, ui: &mut Ui, r: Rect, remote: bool) -> f32 {
        let p = ui.painter().clone();
        let me = self.me.expect("active room");
        let y = r.center().y;
        let x = r.left() + 12.;
        let profile = rect(x, y - 20., if r.width() >= 960. { 144. } else { 42. }, 40.);
        let (_, status, tint) = self.connection_status();
        let hit = ui
            .interact(profile, ui.id().with("room-profile"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("{} · Profil v místnosti\n{status}", self.name));
        if hit.hovered() || hit.has_focus() {
            p.rect_filled(profile, 9, FIELD);
        }
        let at = pos2(x + 19., y);
        let picture = self.room.members[&me]
            .profile
            .and_then(|key| self.media.names.avatar(&key));
        if !self.media.portraits.draw(ui, at, 34., picture) {
            avatar(&p, at, &self.name, me);
        }
        let dot = at + vec2(12., 12.);
        p.circle_filled(dot, 6., PANEL);
        p.circle_filled(dot, 4., tint);
        if profile.width() > 42. {
            fit_text(&p, rect(x + 44., y - 19., 98., 20.), &self.name, 14., TEXT);
            text(&p, x + 44., y + 10., "Můj profil", 12., SUB);
        }
        if hit.clicked() {
            self.open_tab(Tab::Room);
        }
        p.vline(
            profile.right() + 5.,
            y - 13. ..=y + 13.,
            Stroke::new(1_f32, BORDER),
        );
        let mut start = profile.right() + 16.;
        if self.drift_audible() && self.room.sharing.is_none() {
            let waves = rect(start, y - 13., 46., 26.);
            start += 52.;
            motion::waves(
                ui,
                waves,
                self.effects.moving && self.preferences.tab.is_none(),
            );
            let (sound, _) = self.playing_choice().track.label();
            if ui
                .allocate_rect(waves, Sense::click())
                .on_hover_text(format!("{sound} · Nastavit zvukové pozadí"))
                .clicked()
            {
                self.open_tab(Tab::Notifications);
            }
        }
        let in_call = self.call.is_some();
        if in_call && r.width() >= 1160. && !remote {
            fit_text(
                &p,
                rect(start, y - 19., 125., 20.),
                &self.find.title,
                14.,
                MINT,
            );
            text(&p, start, y + 10., "V hovoru", 12., SUB);
            start += 134.;
        }
        let control = |slot: usize| rect(start + slot as f32 * 46., y - 18., 40., 36.);
        if icon_button(
            ui,
            control(0),
            Icon::Settings,
            "Nastavení zvuku",
            FIELD,
            TEXT,
        ) {
            self.open_tab(Tab::Voice);
        }
        // A parked call has its own sound button next to the owner.
        let parked_call = remote && self.hub.owner_has_call();
        if !parked_call {
            let muted = self.voice_settings.silent();
            if icon_button(
                ui,
                control(1),
                if muted { Icon::Silent } else { Icon::Speaker },
                if muted {
                    "Zapnout poslech"
                } else {
                    "Vypnout poslech hovoru, sdílení a pozadí"
                },
                FIELD,
                if muted { ROSE } else { TEXT },
            ) {
                self.toggle_sound();
            }
        }
        if !remote {
            let voices = self.room.listener_count();
            let phone = control(if in_call { 4 } else { 3 });
            if let Some(call) = &self.call {
                let live = call.mic();
                let ptt = self.use_ptt();
                let (glyph, name) = if ptt && self.unavailable() {
                    (Icon::Keyboard, "Nastavit PTT")
                } else if live {
                    (Icon::Mic, "Ztlumit")
                } else if ptt && !self.keys.blocked {
                    (Icon::Push, "PTT · připraveno")
                } else if ptt {
                    (Icon::Mute, "Povolit PTT")
                } else {
                    (Icon::Mute, "Zapnout mikrofon")
                };
                if icon_button(
                    ui,
                    control(2),
                    glyph,
                    &format!("{name} · {}", self.mic_hint()),
                    if live { SELECTED } else { FIELD },
                    if live { MINT } else { TEXT },
                ) {
                    if ptt && self.unavailable() {
                        self.open_tab(Tab::Shortcuts);
                    } else {
                        self.toggle_mic();
                    }
                }
                if icon_button(
                    ui,
                    phone,
                    Icon::Phone,
                    "Odejít z hovoru",
                    Color32::from_rgb(74, 38, 53),
                    ROSE,
                ) {
                    self.end_call();
                }
            } else if icon_button(ui, phone, Icon::Phone, "Připojit se k hovoru", MINT, INK) {
                if self.social.call.is_some() {
                    self.social.open = true;
                    self.social.error = "Nejdřív ukonči soukromý hovor.".into();
                } else {
                    self.listen_to_room(false);
                }
            }
            if voices > 0 {
                let at = phone.right_top() + vec2(-3., 3.);
                p.circle_filled(at, 10., ACTION);
                center(&p, at, &voices.to_string(), 12., TEXT);
            }
            let share = control(if in_call { 3 } else { 2 });
            match (self.room.sharing, self.requesting) {
                (Some(id), _) if id == me => {
                    if icon_button(ui, share, Icon::Stop, "Ukončit sdílení", FIELD, ROSE) {
                        self.stop_share();
                    }
                }
                (Some(_), _) | (None, true) => {
                    let hint = if self.requesting {
                        "Čekám na potvrzení…"
                    } else {
                        "Probíhá sdílení obrazovky"
                    };
                    icon(&p, share.center(), Icon::Display, IRIS);
                    ui.allocate_rect(share, Sense::hover()).on_hover_text(hint);
                }
                (None, false) => {
                    if icon_button(ui, share, Icon::Display, "Sdílet obrazovku", ACTION, TEXT) {
                        self.choose_source();
                    }
                }
            }
        }
        start
            + 46.
                * if parked_call {
                    1.
                } else if remote {
                    2.
                } else if in_call {
                    5.
                } else {
                    4.
                }
    }
}
