//! The roster controls whichever room owns the devices, including a parked
//! room. Direct calls never borrow the visible room's link statistics.
use super::*;
use crate::metrics::LinkSample;

fn duration_label(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    if minutes >= 60 {
        format!("{}:{:02}:{seconds:02}", minutes / 60, minutes % 60)
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

pub(in crate::app) fn call_clock(ctx: &Context, call: &Call) -> String {
    let elapsed = call.elapsed();
    ctx.request_repaint_after(Duration::from_millis(
        1000 - u64::from(elapsed.subsec_millis()),
    ));
    duration_label(elapsed)
}

fn listeners(room: &Room, me: Option<Peer>) -> (String, String) {
    let participants = room
        .members
        .values()
        .filter(|m| m.listening && Some(m.id) != me)
        .map(|m| m.name.as_str())
        .collect::<Vec<_>>();
    let n = participants.len();
    let count = match n {
        0 => "Zatím nikdo nevolá".into(),
        1 => "1 účastník v hovoru".into(),
        2..=4 => format!("{n} účastníci v hovoru"),
        _ => format!("{n} účastníků v hovoru"),
    };
    (participants.join(", "), count)
}

// Use the worst currently measured QUIC path, just as the video HUD does.
// Missing samples are distinct from a measured absence of packet loss.
fn signal(link: LinkSample) -> (usize, &'static str) {
    if link.loss.is_some_and(|p| p >= 2.) {
        (1, "Ztráty paketů")
    } else if let Some(ms) = link.rtt_ms {
        if ms >= 300 {
            (1, "Vysoká odezva")
        } else if link.loss.is_some_and(|p| p >= 0.5) {
            (2, "Menší ztráty")
        } else if ms >= 150 {
            (2, "Vyšší odezva")
        } else if link.loss.is_none() {
            (0, "Jen odezva")
        } else if ms >= 80 {
            (3, "Dobré")
        } else {
            (4, "Výborné")
        }
    } else {
        (0, "Bez měření")
    }
}

fn quality(ui: &Ui, r: Rect, link: LinkSample, direct: bool) {
    let c = swatch();
    let (level, hint) = signal(link);
    let tint = match level {
        0 => c.sub,
        1 => c.danger,
        2 => AMBER,
        _ => c.accent,
    };
    let ms = link.rtt_ms.map_or("—".into(), |ms| format!("{ms} ms"));
    let loss = link.loss.map_or("—".into(), |v| format!("{v:.1} %"));
    let hit = ui.interact(r, ui.id().with("link-quality"), Sense::click());
    let p = ui.painter();
    if hit.hovered() || hit.has_focus() {
        p.rect_filled(r, 4, c.action);
    }
    for i in 0..4 {
        let h = 4. + 3. * i as f32;
        p.rect_filled(
            rect(r.left() + 4. + 5. * i as f32, r.center().y + 6. - h, 3., h),
            1,
            if i < level {
                tint
            } else {
                c.border.lerp_to_gamma(c.sub, 0.42)
            },
        );
    }
    let summary = if link.rtt_ms.is_none() {
        hint.to_owned()
    } else {
        format!("{ms}  ·  {hint}")
    };
    fit_text(
        p,
        r.with_min_x(r.left() + 30.).with_max_x(r.right() - 15.),
        &summary,
        14.,
        tint,
    );
    let at = r.right_center() - vec2(7., 0.);
    p.add(Shape::line(
        vec![at + vec2(-5., 2.5), at - vec2(0., 2.5), at + vec2(5., 2.5)],
        Stroke::new(1.8_f32, c.text),
    ));
    let desc = format!("Podrobnosti spojení · {summary}");
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &desc));
    let hit = hit
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(desc);
    if ui.is_enabled() {
        Popup::menu(&hit).show(|ui| {
            ui.set_width(245.);
            ui.colored_label(
                c.text,
                if direct {
                    "Soukromý hovor"
                } else {
                    "Spojení v místnosti"
                },
            );
            ui.separator();
            ui.label(format!("Odezva (RTT)   {ms}"));
            ui.label(format!("Ztráta odchozích paketů   {loss}"));
            ui.colored_label(c.sub, if direct {
                "Údaje z přenosu přes QUIC. Pomlčka značí nedostupné měření."
            } else {
                "Nejvyšší hodnoty všech spojení QUIC v místnosti. Pomlčka značí nedostupné měření."
            });
        });
    }
}

fn voice_heading(ui: &Ui, heading: Rect, title: &str, hint: &str, activity: f32) -> bool {
    let c = swatch();
    let p = ui.painter();
    let head = ui.interact(heading, ui.id().with("voice-title"), Sense::click());
    if head.hovered() || head.has_focus() {
        p.rect_filled(heading, 4, c.action);
    }
    let wave_at = heading.left_center() + vec2(12., 0.);
    let phase = if activity > 0. {
        ui.input(|i| i.time as f32) * 8.
    } else {
        0.
    };
    for (i, h) in [7., 13., 18., 10., 7.].into_iter().enumerate() {
        let height = h + activity.min(1.).sqrt() * (phase + i as f32 * 1.6).sin() * 4.;
        p.rect_filled(
            Rect::from_center_size(wave_at + vec2((i as f32 - 2.) * 4.5, 0.), vec2(2.4, height)),
            1,
            c.accent,
        );
    }
    fit_text(
        p,
        heading.with_min_x(heading.left() + 33.),
        title,
        16.,
        c.text,
    );
    head.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), hint));
    head.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(hint)
        .clicked()
}

impl BitWave {
    pub(super) fn voice_panel_height(&self, area: Rect) -> f32 {
        (area.height() * 0.25).clamp(122., 156.)
    }

    pub(super) fn fluent_voice_panel(&mut self, ui: &mut Ui, r: Rect) {
        let c = swatch();
        let direct = self.dm_calling();
        let remote = self
            .hub
            .parked()
            .find(|room| room.calling || room.presenting || room.requesting);
        let remote_id = remote.as_ref().map(|tab| tab.id);
        let (call, session) = if direct {
            (self.social.audio.as_ref(), self.social.audio_target())
        } else if remote_id.is_some() {
            self.hub
                .parked_audio()
                .map_or((None, None), |(call, session)| (Some(call), session))
        } else {
            (self.call.as_ref(), self.session.as_ref())
        };
        let room = remote.as_ref().map_or(&self.room, |tab| tab.room);
        let reconnecting = !direct && room.reconnecting;
        let requesting = remote
            .as_ref()
            .map_or(self.requesting, |tab| tab.requesting);
        let sharing = !direct
            && (requesting
                || remote.as_ref().map_or_else(
                    || self.sharing.is_some() || self.me.is_some() && self.room.sharing == self.me,
                    |tab| tab.presenting,
                ));
        let can_act = !self.media_locked()
            && !self.alerts.private
            && !self.endpoint.updating()
            && !self.room_dialog_open()
            && !self.hub.sidebar.sections_expanded
            && !self.hub.sidebar.drawer
            && ui.is_enabled();
        let mut controls = ui.new_child(
            UiBuilder::new()
                .id_salt((
                    "voice-panel",
                    self.tab_id,
                    remote_id,
                    direct,
                    call.is_some(),
                    sharing,
                ))
                .max_rect(r),
        );
        if !can_act {
            controls.disable();
        }
        let p = controls.painter().clone();
        p.hline(r.x_range(), r.top(), Stroke::new(1_f32, c.border));
        let area = r.shrink2(vec2(if r.width() < 240. { 12. } else { 16. }, 0.));
        let compact = r.height() < 140.;
        let buttons = area.with_max_y(area.bottom() - if compact { 8. } else { 21. });
        let buttons = buttons.with_min_y(buttons.bottom() - if compact { 36. } else { 40. });
        let heading = area.with_max_y(area.top() + if compact { 32. } else { 42. });
        let info = area
            .with_min_y(heading.bottom())
            .with_max_y(buttons.top() - if compact { 4. } else { 8. });
        let top = info.with_max_y(info.center().y);
        let bottom = info.with_min_y(top.bottom());
        let (title, header_hint) = if direct {
            (
                self.social
                    .audio_friend()
                    .map_or("Soukromý hovor", |(_, name)| name),
                "Otevřít soukromý hovor".to_owned(),
            )
        } else if let Some(tab) = &remote {
            (tab.title, format!("Vrátit se do místnosti · {}", tab.title))
        } else {
            ("Hlasový chat", "Nastavení zvuku".to_owned())
        };
        let activity = if !direct && call.is_some() && self.effects.moving {
            session.map_or(0., |s| {
                room.members
                    .values()
                    .filter(|m| m.mic)
                    .map(|m| s.mixer.activity(m.id))
                    .fold(0., f32::max)
            })
        } else {
            0.
        };
        let open = voice_heading(&controls, heading, title, &header_hint, activity);
        let screen_hint = if sharing {
            "Zastavit sdílení obrazovky"
        } else if direct {
            "Sdílení při soukromém hovoru není dostupné"
        } else if room.sharing.is_some() {
            "Obrazovku už sdílí někdo jiný"
        } else if remote_id.is_some() {
            &header_hint
        } else {
            "Sdílet obrazovku"
        };
        let screen_enabled = can_act && !direct && (sharing || room.sharing.is_none());
        let screen_glyph = Some(if sharing { Icon::Stop } else { Icon::Display });
        let (mut join, mut hang, mut mic, mut sound) = (false, false, false, false);
        let screen;
        let (ptt, blocked) = self.owner_ptt();
        if let Some(call) = call {
            let clock = call_clock(controls.ctx(), call);
            let status = if reconnecting {
                "Obnovuji…"
            } else if requesting {
                "Žádám o sdílení"
            } else if sharing {
                "Hovor a sdílení"
            } else {
                "Připojeno"
            };
            let tint = if reconnecting || requesting {
                AMBER
            } else {
                c.accent
            };
            let timer = top.with_min_x(top.right() - if clock.len() > 5 { 72. } else { 48. });
            p.circle_filled(top.left_center() + vec2(5., 0.), 3.5, tint);
            fit_text(
                &p,
                top.with_min_x(top.left() + 15.)
                    .with_max_x(timer.left() - 2.),
                status,
                14.,
                tint,
            );
            center(&p, timer.center(), &clock, 14., c.text);
            let link = session
                .filter(|_| !reconnecting)
                .map(|s| s.metrics.snapshot().link)
                .unwrap_or_default();
            quality(&controls, bottom, link, direct);
            let width = (buttons.width() - 3. * 7.) / 4.;
            let slot = |i: f32| {
                rect(
                    buttons.left() + i * (width + 7.),
                    buttons.top(),
                    width,
                    buttons.height(),
                )
            };
            let (glyph, name) = if ptt && self.unavailable() {
                (Icon::Keyboard, "Nastavit Push to Talk")
            } else if call.mic() {
                (Icon::Mic, "Ztlumit mikrofon")
            } else if ptt && !blocked {
                (Icon::Push, "Zablokovat Push to Talk")
            } else if ptt {
                (Icon::Mute, "Povolit Push to Talk")
            } else {
                (Icon::Mute, "Zapnout mikrofon")
            };
            mic = voice_control(&controls, slot(0.), Some(glyph), name, call.mic(), can_act);
            let mic_on = call.mic();
            let peak = if mic_on && !reconnecting && can_act {
                (self
                    .voice_settings
                    .level
                    .load(std::sync::atomic::Ordering::Relaxed) as f32
                    / 100.)
                    .clamp(0., 1.)
            } else {
                0.
            };
            let bar = slot(0.).shrink(4.);
            let meter = bar.with_min_y(bar.bottom() - 3.);
            let color = if !mic_on || peak >= 0.97 {
                c.danger
            } else if peak > 0.82 {
                AMBER
            } else {
                c.accent
            };
            p.rect_filled(
                meter,
                1,
                color.gamma_multiply(if mic_on { 0.20 } else { 0.75 }),
            );
            if mic_on {
                p.rect_filled(
                    meter.with_max_x(meter.left() + meter.width() * peak),
                    1,
                    color,
                );
            }
            if !compact {
                for (i, label) in [
                    if mic_on { "Mikrofon" } else { "Ztlumeno" },
                    "Zvuk",
                    if sharing { "Zastavit" } else { "Sdílet" },
                    "Zavěsit",
                ]
                .iter()
                .enumerate()
                {
                    let r = slot(i as f32);
                    center(
                        &p,
                        r.center_bottom() + vec2(0., 9.),
                        label,
                        if r.width() < 50. { 10. } else { 11. },
                        if i == 0 && !mic_on { c.danger } else { c.sub },
                    );
                }
            }
            let silent = self.voice_settings.silent();
            sound = voice_control(
                &controls,
                slot(1.),
                Some(if silent { Icon::Silent } else { Icon::Speaker }),
                if silent {
                    "Zapnout poslech"
                } else {
                    "Vypnout poslech hovoru, sdílení a pozadí"
                },
                !silent,
                can_act,
            );
            screen = voice_control(
                &controls,
                slot(2.),
                screen_glyph,
                screen_hint,
                sharing,
                screen_enabled,
            );
            hang = voice_control(&controls, slot(3.), None, "Ukončit hovor", false, can_act);
        } else {
            let (names, count) = listeners(room, self.me.filter(|_| remote_id.is_none()));
            let (primary, secondary) = if direct {
                ("Soukromé volání", "Otevři podrobnosti hovoru")
            } else if reconnecting {
                ("Obnovuji spojení…", "Čekám na síť")
            } else if requesting {
                ("Čekám na sdílení…", count.as_str())
            } else if sharing {
                ("Sdílíš obrazovku", count.as_str())
            } else if names.is_empty() {
                (count.as_str(), "Mikrofon bude vypnutý")
            } else {
                (names.as_str(), count.as_str())
            };
            fit_text(&p, top, primary, 14., c.text);
            fit_text(&p, bottom, secondary, 14., c.sub);
            if !direct && !names.is_empty() {
                controls
                    .interact(info, controls.id().with("listeners"), Sense::hover())
                    .on_hover_text(names);
            }
            let label = if direct {
                "Otevřít hovor"
            } else if remote_id.is_some() {
                "Zpět do místnosti"
            } else {
                "Připojit k hovoru"
            };
            let left = buttons.with_max_x(buttons.right() - 48.);
            if !compact && !direct {
                center(
                    &p,
                    pos2(buttons.right() - 20., buttons.bottom() + 9.),
                    if sharing { "Zastavit" } else { "Sdílet" },
                    11.,
                    c.sub,
                );
            }
            let hit = button_response(&mut controls, left, label, None, c.selected, c.accent);
            hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can_act, label));
            join = hit
                .on_hover_text(if direct || remote_id.is_some() {
                    header_hint.as_str()
                } else {
                    "Připojit k hovoru se ztlumeným mikrofonem"
                })
                .clicked();
            screen = voice_control(
                &controls,
                buttons.with_min_x(left.right() + 8.),
                screen_glyph,
                screen_hint,
                sharing,
                screen_enabled,
            );
        }
        if !can_act {
            return;
        }
        if hang {
            if direct {
                self.finish_direct(true);
            } else {
                self.with_owner(|a| {
                    a.end_call();
                    if remote_id.is_some() {
                        a.playback = None;
                    }
                });
                self.hub.restore_audio |= remote_id.is_some();
            }
        } else if mic {
            if ptt && self.unavailable() {
                self.open_tab(Tab::Shortcuts);
            } else if direct {
                self.toggle_mic();
            } else {
                self.with_owner(Self::toggle_mic);
            }
        } else if sound {
            self.toggle_sound();
        } else if screen && sharing {
            self.with_owner(Self::stop_share);
            self.hub.restore_audio |= remote_id.is_some();
        } else if open || join || screen {
            if let Some(id) = remote_id {
                self.hub.select(id);
            } else if direct {
                self.open_friends(true);
            } else if screen {
                self.choose_source();
            } else if open {
                self.open_tab(Tab::Voice);
            } else {
                self.listen_to_room(false);
            }
        }
    }
}

// The red handset has its own shape. An inactive room never shows a
// destructive action or a button that might start a microphone by accident.
pub(in crate::app) fn voice_control(
    ui: &Ui,
    r: Rect,
    glyph: Option<Icon>,
    label: &str,
    active: bool,
    enabled: bool,
) -> bool {
    let c = swatch();
    let hit = ui.interact(
        r,
        ui.id().with(("voice-control", glyph.map(|g| g as u8))),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hot = enabled && (hit.hovered() || hit.has_focus());
    let p = ui.painter();
    if let Some(glyph) = glyph {
        panel(
            p,
            r,
            3,
            if hot {
                c.action
            } else if active {
                c.selected
            } else {
                c.panel
            },
            if hot || active { c.accent } else { c.border },
        );
        if matches!(glyph, Icon::Speaker | Icon::Silent) {
            fluent::headphones(p, r.center(), matches!(glyph, Icon::Silent));
        } else {
            icon(
                p,
                r.center(),
                glyph,
                if !enabled {
                    c.sub
                } else if matches!(glyph, Icon::Mute) {
                    c.danger
                } else if active {
                    c.accent
                } else {
                    c.text
                },
            );
        }
    } else {
        p.rect_filled(
            r,
            3,
            if !enabled {
                c.action
            } else if hot {
                c.danger
            } else {
                Color32::from_rgb(210, 59, 61)
            },
        );
        let pt = r.center();
        p.add(Shape::line(
            vec![
                pt + vec2(-9., 1.),
                pt + vec2(-7., -1.),
                pt + vec2(-3., -2.),
                pt + vec2(3., -2.),
                pt + vec2(7., -1.),
                pt + vec2(9., 1.),
            ],
            Stroke::new(3_f32, Color32::WHITE),
        ));
        for x in [-8., 8.] {
            p.rect_filled(
                Rect::from_center_size(pt + vec2(x, 2.), vec2(6., 5.)),
                2,
                Color32::WHITE,
            );
        }
    }
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    let hit = hit.on_hover_text(label);
    enabled && hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_runs_past_an_hour() {
        for (seconds, label) in [
            (0, "00:00"),
            (61, "01:01"),
            (3600, "1:00:00"),
            (90061, "25:01:01"),
        ] {
            assert_eq!(duration_label(Duration::from_secs(seconds)), label);
        }
    }

    #[test]
    fn listeners_exclude_text_only_members_and_the_current_identity() {
        let mut room = Room::default();
        for (id, name) in [(1, "Já"), (2, "Klára"), (3, "Filip"), (4, "Josef")] {
            room.join(id, name.into()).unwrap();
            room.members.get_mut(&id).unwrap().listening = id != 4;
        }
        assert_eq!(
            listeners(&room, Some(1)),
            ("Klára, Filip".into(), "2 účastníci v hovoru".into())
        );
        room.members.get_mut(&3).unwrap().listening = false;
        assert_eq!(
            listeners(&room, Some(1)),
            ("Klára".into(), "1 účastník v hovoru".into())
        );
    }

    #[test]
    fn signal_never_implies_unmeasured_packet_loss_was_zero() {
        let mut link = LinkSample::default();
        assert_eq!(signal(link), (0, "Bez měření"));
        link.rtt_ms = Some(12);
        assert_eq!(signal(link), (0, "Jen odezva"));
        link.loss = Some(0.);
        assert_eq!(signal(link).0, 4);
        link.loss = Some(0.5);
        assert_eq!(signal(link), (2, "Menší ztráty"));
        link.loss = Some(3.);
        assert_eq!(signal(link), (1, "Ztráty paketů"));
        link.loss = Some(0.);
        link.rtt_ms = Some(350);
        assert_eq!(signal(link), (1, "Vysoká odezva"));
    }

    #[test]
    fn before_joining_listeners_and_muted_entry_fit_the_narrow_roster() {
        let ctx = Context::default();
        let mut app = BitWave {
            me: Some(1),
            ..Default::default()
        };
        for (id, name) in [(1, "Já"), (2, "Klára"), (3, "Filip")] {
            app.room.join(id, name.into()).unwrap();
            app.room.members.get_mut(&id).unwrap().listening = id != 1;
        }
        for (w, h) in [(220., 365.), (244., 590.), (264., 860.)] {
            let area = rect(0., 0., w, h);
            let foot = area.with_min_y(area.bottom() - app.voice_panel_height(area));
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(area),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        app.fluent_voice_panel(ui, foot);
                    });
                },
            );
            for label in [
                "Hlasový chat",
                "Klára, Filip",
                "2 účastníci v hovoru",
                "Připojit k hovoru",
            ] {
                assert!(
                    output.shapes.iter().any(|entry| matches!(&entry.shape,
                    Shape::Text(t) if t.galley.text() == label && foot.intersect(entry.clip_rect)
                        .expand(1.).contains_rect(Rect::from_min_size(t.pos, t.galley.size())))),
                    "{w} × {h} · {label}"
                );
            }
        }
    }

    #[test]
    fn connection_details_open_on_click_and_report_actual_measurements() {
        use eframe::egui::Event as InputEvent;
        let ctx = Context::default();
        let link = LinkSample {
            rtt_ms: Some(87),
            loss: Some(3.5),
            ..Default::default()
        };
        let row = rect(110., 300., 200., 30.);
        let frame = |events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 400., 400.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        quality(ui, row, link, true);
                    });
                },
            )
        };
        frame(vec![]);
        for pressed in [true, false] {
            frame(vec![
                InputEvent::PointerMoved(row.center()),
                InputEvent::PointerButton {
                    pos: row.center(),
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        assert!(Popup::is_any_open(&ctx));
        let out = frame(vec![]);
        for expected in ["Soukromý hovor", "87 ms", "3.5 %"] {
            assert!(out.shapes.iter().any(|entry|
                matches!(&entry.shape, Shape::Text(t) if t.galley.text().contains(expected))),
                "{expected}");
        }
    }
}
