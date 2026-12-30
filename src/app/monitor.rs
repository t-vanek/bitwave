use super::*;
use crate::metrics::Counters;
use std::sync::atomic::Ordering;

pub(super) fn video_signal(m: Counters, reconnecting: bool) -> (usize, &'static str, &'static str) {
    if reconnecting {
        return (0, "Obnovuji spojení", "Počkej na obnovení spojení.");
    }
    if m.video_error {
        return (1, "Chyba videa", "Zkus nižší rozlišení nebo SDR 8 bitů.");
    }
    let (level, label) = panels::signal(m.link);
    if m.link.video_loss.is_some_and(|loss| loss >= 2.) {
        return (1, "Výpadky videa", "Sniž datový tok nebo rozlišení u zdroje.");
    }
    if level == 1 {
        return (1, label, "Omez další přenosy nebo zkus stabilnější připojení.");
    }
    if m.gpu_limited {
        return (2, "GPU pod zátěží", "Sniž rozlišení nebo snímkovou frekvenci.");
    }
    if m.link.busy || m.link.queue_delay || m.link.video_loss.is_some_and(|loss| loss >= 0.5) {
        return (2, "Přenos kolísá", "Při opakovaných výpadcích sniž datový tok.");
    }
    match level {
        0 => (level, label, "Na vyhodnocení spojení zatím chybí měření."),
        2 => (level, label, "Při výpadcích omez další síťový provoz."),
        _ => (level, label, "Spojení je stabilní. Plynulost videa ovlivňuje i výkon zařízení."),
    }
}

#[test]
fn video_signal_distinguishes_unknown_network_gpu_and_reconnect() {
    let mut m = Counters::default();
    assert_eq!(video_signal(m, false).0, 0);
    m.link.rtt_ms = Some(8);
    assert_eq!(video_signal(m, false).0, 0);
    m.link.loss = Some(0.);
    assert_eq!(video_signal(m, false).0, 4);
    m.gpu_limited = true;
    assert_eq!(video_signal(m, false).1, "GPU pod zátěží");
    m.link.video_loss = Some(3.);
    assert_eq!(video_signal(m, false).0, 1);
    assert_eq!(video_signal(m, true).0, 0);
}

#[derive(Default)]
pub(super) struct View {
    pub(super) viewer: viewer::Viewer,
    pub preview_fits: bool,
    pub fullscreen: bool,
    pub(super) hdr: Option<crate::av1::HdrWindow>,
    tried_hdr: bool,
    waiting_hdr: Option<Instant>,
    demand: Option<HdrDemand>,
    last: Option<(Instant, Counters)>,
    fps: f32,
    mbps: f32,
}

// Scoped to the fullscreen viewer. Leaving a tab, locking BitWave or
// losing a stream also drops the demand, including for a parked PiP room.
struct HdrDemand(std::sync::Weak<crate::metrics::Metrics>);
impl Drop for HdrDemand {
    fn drop(&mut self) {
        if let Some(m) = self.0.upgrade() {
            m.hdr_requested.store(false, Ordering::Release);
        }
    }
}
impl HdrDemand {
    fn acquire(m: &std::sync::Arc<crate::metrics::Metrics>, id: Peer) -> Self {
        m.hdr_requested.store(true, Ordering::Release);
        m.video.request_repair(id);
        Self(std::sync::Arc::downgrade(m))
    }
}
impl BitWave {
    pub(super) fn poll_preview(&mut self) {
        if let Some(share) = &self.sharing {
            let enabled = self.presenter_preview && self.view.preview_fits && !self.social.open;
            share.video.preview_enabled.store(enabled, Ordering::Relaxed);
            let image = share.video.preview.lock().unwrap().take();
            if enabled && let Some(image) = image {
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
        let mut details = if mine {
            if m.rate.target > 0 {
                format!(
                    "{}  ·  {}  ·  Cíl {:.1} / {:.1} Mb/s\n{}  ·  {}",
                    m.scale,
                    m.rate.mode.label(),
                    m.rate.target as f32 / 1000.,
                    m.rate.limit as f32 / 1000.,
                    m.rate.network,
                    m.rate.last_change
                )
            } else {
                format!("{}   ·   Cíl {:.1} Mb/s", m.scale, m.target as f32 / 1000.)
            }
        } else {
            format!("Dekodér {}", m.scale)
        };
        if !mine && let Some((delay, uncertainty)) = m.capture_to_ui {
            details.push_str(&format!(
                "\nZachycení → rozhraní ≈ {:.1} ms (± {:.1} ms)",
                delay as f64 / 1000.,
                uncertainty as f64 / 1000.
            ));
        }
        if mine && m.link.unsupported_video > 0 {
            details.push_str(&format!("\nBez podpory AV1 · {}", m.link.unsupported_video));
        } else if m.link.legacy_timing > 0 {
            details.push_str("\nStarší klient v místnosti omezuje měření zpoždění.");
        }
        let p = ui.painter().with_clip_rect(r);
        let summary = if m.size.0 == 0 {
            label.clone()
        } else {
            format!(
                "{} × {}  ·  {:.0} FPS  ·  {:.1} Mb/s",
                m.size.0, m.size.1, self.view.fps, self.view.mbps
            )
        };
        let viewer = self.watching() && !mine;
        let (level, state, advice) = video_signal(m, self.room.reconnecting);
        let c = swatch();
        let tint = match level {
            0 if viewer => Color32::LIGHT_GRAY,
            0 => c.sub,
            1 => c.danger,
            2 => AMBER,
            _ => c.accent,
        };
        panels::signal_bars(&p, r, level, tint);
        let content = r.with_min_x(r.left() + 29.);
        if viewer {
            let size = if m.size.1 == 2160 && m.size.0 == 3840 {
                "4K".to_owned()
            } else {
                format!("{}p", m.size.1)
            };
            let mut quality = if m.size.0 == 0 {
                "Výkon videa".to_owned()
            } else if self.view.fps > 0. {
                format!("{size}  ·  {:.0} FPS", self.view.fps)
            } else {
                size
            };
            if self
                .texture
                .as_ref()
                .is_some_and(|t| t.color == crate::video::Color::Hdr10)
            {
                quality.push_str("  ·  HDR → SDR");
            }
            fit_text(&p, content, &quality, 13., Color32::WHITE);
        } else {
            fit_text(&p, content.with_max_x(r.right() - 150.), &summary, 13., c.sub);
            if !mine || level > 2 {
                p.text(
                    r.right_center(),
                    Align2::RIGHT_CENTER,
                    state,
                    FontId::proportional(13.),
                    tint,
                );
            }
        }
        let [pack, read, upload, display, preview, present, _, _, busy] = crate::av1::timings();
        let gpu = if mine {
            format!("GPU · převod {pack} µs · stažení AV1 {read} µs · náhled {preview} µs")
        } else {
            format!("GPU · nahrání AV1 {upload} µs · převod {display} µs · HDR {present} µs")
        };
        let hit = ui.allocate_rect(r, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let hint = format!("Kvalita přenosu · {state}\n{advice}");
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &hint));
        let hit = hit.on_hover_text(hint);
        context_menu::surface(ui, Popup::menu(&hit), 334., |ui| {
            settings_ui::control_style(ui);
            ui.spacing_mut().item_spacing.y = 6.;
            ui.colored_label(tint, RichText::new(state).strong());
            ui.label(advice);
            ui.separator();
            ui.label(&label);
            if let Some(loss) = m.link.video_loss {
                ui.label(format!("Vynechané snímky u diváků  {loss:.2} %"));
            }
            settings_ui::hint(ui, "RTT a ztráty odchozích paketů ukazují nejvyšší hodnoty v místnosti. Pomlčka značí chybějící měření.");
            if m.size.0 > 0 {
                settings_ui::hint(ui, &details);
                settings_ui::hint(ui, &gpu);
                settings_ui::hint(ui, &format!(
                    "Fronta GPU {}/{} · {:.2} ms · obsazeno {busy}× od spuštění\nVynecháno ve frontách nebo při dekódování {}",
                    m.in_flight, m.limit, m.latency_us as f32 / 1000., m.skipped
                ));
            }
            ui.separator();
            if context_menu::item(ui, Icon::Performance, "Výkon videa") {
                ui.close();
                self.open_tab(Tab::Performance);
            }
        });
    }

    pub(super) fn detached(&mut self, ctx: &Context) {
        self.present_detached(ctx);
        if !self.view.fullscreen || (self.view.tried_hdr && self.view.hdr.is_none()) {
            self.view.demand = None;
            self.view.waiting_hdr = None;
        }
    }
    fn present_detached(&mut self, ctx: &Context) {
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
            self.view.demand = None;
            self.view.waiting_hdr = None;
        } else if !self.view.tried_hdr {
            if self.view.demand.is_none()
                && let (Some(s), Some(id)) = (&self.session, self.room.sharing)
                && self.me != Some(id)
            {
                self.view.demand = Some(HdrDemand::acquire(&s.metrics, id));
            }
            if texture.has_hdr() {
                self.view.hdr = crate::av1::HdrWindow::open(texture);
            } else if self.view.demand.is_some()
                && self
                    .view
                    .waiting_hdr
                    .get_or_insert_with(Instant::now)
                    .elapsed()
                    < Duration::from_millis(1500)
                && !ctx.input(|i| i.key_pressed(Key::Escape))
            {
                ctx.request_repaint_after(Duration::from_millis(20));
                return;
            } else if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.view.fullscreen = false;
                return;
            }
            self.view.tried_hdr = true;
        }
        if let Some(window) = &self.view.hdr {
            // The native HDR swap chain bypasses the egui theater. Keep its
            // controls in a separate non-activating topmost viewport.
            if self.recording().is_some() && !self.alerts.private && !self.alerts.hidden {
                ctx.show_viewport_immediate(
                    ViewportId::from_hash_of("hdr-recording"),
                    ViewportBuilder::default().with_title("BitWave · Záznam HDR")
                        .with_always_on_top().with_active(false).with_taskbar(false)
                        .with_resizable(false).with_decorations(false).with_inner_size([398., 44.]),
                    |child, _| {
                        CentralPanel::default().frame(Frame::NONE.fill(swatch().panel)).show(child, |ui| {
                            let drag = rect(0., 0., 32., 44.);
                            icon(ui.painter(), drag.center(), Icon::Wave, swatch().accent);
                            if ui.allocate_rect(drag, Sense::drag()).drag_started() {
                                child.send_viewport_cmd(ViewportCommand::StartDrag);
                            }
                            self.recording_row(ui, rect(34., 5., 356., 34.));
                        });
                    },
                );
            }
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
            ViewportId::from_hash_of("bitwave-theater"),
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
                        let show = child.input(|i| i.pointer.hover_pos().is_some_and(|p| p.y < top + 112.)
                            || i.key_pressed(Key::Tab)) || child.memory(|m| m.focused().is_some()) || Popup::is_any_open(child);
                        if self.recording().is_some() {
                            if show {
                                let area = ui.max_rect().shrink2(vec2(8., 0.));
                                let row = rect(area.left(), top + 60., area.width().min(468.), 42.);
                                ui.painter().rect_filled(row, 6, swatch().panel);
                                self.recording_row(ui, row.shrink(4.));
                            } else {
                                self.recording_badge(ui, ui.max_rect());
                            }
                        }
                        if show {
                            let mapped = texture.color == crate::video::Color::Hdr10;
                            if swatch().fluent {
                                close |= theater_controls(ui, mapped);
                                return;
                            }
                            if mapped {
                                text(
                                    ui.painter(),
                                    ui.max_rect().left() + 18.,
                                    top + 30.,
                                    "HDR převedeno do SDR",
                                    15.,
                                    swatch().accent,
                                );
                            }
                            close |= button(
                                ui,
                                rect(ui.max_rect().right() - 180., top + 14., 164., 36.),
                                "Zavřít okno · Esc",
                                None,
                                swatch().field,
                                swatch().text,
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

// Only shown near the top edge of the SDR viewer. Keep the stream visible
// without relying on the brightness or the colors of the current frame.
fn theater_controls(ui: &mut Ui, mapped: bool) -> bool {
    let c = swatch();
    let r = ui.max_rect();
    let bar = r.with_max_y(r.top() + 56.);
    let p = ui.painter();
    p.rect_filled(bar, 0, c.panel);
    p.hline(bar.x_range(), bar.bottom(), Stroke::new(1_f32, c.border));
    let y = bar.center().y;
    let compact = bar.width() < 410.;
    let close_width = if compact { 36. } else { 174. };
    let action = rect(bar.right() - close_width - 12., y - 18., close_width, 36.);
    let title = p.with_clip_rect(bar.with_max_x(action.left() - 8.));
    icon(&title, pos2(bar.left() + 26., y), Icon::Display, c.accent);
    text(
        &title,
        bar.left() + 48.,
        y,
        if mapped && compact {
            "HDR → SDR"
        } else if mapped {
            "HDR převedeno do SDR"
        } else {
            "Sdílená obrazovka"
        },
        15.,
        c.text,
    );
    if compact {
        icon_button(
            ui,
            action,
            Icon::Close,
            "Zavřít okno · Esc",
            c.field,
            c.text,
        )
    } else {
        button(
            ui,
            action,
            "Zavřít okno · Esc",
            Some(Icon::Close),
            c.field,
            c.text,
        )
    }
}

#[test]
fn fluent_theater_close_action_fits_both_widths() {
    activate(Appearance::default());
    for width in [224., 410., 1280.] {
        let ctx = Context::default();
        let at = pos2(width - 30., 28.);
        let mut closed = false;
        for pressed in [None, Some(true), Some(false)] {
            let mut input = RawInput {
                screen_rect: Some(rect(0., 0., width, 240.)),
                ..Default::default()
            };
            input.events.push(eframe::egui::Event::PointerMoved(at));
            if let Some(pressed) = pressed {
                input.events.push(eframe::egui::Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    closed |= theater_controls(ui, true);
                });
            });
        }
        assert!(closed);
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

#[test]
fn hdr_demand_follows_only_the_open_view() {
    let metrics = std::sync::Arc::new(crate::metrics::Metrics::default());
    assert!(!metrics.hdr_requested.load(Ordering::Acquire));
    let demand = HdrDemand::acquire(&metrics, 7);
    assert!(metrics.hdr_requested.load(Ordering::Acquire));
    assert_eq!(metrics.video.take_repair(), Some(7));
    drop(demand);
    assert!(!metrics.hdr_requested.load(Ordering::Acquire));
}
