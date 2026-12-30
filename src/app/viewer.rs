//! In-room receiver view. Only the viewport changes, never the decoder or session.
use super::*;

const GRIP: f32 = 8.;
const IDLE: Duration = Duration::from_secs(3);
const DARK: Color32 = Color32::from_rgb(25, 30, 39);

#[derive(Default)]
pub(super) struct Viewer {
    pub(super) regular: bool,
    pub(super) members: bool,
    last_input: Option<Instant>,
    drag: Option<f32>,
    zoom: f32,
    pan: Vec2,
}

struct Split {
    video: Rect,
    side: Option<(Rect, Rect)>,
}

fn panel_width(width: f32, requested: Option<f32>) -> f32 {
    let max = (width * 0.39)
        .floor()
        .clamp(296., 560.)
        .min((width - GRIP).max(0.));
    requested
        .unwrap_or_else(|| (width * 0.24).round().min(440.))
        .clamp(296_f32.min(max), max)
}

fn split(r: Rect, requested: Option<f32>, hidden: bool) -> Split {
    if hidden {
        return Split {
            video: r,
            side: None,
        };
    }
    let x = r.right() - panel_width(r.width(), requested);
    let border = (x - GRIP).max(r.left());
    Split {
        video: r.with_max_x(border),
        side: Some((r.with_min_x(border).with_max_x(x), r.with_min_x(x))),
    }
}

impl Viewer {
    pub(super) fn reveal_controls(&mut self) {
        self.last_input = Some(Instant::now());
    }

    fn opacity(&mut self, now: Instant, active: bool, motion: bool) -> f32 {
        if active {
            self.last_input = Some(now);
        }
        let elapsed = now.saturating_duration_since(*self.last_input.get_or_insert(now));
        if elapsed < IDLE {
            1.
        } else if motion {
            (1. - (elapsed - IDLE).as_secs_f32() / 0.18).max(0.)
        } else {
            0.
        }
    }

    fn image(&mut self, video: Rect, size: Vec2, scroll: f32, cursor: Pos2, drag: Vec2) -> Rect {
        let fit = size * (video.width() / size.x).min(video.height() / size.y);
        let old = self.zoom.max(1.);
        self.zoom = (old * (scroll * 0.004).exp()).clamp(1., 4.);
        let offset = cursor - video.center();
        self.pan = offset + (self.pan - offset) * (self.zoom / old) + drag;
        let bounds = ((fit * self.zoom - video.size()) * 0.5).max(Vec2::ZERO);
        self.pan = self.pan.clamp(-bounds, bounds);
        Rect::from_center_size(video.center() + self.pan, video.size() * self.zoom)
    }
}

impl BitWave {
    pub(super) fn watching(&self) -> bool {
        self.room.sharing.is_some()
            && self.room.sharing != self.me
            && self.texture.is_some()
            && !self.view.viewer.regular
    }

    fn viewer_width(&mut self, width: Option<u16>) {
        if self.local.viewer_width == width {
            return;
        }
        self.local.viewer_width = width;
        if let Some(key) = self.effects.room_key {
            let store = &mut self.find.saved().ambiences;
            let mut prefs = store.personal(key);
            prefs.viewer_width = width;
            let choice = store.get(key).unwrap_or_default();
            if let Err(e) = store.save_personal(key, prefs, choice, None) {
                self.error = format!("Šířku panelu se nepodařilo uložit. {e}");
            }
        }
    }

    fn resize_chat(&mut self, ui: &mut Ui, r: Rect, grip: Rect) {
        let response = ui
            .interact(grip, ui.id().with("viewer-resize"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::ResizeHorizontal)
            .on_hover_text("Tažením změň šířku chatu · dvojklik obnoví výchozí šířku");
        let hot = response.hovered() || response.dragged();
        ui.painter().rect_filled(grip, 0, swatch().panel);
        ui.painter().rect_filled(
            Rect::from_center_size(grip.center(), vec2(3., if hot { 66. } else { 40. })),
            2,
            if hot {
                swatch().accent
            } else {
                swatch().border
            },
        );
        if response.double_clicked() {
            self.view.viewer.drag = None;
            self.viewer_width(None);
        } else if response.dragged() || response.drag_stopped() {
            if let Some(at) = response.interact_pointer_pos() {
                let width = panel_width(r.width(), Some(r.right() - at.x - GRIP / 2.));
                self.view.viewer.drag = Some(width.round());
            }
            if response.drag_stopped()
                && let Some(width) = self.view.viewer.drag.take()
            {
                self.viewer_width(Some(width as u16));
            }
        } else {
            return;
        }
        ui.ctx().request_repaint();
    }

    fn open_viewer_chat(&mut self) {
        self.expanded = false;
        self.view.viewer.members = false;
        if self.alerts.unread > 0 {
            self.alerts.jump = true;
        }
    }

    fn viewer_panel(&mut self, ui: &mut Ui, side: Rect, me: Peer) {
        let c = swatch();
        let clip = ui.clip_rect();
        ui.set_clip_rect(clip.intersect(side));
        let p = ui.painter().clone();
        p.rect_filled(side, 0, c.bg);
        let y = side.top() + 6.;
        let x = side.left() + 6.;
        let members = self.view.viewer.members;
        let unread = self.alerts.unread;
        let chat = if members && unread > 0 {
            format!("Chat · {}", rooms::unread_label(unread))
        } else {
            "Chat".to_owned()
        };
        let tab = |ui: &mut Ui, area: Rect, title: &str, active: bool| {
            let hit = button(
                ui,
                area,
                title,
                None,
                c.bg,
                if active { c.accent } else { c.sub },
            );
            if active {
                p.rect_filled(
                    rect(area.left() + 8., area.bottom() + 2., area.width() - 16., 3.),
                    1,
                    c.accent,
                );
            }
            hit
        };
        let wide = side.width() >= 366.;
        let chat_w = if members || wide { 84. } else { 62. };
        if tab(ui, rect(x, y, chat_w, 36.), &chat, !members) {
            self.open_viewer_chat();
        }
        if tab(ui, rect(x + chat_w, y, 80., 36.), "Členové", members) {
            self.view.viewer.members = true;
        }
        let right = side.right() - 40.;
        if icon_button(
            ui,
            rect(right, y, 34., 36.),
            Icon::Close,
            "Skrýt panel · dvojklik na obraz",
            c.bg,
            c.sub,
        ) {
            self.expanded = true;
        }
        if !self.view.viewer.members {
            if icon_button(
                ui,
                rect(right - 35., y, 34., 36.),
                Icon::Search,
                "Hledat ve zprávách · Ctrl + F",
                c.bg,
                c.sub,
            ) {
                self.media.search.begin(false);
            }
            if icon_button(
                ui,
                rect(right - 70., y, 34., 36.),
                Icon::Folder,
                "Sdílené soubory",
                c.bg,
                c.sub,
            ) {
                self.media.files.begin();
            }
            if icon_button(
                ui,
                rect(right - 105., y, 34., 36.),
                Icon::Pin,
                "Připnuté zprávy",
                c.bg,
                c.sub,
            ) {
                self.media.search.begin(true);
            }
        }
        p.hline(side.x_range(), y + 41., Stroke::new(1_f32, c.border));
        let body = side.with_min_y(y + 48.);
        ui.set_clip_rect(body.intersect(clip));
        if self.view.viewer.members {
            let mut list = ui.new_child(UiBuilder::new().id_salt("viewer-members").max_rect(body));
            self.members_panel(&mut list, body, me);
        } else {
            // Use the room's existing composer ID for focus, paste and mentions.
            self.conversation(ui, body);
        }
        ui.set_clip_rect(clip);
    }
}

impl BitWave {
    pub(super) fn watch_room(&mut self, ui: &mut Ui, r: Rect, me: Peer) {
        self.members_drawer = false;
        self.hub.sidebar.drawer = false;
        self.hub.sidebar.sections_expanded = false;
        let keys = ui.is_enabled() && self.room_shortcuts_enabled(ui.ctx());
        if keys {
            if ui.input(|i| i.key_pressed(Key::F11)) {
                self.view.fullscreen = !self.view.fullscreen;
            }
            if ui.input(|i| i.modifiers.ctrl && i.key_pressed(Key::F)) {
                self.media.search.begin(false);
                self.open_viewer_chat();
            }
            if !self.view.fullscreen
                && (self.expanded || self.view.viewer.members)
                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            {
                self.open_viewer_chat();
            }
        }
        if self.alerts.jump
            || (self.media.seek.is_some() && !self.chat.is_empty())
            || self.media.focus
        {
            self.expanded = false;
            self.view.viewer.members = false;
        }
        if self.chat.is_empty() {
            self.alerts.jump = false;
        }
        let preferred = self
            .view
            .viewer
            .drag
            .or(self.local.viewer_width.map(f32::from));
        let layout = split(r, preferred, self.expanded);
        let video = layout.video;
        let mut stage = ui.new_child(UiBuilder::new().id_salt("receiver").max_rect(video));
        stage.set_clip_rect(video.intersect(ui.clip_rect()));
        let p = stage.painter().clone();
        p.rect_filled(video, 0, Color32::BLACK);
        let hit = stage.interact(video, stage.id().with("frame"), Sense::click_and_drag());
        let cursor = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| video.contains(*p));
        let on_bar =
            cursor.is_some_and(|at| at.y < video.top() + 58. || at.y > video.bottom() - 68.);
        let moved = cursor.is_some()
            && ui.input(|i| {
                i.pointer.delta() != Vec2::ZERO
                    || i.pointer.any_down()
                    || i.raw_scroll_delta != Vec2::ZERO
            });
        let keyboard = !ui.ctx().wants_keyboard_input()
            && ui.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, eframe::egui::Event::Key { pressed: true, .. }))
            });
        let v = &mut self.view.viewer;
        let now = Instant::now();
        let zoom_control = v.zoom > 1.
            && cursor.is_some_and(|at| at.y > video.bottom() - 105. && at.x > video.right() - 103.);
        let held = on_bar || zoom_control || v.drag.is_some() || hit.dragged() || keyboard || moved
            || Popup::is_any_open(ui.ctx());
        let alpha = v.opacity(now, held, self.effects.moving);
        if alpha > 0. {
            let wait = IDLE.saturating_sub(now - v.last_input.unwrap_or(now));
            ui.ctx()
                .request_repaint_after(wait.max(Duration::from_millis(16)));
        }
        if let Some(t) = &self.texture {
            let scroll = if keys && hit.hovered() && !on_bar && !zoom_control {
                ui.input(|i| i.smooth_scroll_delta.y)
            } else {
                0.
            };
            let drag = if keys && hit.dragged() {
                hit.drag_delta()
            } else {
                Vec2::ZERO
            };
            let area = v.image(
                video,
                t.size_vec2(),
                scroll,
                cursor.unwrap_or(video.center()),
                drag,
            );
            monitor::draw_frame(&p, area, t);
            if v.zoom > 1. && hit.hovered() {
                ui.ctx().set_cursor_icon(if hit.dragged() {
                    CursorIcon::Grabbing
                } else {
                    CursorIcon::Grab
                });
            }
        }
        if keys && hit.double_clicked() {
            if self.expanded {
                self.open_viewer_chat();
            } else {
                self.expanded = true;
            }
        }
        if alpha > 0. {
            let mut overlay = stage.new_child(
                UiBuilder::new()
                    .id_salt((
                        "overlay",
                        self.room.sharing,
                        self.expanded,
                        self.call.is_some(),
                        self.room.sound,
                    ))
                    .max_rect(video),
            );
            overlay.multiply_opacity(alpha);
            if !ui.is_enabled() || self.room_dialog_open() {
                overlay.disable();
            }
            self.viewer_controls(&mut overlay, video);
        } else {
            self.recording_badge(&mut stage, video);
        }
        if self.expanded && self.alerts.unread > 0 {
            let count = rooms::unread_label(self.alerts.unread);
            if button(
                &mut stage,
                rect(video.right() - 121., video.top() + 12., 109., 36.),
                &format!("Chat · {count}"),
                Some(Icon::Chat),
                swatch().accent,
                swatch().ink,
            ) {
                self.open_viewer_chat();
            }
        }
        self.room_warnings(
            &mut stage,
            video.left() + 14.,
            video.top() + 64.,
            video.width() - 28.,
        );
        if let Some((grip, panel)) = layout.side {
            self.resize_chat(ui, r, grip);
            self.viewer_panel(ui, panel, me);
        } else {
            self.view.viewer.drag = None;
        }
    }

    fn viewer_controls(&mut self, ui: &mut Ui, r: Rect) {
        let c = swatch();
        let white = Color32::WHITE;
        let p = ui.painter().clone();
        let id = self.room.sharing.unwrap();
        let left = r.left() + 12.;
        let right = r.right() - 12.;
        let y = r.top() + 12.;
        let recording = self.recording().is_some() || self.room.recording_info.revision != 0;
        let compact = r.width() < if recording { 840. } else { 660. };
        let top = rect(left - 4., y - 4., r.width() - 16., 44.);
        p.rect_filled(top, 9, Color32::from_black_alpha(192));
        let back = rect(left, y, if compact { 38. } else { 115. }, 36.);
        if labeled_button_response(
            ui,
            back,
            if compact { "" } else { "Místnost" },
            Some(Icon::Sidebar),
            DARK,
            white,
            "Zobrazit místnost a navigaci",
        )
        .on_hover_text("Zobrazit místnost a navigaci")
        .clicked()
        {
            self.expanded = false;
            self.view.viewer.regular = true;
            return;
        }
        let end = if self.expanded { right - 118. } else { right };
        if self.expanded
            && self.alerts.unread == 0
            && labeled_button_response(
                ui,
                rect(right - 109., y, 109., 36.),
                "Chat",
                Some(Icon::Chat),
                DARK,
                white,
                "Zobrazit chat",
            )
            .on_hover_text("Zobrazit chat · Esc")
            .clicked()
        {
            self.open_viewer_chat();
        }
        let mut start = back.right() + 16.;
        p.circle_filled(
            pos2(start, y + 18.),
            4.,
            if self.room.reconnecting {
                AMBER
            } else {
                c.accent
            },
        );
        if !compact && !self.room.reconnecting {
            text(&p, start + 11., y + 18., "ŽIVĚ", 12., c.accent);
            start += 43.;
        }
        let end = if self.session.is_some() {
            self.mixer_button(ui, rect(end - 36., y, 36., 36.), true);
            end - 42.
        } else {
            end
        };
        let width = if end - start < 420. { 78. } else { 134. };
        let end = if self.recording_button(ui, rect(end - width, y, width, 36.)) {
            end - width - 8.
        } else {
            end
        };
        let metric = if self.session.is_some() {
            if compact { 130. } else { 196. }
        } else {
            0.
        };
        let reserve = if recording { 218. } else { 34. };
        let metric = f32::min(metric, (end - start - reserve).max(0.));
        let name = self.room.members.get(&id).map_or("Host", |m| m.name.as_str());
        let title = if self.room.reconnecting {
            "Obnovuji spojení…".to_owned()
        } else if compact {
            format!("{name} sdílí")
        } else {
            format!("{name} sdílí obrazovku")
        };
        let mut title_area = rect(start + 12., y, end - metric - start - 22., 36.);
        if self.room.recording_info.revision != 0 || self.recording().is_some() {
            self.recording_status(ui, title_area.with_min_y(y + 18.), true);
            title_area.max.y = y + 18.;
        }
        fit_text(
            &p,
            title_area,
            &title,
            15.,
            white,
        );
        if metric >= 32. {
            self.telemetry(ui, rect(end - metric, y, metric, 36.), false);
        }
        let y = r.bottom() - 52.;
        let strip = rect(left - 4., y - 5., r.width() - 16., 50.);
        p.rect_filled(strip, 10, Color32::from_black_alpha(192));
        let full = rect(
            right - if compact { 40. } else { 143. },
            y,
            if compact { 40. } else { 143. },
            40.,
        );
        if labeled_button_response(
            ui,
            full,
            if compact { "" } else { "Celá obrazovka" },
            Some(Icon::Expand),
            DARK,
            white,
            "Celá obrazovka · F11",
        )
        .on_hover_text("Celá obrazovka · F11")
        .clicked()
        {
            self.view.fullscreen = !self.view.fullscreen;
        }
        self.pip_button(ui, rect(full.left() - 48., y, 42., 40.), id);
        if self.view.viewer.zoom > 1. {
            let percent = format!("{:.0} %", self.view.viewer.zoom * 100.);
            if button_response(
                ui,
                rect(right - 83., y - 44., 83., 36.),
                &percent,
                None,
                DARK,
                white,
            )
            .on_hover_text("Přizpůsobit obraz oknu")
            .clicked()
            {
                self.view.viewer.zoom = 1.;
                self.view.viewer.pan = Vec2::ZERO;
            }
        }
        if self.remote_media()
            || self.social.call.is_some()
            || self.media_locked()
            || self.alerts.private
            || self.endpoint.updating()
            || self.room_dialog_open()
        {
            return;
        }
        if self.room.sound && self.session.is_some() && self.social.audio.is_none() {
            let playing = self.playback.is_some();
            if icon_button(
                ui,
                rect(left, y, 40., 40.),
                if playing { Icon::Speaker } else { Icon::Silent },
                if playing {
                    "Ztlumit sdílenou aplikaci"
                } else {
                    "Zapnout zvuk sdílené aplikace"
                },
                DARK,
                white,
            ) {
                self.set_share_sound_muted(playing);
            }
            if let Some(s) = &self.session {
                let mut volume = s.track.volume();
                let width = if compact { 80. } else { 118. };
                ui.spacing_mut().slider_width = width;
                if ui
                    .put(
                        rect(left + 50., y, width, 40.),
                        Slider::new(&mut volume, 0..=100).show_value(false),
                    )
                    .on_hover_text(format!("Hlasitost přenosu · {volume} %"))
                    .changed()
                {
                    s.track.set_volume(volume);
                }
            }
        }
        // A parked or private call already owns the persistent bottom controls.
        if self.remote_media() || self.dm_calling() {
            return;
        }
        let x = r.center().x - 66.;
        if self.call.is_some() {
            let (ptt, blocked) = self.owner_ptt();
            let mic = if self.active_mic() {
                Icon::Mic
            } else if ptt && !blocked {
                Icon::Push
            } else {
                Icon::Mute
            };
            if self.microphone_button(
                ui,
                rect(x, y, 40., 40.),
                mic,
                &self.mic_hint(),
                ui.is_enabled(),
            ) {
                if ptt && self.unavailable() {
                    self.open_tab(Tab::Shortcuts);
                } else {
                    self.toggle_mic();
                }
            }
            if panels::listening_button(
                ui,
                rect(x + 46., y, 40., 40.),
                self.listening(),
                ui.is_enabled(),
            ) {
                self.toggle_sound();
            }
            if panels::voice_control(
                ui,
                rect(x + 92., y, 40., 40.),
                None,
                "Opustit hovor",
                false,
                ui.is_enabled(),
            ) {
                self.end_call();
            }
        } else if self.session.is_some()
            && !self.room.reconnecting
            && !self.voice.trial.active()
            && button(
                ui,
                rect(x, y, 132., 40.),
                "Do hovoru",
                Some(Icon::Phone),
                c.accent,
                c.ink,
            )
        {
            self.listen_to_room(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn video_dominates_and_divider_always_fits() {
        for width in [860., 1040., 1280., 1920., 3840.] {
            let area = rect(12., 35., width, 640.);
            for pref in [None, Some(0.), Some(420.), Some(65535.)] {
                let view = split(area, pref, false);
                let (grip, side) = view.side.unwrap();
                assert!(view.video.width() >= area.width() * 0.59);
                assert!(side.width() >= 295.9 && side.width() <= 560.1);
                assert_eq!(view.video.right(), grip.left());
                assert_eq!(side.left(), grip.right());
                assert_eq!(side.right(), area.right());
                assert_eq!(side.height(), area.height());
                assert_eq!(split(area, pref, true).video, area);
            }
        }
        assert_eq!(panel_width(1920., Some(390.)), 390.);
    }

    #[test]
    fn idle_controls_wake_on_input_and_skip_fade_with_reduced_motion() {
        let start = Instant::now();
        let mut v = Viewer::default();
        assert_eq!(v.opacity(start, false, true), 1.);
        assert_eq!(v.opacity(start + IDLE, false, false), 0.);
        let mid = start + IDLE + Duration::from_millis(90);
        assert!((v.opacity(mid, false, true) - 0.5).abs() < 0.01);
        let end = mid + Duration::from_secs(2);
        assert_eq!(v.opacity(end, false, true), 0.);
        assert_eq!(v.opacity(end, true, false), 1.);
        assert_eq!(v.opacity(end + IDLE, true, true), 1.);
    }

    #[test]
    fn zoom_preserves_pointer_and_never_drags_video_out_of_view() {
        let r = rect(20., 40., 640., 360.);
        let size = vec2(3840., 2160.);
        let cursor = r.center() + vec2(45., -12.);
        let mut v = Viewer::default();
        let image = v.image(r, size, 200., cursor, Vec2::ZERO);
        assert!(image.contains_rect(r));
        assert!(((cursor - image.min) / v.zoom - (cursor - r.min)).length() < 0.1);
        let image = v.image(r, size, 999., cursor, vec2(9999., -9999.));
        assert_eq!(v.zoom, 4.);
        assert!(image.contains_rect(r));
        assert_eq!(v.image(r, size, -999., cursor, Vec2::ZERO), r);
    }

    #[test]
    fn sharing_owner_never_enters_receiver_layout() {
        let mut app = BitWave {
            me: Some(1),
            ..Default::default()
        };
        app.room.sharing = Some(2);
        assert!(!app.watching());
        app.texture = Some(crate::av1::Texture::stub());
        assert!(app.watching());
        app.room.sharing = Some(1);
        assert!(!app.watching());
    }

    #[test]
    fn idle_video_hides_controls_but_keeps_unread_action_and_escape_restores_chat() {
        let ctx = Context::default();
        let mut app = BitWave {
            me: Some(1),
            expanded: true,
            ..Default::default()
        };
        app.room.join(1, "Eva".into()).unwrap();
        app.room.join(2, "Jan".into()).unwrap();
        app.room.sharing = Some(2);
        app.texture = Some(crate::av1::Texture::stub());
        app.alerts.set_unread(7);
        let frame = |app: &mut BitWave, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 1040., 680.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        app.watch_room(ui, ui.max_rect(), 1);
                    });
                },
            )
        };
        let has = |out: &FullOutput, text: &str| {
            out.shapes
                .iter()
                .any(|e| matches!(&e.shape, Shape::Text(t) if t.galley.text()==text))
        };
        let at = pos2(300., 250.);
        let first = frame(&mut app, vec![eframe::egui::Event::PointerMoved(at)]);
        assert!(has(&first, "Celá obrazovka"));
        app.view.viewer.last_input = Some(Instant::now() - Duration::from_secs(5));
        let idle = frame(&mut app, vec![]);
        assert!(!has(&idle, "Celá obrazovka"));
        assert!(has(&idle, "Chat · 7"));
        app.room.recording = Some(crate::av1::recording::Grant::new(false));
        app.room.recording_info.recorder = Some(2);
        let recording = frame(&mut app, vec![]);
        assert!(has(&recording, "Nahrává Jan"));
        assert!(!has(&recording, "Celá obrazovka"));
        let awake = frame(
            &mut app,
            vec![eframe::egui::Event::PointerMoved(at + vec2(4., 0.))],
        );
        assert!(has(&awake, "Celá obrazovka"));
        let restored = frame(
            &mut app,
            vec![eframe::egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(!app.expanded && has(&restored, "Členové"));
    }

    #[test]
    fn fluent_video_and_chat_fit_even_at_minimum_size() {
        let ctx = Context::default();
        let mut app = BitWave {
            me: Some(1),
            ..Default::default()
        };
        app.room.join(1, "Eva".into()).unwrap();
        app.room.join(2, "Jan".into()).unwrap();
        app.room.sharing = Some(2);
        app.texture = Some(crate::av1::Texture::stub());
        app.add(Some((2, "Jan".into())), "Přijato".into());
        app.add(Some((1, "Eva".into())), "Odesláno".into());
        for width in [860., 1040., 1920., 3840.] {
            for preferred in [None, Some(540)] {
                app.local.viewer_width = preferred;
                let screen = rect(0., 0., width, 590.);
                let out = ctx.run(
                    RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        app.apply_appearance(ctx);
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            app.watch_room(ui, screen, 1);
                            assert!(ui.min_rect().right() <= screen.right() + 1.);
                        });
                    },
                );
                let side = split(screen, preferred.map(f32::from), false)
                    .side
                    .unwrap()
                    .1;
                let x = |label: &str| {
                    out.shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            Shape::Text(t) if t.galley.text() == label => {
                                assert!(
                                    side.contains_rect(Rect::from_min_size(t.pos, t.galley.size()))
                                );
                                Some(t.pos.x)
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("Chybí {label} při šířce {width}"))
                };
                assert!(x("Přijato") < x("Odesláno"));
                assert!(x("Chat") < x("Členové"));
            }
        }
    }

    #[test]
    fn shared_volume_is_local_and_does_not_change_other_tracks() {
        let track = crate::app_sound::Track::default();
        let playing = track.clone();
        let second = crate::app_sound::Track::default();
        track.set_volume(35);
        assert_eq!(playing.volume(), 35);
        assert_eq!(second.volume(), 100);
        track.set_volume(200);
        assert_eq!(playing.volume(), 100);
    }
}
