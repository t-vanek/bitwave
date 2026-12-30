//! Transient UI state for the shared composer. Painting the ghost never changes
//! the TextEdit buffer, the outgoing message, or the encrypted draft.
use super::suggest::{Kind, Offer};
use super::*;
use eframe::egui::{Event, EventFilter, FocusDirection, text_edit::TextEditOutput};

#[derive(Clone)]
struct Visible {
    draft: Id,
    stamp: Id,
    offer: Offer,
    selected: usize,
    motion: bool,
}
#[derive(Clone)]
struct Dismissed(Id);
#[derive(Clone)]
struct Continuation {
    stamp: Id,
    rest: String,
}
pub(super) fn take_continuation(
    ui: &Ui,
    id: Id,
    stamp: Id,
    start: usize,
) -> Option<Arc<OnceLock<Option<Offer>>>> {
    let next = ui.data_mut(|d| {
        let next = d.get_temp::<Continuation>(id);
        d.remove::<Continuation>(id);
        next
    })?;
    (next.stamp == stamp).then(|| {
        Arc::new(OnceLock::from(Some(Offer {
            kind: Kind::Sentence,
            kinds: vec![],
            start,
            choices: vec![next.rest],
        })))
    })
}
fn step(s: &str) -> (&str, &str) {
    let rest = s.trim_start_matches(|c: char| !c.is_alphanumeric());
    let tail = rest.trim_start_matches(|c: char| !c.is_whitespace());
    if tail.trim().is_empty() {
        (s, "")
    } else {
        s.split_at(s.len() - tail.len())
    }
}
#[derive(Clone, Copy)]
struct Badge {
    label: &'static str,
    icon: Icon,
    color: Color32,
}
fn badge(kind: Kind) -> Badge {
    let (label, icon, color) = match kind {
        Kind::Word => ("Doplnění slova", Icon::Keyboard, swatch().accent),
        Kind::Sentence => (
            "Pokračování věty",
            Icon::Chat,
            Color32::from_rgb(204, 182, 255),
        ),
        Kind::Accent => (
            "Doplnění diakritiky",
            Icon::Check,
            Color32::from_rgb(136, 206, 255),
        ),
        Kind::Fix => (
            "Oprava překlepu",
            Icon::Edit,
            Color32::from_rgb(255, 195, 120),
        ),
        Kind::Grammar => ("Gramatická oprava", Icon::Shield, ROSE),
        Kind::Shortcut => ("Vlastní zkratka", Icon::Arrow, swatch().accent),
    };
    Badge { label, icon, color }
}
#[derive(Clone, Copy)]
struct Hold(Instant);
pub(super) fn clear_private(ctx: &Context) {
    ctx.data_mut(|d| {
        d.remove_by_type::<Visible>();
        d.remove_by_type::<Continuation>();
        d.remove_by_type::<Dismissed>();
        d.remove_by_type::<Hold>();
    })
}
fn grace(opt: Options) -> Duration {
    Duration::from_millis(150.max(u64::from(opt.delay_ms.min(400)) + 55))
}
// Keep only the geometry between keystrokes, never stale interactive items.
fn reserve(ui: &Ui, id: Id, opt: Options) {
    ui.data_mut(|d| d.insert_temp(id, Hold(Instant::now())));
    ui.ctx().request_repaint_after(grace(opt));
}
#[cfg(test)]
pub(in crate::app) fn showing(ctx: &Context) -> bool {
    ctx.memory(|m| m.focused())
        .is_some_and(|id| ctx.data(|d| d.get_temp::<Visible>(id).is_some()))
}

pub(super) fn dismissed(ui: &Ui, id: Id, draft: Id) -> bool {
    ui.data(|d| d.get_temp::<Dismissed>(id).is_some_and(|x| x.0 == draft))
}
pub(super) fn clear(ui: &Ui, id: Id) {
    ui.data_mut(|d| {
        d.remove::<Visible>(id);
        d.remove::<Hold>(id);
        d.remove::<Continuation>(id);
        d.remove::<Dismissed>(id)
    });
}

pub(in crate::app) fn active(ui: &Ui, id: Id) -> bool {
    ui.memory(|m| m.has_focus(id)) && ui.data(|d| d.get_temp::<Visible>(id).is_some())
}

pub(in crate::app) fn height(ui: &Ui, id: Id, text: &str, opt: Options, size: Vec2) -> f32 {
    if opt.enabled
        && opt.suggestions
        && !text.is_empty()
        && size.x >= 145.
        && size.y >= 40.
        && ui.is_enabled()
        && !Popup::is_any_open(ui.ctx())
        && ui.data(|d| {
            d.get_temp::<Visible>(id)
                .is_some_and(|s| s.draft == id.with((text, opt)))
                || d.get_temp::<Hold>(id)
                    .is_some_and(|h| h.0.elapsed() < grace(opt))
        })
    {
        40.
    } else {
        0.
    }
}

#[derive(Default)]
pub(in crate::app) struct Interaction {
    view: Option<Visible>,
    accept: bool,
    partial: bool,
    hide: bool,
    clicked: bool,
}
impl Interaction {
    pub(super) fn word_start(&self) -> Option<usize> {
        self.view
            .as_ref()
            .filter(|v| v.offer.at(v.selected) == Kind::Word)
            .map(|v| v.offer.start)
    }
    pub(in crate::app) fn block_send(&self) -> bool {
        self.accept || self.hide || self.clicked
    }
}

fn choose_button(
    ui: &Ui,
    id: Id,
    r: Rect,
    label: &str,
    selected: bool,
    number: usize,
    tab: bool,
    badge: Badge,
    motion: bool,
) -> bool {
    let theme = swatch();
    let hit = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    hit.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::Button,
            ui.is_enabled(),
            selected,
            format!(
                "{} · {label}. Tab pro přijetí{}",
                badge.label,
                if badge.label == "Pokračování věty" {
                    ", Ctrl + šipka doprava pro jedno slovo"
                } else {
                    ""
                }
            ),
        )
    });
    let p = ui.painter();
    let t = if motion && ui.style().animation_time > 0. {
        ui.ctx().animate_bool_with_time(
            id.with("select"),
            selected,
            ui.style().animation_time.min(0.09),
        )
    } else {
        if selected { 1. } else { 0. }
    };
    let bg = theme.panel.lerp_to_gamma(badge.color, 0.12 * t);
    let fg = if selected { badge.color } else { theme.text };
    let edge = if selected {
        bg.lerp_to_gamma(badge.color, 0.55)
    } else {
        bg
    };
    let (fill, border) = controls::interaction_tinted(&hit, bg, edge, badge.color);
    panel(p, r, 5, fill, border);
    controls::reveal(p, &hit, r);
    let mut area = r.shrink2(vec2(9., 0.));
    if tab {
        let shortcut = Rect::from_center_size(pos2(r.right() - 23., r.center().y), vec2(34., 20.));
        panel(p, shortcut, 4, theme.input, theme.control_border());
        center(p, shortcut.center(), "Tab", 12., theme.text);
        area.max.x = shortcut.left() - 5.;
    }
    fit_text(p, area, label, 14., fg);
    let why = match badge.label {
        "Oprava překlepu" => "Podobný zápis a četnost českého slova",
        "Gramatická oprava" => "Shoda nebo ustálená česká vazba",
        "Doplnění diakritiky" => "Čárky a háčky podle slovníku a kontextu",
        "Pokračování věty" => "Navazující obrat · Ctrl + → přidá jedno slovo",
        _ => "Doplnění podle začátku slova nebo kontextu",
    };
    hit.on_hover_text(format!(
        "{} · {label}\n{why}\nPřijmout kliknutím nebo Alt + {number}",
        badge.label
    ))
    .clicked()
}

fn cycle(ui: &Ui, id: Id, r: Rect, right: bool) -> bool {
    let hit = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let label = if right {
        "Další návrh (↓)"
    } else {
        "Předchozí návrh (↑)"
    };
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let (fill, border) = controls::interaction(&hit, Color32::TRANSPARENT, Color32::TRANSPARENT);
    ui.painter()
        .rect(r, 5, fill, Stroke::new(1_f32, border), StrokeKind::Inside);
    controls::reveal(ui.painter(), &hit, r);
    let c = r.center();
    let x = if right { 2.5 } else { -2.5 };
    ui.painter().add(Shape::line(
        vec![c + vec2(-5., -x), c + vec2(0., x), c + vec2(5., -x)],
        Stroke::new(1.5_f32, swatch().sub),
    ));
    hit.on_hover_text(label).clicked()
}

pub(in crate::app) fn begin(ui: &mut Ui, id: Id, row: Rect, value: &str) -> Interaction {
    let mut action = Interaction::default();
    if row.height() < 38. || !ui.is_enabled() || Popup::is_any_open(ui.ctx()) {
        return action;
    }
    let Some(mut view) = ui.data(|d| d.get_temp::<Visible>(id)) else {
        return action;
    };
    let focused = ui.memory(|m| m.has_focus(id));
    let pointing = ui.input(|i| i.pointer.interact_pos().is_some_and(|p| row.contains(p)));
    if !focused && !pointing {
        return action;
    }
    let n = view.offer.choices.len();
    let mut movement = 0;
    let was_selected = view.selected;
    let mut direct = None;
    if focused && !ui.data(|d| d.get_temp::<bool>(id.with("draft-ime")).unwrap_or_default()) {
        let mut backwards = false;
        ui.input_mut(|input| {
            if !input.focused
                || input.events.iter().any(|e| {
                    matches!(
                        e,
                        Event::Ime(_) | Event::Paste(_) | Event::Cut | Event::Text(_)
                    )
                })
            {
                return;
            }
            input.events.retain(|e| {
                let Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat,
                    ..
                } = e
                else {
                    return true;
                };
                if modifiers.alt
                    && !modifiers.ctrl
                    && !modifiers.mac_cmd
                    && !modifiers.shift
                    && !modifiers.command
                {
                    let i = match key {
                        Key::Num1 => 0,
                        Key::Num2 => 1,
                        Key::Num3 => 2,
                        _ => return true,
                    };
                    if i >= n {
                        return true;
                    }
                    if !*repeat {
                        direct = Some(i);
                        action.accept = true;
                    }
                    return false;
                }
                if *key == Key::Tab && modifiers.shift {
                    backwards = true;
                    return true;
                }
                if *key == Key::ArrowRight
                    && modifiers.ctrl
                    && !modifiers.shift
                    && !modifiers.alt
                    && !modifiers.mac_cmd
                    && view.offer.at(view.selected) == Kind::Sentence
                {
                    if !*repeat {
                        action.partial = true;
                        action.accept = true;
                    }
                    return false;
                }
                if !modifiers.is_none() {
                    return true;
                }
                match key {
                    Key::Tab => action.accept |= !*repeat,
                    Key::Escape => action.hide = true,
                    Key::ArrowDown if n > 1 => movement += 1,
                    Key::ArrowUp if n > 1 => movement -= 1,
                    _ => return true,
                }
                false
            });
        });
        if backwards {
            ui.memory_mut(|m| m.move_focus(FocusDirection::Previous))
        }
    }
    view.selected =
        direct.unwrap_or_else(|| (view.selected as i32 + movement).rem_euclid(n as i32) as usize);
    let ui = &mut ui.new_child(UiBuilder::new().id_salt(id.with("hints")).max_rect(row));
    ui.set_clip_rect(ui.clip_rect().intersect(row));
    let palette = swatch();
    let r = row.shrink2(vec2(6., 4.));
    let p = ui.painter().clone();
    p.rect_filled(row.shrink(1.), 3, palette.panel);
    p.hline(
        row.shrink(1.).x_range(),
        row.bottom() - 0.5,
        Stroke::new(1_f32, palette.border),
    );
    let mut x = r.left();
    let y = r.center().y;
    let choice_badge = |i: usize| badge(view.offer.at(i));
    let badge = choice_badge(view.selected);
    if r.width() > 255. && (n == 1 || r.width() >= 285.) {
        let slot = rect(x, r.top(), 28., r.height());
        icon(&p, pos2(x + 13., y), badge.icon, badge.color);
        ui.interact(slot, id.with("hint-type"), Sense::hover())
            .on_hover_text(if view.offer.at(view.selected) == Kind::Sentence {
                "Pokračování věty · Ctrl + → doplní jedno slovo"
            } else {
                badge.label
            });
        x += 32.;
    }
    let close = r.with_min_x(r.right() - 30.);
    if icon_button(
        ui,
        close,
        Icon::Close,
        "Skrýt návrh (Esc)",
        palette.panel,
        palette.sub,
    ) {
        action.hide = true;
        action.clicked = true
    }
    let end = close.left() - 4.;
    // Show a whole word on the button even if the remaining suffix is
    // "ed po práci.". Only "ed po práci." is inserted after "hn".
    let labels: Vec<_> = view
        .offer
        .choices
        .iter()
        .enumerate()
        .map(|(i, _)| view.offer.label(value, i))
        .collect();
    let widths: Vec<_> = labels
        .iter()
        .map(|s| {
            p.layout_no_wrap(s.trim().to_owned(), FontId::proportional(14.), palette.text)
                .size()
                .x
                .ceil()
                + 23.
        })
        .collect();
    let fits = widths.iter().sum::<f32>() + 43. <= end - x;
    let together = fits && view.offer.at(view.selected) != Kind::Sentence;
    // In the carousel, a number first reveals a hidden choice. Only
    // a separate confirmation may insert it into the draft.
    if direct.is_some_and(|i| i != was_selected)
        && (!fits || view.offer.at(was_selected) == Kind::Sentence)
    {
        action.accept = false;
        action.partial = false;
        ui.ctx().request_repaint();
    }
    if together {
        for (i, w) in widths.iter().enumerate() {
            let sel = i == view.selected;
            let width = w + if sel { 43. } else { 0. };
            let slot = rect(x, r.top(), width - 3., r.height());
            if choose_button(
                ui,
                id.with(("suggest", view.stamp, i)),
                slot,
                &labels[i],
                sel,
                i + 1,
                sel,
                choice_badge(i),
                view.motion,
            ) {
                view.selected = i;
                action.accept = true;
                action.clicked = true
            }
            x += width
        }
    } else {
        let mut limit = end;
        if n > 1 {
            let arrows = if end - x > 230. {
                94.
            } else if end - x >= 200. {
                78.
            } else {
                52.
            };
            let size = if arrows > 80. { 30. } else { 26. };
            let left = rect(end - arrows, r.top(), size, r.height());
            let right = rect(end - size, r.top(), size, r.height());
            if cycle(ui, id.with("prev-hint"), left, false) {
                view.selected = (view.selected + n - 1) % n;
                action.clicked = true
            }
            if cycle(ui, id.with("next-hint"), right, true) {
                view.selected = (view.selected + 1) % n;
                action.clicked = true
            }
            if arrows > 60. {
                center(
                    &p,
                    pos2(end - arrows / 2., y),
                    &format!("{}/{}", view.selected + 1, n),
                    12.,
                    palette.sub,
                )
            }
            limit = left.left() - 2.;
        }
        let width = (widths[view.selected] + 43.).min(limit - x);
        if view.offer.at(view.selected) == Kind::Sentence && limit - x - width >= 170. {
            let key = rect(x + width + 10., y - 10., 70., 20.);
            panel(&p, key, 4, palette.input, palette.control_border());
            center(&p, key.center(), "Ctrl + →", 12., palette.text);
            text(&p, key.right() + 7., y, "jedno slovo", 12., palette.sub);
        }
        if choose_button(
            ui,
            id.with(("suggest", view.stamp, view.selected)),
            rect(x, r.top(), width, r.height()),
            &labels[view.selected],
            true,
            view.selected + 1,
            width > 105.,
            choice_badge(view.selected),
            view.motion,
        ) {
            action.accept = true;
            action.clicked = true
        }
    }
    action.clicked |= pointing && ui.input(|i| i.pointer.primary_down());
    if action.clicked {
        ui.memory_mut(|m| m.request_focus(id));
    }
    action.view = Some(view);
    action
}

fn ghost(out: &TextEditOutput, value: &str, offer: &Offer, selected: usize) {
    let Some(rest) = offer.choices[selected].strip_prefix(&value[offer.start..]) else {
        return;
    };
    let Some(row) = out.galley.rows.last() else {
        return;
    };
    let end = out.galley_pos + row.pos.to_vec2() + vec2(row.x_offset(row.glyphs.len()) + 1.5, 0.);
    let width = out.text_clip_rect.right() - end.x - 3.;
    if width < 12. {
        return;
    }
    let p = out
        .response
        .ctx
        .layer_painter(out.response.layer_id)
        .with_clip_rect(out.text_clip_rect);
    // The full proposal is already available in the strip. Never paint a
    // detached ellipsis or a clipped end of the word on the next line.
    let first = rest
        .trim_start()
        .split_whitespace()
        .next()
        .unwrap_or_default();
    let first_width = p
        .layout_no_wrap(first.to_owned(), FontId::proportional(16.), swatch().sub)
        .size()
        .x;
    if width < first_width + if rest.starts_with(' ') { 5. } else { 0. }
        || end.y < out.text_clip_rect.top() - 1.
        || end.y + row.size.y > out.text_clip_rect.bottom() + 1.
    {
        return;
    }
    let ink = swatch().sub.lerp_to_gamma(swatch().accent, 0.42);
    let mut job =
        epaint::text::LayoutJob::simple_singleline(rest.to_owned(), FontId::proportional(16.), ink);
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = false;
    let ghost = p.layout_job(job);
    let y = end.y + ghost.size().y - 1.5;
    p.hline(
        end.x..=end.x + ghost.size().x.min(width),
        y,
        Stroke::new(1_f32, ink.gamma_multiply(0.65)),
    );
    p.galley(end, ghost, ink);
}

pub(super) struct ResultRef<'a> {
    pub env: Id,
    pub opt: Options,
    pub preferences: &'a mut personal::Preferences,
    pub ranking: &'a personal::Ranking,
    pub draft: Id,
    pub stamp: Id,
    pub offer: Option<&'a Offer>,
    pub suppress: bool,
    pub reopen: bool,
}
pub(super) fn finish(
    ui: &Ui,
    out: &mut TextEditOutput,
    value: &mut String,
    result: ResultRef<'_>,
    action: Interaction,
) -> bool {
    let id = out.response.id;
    let ResultRef {
        env,
        opt,
        preferences,
        ranking,
        draft,
        stamp,
        offer,
        suppress,
        reopen,
    } = result;
    let old = ui.data_mut(|d| {
        let v = d.get_temp::<Visible>(id);
        d.remove::<Visible>(id);
        v
    });
    let mut dismissed = dismissed(ui, id, draft);
    if reopen || !dismissed {
        ui.data_mut(|d| d.remove::<Dismissed>(id));
        dismissed = false
    }
    if action.hide
        && !suppress
        && !out.response.changed()
        && let Some(view) = &action.view
        && view.stamp == stamp
        && view.draft == draft
        && !matches!(view.offer.kind, Kind::Shortcut | Kind::Grammar)
    {
        preferences.feedback(ranking, &view.offer.label(value, view.selected), false);
    }
    if action.hide || suppress {
        ui.data_mut(|d| {
            d.remove::<Hold>(id);
            d.insert_temp(id, Dismissed(draft))
        });
        if action.hide {
            out.response.request_focus()
        }
        if old.is_some() {
            ui.ctx().request_repaint()
        }
        return false;
    }
    // Clicking an adjacent button can make egui surrender the editor focus
    // while showing TextEdit. Restore its saved caret only for this strip.
    if action.clicked && out.response.enabled() {
        out.response.request_focus();
        out.cursor_range = out.cursor_range.or_else(|| out.state.cursor.char_range());
    }
    let caret = out
        .cursor_range
        .filter(|c| c.is_empty())
        .map(|c| c.primary.index);
    if out.response.changed() && old.is_some() && out.response.has_focus() && !dismissed {
        reserve(ui, id, opt);
    }
    let Some(offer) = offer.filter(|_| {
        !dismissed
            && out.response.has_focus()
            && out.response.enabled()
            && ui.input(|i| i.focused)
            && !Popup::is_any_open(ui.ctx())
            && caret == Some(value.chars().count())
    }) else {
        if old.is_some() {
            ui.ctx().request_repaint()
        }
        return false;
    };
    let visible = action.view.filter(|v| {
        v.stamp == stamp
            && v.draft == draft
            && v.offer.start == offer.start
            && v.offer.choices == offer.choices
            && v.selected < offer.choices.len()
    });
    let selected = visible.as_ref().map_or(0, |v| v.selected);
    if action.accept && visible.is_some() && !out.response.changed() {
        let mark = Mark {
            bytes: offer.start..value.len(),
            chars: value[..offer.start].chars().count()..value.chars().count(),
            accents: vec![],
        };
        let selected_text = &offer.choices[selected];
        let (insert, remaining) = if action.partial && offer.at(selected) == Kind::Sentence {
            let already = selected_text
                .strip_prefix(&value[offer.start..])
                .unwrap_or(selected_text);
            let (_, rest) = step(already);
            (&selected_text[..selected_text.len() - rest.len()], rest)
        } else {
            (selected_text.as_str(), "")
        };
        let pref = offer.label(value, selected);
        editor::apply(out, value, &mark, insert);
        if !remaining.is_empty() {
            ui.data_mut(|d| {
                d.insert_temp(
                    id,
                    Continuation {
                        stamp: env.with(value.as_str()),
                        rest: remaining.to_owned(),
                    },
                )
            });
        } else if !matches!(offer.kind, Kind::Shortcut | Kind::Grammar) {
            preferences.feedback(ranking, &pref, true);
        }
        reserve(ui, id, opt);
        return true;
    }
    if visible.is_some() {
        if opt.ghost {
            ghost(out, value, offer, selected);
        }
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                EventFilter {
                    tab: true,
                    escape: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                },
            )
        });
    }
    if old
        .as_ref()
        .is_none_or(|v| v.stamp != stamp || v.selected != selected)
    {
        ui.ctx().request_repaint()
    }
    ui.data_mut(|d| {
        d.insert_temp(
            id,
            Visible {
                draft,
                stamp,
                offer: offer.clone(),
                motion: opt.motion,
                selected,
            },
        )
    });
    false
}
