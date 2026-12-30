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
pub(in crate::app) fn signal(link: LinkSample) -> (usize, &'static str) {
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

fn stream_details(ui: &mut Ui, name: &str, stats: Option<crate::audio::opus::Stats>, stereo: bool) {
    ui.separator();
    ui.add(Label::new(RichText::new(name).strong()).truncate());
    let Some(s) = stats else {
        ui.label("PCM · 16 kHz · starší klient");
        return;
    };
    let mode = if stereo { "stereo" } else { "mono" };
    ui.label(format!("Opus · 48 kHz · {mode} · {:.0} kb/s", s.kbps))
        .on_hover_text("Průměrný datový tok přijatých snímků bez síťové režie.");
    ui.label(format!("Kolísání příchodu   {:.1} ms", s.jitter_ms));
    ui.label(format!(
        "V paměti   {} ms   ·   cíl {} ms",
        s.buffered_ms, s.target_ms
    ));
    if !stereo {
        ui.label(format!("Obnoveno (FEC)   {}", s.fec))
            .on_hover_text("Chybějící snímky obnovené pomocí dat v dalším paketu.");
    }
    ui.label(format!("Nahrazeno (PLC)   {}", s.plc))
        .on_hover_text("Chybějící snímky, jejichž zvuk odhadl dekodér.");
    ui.label(format!(
        "Pozdě   {}   ·   vynecháno   {}",
        s.late, s.dropped
    ));
    ui.label(format!("Opětovné načtení   {}", s.restarts))
        .on_hover_text("Kolikrát musel přehrávač po výpadku znovu naplnit paměť.");
}

fn quality(ui: &Ui, r: Rect, link: LinkSample, direct: bool, details: impl FnOnce(&mut Ui)) {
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
    let (fill, edge) = controls::interaction(&hit, Color32::TRANSPARENT, Color32::TRANSPARENT);
    p.rect(r, 4, fill, Stroke::new(1_f32, edge), StrokeKind::Inside);
    controls::reveal(p, &hit, r);
    signal_bars(p, r, level, tint);
    let summary = if link.rtt_ms.is_none() {
        "Podrobnosti spojení".to_owned()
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
        context_menu::surface(ui, Popup::menu(&hit), 245., |ui| {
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
            if level <= 2 {
                ui.colored_label(c.sub, match level {
                    1 => "Omez další přenosy nebo zkus stabilnější připojení.",
                    2 => "Při výpadcích sniž datový tok sdílení.",
                    _ => "Na vyhodnocení kvality zatím chybí měření.",
                });
            }
            details(ui);
        });
    }
}

pub(in crate::app) fn signal_bars(p: &Painter, r: Rect, level: usize, tint: Color32) {
    let c = swatch();
    for i in 0..4 {
        let h = 4. + 3. * i as f32;
        p.rect_filled(
            rect(r.left() + 4. + 5. * i as f32, r.center().y + 6. - h, 3., h),
            1,
            if i < level { tint } else { c.border.lerp_to_gamma(c.sub, 0.42) },
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ShareAction {
    Start,
    Stop,
    Cancel,
}

impl ShareAction {
    fn available(direct: bool, remote: bool, sharing: bool, start_blocked: bool) -> Option<Self> {
        if direct {
            None
        } else if sharing {
            // Stopping our own stream must stay possible from any room.
            Some(Self::Stop)
        } else if remote || start_blocked {
            None
        } else {
            Some(Self::Start)
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Start => "Sdílet",
            Self::Stop => "Ukončit\nsdílení",
            Self::Cancel => "Zrušit\nžádost",
        }
    }

    fn clicked(self, ui: &Ui, r: Rect, enabled: bool) -> bool {
        let (icon, hint) = match self {
            Self::Start => (Icon::Display, "Sdílet obrazovku"),
            Self::Stop => (Icon::Stop, "Ukončit sdílení"),
            Self::Cancel => (Icon::Stop, "Zrušit žádost"),
        };
        voice_control(ui, r, Some(icon), hint, self == Self::Stop, enabled)
    }
}

pub(in crate::app) fn listening_button(
    ui: &Ui,
    r: Rect,
    state: voice::Listening,
    enabled: bool,
) -> bool {
    let hit = voice_control(ui, r, Some(state.icon()), &state.hint(), !state.silent(), enabled);
    state.link.badge(ui.painter(), r);
    if state.device_muted || state.waiting {
        fluent::device_badge(ui.painter(), r);
    }
    hit
}

fn voice_heading(
    ui: &Ui,
    heading: Rect,
    title: &str,
    hint: Option<&str>,
    activity: f32,
    go_back: bool,
    link: voice::Link,
) -> bool {
    let c = swatch();
    let p = ui.painter();
    let clicked = hint.is_some_and(|hint| {
        let head = ui.interact(heading, ui.id().with("voice-title"), Sense::click());
        let (fill, edge) = controls::interaction(&head, Color32::TRANSPARENT, Color32::TRANSPARENT);
        p.rect(
            heading,
            4,
            fill,
            Stroke::new(1_f32, edge),
            StrokeKind::Inside,
        );
        controls::reveal(p, &head, heading);
        head.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), hint));
        head.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(hint)
            .clicked()
    });
    let wave_at = heading.left_center() + vec2(12., 0.);
    if go_back {
        icon(p, wave_at, Icon::Back, c.accent);
    } else {
        let phase =
            if activity > 0. && ui.style().animation_time > 0. && motion::visible(ui, heading) {
                ui.input(|i| i.time as f32) * 8.
            } else {
                0.
            };
        for (i, h) in [7., 13., 18., 10., 7.].into_iter().enumerate() {
            let height = h + activity.min(1.).sqrt() * (phase + i as f32 * 1.6).sin() * 4.;
            p.rect_filled(
                Rect::from_center_size(
                    wave_at + vec2((i as f32 - 2.) * 4.5, 0.),
                    vec2(2.4, height),
                ),
                1,
                c.accent,
            );
        }
    }
    let mut label = heading.with_min_x(heading.left() + 33.);
    if let Some(percent) = link.battery() {
        let color = link.color();
        let value = link.percent(percent);
        let width = if value.starts_with('≈') { 48. } else { 40. };
        let at = heading.right_center() - vec2(width + 12., 0.);
        let body = Rect::from_center_size(at, vec2(16., 9.));
        p.rect_stroke(body, 2, Stroke::new(1.2_f32, color), StrokeKind::Inside);
        p.rect_filled(Rect::from_center_size(at + vec2(9., 0.), vec2(2., 4.)), 1, color);
        if percent > 0 {
            let fill = body.shrink(2.);
            p.rect_filled(fill.with_max_x(fill.left() + fill.width() * percent as f32 / 100.), 1, color);
        }
        center(p, heading.right_center() - vec2(width / 2., 0.), &value, 12., color);
        label = label.with_max_x(body.left() - 6.);
    }
    fit_text(
        p,
        label,
        title,
        16.,
        if go_back { c.accent } else { c.text },
    );
    clicked
}

impl BitWave {
    pub(in crate::app) fn microphone_button(
        &self,
        ui: &Ui,
        r: Rect,
        glyph: Icon,
        hint: &str,
        enabled: bool,
    ) -> bool {
        let link = self.mic_link();
        let external = self.device_mic_muted();
        let hint = if external {
            link.hint(&format!("{}\n{hint}", self.device_mic_hint()))
        } else {
            link.hint(hint)
        };
        let hit = voice_control(ui, r, Some(if external { Icon::Mute } else { glyph }),
            &hint, self.active_mic() && !external, enabled);
        link.badge(ui.painter(), r);
        if external {
            fluent::device_badge(ui.painter(), r);
        }
        hit
    }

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
        let buttons = area.with_max_y(area.bottom() - if compact { 8. } else if sharing { 28. } else { 21. });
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
            let back = if call.is_some() {
                "Zpět k hovoru"
            } else {
                "Zpět do místnosti"
            };
            (tab.title, format!("{back} · {}", tab.title))
        } else {
            ("Hlasový chat", "Nastavení zvuku".to_owned())
        };
        let activity = if !direct && remote_id.is_none() && call.is_some() && self.effects.moving {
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
        // Without live audio the explicit return button below already does this.
        let go_back = remote_id.is_some() && call.is_some();
        let clickable = call.is_some() || (!direct && remote_id.is_none());
        // The narrow drawer also covers the profile's global listening switch.
        let drawer_listen = self.members_drawer && call.is_none();
        let mut sound = drawer_listen
            && listening_button(
                &controls,
                heading
                    .with_min_x(heading.right() - 34.)
                    .shrink2(vec2(0., 2.)),
                self.listening(),
                can_act,
            );
        let output = self.listening().link;
        let open = voice_heading(
            &controls,
            if drawer_listen {
                heading.with_max_x(heading.right() - 40.)
            } else {
                heading
            },
            if go_back { header_hint.as_str() } else { title },
            clickable.then_some(header_hint.as_str()),
            activity,
            go_back,
            if output.battery().is_some() { output } else { self.mic_link() },
        );
        let share = ShareAction::available(
            direct,
            remote_id.is_some(),
            sharing,
            room.sharing.is_some() || !self.role_allows_share(),
        ).map(|action| if requesting { ShareAction::Cancel } else { action });
        let (mut join, mut hang, mut mic) = (false, false, false);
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
            quality(&controls, bottom, link, direct, |ui| {
                let Some(session) = session.filter(|_| !reconnecting) else {
                    return;
                };
                let speakers = session.mixer.diagnostics();
                let sound = session.track.stats();
                if speakers.is_empty() && sound.is_none() {
                    ui.weak("Čekám na příchozí zvuk.");
                    return;
                }
                ui.ctx().request_repaint_after(Duration::from_millis(500));
                ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                    for (id, stats) in speakers {
                        let name = if direct {
                            self.social.audio_friend().map_or("Hlas", |(_, n)| n)
                        } else {
                            room.members.get(&id).map_or("Hlas", |m| m.name.as_str())
                        };
                        stream_details(ui, name, stats, false);
                    }
                    if let Some(stats) = sound {
                        stream_details(ui, "Zvuk sdílené aplikace", Some(stats), true);
                    }
                });
            });
            let count = if share.is_some() { 4. } else { 3. };
            let width = (buttons.width() - (count - 1.) * 7.) / count;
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
            mic = self.microphone_button(&controls, slot(0.), glyph, name, can_act);
            let mic_on = call.mic() && !self.device_mic_muted();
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
            let listening = self.listening();
            if !compact {
                for (i, label) in [
                    Some(if self.device_mic_muted() {
                        "Zařízení"
                    } else if ptt {
                        "PTT"
                    } else if mic_on {
                        "Mikrofon"
                    } else {
                        "Ztlumeno"
                    }),
                    Some(if listening.device_muted {
                        "Zařízení"
                    } else if listening.muted {
                        "Vypnuto"
                    } else {
                        "Zapnuto"
                    }),
                    share.map(ShareAction::label),
                    Some("Zavěsit"),
                ]
                .into_iter()
                .flatten()
                .enumerate()
                {
                    let r = slot(i as f32);
                    center(
                        &p,
                        r.center_bottom() + vec2(0., if sharing { 13. } else { 9. }),
                        label,
                        if r.width() < 50. || sharing && i == 2 { 10. } else { 11. },
                        match i {
                            0 if self.device_mic_muted() => AMBER,
                            1 if listening.device_muted => AMBER,
                            0 if !mic_on => c.danger,
                            1 if listening.muted => c.danger,
                            1 => c.accent,
                            2 if sharing => c.danger,
                            _ => c.sub,
                        },
                    );
                }
            }
            sound = listening_button(&controls, slot(1.), listening, can_act);
            screen = share.filter(|action| action.clicked(&controls, slot(2.), can_act));
            hang = voice_control(
                &controls,
                slot(count - 1.),
                None,
                "Ukončit hovor",
                false,
                can_act,
            );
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
            let left = if share.is_some() {
                buttons.with_max_x(buttons.right() - 48.)
            } else {
                buttons
            };
            if !compact && let Some(action) = share {
                center(
                    &p,
                    pos2(buttons.right() - 20., buttons.bottom() + if sharing { 13. } else { 9. }),
                    action.label(),
                    if sharing { 10. } else { 11. },
                    if sharing { c.danger } else { c.sub },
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
            screen = share.filter(|action| {
                action.clicked(&controls, buttons.with_min_x(left.right() + 8.), can_act)
            });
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
        } else if matches!(screen, Some(ShareAction::Stop | ShareAction::Cancel)) {
            self.with_owner(Self::stop_share);
            self.hub.restore_audio |= remote_id.is_some();
        } else if screen == Some(ShareAction::Start) {
            self.choose_source();
        } else if open || join {
            if let Some(id) = remote_id {
                self.hub.select(id);
            } else if direct {
                self.open_direct_call();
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
    let p = ui.painter();
    if let Some(glyph) = glyph {
        let (base, border) = if matches!(glyph, Icon::Stop) {
            (c.field, c.danger)
        } else if active {
            (c.selected, c.accent)
        } else {
            (c.panel, c.border)
        };
        let (fill, edge) = if enabled {
            controls::interaction(&hit, base, border)
        } else {
            (base, border)
        };
        panel(p, r, 3, fill, edge);
        if enabled {
            controls::reveal(p, &hit, r);
        }
        if matches!(glyph, Icon::Speaker | Icon::Headphones) {
            fluent::listening_icon(p, r, glyph, !active);
        } else {
            icon(
                p,
                r.center(),
                glyph,
                if !enabled {
                    c.sub
                } else if matches!(glyph, Icon::Mute | Icon::Stop) {
                    c.danger
                } else if active {
                    c.accent
                } else {
                    c.text
                },
            );
        }
    } else {
        let (fill, edge) = if enabled {
            controls::interaction_tinted(
                &hit,
                Color32::from_rgb(210, 59, 61),
                Color32::TRANSPARENT,
                c.danger,
            )
        } else {
            (c.action, Color32::TRANSPARENT)
        };
        p.rect(r, 3, fill, Stroke::new(1_f32, edge), StrokeKind::Inside);
        if enabled {
            controls::reveal(p, &hit, r);
        }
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
    fn audio_link_battery_fits_the_narrow_heading() {
        let ctx = Context::default();
        let heading = rect(0., 0., 156., 32.);
        for level in [0, 51, 100, 255] {
            let frame = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    voice_heading(ui, heading, "Hlasový chat", None, 0., false, voice::Link::radio(level));
                });
            });
            let mut count = 0;
            for entry in &frame.shapes {
                if let Shape::Text(t) = &entry.shape && t.galley.text().ends_with('%') {
                    count += 1;
                    assert_eq!(t.galley.text(), format!("{level} %"));
                    let area = heading.with_min_x(heading.right() - 40.).expand(1.);
                    assert!(area.contains_rect(Rect::from_min_size(t.pos, t.galley.size())));
                }
            }
            assert_eq!(count, usize::from(level <= 100));
        }
    }

    #[test]
    fn share_only_starts_here_and_stop_stays_with_parked_owner() {
        use ShareAction::{Start, Stop};
        let available = ShareAction::available;
        assert_eq!(available(false, false, false, false), Some(Start));
        assert_eq!(available(false, false, false, true), None);
        assert_eq!(available(false, true, false, false), None);
        assert_eq!(available(true, false, false, false), None);
        for remote in [false, true] {
            for occupied in [false, true] {
                assert_eq!(available(false, remote, true, occupied), Some(Stop));
            }
        }
    }

    #[test]
    fn narrow_drawer_keeps_listening_available_before_joining() {
        use eframe::egui::Event as InputEvent;
        let ctx = Context::default();
        let mut app = BitWave {
            me: Some(1),
            members_drawer: true,
            ..Default::default()
        };
        app.alerts.prefs.volume = 0;
        app.room.join(1, "Eva".into()).unwrap();
        let muted = app.voice_settings.silent();
        let panel = rect(0., 0., 264., 122.);
        let pos = pos2(231., 16.);
        let mut frame = |events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(panel),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        app.fluent_voice_panel(ui, panel);
                    });
                },
            );
        };
        frame(vec![]);
        for pressed in [true, false] {
            frame(vec![
                InputEvent::PointerMoved(pos),
                InputEvent::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        assert_ne!(app.voice_settings.silent(), muted);
        assert!(app.preferences.tab.is_none() && app.call.is_none());
    }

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
                    screen_rect: Some(rect(0., 0., 440., 800.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        quality(ui, row, link, true, |ui| {
                            let stats = crate::audio::opus::Stats {
                                target_ms: 60,
                                buffered_ms: 40,
                                fec: 3,
                                plc: 2,
                                kbps: 62.,
                                ..Default::default()
                            };
                            stream_details(ui, "Klára", Some(stats), false);
                        });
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
        for expected in [
            "Soukromý hovor",
            "87 ms",
            "3.5 %",
            "Opus · 48 kHz",
            "cíl 60 ms",
            "Obnoveno (FEC)   3",
            "Nahrazeno (PLC)   2",
        ] {
            assert!(out.shapes.iter().any(|entry|
                matches!(&entry.shape, Shape::Text(t) if t.galley.text().contains(expected))),
                "{expected}");
        }
    }
}
