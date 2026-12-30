//! Per-conversation, transient display state. Never export reading progress to a
//! roster or history. Keep receipts scoped to the exact authenticated revision.
use super::*;
use crate::net::{
    archive::{self, Hash, Post},
    receipts::{Event, MAX, Receipt, Revision},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Privacy {
    pub delivered: bool,
    pub read: bool,
    pub time: bool,
    pub public: bool,
}
impl Default for Privacy {
    fn default() -> Self {
        Self {
            delivered: true,
            read: false,
            time: false,
            public: false,
        }
    }
}
impl Privacy {
    pub fn effective(mut self, public: bool, invisible: bool) -> Self {
        if invisible || public && !self.public {
            self.delivered = false
        }
        self.read &= self.delivered;
        self.time &= self.read;
        self
    }
    pub fn settings(&mut self, ui: &mut Ui) {
        use settings_ui::{card, heading, hint, switch};
        card(ui, |ui| {
            heading(ui, "Soukromí · Potvrzení zpráv");
            switch(ui, &mut self.delivered, "Potvrzovat doručení zpráv");
            ui.add_enabled_ui(self.delivered, |ui| {
                switch(ui, &mut self.read, "Potvrzovat přečtení zpráv");
                ui.add_enabled_ui(self.read, |ui| {
                    switch(ui, &mut self.time, "Sdílet přesný čas přečtení");
                });
                switch(
                    ui,
                    &mut self.public,
                    "Odesílat potvrzení i ve veřejných místnostech",
                );
            });
            hint(
                ui,
                "Potvrzení dostane pouze autor zprávy. Přečtení se hlásí až po zobrazení v aktivním chatu. V režimu Neviditelný se žádná potvrzení neposílají.",
            );
        });
    }
}
#[derive(Default)]
struct Person {
    name: String,
    delivered: bool,
    read: bool,
    at: Option<u64>,
}
#[derive(Default)]
struct State {
    targets: BTreeMap<Hash, Person>,
    frozen: bool,
    sent: bool,
    failed: bool,
    changed: Option<Instant>,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Status {
    Unknown,
    Waiting,
    Sent,
    Delivered,
    Read,
    Failed,
}
impl State {
    fn totals(&self) -> (usize, usize, usize) {
        (
            self.targets.values().filter(|v| v.read).count(),
            self.targets.values().filter(|v| v.delivered).count(),
            self.targets.len(),
        )
    }
    fn status(&self) -> Status {
        let (r, d, _) = self.totals();
        if r > 0 {
            Status::Read
        } else if d > 0 {
            Status::Delivered
        } else if self.failed {
            Status::Failed
        } else if self.sent {
            Status::Sent
        } else {
            Status::Waiting
        }
    }
    fn acknowledge(&mut self, key: Hash, name: &str, a: Receipt) {
        // A later join must not change the original audience.
        if (self.frozen || self.targets.len() >= crate::room::CAPACITY)
            && !self.targets.contains_key(&key)
        {
            return;
        }
        let p = self.targets.entry(key).or_default();
        if p.delivered && (!a.read || p.read) {
            return;
        }
        p.name = name.to_owned();
        p.delivered = true;
        if a.read {
            p.read = true;
            p.at = a.at;
        }
        self.sent = true;
        self.changed = Some(Instant::now());
    }
}
#[derive(Default)]
pub(super) struct Delivery {
    pub sending: Option<Instant>,
    states: BTreeMap<Revision, State>,
    order: VecDeque<Revision>,
    pending: VecDeque<(Hash, Receipt)>,
    flush: Option<Instant>,
    viewed: BTreeSet<Revision>,
    dwell: BTreeMap<Revision, (u64, f64, f64)>,
    policy: Privacy,
    active: bool,
    pub live_only: bool,
    expanded: Option<Revision>,
    retry: Option<Revision>,
    last: BTreeMap<(Hash, bool), Revision>,
}
impl Delivery {
    #[cfg(test)]
    pub(super) fn counts(&self, r: Revision) -> (usize, usize, usize) {
        self.states.get(&r).map_or((0, 0, 0), State::totals)
    }
    fn state(&mut self, r: Revision) -> &mut State {
        if !self.states.contains_key(&r) {
            if self.order.len() >= 1024
                && let Some(old) = self.order.pop_front()
            {
                self.states.remove(&old);
                self.last.retain(|_, r| *r != old);
                if self.expanded == Some(old) {
                    self.close();
                }
            }
            self.order.push_back(r);
        }
        self.states.entry(r).or_default()
    }
    pub fn event(&mut self, event: Event) {
        match event {
            Event::Dispatch {
                revision,
                targets,
                queued,
                failed,
            } => {
                let st = self.state(revision);
                if !st.frozen && !targets.is_empty() {
                    st.frozen = true;
                    for (key, name) in targets {
                        st.targets.entry(key).or_default().name = name;
                    }
                }
                st.sent |= queued;
                st.failed = failed && !queued;
                st.changed = Some(Instant::now());
            }
            Event::History(rows) => {
                for r in rows {
                    let s = self.state(r);
                    if !s.sent {
                        s.changed = Some(Instant::now());
                    }
                    s.sent = true;
                    s.failed = false;
                }
            }
            Event::Confirmed((key, name), items) => {
                for a in items {
                    let r = a.revision;
                    let state = self.state(r);
                    state.acknowledge(key, &name, a);
                    if let Some(person) = state.targets.get(&key) {
                        let read = person.read;
                        let latest = self.last.entry((key, read)).or_insert(r);
                        if (r.stamp, r.id) >= (latest.stamp, latest.id) {
                            *latest = r;
                        }
                    }
                }
            }
        }
    }
    pub fn arrived(&mut self, p: &Post, policy: Privacy) {
        let r = Revision::of(p);
        if self
            .expanded
            .is_some_and(|v| v.id == r.id && (v != r || p.details.deleted))
        {
            self.close();
        }
        if p.mine {
            self.last
                .retain(|_, v| v.id != r.id || (*v == r && !p.details.deleted));
        }
        if p.details.deleted {
            self.pending.retain(|(_, a)| a.revision.id != r.id);
            return;
        }
        if p.mine || !p.details.receipt_due || !policy.delivered {
            return;
        }
        self.pending.retain(|(_, a)| a.revision.id != r.id);
        self.enqueue(
            p.key,
            Receipt {
                revision: r,
                read: false,
                at: None,
            },
        );
    }
    fn enqueue(&mut self, key: Hash, r: Receipt) {
        if self.pending.len() >= 1024 {
            self.pending.pop_front();
        }
        self.pending.push_back((key, r));
        self.flush.get_or_insert_with(Instant::now);
    }
    #[cfg(test)]
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }
    pub fn needs_tick(&self) -> bool {
        self.flush.is_some()
    }
    pub fn pump(
        &mut self,
        ctx: &Context,
        session: &Session,
        policy: Privacy,
        online: impl Fn(Hash) -> bool,
    ) {
        if !policy.delivered {
            self.pending.clear();
        }
        if !policy.read {
            self.pending.retain(|(_, r)| !r.read);
            self.dwell.clear();
        }
        if !policy.time {
            for (_, r) in &mut self.pending {
                r.at = None;
            }
        }
        if self.pending.is_empty() {
            self.flush = None;
            return;
        }
        if !self.pending.iter().any(|(key, _)| online(*key)) {
            self.flush = None;
            return;
        }
        let elapsed = self.flush.get_or_insert_with(Instant::now).elapsed();
        if elapsed < Duration::from_millis(150) {
            ctx.request_repaint_after(Duration::from_millis(151) - elapsed);
            return;
        }
        let mut batches = BTreeMap::<Hash, Vec<Receipt>>::new();
        for (k, a) in &self.pending {
            if online(*k) {
                let b = batches.entry(*k).or_default();
                if b.len() < MAX {
                    b.push(*a);
                }
            }
        }
        let mut sent = BTreeSet::new();
        for (k, b) in batches {
            let ids = b
                .iter()
                .map(|a| (k, a.revision, a.read))
                .collect::<Vec<_>>();
            if session
                .tx
                .try_send(Input::Confirm(k, b, policy.public))
                .is_ok()
            {
                sent.extend(ids);
            }
        }
        self.pending
            .retain(|(k, r)| !sent.contains(&(*k, r.revision, r.read)));
        self.flush = None;
        if self.pending.iter().any(|(k, _)| online(*k)) {
            self.flush = Some(Instant::now());
            ctx.request_repaint_after(Duration::from_millis(160));
        }
    }
    pub fn begin(&mut self, ui: &Ui, policy: Privacy, visible: bool) {
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.expanded = None;
        }
        self.policy = policy;
        self.active = policy.read
            && visible
            && ui.is_enabled()
            && ui.input(|i| i.focused)
            && !Popup::is_any_open(ui.ctx());
        let frame = ui.ctx().cumulative_frame_nr();
        self.dwell
            .retain(|_, (f, _, _)| self.active && f.saturating_add(1) >= frame);
    }
    pub fn observe(&mut self, ui: &Ui, r: Revision, author: Hash, area: Rect, folded: bool) {
        if !self.active || folded || !r.valid() || self.viewed.contains(&r) {
            return;
        }
        let clip = ui.clip_rect();
        let visible = area.intersect(clip);
        if visible.height() < area.height().min(clip.height() * 0.7) - 1.
            || area.bottom() > clip.bottom() + 1.
            || visible.width() < area.width() * 0.75
        {
            self.dwell.remove(&r);
            return;
        }
        if self.dwelled(r, ui.ctx().cumulative_frame_nr(), ui.input(|i| i.time)) {
            self.pending.retain(|(_, a)| a.revision != r);
            self.enqueue(
                author,
                Receipt {
                    revision: r,
                    read: true,
                    at: self.policy.time.then(archive::now),
                },
            );
            ui.ctx().request_repaint();
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
    }
    fn dwelled(&mut self, r: Revision, frame: u64, now: f64) -> bool {
        if !self.active || self.viewed.contains(&r) {
            self.dwell.remove(&r);
            return false;
        }
        let t = self.dwell.entry(r).or_insert((frame, now, now));
        if frame > t.0 + 1 || now - t.2 > 0.45 || now < t.1 {
            t.1 = now;
        }
        t.0 = frame;
        t.2 = now;
        if now - t.1 < 0.85 {
            return false;
        }
        self.dwell.remove(&r);
        if self.viewed.len() >= 4096 {
            self.viewed.pop_first();
        }
        self.viewed.insert(r);
        true
    }

    // A profile follows this person's latest explicit receipt of each kind.
    // Movement never implies a receipt for any intervening message.
    fn show_face(&self, key: Hash, r: Revision, p: &Person) -> bool {
        if !p.delivered {
            return false;
        }
        let latest = self.last.get(&(key, p.read));
        if latest != Some(&r) {
            return false;
        }
        p.read
            || self
                .last
                .get(&(key, true))
                .is_none_or(|v| (v.stamp, v.id) < (r.stamp, r.id))
    }
    fn count(&self, r: Revision) -> usize {
        self.states.get(&r).map_or(0, |s| {
            s.targets
                .iter()
                .filter(|(k, p)| self.show_face(**k, r, p))
                .count()
        })
    }
    pub fn width(&self, r: Revision, mine: bool) -> f32 {
        if !mine {
            return 46.;
        }
        match self.count(r) {
            0 => 66.,
            1 => 70.,
            2 => 87.,
            3 => 104.,
            _ => 124.,
        }
    }
    pub fn close(&mut self) {
        self.expanded = None;
        self.dwell.clear();
    }
    pub fn height(&self, r: Revision) -> f32 {
        if self.expanded != Some(r) {
            return 0.;
        }
        self.states
            .get(&r)
            .map_or(0., |s| s.targets.len() as f32 * 26. + 6.)
    }
    pub fn rows(&self, ui: &Ui, area: Rect, r: Revision, profiles: &mut Profiles<'_>) {
        if area.height() <= 0. || !ui.is_rect_visible(area) {
            return;
        }
        let Some(st) = self.states.get(&r) else {
            return;
        };
        let s = swatch();
        let mut y = area.top() + 4.;
        let left = area.left().max(area.right() - 277.);
        for tier in [2, 1, 0] {
            for (&key, p) in st
                .targets
                .iter()
                .filter(|(_, p)| tier == u8::from(p.delivered) + u8::from(p.read))
            {
                let name = profiles.name(&key, &p.name).to_owned();
                let row = rect(left, y, area.right() - left, 25.);
                let c = if p.read { s.accent } else { s.sub };
                let note = person_label(p);
                let label = ui
                    .painter()
                    .layout_no_wrap(note, FontId::proportional(12.5), c);
                let right = row.right() - 2.;
                let start = right - label.size().x;
                let compact = start - left < 80.;
                let end = if compact { right - 20. } else { start - 8. };
                let at = pos2(left + 12., row.center().y);
                profiles.face(ui, at, key, p, 1.);
                fit_text(
                    ui.painter(),
                    row.with_min_x(left + 29.).with_max_x(end),
                    &name,
                    13.5,
                    s.text,
                );
                if compact {
                    draw(
                        ui.painter(),
                        pos2(right - 8., at.y),
                        if p.read {
                            Status::Read
                        } else if p.delivered {
                            Status::Delivered
                        } else {
                            Status::Waiting
                        },
                        c,
                        1.,
                    );
                } else {
                    ui.painter()
                        .galley(pos2(start, at.y - label.size().y * 0.5), label, c);
                }
                ui.interact(
                    row,
                    ui.id().with(("receipt-person", r.id, key)),
                    Sense::hover(),
                )
                .on_hover_text(format!("{name} · {}", person_label(p)));
                y += 26.;
            }
        }
    }
    pub fn footer(
        &mut self,
        ui: &Ui,
        area: Rect,
        r: Revision,
        own: bool,
        time: &str,
        profiles: &mut Profiles<'_>,
    ) {
        let s = swatch();
        let state = self.states.get(&r);
        let status = state.map_or(Status::Unknown, State::status);
        let (_, _, total) = state.map_or((0, 0, 0), State::totals);
        let caption = if !own {
            "Přijatá zpráva".to_owned()
        } else {
            match status {
                Status::Unknown => "Stav přenosu není k dispozici".into(),
                Status::Waiting => "Čeká na spojení".into(),
                Status::Failed if self.live_only => {
                    "Odeslání selhalo · místnost nesdílí historii".into()
                }
                Status::Failed => "Odeslání selhalo · kliknutím zkusit znovu".into(),
                Status::Sent => "Odesláno do přenosové fronty · doručení nepotvrzeno".into(),
                Status::Delivered => "Doručení potvrzeno".into(),
                Status::Read => "Přečtení potvrzeno".into(),
            }
        };
        let interactive = own && (total > 0 || status == Status::Failed && !self.live_only);
        let mut hit = ui.interact(
            area,
            ui.id().with(("receipt", r.id)),
            if interactive {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        if interactive {
            hit = hit.on_hover_cursor(CursorIcon::PointingHand);
            hit.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::Button,
                    ui.is_enabled(),
                    format!("{time} · {caption}"),
                )
            });
        }
        let painter = ui.painter();
        if interactive {
            let base = if self.expanded == Some(r) {
                s.selected
            } else {
                Color32::TRANSPARENT
            };
            let tint = if status == Status::Failed {
                ROSE
            } else {
                s.accent
            };
            let (fill, edge) = controls::interaction_tinted(&hit, base, Color32::TRANSPARENT, tint);
            painter.rect(area, 6, fill, Stroke::new(1_f32, edge), StrokeKind::Inside);
            controls::reveal(painter, &hit, area);
        }
        let ink = if hit.hovered() || hit.has_focus() {
            s.text
        } else {
            s.sub
        };
        let y = area.center().y;
        painter.text(
            pos2(area.left() + 42., y),
            Align2::RIGHT_CENTER,
            time,
            FontId::proportional(12.5),
            ink,
        );
        if !own {
            return;
        }
        let mut progress = 1.;
        if ui.style().animation_time > 0.
            && let Some(changed) = state.and_then(|s| s.changed)
            && motion::visible(ui, area)
        {
            progress = motion::progress(changed, 175.);
            if progress < 1. {
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            }
        }
        let mut hint = None;
        let mut x = area.left() + 58.;
        let mut shown = 0;
        if let Some(st) = state {
            for read in [true, false] {
                for (&key, p) in &st.targets {
                    if p.read != read || !self.show_face(key, r, p) {
                        continue;
                    }
                    if shown < 3 {
                        let at = pos2(x, y);
                        profiles.face(ui, at, key, p, progress);
                        if ui.rect_contains_pointer(Rect::from_center_size(at, Vec2::splat(22.))) {
                            hint = Some(format!(
                                "{} · {}",
                                profiles.name(&key, &p.name),
                                person_label(p)
                            ));
                        }
                        x += 17.;
                    }
                    shown += 1;
                }
            }
        }
        if shown > 3 {
            let at = pos2(x + 1., y);
            painter.circle_filled(at, 11., s.field);
            painter.circle_stroke(at, 10.5, Stroke::new(1_f32, s.border));
            for k in [-4., 0., 4.] {
                painter.circle_filled(at + vec2(k, 0.), 1.15, s.text);
            }
        }
        if shown == 0 {
            let tint = if status == Status::Read {
                s.accent
            } else {
                ink
            };
            draw(painter, pos2(x - 2., y), status, tint, progress.max(0.35));
        }
        let mut note = hint.unwrap_or(caption);
        if interactive && status != Status::Failed {
            note.push_str(if self.expanded == Some(r) {
                "\nKliknutím sbalíš přehled."
            } else {
                "\nKliknutím zobrazíš příjemce pod zprávou."
            });
        }
        let response = hit.on_hover_text(note);
        if response.clicked() {
            if status == Status::Failed && !self.live_only {
                self.retry = Some(r);
            } else {
                self.expanded = if self.expanded == Some(r) {
                    None
                } else {
                    Some(r)
                };
            }
            ui.ctx().request_repaint();
        }
    }
    pub fn retry(&mut self, session: Option<&Session>) -> bool {
        if let Some(r) = self.retry.take() {
            return session.is_some_and(|s| s.tx.try_send(Input::RetryPost(r)).is_ok());
        }
        true
    }
    pub fn spinner(&self, ui: &Ui, at: Pos2) {
        let Some(start) = self.sending else { return };
        let moving = ui.style().animation_time > 0.
            && motion::visible(ui, Rect::from_center_size(at, Vec2::splat(14.)));
        let offset = if moving {
            start.elapsed().as_secs_f32() * 5.
        } else {
            0.
        };
        let points = (0..=14)
            .map(|i| at + Vec2::angled(offset + i as f32 * 0.35) * 5.5)
            .collect();
        ui.painter()
            .add(Shape::line(points, Stroke::new(1.6_f32, swatch().accent)));
        if moving {
            ui.ctx().request_repaint_after(Duration::from_millis(32));
        }
    }
}
fn person_label(p: &Person) -> String {
    if p.read {
        p.at.map_or_else(
            || "Přečteno".into(),
            |t| format!("Přečteno · {}", bubbles::local_time(t).1),
        )
    } else if p.delivered {
        "Doručeno".into()
    } else {
        "Bez potvrzení".into()
    }
}
pub(super) struct Profiles<'a> {
    pub names: &'a crate::net::archive::names::Names,
    pub cache: &'a mut portraits::Cache,
}
impl Profiles<'_> {
    fn name<'a>(&'a self, key: &Hash, fallback: &'a str) -> &'a str {
        self.names.get(key).unwrap_or(fallback)
    }
    fn face(&mut self, ui: &Ui, at: Pos2, key: Hash, user: &Person, progress: f32) {
        let s = swatch();
        let p = ui.painter();
        let edge = if user.read {
            s.sub.lerp_to_gamma(s.accent, progress)
        } else {
            s.sub
        };
        let radius = 8.6 + progress * 0.9;
        let id = u32::from_be_bytes(key[..4].try_into().unwrap());
        p.circle_filled(at, radius + 1.6, s.bg);
        if !self
            .cache
            .round(ui, at, radius * 2. - 1., self.names.avatar(&key))
        {
            let c = color(id);
            let name = self.name(&key, &user.name);
            let initial = name
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            p.circle_filled(
                at,
                radius - 0.8,
                s.bg.lerp_to_gamma(c, if user.delivered { 0.36 } else { 0.15 }),
            );
            center(
                p,
                at,
                &initial,
                11.5,
                if user.delivered { s.text } else { s.sub },
            );
        }
        p.circle_stroke(
            at,
            radius,
            Stroke::new(
                if user.read { 1.4_f32 } else { 0.9_f32 },
                if user.delivered { edge } else { s.border },
            ),
        );
        if user.read {
            let mark = at + vec2(6.5, 6.5);
            p.circle_filled(mark, 5., s.bg);
            p.circle_filled(mark, 4.2, s.accent);
            p.add(Shape::line(
                vec![
                    mark + vec2(-2.2, 0.),
                    mark + vec2(-0.7, 1.5),
                    mark + vec2(2.2, -1.7),
                ],
                Stroke::new(1.25_f32, s.ink),
            ));
        }
    }
}
fn draw(p: &Painter, at: Pos2, status: Status, c: Color32, t: f32) {
    let stroke = Stroke::new(1.45_f32, c);
    let line = |a: Vec2, b: Vec2| {
        p.line_segment([at + a, at + b], stroke);
    };
    let check = |dx: f32, f: f32| {
        let a = at + vec2(dx - 5., 0.);
        let b = at + vec2(dx - 2., 3.);
        let end = at + vec2(dx + 4., -4.);
        if f > 0. {
            p.line_segment([a, a.lerp(b, (f * 3.).min(1.))], stroke);
        }
        if f > 0.33 {
            p.line_segment([b, b.lerp(end, ((f - 0.33) * 1.5).min(1.))], stroke);
        }
    };
    match status {
        Status::Unknown => {
            p.circle_stroke(at, 5.5, stroke);
            p.circle_filled(at + vec2(0., -2.5), 0.9, c);
            line(vec2(0., -0.5), vec2(0., 3.));
        }
        Status::Waiting => {
            p.circle_stroke(at, 6., stroke);
            line(vec2(0., -3.5), Vec2::ZERO);
            line(Vec2::ZERO, vec2(3., 1.5));
        }
        Status::Sent => check(0., t),
        Status::Delivered => {
            check(-3., 1.);
            check(2., t);
        }
        Status::Read => {
            p.circle_filled(at, 6.8, c);
            p.add(Shape::line(
                vec![
                    at + vec2(-3.8, 0.),
                    at + vec2(-1., 2.8),
                    at + vec2(3.6, -2.8),
                ],
                Stroke::new(1.5_f32, swatch().ink),
            ));
        }
        Status::Failed => {
            p.circle_stroke(at, 6., Stroke::new(1.5_f32, ROSE));
            p.text(
                at,
                Align2::CENTER_CENTER,
                "!",
                FontId::proportional(12.),
                ROSE,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rev(n: u8) -> Revision {
        Revision {
            stamp: 7,
            id: [1; 32],
            payload: [n; 32],
        }
    }
    #[test]
    fn receipts_faces_move_only_on_confirmed_rows() {
        let mut d = Delivery::default();
        let a = rev(1);
        let b = Revision {
            stamp: 8,
            id: [2; 32],
            ..rev(2)
        };
        let ack = |revision, read| {
            Event::Confirmed(
                ([9; 32], "K".into()),
                vec![Receipt {
                    revision,
                    read,
                    at: None,
                }],
            )
        };
        d.event(ack(a, true));
        d.event(ack(b, false));
        assert_eq!((d.count(a), d.count(b)), (1, 1));
        d.event(ack(b, true));
        d.event(ack(a, true));
        assert_eq!((d.count(a), d.count(b)), (0, 1));
        assert_eq!(d.states[&a].status(), Status::Read);
        assert_eq!(d.states[&b].status(), Status::Read);
    }
    #[test]
    fn privacy_defaults_public_invisible_and_no_read_time() {
        let d = Privacy::default();
        assert!(d.delivered && !d.read && !d.time && !d.public);
        assert!(!d.effective(true, false).delivered);
        let all = Privacy {
            read: true,
            time: true,
            public: true,
            ..d
        };
        assert!(!all.effective(false, true).read);
        assert!(all.effective(true, false).time);
        assert!(!Privacy { read: false, ..all }.effective(false, false).time);
    }
    #[test]
    fn focus_and_continuous_visibility_required() {
        let mut d = Delivery::default();
        let k = rev(2);
        assert!(!d.dwelled(k, 1, 0.));
        d.active = true;
        for i in 2..6 {
            assert!(!d.dwelled(k, i, i as f64 / 10.));
        }
        for i in 8..17 {
            assert!(!d.dwelled(k, i, i as f64 / 10.));
        }
        assert!(d.dwelled(k, 17, 1.7));
        assert!(!d.dwelled(k, 18, 1.8));
        assert!(!d.dwelled(rev(3), 19, 1.9));
    }
    #[test]
    fn frozen_targets_edits_duplicate_and_out_of_order() {
        let mut d = Delivery::default();
        let k = rev(1);
        d.event(Event::Dispatch {
            revision: k,
            targets: vec![([2; 32], "A".into()), ([3; 32], "B".into())],
            queued: true,
            failed: false,
        });
        let ack = |key, read| {
            Event::Confirmed(
                ([key; 32], "Alias".into()),
                vec![Receipt {
                    revision: k,
                    read,
                    at: None,
                }],
            )
        };
        d.event(ack(4, true));
        assert_eq!(d.states[&k].totals(), (0, 0, 2));
        d.event(ack(2, true));
        d.event(ack(2, false));
        d.event(ack(2, true));
        d.event(ack(3, false));
        assert_eq!(d.states[&k].totals(), (1, 2, 2));
        assert_eq!(d.states[&k].status(), Status::Read);
        assert_eq!(d.state(rev(2)).status(), Status::Waiting);
    }
}
