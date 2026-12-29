//! The chat bar and the shared files dialog control the same transfer.
use super::*;
use crate::design::{self, AMBER, Icon, ROSE, fit_text, rect, swatch};
use eframe::egui::{Rect, Sense, Shape, Stroke, Ui, WidgetInfo, WidgetType, vec2};

impl Job {
    // Rooms and private chats reserve a 44-point row for the transfer.
    pub(crate) fn ui(&mut self, ui: &mut Ui) -> bool {
        self.draw_transfer(ui, false)
    }

    pub(crate) fn overview_ui(&mut self, ui: &mut Ui) -> bool {
        self.draw_transfer(ui, true)
    }

    // Only the explicit close button dismisses the result, including errors.
    fn draw_transfer(&self, ui: &mut Ui, detailed: bool) -> bool {
        let r = ui.max_rect();
        let p = ui.painter();
        design::panel(p, r, 10, swatch().card, swatch().border);
        let outcome = self.state.outcome.get();
        let active = outcome.is_none();
        let canceling = self.state.cancel.load(Ordering::Acquire);
        let paused = self.paused();
        let pausing = self.pausing();
        let verifying = self.verifying();
        let done = self.state.bytes.load(Ordering::Relaxed).min(self.total);
        let bytes = || format!("{} / {}", size(done), size(self.total));
        let (status, color) = match outcome {
            Some(Ok(message)) => (message.clone(), swatch().accent),
            Some(Err(message)) => (message.clone(), if canceling { swatch().sub } else { ROSE }),
            None if canceling => ("Ruším přenos…".into(), swatch().sub),
            None if paused => (format!("Pozastaveno · {}", bytes()), AMBER),
            None if pausing => ("Pozastavuji…".into(), AMBER),
            None if verifying => (format!("Ověřuji uložené bloky · {}", bytes()), swatch().sub),
            None if !self.uploading && done == self.total => {
                (format!("Dokončuji · {}", bytes()), swatch().sub)
            }
            None => (self.progress_label(done), swatch().sub),
        };
        let rate = (active
            && !self.uploading
            && !canceling
            && !paused
            && !pausing
            && !verifying
            && done < self.total)
            .then(|| self.rate_label());

        let narrow = !detailed && active && !self.uploading && r.width() < 540.;
        let action_w = if narrow { 34. } else { 82. };
        let action = rect(r.right() - action_w - 6., r.center().y - 16., action_w, 32.);
        let pause_w = if narrow { 34. } else { 112. };
        let pause = rect(
            action.left() - pause_w - 6.,
            action.top(),
            pause_w,
            action.height(),
        );
        let left = r.left() + 12.;
        let end = if active && !self.uploading {
            pause.left()
        } else {
            action.left()
        };
        let width = (end - left - 10.).max(1.);
        let top = r.top()
            + if !detailed {
                2.
            } else if rate.is_some() {
                6.
            } else {
                17.
            };
        let title = rect(left, top, width, 20.);
        let detail = rect(left, top + if detailed { 23. } else { 19. }, width, 18.);
        let mut hint = format!("{}\n{status}", self.name);
        let completed = matches!(outcome, Some(Ok(_)));
        let name = if active || (completed && detailed) {
            let percent = if completed {
                100
            } else {
                done.saturating_mul(100)
                    .checked_div(self.total)
                    .unwrap_or_default()
            };
            let percent = format!("{percent} %");
            let area = title.with_min_x(title.right() - 48.);
            fit_text(
                p,
                area,
                &percent,
                14.,
                if paused { AMBER } else { swatch().accent },
            );
            title.with_max_x(area.left() - 6.)
        } else {
            title
        };
        fit_text(
            p,
            name,
            &self.name,
            if detailed { 16. } else { 14. },
            swatch().text,
        );
        if let Some(rate) = &rate {
            hint.push('\n');
            hint.push_str(rate);
            if detailed {
                fit_text(p, detail, &status, 13., color);
                fit_text(
                    p,
                    detail.translate(vec2(0., 19.)),
                    rate,
                    13.,
                    swatch().accent,
                );
            } else {
                // In the narrow chat bar the tooltip retains the full source count
                // and byte totals even if the second line has to be truncated.
                fit_text(
                    p,
                    detail,
                    &format!("{rate} · {}", bytes()),
                    12.,
                    swatch().sub,
                );
            }
        } else {
            fit_text(p, detail, &status, if detailed { 13. } else { 12. }, color);
        }
        let info = rect(left, r.top(), width, r.height());
        ui.interact(info, ui.id().with("file-progress"), Sense::hover())
            .on_hover_text(hint);
        if !active {
            return !design::button(ui, action, "Zavřít", None, swatch().input, swatch().text);
        }
        ui.ctx()
            .request_repaint_after(Duration::from_millis(if paused { 500 } else { 100 }));
        let track = if detailed {
            rect(left, r.bottom() - 13., width, 5.)
        } else {
            rect(left, r.bottom() - 4., width, 2.)
        };
        p.rect_filled(track, 2, swatch().border);
        if done > 0 {
            let ratio = done as f32 / self.total as f32;
            p.rect_filled(
                track.with_max_x(left + width * ratio),
                2,
                if paused { AMBER } else { swatch().accent },
            );
        }
        if canceling {
            return true;
        }
        if !self.uploading
            && !pausing
            && (paused || self.can_pause())
            && pause_button(ui, pause, narrow, paused)
        {
            if paused {
                self.resume();
            } else {
                self.pause();
            }
        }
        let cancel = if narrow {
            design::icon_button(
                ui,
                action,
                Icon::Close,
                "Zrušit stahování",
                swatch().input,
                ROSE,
            )
        } else {
            design::button(
                ui,
                action,
                "Zrušit",
                None,
                swatch().input,
                if self.uploading { swatch().text } else { ROSE },
            )
        };
        if cancel {
            self.cancel();
        }
        true
    }
}

fn pause_button(ui: &mut Ui, r: Rect, narrow: bool, paused: bool) -> bool {
    let label = if paused { "Pokračovat" } else { "Pozastavit" };
    if !narrow {
        return design::button(ui, r, label, None, swatch().selected, swatch().accent);
    }
    let response = design::button_response(ui, r, "", None, swatch().selected, swatch().accent);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let p = ui.painter();
    let at = r.center();
    if paused {
        p.add(Shape::convex_polygon(
            vec![at + vec2(-4., -7.), at + vec2(7., 0.), at + vec2(-4., 7.)],
            swatch().accent,
            Stroke::NONE,
        ));
    } else {
        for x in [-5., 2.] {
            p.rect_filled(rect(at.x + x, at.y - 6., 3., 12.), 1, swatch().accent);
        }
    }
    response.on_hover_text(label).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{
        CentralPanel, Context, Event, Modifiers, PointerButton, RawInput, UiBuilder,
    };

    #[test]
    fn file_progress_pause_controls_work_in_chat_and_overview() {
        for (width, height, detailed) in [(320., 44., false), (548., 44., false), (744., 86., true)]
        {
            let (mut job, work) = Job::pair("dokument.zip".into(), 100, false);
            work.progress(25);
            let area = rect(20., 20., width, height);
            let at = area.right_center() - vec2(if width < 540. { 63. } else { 150. }, 0.);
            let ctx = Context::default();
            for resume in [false, true] {
                if resume {
                    // Acknowledge the first click without starting a network worker.
                    assert!(job.pausing());
                    job.state.phase.store(PAUSED, Ordering::Release);
                }
                for pressed in [None, Some(true), Some(false)] {
                    let mut events = vec![Event::PointerMoved(at)];
                    if let Some(pressed) = pressed {
                        events.push(Event::PointerButton {
                            pos: at,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        });
                    }
                    let output = ctx.run(
                        RawInput {
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default().show(ctx, |ui| {
                                let mut row = ui.new_child(UiBuilder::new().max_rect(area));
                                assert!(if detailed {
                                    job.overview_ui(&mut row)
                                } else {
                                    job.ui(&mut row)
                                });
                            });
                        },
                    );
                    let shown = |label: &str| {
                        output
                            .shapes
                            .iter()
                            .any(|e| matches!(&e.shape, Shape::Text(t) if t.galley.text() == label))
                    };
                    assert!(shown("25 %"));
                    if width >= 540. {
                        assert!(
                            shown(if resume { "Pokračovat" } else { "Pozastavit" })
                                && shown("Zrušit")
                        );
                    }
                }
            }
            assert!(!job.pausing() && !job.paused());
            assert!(!job.state.cancel.load(Ordering::Acquire));
        }
    }
}
