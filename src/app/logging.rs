use super::*;
mod options;
use event_log::Period;

use crate::{event_log, journal};
use std::sync::mpsc;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Category {
    #[default]
    Startup,
    Network,
    Audio,
    Video,
    Chat,
    Storage,
    Security,
    Updates,
    Crashes,
    Performance,
    Combined,
}

impl Category {
    const ALL: [Self; 11] = [
        Self::Startup,
        Self::Network,
        Self::Audio,
        Self::Video,
        Self::Chat,
        Self::Storage,
        Self::Security,
        Self::Updates,
        Self::Crashes,
        Self::Performance,
        Self::Combined,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Startup => "Spuštění",
            Self::Network => "Síť",
            Self::Audio => "Zvuk",
            Self::Video => "Video a sdílení",
            Self::Chat => "Chat a soubory",
            Self::Storage => "Úložiště",
            Self::Security => "Zabezpečení",
            Self::Updates => journal::UPDATES,
            Self::Crashes => "Pády a výjimky",
            Self::Performance => "Výkon",
            Self::Combined => "Všechny oblasti",
        }
    }

    pub(super) fn record(self, message: &'static str) {
        event_log::record(self.label(), "INFO", message);
    }
    pub(super) fn error(self, message: &'static str) {
        event_log::record(self.label(), "ERROR", message);
    }
    pub(super) fn warn(self, message: &'static str) {
        event_log::record(self.label(), "WARN", message);
    }
}

const LEVELS: [(&str, &str); 5] = [
    ("", "Vše"),
    ("INFO", "Informace"),
    ("WARN", "Varování"),
    ("ERROR", "Chyby"),
    ("DEBUG", "Detail"),
];
const PAGE: usize = 25;

#[derive(Default)]
struct Filter {
    query: String,
    session: Option<String>,
    level: usize,
    page: usize,
}

fn select<'a>(
    data: &'a str,
    category: Category,
    query: &str,
) -> impl Iterator<Item = (&'a str, &'a str)> {
    let query = settings_nav::fold(query.trim());
    data.lines().rev().filter_map(move |line| {
        let mut fields = line.splitn(6, '\t');
        let severity = fields.nth(1)?;
        let area = fields.next()?;
        ((category == Category::Combined || area == category.label())
            && fields.nth(2).is_some()
            && (query.is_empty() || settings_nav::fold(line).contains(&query)))
        .then_some((line, severity))
    })
}

pub(super) fn update_history(data: &str) -> String {
    select(data, Category::Updates, "")
        .take(20)
        .map(|(line, _)| line)
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Default)]
pub(super) struct Viewer {
    source: Category,
    options: options::Options,
    period: Period,
    live: bool,
    more_filters: bool,
    updated: Option<Instant>,
    revision: usize,
    sessions: Vec<String>,
    last_section: usize,
    pub(super) go_events: bool,
    filters: [Filter; Category::ALL.len()],
    pending: Option<mpsc::Receiver<std::io::Result<String>>>,
    data: String,
    results: Vec<std::ops::Range<usize>>,
    totals: [usize; LEVELS.len()],
    expanded: Option<usize>,
    scroll_to_top: bool,
    failed: bool,
}

impl Viewer {
    pub(super) fn release(&mut self) {
        self.options.cancel();
        self.pending = None;
        self.data = String::new();
        self.results = Vec::new();
        self.totals = [0; LEVELS.len()];
        self.expanded = None;
    }

    pub(super) fn open(&mut self) {
        self.options.reload();
        self.refresh();
    }

    fn refresh(&mut self) {
        let period = self.period;
        self.revision = event_log::revision();
        self.updated = Some(Instant::now());
        self.pending = Some(event_log::task(move |root| {
            event_log::read(root, period, false)
        }));
        self.failed = false;
    }

    fn filter(&mut self) {
        self.expanded = None;
        self.scroll_to_top = true;
        self.totals = [0; LEVELS.len()];
        let filter = &mut self.filters[self.source as usize];
        // Count all severities for this search in one pass, before applying the level.
        self.results = select(&self.data, self.source, &filter.query)
            .filter(|(row, _)| {
                filter
                    .session
                    .as_deref()
                    .is_none_or(|s| row.split('\t').nth(4) == Some(s))
            })
            .filter(|&(_, level)| {
                self.totals[0] += 1;
                if let Some(i) = LEVELS
                    .iter()
                    .position(|(id, _)| !id.is_empty() && *id == level)
                {
                    self.totals[i] += 1;
                }
                filter.level == 0 || level == LEVELS[filter.level].0
            })
            .map(|(row, _)| {
                let pos = row.as_ptr() as usize - self.data.as_ptr() as usize;
                pos..pos + row.len()
            })
            .collect();
        filter.page = filter.page.min(self.results.len().saturating_sub(1) / PAGE);
    }

    fn poll(&mut self, ui: &Ui) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                ui.ctx().request_repaint_after(Duration::from_millis(80));
                return;
            }
            Ok(Ok(data)) => {
                self.sessions = data
                    .lines()
                    .filter_map(|row| row.split('\t').nth(4))
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                for f in &mut self.filters {
                    if f.session
                        .as_ref()
                        .is_some_and(|id| !self.sessions.contains(id))
                    {
                        f.session = None;
                    }
                }
                self.data = data;
            }
            _ => {
                self.failed = true;
                self.data.clear();
            }
        }
        self.pending = None;
        self.filter();
    }

    fn copy_text(&self) -> String {
        self.results
            .iter()
            .map(|r| &self.data[r.clone()])
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub(super) fn show(&mut self, ui: &mut Ui, height: f32, section: usize) {
        if self.last_section != section {
            self.last_section = section;
            self.options.cancel();
            if section == 2 {
                self.options.reload();
            }
            if section == 0 {
                self.refresh();
            }
        }
        if self.options.poll(ui) {
            self.release();
            self.refresh();
        }
        let space = event_log::disk();
        if space != journal::Space::Normal {
            ui.colored_label(AMBER,match space{
                journal::Space::Paused=>"Méně než 25 MiB volného místa. Zápis je pozastaven, posledních 100 chyb zůstává v paměti.",
                journal::Space::Limited=>"Méně než 100 MiB volného místa. Podrobné záznamy jsou pozastavené.",
                _=>"Na disku zbývá nejvýše 500 MiB volného místa.",
            });
        }
        if section == 1 {
            self.options.confirmation(ui.ctx());
            self.options.settings(ui);
            return;
        }
        if section == 2 {
            if let Some(day) = self.options.storage(ui) {
                self.period = Period::Day(day);
                self.source = Category::Combined;
                self.filters[self.source as usize] = Filter::default();
                self.go_events = true;
                self.refresh();
            }
            return;
        }
        self.poll(ui);
        if self.live {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
            if self.pending.is_none()
                && self
                    .updated
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
                && self.revision != event_log::revision()
            {
                self.refresh();
            }
        }
        let bottom = ui.cursor().top() + height - 4.;
        let c = swatch();
        let width = ui.available_width();
        let mut source = self.source;
        let gap = 10.;
        let first = width.min(740.) * 0.29;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            settings_ui::combo("log-category")
                .width(first)
                .selected_text(source.label())
                .show_ui(ui, |ui| {
                    for area in Category::ALL {
                        if area != Category::Updates || !crate::store::EDITION {
                            ui.selectable_value(&mut source, area, area.label());
                        }
                    }
                })
                .response
                .on_hover_text("Oblast protokolu");
            if source != self.source {
                self.source = source;
                self.filter();
            }
            let copy_width = 36.;
            let search_width = (ui.available_width() - copy_width - 36. - 90. - 3. * gap).max(100.);
            let bounds = ui.allocate_space(vec2(search_width, TEXT_BOX_HEIGHT)).1;
            let query = &mut self.filters[source as usize].query;
            let mut search =
                ui.new_child(UiBuilder::new().max_rect(bounds).id_salt(source as usize));
            if search_field(&mut search, bounds, query, "Hledat v událostech", 80, None).changed()
            {
                self.filters[source as usize].page = 0;
                self.filter();
            }
            let active = self.more_filters
                || self.period != Period::Today
                || self.filters[source as usize].session.is_some();
            let filter_rect = Rect::from_min_size(ui.cursor().min, vec2(90., TEXT_BOX_HEIGHT));
            if button_response(
                ui,
                filter_rect,
                "Filtry",
                Some(Icon::Settings),
                if active { c.selected } else { c.field },
                if active { c.accent } else { c.text },
            )
            .on_hover_text("Období a spuštění aplikace")
            .clicked()
            {
                self.more_filters = !self.more_filters;
            }
            let refresh = Rect::from_min_size(ui.cursor().min, vec2(36., TEXT_BOX_HEIGHT));
            if icon_button(
                ui,
                refresh,
                Icon::Update,
                "Obnovit události",
                c.field,
                c.text,
            ) {
                self.refresh();
            }
            let bounds = Rect::from_min_size(ui.cursor().min, vec2(copy_width, TEXT_BOX_HEIGHT));
            let ready = !self.results.is_empty() && self.pending.is_none();
            let mut action = ui.new_child(UiBuilder::new().max_rect(bounds));
            if !ready {
                action.disable();
            }
            let hit = button_response(&mut action, bounds, "", Some(Icon::Copy), c.field, c.text);
            hit.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, ready, "Kopírovat výsledky")
            });
            if hit
                .on_hover_text("Kopírovat všechny filtrované události")
                .clicked()
            {
                ui.ctx().copy_text(self.copy_text());
                paste::feedback(ui.ctx());
            }
        });
        let filter = &mut self.filters[source as usize];
        let before = self.period;
        let old = filter.session.clone();
        if self.more_filters {
            ui.add_space(3.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                options::period_width(ui, &mut self.period, &self.options.files, first);
                // Match the search field and the three actions directly above.
                let actions = 90. + 2. * (36. + gap);
                settings_ui::combo("log-session")
                    .width((width - first - 2. * gap - actions).max(100.))
                    .selected_text(
                        filter.session.as_ref().map_or_else(
                            || "Všechna spuštění".into(),
                            |s| options::session_title(s),
                        ),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut filter.session, None, "Všechna spuštění");
                        for id in self.sessions.iter().rev() {
                            ui.selectable_value(
                                &mut filter.session,
                                Some(id.clone()),
                                options::session_title(id),
                            );
                        }
                    });
                if ui
                    .add_enabled(
                        before != Period::Today || old.is_some(),
                        controls::secondary("Zrušit filtry")
                            .min_size(vec2(actions, TEXT_BOX_HEIGHT)),
                    )
                    .clicked()
                {
                    self.period = Period::Today;
                    filter.session = None;
                }
            });
        } else if before != Period::Today || old.is_some() {
            ui.horizontal(|ui| {
                settings_ui::hint(
                    ui,
                    &format!(
                        "{} · {}",
                        options::period_title(before),
                        old.as_deref()
                            .map_or_else(|| "Všechna spuštění".into(), options::session_title)
                    ),
                );
                if ui.link("Zrušit filtry").clicked() {
                    self.period = Period::Today;
                    filter.session = None;
                }
            });
        }
        if before != self.period {
            filter.page = 0;
            filter.session = None;
            self.release();
            self.refresh();
        } else if old != filter.session {
            filter.page = 0;
            self.filter();
        }
        ui.add_space(3.);
        let (tabs, _) = ui.allocate_exact_size(vec2(width, 36.), Sense::hover());
        let filter = &self.filters[source as usize];
        let mut level = filter.level;
        let mut left = tabs.left();
        for (i, (_, name)) in LEVELS.iter().enumerate() {
            if i == 4 && self.totals[i] == 0 && level != 4 {
                continue;
            }
            let name = if i == 1 && width < 660. && self.totals[4] > 0 {
                "Info"
            } else {
                name
            };
            let label = if width < 670. && self.totals[i] >= 1000 {
                format!("{name}  {}k", self.totals[i] / 1000)
            } else {
                format!("{name}  {}", self.totals[i])
            };
            let label_width = ui
                .painter()
                .layout_no_wrap(label.clone(), display_font(ui.painter(), 15.), c.text)
                .size()
                .x;
            let area = rect(
                left,
                tabs.top(),
                label_width
                    + if width < 640. && self.totals[4] > 0 {
                        16.
                    } else {
                        26.
                    },
                tabs.height(),
            );
            if fluent_tab(ui, area, &label, i == level).clicked() {
                level = i;
            }
            left = area.right();
        }
        let live_rect = if left + 130. <= tabs.right() {
            rect(tabs.right() - 120., tabs.top() + 1., 120., TEXT_BOX_HEIGHT)
        } else {
            ui.allocate_space(vec2(120., TEXT_BOX_HEIGHT)).1
        };
        settings_ui::switch_at(ui, live_rect, &mut self.live, "Živý výpis");
        ui.add_space(3.);
        if level != filter.level {
            self.filters[source as usize].level = level;
            self.filters[source as usize].page = 0;
            self.filter();
        }
        if event_log::lost() > 0 {
            ui.colored_label(
                AMBER,
                format!("Neuložené události od spuštění · {}", event_log::lost()),
            );
        }
        let top = ui.cursor().top();
        let table = rect(tabs.left(), top, width, (bottom - top).max(106.));
        let p = ui.painter().clone();
        panel(&p, table, 6, c.panel, c.border);
        if self.failed || self.results.is_empty() {
            let (message, hint) = if self.failed {
                ("Protokol se nepodařilo načíst", "Zkus obnovit události.")
            } else if self.pending.is_some() {
                ("Načítám události…", "")
            } else if self.totals[0] > 0 || !self.filters[source as usize].query.is_empty() {
                ("Nic nenalezeno", "Změň úroveň nebo uprav hledání.")
            } else {
                (
                    "Zatím žádné události",
                    "Vyber jinou oblast nebo obnov protokol.",
                )
            };
            let mid = table.center();
            center(&p, mid - vec2(0., 10.), message, 16., c.text);
            center(&p, mid + vec2(0., 15.), hint, 14., c.sub);
            return;
        }
        let header = table.with_max_y(table.top() + 38.);
        let dates = matches!(self.period, Period::All | Period::Week);
        let columns = Columns::new(table, dates);
        p.rect_filled(header.shrink(1.), radius(4), c.field);
        for (x, name) in [
            (columns.time, if dates { "Datum a čas" } else { "Čas" }),
            (columns.level + 17., "Úroveň"),
            (columns.body, "Událost"),
        ] {
            text(&p, x, header.center().y, name, 13., c.sub);
        }
        p.hline(
            header.x_range(),
            header.bottom(),
            Stroke::new(1_f32, c.border),
        );
        let page = self.filters[source as usize].page;
        let area = table.shrink(1.).with_min_y(header.bottom() + 1.);
        let mut list = ui.new_child(UiBuilder::new().max_rect(area).id_salt("log-rows"));
        list.spacing_mut().item_spacing.y = 0.;
        let mut scroll = ScrollArea::vertical().auto_shrink([false, false]);
        if std::mem::take(&mut self.scroll_to_top) {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show(&mut list, |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(area));
            ui.set_width(area.width() - 8.);
            let rows = (area.height() / if area.height() < 208. { 37. } else { 44. })
                .floor()
                .max(1.);
            let row_height = area.height() / rows;
            for range in self.results.iter().skip(page * PAGE).take(PAGE) {
                let expanded = self.expanded == Some(range.start);
                if event_row(
                    ui,
                    columns,
                    &self.data[range.clone()],
                    expanded,
                    row_height,
                    source == Category::Combined,
                ) {
                    self.expanded = (!expanded).then_some(range.start);
                }
            }
        });
    }
    pub(super) fn footer(&mut self, ui: &mut Ui, section: usize) {
        let pages = self.results.len().div_ceil(PAGE);
        if section != 0 || pages < 2 {
            file_link(ui);
            return;
        }
        let filter = &mut self.filters[self.source as usize];
        let page = filter.page;
        let prev = ui
            .add_enabled(page > 0, controls::secondary("Novější"))
            .clicked();
        ui.add_space(6.);
        ui.label(format!("Strana {} z {pages}", page + 1));
        ui.add_space(6.);
        let next = ui
            .add_enabled(page + 1 < pages, controls::secondary("Starší"))
            .clicked();
        if next || prev {
            filter.page = if next { page + 1 } else { page - 1 };
            self.expanded = None;
            self.scroll_to_top = true;
        }
    }

    #[cfg(test)]
    pub(super) fn fixture(&mut self, data: String) {
        self.pending = None;
        self.data = data;
        self.filter();
    }
}

pub(super) fn file_link(ui: &mut Ui) {
    let c = swatch();
    let area = Rect::from_min_size(ui.cursor().min, vec2(128., TEXT_BOX_HEIGHT));
    let hit = button_response(
        ui,
        area,
        "Složka logů",
        Some(Icon::Copy),
        Color32::TRANSPARENT,
        c.sub,
    );
    hit.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            ui.is_enabled(),
            "Kopírovat cestu ke složce",
        )
    });
    if hit
        .on_hover_text("Kopírovat cestu ke složce protokolů")
        .clicked()
        && let Ok(dir) = crate::vault::root()
    {
        ui.ctx().copy_text(dir.join("Logs").display().to_string());
        paste::feedback(ui.ctx());
    }
    settings_ui::hint(ui, "Před sdílením zkontroluj obsah.");
}

// All rows and the header use the same screen-space column starts.
#[derive(Clone, Copy)]
struct Columns {
    time: f32,
    level: f32,
    body: f32,
    dates: bool,
}
impl Columns {
    fn new(table: Rect, dates: bool) -> Self {
        let time = table.left() + 16.;
        let level = time + if dates { 144. } else { 106. };
        let body = level + if table.width() > 660. { 126. } else { 108. };
        Self {
            time,
            level,
            body,
            dates,
        }
    }
}
fn event_row(
    ui: &mut Ui,
    columns: Columns,
    line: &str,
    expanded: bool,
    row_height: f32,
    combined: bool,
) -> bool {
    let mut fields = line.splitn(6, '\t');
    let [
        Some(stamp),
        Some(level),
        Some(area),
        Some(version),
        Some(pid),
        Some(message),
    ] = std::array::from_fn(|_| fields.next())
    else {
        return false;
    };
    let c = swatch();
    let with_area;
    let message = if combined {
        with_area = format!("{area} · {message}");
        with_area.as_str()
    } else {
        message
    };
    let (label, color) = match level {
        "DEBUG" => ("Detail", c.sub),
        "ERROR" => ("Chyba", c.danger),
        "WARN" => ("Varování", AMBER),
        "INFO" => ("Info", c.accent),
        _ => (level, c.sub),
    };
    let width = ui.available_width();
    let full = expanded.then(|| {
        ui.painter().layout(
            message.to_owned(),
            display_font(ui.painter(), 14.),
            c.text,
            (width - (columns.body - ui.cursor().left()) - 36.).max(1.),
        )
    });
    let height = full
        .as_ref()
        .map_or(row_height, |g| (g.size().y + 20.).max(row_height));
    let (row, hit) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
    hit.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::Button,
            ui.is_enabled(),
            expanded,
            format!("{stamp} · {label} · {message}"),
        )
    });
    let p = ui.painter();
    if expanded || hit.hovered() || hit.has_focus() {
        p.rect_filled(row, 2, if expanded { c.selected } else { c.field });
    }
    let y = row.center().y;
    let time = match (stamp.get(8..10), stamp.get(5..7), stamp.get(11..23)) {
        (Some(day), Some(month), Some(time)) if columns.dates => format!("{day}. {month}.  {time}"),
        (_, _, Some(time)) => time.to_owned(),
        _ => stamp.to_owned(),
    };
    text(p, columns.time, y, &time, 13., c.sub);
    p.circle_filled(pos2(columns.level + 4., y), 3.5, color);
    text(p, columns.level + 17., y, label, 14., color);
    let body = row.with_min_x(columns.body).with_max_x(row.right() - 32.);
    if let Some(full) = full {
        p.galley(pos2(body.left(), y - full.size().y * 0.5), full, c.text);
    } else {
        fit_text(p, body, message, 14., c.text);
    }
    let chevron = pos2(row.right() - 14., y);
    let dy = if expanded { -2. } else { 2. };
    p.add(Shape::line(
        vec![
            chevron - vec2(4., dy),
            chevron + vec2(0., dy),
            chevron + vec2(4., -dy),
        ],
        Stroke::new(1.4_f32, c.sub),
    ));
    let clicked = hit
        .on_hover_text(if expanded {
            "Skrýt podrobnosti"
        } else {
            "Zobrazit podrobnosti"
        })
        .clicked();
    if expanded {
        ui.add_space(8.);
        ui.horizontal(|ui| {
            ui.add_space(13.);
            settings_ui::hint(
                ui,
                &format!(
                    "{stamp}  ·  {version}  ·  {}",
                    pid.split('@').next().unwrap_or(pid)
                ),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(6.);
                if ui.link("Kopírovat událost").clicked() {
                    ui.ctx().copy_text(line.to_owned());
                    paste::feedback(ui.ctx());
                }
            });
        });
        ui.add_space(10.);
    }
    ui.painter().hline(
        row.shrink(12.).x_range(),
        ui.cursor().top(),
        Stroke::new(1_f32, c.border),
    );
    clicked
}

#[test]
fn logging_viewers_keep_independent_filters_and_copy_only_matches() {
    let a = journal::line("Síť", "WARN", "1.0", "Přerušení spojení");
    let b = journal::line("Síť", "INFO", "1.0", "Obnova spojení");
    let c = journal::line("Zvuk", "ERROR", "1.0", "Chyba spojení");
    let mut viewer = Viewer {
        data: format!("{a}{b}{c}"),
        source: Category::Network,
        ..Default::default()
    };
    viewer.filter();
    assert_eq!(viewer.copy_text(), format!("{b}{a}").trim_end());
    let network = &mut viewer.filters[Category::Network as usize];
    network.query = "spojeni".into();
    network.level = 2;
    viewer.filter();
    assert_eq!(viewer.copy_text(), a.trim_end());
    viewer.source = Category::Audio;
    viewer.filter();
    assert_eq!(viewer.copy_text(), c.trim_end());
    viewer.source = Category::Network;
    viewer.filter();
    assert_eq!(viewer.copy_text(), a.trim_end());
}

#[test]
fn logging_every_category_can_be_read_from_the_same_file() {
    let mut data = String::new();
    for area in Category::ALL.into_iter().take(10) {
        assert_eq!(area.label(), journal::AREAS[area as usize]);
        data.push_str(&journal::line(area.label(), "INFO", "1.0", "Test"));
    }
    for area in Category::ALL {
        assert_eq!(
            select(&data, area, "").count(),
            if area == Category::Combined { 10 } else { 1 }
        );
    }
    assert_eq!(update_history(&data).lines().count(), 1);
}
#[cfg(test)]
impl Viewer {
    pub(super) fn mock_confirmation(&mut self) {
        self.last_section = 1;
        self.options.mock_confirmation();
    }
    pub(super) fn mock_storage(&mut self) {
        self.last_section = 2;
        let today = journal::today();
        self.options.files = vec![(today.pred_opt().unwrap(), 4096), (today, 13312)];
    }
    pub(super) fn pending_confirmation(&self) -> bool {
        self.options.pending()
    }
}
