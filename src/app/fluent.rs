//! The navigation panel and caption share one sheet of in-app Acrylic.
use super::*;

#[path = "../aurora.rs"]
mod aurora;
use aurora::{Waveform, smooth};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Strip {
    Caption,
    List,
    Drawer,
}

#[derive(Clone, Copy, PartialEq)]
enum Heading {
    Room,
    Home { wide_button: bool },
    People,
}

impl Heading {
    fn height(self) -> f32 {
        match self {
            Self::Room => 54.,
            Self::Home { .. } => 62.,
            Self::People => social::PEOPLE_HEADER_HEIGHT,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Header {
    bounds: Rect,
    caption: f32,
    heading: Heading,
    wave: Waveform,
}

impl Header {
    // Smooth, local dimming keeps the moving rim from cutting through glyphs.
    fn mask(&self, x: f32, y: f32) -> f32 {
        let w = self.bounds.width();
        let x = x * w;
        let y = y * self.bounds.height();
        let shade = |cx: f32, cy: f32, rx: f32, ry: f32| {
            let d2 = ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2);
            0.16 + 0.84 * smooth((d2 - 0.4) / 0.6)
        };
        let brand = if self.caption > 0. {
            shade(44., 22., 68., 28.)
        } else {
            1.
        };
        let title_y = self.caption + self.heading.height() * 0.5;
        let button = match self.heading {
            Heading::People => return brand * shade(105., title_y, 142., 36.),
            Heading::Home { wide_button: true } => shade(w - 72., title_y, 100., 38.),
            Heading::Home { wide_button: false } => shade(w - 33., title_y, 32., 30.),
            Heading::Room => shade(w - 29., title_y, 28., 28.),
        };
        brand * button * shade(60., title_y, 94., 33.)
    }

    fn mesh(self) -> Mesh {
        // Preserve the fine rays on compact 204 pt sheets without scaling
        // geometry with the desktop resolution.
        let cols = (self.bounds.width() * 1.1).clamp(280., 384.) as u32;
        self.wave.mesh(self.bounds, cols, |x, y| self.mask(x, y))
    }
}

pub(super) const WAVE_STEP: f64 = 0.1;
#[derive(Default)]
pub(super) struct AuroraWave {
    next_tick: Option<f64>,
    last_visible: Option<u64>,
    phase: f32,
    voice: f32,
    pulse: f32,
    cached: Option<(Header, Arc<Mesh>)>,
}

impl AuroraWave {
    pub fn advance(&mut self, seconds: f32, voice: f32, pulse: f32) {
        self.phase = (self.phase + seconds * std::f32::consts::TAU / 12.) % std::f32::consts::TAU;
        self.voice += (voice.clamp(0., 1.) - self.voice) * (1. - (-seconds * 9.).exp());
        if self.voice < 0.001 {
            self.voice = 0.;
        }
        self.pulse = pulse.clamp(0., 1.);
    }

    fn pause(&mut self, enabled: bool, visible: bool) {
        self.next_tick = None;
        self.last_visible = None;
        if !enabled {
            self.phase = 0.;
        }
        self.voice = 0.;
        self.pulse = 0.;
        if !visible {
            self.cached = None;
        }
    }

    fn paint(&mut self, ui: &Ui, clip: Rect, mut header: Header) {
        let clip = clip.intersect(header.bounds).intersect(ui.clip_rect());
        if !clip.is_positive() || !ui.is_rect_visible(clip) {
            return;
        }
        if let Some(next) = self.next_tick
            && motion::visible(ui, clip)
        {
            self.last_visible = Some(ui.ctx().cumulative_frame_nr());
            let delay = (next - ui.input(|i| i.time)).clamp(0.001, WAVE_STEP);
            motion::schedule(ui, Duration::from_secs_f64(delay));
        }
        header.wave.phase = self.phase;
        header.wave.amplitude += 0.16 * self.voice;
        header.wave.gain *= 1. + 0.24 * self.pulse;
        // The caption and room list paint separately. Reuse identical geometry
        // for their adjoining clips and across repaints of a paused header.
        let mesh = match &self.cached {
            Some((key, mesh)) if *key == header => Arc::clone(mesh),
            _ => {
                let mesh = Arc::new(header.mesh());
                self.cached = Some((header, Arc::clone(&mesh)));
                mesh
            }
        };
        ui.painter().with_clip_rect(clip).add(Shape::Mesh(mesh));
    }
}

fn surface(ui: &Ui, r: Rect, phase: Option<f32>) {
    let edge = r.left() + 60.;
    ui.painter()
        .rect_filled(r.with_max_x(edge), 0, swatch().rail_bg);
    if r.right() > edge {
        acrylic(ui, r.with_min_x(edge), phase);
    }
}

impl BitWave {
    pub(super) fn update_aurora(&mut self, ctx: &Context, appearance: Appearance, paused: bool) {
        let enabled = appearance.acrylic > 0 && appearance.animate_aurora;
        let speed = f32::from(self.shared_style().and_then(|s| s.speed).unwrap_or(100)) / 100.;
        let room = self
            .me
            .is_some_and(|id| self.room.members.contains_key(&id));
        let hidden = room
            && !self.social.open
            && (self.focused_video()
                || self.hub.sidebar.sections_expanded
                || (!self.hub.sidebar.drawer
                    && self.room_layout(ctx.content_rect()).rail.width() <= 60.));
        let frame = ctx.cumulative_frame_nr();
        let now = ctx.input(|i| i.time);
        let visible = self
            .effects
            .wave
            .last_visible
            .is_some_and(|last| frame <= last.saturating_add(1));
        let paused = paused || self.room_dialog_open();
        let seconds =
            self.effects
                .advance_aurora(now, enabled, paused || hidden || !visible, speed * 0.78);
        if !enabled || hidden || paused || !self.effects.moving {
            self.effects
                .wave
                .pause(enabled, !hidden && appearance.acrylic > 0);
            return;
        }
        let wave = &mut self.effects.wave;
        if !visible {
            wave.next_tick = Some(now + WAVE_STEP);
            return;
        }
        if seconds <= 0. {
            if wave.next_tick.is_none_or(|t| now >= t) {
                wave.next_tick = Some(now + WAVE_STEP);
            }
            return;
        }
        wave.next_tick = Some(now + WAVE_STEP);
        chat_render::aurora(ctx);
        let voice = if appearance.voice_wave && self.call.is_some() && room {
            self.session.as_ref().map_or(0., |s| {
                self.room
                    .members
                    .values()
                    .filter(|m| m.listening && m.mic)
                    .map(|m| s.mixer.activity(m.id))
                    .fold(0., f32::max)
            })
        } else {
            0.
        };
        let pulse = if room {
            self.alerts.wave_pulse(self.tab_id)
        } else {
            0.
        };
        self.effects.wave.advance(seconds, voice, pulse);
    }

    pub(super) fn room_surface(&mut self, ui: &Ui, r: Rect, strip: Strip) {
        surface(ui, r, self.effects.aurora_phase);
        let c = swatch();
        let sheet = r.with_min_x(r.left() + 60.);
        if c.acrylic == 0 || !sheet.is_positive() || !ui.is_rect_visible(sheet) {
            return;
        }
        let heading = if strip == Strip::Drawer {
            Heading::Room
        } else if self.social.open {
            Heading::People
        } else if self
            .me
            .is_some_and(|id| self.room.members.contains_key(&id))
        {
            Heading::Room
        } else {
            Heading::Home {
                wide_button: self.dm_calling(),
            }
        };
        if heading == Heading::Room && self.hub.sidebar.sections_expanded {
            return;
        }
        if heading == Heading::People {
            ui.painter()
                .rect_filled(sheet, 0, Color32::from_black_alpha(55));
        }
        let caption = if strip == Strip::Drawer {
            0.
        } else {
            caption::reserved(ui.ctx())
        };
        let top = if strip == Strip::List {
            r.top() - caption
        } else {
            r.top()
        };
        let bounds = Rect::from_min_size(
            pos2(sheet.left(), top),
            vec2(sheet.width(), caption + heading.height()),
        );
        let style = self.room_appearance();
        let accent = (style.scheme != Scheme::Fluent || style.accent.is_some()).then_some(c.accent);
        // Only room headers dim while reading. The caption outlives the list UI,
        // so its previous dimming transition must not carry over to People.
        let calm = if heading == Heading::Room {
            let subdued =
                ui.ctx().wants_keyboard_input() || !self.media.at_end || self.media_locked();
            ui.ctx().animate_bool_with_time(
                ui.id().with("calm-glow"),
                subdued,
                ui.style().animation_time,
            )
        } else {
            0.
        };
        let gain = (0.82 - 0.42 * calm) * f32::from(c.acrylic) / 100.
            * if style.scheme == Scheme::Oled {
                0.32
            } else {
                1.
            };
        let header = Header {
            bounds,
            caption,
            heading,
            wave: Waveform {
                phase: 0.,
                gain,
                amplitude: 1.,
                dark: true,
                accent,
            },
        };
        self.effects.wave.paint(ui, sheet, header);
        if heading == Heading::Room {
            ui.painter()
                .rect_filled(sheet, 0, c.bg.gamma_multiply(0.06 + 0.20 * calm));
        }
    }

    // The docked roster owns both call controls. Outside a call the global
    // listening switch still controls ambience and shared application audio.
    pub(super) fn roster_has_audio(&self) -> bool {
        if self.dm_calling() {
            self.social.audio.is_some()
        } else {
            self.call.is_some() || self.hub.owner_has_call()
        }
    }

    pub(super) fn fluent_navigation(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        layout: &room_layout::RoomLayout,
        me: Peer,
    ) {
        let rail = layout.rail;
        let sheet = rail.with_max_y(area.bottom());
        self.room_surface(ui, sheet, Strip::List);
        let c = swatch();
        let p = ui.painter().clone();
        p.vline(sheet.right(), sheet.y_range(), Stroke::new(1_f32, c.border));
        if layout.members.is_none() {
            // The compact bottom bar has the profile and call controls.
            return;
        }
        let mini = rail.width() <= 60.;
        let feet = sheet.with_min_y(rail.bottom());
        let y = feet.center().y;
        let x = feet.left();
        let mut footer = ui.new_child(UiBuilder::new().id_salt("fluent-footer").max_rect(feet));
        if self.hub.sidebar.drawer
            || self.hub.sidebar.sections_expanded
            || self.room_dialog_open()
            || self.media_locked()
            || self.alerts.private
            || self.endpoint.updating()
        {
            footer.disable();
            footer.set_opacity(1.);
        }
        let ui = &mut footer;
        let button = |cx: f32, cy: f32| Rect::from_center_size(pos2(cx, cy), vec2(36., 38.));
        let setting = button(x + 30., if mini { feet.bottom() - 24. } else { y });
        if icon_button(
            ui,
            setting,
            Icon::AppSettings,
            "Nastavení aplikace",
            Color32::TRANSPARENT,
            c.text,
        ) {
            self.open_app_settings();
        }
        let in_call = self.roster_has_audio();
        let profile = if mini {
            Rect::from_center_size(pos2(x + 30., feet.top() + 21.), vec2(40., 40.))
        } else {
            let border = Stroke::new(1_f32, Color32::from_white_alpha(78));
            p.hline(x + 12. + 60. ..=feet.right() - 12., feet.top(), border);
            let end = if in_call {
                feet.right() - 12.
            } else {
                p.vline(feet.right() - 48., y - 13. ..=y + 13., border);
                feet.right() - 52.
            };
            rect(x + 69., y - 22., end - x - 69., 44.)
        };
        let (_, status, tint) = self.connection_status();
        let hit = ui
            .interact(profile, ui.id().with("profile"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        hit.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), "Profil v místnosti")
        });
        let (fill, edge) = controls::interaction(&hit, Color32::TRANSPARENT, Color32::TRANSPARENT);
        panel(&p, profile, 1, fill, edge);
        let at = profile.left_center() + vec2(20., 0.);
        let image = self.room.members[&me]
            .profile
            .and_then(|key| self.media.names.avatar(&key));
        if !self.media.portraits.draw(ui, at, 36., image) {
            avatar_sized(&p, at, &self.name, me, 36.);
        }
        controls::reveal(&p, &hit, profile);
        let dot = at + vec2(15., 14.);
        p.circle_filled(dot, 6.5, c.bg);
        p.circle_filled(dot, 5., tint);
        if !mini {
            fit_text(&p, profile.with_min_x(at.x + 29.), &self.name, 15., c.text);
        }
        if hit
            .on_hover_text(format!("{} · Profil v místnosti\n{status}", self.name))
            .clicked()
        {
            self.open_tab(Tab::Room);
            self.preferences.editor.section = personal::Section::Badge;
        }
        if in_call {
            return;
        }
        let audio = if mini {
            button(x + 30., feet.top() + 64.)
        } else {
            button(feet.right() - 24., y)
        };
        let muted = self.voice_settings.silent();
        let title = if muted {
            "Zapnout poslech"
        } else {
            "Vypnout poslech hovoru, sdílení a pozadí"
        };
        let listening = button_response(ui, audio, "", None, Color32::TRANSPARENT, c.text);
        listening.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), title));
        if listening.on_hover_text(title).clicked() {
            self.toggle_sound();
        }
        headphones(&p, audio.center(), muted);
    }
}

pub(super) fn headphones(p: &Painter, at: Pos2, muted: bool) {
    let line = Stroke::new(
        1.45_f32,
        if muted {
            swatch().danger
        } else {
            swatch().text
        },
    );
    p.add(Shape::line(
        (0..=18)
            .map(|i| {
                let a = i as f32 * std::f32::consts::PI / 18.;
                at + vec2(a.cos() * 8.5, -a.sin() * 8.5)
            })
            .collect(),
        line,
    ));
    for offset in [-6.6, 6.6] {
        p.rect_stroke(
            Rect::from_center_size(at + vec2(offset, 4.), vec2(4., 8.)),
            1,
            line,
            StrokeKind::Middle,
        );
    }
    if muted {
        p.line_segment([at - vec2(10., 10.), at + vec2(10., 10.)], line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn header_wave_loops_and_freezes_without_catching_up() {
        let mut wave = AuroraWave::default();
        for _ in 0..60 {
            wave.advance(0.1, 0., 0.);
        }
        assert!((wave.phase - std::f32::consts::PI).abs() < 0.0001);
        let before = wave.phase;
        wave.advance(0., 1., 1.);
        assert_eq!(wave.phase, before);
        wave.pause(true, false);
        assert_eq!((wave.phase, wave.voice, wave.pulse), (before, 0., 0.));
        for _ in 0..60 {
            wave.advance(0.1, 1., 1.);
        }
        assert!(wave.phase.cos() > 0.99999);
        assert!(wave.voice > 0.9 && wave.voice <= 1.);
        wave.pause(false, true);
        assert_eq!((wave.phase, wave.voice, wave.pulse), (0., 0., 0.));
    }

    #[test]
    fn speed_changes_only_scale_new_elapsed_time() {
        let mut fx = motion::Effects::default();
        fx.frame(true);
        assert_eq!(fx.advance_aurora(900., true, false, 1.), 0.);
        assert!((fx.advance_aurora(900.1, true, false, 0.5) - 0.05).abs() < 1e-5);
        assert!((fx.advance_aurora(900.2, true, false, 2.) - 0.2).abs() < 1e-5);
        assert_eq!(fx.advance_aurora(1100., true, true, 1.), 0.);
        assert_eq!(fx.advance_aurora(1200., true, false, 1.), 0.);
    }
}
