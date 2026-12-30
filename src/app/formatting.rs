//! Shared actions for all editors. Ranges in TextEdit count Unicode scalars.
//! Keep clipboard contents in the active draft only, never in global settings.
use super::*;
use eframe::egui::Event as Input;
use std::ops::Range;

pub(super) const DRAFT_MAX: usize = CHAT_LIMIT * 8;

fn selection(ui: &Ui, id: Id, source: &str) -> Range<usize> {
    let len = source.chars().count();
    let range = TextEdit::load_state(ui.ctx(), id)
        .and_then(|s| s.cursor.char_range())
        .map(|r| r.as_sorted_char_range())
        .unwrap_or(len..len);
    range.start.min(len)..range.end.min(len)
}
fn bytes(s: &str, r: Range<usize>) -> Range<usize> {
    let index = |i| s.char_indices().nth(i).map_or(s.len(), |(n, _)| n);
    index(r.start)..index(r.end)
}

#[derive(Clone, Copy)]
enum Tool {
    Bold,
    Italic,
    Strike,
    Inline,
    Code,
    Quote,
    Hidden,
    Link,
    Heading(usize),
    Bullets,
    Numbering,
    Table,
}
fn decorate(tool: Tool, s: &str) -> (String, usize) {
    let (a, b) = match tool {
        Tool::Heading(n) => return (format!("{} {s}", "#".repeat(n)), n + 1),
        Tool::Numbering => {
            return (
                s.split('\n')
                    .enumerate()
                    .map(|(i, line)| format!("{}. {line}", i + 1))
                    .collect::<Vec<_>>()
                    .join("\n"),
                3,
            );
        }
        Tool::Bullets => return (format!("- {}", s.replace('\n', "\n- ")), 2),
        Tool::Table => {
            return import::grid(s).map_or_else(
                || {
                    let first = if s.is_empty() {
                        "Sloupec 1".to_owned()
                    } else {
                        s.replace('|', "\\|").replace('\n', " ")
                    };
                    (
                        format!("| {first} | Sloupec 2 |\n| --- | --- |\n|  |  |"),
                        2,
                    )
                },
                |s| (s, 2),
            );
        }
        Tool::Bold => ("**", "**"),
        Tool::Italic => ("*", "*"),
        Tool::Strike => ("~~", "~~"),
        Tool::Hidden => ("||", "||"),
        Tool::Link => ("[", "](https://)"),
        Tool::Quote => return (format!("> {}", s.replace('\n', "\n> ")), 2),
        Tool::Inline if !s.contains(['`', '\n']) => ("`", "`"),
        Tool::Inline | Tool::Code => {
            let lang = import::language(s);
            let block = import::fence(s, lang);
            let offset = block.find('\n').unwrap() + 1;
            return (block, offset);
        }
    };
    (format!("{a}{s}{b}"), a.len())
}

fn apply(ui: &Ui, id: Id, value: &mut String, range: Range<usize>, tool: Tool) {
    let slice = bytes(value, range.clone());
    let (mut text, mut offset) = decorate(tool, &value[slice.clone()]);
    if text.starts_with("```")
        || matches!(
            tool,
            Tool::Quote | Tool::Heading(_) | Tool::Bullets | Tool::Numbering | Tool::Table
        )
    {
        if slice.start > 0 && !value[..slice.start].ends_with('\n') {
            text.insert(0, '\n');
            offset += 1
        }
        if slice.end < value.len() && !value[slice.end..].starts_with('\n') {
            text.push('\n')
        }
    }
    if value.chars().count() - range.len() + text.chars().count() > DRAFT_MAX {
        return;
    }
    value.replace_range(slice, &text);
    if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
        let start = range.start + offset;
        state.cursor.set_char_range(Some(text::CCursorRange::two(
            text::CCursor::new(start),
            text::CCursor::new(start + range.len()),
        )));
        TextEdit::store_state(ui.ctx(), id, state)
    }
    ui.memory_mut(|m| m.request_focus(id));
    ui.ctx().request_repaint();
}

fn choose(ui: &Ui, id: Id, opts: rich::Options) -> Option<String> {
    let key = id.with("choose-paste");
    let seq = ui.data(|d| d.get_temp::<u32>(key))?;
    let mut result = None;
    let mut done = false;
    let resp = Modal::new(key).show(ui.ctx(), |ui| {
        ui.heading("Vložit jako");
        if paste::sequence() == seq && seq != 0 {
            for (i, label) in [
                "Automatické formátování",
                "Prostý text",
                "Blok kódu",
                "Citace",
                "Tabulka",
            ]
            .iter()
            .enumerate()
            {
                if ui.action_button(*label).clicked()
                    && let Some(raw) = paste::current(seq)
                {
                    let text = paste::normalize(&raw, true);
                    result = Some(match i {
                        0 => paste::formatted(&text, opts),
                        1 => text,
                        2 => import::fence(&text, import::language(&text)),
                        3 => format!("> {}", text.replace('\n', "\n> ")),
                        _ => import::grid(&text).unwrap_or(text),
                    });
                }
            }
        } else {
            ui.label("Schránka se změnila nebo neobsahuje podporovaný text.");
        }
        done = ui.action_button("Zrušit").clicked();
    });
    if done || resp.should_close() || result.is_some() {
        ui.data_mut(|d| d.remove::<u32>(key));
        ui.memory_mut(|m| m.request_focus(id));
    }
    result
}

pub(super) fn input(ui: &Ui, id: Id, value: &mut String, opts: rich::Options) -> bool {
    if !ui.input(|i| i.focused) || crate::net::media_blocked() {
        ui.data_mut(|d| d.remove::<u32>(id.with("choose-paste")));
        return false;
    }
    let choice = choose(ui, id, opts);
    let chosen = choice.is_some();
    if let Some(s) = choice {
        ui.input_mut(|i| i.events.push(Input::Paste(s)))
    } else if !ui.is_enabled()
        || !ui.memory(|m| m.has_focus(id))
        || !ui.input(|i| !i.events.is_empty())
    {
        return false;
    }
    let range = selection(ui, id, value);
    let mut count = value.chars().count() - range.len();
    let mut tool = None;
    let mut copy = false;
    let mut chooser = false;
    let mut rejected = false;
    let mut pasted = None;
    ui.input_mut(|i| {
        let mods = i.modifiers;
        // Right Alt + V is the Czech layout's @. Do not steal a text event.
        let alt_text = i
            .events
            .iter()
            .any(|e| matches!(e,Input::Text(s) if !s.is_empty()));
        let mut selected_mode = chosen;
        i.events.retain_mut(|event| {
            let action = match event {
                Input::Key {
                    key: Key::V,
                    modifiers: m,
                    pressed: true,
                    repeat: false,
                    ..
                } if m.ctrl && m.alt && !alt_text => {
                    chooser = true;
                    return false;
                }
                Input::Key {
                    key,
                    modifiers: m,
                    pressed: true,
                    repeat: false,
                    ..
                } if m.ctrl && !m.alt => match (*key, m.shift) {
                    (Key::B, false) => Some(Tool::Bold),
                    (Key::I, false) => Some(Tool::Italic),
                    (Key::X, true) => Some(Tool::Strike),
                    (Key::C, true) => Some(Tool::Code),
                    (Key::E, false) => Some(Tool::Inline),
                    _ => None,
                },
                // egui-winit maps Ctrl+Shift+C/X directly to Copy/Cut.
                Input::Copy if mods.ctrl && mods.shift => Some(Tool::Code),
                Input::Cut if mods.ctrl && mods.shift => Some(Tool::Strike),
                Input::Copy if !range.is_empty() && opts.preserve => {
                    copy = true;
                    return false;
                }
                Input::Paste(s) => {
                    if mods.ctrl && mods.alt && !selected_mode {
                        chooser = !alt_text;
                        s.clear();
                        return true;
                    }
                    if s.len() > DRAFT_MAX * 4 {
                        s.clear();
                        rejected = true;
                        return true;
                    }
                    let result = if selected_mode || mods.shift && mods.ctrl {
                        paste::normalize(s, true)
                    } else {
                        paste::formatted(s, opts)
                    };
                    selected_mode = false;
                    count += result.chars().count();
                    if count > DRAFT_MAX {
                        rejected = true;
                        s.clear()
                    } else {
                        if !result.is_empty() && opts.preserve && !mods.shift && !chosen {
                            let mut expected = value.clone();
                            expected.replace_range(bytes(value, range.clone()), &result);
                            pasted = Some(PasteRange {
                                seq: paste::sequence(),
                                at: Instant::now(),
                                start: range.start,
                                end: range.start + result.chars().count(),
                                expected: Id::new(&expected),
                                rich: result != paste::normalize(s, true) || rich::styled(&result),
                            });
                        }
                        *s = result
                    }
                    return true;
                }
                _ => None,
            };
            if let Some(action) = action {
                tool = Some(action);
                return false;
            }
            true
        });
    });
    if let Some(place) = pasted
        && place.seq != 0
    {
        ui.data_mut(|d| d.insert_temp(id.with("last-paste"), place));
    }
    if chooser {
        let seq = paste::sequence();
        ui.data_mut(|d| d.insert_temp(id.with("choose-paste"), seq));
        ui.ctx().request_repaint()
    }
    if rejected {
        ui.data_mut(|d| d.insert_temp(id.with("oversize"), true))
    }
    if copy {
        paste::copy(ui.ctx(), &value[bytes(value, range.clone())], opts.markdown)
    }
    if let Some(t) = tool {
        apply(ui, id, value, range, t)
    }
    tool.is_some()
}

// Store only the range, lifetime and a fingerprint. Re-read the same clipboard
// sequence on a user's explicit request. Never overwrite subsequent edits.
#[derive(Clone, Copy)]
struct PasteRange {
    seq: u32,
    at: Instant,
    start: usize,
    end: usize,
    expected: Id,
    rich: bool,
}
fn recent(ui: &Ui, id: Id, value: &str) -> Option<PasteRange> {
    let key = id.with("last-paste");
    let range = ui.data(|d| d.get_temp::<PasteRange>(key))?;
    let Some(left) = Duration::from_secs(8).checked_sub(range.at.elapsed()) else {
        ui.data_mut(|d| d.remove::<PasteRange>(key));
        return None;
    };
    if range.expected != Id::new(value)
        || crate::net::media_blocked()
        || !ui.input(|i| i.focused)
        || paste::sequence() != range.seq
    {
        ui.data_mut(|d| d.remove::<PasteRange>(key));
        return None;
    }
    ui.ctx().request_repaint_after(left);
    Some(range)
}
pub(super) fn status_height(ui: &Ui, id: Id, value: &str, width: f32) -> f32 {
    if recent(ui, id, value).is_some() || value.chars().count() * 5 >= CHAT_LIMIT * 4 {
        if width >= 92. { 30. } else { 0. }
    } else {
        0.
    }
}
fn convert(raw: &str, mode: usize, opts: rich::Options) -> Option<String> {
    let s = paste::normalize(raw, true);
    Some(match mode {
        0 => paste::formatted(
            &s,
            rich::Options {
                preserve: true,
                markdown: true,
                ..opts
            },
        ),
        1 | 5 => s,
        2 => {
            let mut o = opts;
            o.code = false;
            o.tables = false;
            o.preserve = true;
            o.markdown = true;
            paste::formatted(&s, o)
        }
        3 => import::fence(&s, import::language(&s)),
        4 => import::grid(&s)?,
        _ => return None,
    })
}
pub(super) fn status(
    ui: &mut Ui,
    id: Id,
    value: &mut String,
    area: Rect,
    opts: rich::Options,
) -> bool {
    let n = value.chars().count();
    let count = n * 5 >= CHAT_LIMIT * 4;
    let active = recent(ui, id, value);
    if count && (area.width() >= 224. || active.is_none()) {
        ui.painter().text(
            area.right_center() - vec2(4., 0.),
            Align2::RIGHT_CENTER,
            format!("{n} / {CHAT_LIMIT}"),
            FontId::proportional(13.),
            if n > CHAT_LIMIT { ROSE } else { swatch().sub },
        );
    }
    let Some(recent) = active else { return false };
    let label = if recent.rich {
        "Formátování zachováno"
    } else {
        "Text vložen"
    };
    let wide = area.width() >= if count { 380. } else { 270. };
    let mut op = None;
    let mut row = ui.new_child(
        UiBuilder::new()
            .id_salt(id.with("post-paste"))
            .max_rect(area),
    );
    row.horizontal(|ui| {
        if wide {
            ui.label(RichText::new(label).size(13.).color(swatch().accent));
        }
        let hit = ui.add(Button::new(if wide { "Možnosti" } else { "Vložit jako" }).frame(false));
        context_menu::surface(
            ui,
            Popup::menu(&hit).align(RectAlign::TOP_START),
            244.,
            |ui| {
                for (i, (glyph, label)) in [
                    (Icon::Format, "Zachovat formátování"),
                    (Icon::Chat, "Prostý text"),
                    (Icon::Edit, "Markdown"),
                    (Icon::Keyboard, "Blok kódu"),
                    (Icon::Table, "Tabulka"),
                    (Icon::Reply, "Vrátit automatickou úpravu"),
                ]
                .into_iter()
                .enumerate()
                {
                    if i == 5 {
                        ui.separator();
                    }
                    if context_menu::item(ui, glyph, label) {
                        op = Some(i);
                        ui.close();
                    }
                }
            },
        );
    });
    let Some(mode) = op else { return false };
    let Some(raw) = paste::current(recent.seq) else {
        return false;
    };
    if raw.len() > DRAFT_MAX * 4 {
        return false;
    }
    let Some(new) = convert(&raw, mode, opts) else {
        ui.data_mut(|d| d.insert_temp(id.with("paste-no-grid"), true));
        return false;
    };
    let range = recent.start..recent.end;
    if n - range.len() + new.chars().count() > DRAFT_MAX {
        ui.data_mut(|d| d.insert_temp(id.with("oversize"), true));
        return false;
    }
    let cursor = recent.start + new.chars().count();
    let bytes = bytes(value, range);
    value.replace_range(bytes, &new);
    if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
        state
            .cursor
            .set_char_range(Some(text::CCursorRange::one(text::CCursor::new(cursor))));
        TextEdit::store_state(ui.ctx(), id, state);
    }
    ui.data_mut(|d| d.remove::<PasteRange>(id.with("last-paste")));
    ui.memory_mut(|m| m.request_focus(id));
    ui.ctx().request_repaint();
    true
}

// The strip consumes real space inside the composer, independently of text scrolling.
const TOOLS: [(Tool, &str); 14] = [
    (Tool::Bold, "Tučně · Ctrl+B"),
    (Tool::Italic, "Kurzíva · Ctrl+I"),
    (Tool::Strike, "Přeškrtnout · Ctrl+Shift+X"),
    (Tool::Code, "Blok kódu · Ctrl+Shift+C"),
    (Tool::Inline, "Kód v textu · Ctrl+E"),
    (Tool::Quote, "Citace"),
    (Tool::Link, "Odkaz"),
    (Tool::Hidden, "Spoiler"),
    (Tool::Heading(1), "Nadpis 1"),
    (Tool::Heading(2), "Nadpis 2"),
    (Tool::Heading(3), "Nadpis 3"),
    (Tool::Bullets, "Odrážky"),
    (Tool::Numbering, "Číslovaný seznam"),
    (Tool::Table, "Tabulka"),
];
const PAD: f32 = 8.;
const STEP: f32 = 32.;
const GROUP: f32 = 10.;
const ONE_ROW: f32 = 40.;
const TWO_ROWS: f32 = 72.;
const FULL_WIDTH: f32 = PAD * 2. + STEP * TOOLS.len() as f32 + 3. * GROUP;
const WRAP_WIDTH: f32 = PAD * 2. + 30. * 8. + GROUP;
const NAV: f32 = 26.;

pub(super) fn tools_height(
    ui: &Ui,
    id: Id,
    value: &str,
    opts: rich::Options,
    available: Vec2,
) -> f32 {
    let key = id.with("manual-tools");
    let requested = ui.data(|d| d.get_temp::<bool>(key));
    let editing = ui.memory(|m| m.has_focus(id))
        || ui
            .data(|d| d.get_temp::<Rect>(id.with("tools-rect")))
            .is_some_and(|r| ui.rect_contains_pointer(r));
    let automatic =
        opts.pin_tools || opts.toolbar && editing && !selection(ui, id, value).is_empty();
    if requested == Some(false) && !automatic {
        ui.data_mut(|d| d.remove::<bool>(key));
    }
    if !requested.unwrap_or(automatic) || available.x < 88. || available.y < 32. {
        return 0.;
    }
    if available.x < FULL_WIDTH && available.x >= WRAP_WIDTH && available.y >= TWO_ROWS {
        TWO_ROWS
    } else {
        ONE_ROW.min(available.y)
    }
}

pub(super) fn button_width(width: f32) -> f32 {
    if width >= 88. { 36. } else { 0. }
}

pub(super) fn aa_button(ui: &mut Ui, id: Id, area: Rect, open: bool) -> Rect {
    let key = id.with("manual-tools");
    let reserve = button_width(area.width());
    if reserve == 0. {
        return area;
    }
    let slot = rect(area.right() - 34., area.center().y - 15., 32., 30.);
    let hint = if open {
        "Skrýt formátování"
    } else {
        "Zobrazit formátování"
    };
    let hit = ui
        .interact(slot, key, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(hint);
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), hint));
    let active = open || hit.hovered() || hit.has_focus();
    let base = if open {
        swatch().selected
    } else {
        Color32::TRANSPARENT
    };
    let (fill, border) = controls::interaction(&hit, base, Color32::TRANSPARENT);
    ui.painter().rect(
        slot,
        5,
        fill,
        Stroke::new(1_f32, border),
        StrokeKind::Inside,
    );
    controls::reveal(ui.painter(), &hit, slot);
    center(
        ui.painter(),
        slot.center(),
        "Aa",
        16.,
        if active {
            swatch().accent
        } else {
            swatch().sub
        },
    );
    if hit.clicked()
        || open
            && ui.memory(|m| m.has_focus(id))
            && !Popup::is_any_open(ui.ctx())
            && ui.input(|i| i.key_pressed(Key::Escape))
    {
        ui.data_mut(|d| d.insert_temp(key, !open));
        ui.memory_mut(|m| m.request_focus(id));
        ui.ctx().request_repaint();
    }
    area.with_max_x(area.right() - reserve)
}

fn is_active(t: Tool, left: &str, right: &str) -> bool {
    let line = left.rsplit('\n').next().unwrap_or("");
    match t {
        Tool::Heading(n) => line.starts_with(&format!("{} ", "#".repeat(n))),
        Tool::Bullets => line.starts_with("- "),
        Tool::Numbering => line
            .split_once(". ")
            .is_some_and(|(v, _)| v.parse::<usize>().is_ok()),
        Tool::Quote => line.starts_with("> "),
        Tool::Table => line.starts_with('|'),
        Tool::Link => {
            line.rfind('[').is_some_and(|i| !line[i..].contains(']')) && right.contains("](")
        }
        Tool::Code => left.matches("```").count() % 2 == 1,
        _ => {
            let mark = match t {
                Tool::Bold => "**",
                Tool::Italic => "*",
                Tool::Strike => "~~",
                Tool::Inline => "`",
                _ => "||",
            };
            line.matches(mark).count() % 2 == 1 && right.lines().next().unwrap_or("").contains(mark)
        }
    }
}

fn draw_tool(ui: &Ui, id: Id, r: Rect, action: Tool, hint: &str, active: bool) -> bool {
    let hit = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(hint);
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), hint));
    let p = ui.painter();
    let c = if active || hit.hovered() || hit.has_focus() {
        swatch().accent
    } else {
        swatch().text
    };
    let base = if active {
        swatch().selected
    } else {
        Color32::TRANSPARENT
    };
    let (fill, border) = controls::interaction(&hit, base, Color32::TRANSPARENT);
    p.rect(r, 4, fill, Stroke::new(1_f32, border), StrokeKind::Inside);
    controls::reveal(p, &hit, r);
    let a = r.center();
    let stroke = Stroke::new(1.55_f32, c);
    let path = |pts: &[(f32, f32)]| {
        p.add(Shape::line(
            pts.iter().map(|(x, y)| a + vec2(*x, *y)).collect(),
            stroke,
        ));
    };
    let line = |x, y, u, v| path(&[(x, y), (u, v)]);
    match action {
        Tool::Bold => {
            p.text(
                a,
                Align2::CENTER_CENTER,
                "B",
                FontId::new(
                    16.,
                    ui.style().text_styles[&TextStyle::Heading].family.clone(),
                ),
                c,
            );
        }
        Tool::Italic => {
            line(0., -6., 7., -6.);
            line(4., -6., -4., 6.);
            line(-7., 6., 0., 6.);
        }
        Tool::Strike => {
            center(p, a, "S", 16., c);
            line(-7., 0., 7., 0.);
        }
        Tool::Heading(n) => {
            center(p, a, &format!("H{n}"), 14., c);
        }
        Tool::Inline => {
            path(&[(-4., -5.), (-9., 0.), (-4., 5.)]);
            path(&[(4., -5.), (9., 0.), (4., 5.)]);
            line(2., -7., -2., 7.);
        }
        Tool::Code => {
            p.rect_stroke(r.shrink(5.), 3, stroke, StrokeKind::Inside);
            path(&[(-5., -4.), (-1., 0.), (-5., 4.)]);
            line(0., 4., 5., 4.);
        }
        Tool::Quote => {
            for x in [-6., 2.] {
                p.rect_filled(rect(a.x + x, a.y - 5., 5., 6.), 1, c);
                line(x + 4., 0., x, 6.);
            }
        }
        Tool::Hidden => {
            path(&[
                (-9., 0.),
                (-5., -4.),
                (0., -5.),
                (5., -4.),
                (9., 0.),
                (5., 4.),
                (0., 5.),
                (-5., 4.),
                (-9., 0.),
            ]);
            p.circle_filled(a, 2.4, c);
            line(-7., 7., 7., -7.);
        }
        Tool::Link => {
            for k in [-1., 1.] {
                p.rect_stroke(
                    Rect::from_center_size(a + vec2(5. * k, 0.), vec2(9., 10.)),
                    4,
                    stroke,
                    StrokeKind::Inside,
                );
            }
            line(-5., 0., 5., 0.);
        }
        Tool::Bullets | Tool::Numbering => {
            for i in 0..3 {
                let y = (i as f32 - 1.) * 6.;
                line(-2., y, 8., y);
                if matches!(action, Tool::Bullets) {
                    p.circle_filled(a + vec2(-7., y), 1.4, c);
                } else {
                    center(p, a + vec2(-7., y), &(i + 1).to_string(), 8., c);
                }
            }
        }
        Tool::Table => {
            p.rect_stroke(r.shrink(6.), 2, stroke, StrokeKind::Inside);
            line(-8., -2., 8., -2.);
            line(-8., 3., 8., 3.);
            line(0., -7., 0., 7.);
        }
    }
    hit.clicked()
}

pub(super) fn toolbar(ui: &Ui, id: Id, area: Rect, value: &mut String) -> bool {
    let invalid = id.with("paste-no-grid");
    if ui.data(|d| d.get_temp::<bool>(invalid).unwrap_or_default()) {
        let out = Modal::new(invalid).show(ui.ctx(), |ui| {
            ui.label("V textu se nepodařilo rozpoznat sloupce. Vložený text zůstává beze změny.");
            ui.action_button("Zavřít").clicked()
        });
        if out.inner || out.should_close() {
            ui.data_mut(|d| d.remove::<bool>(invalid));
        }
    }
    let key = id.with("oversize");
    if ui.data(|d| d.get_temp::<bool>(key).unwrap_or_default()) {
        let r = Modal::new(key).show(ui.ctx(), |ui| {
            ui.heading("Text je pro editor příliš dlouhý");
            ui.label("Vlož menší část nebo přilož celý soubor. Původní zpráva zůstala zachovaná.");
            ui.action_button("Zavřít").clicked()
        });
        if r.inner || r.should_close() {
            ui.data_mut(|d| d.remove::<bool>(key))
        }
    }
    if area.height() < 32. || area.width() < 88. {
        ui.data_mut(|d| d.remove::<Rect>(id.with("tools-rect")));
        return false;
    }
    // Same surface, layer and clip as the editor. The divider belongs to the field.
    ui.data_mut(|d| d.insert_temp(id.with("tools-rect"), area));
    let inner = area.shrink2(vec2(PAD, 0.));
    ui.painter().hline(
        inner.x_range(),
        area.bottom() - 0.5,
        Stroke::new(1_f32, swatch().border),
    );
    let range = selection(ui, id, value);
    let b = bytes(value, range.clone());
    let mut selected = None;
    let mut row = |start: usize, end: usize, mut x: f32, y: f32, step: f32, groups: bool| {
        for (i, &(action, label)) in TOOLS.iter().enumerate().take(end).skip(start) {
            if groups && i > start && matches!(i, 3 | 8 | 11) {
                ui.painter().vline(
                    x + GROUP * 0.5,
                    y - 9. ..=y + 9.,
                    Stroke::new(1_f32, swatch().border),
                );
                x += GROUP;
            }
            let r = rect(x, y - 15., step - 1., 30.);
            let active = is_active(action, &value[..b.start], &value[b.end..]);
            if draw_tool(ui, id.with(("format-tool", i)), r, action, label, active) {
                selected = Some(action);
            }
            x += step;
        }
    };
    let mid = area.center().y;
    if area.width() >= FULL_WIDTH {
        row(0, TOOLS.len(), inner.left(), mid, STEP, true);
    } else if area.height() >= TWO_ROWS {
        let step = STEP.min((inner.width() - GROUP) / 8.);
        row(0, 8, inner.left(), mid - 16., step, true);
        row(8, TOOLS.len(), inner.left(), mid + 16., step, true);
    } else {
        // Very small fields and limited vertical space: page in place without opening a menu.
        let key = id.with("format-page");
        let capacity = ((inner.width() - 2. * NAV) / STEP).floor().max(1.) as usize;
        let pages = TOOLS.len().div_ceil(capacity);
        let mut page = ui
            .data(|d| d.get_temp::<usize>(key))
            .unwrap_or_default()
            .min(pages - 1);
        let start = page * capacity;
        let step = STEP.min((inner.width() - 2. * NAV) / capacity as f32);
        row(
            start,
            (start + capacity).min(TOOLS.len()),
            inner.left() + NAV,
            mid,
            step,
            false,
        );
        for next in [false, true] {
            let enabled = if next { page + 1 < pages } else { page > 0 };
            let x = if next {
                inner.right() - NAV
            } else {
                inner.left()
            };
            let r = rect(x, mid - 15., NAV, 30.);
            let hint = if next {
                "Další nástroje"
            } else {
                "Předchozí nástroje"
            };
            let hit = ui.interact(
                r,
                key.with(next),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            if enabled {
                let (fill, border) =
                    controls::interaction(&hit, Color32::TRANSPARENT, Color32::TRANSPARENT);
                ui.painter()
                    .rect(r, 4, fill, Stroke::new(1_f32, border), StrokeKind::Inside);
                controls::reveal(ui.painter(), &hit, r);
            }
            let tint = if !enabled {
                swatch().border
            } else if hit.hovered() || hit.has_focus() {
                swatch().accent
            } else {
                swatch().sub
            };
            let c = r.center();
            let d = if next { 1. } else { -1. };
            ui.painter().add(Shape::line(
                vec![
                    c + vec2(-2. * d, -5.),
                    c + vec2(3. * d, 0.),
                    c + vec2(-2. * d, 5.),
                ],
                Stroke::new(1.6_f32, tint),
            ));
            if enabled {
                hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), hint));
                if hit
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(hint)
                    .clicked()
                {
                    page = if next { page + 1 } else { page - 1 };
                    ui.data_mut(|d| d.insert_temp(key, page));
                    ui.memory_mut(|m| m.request_focus(id));
                    ui.ctx().request_repaint();
                }
            }
        }
    }
    if let Some(t) = selected {
        apply(ui, id, value, range, t);
    }
    selected.is_some()
}

pub(super) fn preview(ui: &mut Ui, id: Id, area: Rect, value: &str, opts: rich::Options) {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id.with("preview"))
            .max_rect(area)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(area.intersect(ui.clip_rect()));
    child.painter().hline(
        area.x_range(),
        area.bottom() - 2.,
        Stroke::new(1_f32, swatch().border),
    );
    child.label(RichText::new("Náhled").size(11.).color(swatch().accent));
    ScrollArea::vertical()
        .id_salt("live")
        .max_height((area.height() - 26.).max(1.))
        .min_scrolled_height(1.)
        .show(&mut child, |ui| {
            let doc = rich::Document::new(
                ui,
                id.with("live"),
                value,
                swatch().text,
                area.width() - 15.,
                opts,
                true,
            );
            let (r, _) = ui.allocate_exact_size(doc.size(), Sense::hover());
            doc.show(ui, r.min, value, None);
        });
}

fn split_at(s: &str) -> usize {
    let Some((limit, _)) = s.char_indices().nth(CHAT_LIMIT) else {
        return s.len();
    };
    let head = &s[..limit];
    let natural = head
        .rfind("\n\n")
        .map(|n| n + 2)
        .or_else(|| head.rfind('\n').map(|n| n + 1))
        .or_else(|| head.rfind(' ').map(|n| n + 1));
    natural
        .filter(|&n| n >= limit / 2 && !head[..n].trim().is_empty() && !s[n..].trim().is_empty())
        .unwrap_or(limit)
}

pub(super) enum Overflow {
    Keep,
    Split,
    File(std::path::PathBuf),
    Error(String),
}
pub(super) fn overflow(ui: &Ui, r: &Response, value: &str, can_send: bool) -> Overflow {
    let len = value.chars().count();
    if len <= CHAT_LIMIT {
        return Overflow::Keep;
    }
    let mut action = Overflow::Keep;
    Area::new(r.id.with("overflow"))
        .order(Order::Foreground)
        .movable(false)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(r.rect.left_top() - vec2(0., 4.))
        .show(ui.ctx(), |ui| {
            context_menu::frame(ui).show(ui, |ui| {
                context_menu::layout(
                    ui,
                    282_f32.min((ui.ctx().content_rect().width() - 24.).max(1.)),
                );
                ui.label(
                    RichText::new(format!("{len} / 16 384 znaků · zkrať text nebo ho rozděl"))
                        .color(AMBER),
                );
                ui.separator();
                ui.add_enabled_ui(can_send, |ui| {
                    if context_menu::item(ui, Icon::Send, "Odeslat po částech") {
                        action = Overflow::Split
                    }
                    if context_menu::item(ui, Icon::Folder, "Přiložit jako TXT")
                        && let Some(path) = crate::files::choose_save("Zpráva.txt")
                        && !crate::net::media_blocked()
                    {
                        use std::io::Write;
                        if !path
                            .extension()
                            .is_some_and(|s| s.eq_ignore_ascii_case("txt"))
                        {
                            action = Overflow::Error("Zvol soubor s příponou .txt.".into());
                            return;
                        }
                        action = match std::fs::File::create_new(&path)
                            .and_then(|mut f| f.write_all(value.as_bytes()))
                        {
                            Ok(()) => Overflow::File(path),
                            Err(e) => Overflow::Error(format!("Soubor nelze uložit. {e}")),
                        }
                    }
                });
                if !can_send {
                    ui.label("Pro rozdělení odeber přílohy a zruš odpověď.");
                }
                ui.small("Ctrl + Z vrátí vložení.");
            });
        });
    action
}
pub(super) fn split(value: &mut String, mut send: impl FnMut(String) -> bool) -> bool {
    while !value.is_empty() {
        let n = split_at(value);
        if value[..n].trim().is_empty() || !send(value[..n].to_owned()) {
            return false;
        }
        value.drain(..n);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn headings_tables_and_reverting_unicode_paste() {
        let plain = "Rok\tMěsto\n2026\tPlzeň";
        assert_eq!(decorate(Tool::Heading(3), "Čaj"), ("### Čaj".into(), 4));
        assert_eq!(decorate(Tool::Numbering, "a\nb").0, "1. a\n2. b");
        assert_eq!(decorate(Tool::Bullets, "a\nb").0, "- a\n- b");
        assert!(decorate(Tool::Table, plain).0.contains("| --- | --- |"));
        assert_eq!(
            convert(plain, 5, Default::default()).as_deref(),
            Some(plain)
        );
        assert!(
            convert(plain, 4, Default::default())
                .unwrap()
                .contains("| --- |")
        );
        assert!(convert("Text bez sloupců", 4, Default::default()).is_none());
        assert!(is_active(Tool::Bold, "**tu", "čné**"));
    }
    #[test]
    fn split_is_lossless_and_queue_failure_keeps_unsent_text() {
        let raw = format!("{}\n\n  část\n{}", "ž".repeat(15000), "😀".repeat(18000));
        let mut input = raw.clone();
        let mut result = String::new();
        assert!(!split(&mut input, |s| {
            if !result.is_empty() {
                return false;
            }
            result += &s;
            true
        }));
        assert_eq!(result.chars().count(), 15002);
        assert!(split(&mut input, |s| {
            assert!(s.chars().count() <= CHAT_LIMIT);
            result += &s;
            true
        }));
        assert!(input.is_empty());
        assert_eq!(result, raw)
    }
    #[test]
    fn code_fence_and_unicode_selection() {
        let src = "👌Ahoj čau";
        assert_eq!(&src[bytes(src, 1..5)], "Ahoj");
        assert_eq!(decorate(Tool::Bold, "ž").0, "**ž**");
        assert!(decorate(Tool::Code, "a\n```\nb").0.starts_with("````\n"))
    }
}
