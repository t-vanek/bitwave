//! A single scrollable view of the existing per-room and direct message queues.
//! Borrow the original queues to keep ownership, retries and persistence intact.
use super::*;
use crate::files::Downloads;

impl BitWave {
    pub(super) fn pending_downloads(&self) -> usize {
        self.media.downloads.pending_count()
            + self
                .hub
                .backgrounds()
                .map(|(_, queue)| queue.pending_count())
                .sum::<usize>()
            + self.social.pending_downloads()
    }

    pub(super) fn open_downloads(&mut self) {
        if !self.media_locked() {
            self.downloads_open = true;
        }
    }

    pub(super) fn downloads_dialog(&mut self, ctx: &Context) {
        if !self.downloads_open {
            return;
        }
        let modal = Self::dialog("download-center").show(ctx, |ui| {
            Self::dialog_style(ui);
            let width = (ctx.content_rect().width() - 88.).min(860.);
            ui.set_width(width);
            let close = header(ui, width, self.pending_downloads());
            ui.add_space(4.);
            ScrollArea::vertical()
                .id_salt("all-downloads")
                .max_height((ctx.content_rect().height() - 162.).clamp(150., 600.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let start = ui.cursor().top();
                    let width = width - 16.;
                    let queues =
                        std::iter::once((self.find.title.as_str(), &mut self.media.downloads))
                            .chain(self.hub.background_downloads());
                    for (i, (title, queue)) in queues.enumerate() {
                        if queue.is_empty() {
                            continue;
                        }
                        ui.push_id(("room-downloads", i), |ui| {
                            room_group(ui, width, title, queue)
                        });
                    }
                    self.social.download_groups(ui, width);
                    // A finished transfer or a load warning is still a visible queue
                    // even though it doesn't contribute to the pending badge.
                    if ui.cursor().top() == start {
                        empty(ui, width);
                    }
                });
            close
        });
        if modal.inner || modal.should_close() {
            self.downloads_open = false;
        }
    }
}

fn room_group(ui: &mut Ui, width: f32, title: &str, queue: &mut Downloads) {
    let title = if title.is_empty() {
        "Společný chat"
    } else {
        title
    };
    queue.group(ui, width, &format!("Místnost · {title}"));
}

fn header(ui: &mut Ui, width: f32, pending: usize) -> bool {
    let (head, _) = ui.allocate_exact_size(vec2(width, 44.), Sense::hover());
    let p = ui.painter();
    p.rect_filled(
        rect(head.left(), head.top() + 1., 42., 42.),
        radius(12),
        swatch().selected,
    );
    icon(
        p,
        head.left_center() + vec2(21., 0.),
        Icon::Download,
        swatch().accent,
    );
    let title = rect(head.left() + 55., head.top(), width - 106., 24.);
    fit_text(p, title, "Stahování", 20., swatch().text);
    let status = if pending == 0 {
        "Místnosti a soukromé zprávy".to_owned()
    } else {
        format!("Místnosti a soukromé zprávy   ·   Nedokončené přenosy {pending}")
    };
    fit_text(
        p,
        title.translate(vec2(0., 23.)),
        &status,
        13.,
        swatch().sub,
    );
    icon_button(
        ui,
        rect(head.right() - 38., head.top() + 3., 38., 38.),
        Icon::Close,
        "Zavřít stahování",
        swatch().field,
        swatch().sub,
    )
}

fn empty(ui: &mut Ui, width: f32) {
    let (area, _) = ui.allocate_exact_size(vec2(width, 144.), Sense::hover());
    let p = ui.painter();
    let at = area.center();
    icon(p, at - vec2(0., 34.), Icon::Folder, swatch().sub);
    center(p, at, "Fronta je prázdná", 17., swatch().text);
    center(
        p,
        at + vec2(0., 26.),
        "Až začneš stahovat soubor, tady uvidíš jeho průběh.",
        14.,
        swatch().sub,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_download_center_closes_and_respects_the_lock() {
        let ctx = Context::default();
        let mut app = BitWave::default();
        app.open_downloads();
        assert!(app.downloads_open);
        assert_eq!(app.pending_downloads(), 0);
        let frame = |app: &mut BitWave, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 860., 590.)),
                    events,
                    ..Default::default()
                },
                |ctx| app.downloads_dialog(ctx),
            )
        };
        frame(&mut app, vec![]);
        let out = frame(&mut app, vec![]);
        assert!(
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.text()=="Fronta je prázdná"))
        );
        frame(
            &mut app,
            vec![eframe::egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(!app.downloads_open);
        app.hub.silent_before_lock = Some(false);
        app.open_downloads();
        assert!(!app.downloads_open);
    }
}
