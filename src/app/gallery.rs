use super::settings_ui;
use crate::{
    design::*,
    preview::Preview,
    screen::{self, Source},
};
use eframe::egui::*;
use std::time::{Duration, Instant};

const PER_PAGE: usize = 3;
const WIDTH: f32 = 221.;
const CARD_H: f32 = 119.;

struct Tile {
    source: Source,
    native: Option<(u32, u32)>,
    capture: Option<Preview>,
    texture: Option<crate::av1::Texture>,
    since: Instant,
}

impl Tile {
    fn new(source: Source) -> Self {
        // Unit tests never open a desktop capture. The opt-in media test uses
        // a dedicated window checked against the fixture's process ID.
        let capture = (!cfg!(test)).then(|| Preview::start(source.target));
        Self {
            source,
            capture,
            texture: None,
            native: None,
            since: Instant::now(),
        }
    }
    fn poll(&mut self, _ctx: &Context) {
        let Some(stream) = &self.capture else { return };
        match stream.poll() {
            Ok(Some(image)) => {
                self.native = Some(image.source_size);
                crate::av1::Texture::show(&mut self.texture, &image);
            }
            Ok(None) => {}
            Err(_) => {
                self.texture = None;
                self.capture = None;
            }
        }
    }
    fn draw(&self, p: &Painter, r: Rect) {
        p.rect_filled(r, 6, BG);
        if let Some(texture) = &self.texture {
            let size = texture.size_vec2();
            let scale = (r.width() / size.x).min(r.height() / size.y);
            p.image(
                texture.id(),
                Rect::from_center_size(r.center(), size * scale),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        } else {
            let msg = if self.capture.is_none() {
                "Náhled není dostupný"
            } else if self.since.elapsed() > Duration::from_secs(3) {
                "Čekám na obraz…"
            } else {
                "Načítám…"
            };
            center(p, r.center(), msg, 13., SUB);
        }
    }
}

pub(super) struct Gallery {
    sources: Vec<Source>,
    windows: bool,
    page: usize,
    selected: usize,
    visible: Vec<Tile>,
}

impl Gallery {
    pub fn new(sources: Vec<Source>) -> Self {
        let windows = sources.iter().all(|s| s.target.is_window());
        let mut gallery = Self {
            sources,
            windows,
            page: 0,
            selected: 0,
            visible: vec![],
        };
        gallery.load(0);
        gallery
    }
    fn load(&mut self, page: usize) {
        self.visible.clear();
        self.page = page;
        self.selected = 0;
        self.visible.extend(
            self.sources
                .iter()
                .filter(|s| s.target.is_window() == self.windows)
                .skip(page * PER_PAGE)
                .take(PER_PAGE)
                .cloned()
                .map(Tile::new),
        );
    }
    fn page_count(&self) -> usize {
        self.sources
            .iter()
            .filter(|s| s.target.is_window() == self.windows)
            .count()
            .div_ceil(PER_PAGE)
    }
    pub fn native(&self) -> Option<(u32, u32)> {
        self.visible.get(self.selected)?.native
    }
    pub fn selected(&self) -> Option<&Source> {
        self.visible
            .get(self.selected)
            .filter(|tile| tile.texture.is_some())
            .map(|tile| &tile.source)
    }
    pub fn list(&mut self, ui: &mut Ui, sound: &mut bool) {
        ui.set_width(WIDTH);
        ui.horizontal(|ui| {
            for (windows, title) in [(false, "Monitory"), (true, "Okna")] {
                let active = windows == self.windows;
                let label = RichText::new(title)
                    .size(15.)
                    .color(if active { MINT } else { SUB });
                let tab = Button::new(label)
                    .fill(if active { SELECTED } else { FIELD })
                    .corner_radius(8);
                if ui.add_sized([106., 34.], tab).clicked() && !active {
                    self.windows = windows;
                    self.load(0);
                    *sound = false;
                }
            }
        });
        let (cards, _) = ui.allocate_exact_size(vec2(WIDTH, 3. * CARD_H + 16.), Sense::hover());
        if self.visible.is_empty() {
            ui.painter().rect_filled(cards, 12, CARD);
            icon(
                ui.painter(),
                cards.center() - vec2(0., 25.),
                Icon::Display,
                SUB,
            );
            center(
                ui.painter(),
                cards.center(),
                "Žádné dostupné zdroje",
                14.,
                SUB,
            );
        }
        for (i, tile) in self.visible.iter_mut().enumerate() {
            tile.poll(ui.ctx());
            let r = rect(
                cards.left(),
                cards.top() + i as f32 * (CARD_H + 8.),
                WIDTH,
                CARD_H,
            );
            let res = ui
                .interact(r, ui.id().with(("source", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(&tile.source.title);
            if res.clicked() && self.selected != i {
                self.selected = i;
                *sound = false;
            }
            let active = self.selected == i;
            let p = ui.painter();
            panel(
                p,
                r,
                9,
                if active { SELECTED } else { CARD },
                if active {
                    MINT
                } else if res.hovered() {
                    IRIS
                } else {
                    BORDER
                },
            );
            tile.draw(p, rect(r.left() + 4., r.top() + 4., WIDTH - 8., 86.));
            let caption = rect(r.left() + 10., r.bottom() - 27., WIDTH - 36., 25.);
            text(
                &p.with_clip_rect(caption),
                caption.left(),
                caption.center().y,
                &tile.source.title,
                13.,
                if active { MINT } else { TEXT },
            );
            if active {
                icon(
                    p,
                    pos2(r.right() - 16., caption.center().y),
                    Icon::Check,
                    MINT,
                );
            }
        }
        let pages = self.page_count();
        if pages > 1 {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.page > 0, Button::new("Zpět").min_size(vec2(68., 32.)))
                    .clicked()
                {
                    self.load(self.page - 1);
                    *sound = false;
                }
                ui.add_sized(
                    [66., 32.],
                    Label::new(format!("{} / {}", (self.page + 1).min(pages), pages)),
                );
                if ui
                    .add_enabled(
                        self.page + 1 < pages,
                        Button::new("Další").min_size(vec2(68., 32.)),
                    )
                    .clicked()
                {
                    self.load(self.page + 1);
                    *sound = false;
                }
            });
        }
        if ui
            .add_sized([WIDTH, 32.], Button::new("Obnovit seznam").corner_radius(8))
            .clicked()
        {
            self.sources = screen::sources();
            self.load(0);
            *sound = false;
        }
    }

    pub fn detail(&self, ui: &mut Ui, sound: &mut bool) {
        ui.horizontal(|ui| {
            let title = self
                .visible
                .get(self.selected)
                .map_or("Vyber zdroj", |t| &t.source.title);
            ui.add_sized(
                [352., 34.],
                Label::new(RichText::new(title).size(18.).color(TEXT)).truncate(),
            )
            .on_hover_text(title);
            ui.label(RichText::new("Náhled jen pro tebe").size(14.).color(MINT));
        });
        let (area, _) = ui.allocate_exact_size(
            vec2(
                516.,
                (ui.ctx().content_rect().height() - 328.).clamp(205., 292.),
            ),
            Sense::hover(),
        );
        if let Some(tile) = self.visible.get(self.selected) {
            tile.draw(ui.painter(), area);
            if tile.source.target.is_window() {
                settings_ui::switch(ui, sound, "Sdílet také zvuk aplikace");
                settings_ui::hint(
                    ui,
                    "Zvuk může zahrnovat i další okna a karty stejného procesu.",
                );
            } else {
                settings_ui::hint(
                    ui,
                    "Ostatní uvidí celý monitor včetně oznámení. Pro zvuk vyber okno.",
                );
                ui.add_space(24.);
            }
            if tile.texture.is_none() && tile.since.elapsed() > Duration::from_secs(3) {
                center(
                    ui.painter(),
                    area.center() + vec2(0., 29.),
                    "Obnov okno z minimalizace nebo vyber jiný zdroj.",
                    13.,
                    SUB,
                );
            }
        } else {
            panel(ui.painter(), area, 8, BG, BORDER);
            center(
                ui.painter(),
                area.center(),
                "Otevři okno a obnov seznam.",
                15.,
                SUB,
            );
            ui.add_space(45.);
        }
    }
}
