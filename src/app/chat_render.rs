//! Per-window aggregate diagnostics. No message content, authors, or identifiers.
use super::*;

#[derive(Clone, Copy, Default)]
struct Stats {
    passes: u64,
    hits: u64,
    misses: u64,
    layout_us: u64,
    longest_us: u64,
    corrections: u64,
    changes: u64,
    idle_shifts: u64,
    gaps: u64,
    largest_px: f32,
    last_change: Option<Instant>,
    aurora: u64,
}

#[cfg(test)]
pub(super) fn sample(ctx: &Context) -> (u64, u64, u64, u64) {
    let stats = ctx.data(|d| d.get_temp::<Stats>(key()).unwrap_or_default());
    (stats.hits, stats.misses, stats.changes, stats.corrections)
}

#[test]
fn no_subpixel_or_endless_boundary_corrections() {
    assert_eq!(adjusted(60., 100., 0.4, 1.5), None);
    assert_eq!(adjusted(60., 100., 0.5, 2.), Some(60.5));
    assert_eq!(adjusted(0., 100., -96., 1.), None);
    assert_eq!(adjusted(60., 0., 42., 1.), None);
    assert_eq!(adjusted(60., 55., 96., 1.), Some(115.));
}

fn key() -> Id {
    Id::new("chat-layout-diagnostics")
}

pub(super) fn record_layout(ui: &Ui, hits: u64, misses: u64, elapsed: Duration) {
    ui.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Stats>(key());
        s.passes += 1;
        s.hits += hits;
        s.misses += misses;
        let us = elapsed.as_micros() as u64;
        s.layout_us += us;
        s.longest_us = s.longest_us.max(us);
    });
}

pub(super) fn aurora(ctx: &Context) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Stats>(key()).aurora += 1);
}

pub(super) fn diagnostics(ui: &mut Ui) {
    let s = ui.data(|d| d.get_temp::<Stats>(key()).unwrap_or_default());
    settings_ui::heading(ui, "Stabilita chatu");
    ui.label(format!(
        "Posuny v klidu  {}   ·   Výpadky viditelných zpráv  {}",
        s.idle_shifts, s.gaps
    ));
    ui.collapsing("Podrobnosti měření a vynulování", |ui| {
        let total = s.hits + s.misses;
        ui.label(format!("Vykreslení seznamu zpráv  {}   ·   Kroky polární záře  {}", s.passes, s.aurora));
        ui.label(format!("Z mezipaměti  {} %   ·   Nové výpočty  {}", 100*s.hits / total.max(1), s.misses));
        ui.label(format!("Čas na CPU   průměr {:.2} ms   ·   maximum {:.2} ms", s.layout_us as f64 / s.passes.max(1) as f64 / 1000., s.longest_us as f64 / 1000.));
        ui.label(format!("Změny polohy při čtení  {}   ·   Korekce  {}   ·   Největší změna  {:.1} px", s.changes, s.corrections, s.largest_px));
        if let Some(t) = s.last_change {
            ui.label(format!("Poslední změna před {} s", t.elapsed().as_secs()));
        }
        settings_ui::hint(ui, "Sleduje rozložení v místnostech i soukromých chatech. Změnu může vyvolat i úprava starší zprávy nebo velikosti okna. Blikání samotného monitoru ani GPU nelze tímto měřením potvrdit. Čítače jsou jen v paměti, bez obsahu zpráv.");
        if ui.action_button("Vynulovat měření").clicked() {
            ui.data_mut(|d| d.insert_temp(key(), Stats::default()));
        }
    });
}

// A message's position in the content is independent of inertial scrolling,
// dragging and end-of-pass changes to ScrollArea::offset. Include the top
// edge of the viewport, so a temporary banner does not push the text down.
#[derive(Default)]
pub(super) struct Position {
    origin: f32,
    previous: Option<f32>,
    following: bool,
    last_view: Option<(Rect, f32)>,
}

impl Position {
    pub fn begin(&mut self, ui: &Ui) {
        self.origin = ui.cursor().top() - ui.clip_rect().top();
    }

    pub fn position(&self, y: f32) -> f32 {
        y - self.origin
    }

    pub fn delta(&self, y: f32) -> Option<f32> {
        self.previous
            .filter(|_| !self.following)
            .map(|p| self.position(y) - p)
    }

    // At the live edge we follow the last post, but still measure unexpected
    // movement. Do not mix intentional scrolling or discarded passes into it.
    pub fn observe(
        &mut self,
        ui: &Ui,
        viewport: Rect,
        stable: bool,
        previous: Option<(crate::net::archive::Hash, f32)>,
        now: Option<(crate::net::archive::Hash, f32)>,
    ) {
        let view = (viewport, self.origin);
        let old = self.last_view.take();
        if !stable
            || !ui.is_rect_visible(viewport)
            || ui.input(|i| i.pointer.any_down() || i.smooth_scroll_delta.y != 0.)
        {
            return;
        }
        self.last_view = Some(view);
        if old != Some(view) {
            return;
        }
        let Some((id, y)) = previous else {
            return;
        };
        let pixels = match now {
            Some((other, next)) if other == id => (next - y).abs() * ui.ctx().pixels_per_point(),
            Some(_) => return,
            None => 0.,
        };
        if now.is_some() && pixels < 0.99 {
            return;
        }
        ui.data_mut(|d| {
            let s = d.get_temp_mut_or_default::<Stats>(key());
            if now.is_none() {
                s.gaps += 1;
            } else {
                s.idle_shifts += 1;
            }
            s.largest_px = s.largest_px.max(pixels);
            s.last_change = Some(Instant::now());
        });
    }

    pub fn finish(&mut self, pos: Option<f32>, following: bool) {
        self.previous = pos;
        self.following = following;
    }
}

#[test]
fn diagnostics_distinguish_idle_motion_from_scrolling_and_resizing() {
    let ctx = Context::default();
    let mut position = Position::default();
    let _ = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let r = ui.max_rect();
            let at = Some(([1; 32], 10.));
            position.observe(ui, r, true, None, at);
            position.observe(ui, r, true, at, Some(([1; 32], 19.)));
            position.observe(ui, r, true, at, None);
            position.observe(ui, r.shrink(20.), true, at, None);
            position.observe(ui, r.shrink(20.), false, at, None);
            let s = ui.data(|d| d.get_temp::<Stats>(key()).unwrap());
            assert_eq!((s.idle_shifts, s.gaps), (1, 1));
        });
    });
}

fn adjusted(y: f32, distance: f32, delta: f32, scale: f32) -> Option<f32> {
    let next = (y + delta).clamp(0., (y + distance).max(0.));
    ((next - y).abs() * scale >= 0.99).then_some(next)
}

pub(super) fn correction(
    ui: &Ui,
    y: f32,
    distance: f32,
    delta: Option<f32>,
    explicit: bool,
) -> Option<f32> {
    let delta = delta?;
    let scale = ui.ctx().pixels_per_point();
    if delta.abs() * scale < 0.99 {
        return None;
    }
    let next = adjusted(y, distance, delta, scale);
    ui.data_mut(|d| {
        let stats = d.get_temp_mut_or_default::<Stats>(key());
        if !explicit {
            stats.changes += 1;
            stats.largest_px = stats.largest_px.max(delta.abs() * scale);
            stats.last_change = Some(Instant::now());
        }
        stats.corrections += u64::from(next.is_some());
    });
    next
}
