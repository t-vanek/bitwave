//! Shortcuts to the media owner. Never copy device or stream state into a viewport.
use super::*;

pub(super) struct ShareDialog {
    video: std::sync::Weak<screen::VideoControls>,
    action: ShareAction,
}

enum ShareAction {
    Pause,
    Recording {
        stream: u64,
        revision: u64,
        allow: bool,
    },
}

pub(super) const PAUSE_HINT: &str =
    "Vypne obraz i zvuk aplikace, dokončí nahrávání a uvolní sdílení. Mikrofon se nezmění.";

fn level(ui: &mut Ui, title: &str, value: &mut u8, status: Option<&str>) -> bool {
    let response = ui.add_enabled_ui(status.is_none(), |ui| {
        settings_ui::slider_row(ui, title, Slider::new(value, 0..=100).suffix(" %"))
    }).inner;
    if let Some(reason) = status {
        settings_ui::hint(ui, reason);
    }
    response.changed()
}

impl BitWave {
    // Return true to reveal the room controls through the normal roster path.
    pub(super) fn header_phone(&mut self, ui: &mut Ui, area: Rect, visible: bool) -> bool {
        let direct = self.dm_calling();
        let parked = self.hub.parked()
            .find(|t| t.calling || t.presenting || t.requesting).map(|t| t.id);
        let active = self.call.is_some();
        let blocked = self.media_locked() || self.alerts.private || self.endpoint.updating()
            || self.room_dialog_open() || crate::net::media_blocked();
        let (hint, enabled) = if direct {
            ("Otevřít soukromý hovor", true)
        } else if parked.is_some() {
            ("Zpět do místnosti s hovorem nebo sdílením", true)
        } else if active {
            (if visible { "Nastavení hovoru" } else { "Ovládání hovoru" }, true)
        } else if self.voice.trial.active() {
            ("Nejdřív ukonči test mikrofonu", false)
        } else if self.room.reconnecting || self.session.is_none() {
            ("Čekám na připojení k místnosti", false)
        } else {
            ("Připojit k hovoru se ztlumeným mikrofonem", true)
        };
        let c = swatch();
        let mut controls = ui.new_child(UiBuilder::new()
            .id_salt(("room-phone", self.tab_id, direct, parked, active)).max_rect(area));
        if blocked || !enabled {
            controls.disable();
        }
        let hit = button_response(&mut controls, area, "", Some(Icon::Phone),
            if active || direct || parked.is_some() { c.selected } else { Color32::TRANSPARENT },
            c.accent);
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, controls.is_enabled(), hint));
        if hit.on_hover_text(hint).on_disabled_hover_text(hint).clicked() {
            if direct {
                self.open_direct_call();
            } else if let Some(id) = parked {
                self.hub.select(id);
            } else if active && visible {
                self.open_tab(Tab::Voice);
            } else if active {
                return true;
            } else {
                self.listen_to_room(false);
                return self.call.is_some() && !visible;
            }
        }
        false
    }

    pub(super) fn request_pause(&mut self) {
        self.request_share_action(ShareAction::Pause);
    }

    fn request_share_action(&mut self, action: ShareAction) {
        self.share_dialog = self.sharing.as_ref().map(|share| ShareDialog {
            video: std::sync::Arc::downgrade(&share.video),
            action,
        });
    }

    pub(super) fn confirm_share_action(&mut self, ctx: &Context) {
        let Some(request) = self.share_dialog.take() else {
            return;
        };
        if self.media_locked()
            || self.alerts.private
            || self.alerts.hidden
            || self.endpoint.updating()
            || self.room_dialog_open()
            || crate::net::media_blocked()
        {
            return;
        }
        self.with_owner(|a| {
            let Some(share) = &a.sharing else { return };
            // A delayed click must never affect a replacement stream or another room.
            if !request.video.ptr_eq(&std::sync::Arc::downgrade(&share.video)) || a.room.sharing != a.me {
                return;
            }
            match request.action {
                ShareAction::Pause => {
                    match Self::pause_dialog(ctx, recording::active(&a.room, a.me), a.active_mic()) {
                        Some(true) => a.pause_share(),
                        Some(false) => (),
                        None => a.share_dialog = Some(request),
                    }
                }
                ShareAction::Recording { stream, revision, allow } => {
                    let info = &a.room.recording_info;
                    if info.stream != stream || info.revision != revision || info.allowed == allow
                        || !a.room.recording_pending.is_empty() || a.media_locked()
                    {
                        return;
                    }
                    let action = if allow { "Povolit nahrávání všem" } else { "Zakázat nahrávání všem" };
                    let answer = Self::dialog("recording-policy").show(ctx, |ui| {
                        Self::dialog_style(ui);
                        ui.set_width(420.);
                        ui.heading(format!("{action}?"));
                        ui.label(format!("Místnost · {}", a.find.title));
                        if allow {
                            ui.label("Kdokoli v místnosti může spustit záznam v BitWave. Nahrávat může vždy jen jeden účastník.");
                        } else {
                            ui.label("Probíhající záznam se ukončí. Přenos obrazu a zvuku aplikace počká na potvrzení zákazu.");
                            ui.colored_label(AMBER, "Pokud potvrzení nedorazí do 8 sekund, sdílení skončí. Hovor pokračuje.");
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.action_button("Zrušit").clicked() { return Some(false); }
                            ui.add(settings_ui::primary(action)).clicked().then_some(true)
                        }).inner
                    });
                    if answer.should_close() { return; }
                    match answer.inner {
                        Some(true) => if let Some(session) = &a.session {
                            session.set_recording_allowed(info, allow);
                        },
                        Some(false) => (),
                        None => a.share_dialog = Some(request),
                    }
                }
            }
        });
    }

    pub(super) fn pause_dialog(ctx: &Context, recording: bool, mic: bool) -> Option<bool> {
        let modal = Self::dialog("pause-sharing").show(ctx, |ui| {
            Self::dialog_style(ui);
            ui.set_width(420.);
            ui.heading("Pozastavit sdílení?");
            ui.label("Obraz i zvuk aplikace se zastaví. Sdílení může převzít někdo jiný.");
            if recording {
                ui.colored_label(AMBER, "Nahrávání se ukončí. Po obnovení musíš nahrávání znovu povolit. Záznam pak někdo spustí ručně.");
            }
            if mic {
                ui.colored_label(AMBER, "Mikrofon zůstane zapnutý.");
            } else {
                settings_ui::hint(ui, "Mikrofon zůstane vypnutý.");
            }
            settings_ui::hint(ui, "Před obnovením znovu zkontroluješ náhled.");
            ui.separator();
            ui.horizontal(|ui| {
                if ui.action_button("Zrušit").clicked() {
                    return Some(false);
                }
                ui.add(settings_ui::primary("Pozastavit sdílení")).clicked().then_some(true)
            }).inner
        });
        if modal.should_close() { Some(false) } else { modal.inner }
    }

    pub(super) fn pause_share(&mut self) {
        if self.me.is_none() || self.room.sharing != self.me || self.media_locked() {
            return;
        }
        let resume = (self.source.target, self.room.sound);
        // Release is understood even by older receivers. It also clears their
        // last frame, PiP and audio queue. Do not retain capture while paused.
        self.stop_share();
        self.paused_share = Some(resume);
        if !self.hub.controlling_other() {
            self.texture = None;
            self.effects.video = None;
        }
    }

    pub(super) fn pause_banner(&mut self, ui: &mut Ui, r: Rect) {
        let c = swatch();
        let p = ui.painter();
        panel(p, r, 6, c.field, c.border);
        let resume = r
            .with_min_x(r.right() - 166.)
            .with_max_x(r.right() - 42.)
            .shrink(2.);
        let mic = self.call.as_ref().is_some_and(Call::mic);
        let message = if mic {
            "Pozastaveno · mikrofon je zapnutý"
        } else {
            "Sdílení pozastaveno"
        };
        fit_text(
            p,
            r.shrink2(vec2(12., 0.)).with_max_x(resume.left() - 4.),
            message,
            14.,
            if mic { AMBER } else { c.text },
        );
        if !self.remote_media()
            && self.social.call.is_none()
            && self.role_allows_share()
            && button_response(
                ui,
                resume,
                "Obnovit…",
                Some(Icon::Display),
                c.selected,
                c.accent,
            )
            .on_hover_text("Zkontrolovat náhled před obnovením")
            .clicked()
        {
            self.choose_source();
        }
        if icon_button(
            ui,
            r.with_min_x(r.right() - 38.).shrink(2.),
            Icon::Close,
            "Zapomenout zdroj",
            c.field,
            c.sub,
        ) {
            self.paused_share = None;
        }
    }

    pub(super) fn can_float(&self) -> bool {
        self.social.audio.is_some()
            || self.call.is_some()
            || self.sharing.is_some()
            || self.remote_media()
    }

    pub(super) fn has_call_tools(&self) -> bool {
        self.can_float()
            || self.room.sharing.is_some()
            || self.playing_choice().mode == crate::net::history::ambience::Mode::Custom
    }

    pub(super) fn mixer_button(&mut self, ui: &mut Ui, area: Rect, overlay: bool) {
        let c = swatch();
        let hit = button_response(
            ui,
            area,
            "",
            Some(Icon::Wave),
            Color32::TRANSPARENT,
            if overlay { Color32::WHITE } else { c.text },
        );
        let name = "Směšovač zvuku a plovoucí lišta";
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
        let hit = hit.on_hover_text(name);
        let popup = Popup::from_toggle_button_response(&hit)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        if self.media_locked() || self.alerts.private || self.endpoint.updating() {
            return;
        }
        context_menu::surface(ui, popup, 324., |ui| {
            settings_ui::control_style(ui);
            ui.spacing_mut().item_spacing.y = 6.;
            if self.social.audio.is_some() {
                self.quick_mix(ui);
            } else {
                self.with_owner(|a| a.quick_mix(ui));
            }
            if self.can_float() {
                ui.separator();
                settings_ui::switch(ui, &mut self.hub.floating, "Plovoucí lišta")
                    .on_hover_text("Ovládání hovoru a sdílení nad ostatními okny");
            }
        });
    }

    fn quick_mix(&mut self, ui: &mut Ui) {
        let direct = self.social.audio.is_some();
        let session = if direct {
            self.social.audio_target()
        } else {
            self.session.as_ref()
        };
        let Some(session) = session else { return };
        settings_ui::heading(ui, "Můj poslech");
        let title = self
            .social
            .audio_friend()
            .map_or(self.find.title.as_str(), |(_, n)| n);
        ui.add(Label::new(RichText::new(title).color(swatch().sub)).truncate())
            .on_hover_text(title);
        let mut audible = !self.voice_settings.silent();
        let waiting = self.voice_settings.waiting_for_output();
        if settings_ui::switch(ui, &mut audible, if waiting { "Poslech po návratu zařízení" } else { "Poslech" }).changed() {
            self.voice_settings.set_silent(!audible);
        }
        ui.separator();
        let call = direct || self.call.is_some();
        let muted = if waiting {
            Some("Čeká se na zvukové zařízení")
        } else {
            (!audible).then_some("Poslech je vypnutý")
        };
        let mut voices = session.mixer.voices.percent();
        if level(ui, "Hovor", &mut voices, muted.or((!call).then_some("Mimo hovor"))) {
            session.mixer.voices.set(voices);
        }
        let incoming = !direct
            && self.room.sound
            && self.room.sharing.is_some()
            && self.me != self.room.sharing;
        if incoming {
            let mut value = session.track.volume();
            let status = muted.or(self.playback.is_none().then_some("Poslech přenosu je vypnutý"));
            if level(ui, "Přenos", &mut value, status) {
                session.track.set_volume(value);
            }
        }
        if !direct {
            let choice = self.playing_choice();
            let status = if self.ambient_blocked() {
                Some("Automaticky ztišeno")
            } else if choice.mode != crate::net::history::ambience::Mode::Custom || choice.volume == 0 {
                Some("Zvukové pozadí je vypnuté")
            } else {
                muted
            };
            let mut background = session.mixer.ambient.level.percent();
            if level(ui, "Pozadí", &mut background, status) {
                session.mixer.ambient.level.set(background);
            }
        }
        if incoming {
            let mut enabled = self.playback.is_some();
            if settings_ui::switch(ui, &mut enabled, "Poslouchat přenos").changed() {
                self.set_share_sound_muted(!enabled);
            }
        }
        settings_ui::hint(ui, "Úrovně upravují jen tvůj poslech po dobu připojení.");
        if direct {
            return;
        }
        let people: Vec<_> = self
            .room
            .members
            .values()
            .filter(|m| Some(m.id) != self.me && m.listening)
            .filter_map(|m| Some((m.id, m.profile?, m.name.clone())))
            .collect();
        if !people.is_empty() {
            ui.separator();
            settings_ui::heading(ui, "Účastníci");
            settings_ui::hint(
                ui,
                if self.find.ephemeral {
                    "Jen pro tuto návštěvu"
                } else {
                    "Ukládá se podle identity"
                },
            );
            ScrollArea::vertical()
                .max_height((ui.clip_rect().bottom() - ui.cursor().top() - 66.).clamp(52., 146.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (id, key, name) in people {
                        ui.add_enabled_ui(call && audible, |ui| {
                            ui.push_id(id, |ui| self.member_fader(ui, &key, &name));
                        });
                    }
                });
        }
    }

    pub(super) fn recording(&self) -> Option<&crate::av1::recording::Recording> {
        let owner = self.room.sharing?;
        if self.media_locked() || (Some(owner) == self.me && self.sharing.is_none()) {
            return None;
        }
        let recorder = &self.room.recording.as_ref()?.0;
        recorder.allowed().then_some(recorder)
    }

    pub(super) fn recording_row(&self, ui: &mut Ui, area: Rect) {
        let mut status = area;
        let width = if status.width() < 336. { 78. } else { 134. };
        if self.recording_button(ui, status.with_min_x(status.right() - width)) {
            status.max.x -= width + 8.;
        }
        self.recording_status(ui, status, false);
    }

    // Returns the space left for the transport summary. A writer or a
    // pending request gets its own visible status, even on the floating bar.
    pub(super) fn presenter_recording(&mut self, ui: &mut Ui, area: Rect) -> Rect {
        let c = swatch();
        let info = &self.room.recording_info;
        if !self.room.recording_pending.is_empty() {
            self.recording_status(ui, area, false);
            return Rect::NOTHING;
        }
        let allowed = info.allowed;
        let compact = area.width() < 450.;
        let label = match (allowed, compact) {
            (false, _) => "Nahrávání zakázáno",
            (true, false) => "Nahrávání povoleno všem",
            (true, true) => "Záznam povolen",
        };
        let width = if allowed && compact {
            158.
        } else if allowed {
            235.
        } else {
            201.
        };
        let policy = area.with_min_x(area.right() - width);
        let hint = if allowed {
            "Zakázat nahrávání všem"
        } else {
            "Povolit nahrávání všem"
        };
        let mut controls = ui.new_child(
            UiBuilder::new()
                .id_salt(("policy", self.tab_id, info.stream, info.revision))
                .max_rect(policy),
        );
        let hit = labeled_button_response(
            &mut controls,
            policy,
            label,
            Some(if allowed { Icon::ArrowDown } else { Icon::Lock }),
            c.field,
            if allowed { AMBER } else { c.text },
            &format!("{label} · {hint}"),
        );
        let mut status = area.with_max_x(policy.left() - 8.);
        let change = hit.on_hover_text(hint).clicked();
        if allowed {
            let width = if compact { 78. } else { 135. };
            if self.recording_button(ui, status.with_min_x(status.right() - width)) {
                status.max.x -= width + 8.;
            }
            if recording::active(&self.room, self.me)
                || self.recording().is_some_and(|rec| rec.occupied())
            {
                self.recording_status(ui, status, false);
                status = Rect::NOTHING;
            }
        }
        if change {
            self.request_share_action(ShareAction::Recording {
                stream: info.stream,
                revision: info.revision,
                allow: !allowed,
            });
        }
        status
    }

    pub(super) fn recording_button(&self, ui: &mut Ui, area: Rect) -> bool {
        self.recording().is_some_and(|rec| self.recording_action(ui, area, rec, &self.find.title))
    }

    // Only reserve space on the bar if we actually drew a control.
    pub(super) fn recording_action(&self, ui: &mut Ui, area: Rect, rec: &crate::av1::recording::Recording, title: &str) -> bool {
        let active = rec.active();
        let requesting = rec.requesting();
        if !active && !requesting && rec.occupied() {
            return false;
        }
        let c = swatch();
        let (pending, status) = rec.status();
        let compact = area.width() < 130.;
        let (label, hint) = if requesting {
            (if compact { "Zrušit" } else { "Zrušit žádost" }, "Zrušit žádost o nahrávání")
        } else if active {
            (if compact { "Stop" } else { "Zastavit záznam" }, "Zastavit nahrávání")
        } else if pending {
            ("Ukládám…", "Dokončuji soubor…")
        } else {
            (if compact { "REC" } else { "Nahrávat" }, "Spustit nahrávání do MKV · Videa/BitWave")
        };
        let hit = button_response(
            ui, area, label, None, if active { c.danger } else { c.field },
            if active { c.ink } else { c.text },
        );
        if !active && !pending && !requesting {
            ui.painter().circle_filled(area.left_center() + vec2(12., 0.), 4., c.danger);
        }
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled() && !pending, hint));
        let detail = if status.is_empty() { hint.to_owned() } else { format!("{hint}\n{status}") };
        if hit.on_hover_text(detail).clicked() && !pending {
            if active || requesting {
                rec.stop();
            } else {
                self.start_recording(rec, false, title);
            }
        }
        true
    }

    pub(super) fn show_call_bar(&mut self, ctx: &Context) {
        if !self.hub.floating {
            return;
        }
        if !self.can_float()
            || self.media_locked()
            || self.alerts.hidden
            || self.alerts.private
            || self.endpoint.updating()
        {
            self.hub.floating = false;
            return;
        }
        if self.view.fullscreen || self.room_dialog_open() || crate::net::media_blocked() {
            return;
        }
        let mut close = false;
        let mut back = false;
        let parked = self.remote_media();
        let mut height = 56.;
        self.with_owner(|a| {
            if a.sharing.is_some() || a.recording().is_some() {
                height += 42.;
            }
        });
        ctx.show_viewport_immediate(
            ViewportId::from_hash_of("bitwave-call-controls"),
            ViewportBuilder::default()
                .with_title("BitWave · Ovládání")
                .with_always_on_top()
                .with_active(false)
                .with_decorations(false)
                .with_resizable(false)
                .with_taskbar(false)
                .with_inner_size([398., height]),
            |child, _| {
                close =
                    child.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape));
                CentralPanel::default()
                    .frame(Frame::NONE.fill(swatch().panel))
                    .show(child, |ui| {
                        self.with_owner(|a| {
                            back = a.call_bar(ui, parked, &mut close);
                        });
                    });
            },
        );
        if close {
            self.hub.floating = false;
        }
        if back {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    fn call_bar(&mut self, ui: &mut Ui, parked: bool, close: &mut bool) -> bool {
        // The second row is scoped to the same room as the floating controls.
        let c = swatch();
        let area = ui.max_rect();
        let origin = area.left_top() + vec2(0., 28.);
        let slot = |x: f32, w: f32| rect(origin.x + x, origin.y - 19., w, 38.);
        let drag = ui
            .interact(slot(0., 34.), ui.id().with("drag"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Grab)
            .on_hover_text("Přesunout lištu");
        icon(ui.painter(), origin + vec2(17., 0.), Icon::Wave, c.accent);
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let direct = self.social.audio.is_some();
        let calling = direct || self.call.is_some();
        let mic = self.active_mic();
        let ptt = self.use_ptt();
        let blocked = ptt && self.unavailable() && !mic;
        let glyph = if mic {
            Icon::Mic
        } else if ptt && !self.keys.blocked {
            Icon::Push
        } else {
            Icon::Mute
        };
        if self.microphone_button(
            ui,
            slot(36., 40.),
            glyph,
            &self.mic_hint(),
            calling && !blocked,
        ) {
            self.toggle_mic();
        }
        if panels::listening_button(
            ui,
            slot(82., 40.),
            self.listening(),
            ui.is_enabled(),
        ) {
            self.toggle_sound();
        }
        let mut back = false;
        if self.sharing.is_some() {
            if labeled_button_response(
                ui,
                slot(128., 98.),
                "Pozastavit…",
                None,
                c.selected,
                c.accent,
                "Pozastavit sdílení",
            )
            .on_hover_text(PAUSE_HINT)
            .clicked()
            {
                self.request_pause();
                back = true;
            }
            if icon_button(
                ui,
                slot(232., 38.),
                Icon::Stop,
                "Ukončit sdílení",
                c.field,
                c.danger,
            ) {
                self.stop_share();
            }
        } else if !direct
            && !self.requesting
            && self.room.sharing.is_none()
            && self.role_allows_share()
        {
            if button(
                ui,
                slot(128., 142.),
                if self.paused_share.is_some() {
                    "Obnovit…"
                } else {
                    "Sdílet…"
                },
                Some(Icon::Display),
                c.field,
                c.text,
            ) {
                back = true;
                if parked {
                    self.hub.pick_source(self.tab_id);
                    return true;
                } else {
                    self.choose_source();
                }
            }
        } else {
            center(
                ui.painter(),
                slot(128., 142.).center(),
                if direct {
                    "Soukromý hovor"
                } else if self.requesting {
                    "Žádám o sdílení"
                } else {
                    "Hovor"
                },
                14.,
                c.sub,
            );
        }
        if area.height() >= 96. && (self.sharing.is_some() || self.recording().is_some()) {
            let row = rect(area.left() + 10., area.top() + 56., area.width() - 20., 34.);
            if self.sharing.is_some() {
                let left = self.presenter_recording(ui, row);
                if left.is_positive() {
                    fit_text(ui.painter(), left, "Sdílíš obrazovku", 13., AMBER);
                }
                back |= self.share_dialog.is_some();
            } else {
                self.recording_row(ui, row);
            }
        }
        if panels::voice_control(ui, slot(276., 40.), None, "Ukončit hovor", false, calling) {
            if direct {
                self.finish_direct(true);
            } else {
                self.end_call();
                if parked {
                    self.playback = None;
                }
            }
        }
        back |= icon_button(
            ui,
            slot(322., 34.),
            Icon::Back,
            "Zpět do BitWave",
            c.field,
            c.text,
        );
        *close |= icon_button(
            ui,
            slot(360., 32.),
            Icon::Close,
            "Zavřít lištu",
            c.panel,
            c.sub,
        );
        if back && parked {
            self.hub.select(self.tab_id);
        }
        back
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floating_controls_mute_locally_close_and_leave_microphone_off() {
        let ctx = Context::default();
        let mut a = BitWave::default();
        let mut close = false;
        let mut click = |x: f32, a: &mut BitWave| {
            let pos = pos2(x, 28.);
            for pressed in [None, Some(true), Some(false)] {
                let mut events = vec![eframe::egui::Event::PointerMoved(pos)];
                if let Some(pressed) = pressed {
                    events.push(eframe::egui::Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    });
                }
                let output = ctx.run(
                    RawInput {
                        screen_rect: Some(rect(0., 0., 398., 56.)),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            a.call_bar(ui, false, &mut close);
                            assert!(ui.min_rect().right() <= 398.);
                        });
                    },
                );
                if pressed.is_none() {
                    let color = if a.voice_settings.silent() {
                        swatch().danger
                    } else {
                        swatch().accent
                    };
                    assert!(output.shapes.iter().any(|entry| matches!(&entry.shape,
                        Shape::Rect(bar) if bar.fill == color && bar.rect.contains(pos2(102., 43.))
                            && bar.rect.height() <= 4.
                    )));
                    assert!(!a.active_mic());
                }
            }
        };
        click(102., &mut a);
        assert!(a.voice_settings.silent());
        click(102., &mut a);
        assert!(!a.voice_settings.silent());
        click(376., &mut a);
        assert!(close && !a.active_mic());
    }

    #[test]
    fn live_profile_menu_validates_before_applying_and_restores_auto() {
        let mut a = BitWave::default();
        let ctx = Context::default();
        let draw = |a: &mut BitWave, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 860., 626.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        a.live_profiles(ui, rect(520., 60., 130., 36.));
                    });
                },
            )
        };
        let choose = |a: &mut BitWave, label: &str| {
            let click = |a: &mut BitWave, pos| {
                draw(a, vec![eframe::egui::Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    draw(
                        a,
                        vec![eframe::egui::Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        }],
                    );
                }
            };
            click(a, pos2(580., 78.));
            draw(a, vec![]);
            let out = draw(a, vec![]);
            let pos = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .expect("visible profile");
            click(a, pos);
        };
        let old = a.quality;
        a.preferences.detector.fixed = Some(display_survey::Profile::default());
        choose(&mut a, "Práce");
        assert_eq!(a.quality, old);
        assert!(a.error.contains("Profil nelze"));
        a.preferences.detector.fixed =
            Some(display_survey::Profile::basic(Some((1920, 1080)), false));
        choose(&mut a, "Práce");
        assert_eq!(a.quality.fps, 30);
        choose(&mut a, "Auto");
        assert_eq!(a.quality, old);
    }
}
