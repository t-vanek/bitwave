use super::*;
use crate::metrics::Counters;
use std::sync::atomic::Ordering;

#[derive(Default)]
pub(super) struct View {
    pub hidden: bool,
    pub fullscreen: bool,
    pub(super) hdr: Option<crate::av1::HdrWindow>,
    tried_hdr: bool,
    last: Option<(Instant, Counters)>,
    fps: f32,
    mbps: f32,
}

impl BitWave {
    pub(super) fn poll_preview(&mut self) {
        if let Some(share) = &self.sharing {
            share
                .video
                .preview_enabled
                .store(!self.view.hidden, Ordering::Relaxed);
            let image = share.video.preview.lock().unwrap().take();
            if let Some(image) = image
                && !self.view.hidden
            {
                crate::av1::Texture::show(&mut self.texture, &image);
            }
        }
    }

    pub(super) fn telemetry(&mut self, ui: &mut Ui, r: Rect, mine: bool) {
        let Some(session) = &self.session else { return };
        let m = session.metrics.snapshot();
        let now = Instant::now();
        let (last, old) = self.view.last.get_or_insert((now, m));
        let dt = now.duration_since(*last).as_secs_f32();
        if dt >= 1. {
            self.view.fps = m.frames.saturating_sub(old.frames) as f32 / dt;
            self.view.mbps = m.bytes.saturating_sub(old.bytes) as f32 * 8. / 1_000_000. / dt;
            *last = now;
            *old = m;
        }
        let latency = m.link.rtt_ms.map_or("—".into(), |v| format!("{v} ms"));
        let loss = m.link.loss.map_or("—".into(), |v| format!("{v:.1} %"));
        let mode = if mine { "Výstup" } else { "Příjem" };
        let label = if m.size.0 == 0 {
            "Čekám na video…".to_string()
        } else {
            format!(
                "{mode}  {} × {}   ·   {:.1} FPS   ·   {:.2} Mb/s   ·   RTT {latency}   ·   Ztráty {loss}",
                m.size.0, m.size.1, self.view.fps, self.view.mbps
            )
        };
        let details = if mine {
            format!("{}   ·   Cíl {:.1} Mb/s", m.scale, m.target as f32 / 1000.)
        } else {
            format!("Dekodér {}", m.scale)
        };
        let p = ui.painter().with_clip_rect(r);
        let summary = if m.size.0 == 0 {
            label.clone()
        } else {
            format!(
                "{} × {}  ·  {:.0} FPS  ·  {:.1} Mb/s",
                m.size.0, m.size.1, self.view.fps, self.view.mbps
            )
        };
        text(&p, r.left(), r.center().y, &summary, 13., SUB);
        if m.size.0 > 0 {
            let info = "Podrobnosti";
            p.text(
                r.right_center(),
                Align2::RIGHT_CENTER,
                info,
                FontId::proportional(13.),
                MINT,
            );
        }
        let [pack, read, upload, display, preview, present, _, _, busy] = crate::av1::timings();
        let gpu = if mine {
            format!("GPU · převod {pack} µs · stažení AV1 {read} µs · náhled {preview} µs")
        } else {
            format!("GPU · nahrání AV1 {upload} µs · převod {display} µs · HDR {present} µs")
        };
        ui.allocate_rect(r,Sense::hover()).on_hover_text(format!("{label}\n{details}\n{gpu}\nFronta GPU {}/{} · zpracování {:.2} ms · obsazeno {busy}× od spuštění\nVynecháno ve frontách nebo při dekódování {}\nFPS a tok videa za poslední interval. RTT je doba odezvy spojení.\nU více spojení se ukazuje nejvyšší RTT a nejvyšší podíl ztracených odchozích paketů QUIC.",m.in_flight,m.limit,m.latency_us as f32/1000.,m.skipped));
    }

    pub(super) fn detached(&mut self, ctx: &Context) {
        if !self.view.fullscreen || self.texture.is_none() {
            self.view.fullscreen = false;
            self.view.hdr = None;
            self.view.tried_hdr = false;
            return;
        }
        let Some(texture) = self.texture.as_ref() else {
            self.view.fullscreen = false;
            return;
        };
        if texture.color != crate::video::Color::Hdr10 {
            self.view.hdr = None;
            self.view.tried_hdr = false;
        } else if !self.view.tried_hdr {
            self.view.tried_hdr = true;
            self.view.hdr = crate::av1::HdrWindow::open(texture);
        }
        if let Some(window) = &self.view.hdr {
            match window.present(texture) {
                2 => {
                    // A nonblocking Present can miss a vblank. Retry even if
                    // the source is now static and no new frame will wake us.
                    ctx.request_repaint_after(std::time::Duration::from_millis(4));
                    return;
                }
                1 => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    return;
                }
                0 => {
                    self.view.fullscreen = false;
                    self.view.hdr = None;
                    self.view.tried_hdr = false;
                    return;
                }
                status => {
                    self.view.hdr = None;
                    // Reopen on resolution changes. On a presentation error use SDR.
                    self.view.tried_hdr = status != -1;
                    ctx.request_repaint();
                    return;
                }
            }
        }
        let mut close = false;
        ctx.show_viewport_immediate(
            ViewportId::from_hash_of("ozvena-theater"),
            ViewportBuilder::default()
                .with_title("BitWave · Sdílená obrazovka")
                .with_fullscreen(true)
                .with_active(true),
            |child, _| {
                close = child.input(|i| {
                    i.viewport().close_requested()
                        || i.key_pressed(Key::Escape)
                        || i.key_pressed(Key::F11)
                        || i.pointer.primary_clicked()
                            && i.pointer.button_double_clicked(PointerButton::Primary)
                });
                CentralPanel::default()
                    .frame(Frame::NONE.fill(Color32::BLACK))
                    .show(child, |ui| {
                        draw_frame(ui.painter(), ui.max_rect(), texture);
                        let top = ui.max_rect().top();
                        if child.input(|i| i.pointer.hover_pos().is_some_and(|p| p.y < top + 76.)) {
                            if texture.color == crate::video::Color::Hdr10 {
                                text(
                                    ui.painter(),
                                    ui.max_rect().left() + 18.,
                                    top + 30.,
                                    "HDR převedeno do SDR",
                                    15.,
                                    MINT,
                                );
                            }
                            close |= button(
                                ui,
                                rect(ui.max_rect().right() - 180., top + 14., 164., 36.),
                                "Zavřít okno · Esc",
                                None,
                                FIELD,
                                TEXT,
                            );
                        }
                    });
            },
        );
        if close {
            self.view.fullscreen = false;
        }
    }
}

pub(super) fn draw_frame(p: &Painter, area: Rect, t: &crate::av1::Texture) {
    let s = t.size_vec2();
    let fit = s * (area.width() / s.x).min(area.height() / s.y);
    p.image(
        t.id(),
        Rect::from_center_size(area.center(), fit),
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        Color32::WHITE,
    );
}
