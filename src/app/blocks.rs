//! Measured blocks for the fixed-width chat, DM and preview layouts.
use super::*;
use eframe::egui::text::LayoutJob;
use std::sync::Arc;

fn syntax(s: &str, lang: &str, highlight: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    let font = FontId::monospace(14.);
    if !highlight || lang.is_empty() || lang == "text" {
        job.append(s, 0., TextFormat::simple(font, swatch().text));
        return job;
    }
    let mut rest = s;
    let mut parts = 0;
    while !rest.is_empty() {
        let c = rest.chars().next().unwrap();
        let (n, color) = if rest.starts_with("//")
            || c == '#' && matches!(lang, "python" | "py" | "powershell" | "bash" | "sh")
            || lang == "sql" && rest.starts_with("--")
        {
            (rest.find('\n').unwrap_or(rest.len()), swatch().sub)
        } else if matches!(c, '"' | '\'' | '`') {
            let mut escaped = false;
            let mut end = rest.len();
            for (i, d) in rest.char_indices().skip(1) {
                if d == '\n' || d == c && !escaped {
                    end = i + d.len_utf8();
                    break;
                }
                escaped = d == '\\' && !escaped;
            }
            (end, AMBER)
        } else if c.is_alphanumeric() || c == '_' {
            let end = rest
                .find(|x: char| !x.is_alphanumeric() && x != '_')
                .unwrap_or(rest.len());
            let token = &rest[..end];
            let color = if c.is_ascii_digit() {
                IRIS
            } else if matches!(
                token,
                "fn" | "async"
                    | "await"
                    | "let"
                    | "mut"
                    | "pub"
                    | "impl"
                    | "struct"
                    | "enum"
                    | "const"
                    | "use"
                    | "true"
                    | "false"
                    | "null"
                    | "None"
                    | "if"
                    | "elif"
                    | "else"
                    | "for"
                    | "while"
                    | "loop"
                    | "in"
                    | "return"
                    | "match"
                    | "case"
                    | "break"
                    | "continue"
                    | "var"
                    | "function"
                    | "class"
                    | "def"
                    | "import"
                    | "from"
                    | "static"
                    | "public"
                    | "private"
                    | "void"
                    | "new"
                    | "using"
                    | "try"
                    | "catch"
                    | "SELECT"
                    | "FROM"
                    | "WHERE"
                    | "AND"
                    | "OR"
                    | "INSERT"
                    | "UPDATE"
                    | "DELETE"
                    | "JOIN"
            ) {
                swatch().accent
            } else if rest[end..].starts_with('(') {
                IRIS
            } else {
                swatch().text
            };
            (end, color)
        } else {
            (c.len_utf8(), swatch().text)
        };
        job.append(&rest[..n], 0., TextFormat::simple(font.clone(), color));
        rest = &rest[n..];
        parts += 1;
        if parts >= 4096 {
            job.append(rest, 0., TextFormat::simple(font.clone(), swatch().text));
            break;
        }
    }
    job
}

pub(super) struct Code {
    raw: String,
    lang: String,
    body: Arc<Galley>,
    numbers: Arc<Galley>,
    lines: usize,
    folded: bool,
}
impl Code {
    pub fn current(&self, ui: &Ui, id: Id) -> bool {
        self.lines <= 14 || self.folded != ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default())
    }

    pub fn new(ui: &Ui, id: Id, mut raw: String, mut lang: String, opts: rich::Options) -> Self {
        // A fenced block includes the separator before the closing fence.
        if raw.ends_with('\n') {
            raw.pop();
        }
        if lang.is_empty() && opts.code {
            lang = import::language(&raw).into()
        }
        let lines = raw.split('\n').count();
        let folded = lines > 14 && !ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
        let shown = if folded {
            raw.match_indices('\n')
                .nth(9)
                .map_or(raw.as_str(), |(i, _)| &raw[..i])
        } else {
            &raw
        };
        let body = ui.painter().layout_job(syntax(shown, &lang, opts.syntax));
        let nums = (1..=shown.split('\n').count())
            .map(|i| format!("{i:>3}"))
            .collect::<Vec<_>>()
            .join("\n");
        let numbers = ui
            .painter()
            .layout_no_wrap(nums, FontId::monospace(14.), swatch().sub);
        Self {
            raw,
            lang,
            body,
            numbers,
            lines,
            folded,
        }
    }
    pub fn height(&self) -> f32 {
        self.body.size().y.max(self.numbers.size().y) + 53. + if self.lines > 14 { 30. } else { 0. }
    }
    pub fn paint(&self, ui: &mut Ui, id: Id, r: Rect, sel: &mut selection::Selection) {
        let s = swatch();
        panel(ui.painter(), r, 5, s.input, s.border);
        let label = if self.lang.is_empty() {
            "Kód"
        } else {
            &self.lang
        };
        let compact = r.width() < 155.;
        let cw = if compact { 30. } else { 86. };
        fit_text(
            ui.painter(),
            rect(r.left() + 9., r.top(), (r.width() - cw - 16.).max(1.), 30.),
            label,
            13.,
            s.accent,
        );
        let copy = controls::flat_button(ui, false, |ui| {
            ui.place(
                rect(r.right() - cw - 3., r.top() + 3., cw, 24.),
                Button::new(if compact { "⧉" } else { "Kopírovat" }).frame(false),
            )
        })
        .on_hover_text("Kopírovat kód bez čísel řádků");
        if copy.clicked() {
            ui.ctx().copy_text(self.raw.clone())
        }
        let area = rect(
            r.left() + 5.,
            r.top() + 32.,
            (r.width() - 10.).max(1.),
            self.height() - 33. - if self.lines > 14 { 30. } else { 0. },
        );
        scroll(ui, id, area, |ui| {
            ui.horizontal_top(|ui| {
                ui.add(
                    Label::new(self.numbers.clone())
                        .selectable(false)
                        .wrap_mode(TextWrapMode::Extend),
                );
                let (r, _) = ui.allocate_exact_size(self.body.size(), Sense::hover());
                sel.text(ui, r.min, &self.body, 0, Some(&self.lang), 0);
            });
        });
        if self.lines > 14 {
            let label = if self.folded {
                format!("Rozbalit · {} řádků", self.lines)
            } else {
                "Sbalit kód".into()
            };
            if controls::flat_button(ui, false, |ui| {
                ui.place(
                    rect(r.left() + 3., r.bottom() - 29., r.width() - 6., 26.),
                    Button::new(label).frame(false),
                )
            })
            .clicked()
            {
                ui.data_mut(|d| d.insert_temp(id, self.folded));
                ui.ctx().request_repaint();
            }
        }
    }
}

fn scroll(ui: &mut Ui, id: Id, area: Rect, paint: impl FnOnce(&mut Ui)) {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(area)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(area.intersect(ui.clip_rect()));
    child.spacing_mut().scroll.floating = true;
    ScrollArea::horizontal()
        .id_salt("wide")
        .min_scrolled_width(1.)
        .max_width(area.width())
        .auto_shrink([false, true])
        .show(&mut child, paint);
}

pub(super) struct Grid {
    rows: Vec<(f32, Vec<Arc<Galley>>)>,
    width: f32,
    pub height: f32,
}
impl Grid {
    pub fn new(ui: &Ui, rows: Vec<Vec<LayoutJob>>, max: f32) -> Self {
        let n = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let width = (max / n as f32).clamp(98., 300.);
        let mut height = 10.;
        let rows = rows
            .into_iter()
            .map(|row| {
                let mut h = 28f32;
                let row = row
                    .into_iter()
                    .map(|mut cell| {
                        cell.wrap.max_width = width - 16.;
                        let g = ui.painter().layout_job(cell);
                        h = h.max(g.size().y + 10.);
                        g
                    })
                    .collect();
                height += h;
                (h, row)
            })
            .collect();
        Self {
            rows,
            width,
            height,
        }
    }
    pub fn paint(&self, ui: &mut Ui, id: Id, r: Rect, sel: &mut selection::Selection) {
        scroll(ui, id, r, |ui| {
            let n = self.rows.iter().map(|r| r.1.len()).max().unwrap_or(1);
            let (area, _) =
                ui.allocate_exact_size(vec2(n as f32 * self.width, self.height), Sense::hover());
            let mut y = area.top();
            for (i, (h, row)) in self.rows.iter().enumerate() {
                for (j, galley) in row.iter().enumerate() {
                    let cell = rect(area.left() + j as f32 * self.width, y, self.width, *h);
                    if !ui.is_rect_visible(cell) {
                        continue;
                    }
                    panel(
                        ui.painter(),
                        cell,
                        0,
                        if i == 0 {
                            swatch().selected
                        } else {
                            swatch().input
                        },
                        swatch().border,
                    );
                    let pos = cell.min + vec2(8., 5.);
                    sel.text(ui, pos, galley, 0, None, 1 + i * 32 + j);
                    crate::emoji::overlay(ui.painter(), pos, galley, swatch().message_size);
                }
                y += h;
            }
        })
    }
}
