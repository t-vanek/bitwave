//! One rendering path for rooms, direct messages and the composer preview.
//! Markdown is always parsed from the signed source, never stored as HTML.
use super::*;
use eframe::egui::text::LayoutJob;
use pulldown_cmark::{CodeBlockKind, Event as E, Options as Md, Parser, Tag, TagEnd as End};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Options {
    pub preserve: bool,
    pub markdown: bool,
    pub code: bool,
    pub syntax: bool,
    pub toolbar: bool,
    pub pin_tools: bool,
    pub indent: bool,
    pub tables: bool,
    pub preview: bool,
    pub fold: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            preserve: true,
            markdown: true,
            code: true,
            syntax: true,
            toolbar: true,
            pin_tools: false,
            indent: true,
            tables: true,
            preview: true,
            fold: true,
        }
    }
}
impl Options {
    pub fn settings(&mut self, ui: &mut Ui) {
        use settings_ui::{card, heading, hint, switch};
        card(ui, |ui| {
            heading(ui, "Vkládání a rozpoznávání");
            switch(ui, &mut self.preserve, "Zachovat formátování při vložení");
            switch(ui, &mut self.markdown, "Automaticky rozpoznávat Markdown");
            switch(ui, &mut self.code, "Automaticky rozpoznávat kód");
            switch(ui, &mut self.indent, "Zachovat mezery a odsazení");
            switch(ui, &mut self.tables, "Automaticky rozpoznávat tabulky");
            ui.separator();
            heading(ui, "Nástroje editoru");
            switch(ui, &mut self.syntax, "Zvýraznění syntaxe");
            switch(
                ui,
                &mut self.toolbar,
                "Zobrazovat formátování při výběru textu",
            );
            switch(
                ui,
                &mut self.pin_tools,
                "Trvale zobrazovat lištu formátování v editoru",
            );

            switch(ui, &mut self.preview, "Živý náhled formátování");
            ui.separator();
            heading(ui, "Zobrazení zpráv");
            switch(
                ui,
                &mut self.fold,
                "Sbalit dlouhé zprávy přibližně po 14 řádcích",
            );
            hint(
                ui,
                "Platí pro místnosti, soukromé chaty, úpravy a popisky. Tabulky se rozpoznávají podle struktury dat z libovolné aplikace.",
            );
            hint(
                ui,
                "Ctrl + Shift + V vloží původní text. Ctrl + Alt + V nabídne způsoby vložení. Ctrl + B a I zvýrazní výběr, Ctrl + E označí kód.",
            );
        });
    }
}
pub(super) fn parse(text: &str) -> Parser<'_> {
    Parser::new_ext(
        text,
        Md::ENABLE_STRIKETHROUGH | Md::ENABLE_TABLES | Md::ENABLE_TASKLISTS,
    )
}
pub(super) fn styled(s: &str) -> bool {
    s.contains(['*', '`'])
        || s.contains("~~")
        || s.contains("||")
        || s.contains("](")
        || s.contains(" |") && s.contains("---")
        || s.contains('|') && s.contains("\n|")
        || s.contains("<http")
        || s.matches('_').take(2).count() == 2
        || s.lines().any(|line| {
            let l = line.trim_start();
            l.starts_with(['#', '>'])
                || l.starts_with("- ")
                || l.starts_with("+ ")
                || l.starts_with("---")
                || (l.as_bytes().first().is_some_and(u8::is_ascii_digit)
                    && l.trim_start_matches(|c: char| c.is_ascii_digit())
                        .starts_with(". "))
        })
}

fn prose(size: f32, color: Color32) -> TextFormat {
    TextFormat {
        line_height: Some((size * swatch().line_spacing).round()),
        ..TextFormat::simple(FontId::proportional(size), color)
    }
}

fn spacing(blocks: &[Block], i: usize) -> f32 {
    if i == 0 {
        return 0.;
    }
    let scale = swatch().message_size / 16.;
    scale
        * match (&blocks[i - 1], &blocks[i]) {
            (_, Block::Heading(_, n)) => match n {
                1 => 20.,
                2 => 16.,
                _ => 12.,
            },
            (Block::Heading(_, n), _) => match n {
                1 => 8.,
                2 => 6.,
                _ => 5.,
            },
            _ => 10.,
        }
}

enum Block {
    Heading(Arc<Galley>, u8),
    Text(Arc<Galley>),
    Code(blocks::Code),
    Grid(blocks::Grid),
}
impl Block {
    fn height(&self) -> f32 {
        match self {
            Self::Text(t) | Self::Heading(t, _) => t.size().y,
            Self::Code(c) => c.height(),
            Self::Grid(g) => g.height,
        }
    }
}
// The preview is derived locally. Do not fetch a page, resolve a host,
// reveal a spoiler or display a URL's credentials or query in the card.
fn address(raw: &str) -> Option<reqwest::Url> {
    if raw.len() > 4096 || raw.contains("||") || raw.contains('`') {
        return None;
    }
    let token = raw
        .split_whitespace()
        .find(|t| t.starts_with("https://") || t.starts_with("http://"))?;
    let token = token.trim_end_matches(['.', ',', '!']);
    if !import::safe_url(token) {
        return None;
    }
    let url = reqwest::Url::parse(token).ok()?;
    (url.host_str().is_some() && url.username().is_empty() && url.password().is_none())
        .then_some(url)
}
// The cache belongs to one open conversation. Keep geometry only while the
// message remains in the current page. Selection, folding and receipts stay live.
#[derive(Default)]
pub(super) struct Layouts {
    entries: std::collections::HashMap<Id, Entry>,
    atlas: Option<Arc<Galley>>,
    style: Option<Id>,
    bytes: usize,
    generation: u64,
    hits: u64,
    misses: u64,
}

struct Entry {
    source: Box<str>,
    base: Document,
    color: Color32,
    signed: bool,
    revealed: bool,
    generation: u64,
}

impl Layouts {
    pub fn begin(&mut self, ui: &Ui) {
        let s = swatch();
        let style = Id::new((
            s.text,
            s.sub,
            s.input,
            s.accent,
            s.message_size.to_bits(),
            s.line_spacing.to_bits(),
            ui.ctx().pixels_per_point().to_bits(),
            &ui.style().text_styles[&TextStyle::Heading].family,
        ));
        // A galley contains UVs in egui's font atlas. egui retains a job used
        // every pass but replaces its Arc when rebuilding fonts or the atlas.
        let atlas =
            ui.painter()
                .layout_no_wrap("Aa".into(), FontId::proportional(14.), Color32::WHITE);
        if self.style != Some(style)
            || self
                .atlas
                .as_ref()
                .is_none_or(|old| !Arc::ptr_eq(old, &atlas))
        {
            self.entries.clear();
            self.bytes = 0;
            self.style = Some(style);
            self.atlas = Some(atlas);
        }
        self.generation = self.generation.wrapping_add(1);
        self.hits = 0;
        self.misses = 0;
    }

    pub fn finish(&mut self, ui: &Ui, start: Instant) {
        self.entries.retain(|_, entry| {
            let keep = entry.generation == self.generation;
            if !keep {
                self.bytes -= entry.source.len();
            }
            keep
        });
        super::chat_render::record_layout(ui, self.hits, self.misses, start.elapsed());
    }

    #[allow(clippy::too_many_arguments)]
    pub fn get(
        &mut self,
        ui: &Ui,
        id: Id,
        raw: &str,
        color: Color32,
        width: f32,
        opts: Options,
        signed: bool,
    ) -> Document {
        let width = width.max(32.);
        if let Some(e) = self.entries.get_mut(&id) {
            if e.base.max_width == width
                && e.color == color
                && e.signed == signed
                && e.base.opts == opts
                && e.source.as_ref() == raw
                && (!e.base.spoilers || e.revealed == revealed(ui, id))
                && e.base.blocks.iter().enumerate().all(|(i, b)| match b {
                    Block::Code(c) => c.current(ui, id.with(i)),
                    _ => true,
                })
            {
                self.hits += 1;
                e.generation = self.generation;
                return e.base.clone();
            }
            self.bytes -= e.source.len();
            self.entries.remove(&id);
        }
        self.misses += 1;
        let doc = Document::new(ui, id, raw, color, width, opts, signed);
        // Keep pathological pastes out of the long-lived galley set.
        if self.entries.len() < 96
            && raw.len() <= 8192
            && self.bytes + raw.len() <= 64 * 1024
            && doc.blocks.len() <= 96
        {
            self.bytes += raw.len();
            self.entries.insert(
                id,
                Entry {
                    source: raw.into(),
                    color,
                    signed,
                    revealed: doc.spoilers && revealed(ui, id),
                    base: doc.clone(),
                    generation: self.generation,
                },
            );
        }
        doc
    }
}

fn revealed(ui: &Ui, id: Id) -> bool {
    ui.data(|d| d.get_temp::<bool>(id.with("reveal")).unwrap_or_default())
}

#[derive(Clone)]
pub(super) struct Document {
    id: Id,
    blocks: Arc<[Block]>,
    bounds: Vec2,
    card: Option<reqwest::Url>,
    show_card: bool,
    max_width: f32,
    markdown: bool,
    spoilers: bool,
    view: Option<reading::View>,
    opts: Options,
}
impl Document {
    pub fn is_folded(&self) -> bool {
        self.view.is_some_and(|v| v.folded || v.progress < 1.)
    }
    pub fn size(&self) -> Vec2 {
        self.bounds
    }
    pub fn new(
        ui: &Ui,
        id: Id,
        raw: &str,
        color: Color32,
        width: f32,
        opts: Options,
        signed: bool,
    ) -> Self {
        let width = width.max(32.);
        let size = swatch().message_size;
        let plain = || {
            let mut job = LayoutJob::default();
            job.wrap.max_width = width;
            crate::emoji::append(&mut job, raw, prose(size, color));
            let g = ui.painter().layout_job(job);
            Self {
                id,
                blocks: Arc::from([Block::Text(g.clone())]),
                bounds: g.size(),
                card: address(raw),
                show_card: false,
                max_width: width,
                markdown: false,
                spoilers: false,
                view: None,
                opts,
            }
        };
        if !signed || !opts.markdown || !styled(raw) || raw.len() > 4 * CHAT_LIMIT {
            return plain();
        }
        let mut blocks = Vec::new();
        let mut job = LayoutJob::default();
        let mut code = None::<(String, String)>;
        let mut grid = None::<Vec<Vec<LayoutJob>>>;
        let mut header = false;
        let mut lists = Vec::new();
        let mut styles = Vec::new();
        let mut fmt = prose(size, color);
        let strong = ui.style().text_styles[&TextStyle::Heading].family.clone();
        let flush = |blocks: &mut Vec<Block>, job: &mut LayoutJob| {
            if !job.text.is_empty() {
                job.wrap.max_width = width;
                blocks.push(Block::Text(ui.painter().layout_job(std::mem::take(job))));
            }
        };
        let mut spoilers = false;
        let mut concealed = false;
        let reveal = revealed(ui, id);
        let mut link = None;
        let mut cells = 0;
        let mut previous = None;
        let mut heading = 0;
        for (index, (ev, range)) in parse(raw).into_offset_iter().enumerate() {
            if index > 12000
                || blocks.len() > 192
                || styles.len() > 48
                || lists.len() > 32
                || cells > 1024
            {
                return plain();
            }
            if let Some((_, body)) = &mut code {
                match ev {
                    E::End(End::CodeBlock) => {
                        let (lang, body) = code.take().unwrap();
                        let c = blocks::Code::new(ui, id.with(blocks.len()), body, lang, opts);
                        blocks.push(Block::Code(c));
                    }
                    E::Text(t) => body.push_str(&t),
                    _ => {}
                }
                continue;
            }
            match ev {
                E::Start(Tag::CodeBlock(kind)) => {
                    previous = None;
                    flush(&mut blocks, &mut job);
                    let lang = match kind {
                        CodeBlockKind::Fenced(s) => s
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .chars()
                            .take(24)
                            .collect(),
                        _ => String::new(),
                    };
                    code = Some((lang, String::new()));
                }
                E::Start(Tag::Table(cols)) => {
                    previous = None;
                    if cols.len() > 32 {
                        return plain();
                    }
                    flush(&mut blocks, &mut job);
                    grid = Some(Vec::new());
                }
                E::Start(t @ (Tag::TableHead | Tag::TableRow)) => {
                    header = matches!(t, Tag::TableHead);
                    if let Some(g) = grid.as_mut() {
                        g.push(Vec::new())
                    }
                }
                E::End(End::TableCell) => {
                    cells += 1;
                    if let Some(row) = grid.as_mut().and_then(|g| g.last_mut()) {
                        row.push(std::mem::take(&mut job))
                    }
                }
                E::End(End::Table) => {
                    blocks.push(Block::Grid(blocks::Grid::new(
                        ui,
                        grid.take().unwrap_or_default(),
                        width,
                    )));
                    header = false
                }
                E::Start(Tag::List(n)) => {
                    previous = None;
                    lists.push(n)
                }
                E::End(End::List(_)) => {
                    lists.pop();
                }
                E::Start(Tag::Item) => {
                    if !job.text.is_empty() && !job.text.ends_with('\n') {
                        job.append("\n", 0., fmt.clone())
                    }
                    let prefix = match lists.last_mut() {
                        Some(Some(n)) => {
                            let s = format!("{n}. ");
                            *n = n.saturating_add(1);
                            s
                        }
                        _ => "• ".into(),
                    };
                    job.append(
                        &prefix,
                        14. * lists.len().saturating_sub(1) as f32,
                        fmt.clone(),
                    )
                }
                E::Start(Tag::Paragraph) if lists.is_empty() && grid.is_none() => {
                    flush(&mut blocks, &mut job);
                    if let Some(end) = previous.take() {
                        let lines = raw
                            .get(end..range.start)
                            .unwrap_or_default()
                            .bytes()
                            .filter(|&b| b == b'\n')
                            .count();
                        if lines > 1 {
                            job.append(&"\n".repeat(lines - 1), 0., fmt.clone())
                        }
                    }
                }
                E::End(End::Paragraph) if lists.is_empty() && grid.is_none() => {
                    flush(&mut blocks, &mut job);
                    previous = Some(range.end);
                }
                E::Start(
                    t @ (Tag::Strong
                    | Tag::Heading { .. }
                    | Tag::Emphasis
                    | Tag::Strikethrough
                    | Tag::BlockQuote(_)
                    | Tag::Link { .. }),
                ) => {
                    styles.push(fmt.clone());
                    match t {
                        Tag::Heading { level, .. } => {
                            flush(&mut blocks, &mut job);
                            heading = level as u8;
                            let points = match heading {
                                1 => 24.,
                                2 => 21.,
                                3 => 18.,
                                _ => 16.,
                            } * (size / 16.);
                            let bold = FontFamily::Name("BitWave Bold".into());
                            let family = if heading == 1
                                && ui.fonts(|f| f.definitions().families.contains_key(&bold))
                            {
                                bold
                            } else {
                                strong.clone()
                            };
                            fmt.font_id = FontId::new(points, family);
                            fmt.line_height = Some((points * 1.22).round());
                        }
                        Tag::Strong => {
                            fmt.font_id.family = strong.clone();
                            fmt.font_id.size += 0.6;
                        }
                        Tag::Emphasis => fmt.italics = true,
                        Tag::Strikethrough => fmt.strikethrough = Stroke::new(1.25_f32, color),
                        Tag::BlockQuote(_) => {
                            if !job.text.is_empty() {
                                job.append("\n", 0., fmt.clone())
                            }
                            fmt.color = swatch().sub;
                            job.append(
                                "▏ ",
                                0.,
                                TextFormat::simple(FontId::proportional(size), swatch().accent),
                            );
                        }
                        Tag::Link { dest_url, .. } if import::safe_url(&dest_url) => {
                            fmt.color = swatch().accent;
                            fmt.underline = Stroke::new(1_f32, fmt.color);
                            link = Some(dest_url);
                        }
                        _ => {}
                    }
                }
                E::End(
                    t @ (End::Heading(_)
                    | End::Strong
                    | End::Emphasis
                    | End::Strikethrough
                    | End::BlockQuote(_)
                    | End::Link),
                ) => {
                    if matches!(t, End::Heading(_)) {
                        if !job.text.is_empty() {
                            job.wrap.max_width = width;
                            blocks.push(Block::Heading(
                                ui.painter().layout_job(std::mem::take(&mut job)),
                                heading,
                            ));
                        }
                        previous = Some(range.end);
                    }
                    if let Some(old) = styles.pop() {
                        fmt = old
                    }
                    if t == End::Link
                        && let Some(url) = link.take()
                        && (!concealed || reveal)
                        && !job.text.ends_with(url.as_ref())
                    {
                        job.append(
                            &format!(" ({url})"),
                            0.,
                            TextFormat::simple(FontId::proportional(size - 1.), swatch().accent),
                        )
                    }
                }
                E::Text(t) | E::Html(t) | E::InlineHtml(t) => {
                    let mut style = fmt.clone();
                    if header {
                        style.font_id.family = strong.clone()
                    }
                    if t.contains("||")
                        && (concealed || raw[range.start..].matches("||").take(2).count() == 2)
                    {
                        spoilers = true;
                        for (i, s) in t.split("||").enumerate() {
                            if i > 0 {
                                concealed = !concealed;
                                if concealed && !reveal {
                                    job.append(" ▪▪▪ ", 0., style.clone())
                                }
                            }
                            if !concealed || reveal {
                                crate::emoji::append(&mut job, s, style.clone())
                            }
                        }
                    } else if !concealed || reveal {
                        crate::emoji::append(&mut job, &t, style)
                    }
                }
                E::Code(text) if !concealed || reveal => {
                    let mut style = fmt.clone();
                    style.font_id = FontId::monospace(size - 1.);
                    style.background = swatch().input;
                    style.color = swatch().accent;
                    job.append(&text, 0., style)
                }
                E::SoftBreak | E::HardBreak => job.append("\n", 0., fmt.clone()),
                E::Rule => job.append("\n────────\n", 0., fmt.clone()),
                E::TaskListMarker(done) => {
                    job.append(if done { "☑ " } else { "☐ " }, 0., fmt.clone())
                }
                _ => {}
            }
            if job.text.len() > 6 * CHAT_LIMIT {
                return plain();
            }
        }
        flush(&mut blocks, &mut job);
        if blocks.is_empty() {
            return plain();
        }
        let mut bounds = Vec2::ZERO;
        for (i, b) in blocks.iter().enumerate() {
            bounds.y += spacing(&blocks, i);
            bounds.x = bounds
                .x
                .max(if let Block::Text(g) | Block::Heading(g, _) = b {
                    g.size().x
                } else {
                    width
                });
            bounds.y += b.height()
        }
        if spoilers {
            bounds.x = bounds.x.max(width.min(138.));
            bounds.y += 28.
        }
        Self {
            id,
            blocks: blocks.into(),
            bounds,
            card: address(raw),
            show_card: false,
            max_width: width,
            markdown: true,
            spoilers,
            view: None,
            opts,
        }
    }

    pub fn chat(mut self, ui: &Ui) -> Self {
        self = self.folded(ui);
        if self.card.is_some() && self.max_width >= 180. && self.view.is_none() {
            self.bounds.y += 63.;
            self.bounds.x = self.bounds.x.max(self.max_width.min(328.));
            self.show_card = true;
        }
        self
    }
    fn folded(mut self, ui: &Ui) -> Self {
        if !self.opts.fold {
            return self;
        }
        let mut rows = 0usize;
        let mut y = 0.;
        let mut cut = None;
        let mut boundary = None;
        for (i, b) in self.blocks.iter().enumerate() {
            y += spacing(&self.blocks, i);
            if let Block::Text(g) | Block::Heading(g, _) = b {
                for row in &g.rows {
                    rows += 1;
                    if rows == 14 {
                        cut = Some((y + row.pos.y + row.size.y, rows));
                    }
                }
            }
            y += b.height();
            // Prefer a complete paragraph. Never finish a preview on a
            // heading with its explanation below the fold.
            if (10..=14).contains(&rows) && matches!(b, Block::Text(_)) {
                boundary = Some((y, rows));
            }
        }
        if let Some((at, _)) = cut.filter(|(h, _)| self.bounds.y > *h + 4.) {
            let (end, shown) = boundary.unwrap_or((at, 14));
            let view =
                reading::View::new(ui, self.id, self.bounds.y, end, rows.saturating_sub(shown));
            self.bounds.x = self.bounds.x.max(self.max_width.min(194.));
            self.bounds.y = view.height + 37.;
            self.view = Some(view);
        }
        self
    }

    pub fn collapse_top(&self, ui: &Ui, at: Pos2) {
        if let Some(v) = self.view
            && !v.folded
            && ui.clip_rect().contains(at)
        {
            let key = self.id.with("collapse-top");
            let r = Rect::from_center_size(at, vec2(23., 23.));
            let hit = ui
                .interact(r, key, Sense::click())
                .on_hover_text("Sbalit zprávu")
                .on_hover_cursor(CursorIcon::PointingHand);
            hit.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), "Sbalit zprávu")
            });
            let (fill, border) =
                controls::interaction(&hit, Color32::TRANSPARENT, Color32::TRANSPARENT);
            ui.painter()
                .rect(r, 5, fill, Stroke::new(1_f32, border), StrokeKind::Inside);
            controls::reveal(ui.painter(), &hit, r);
            let c = if hit.hovered() || hit.has_focus() {
                swatch().accent
            } else {
                swatch().sub
            };
            ui.painter().add(Shape::line(
                vec![at + vec2(-5., 2.), at - vec2(0., 3.), at + vec2(5., 2.)],
                Stroke::new(1.7_f32, c),
            ));
            if hit.clicked() {
                ui.data_mut(|d| {
                    d.insert_temp(self.id.with("expanded"), false);
                    d.insert_temp(ui.id().with("preserve-row"), true)
                });
                ui.ctx().request_repaint();
            }
        }
    }

    pub fn show(&self, ui: &mut Ui, at: Pos2, source: &str, roster: Option<&mentions::Roster>) {
        self.render(ui, at, source, roster, None);
    }

    pub fn render(
        &self,
        ui: &mut Ui,
        at: Pos2,
        source: &str,
        roster: Option<&mentions::Roster>,
        actions: Option<reading::Actions>,
    ) -> Option<reading::Command> {
        let mut y = at.y;
        let bounds = Rect::from_min_size(at, self.bounds);
        let owner = ui.id();
        let mut layer = ui.new_child(UiBuilder::new().id_salt(self.id).max_rect(bounds));
        let content = bounds.with_max_y(
            at.y + self
                .view
                .map_or(self.bounds.y - if self.show_card { 63. } else { 0. }, |v| {
                    v.height
                }),
        );
        let clip = ui.clip_rect();
        layer.set_clip_rect(content.intersect(clip));
        let ui = &mut layer;
        let mut selection = selection::Selection::new(ui, self.id.with(("range", source)), content);
        for (i, block) in self.blocks.iter().enumerate() {
            y += spacing(&self.blocks, i);
            let r = rect(at.x, y, self.bounds.x, block.height());
            y += block.height();
            if r.top() >= content.bottom() {
                break;
            }
            if !ui.is_rect_visible(r) && !selection.active() {
                continue;
            }
            let id = self.id.with(i);
            selection.block = i;
            match block {
                Block::Text(g) | Block::Heading(g, _) => {
                    if let Some(roster) = roster {
                        roster.highlight(ui.painter(), r.min, g)
                    }
                    let level = if let Block::Heading(_, n) = block {
                        *n
                    } else {
                        0
                    };
                    selection.text(ui, r.min, g, level, None, 0);
                    if ui.is_rect_visible(r) {
                        crate::emoji::overlay(ui.painter(), r.min, g, swatch().message_size)
                    }
                }
                Block::Code(c) => c.paint(ui, id, r, &mut selection),
                Block::Grid(g) => g.paint(ui, id, r, &mut selection),
            }
        }
        if self.spoilers && self.view.is_none_or(|v| !v.folded) {
            let key = self.id.with("reveal");
            let visible = ui.data(|d| d.get_temp::<bool>(key).unwrap_or_default());
            if ui
                .place(
                    rect(at.x, y + 2., self.bounds.x.min(138.), 24.),
                    controls::secondary(if visible {
                        "Skrýt spoiler"
                    } else {
                        "Zobrazit spoiler"
                    }),
                )
                .clicked()
            {
                ui.data_mut(|d| d.insert_temp(key, !visible));
            }
        }
        ui.set_clip_rect(clip);
        if self.show_card
            && let Some(url) = self.card.as_ref()
        {
            let s = swatch();
            let tile = rect(
                bounds.left(),
                bounds.bottom() - 56.,
                bounds.width().min(384.),
                54.,
            );
            ui.painter().rect_filled(tile, 8, s.field);
            ui.painter()
                .rect_filled(tile.with_max_x(tile.left() + 3.), 2, s.accent);
            let area = tile.shrink2(vec2(12., 4.)).with_max_x(tile.right() - 41.);
            fit_text(
                ui.painter(),
                area.with_max_y(area.center().y),
                url.host_str().unwrap_or_default(),
                15.,
                s.accent,
            );
            fit_text(
                ui.painter(),
                area.with_min_y(area.center().y),
                if url.path() == "/" {
                    "Webová stránka"
                } else {
                    url.path()
                },
                13.,
                s.sub,
            );
            let copy = Rect::from_center_size(tile.right_center() - vec2(21., 0.), vec2(33., 33.));
            if icon_button(
                ui,
                copy,
                Icon::Copy,
                "Kopírovat adresu · náhled je vytvořen místně",
                s.field,
                s.sub,
            ) {
                ui.ctx().copy_text(url.as_str().to_string());
                paste::feedback(ui.ctx());
            }
        }
        if let Some(view) = self.view {
            view.footer(ui, self.id, bounds, owner);
        }
        if source.is_empty() {
            return None;
        }
        reading::menu(
            ui,
            self.id,
            content,
            source,
            self.markdown,
            &selection,
            actions,
        )
    }
}

#[test]
fn chat_layout_identity_and_retention() {
    let ctx = Context::default();
    let mut cache = Layouts::default();
    let id = Id::new("cached");
    let run =
        |cache: &mut Layouts, raw: &str, width: f32, opts: Options, signed: bool, dpi: f32| {
            let mut input = RawInput::default();
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(dpi);
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    cache.begin(ui);
                    let _ = cache.get(ui, id, raw, Color32::WHITE, width, opts, signed);
                    cache.finish(ui, Instant::now());
                });
            });
            cache.hits
        };
    let text = "**Tajné** ||schovat||";
    let opts = Options::default();
    assert_eq!(run(&mut cache, text, 317., opts, true, 1.), 0);
    assert_eq!(run(&mut cache, text, 317., opts, true, 1.), 1);
    ctx.data_mut(|d| d.insert_temp(id.with("reveal"), true));
    assert_eq!(run(&mut cache, text, 317., opts, true, 1.), 0);
    assert_eq!(run(&mut cache, text, 201., opts, true, 1.), 0);
    assert_eq!(run(&mut cache, text, 201., opts, true, 1.5), 0);
    assert_eq!(run(&mut cache, text, 201., opts, false, 1.5), 0);
    assert_eq!(run(&mut cache, "upraveno", 201., opts, false, 1.5), 0);
    assert_eq!(run(&mut cache, "upraveno", 201., opts, false, 1.5), 1);
    assert_eq!(
        run(
            &mut cache,
            "upraveno",
            201.,
            Options {
                syntax: false,
                ..opts
            },
            false,
            1.5
        ),
        0
    );
    let code = format!("```rust\n{}```", "let x = 1;\n".repeat(40));
    assert_eq!(run(&mut cache, &code, 201., opts, true, 1.5), 0);
    assert_eq!(run(&mut cache, &code, 201., opts, true, 1.5), 1);
    ctx.data_mut(|d| d.insert_temp(id.with(0usize), true));
    assert_eq!(run(&mut cache, &code, 201., opts, true, 1.5), 0);
    run(&mut cache, &"z".repeat(8193), 201., opts, true, 1.);
    assert!(cache.entries.is_empty() && cache.bytes == 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn link_cards_are_local_and_skip_hidden_credentials() {
        assert_eq!(
            address("Odkaz https://example.org/x?a=1")
                .unwrap()
                .host_str(),
            Some("example.org")
        );
        for text in [
            "file:///tmp/test",
            "https://user:pass@example.org",
            "|| https://example.org ||",
            "`https://example.org`",
        ] {
            assert!(address(text).is_none());
        }
    }
    #[test]
    fn folding_reserves_button_width_and_honors_settings() {
        let ctx = Context::default();
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                for width in [62., 160., 430.] {
                    for n in [14, 15] {
                        let raw = vec!["x"; n].join("\n");
                        let make = |fold| {
                            Document::new(
                                ui,
                                Id::new(("lines", n)),
                                &raw,
                                Color32::WHITE,
                                width,
                                Options {
                                    fold,
                                    ..Options::default()
                                },
                                false,
                            )
                            .chat(ui)
                        };
                        let doc = make(true);
                        assert_eq!(doc.view.is_some(), n > 14);
                        assert!(make(false).view.is_none());
                        if let Some(view) = doc.view {
                            assert!(view.folded);
                            assert_eq!(doc.size().x, width.min(194.));
                        }
                    }
                }
            });
        });
    }
    #[test]
    fn render_markdown_and_legacy_in_narrow_chat() {
        let ctx = Context::default();
        let _=ctx.run(RawInput::default(),|ctx|{
            CentralPanel::default().show(ctx,|ui|{
                let raw="# Test\n\n**čau** 😀 a *kurzíva* ~~ne~~ ||**tajné**||\n\n```rust\nfn main() {\n    run();\n}\n```\n\n|A|B|\n|---|---|\n|1|2|";
                let opts=Options::default();
                let plain=Document::new(ui,Id::new("legacy"),raw,Color32::WHITE,188.,opts,false);
                assert!(matches!(&plain.blocks[..],[Block::Text(g)] if g.text()==raw));
                let doc=Document::new(ui,Id::new("render"),raw,Color32::WHITE,188.,opts,true);
                assert!(matches!(&doc.blocks[..],[Block::Heading(_,1),Block::Text(g),Block::Code(_),Block::Grid(_)] if g.text().contains("čau")&&!g.text().contains("**")&&!g.text().contains("tajné")));
                assert!(doc.bounds.y>110.&&doc.bounds.x<=189.);
                doc.show(ui,pos2(10.,10.),raw,None);
            });
        });
    }
}
