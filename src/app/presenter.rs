//! Local presentation only. The room owns the stream and the preview choice.
//! Never infer attention or decoding from membership or delivery statistics.
use super::*;

#[derive(Debug, PartialEq)]
enum Status {
    Starting,
    Stopping,
    WindowPaused(&'static str),
    Reconnecting,
    Alone,
    Connecting,
    Broadcasting(usize),
}

fn status(
    requesting: bool,
    running: bool,
    window: Option<&'static str>,
    reconnecting: bool,
    suspended: bool,
    others: usize,
) -> Status {
    if requesting {
        Status::Starting
    } else if !running {
        Status::Stopping
    } else if let Some(reason) = window {
        Status::WindowPaused(reason)
    } else if reconnecting {
        Status::Reconnecting
    } else if others == 0 {
        Status::Alone
    } else if suspended {
        Status::Connecting
    } else {
        Status::Broadcasting(others)
    }
}

impl Status {
    fn summary(&self) -> String {
        match self {
            Self::Starting => "Čekám na sdílení…".into(),
            Self::Stopping => "Ukončuji sdílení…".into(),
            Self::WindowPaused(reason) => (*reason).into(),
            Self::Reconnecting => "Obnovuji spojení… Snímání může pokračovat.".into(),
            Self::Alone => {
                "Jsi tu sám. Snímání běží, přenos začne po připojení dalšího účastníka.".into()
            }
            Self::Connecting => "Snímání běží. Čekám na připojení účastníků…".into(),
            Self::Broadcasting(1) => "V místnosti je další účastník.".into(),
            Self::Broadcasting(n @ 2..=4) => format!("V místnosti jsou další {n} účastníci."),
            Self::Broadcasting(n) => format!("V místnosti je dalších {n} účastníků."),
        }
    }
}

fn source_label(source: &screen::Source, sound: bool) -> String {
    let title = source
        .title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if source.target.is_window() {
        let audio = if sound {
            "se zvukem"
        } else {
            "bez zvuku aplikace"
        };
        format!("Okno · {audio} · {title}")
    } else {
        // The display title includes the native size, not the negotiated output.
        let name = title.split(" · ").next().unwrap_or_default();
        if name.is_empty() {
            "Sdílíš obrazovku".into()
        } else {
            format!("Celá obrazovka · {name}")
        }
    }
}

fn line(ui: &mut Ui, area: Rect, label: &str, color: Color32) {
    fit_text(ui.painter(), area, label, 14., color);
    let response = ui.allocate_rect(area, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, label));
    response.on_hover_text(label);
}

impl BitWave {
    fn source_detail(&self) -> String {
        let quality = self.local.quality(self.quality);
        let actual = self
            .session
            .as_ref()
            .and_then(|s| s.metrics.video.applied().flatten())
            .map_or(quality, |v| v.apply(quality));
        let backend = self.session.as_ref().map_or("Auto", |s| {
            crate::av1::backend_label(
                s.metrics
                    .encoder_backend
                    .load(std::sync::atomic::Ordering::Relaxed),
            )
        });
        format!(
            "{} · {}{}\n{} · {} · {} · {}{}",
            self.source.title,
            if self.source.target.is_window() {
                "Okno"
            } else {
                "Celá obrazovka"
            },
            if self.room.sound {
                " se zvukem aplikace"
            } else {
                ""
            },
            actual.codec.label(),
            actual.color.label(),
            backend,
            actual.label(),
            if actual != quality {
                " · přizpůsobeno místnosti"
            } else {
                ""
            }
        )
    }

    pub(super) fn presenter_panel(&mut self, parent: &mut Ui, area: Rect) -> f32 {
        let ui = &mut parent.new_child(
            UiBuilder::new()
                .id_salt(("presenter", self.tab_id, self.room.recording_info.stream))
                .max_rect(area),
        );
        let (x, w) = (area.left(), area.width());
        let mut y = area.top();
        let c = swatch();
        let p = ui.painter().clone();
        let active = self.sharing.is_some();
        let window = self
            .sharing
            .as_ref()
            .and_then(|s| s.video.window_pause(self.source.target));
        let suspended = self
            .session
            .as_ref()
            .is_some_and(|s| s.metrics.video.suspended());
        let others = self
            .room
            .members
            .keys()
            .filter(|&&id| Some(id) != self.me)
            .count();
        let state = status(
            self.requesting,
            active,
            window,
            self.room.reconnecting,
            suspended,
            others,
        );
        if matches!(state, Status::Stopping | Status::Starting) {
            line(ui, rect(x, y, w - 164., 36.), &state.summary(), AMBER);
            if self.requesting
                && button(
                    ui,
                    rect(area.right() - 154., y, 154., 36.),
                    "Zrušit žádost",
                    Some(Icon::Stop),
                    c.field,
                    c.danger,
                )
            {
                self.stop_share();
            }
            return y + 46.;
        }

        let source = source_label(&self.source, self.room.sound);
        let full = w >= 800.;
        let more = if full { 130. } else { 40. };
        let preview = if full { 142. } else { 98. };
        let actions = preview + 110. + more + 166. + 3. * 7.;
        let source_width = p
            .layout_no_wrap(source.clone(), display_font(&p, 15.), AMBER)
            .size()
            .x;
        let stacked = w < 620. || w - actions < source_width.min(290.) + 40.;
        let title = rect(
            x,
            y,
            if stacked { w } else { w - actions - 8. },
            if stacked { 26. } else { 36. },
        );
        icon(
            &p,
            title.left_center() + vec2(10., 0.),
            Icon::Display,
            AMBER,
        );
        fit_text(&p, title.with_min_x(x + 28.), &source, 15., AMBER);
        let hit = ui.allocate_rect(title, Sense::hover());
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &source));
        hit.on_hover_ui(|ui| {
            ui.label(self.source_detail());
        });
        if stacked {
            y += 31.;
        }

        let left = if stacked { x } else { area.right() - actions };
        let preview_name = if self.presenter_preview {
            "Skrýt náhled"
        } else {
            "Zobrazit náhled"
        };
        if labeled_button_response(
            ui,
            rect(left, y, preview, 36.),
            if full {
                preview_name
            } else if self.presenter_preview {
                "Skrýt"
            } else {
                "Náhled"
            },
            (!full).then_some(Icon::Image),
            if self.presenter_preview {
                c.selected
            } else {
                c.field
            },
            c.text,
            preview_name,
        )
        .on_hover_text("Pouze místní náhled. Přenos se nezmění.")
        .clicked()
        {
            self.presenter_preview = !self.presenter_preview;
            self.texture = None;
            self.effects.video = None;
        }
        let pause = left + preview + 7.;
        if labeled_button_response(
            ui,
            rect(pause, y, 110., 36.),
            "Pozastavit…",
            None,
            c.field,
            c.text,
            "Pozastavit sdílení",
        )
        .on_hover_text(call_tools::PAUSE_HINT)
        .clicked()
        {
            self.request_pause();
        }
        self.live_profiles(ui, rect(pause + 117., y, more, 36.));
        if labeled_button_response(
            ui,
            rect(area.right() - 166., y, 166., 36.),
            "Ukončit sdílení",
            Some(Icon::Stop),
            c.field,
            c.danger,
            "Ukončit sdílení",
        )
        .on_hover_text("Ukončit jen sdílení obrazovky. Hovor pokračuje.")
        .clicked()
        {
            self.stop_share();
            return y + 46.;
        }
        y += 42.;

        let pending = !self.room.recording_pending.is_empty();
        let left = self.presenter_recording(ui, rect(x, y, w, 32.));
        y += 32.;
        let summary = if pending {
            "Přenos čeká na potvrzení zákazu. Bez potvrzení do 8 s sdílení skončí.".into()
        } else if state == Status::Alone && left.is_positive() && left.width() < 450. {
            "Jsi tu sám · Snímání pokračuje".into()
        } else {
            state.summary()
        };
        let warning = pending || matches!(state, Status::WindowPaused(_) | Status::Reconnecting);
        let required = p
            .layout_no_wrap(summary.clone(), display_font(&p, 14.), c.sub)
            .size()
            .x;
        let space = if left.width() >= required {
            left
        } else {
            let r = rect(x, y, w, 25.);
            y += 25.;
            r
        };
        line(ui, space, &summary, if warning { AMBER } else { c.sub });
        if suspended && let Some(time) = self.sharing.as_ref().and_then(Share::absence_remaining) {
            let secs = time.as_secs() + u64::from(time.subsec_nanos() != 0);
            line(
                ui,
                rect(x, y, w, 24.),
                &format!(
                    "Automatické ukončení bez dalších účastníků za {}:{:02}",
                    secs / 60,
                    secs % 60
                ),
                AMBER,
            );
            ui.ctx().request_repaint_after(Duration::from_secs(1));
            y += 24.;
        }
        if !pending
            && matches!(state, Status::Broadcasting(_))
            && let Some(session) = &self.session
        {
            let metrics = session.metrics.snapshot();
            let (level, name, advice) = monitor::video_signal(metrics, false);
            if matches!(level, 1 | 2) {
                line(
                    ui,
                    rect(x, y, w, 24.),
                    &format!("{name} · {advice}"),
                    if level == 1 { c.danger } else { AMBER },
                );
                y += 24.;
            }
            if self.preferences.appearance.presenter_stats && metrics.size.0 > 0 {
                self.telemetry(ui, rect(x, y, w, 24.), true);
                y += 24.;
            }
        }
        y = self.local_preview(ui, area, y, window.is_none());
        p.hline(area.x_range(), y + 7., Stroke::new(1_f32, c.border));
        y + 18.
    }

    fn local_preview(&mut self, ui: &mut Ui, area: Rect, mut y: f32, available: bool) -> f32 {
        let w = area.width();
        let reserve = 206.
            + self.media.transfer_height()
            + if self.media.has_attachment() {
                attachment_tile::HEIGHT + 8.
            } else {
                0.
            }
            + if self.media.reply.is_some() { 36. } else { 0. };
        let height = (area.bottom() - y - reserve).min(180.).min(w * 0.5625);
        self.view.preview_fits = height >= 88. && available;
        if self.presenter_preview && self.view.preview_fits {
            let size = self.texture.as_ref().map_or(16. / 9., |t| {
                let s = t.size_vec2();
                s.x / s.y
            });
            let video = Rect::from_center_size(
                pos2(area.center().x, y + height / 2. + 8.),
                vec2((height * size).min(w), height),
            );
            let p = ui.painter();
            p.rect_filled(video, radius(6), Color32::BLACK);
            if let Some(t) = &self.texture {
                monitor::draw_frame(p, video, t);
            } else {
                center(
                    p,
                    video.center(),
                    "Připravuji náhled…",
                    14.,
                    Color32::LIGHT_GRAY,
                );
            }
            y += height + 16.;
        } else {
            self.texture = None;
            if self.presenter_preview && available {
                line(
                    ui,
                    rect(area.left(), y, w, 22.),
                    "Náhled je sbalený. Zvětši výšku okna.",
                    swatch().sub,
                );
                y += 22.;
            }
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_take_priority_over_participant_count() {
        assert_eq!(status(true, false, None, false, false, 0), Status::Starting);
        assert_eq!(status(false, false, None, false, true, 0), Status::Stopping);
        assert_eq!(
            status(false, true, Some("okno"), false, true, 0),
            Status::WindowPaused("okno")
        );
        assert_eq!(
            status(false, true, None, true, true, 0),
            Status::Reconnecting
        );
        assert_eq!(status(false, true, None, false, true, 0), Status::Alone);
        assert_eq!(
            status(false, true, None, false, true, 1),
            Status::Connecting
        );
        for n in 1..10 {
            let state = status(false, true, None, false, false, n);
            assert_eq!(state, Status::Broadcasting(n));
            assert!(!state.summary().contains("divák"));
        }
    }
}
