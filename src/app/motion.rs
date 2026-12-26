//! Short-lived UI state only. It never enters a room snapshot or a signed post.
use super::*;
use crate::audio::{Ambient, Background};
use std::{collections::BTreeMap, sync::Arc};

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
    joined: BTreeMap<Peer, Instant>,
    left: BTreeMap<Peer, (String, Instant)>,
    pub video: Option<Instant>,
}
impl Effects {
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
            .retain(|_, t| moving && t.elapsed() < Duration::from_millis(540));
        self.left
            .retain(|_, (_, t)| moving && t.elapsed() < Duration::from_millis(180));
    }
    pub fn ripple(&self, p: &Painter, at: Pos2, id: Peer) {
        if let Some(t) = self.joined.get(&id) {
            let f = progress(*t, 540.);
            p.circle_stroke(
                at,
                18. + 7. * f,
                Stroke::new(1.8_f32, MINT.gamma_multiply(1. - f)),
            );
        }
    }
    pub fn transitioning(&self) -> bool {
        !self.joined.is_empty() || !self.left.is_empty()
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
        let mut p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        p.multiply_opacity(alpha);
        avatar(&p, r.left_center() + vec2(20., 0.), name, id);
        fit_text(&p, r.with_min_x(r.left() + 46.), name, 15., TEXT);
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
        if self.preferences.tab != Some(Tab::Notifications) || self.alerts.hidden {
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
        bus.set(
            choice.track,
            volume,
            self.room.sharing.is_some() || self.requesting || self.voice.trial.active(),
        );
        // Let the existing stream finish its 120 ms fade before closing the port.
        let mut standalone = volume > 0 && self.call.is_none();
        if volume == 0
            && self.call.is_none()
            && !self.alerts.hidden
            && self.effects.output.running_on(&self.ports.speaker)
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
            &self.ports.speaker,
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
            && self.effects.output.error().is_none()
            && self.drift_bus().audible()
    }
}

// A few lines in the existing painter, with no textures or background worker.
pub(super) fn waves(ui: &Ui, area: Rect, moving: bool) {
    if !ui.is_rect_visible(area) {
        return;
    }
    let phase = if moving {
        ui.ctx().request_repaint_after(Duration::from_millis(50));
        ui.input(|i| (i.time * 0.88) as f32)
    } else {
        0.
    };
    let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    for j in 0..7 {
        let k = j as f32 / 6.;
        let color = MINT.lerp_to_gamma(IRIS, k).gamma_multiply(0.82 - k * 0.38);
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
