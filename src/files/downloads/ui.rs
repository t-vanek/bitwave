use super::*;
use crate::{
    design::{self, AMBER, ROSE, button, center, fit_text, rect, swatch},
    files::size,
};
use eframe::egui::{Rect, ScrollArea, Sense, Ui, UiBuilder, vec2};

enum Action {
    Pause,
    Resume,
    Remove,
    Changed,
}

impl Downloads {
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn receiving_now(&self) -> bool {
        self.entries
            .iter()
            .any(|e| matches!(&e.state,State::Live(job) if !job.paused()))
    }
    pub(crate) fn pending_count(&self) -> usize {
        self.entries.iter().filter(|e| e.pending()).count()
    }

    pub(crate) fn summary(&self) -> String {
        let mut active = 0;
        let mut waiting = 0;
        let mut paused = 0;
        for e in self.entries.iter().filter(|e| e.pending()) {
            if e.record.paused {
                paused += 1;
            } else if matches!(e.state, State::Live(_)) {
                active += 1;
            } else {
                waiting += 1;
            }
        }
        format!(
            "Stahování {active}/{PARALLEL}   ·   Ve frontě {waiting}   ·   Pozastaveno {paused}"
        )
    }

    pub(crate) fn bar(&mut self, ui: &mut Ui, r: Rect) {
        self.selected_row(ui, r, false);
    }

    pub(crate) fn preview(&mut self, ui: &mut Ui, width: f32) {
        let (r, _) = ui.allocate_exact_size(vec2(width, 86.), Sense::hover());
        self.selected_row(ui, r, true);
    }

    fn selected_row(&mut self, ui: &mut Ui, mut r: Rect, detailed: bool) {
        if !self.warning.is_empty() {
            fit_text(
                ui.painter(),
                r.with_max_x(r.right() - 122.),
                &self.warning,
                13.,
                ROSE,
            );
            if button(
                ui,
                rect(r.right() - 116., r.center().y - 16., 116., 32.),
                "Zkusit znovu",
                None,
                swatch().input,
                swatch().text,
            ) {
                if self.load_failed {
                    if let Some((scope, owner, persistent)) = self.binding.take() {
                        self.bind(scope, owner, persistent);
                    }
                } else {
                    let _ = self.persist();
                }
            }
            return;
        }
        let count = self.entries.len();
        if count == 0 {
            return;
        }
        self.focus = self.focus.min(count - 1);
        if count > 1 {
            let at = r.right_center();
            let x = at.x - 112.;
            if button(
                ui,
                rect(x, at.y - 16., 30., 32.),
                "‹",
                None,
                swatch().input,
                swatch().text,
            ) {
                self.focus = (self.focus + count - 1) % count;
            }
            if button(
                ui,
                rect(at.x - 30., at.y - 16., 30., 32.),
                "›",
                None,
                swatch().input,
                swatch().text,
            ) {
                self.focus = (self.focus + 1) % count;
            }
            center(
                ui.painter(),
                at - vec2(56., 0.),
                &format!("{}/{}", self.focus + 1, count),
                12.,
                swatch().sub,
            );
            r.set_right(x - 6.);
        }
        let i = self.focus;
        if let Some(action) = self.entries[i].draw(ui, r, detailed, self.online, i) {
            self.act(i, action);
            ui.ctx().request_repaint();
        }
    }

    pub(crate) fn list(&mut self, ui: &mut Ui, width: f32) {
        self.header(ui, width, None);
        ScrollArea::vertical()
            .id_salt("download-list")
            .max_height((ui.ctx().content_rect().height() - 224.).clamp(140., 530.))
            .auto_shrink([false, true])
            .show(ui, |ui| self.rows(ui, width - 16.));
    }

    // The global view owns the scrollbar and supplies a separate UI id per
    // source. Render the original queue so actions always reach its owner.
    pub(crate) fn group(&mut self, ui: &mut Ui, width: f32, title: &str) {
        if self.is_empty() {
            return;
        }
        self.header(ui, width, Some(title));
        self.rows(ui, width);
    }

    fn header(&mut self, ui: &mut Ui, width: f32, title: Option<&str>) {
        let height = if title.is_some() { 46. } else { 34. };
        let (header, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let finished = self.entries.iter().any(|e| !e.pending());
        let retry = title.is_some()
            && self
                .entries
                .iter()
                .any(|e| !e.record.paused && matches!(e.state, State::Retry(..)));
        let mut right = header.right();
        let top = header.center().y - 16.;
        if finished {
            right -= 166.;
            if button(
                ui,
                rect(right, top, 166., 32.),
                "Skrýt dokončené",
                None,
                swatch().input,
                swatch().text,
            ) {
                self.entries.retain(Entry::pending);
                ui.ctx().request_repaint();
            }
            right -= 6.;
        }
        if retry {
            right -= 96.;
            if button(
                ui,
                rect(right, top, 96., 32.),
                "Obnovit",
                None,
                swatch().input,
                swatch().text,
            ) {
                self.retry_waiting();
                ui.ctx().request_repaint();
            }
            right -= 6.;
        }
        let mut label = header.with_max_x(right);
        if let Some(title) = title {
            let name = label.with_max_y(header.top() + 24.);
            fit_text(ui.painter(), name, title, 16., swatch().text);
            ui.interact(name, ui.id().with("queue-title"), Sense::hover())
                .on_hover_text(title);
            label.set_top(name.bottom());
        }
        fit_text(
            ui.painter(),
            label,
            &self.summary(),
            if title.is_some() { 13. } else { 14. },
            if title.is_some() {
                swatch().sub
            } else {
                swatch().accent
            },
        );
        if !self.warning.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(width, 44.), Sense::hover());
            self.selected_row(ui, r, false);
        }
    }

    fn rows(&mut self, ui: &mut Ui, width: f32) {
        let mut clicked = None;
        for (i, e) in self.entries.iter_mut().enumerate() {
            let (r, _) = ui.allocate_exact_size(vec2(width, 86.), Sense::hover());
            if ui.is_rect_visible(r)
                && let Some(action) = e.draw(ui, r, true, self.online, i)
            {
                clicked = Some((i, action));
            }
        }
        if let Some((i, action)) = clicked {
            self.act(i, action);
            ui.ctx().request_repaint();
        }
    }

    fn act(&mut self, i: usize, action: Action) {
        let id = self.entries[i].record.id;
        self.focus = i;
        match action {
            Action::Pause => self.pause(id),
            Action::Resume => self.resume(id),
            Action::Remove => self.cancel(id),
            Action::Changed => {
                let _ = self.persist();
            }
        }
    }
}

impl Entry {
    fn draw(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        detailed: bool,
        online: bool,
        index: usize,
    ) -> Option<Action> {
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("download", self.record.id, detailed))
                .max_rect(r),
        );
        child.set_clip_rect(r.intersect(ui.clip_rect()));
        let ui = &mut child;
        if let State::Live(job) | State::Done(job) = &mut self.state {
            let keep = if detailed {
                job.overview_ui(ui)
            } else {
                job.ui(ui)
            };
            if !keep || (job.active() && job.canceled()) {
                return Some(Action::Remove);
            }
            if job.active() || job.retryable() {
                let paused = job.paused_or_requested();
                if self.record.paused != paused {
                    self.record.paused = paused;
                    return Some(Action::Changed);
                }
            }
            return None;
        }
        design::panel(ui.painter(), r, 10, swatch().card, swatch().border);
        let done = !self.pending();
        let narrow = r.width() < 435.;
        let end = if narrow { 58. } else { 82. };
        let cancel = rect(r.right() - end - 6., r.center().y - 16., end, 32.);
        if button(
            ui,
            cancel,
            if done { "Zavřít" } else { "Zrušit" },
            None,
            swatch().input,
            if done { swatch().text } else { ROSE },
        ) {
            return Some(Action::Remove);
        }
        let mut right = cancel.left() - 6.;
        let mut hint = self.record.path.display().to_string();
        let (label, color) = match &self.state {
            State::Error(e) => (e.clone(), ROSE),
            _ if self.record.paused => ("Pozastaveno".into(), AMBER),
            _ if !online => ("Čekám na připojení…".into(), swatch().sub),
            State::Retry(at, why) => {
                let secs = at.saturating_duration_since(Instant::now()).as_secs() + 1;
                hint.push_str(&format!("\n{why}"));
                (format!("Čekám na zdroj · další pokus za {secs} s"), AMBER)
            }
            _ => (format!("Ve frontě · položka {}", index + 1), swatch().sub),
        };
        if !done {
            let paused = self.record.paused;
            let w = if narrow { 92. } else { 112. };
            if button(
                ui,
                rect(right - w, cancel.top(), w, 32.),
                if paused { "Pokračovat" } else { "Pozastavit" },
                None,
                swatch().selected,
                swatch().accent,
            ) {
                return Some(if paused {
                    Action::Resume
                } else {
                    Action::Pause
                });
            }
            right -= w + 6.;
        }
        let info = r.with_min_x(r.left() + 10.).with_max_x(right - 4.);
        let y = info.center().y;
        let line = |offset| rect(info.left(), y + offset, info.width(), 20.);
        let name = &self.record.meta.name;
        let total = size(self.record.meta.size);
        let bytes = if self.verified > 0 {
            format!("{} / {total}", size(self.verified))
        } else {
            total
        };
        fit_text(
            ui.painter(),
            line(if detailed { -32. } else { -20. }),
            name,
            14.,
            swatch().text,
        );
        fit_text(
            ui.painter(),
            line(if detailed { -10. } else { 0. }),
            &label,
            13.,
            color,
        );
        if detailed {
            fit_text(ui.painter(), line(12.), &bytes, 13., swatch().sub);
        }
        ui.interact(info, ui.id().with("hint"), Sense::hover())
            .on_hover_text(format!("{name}\n{label} · {bytes}\n{hint}"));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{CentralPanel, Event, Frame, Modifiers, PointerButton, RawInput, Shape};

    fn entry(id: u8) -> Entry {
        Entry::new(Record {
            id: [id; 32],
            path: "Soubor.png".into(),
            paused: false,
            meta: Meta {
                name: "Soubor.png".into(),
                size: 12,
                validity: Default::default(),
                hash: [1; 32],
                token: [2; 32],
                root: [3; 32],
            },
        })
    }

    #[test]
    fn grouped_queues_route_actions_to_the_selected_source() {
        let mut queues = [Downloads::default(), Downloads::default()];
        for queue in &mut queues {
            queue.entries.push(entry(1));
        }
        let ctx = Context::default();
        let mut frame = |events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 860., 590.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        for (id, queue) in queues.iter_mut().enumerate() {
                            ui.push_id(id, |ui| queue.group(ui, 752., "Místnost · Hry"));
                        }
                    });
                },
            )
        };
        let at = frame(vec![])
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) if t.galley.text() == "Pozastavit" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .nth(1)
            .expect("pause button in the second queue");
        frame(vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            frame(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        assert!(!queues[0].entries[0].record.paused);
        assert!(queues[1].entries[0].record.paused);
        let mut failed = entry(2);
        failed.state = State::Error("Chyba".into());
        queues[1].entries.push(failed);
        assert_eq!(queues[1].pending_count(), 1);
    }
}
