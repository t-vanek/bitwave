//! Short-lived UI state only. It never enters a room snapshot or a signed post.
use super::*;
use crate::audio::{Ambient, Background};
use std::{collections::BTreeMap, sync::Arc};

/// egui subtracts predicted_dt from a requested delay. Compensate for it
/// for hard deadlines so that the last few milliseconds do not busy-loop.
pub(super) fn schedule(ui: &Ui, delay: Duration) {
    let ahead = ui.input(|i| i.predicted_dt);
    let extra = Duration::try_from_secs_f32(ahead).unwrap_or_default();
    ui.ctx().request_repaint_after(delay.saturating_add(extra));
}

/// Visibility for playback, independent of keyboard focus and read receipts.
pub(super) fn exposed(ctx: &Context, r: Rect) -> bool {
    if !r.is_positive() || ctx.input(|i| i.viewport().minimized.unwrap_or(false)) {
        return false;
    }
    #[cfg(not(test))]
    if ctx.viewport_id() == ViewportId::ROOT {
        unsafe extern "C" {
            fn bw_exposed(left: i32, top: i32, right: i32, bottom: i32) -> i32;
        }
        let p = ctx.pixels_per_point();
        // SAFETY: integer client coordinates only, queried on the UI thread.
        return unsafe {
            bw_exposed(
                (r.left() * p).floor() as i32,
                (r.top() * p).floor() as i32,
                (r.right() * p).ceil() as i32,
                (r.bottom() * p).ceil() as i32,
            ) != 0
        };
    }
    true
}

pub(super) fn visible(ui: &Ui, r: Rect) -> bool {
    let layer = ui.layer_id();
    ui.is_rect_visible(r)
        && ui.memory(|m| m.is_above_modal_layer(layer))
        && exposed(ui.ctx(), r.intersect(ui.clip_rect()))
}

#[derive(Default, Clone, Copy)]
struct Clock {
    elapsed: f64,
    last: Option<(u64, f64)>,
}

impl Clock {
    fn sample(&mut self, frame: u64, now: f64, playing: bool) -> f64 {
        if playing
            && let Some((previous, t)) = self.last
            && frame == previous.saturating_add(1)
        {
            self.elapsed += (now - t).clamp(0., 0.25);
        }
        self.last = playing.then_some((frame, now));
        self.elapsed
    }
}

// Repeated layout passes do not accelerate playback. Missing frames indicate
// that the view was hidden, even if the same texture is still cached.
pub(super) fn elapsed(ui: &Ui, id: Id, r: Rect, moving: bool, period_ms: u64) -> f64 {
    let active = moving && visible(ui, r);
    let frame = ui.ctx().cumulative_frame_nr();
    let now = ui.input(|i| i.time);
    let time = ui.data_mut(|d| {
        d.get_temp_mut_or_default::<Clock>(id)
            .sample(frame, now, active)
    });
    if active {
        schedule(ui, Duration::from_millis(period_ms));
    }
    time
}

#[derive(Default)]
pub(super) struct Effects {
    pub preview: bool,
    pub global: bool,
    pub room_key: Option<crate::net::archive::Hash>,
    pub choice: crate::net::history::ambience::Choice,
    pub switching: bool,
    pub was_playing: bool,
    stop_at: Option<Instant>,
    pub output: Background,
    preview_bus: Arc<Ambient>,
    pub moving: bool,
    pub aurora_phase: Option<f32>,
    aurora_time: Option<f64>,
    pub wave: fluent::AuroraWave,
    last_motion_pref: Option<(Instant, bool)>,
    joined: BTreeMap<Peer, Instant>,
    left: BTreeMap<Peer, (String, Instant)>,
    pub video: Option<Instant>,
}
impl Effects {
    pub fn windows_motion(&mut self) -> bool {
        if let Some((at, enabled)) = self.last_motion_pref
            && at.elapsed() < Duration::from_secs(1)
        {
            return enabled;
        }
        unsafe extern "C" {
            fn bue_preferences() -> i32;
        }
        // SAFETY: the same read-only Win32 preference query as the installer.
        let enabled = unsafe { bue_preferences() } & 2 != 0;
        self.last_motion_pref = Some((Instant::now(), enabled));
        enabled
    }

    // The title and sidebar share a low-frequency clock. Faster repaints from
    // video or typing reuse the same mesh between ticks.
    pub fn advance_aurora(&mut self, now: f64, enabled: bool, paused: bool, speed: f32) -> f32 {
        if !enabled {
            self.aurora_phase = None;
            self.aurora_time = None;
        } else if !self.moving || paused {
            self.aurora_time = None;
        } else {
            if self
                .aurora_time
                .is_some_and(|t| now >= t && now < t + fluent::WAVE_STEP)
            {
                return 0.;
            }
            let last = self.aurora_time.replace(now).unwrap_or(now);
            let phase = self.aurora_phase.get_or_insert(0.);
            let turn = std::f32::consts::TAU;
            // Scale elapsed time only. A room speed change must not jump the clock.
            let dt = (now - last).clamp(0., 0.2) as f32 * speed;
            *phase = (*phase + dt * turn / 36.) % turn;
            return dt;
        }
        0.
    }

    pub fn clear_presence(&mut self) {
        self.joined.clear();
        self.left.clear();
    }
    pub fn presence(&mut self, old: &Room, next: &Room, me: Option<Peer>, initial: bool) {
        if !self.moving || old.members.is_empty() {
            return;
        }
        let now = Instant::now();
        for &id in next.members.keys() {
            self.left.remove(&id);
            if Some(id) != me && !initial && !old.members.contains_key(&id) {
                self.joined.insert(id, now);
            }
        }
        for (&id, m) in &old.members {
            if Some(id) != me && !next.members.contains_key(&id) {
                self.joined.remove(&id);
                if self.left.len() < crate::room::CAPACITY {
                    self.left.insert(id, (m.name.clone(), now));
                }
            }
        }
    }
    pub fn frame(&mut self, moving: bool) {
        self.moving = moving;
        self.joined
            .retain(|_, t| moving && t.elapsed() < Duration::from_millis(220));
        self.left
            .retain(|_, (_, t)| moving && t.elapsed() < Duration::from_millis(180));
    }
    pub fn ripple(&self, ui: &Ui, at: Pos2, id: Peer) {
        if let Some(t) = self.joined.get(&id)
            && visible(ui, Rect::from_center_size(at, Vec2::splat(50.)))
        {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
            let p = ui.painter();
            let f = progress(*t, 220.);
            let stroke = Stroke::new(1.8_f32, swatch().accent.gamma_multiply(1. - f));
            if swatch().fluent {
                p.rect_stroke(
                    Rect::from_center_size(at, Vec2::splat(42. + 8. * f)),
                    5,
                    stroke,
                    StrokeKind::Inside,
                );
            } else {
                p.circle_stroke(at, 18. + 7. * f, stroke);
            }
        }
    }
    pub fn departures(&self) -> impl Iterator<Item = Peer> + '_ {
        self.left.keys().copied()
    }
    pub fn leaving(&self, ui: &mut Ui, id: Peer, w: f32, height: f32) {
        let Some((name, t)) = self.left.get(&id) else {
            return;
        };
        let alpha = 1. - progress(*t, 180.);
        let (r, _) = ui.allocate_exact_size(vec2(w, height * alpha), Sense::hover());
        if !visible(ui, r) {
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_millis(16));
        let mut p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        p.multiply_opacity(alpha);
        avatar(&p, r.left_center() + vec2(20., 0.), name, id);
        fit_text(&p, r.with_min_x(r.left() + 46.), name, 15., swatch().text);
    }
}
pub(super) fn progress(start: Instant, millis: f32) -> f32 {
    let t = (start.elapsed().as_secs_f32() * 1000. / millis).clamp(0., 1.);
    1. - (1. - t).powi(3)
}

impl BitWave {
    pub(super) fn drift_bus(&self) -> &Arc<Ambient> {
        self.session
            .as_ref()
            .map_or(&self.effects.preview_bus, |s| &s.mixer.ambient)
    }
    pub(super) fn sync_drift(&mut self, ctx: &Context) {
        let room_preview = self.preferences.tab == Some(Tab::Room)
            && self.preferences.editor.section == personal::Section::Ambient
            && self
                .preferences
                .nav
                .sample_until
                .is_some_and(|t| t > Instant::now());
        let voice_preview =
            self.preferences.tab == Some(Tab::Voice) && self.preferences.nav.section == 1;
        if !(room_preview || voice_preview)
            || !self.preferences.nav.query.is_empty()
            || self.alerts.hidden
        {
            self.effects.preview = false;
        }
        let choice = self.playing_choice();
        let connected = self.in_room();
        if connected || self.session.is_none() {
            self.effects.switching = false;
        }
        let enabled = self.effects.preview
            || ((connected || self.effects.switching)
                && choice.mode == crate::net::history::ambience::Mode::Custom);
        let volume = if enabled && !self.remote_media() && self.social.audio.is_none() {
            choice.volume
        } else {
            0
        };
        let bus = self.drift_bus().clone();
        bus.set(choice.track, volume, self.ambient_blocked());
        // Let the existing stream finish its 120 ms fade before closing the port.
        let mut standalone = volume > 0 && self.call.is_none();
        if volume == 0
            && self.call.is_none()
            && !self.alerts.hidden
            && self.effects.output.running_on(self.playback_port())
        {
            let now = Instant::now();
            let stop = *self
                .effects
                .stop_at
                .get_or_insert(now + Duration::from_millis(180));
            if now < stop {
                standalone = true;
                ctx.request_repaint_after(stop - now);
            }
        } else {
            self.effects.stop_at = None;
        }
        self.effects.output.update(
            self.auto_audio.port(&self.ports.speaker),
            standalone.then_some(&bus),
            &self.voice_settings,
        );
        if !standalone && self.call.is_none() && self.effects.was_playing {
            self.voice_settings.reset_ambience();
        }
        self.effects.was_playing = standalone || volume > 0;
        if standalone && self.session.is_none() && !self.alerts.hidden {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }
    pub(super) fn drift_audible(&self) -> bool {
        !self.voice_settings.silent()
            && !self.voice_settings.waiting_for_output()
            && self.effects.output.error().is_none()
            && self.drift_bus().audible()
    }
}

// A few lines in the existing painter, with no textures or background worker.
pub(super) fn waves(ui: &Ui, area: Rect, moving: bool) {
    if !ui.is_rect_visible(area) {
        return;
    }
    let phase = (elapsed(ui, ui.id().with("ambient-waves"), area, moving, 50) * 0.88) as f32;
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    for j in 0..7 {
        let k = j as f32 / 6.;
        let color = swatch()
            .accent
            .lerp_to_gamma(IRIS, k)
            .gamma_multiply(0.82 - k * 0.38);
        let points = (0..=42)
            .map(|i| {
                let x = i as f32 / 42.;
                let amp = (x * std::f32::consts::PI).sin();
                let y = (x * 10. + phase + k * 2.7).sin() * amp * 0.44;
                pos2(
                    area.left() + x * area.width(),
                    area.center().y + area.height() * y,
                )
            })
            .collect();
        p.add(Shape::line(points, Stroke::new(1_f32, color)));
    }
}

#[test]
fn hidden_art_freezes_and_frequent_updates_reuse_the_aurora() {
    let mut clock = Clock::default();
    clock.sample(1, 1., true);
    let at = clock.sample(2, 1.2, true);
    assert_eq!(at, clock.sample(2, 1.2, true));
    assert_eq!(at, clock.sample(42, 40., true));
    assert_eq!(at, clock.sample(43, 40.2, false));
    assert_eq!(at, clock.sample(44, 100., true));
    assert!(clock.sample(45, 100.2, true) > at);
    let mut fx = Effects::default();
    fx.frame(true);
    fx.advance_aurora(0., true, false, 1.);
    for n in 1..10 {
        assert_eq!(fx.advance_aurora(n as f64 / 100., true, false, 1.), 0.);
    }
    assert!(fx.advance_aurora(0.101, true, false, 1.) > 0.);
}

#[test]
fn aurora_pauses_without_jumping_or_rescheduling_frames() {
    let mut fx = Effects::default();
    fx.frame(true);
    fx.advance_aurora(1., true, false, 1.);
    fx.advance_aurora(1.1, true, false, 1.);
    let first = fx.aurora_phase.unwrap();
    assert!(first > 0.);
    fx.advance_aurora(1.1, true, false, 1.);
    fx.frame(false);
    fx.advance_aurora(30., true, false, 1.);
    fx.frame(true);
    fx.advance_aurora(45., true, true, 1.);
    fx.advance_aurora(180., true, false, 1.);
    assert_eq!(fx.aurora_phase, Some(first));
    fx.advance_aurora(180.1, true, false, 1.);
    assert!((fx.aurora_phase.unwrap() - 2. * first).abs() < 1e-6);
    fx.advance_aurora(181., false, false, 1.);
    assert!(fx.aurora_phase.is_none());
}

#[test]
fn roster_transitions_are_local_and_cancel_on_rejoin_or_reduced_motion() {
    let mut fx = Effects::default();
    fx.frame(true);
    let mut a = Room::default();
    a.join(1, "Eva".into()).unwrap();
    let mut b = a.clone();
    b.join(2, "Jan".into()).unwrap();
    fx.presence(&a, &b, Some(1), true);
    assert!(fx.joined.is_empty());
    fx.presence(&b, &a, Some(1), false);
    assert_eq!(fx.departures().collect::<Vec<_>>(), [2]);
    fx.presence(&a, &b, Some(1), false);
    assert!(fx.left.is_empty() && fx.joined.contains_key(&2));
    fx.frame(false);
    fx.presence(&b, &a, Some(1), false);
    assert!(fx.left.is_empty() && fx.joined.is_empty());
}
