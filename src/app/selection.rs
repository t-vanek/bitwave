//! Selection is scoped to the current message. Persist only cursor positions,
//! never put clipboard text or message bodies into egui's shared memory.
use super::*;
use eframe::egui::text::{CCursor, CCursorRange};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Point(usize, usize);

#[derive(Clone, Copy)]
struct Span {
    owner: Id,
    start: Point,
    end: Point,
    dragging: bool,
}

pub(super) struct Selection {
    owner: Id,
    span: Option<Span>,
    pub block: usize,
    pub plain: String,
    pub marked: String,
    pub keyboard: bool,
    last: Option<usize>,
}
fn key() -> Id {
    Id::new("fluent-text-selection")
}
impl Selection {
    pub fn new(ui: &Ui, owner: Id, bounds: Rect) -> Self {
        let mut span = ui
            .data(|d| d.get_temp::<Span>(key()))
            .filter(|s| s.owner == owner);
        let mut keyboard = false;
        if let Some(old) = span.as_mut() {
            if (ui.input(|i| i.pointer.primary_pressed()) && !Popup::is_any_open(ui.ctx()))
                || ui.input(|i| i.key_pressed(Key::Escape) || !i.focused)
            {
                span = None;
                ui.data_mut(|d| d.remove::<Span>(key()));
            } else {
                if !ui.input(|i| i.pointer.primary_down() || i.pointer.primary_released()) {
                    old.dragging = false;
                }
                keyboard = old.start != old.end
                    && ui.is_enabled()
                    && ui.is_rect_visible(bounds)
                    && ui.memory(|m| m.focused().is_none_or(|id| id == owner))
                    && ui.input(|i| {
                        i.events
                            .iter()
                            .any(|e| matches!(e, eframe::egui::Event::Copy))
                    });
            }
        }
        Self {
            owner,
            span,
            block: 0,
            plain: String::new(),
            marked: String::new(),
            keyboard,
            last: None,
        }
    }

    pub fn active(&self) -> bool {
        self.span.is_some()
    }

    pub fn text(
        &mut self,
        ui: &Ui,
        at: Pos2,
        g: &Arc<Galley>,
        heading: u8,
        lang: Option<&str>,
        cell: usize,
    ) {
        let index = self.block * 65_536 + cell;
        let area = Rect::from_min_size(at, g.size());
        let visible = ui.is_rect_visible(area);
        let mut painted = g.clone();
        if visible {
            let hit = ui
                .interact(
                    area,
                    self.owner.with(("select", index)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::Text);
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                let cursor = g.cursor_from_pos(pos - at).index;
                let here = Point(index, cursor);
                if hit.contains_pointer()
                    && ui.is_enabled()
                    && ui.input(|i| i.pointer.primary_pressed())
                {
                    if let Some(id) = ui.memory(|m| m.focused()) {
                        ui.memory_mut(|m| m.surrender_focus(id))
                    }
                    self.span = Some(Span {
                        owner: self.owner,
                        start: here,
                        end: here,
                        dragging: true,
                    });
                }
                if let Some(span) = self.span.as_mut() {
                    if span.dragging
                        && ui.is_enabled()
                        && ui.clip_rect().contains(pos)
                        && (area.contains(pos)
                            || (span.start.0 == index
                                && pos.y >= area.top()
                                && pos.y <= area.bottom()))
                    {
                        span.end = here;
                    }
                    if hit.double_clicked() {
                        let chars: Vec<_> = g.text().chars().collect();
                        let (mut a, mut b) = (cursor, cursor);
                        while a > 0 && !chars[a - 1].is_whitespace() {
                            a -= 1
                        }
                        while b < chars.len() && !chars[b].is_whitespace() {
                            b += 1
                        }
                        span.start = Point(index, a);
                        span.end = Point(index, b);
                    }
                    if hit.triple_clicked() {
                        span.start = Point(index, 0);
                        span.end = Point(index, g.text().chars().count())
                    }
                    ui.data_mut(|d| d.insert_temp(key(), *span));
                }
            }
        }
        if let Some(span) = self.span {
            let lo = span.start.min(span.end);
            let hi = span.start.max(span.end);
            if index >= lo.0 && index <= hi.0 && lo != hi {
                let len = g.text().chars().count();
                let a = if index == lo.0 { lo.1.min(len) } else { 0 };
                let b = if index == hi.0 { hi.1.min(len) } else { len };
                if a < b {
                    let range = CCursorRange::two(CCursor::new(a), CCursor::new(b));
                    if visible {
                        eframe::egui::text_selection::visuals::paint_text_selection(
                            &mut painted,
                            ui.visuals(),
                            &range,
                            None,
                        )
                    }
                    let start = g
                        .text()
                        .char_indices()
                        .nth(a)
                        .map_or(g.text().len(), |(i, _)| i);
                    let end = g
                        .text()
                        .char_indices()
                        .nth(b)
                        .map_or(g.text().len(), |(i, _)| i);
                    let plain = &g.text()[start..end];
                    if let Some(previous) = self.last {
                        let sep = if previous == self.block {
                            if cell % 32 == 1 { "\n" } else { "\t" }
                        } else {
                            "\n\n"
                        };
                        self.plain.push_str(sep);
                        self.marked.push_str(sep);
                    }
                    self.last = Some(self.block);
                    self.plain.push_str(plain);
                    if let Some(lang) = lang {
                        self.marked.push_str(&import::fence(plain, lang))
                    } else {
                        if heading != 0 {
                            self.marked.push_str(&"#".repeat(heading as usize));
                            self.marked.push(' ')
                        }
                        self.marked.push_str(&fragment(g, start..end, heading != 0));
                    }
                }
            }
        }
        if visible {
            ui.painter().galley(at, painted, swatch().text);
        }
    }
}

// Re-close each style at the edge of the selection. Escaping literal Markdown
// prevents text that was originally escaped from acquiring new styling.
fn fragment(g: &Galley, range: std::ops::Range<usize>, heading: bool) -> String {
    let mut result = String::new();
    for span in &g.job.sections {
        let a = range.start.max(span.byte_range.start);
        let b = range.end.min(span.byte_range.end);
        if a >= b {
            continue;
        }
        let fmt = &span.format;
        let text = &g.text()[a..b];
        let strong = !heading
            && fmt.font_id.size > swatch().message_size + 0.25
            && fmt.font_id.family != FontFamily::Monospace;
        let mut marks = Vec::new();
        if strong {
            marks.push("**")
        }
        if fmt.italics {
            marks.push("*")
        }
        if fmt.strikethrough.width > 0. {
            marks.push("~~")
        }
        for mark in &marks {
            result.push_str(mark)
        }
        if fmt.font_id.family == FontFamily::Monospace {
            let delimiter = "`".repeat(
                1 + text
                    .split(|c| c != '`')
                    .map(str::len)
                    .max()
                    .unwrap_or_default(),
            );
            result.push_str(&delimiter);
            result.push_str(text);
            result.push_str(&delimiter);
        } else {
            for c in text.chars() {
                if matches!(c, '*' | '_' | '\\' | '~' | '[' | ']' | '`' | '<' | '|') {
                    result.push('\\')
                }
                result.push(c)
            }
        }
        for mark in marks.iter().rev() {
            result.push_str(mark)
        }
    }
    result
}
