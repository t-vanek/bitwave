//! One navigation list for the current chat, parked sessions and saved rooms.
use super::*;
use crate::app::quick_find::fold;
use crate::net::nearby::Tag;
use tabs::Online;

const NAV_HEIGHT: f32 = 119.;
const FIRST_ROOM: f32 = 198. + NAV_HEIGHT;

#[derive(Default)]
pub(in crate::app) struct Sidebar {
    pub collapsed: bool,
    // "/" can reveal a collapsed list without changing the saved preference.
    temporary: bool,
    pub drawer: bool,
    pub sections_expanded: bool,
    voice_selected: bool,
    query: String,
    filter: RoomFilter,
    focus: bool,
    revealed: Option<(u64, bool)>,
    icons: room_icon::Cache,
    moving: bool,
    // Only cache display labels. enter_saved still checks access on every join.
    kinds: std::collections::HashMap<Id, &'static str>,
    // Do not decode every invitation on every video frame.
    tags: std::collections::HashMap<Id, Option<Tag>>,
}

impl Sidebar {
    pub fn is_collapsed(&self) -> bool {
        self.collapsed && !self.temporary
    }

    fn expand(&mut self, can_dock: bool) {
        // A temporary drawer must not change the preferred desktop layout.
        if can_dock {
            self.collapsed = false;
        }
        self.drawer = !can_dock;
        self.focus = true;
    }

    pub fn clear(&mut self) {
        self.icons = Default::default();
        self.query.clear();
        self.temporary = false;
        self.kinds.clear();
        self.revealed = None;
        self.drawer = false;
        self.sections_expanded = false;
        self.voice_selected = false;
        self.focus = false;
        self.filter = RoomFilter::All;
    }
}

struct Entry<'a> {
    live: Option<Online<'a>>,
    saved: Option<&'a Saved>,
    tag: Option<Tag>,
}

impl Entry<'_> {
    fn title(&self) -> &str {
        self.live
            .as_ref()
            .map(|s| s.title)
            .filter(|s| !s.is_empty())
            .or_else(|| self.saved.map(|s| s.title.as_str()))
            .unwrap_or("Místnost")
    }
    fn pinned(&self) -> bool {
        self.saved.is_some_and(|s| s.pinned)
    }
    fn subtitle(&self, nav: &mut Sidebar, active: bool) -> (String, Color32) {
        if let Some(s) = &self.live {
            let count = s.room.members.len();
            if s.room.reconnecting {
                return ("Obnovuji spojení…".into(), IRIS);
            }
            if s.presenting {
                return ("Sdílíš obrazovku".into(), AMBER);
            }
            if s.requesting {
                return ("Čekám na sdílení…".into(), IRIS);
            }
            if s.room.sharing.is_some() {
                return (format!("Sdílení · {count} online"), AMBER);
            }
            let n = s.room.listener_count();
            if s.calling {
                return (format!("V hovoru · {n}"), swatch().accent);
            }
            if n > 0 && !active {
                return (format!("{count} online · Hovor {n}"), swatch().accent);
            }
            if count == 0 {
                return ("Připojuji…".into(), IRIS);
            }
            if count == 1 {
                return ("Jen ty".into(), swatch().sub);
            }
            (format!("{count} online"), swatch().sub)
        } else {
            let saved = self.saved.expect("offline rows come from history");
            let label = nav
                .kinds
                .entry(Id::new(&saved.code))
                .or_insert_with(|| room_kind(saved));
            ((*label).into(), swatch().sub)
        }
    }

    fn open(&self) -> Action {
        match &self.live {
            Some(s) => Action::Select(s.id),
            None => Action::Join(self.saved.unwrap().clone()),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Destination {
    Friends,
    Messages,
    Downloads,
}

enum Action {
    Navigate(Destination),
    Quick,
    VoicePanel,
    Preferences,
    Reorder(Tag, Tag),
    Select(u64),
    Join(Saved),
    Settings(u64),
    Edit(Saved),
    Pin(Saved),
    Assign(String, Option<String>),
    Folders(FolderEditor),
    Add,
}

// Drag payloads never contain an invitation. Only a room still present in
// the current local history can be assigned to a folder.
struct DragRoom(Id);
struct DragFavorite(Tag);

const FLUENT_RAIL: f32 = 60.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Rooms,
    Friends,
    Messages,
    Calls,
    Favorites,
    Transfers,
    Recent,
    Preferences,
}

impl Section {
    const ORDER: [Self; 8] = [
        Self::Rooms,
        Self::Friends,
        Self::Messages,
        Self::Calls,
        Self::Favorites,
        Self::Transfers,
        Self::Recent,
        Self::Preferences,
    ];

    fn visible(labeled: bool) -> impl Iterator<Item = Self> {
        // The narrow strip already has its settings button in the profile
        // footer. Only the expanded drawer covers the whole footer.
        Self::ORDER
            .into_iter()
            .filter(move |s| labeled || *s != Self::Preferences)
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Rooms => "Místnosti",
            Self::Friends => "Přátelé",
            Self::Messages => "Soukromé zprávy",
            Self::Calls => "Hovory",
            Self::Favorites => "Oblíbené",
            Self::Transfers => "Přenosy",
            Self::Recent => "Historie",
            Self::Preferences => "Nastavení",
        }
    }

    pub(super) fn count(self, app: &BitWave) -> usize {
        match self {
            Self::Rooms => app
                .hub
                .parked()
                .fold(app.alerts.unread, |n, room| n.saturating_add(room.unread))
                as usize,
            Self::Friends => app.friend_requests(),
            Self::Messages => app.private_unread(),
            Self::Calls => app.room.listener_count(),
            Self::Transfers => app.pending_downloads(),
            _ => 0,
        }
    }

    pub(super) fn draw(self, p: &Painter, at: Pos2, ink: Color32) {
        let glyph = match self {
            Self::Rooms => Icon::Chat,
            Self::Friends => Icon::Members,
            Self::Messages => {
                let stroke = Stroke::new(1.4_f32, ink);
                p.rect_stroke(
                    Rect::from_center_size(at, vec2(18., 14.)),
                    2,
                    stroke,
                    StrokeKind::Middle,
                );
                p.add(Shape::line(
                    vec![at + vec2(-9., -5.), at + vec2(0., 1.), at + vec2(9., -5.)],
                    stroke,
                ));
                return;
            }
            Self::Calls => Icon::Phone,
            Self::Favorites => return rail_star(p, at, ink),
            Self::Transfers => Icon::Download,
            Self::Recent => Icon::History,
            Self::Preferences => Icon::AppSettings,
        };
        icon(p, at, glyph, ink);
    }

    fn center_y(self, area: Rect, menu: bool, labeled: bool) -> f32 {
        // Keep a gap between the main destinations and secondary tools even
        // with a native title bar and the vertical profile controls.
        let top = if menu { 50. } else { 6. };
        let extra = u8::from(labeled) as f32;
        let step = ((area.height() - top - 16.) / (8. + extra)).clamp(38., 52.);
        match self {
            Self::Preferences => area.bottom() - 6. - step * 0.5,
            Self::Recent => area.bottom() - 6. - step * (0.5 + extra),
            Self::Transfers => area.bottom() - 6. - step * (1.5 + extra),
            _ => area.top() + top + step * (self as usize as f32 + 0.5),
        }
    }
}

fn transition(ui: &Ui, id: Id, to: f32, duration: f32) -> f32 {
    if ui.style().animation_time > 0. {
        ui.ctx().animate_value_with_time(id, to, duration)
    } else {
        to
    }
}

// Reveal the list from behind the rail, keeping the search and row hit targets
// in their final positions. The draggable room list inherits this clip.
fn reveal_rooms(ui: &mut Ui, area: Rect, progress: f32) {
    if progress < 1. {
        let edge = area.left() + FLUENT_RAIL + progress * (area.width() - FLUENT_RAIL);
        ui.set_clip_rect(ui.clip_rect().intersect(area.with_max_x(edge)));
    }
}

pub(super) fn rail_star(p: &Painter, at: Pos2, color: Color32) {
    let points = (0..10)
        .map(|i| {
            let angle = i as f32 * std::f32::consts::PI / 5. - std::f32::consts::FRAC_PI_2;
            at + Vec2::angled(angle) * if i % 2 == 0 { 10. } else { 4.8 }
        })
        .collect();
    p.add(Shape::closed_line(points, Stroke::new(1.45_f32, color)));
}

pub(super) fn room_symbol(p: &Painter, at: Pos2, locked: bool, tint: Color32) {
    if locked {
        let line = Stroke::new(1.4_f32, tint);
        p.rect_stroke(
            Rect::from_center_size(at + vec2(0., 3.5), vec2(13., 10.)),
            0,
            line,
            StrokeKind::Inside,
        );
        let arch = (0..=16).map(|i| {
            at + vec2(0., -4.) + Vec2::angled(-std::f32::consts::PI * i as f32 / 16.) * 4.3
        });
        p.add(Shape::line(
            std::iter::once(at + vec2(4.3, -1.))
                .chain(arch)
                .chain(std::iter::once(at + vec2(-4.3, -1.)))
                .collect(),
            line,
        ));
    } else {
        for d in [-3.4, 3.4] {
            p.line_segment(
                [at + vec2(d + 1.6, -8.), at + vec2(d - 1.6, 8.)],
                Stroke::new(1.8_f32, tint),
            );
            p.line_segment(
                [at + vec2(-8., d), at + vec2(8., d)],
                Stroke::new(1.8_f32, tint),
            );
        }
    }
}

pub(super) fn flat_action(ui: &Ui, r: Rect, id: Id, label: &str) -> Response {
    let hit = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let active = hit.hovered() || hit.has_focus();
    let hover = transition(ui, id.with("hover"), u8::from(active) as f32, 0.10);
    if hover > 0. {
        ui.painter()
            .rect_filled(r, 2, Color32::from_white_alpha((21. * hover) as u8));
    }
    if hit.has_focus() {
        ui.painter().rect_stroke(
            r,
            0,
            Stroke::new(1_f32, swatch().accent),
            StrokeKind::Inside,
        );
    }
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    hit
}

fn hover_color(ui: &Ui, hit: &Response, moving: bool, selected: bool) -> Color32 {
    let active = hit.hovered() || hit.has_focus();
    let t = if moving && ui.style().animation_time > 0. {
        ui.ctx().animate_bool(hit.id, active)
    } else {
        u8::from(active) as f32
    };
    if selected {
        swatch().selected.lerp_to_gamma(swatch().accent, 0.035 * t)
    } else {
        swatch().input.lerp_to_gamma(swatch().field, t)
    }
}

fn quick_links(ui: &mut Ui, area: Rect, app: &BitWave, mini: bool) -> Option<Action> {
    let calling = app.dm_calling();
    let mut action = None;
    for (i, (dest, name, glyph, count)) in [
        (
            Destination::Friends,
            "Přátelé",
            Icon::Members,
            app.friend_requests(),
        ),
        (
            Destination::Messages,
            "Soukromé zprávy",
            if calling { Icon::Phone } else { Icon::Chat },
            app.private_unread(),
        ),
        (
            Destination::Downloads,
            "Stahování",
            Icon::Download,
            app.pending_downloads(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let active = calling && dest == Destination::Messages;
        let at = area.top() + i as f32 * 36.;
        let r = rect(area.left(), at, area.width(), 34.);
        let hit = ui
            .interact(r, ui.id().with(("navigation", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let bg = hover_color(ui, &hit, app.effects.moving, active);
        let p = ui.painter();
        panel(p, r, 9, bg, if hit.has_focus() { IRIS } else { bg });
        let ink = if active {
            swatch().accent
        } else if hit.hovered() || hit.has_focus() {
            swatch().text
        } else {
            swatch().sub
        };
        let at = match (mini, count) {
            (true, 0) => r.center(),
            (true, _) => r.left_center() + vec2(14., 0.),
            (false, _) => r.left_center() + vec2(18., 0.),
        };
        icon(p, at, glyph, ink);
        let label = if active { "Soukromý hovor" } else { name };
        let mut title = label.to_owned();
        let mut right = r.right() - 6.;
        if count > 0 {
            let n = if count > 99 {
                "99+".into()
            } else {
                count.to_string()
            };
            let width = if count > 99 { 27. } else { 20. };
            let badge = if mini {
                rect(r.right() - 2. - width, r.center().y - 8., width, 16.)
            } else {
                rect(right - width, r.center().y - 10., width, 20.)
            };
            p.rect_filled(badge, 10, swatch().accent);
            center(
                p,
                badge.center(),
                &n,
                if mini { 11. } else { 12. },
                swatch().ink,
            );
            right -= width + 5.;
            let detail = match dest {
                Destination::Friends => "Žádosti o přátelství",
                Destination::Messages => "Nepřečtené zprávy",
                Destination::Downloads => "Nedokončené přenosy",
            };
            title.push_str(&format!("\n{detail} · {count}"));
        }
        if !mini {
            fit_text(
                p,
                r.with_min_x(r.left() + 37.).with_max_x(right),
                label,
                15.,
                if active {
                    swatch().accent
                } else {
                    swatch().text
                },
            );
        }
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &title));
        if hit.on_hover_text(title).clicked() {
            action = Some(Action::Navigate(dest));
        }
    }
    ui.painter().hline(
        area.x_range(),
        area.bottom() - 5.,
        Stroke::new(1_f32, swatch().border),
    );
    action
}

fn folder_targets(ui: &mut Ui, area: Rect, folders: &Folders, room: &Saved) -> Option<Action> {
    let mut action = None;
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt("room-drop")
            .max_rect(area.shrink2(vec2(0., 6.))),
    );
    let ui = &mut child;
    ui.set_clip_rect(area.intersect(ui.clip_rect()));
    ui.spacing_mut().item_spacing.y = 4.;
    ui.label(
        RichText::new("Přesunout do složky")
            .size(16.)
            .color(swatch().text),
    );
    let current = folders.for_code(&room.code);
    ScrollArea::vertical()
        .id_salt("destinations")
        .max_height(ui.available_height())
        .show(ui, |ui| {
            for folder in std::iter::once(None).chain(folders.names().map(Some)) {
                let (r, hit) =
                    ui.allocate_exact_size(vec2(ui.available_width() - 5., 34.), Sense::hover());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let hover = hit.dnd_hover_payload::<DragRoom>().is_some();
                let p = ui.painter();
                let ink = if hover { swatch().accent } else { swatch().sub };
                let bg = if hover {
                    swatch().selected
                } else {
                    swatch().field
                };
                panel(p, r, 8, bg, if hover { swatch().accent } else { bg });
                icon(
                    p,
                    r.left_center() + vec2(18., 0.),
                    if current == folder {
                        Icon::Check
                    } else {
                        Icon::Folder
                    },
                    ink,
                );
                let label = folder.unwrap_or("Bez složky");
                fit_text(
                    p,
                    r.with_min_x(r.left() + 36.).with_max_x(r.right() - 6.),
                    label,
                    14.,
                    swatch().text,
                );
                if hit.dnd_release_payload::<DragRoom>().is_some() && current != folder {
                    action = Some(Action::Assign(room.code.clone(), folder.map(str::to_owned)));
                }
            }
        });
    action
}

impl Sidebar {
    fn entries<'a>(
        &mut self,
        live: impl Iterator<Item = Online<'a>>,
        history: Option<&'a History>,
        mini: bool,
    ) -> Vec<Entry<'a>> {
        let mut rows: Vec<_> = live
            .map(|s| Entry {
                tag: s.tag,
                live: Some(s),
                saved: None,
            })
            .collect();
        rows.sort_by_key(|r| r.live.as_ref().unwrap().id);
        let connected = rows.len();
        if let Some(h) = history {
            if self.tags.len() > h.entries.len() * 2 {
                self.tags.clear();
            }
            for e in &h.entries {
                let tag = *self.tags.entry(Id::new(&e.code)).or_insert_with(|| e.tag());
                if tag.is_some()
                    && let Some(r) = rows[..connected].iter_mut().find(|r| r.tag == tag)
                {
                    r.saved = Some(e);
                } else if !mini || e.pinned {
                    rows.push(Entry {
                        live: None,
                        saved: Some(e),
                        tag,
                    });
                }
            }
        }
        rows
    }

    fn filter_rows(&self, rows: &mut Vec<Entry<'_>>, history: Option<&History>) {
        let query = fold(self.query.trim());
        rows.retain(|r| {
            self.filter
                .matches(r.pinned(), || history?.folders.for_code(&r.saved?.code))
                && (query.is_empty() || fold(r.title()).contains(&query))
        });
    }

    fn favorites(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        rows: &[Entry<'_>],
        current: u64,
        history: Option<&History>,
    ) -> Option<Action> {
        let p = ui.painter().clone();
        p.rect_filled(area, 0, swatch().bg);
        p.vline(
            area.right(),
            area.y_range(),
            Stroke::new(1_f32, swatch().border),
        );
        p.hline(
            area.x_range(),
            area.top() + 72.,
            Stroke::new(1_f32, swatch().border),
        );
        let recent = Rect::from_center_size(area.center_top() + vec2(0., 36.), vec2(40., 40.));
        let mut action = icon_button(
            ui,
            recent,
            Icon::History,
            "Nedávné místnosti a hledání  ·  Ctrl + K",
            swatch().field,
            swatch().text,
        )
        .then_some(Action::Quick);
        let label = area.center_top() + vec2(0., 93.);
        center(
            &p,
            label,
            "★",
            18.,
            if rows.is_empty() { swatch().sub } else { AMBER },
        );
        let star = Rect::from_center_size(label, vec2(40., 30.));
        ui.interact(star,ui.id().with("star-help"),Sense::hover()).on_hover_text(
            "Oblíbené místnosti\nHvězdičkou u názvu sem připneš místnost. Přetažením ikon změníš pořadí."
        );
        let view = area.shrink2(vec2(5., 8.)).with_min_y(area.top() + 114.);
        if rows.is_empty() {
            let add = Rect::from_center_size(view.center_top() + vec2(0., 23.), vec2(40., 40.));
            if icon_button(
                ui,
                add,
                Icon::Plus,
                "Otevřít místnost k připnutí  ·  Ctrl + K",
                swatch().input,
                swatch().sub,
            ) {
                action = Some(Action::Quick);
            }
            return action;
        }
        let mut list = ui.new_child(UiBuilder::new().id_salt("favorite-strip").max_rect(view));
        list.set_clip_rect(view.intersect(ui.clip_rect()));
        ScrollArea::vertical()
            .id_salt("pinned")
            .auto_shrink([false, false])
            .show(&mut list, |ui| {
                ui.spacing_mut().item_spacing.y = 6.;
                for row in rows {
                    let (tile, _) = ui.allocate_exact_size(vec2(48., 46.), Sense::hover());
                    if self.revealed != Some((current, false))
                        && row.live.as_ref().is_some_and(|s| s.id == current)
                    {
                        ui.scroll_to_rect(tile, None);
                    }
                    if !ui.is_rect_visible(tile) {
                        continue;
                    }
                    let mut item = ui.new_child(
                        UiBuilder::new()
                            .id_salt(Id::new(&row.saved.unwrap().code))
                            .max_rect(tile),
                    );
                    if let Some(a) = row.paint(&mut item, tile, current, history, true, self) {
                        action = Some(a);
                    }
                }
            });
        action
    }

    fn fluent_rail(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        app: &BitWave,
        can_dock: bool,
        mini: bool,
    ) -> Option<Action> {
        use Section::*;
        let s = swatch();
        let labeled = self.sections_expanded;
        let menu = labeled || caption::reserved(ui.ctx()) == 0.;
        let favorites = self.filter == RoomFilter::Favorites;
        let selected = if app.social.open {
            if app.social.conversations {
                Messages
            } else {
                Friends
            }
        } else if app.downloads_open {
            Transfers
        } else if app.quick.open {
            Recent
        } else if self.voice_selected {
            Calls
        } else if favorites {
            Favorites
        } else {
            Rooms
        };
        let x = area.left() + FLUENT_RAIL / 2.;
        let p = ui.painter();
        if menu {
            let r = area.with_max_y(area.top() + 46.);
            let label = if labeled {
                "Sbalit navigaci"
            } else {
                "Rozbalit navigaci"
            };
            let hit = flat_action(ui, r, ui.id().with("section-menu"), label);
            let at = pos2(x, r.center().y);
            if labeled {
                icon(p, at, Icon::Close, s.text);
                text(p, area.left() + FLUENT_RAIL, at.y, "Navigace", 17., s.text);
                p.hline(r.x_range(), r.bottom(), Stroke::new(1_f32, s.border));
            } else {
                for dy in [-5., 0., 5.] {
                    p.hline(x - 9. ..=x + 9., at.y + dy, Stroke::new(1.5_f32, s.text));
                }
            }
            if hit.on_hover_text(label).clicked() {
                self.sections_expanded = !labeled;
                ui.ctx().request_repaint();
                return None;
            }
        }
        let target = selected.center_y(area, menu, labeled);
        let y = if self.moving {
            transition(ui, Id::new(("section-indicator", labeled)), target, 0.16)
        } else {
            target
        };
        p.rect_filled(rect(area.left(), y - 16., 4., 32.), 2, s.accent);
        let mut action = None;
        for section in Section::visible(labeled) {
            let y = section.center_y(area, menu, labeled);
            let r = rect(area.left(), y - 19., area.width(), 38.);
            let count = section.count(app);
            let label = section.label();
            let hint = match section {
                Rooms if mini => "Zobrazit místnosti  ·  /",
                Rooms if labeled || self.filter != RoomFilter::All => "Všechny místnosti",
                Rooms => "Sbalit seznam místností",
                Calls => "Hovory a členové místnosti",
                Messages if app.dm_calling() => "Soukromý hovor",
                Favorites => "Oblíbené místnosti",
                Transfers => "Přenosy souborů",
                Recent => "Historie místností a hledání  ·  Ctrl + K",
                _ => label,
            };
            let tip = if count > 0 {
                format!("{hint} · {count}")
            } else {
                hint.to_owned()
            };
            let hit = flat_action(ui, r, ui.id().with(("rail-link", label)), &tip);
            let active = section == selected;
            let tint = if active
                || hit.hovered()
                || hit.has_focus()
                || section == Messages && app.dm_calling()
            {
                s.accent
            } else {
                s.text
            };
            if active {
                p.rect_filled(r.shrink2(vec2(6., 0.)), 3, s.accent.gamma_multiply(0.10));
            }
            let at = pos2(x, y);
            section.draw(p, at, tint);
            if labeled {
                text(p, area.left() + FLUENT_RAIL, y, label, 16., tint);
            } else if section == Rooms && mini {
                let edge = at + vec2(21., if count > 0 { 6. } else { 0. });
                p.add(Shape::line(
                    vec![edge - vec2(5., 6.), edge, edge + vec2(-5., 6.)],
                    Stroke::new(2_f32, tint),
                ));
            }
            if count > 0 {
                let badge = Rect::from_center_size(
                    if labeled {
                        r.right_center() - vec2(25., 0.)
                    } else {
                        at + vec2(14., -10.)
                    },
                    vec2(if count > 9 { 26. } else { 18. }, 18.),
                );
                p.rect_filled(badge, 9, s.accent);
                let label = if count > 99 {
                    "99+".into()
                } else {
                    count.to_string()
                };
                center(p, badge.center(), &label, 12., s.ink);
            }
            if hit.on_hover_text(tip).clicked() {
                self.sections_expanded = false;
                self.voice_selected = false;
                ui.ctx().request_repaint();
                // egui hit-tests the next pointer press against this frame's
                // widgets. Keep registering the rows below the clicked one.
                action = match section {
                    Rooms => {
                        if mini || labeled || self.filter != RoomFilter::All {
                            self.filter = RoomFilter::All;
                            self.query.clear();
                            if mini {
                                self.expand(can_dock);
                            }
                        } else {
                            if can_dock {
                                self.collapsed = true;
                            }
                            self.clear();
                        }
                        None
                    }
                    Friends => Some(Action::Navigate(Destination::Friends)),
                    Messages => Some(Action::Navigate(Destination::Messages)),
                    Calls => Some(Action::VoicePanel),
                    Favorites => {
                        if mini {
                            self.expand(can_dock);
                            self.focus = false;
                        }
                        self.query.clear();
                        self.filter = if favorites && !mini && !labeled {
                            RoomFilter::All
                        } else {
                            RoomFilter::Favorites
                        };
                        None
                    }
                    Transfers => Some(Action::Navigate(Destination::Downloads)),
                    Recent => Some(Action::Quick),
                    Preferences => Some(Action::Preferences),
                };
            }
        }
        let last = Favorites.center_y(area, menu, labeled);
        let next = Transfers.center_y(area, menu, labeled);
        let normal = next - last >= 77.;
        let home = if normal {
            rect(
                area.left(),
                last + ((next - last) * 0.5).min(52.) - 19.,
                area.width(),
                38.,
            )
        } else {
            // At the minimum native-window height, share the menu row.
            rect(area.right() - 58., area.top() + 4., 56., 36.)
        };
        let hit = flat_action(ui, home, ui.id().with("rail-home"), "Domů");
        let ink = if hit.hovered() || hit.has_focus() {
            s.accent
        } else {
            s.sub
        };
        if normal {
            let at = pos2(x, home.center().y - if labeled { 0. } else { 8. });
            p.add(Shape::line(
                [
                    (-9., 0.),
                    (0., -8.),
                    (9., 0.),
                    (7., 0.),
                    (7., 7.),
                    (2., 7.),
                    (2., 2.),
                    (-2., 2.),
                    (-2., 7.),
                    (-7., 7.),
                    (-7., 0.),
                    (-9., 0.),
                ]
                .into_iter()
                .map(|(x, y)| at + vec2(x, y))
                .collect(),
                Stroke::new(1.4_f32, ink),
            ));
            if labeled {
                text(p, area.left() + FLUENT_RAIL, at.y, "Domů", 16., ink);
            } else {
                center(p, home.center() + vec2(0., 10.), "Domů", 13., ink);
            }
        } else {
            center(p, home.center(), "Domů", 14., ink);
        }
        if hit
            .on_hover_text("Domů · připojené místnosti zůstanou otevřené")
            .clicked()
        {
            self.clear();
            return Some(Action::Add);
        }
        action
    }

    fn fluent_tabs(&mut self, ui: &mut Ui, area: Rect, folders: &Folders) -> Option<Action> {
        let palette = swatch();
        let mut result = None;
        for (i, (label, x, w, selected)) in [
            ("Vše", 0., 36., self.filter == RoomFilter::All),
            (
                "Oblíbené",
                40.,
                area.width() - 106.,
                self.filter == RoomFilter::Favorites,
            ),
            (
                "Složky",
                area.width() - 62.,
                62.,
                matches!(self.filter, RoomFilter::Named(_) | RoomFilter::Unfiled),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let r = rect(area.left() + x, area.top(), w, area.height());
            let hit = flat_action(ui, r, ui.id().with(("room-tab", i)), label);
            center(
                ui.painter(),
                r.center() - vec2(0., 2.),
                label,
                15.,
                if selected {
                    palette.accent
                } else {
                    palette.text
                },
            );
            if selected {
                ui.painter()
                    .rect_filled(r.with_min_y(r.bottom() - 3.), 1, palette.accent);
            }
            if i == 2 {
                let menu = if selected {
                    hit.on_hover_text(self.filter.label())
                } else {
                    hit
                };
                result = self.folder_menu(&menu, folders);
            } else if hit.clicked() {
                self.voice_selected = false;
                self.filter = if i == 0 {
                    RoomFilter::All
                } else {
                    RoomFilter::Favorites
                };
            }
        }
        result
    }

    fn filters(&mut self, ui: &mut Ui, area: Rect, folders: &Folders) -> Option<Action> {
        if let RoomFilter::Named(name) = &self.filter
            && !folders.names().any(|n| n == name)
        {
            self.filter = RoomFilter::All;
        }
        if swatch().fluent {
            return self.fluent_tabs(ui, area, folders);
        }
        let x = area.left();
        let chip = |ui: &mut Ui, a, b, label, active| {
            button_response(
                ui,
                rect(x + a, area.top(), b, 29.),
                label,
                None,
                if active {
                    swatch().selected
                } else {
                    swatch().input
                },
                if active {
                    swatch().accent
                } else {
                    swatch().sub
                },
            )
        };
        let narrow = area.width() < 204.;
        if chip(ui, 0., 40., "Vše", self.filter == RoomFilter::All).clicked() {
            self.filter = RoomFilter::All;
        }
        if chip(
            ui,
            42.,
            if narrow { 40. } else { 88. },
            if narrow { "★" } else { "★ Oblíbené" },
            self.filter == RoomFilter::Favorites,
        )
        .on_hover_text("Oblíbené místnosti")
        .clicked()
        {
            self.filter = RoomFilter::Favorites;
        }
        let (name, active) = match &self.filter {
            RoomFilter::Unfiled => ("Bez složky", true),
            RoomFilter::Named(name) => (name.as_str(), true),
            _ => ("Složky", false),
        };
        let offset = if narrow { 84. } else { 132. };
        let menu = chip(ui, offset, area.width() - offset, "", active).on_hover_text(name);
        let tint = if active {
            swatch().accent
        } else {
            swatch().sub
        };
        fit_text(
            ui.painter(),
            menu.rect
                .shrink2(vec2(5., 0.))
                .with_max_x(menu.rect.right() - 18.),
            name,
            13.,
            tint,
        );
        let at = menu.rect.right_center() - vec2(10., 0.);
        ui.painter().add(Shape::line(
            vec![at - vec2(4., 2.), at + vec2(0., 2.), at + vec2(4., -2.)],
            Stroke::new(1.5_f32, tint),
        ));
        self.folder_menu(&menu, folders)
    }

    fn folder_menu(&mut self, menu: &Response, folders: &Folders) -> Option<Action> {
        let mut result = None;
        Popup::menu(menu).show(|ui| {
            ui.set_width(190.);
            ScrollArea::vertical().max_height(225.).show(ui, |ui| {
                for choice in std::iter::once(RoomFilter::Unfiled)
                    .chain(folders.names().map(|n| RoomFilter::Named(n.into())))
                {
                    if ui
                        .selectable_label(self.filter == choice, choice.label())
                        .clicked()
                    {
                        self.filter = choice;
                        ui.close();
                    }
                }
            });
            ui.separator();
            if ui.button("Spravovat složky…").clicked() {
                result = Some(Action::Folders(FolderEditor::default()));
                ui.close();
            }
        });
        result
    }

    fn show(&mut self, ui: &mut Ui, area: Rect, app: &BitWave, can_dock: bool) -> Option<Action> {
        let fluent = swatch().fluent;
        let mini = area.width() < 100.;
        self.moving = app.effects.moving;
        let mut rail_action = None;
        let area = if fluent {
            let rail = area.with_max_x(area.left() + FLUENT_RAIL);
            rail_action = self.fluent_rail(ui, rail, app, can_dock, mini);
            if mini {
                return rail_action;
            }
            area.with_min_x(rail.right())
        } else {
            area
        };
        let strip = (!fluent && area.width() >= 310.).then(|| area.with_max_x(area.left() + 60.));
        let area = area.with_min_x(strip.map_or(area.left(), |r| r.right()));
        let p = ui.painter().clone();
        if !fluent {
            p.rect_filled(area, 0, swatch().input);
            p.vline(
                area.right(),
                area.y_range(),
                Stroke::new(1_f32, swatch().border),
            );
            p.hline(
                area.x_range(),
                area.top() + 72.,
                Stroke::new(1_f32, swatch().border),
            );
        }
        let inner = area.shrink2(vec2(if mini { 4. } else { 12. }, 0.));
        let top = area.top();
        let history = if app.find.ephemeral {
            None
        } else {
            app.find.history.as_ref()
        };
        let drag = history.filter(|_| !mini).and_then(|h| {
            let payload = DragAndDrop::payload::<DragRoom>(ui.ctx())?;
            let entry = h.entries.iter().find(|e| Id::new(&e.code) == payload.0)?;
            Some((&h.folders, entry))
        });
        let mut action = if let Some((folders, entry)) = drag {
            let from = if fluent { top + 6. } else { top + 80. };
            let until = if fluent {
                top + 156.
            } else {
                top + FIRST_ROOM - 4.
            };
            folder_targets(ui, inner.with_min_y(from).with_max_y(until), folders, entry)
        } else if fluent {
            rail_action
        } else {
            quick_links(
                ui,
                inner
                    .with_min_y(top + 80.)
                    .with_max_y(top + 80. + NAV_HEIGHT),
                app,
                mini,
            )
        };
        let mut enter = false;
        let mut start = top + 80. + NAV_HEIGHT;
        let toggle = rect(inner.right() - 37., top + 18., 36., 36.);
        if drag.is_some() {
            if fluent {
                start = top + 157.;
            } else {
                brand(&p, inner.left() + 4., top + 36.);
                start = top + FIRST_ROOM;
            }
        } else if mini {
            if icon_button(
                ui,
                rect(area.center().x - 20., start, 40., 36.),
                Icon::History,
                "Nedávné místnosti a hledání  ·  Ctrl + K",
                swatch().input,
                swatch().sub,
            ) {
                action = Some(Action::Quick);
            }
            start += 42.;
            if icon_button(
                ui,
                rect(area.center().x - 19., top + 17., 38., 38.),
                Icon::Sidebar,
                "Zobrazit místnosti  ·  /",
                swatch().selected,
                swatch().accent,
            ) {
                self.expand(can_dock);
            }
        } else {
            let search = if fluent {
                text(&p, inner.left(), top + 27., "Místnosti", 22., swatch().text);
                let r = rect(inner.right() - 34., top + 10., 34., 34.);
                let label = if can_dock {
                    "Sbalit seznam místností"
                } else {
                    "Zavřít seznam místností"
                };
                let hit = flat_action(ui, r, ui.id().with("close-rooms"), label);
                icon(
                    &p,
                    r.center(),
                    if can_dock { Icon::Sidebar } else { Icon::Close },
                    swatch().sub,
                );
                if hit.on_hover_text(label).clicked() {
                    if can_dock {
                        self.collapsed = true;
                    }
                    self.clear();
                }
                rect(inner.left(), top + 54., inner.width(), 36.)
            } else {
                brand(&p, inner.left() + 4., top + 36.);
                if icon_button(
                    ui,
                    toggle,
                    Icon::Sidebar,
                    "Sbalit seznam místností",
                    swatch().input,
                    swatch().sub,
                ) {
                    if can_dock {
                        self.collapsed = true;
                    }
                    self.clear();
                }
                text(
                    &p,
                    inner.left() + 4.,
                    top + NAV_HEIGHT + 96.,
                    "Místnosti",
                    17.,
                    swatch().text,
                );
                rect(inner.left(), top + NAV_HEIGHT + 116., inner.width(), 36.)
            };
            let id = Id::new("sidebar-room-query");
            if ui.is_visible() && std::mem::take(&mut self.focus) {
                ui.memory_mut(|m| m.request_focus(id));
            }
            panel(
                &p,
                search,
                if fluent { 2 } else { 10 },
                if fluent {
                    Color32::from_black_alpha(45)
                } else {
                    swatch().field
                },
                if ui.memory(|m| m.has_focus(id)) {
                    swatch().accent
                } else if fluent {
                    Color32::from_white_alpha(98)
                } else {
                    swatch().field
                },
            );
            icon(
                &p,
                search.left_center() + vec2(17., 0.),
                Icon::Search,
                swatch().sub,
            );
            let input = ui.place(
                search.shrink2(vec2(32., 5.)),
                TextEdit::singleline(&mut self.query)
                    .id(id)
                    .char_limit(64)
                    .frame(false)
                    .vertical_align(Align::Center)
                    .desired_width(f32::INFINITY)
                    .hint_text(RichText::new("Hledat místnost").color(swatch().sub)),
            );
            enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if self.query.is_empty() {
                center(
                    &p,
                    search.right_center() - vec2(15., 0.),
                    "/",
                    14.,
                    swatch().sub,
                );
            } else if icon_button(
                ui,
                rect(search.right() - 30., search.top() + 4., 28., 28.),
                Icon::Close,
                "Vymazat hledání",
                swatch().field,
                swatch().sub,
            ) {
                self.query.clear();
                input.request_focus();
            }
            start = if fluent {
                top + 98.
            } else {
                top + NAV_HEIGHT + 162.
            };
            if let Some(h) = history {
                action = self
                    .filters(
                        ui,
                        rect(
                            inner.left(),
                            start,
                            inner.width(),
                            if fluent { 38. } else { 29. },
                        ),
                        &h.folders,
                    )
                    .or(action);
                start += if fluent { 46. } else { 36. };
            }
        }
        let add = inner
            .with_min_y(area.bottom() - 54.)
            .with_max_y(area.bottom() - 14.);
        let adding = if fluent {
            let r = add.translate(vec2(0., -2.));
            let hit = flat_action(ui, r, ui.id().with("add-room"), "Přidat místnost");
            let ink = if hit.hovered() || hit.has_focus() {
                swatch().accent
            } else {
                swatch().text
            };
            icon(&p, r.left_center() + vec2(13., 0.), Icon::Plus, ink);
            text(
                &p,
                r.left() + 32.,
                r.center().y,
                "Přidat místnost",
                16.,
                ink,
            );
            hit.clicked()
        } else if mini {
            icon_button(
                ui,
                add.shrink2(vec2(8., 0.)),
                Icon::Plus,
                "Přidat místnost",
                swatch().field,
                swatch().accent,
            )
        } else {
            button(
                ui,
                add,
                "Přidat místnost",
                Some(Icon::Plus),
                swatch().field,
                swatch().text,
            )
        };
        if adding {
            return Some(Action::Add);
        }
        let current = Online {
            id: app.tab_id,
            title: &app.find.title,
            tag: app.ticket_tag,
            room: &app.room,
            unread: app.alerts.unread,
            unread_mentions: app.alerts.unread_mentions,
            notices: app.local.notices,
            calling: app.call.is_some(),
            requesting: app.requesting,
            presenting: app.sharing.is_some()
                || app.room.sharing.is_some() && app.room.sharing == app.me,
        };
        let mut rows = self.entries(
            app.hub.parked().chain(std::iter::once(current)),
            history,
            mini,
        );
        if strip.is_some() || mini || matches!(self.filter, RoomFilter::All | RoomFilter::Favorites)
        {
            rows.sort_by_key(|r| {
                (
                    !r.pinned(),
                    history
                        .and_then(|h| h.favorite_rank(r.tag))
                        .unwrap_or(usize::MAX),
                )
            });
        }
        if let Some(strip) = strip {
            let n = rows.partition_point(Entry::pinned);
            action = self
                .favorites(ui, strip, &rows[..n], app.tab_id, history)
                .or(action);
        }
        if !mini {
            self.filter_rows(&mut rows, history);
        }
        let favorites = if mini || matches!(self.filter, RoomFilter::All | RoomFilter::Favorites) {
            rows.partition_point(Entry::pinned)
        } else {
            rows.sort_by_key(|r| r.live.is_none());
            0
        };
        if enter && let Some(row) = rows.first() {
            return Some(row.open());
        }
        let view = (if fluent {
            area.with_min_x(area.left() + 5.)
        } else {
            inner
        })
        .with_min_y(start)
        .with_max_y(add.top() - 6.);
        let mut list = ui.new_child(UiBuilder::new().max_rect(view));
        list.set_clip_rect(view.intersect(ui.clip_rect()));
        if rows.is_empty() {
            if enter {
                ui.memory_mut(|m| m.request_focus(Id::new("sidebar-room-query")));
            }
            let favorites_only = self.filter == RoomFilter::Favorites && self.query.is_empty();
            center(
                &p,
                view.center() - vec2(0., if favorites_only { 37. } else { 20. }),
                if favorites_only {
                    "Zatím nic v oblíbených"
                } else {
                    "Žádné výsledky"
                },
                14.,
                swatch().sub,
            );
            if favorites_only {
                center(
                    &p,
                    view.center() - vec2(0., 15.),
                    "Přidej místnost hvězdičkou.",
                    14.,
                    swatch().text,
                );
            }
            if button(
                &mut list,
                Rect::from_center_size(view.center() + vec2(0., 20.), vec2(148., 32.)),
                if favorites_only {
                    "Všechny místnosti"
                } else {
                    "Zrušit filtry"
                },
                None,
                swatch().field,
                swatch().accent,
            ) {
                self.filter = RoomFilter::All;
                self.query.clear();
            }
            return action;
        }
        let selected = (app.tab_id, mini);
        let reveal = self.revealed.replace(selected) != Some(selected);
        let split = favorites + rows[favorites..].partition_point(|r| r.live.is_some());
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt(("rooms", mini, &self.query, &self.filter))
            .show(&mut list, |ui| {
                ui.spacing_mut().item_spacing.y = if fluent { 0. } else { 3. };
                for (label, group) in [
                    ("★ OBLÍBENÉ", &rows[..favorites]),
                    ("PŘIPOJENÉ", &rows[favorites..split]),
                    ("ULOŽENÉ", &rows[split..]),
                ] {
                    if group.is_empty() {
                        continue;
                    }
                    if !mini {
                        let (r, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
                        let heading = if fluent {
                            if label == "ULOŽENÉ"
                                && matches!(self.filter, RoomFilter::Named(_) | RoomFilter::Unfiled)
                            {
                                self.filter.label().to_uppercase()
                            } else {
                                label.trim_start_matches("★ ").to_owned()
                            }
                        } else {
                            format!("{label}   {}", group.len())
                        };
                        let ink = if fluent {
                            swatch().text.gamma_multiply(0.82)
                        } else {
                            swatch().sub
                        };
                        fit_text(
                            ui.painter(),
                            r.with_min_x(r.left() + if fluent { 12. } else { 4. }),
                            &heading,
                            13.,
                            ink,
                        );
                    }
                    for row in group {
                        let height = if fluent {
                            if row.live.is_some() { 56. } else { 48. }
                        } else if mini {
                            46.
                        } else {
                            50.
                        };
                        let (tile, _) = ui.allocate_exact_size(
                            vec2(ui.available_width() - if fluent { 0. } else { 4. }, height),
                            Sense::hover(),
                        );
                        if reveal && row.live.as_ref().is_some_and(|s| s.id == app.tab_id) {
                            ui.scroll_to_rect(tile, None);
                        }
                        if !ui.is_rect_visible(tile) {
                            continue;
                        }
                        let key = row
                            .live
                            .as_ref()
                            .map(|s| Id::new(("tab", s.id)))
                            .unwrap_or_else(|| Id::new(&row.saved.unwrap().code));
                        let mut item = ui.new_child(UiBuilder::new().id_salt(key).max_rect(tile));
                        if let Some(a) = row.paint(&mut item, tile, app.tab_id, history, mini, self)
                        {
                            action = Some(a);
                        }
                    }
                }
            });
        action
    }
}

impl Entry<'_> {
    fn paint(
        &self,
        ui: &mut Ui,
        tile: Rect,
        current: u64,
        history: Option<&History>,
        mini: bool,
        nav: &mut Sidebar,
    ) -> Option<Action> {
        let fluent = swatch().fluent;
        let active = self.live.as_ref().is_some_and(|s| s.id == current);
        let n = self.live.as_ref().map_or_else(
            || history.zip(self.tag).map_or(0, |(h, t)| h.reads.count(t)),
            |s| s.unread,
        );
        let title = self.title();
        let (subtitle, tint) = self.subtitle(nav, active);
        let main = if mini {
            tile
        } else {
            tile.with_max_x(tile.right() - 29.)
        };
        let sortable = self
            .tag
            .filter(|_| self.pinned() && (mini || (fluent && nav.filter == RoomFilter::Favorites)));
        let draggable = self.saved.filter(|_| {
            !mini
                && sortable.is_none()
                && history.is_some_and(|h| h.folders.names().next().is_some())
        });
        let sense = if draggable.is_some() || sortable.is_some() {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let hit = ui
            .interact(main, ui.id().with("open"), sense)
            .on_hover_cursor(CursorIcon::PointingHand);
        if hit.drag_started_by(PointerButton::Primary) {
            if let Some(tag) = sortable {
                hit.dnd_set_drag_payload(DragFavorite(tag));
            } else if let Some(saved) = draggable {
                hit.dnd_set_drag_payload(DragRoom(Id::new(&saved.code)));
            }
            ui.ctx().request_repaint();
        }
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, title));
        let show_tools = ui.rect_contains_pointer(tile) || hit.has_focus();
        let p = ui.painter();
        let bg = if fluent {
            if active || hit.dragged() {
                swatch().accent.gamma_multiply(0.15)
            } else {
                let t = transition(
                    ui,
                    hit.id.with("row-hover"),
                    u8::from(show_tools) as f32,
                    0.1,
                );
                Color32::from_white_alpha((19. * t) as u8)
            }
        } else {
            hover_color(ui, &hit, nav.moving, active || hit.dragged())
        };
        panel(
            p,
            tile,
            if fluent { 0 } else { 10 },
            bg,
            if hit.has_focus() { IRIS } else { bg },
        );
        let y = tile.center().y;
        if active {
            if fluent {
                p.rect_filled(tile.with_max_x(tile.left() + 4.5), 0, swatch().accent);
            } else {
                p.rect_filled(rect(tile.left(), y - 11., 3., 22.), 2, swatch().accent);
            }
        }
        let at = if mini {
            tile.center()
        } else {
            pos2(tile.left() + if fluent { 27. } else { 25. }, y)
        };
        let presenting = self
            .live
            .as_ref()
            .is_some_and(|s| s.presenting || s.room.sharing.is_some());
        let box_size = if fluent { 28. } else { 35. };
        let badge_box = Rect::from_center_size(at, vec2(box_size, box_size));
        let ink = if presenting {
            AMBER
        } else if active {
            swatch().accent
        } else if fluent {
            swatch().text
        } else {
            color(title.bytes().map(u32::from).sum())
        };
        if !nav.icons.draw_saved(ui, badge_box, history, self.saved) {
            if fluent {
                if let Some(e) = self.saved.filter(|s| !s.icon.is_empty()) {
                    center(
                        &p.with_clip_rect(badge_box.intersect(ui.clip_rect())),
                        at,
                        &e.icon,
                        if e.icon.chars().count() > 2 { 12. } else { 15. },
                        ink,
                    );
                } else {
                    room_symbol(p, at, self.live.is_none() && subtitle != "Veřejná", ink);
                }
            } else {
                let mark = self
                    .saved
                    .map(badge)
                    .unwrap_or_else(|| title.chars().take(1).collect::<String>().to_uppercase());
                p.rect_filled(badge_box, 10, ink.gamma_multiply(0.14));
                center(
                    &p.with_clip_rect(badge_box.intersect(ui.clip_rect())),
                    at,
                    &mark,
                    if mark.chars().count() > 2 { 12. } else { 15. },
                    ink,
                );
            }
        }
        if presenting {
            // Keep the room icon and the top-right unread counter visible.
            let screen = rect(at.x + 5., at.y + 8., 15., 10.);
            p.rect_filled(screen.expand(2.), 3, bg);
            panel(p, screen, 2, swatch().ink, AMBER);
            p.rect_filled(rect(at.x + 9., at.y + 19., 7., 2.), 1, AMBER);
        } else if !fluent
            && self
                .live
                .as_ref()
                .is_some_and(|s| s.calling || s.room.listener_count() > 0)
        {
            let point = at + vec2(12., 10.);
            p.circle_filled(point, 11., bg);
            icon(p, point, Icon::Phone, swatch().accent);
        }
        if mini {
            if n > 0 {
                let label = if n > 99 { "99+".into() } else { n.to_string() };
                let width = if n > 9 { 25. } else { 17. };
                let r = rect(tile.right() - width, tile.top(), width, 17.);
                p.rect_filled(r, 9, swatch().accent);
                center(p, r.center(), &label, 11., swatch().ink);
            }
        } else if fluent {
            let end = if show_tools || self.pinned() {
                main.right()
            } else {
                tile.right() - 9.
            };
            let extra = unread_badge(ui, end, y, n);
            let line = tile.with_min_x(tile.left() + 48.).with_max_x(end - extra);
            let title_line = if self.live.is_some() {
                line.with_max_y(y)
            } else {
                line
            };
            fit_text(p, title_line, title, 16., swatch().text);
            if let Some(room) = &self.live {
                let info = if !room.room.reconnecting
                    && !room.calling
                    && !room.requesting
                    && !room.presenting
                    && room.room.sharing.is_none()
                    && room.room.listener_count() == 0
                {
                    format!(
                        "{} / {} členů",
                        room.room.members.len(),
                        crate::room::CAPACITY
                    )
                } else {
                    subtitle.clone()
                };
                fit_text(
                    p,
                    line.with_min_y(y - 4.).with_max_y(tile.bottom() - 4.),
                    &info,
                    14.,
                    if tint == swatch().sub {
                        swatch().text.gamma_multiply(0.90)
                    } else {
                        tint
                    },
                );
            }
        } else {
            let extra = unread_badge(ui, main.right() - 3., y, n);
            let name = rect(tile.left() + 50., y - 20., main.width() - 53. - extra, 21.);
            fit_text(
                p,
                name,
                title,
                15.,
                if active {
                    swatch().accent
                } else {
                    swatch().text
                },
            );
            let short = self.live.as_ref().and_then(|s| {
                let voices = s.room.listener_count();
                (name.width() < 116.
                    && voices > 0
                    && !s.calling
                    && !s.presenting
                    && !s.requesting
                    && !s.room.reconnecting
                    && s.room.sharing.is_none())
                .then(|| format!("Hovor · {voices}"))
            });
            fit_text(
                p,
                name.translate(vec2(0., 20.)),
                short.as_deref().unwrap_or(&subtitle),
                13.,
                tint,
            );
        }
        let mut action = hit.clicked().then(|| self.open());
        if let Some(target) = sortable
            && let Some(h) = history
        {
            if let Some(from) = hit.dnd_hover_payload::<DragFavorite>()
                && from.0 != target
            {
                let below = h.favorite_rank(Some(from.0)) < h.favorite_rank(Some(target));
                let y = if below { tile.bottom() } else { tile.top() };
                p.hline(tile.x_range(), y, Stroke::new(2_f32, swatch().accent));
            }
            if let Some(from) = hit.dnd_release_payload::<DragFavorite>()
                && from.0 != target
            {
                action = Some(Action::Reorder(from.0, target));
            }
        }
        let settings = || match &self.live {
            Some(s) => Action::Settings(s.id),
            None => Action::Edit(self.saved.unwrap().clone()),
        };
        hit.on_hover_ui(|ui| {
            ui.set_max_width(282.);
            ui.label(RichText::new(title).size(16.).strong().color(swatch().text));
            ui.colored_label(tint, &subtitle);
            if let Some((e, h)) = self.saved.zip(history)
                && let Some(folder) = h.folders.for_code(&e.code)
            {
                ui.colored_label(swatch().sub, format!("Složka · {folder}"));
            }
            if n > 0 {
                ui.colored_label(swatch().accent, format!("Nepřečtené zprávy · {n}"));
            }
            if let Some(s) = &self.live
                && !s.room.reconnecting
                && !s.room.members.is_empty()
            {
                ui.separator();
                ui.colored_label(swatch().sub, format!("Členové · {}", s.room.members.len()));
                for m in s.room.members.values() {
                    let (status, color) = if s.room.sharing == Some(m.id) {
                        ("  ·  sdílí", AMBER)
                    } else if m.listening {
                        ("  ·  v hovoru", swatch().accent)
                    } else {
                        ("", swatch().text)
                    };
                    ui.colored_label(color, format!("{}{status}", m.name));
                }
            }
            ui.separator();
            if sortable.is_some() {
                ui.colored_label(swatch().sub, "Přetažením změníš pořadí");
            }
            if draggable.is_some() {
                ui.colored_label(swatch().sub, "Přetažením přesuň do složky");
            }
            ui.colored_label(swatch().sub, "Pravé tlačítko · Další možnosti");
        })
        .context_menu(|ui| {
            ui.set_width(204.);
            if ui.button("Nastavení místnosti").clicked() {
                action = Some(settings());
                ui.close();
            }
            if let Some((e, h)) = self.saved.zip(history) {
                if e.pinned
                    && let Some(tag) = self.tag
                {
                    for (offset, label) in [(-1, "Posunout nahoru"), (1, "Posunout dolů")] {
                        if let Some(other) = h.adjacent_favorite(tag, offset)
                            && ui.button(label).clicked()
                        {
                            action = Some(Action::Reorder(tag, other));
                            ui.close();
                        }
                    }
                }
                if ui
                    .button(if e.pinned {
                        "Odebrat z oblíbených"
                    } else {
                        "Přidat k oblíbeným"
                    })
                    .clicked()
                {
                    action = Some(Action::Pin(e.clone()));
                    ui.close();
                }
                let folder = h.folders.for_code(&e.code);
                ui.separator();
                settings_ui::heading(ui, "Přesunout do složky");
                ScrollArea::vertical().max_height(180.).show(ui, |ui| {
                    if let Some(choice) = folder_choices(ui, &h.folders, folder) {
                        action = Some(Action::Assign(e.code.clone(), choice));
                        ui.close();
                    }
                });
                if ui.button("Spravovat složky…").clicked() {
                    action = Some(Action::Folders(FolderEditor::select(folder)));
                    ui.close();
                }
            }
        });
        if !mini {
            let mut gear = rect(tile.right() - 28., y - 13., 26., 26.);
            if let Some(e) = self.saved {
                let half = if fluent { tile.height() * 0.5 } else { 25. };
                let star = rect(tile.right() - 28., tile.top(), 26., half);
                let hit = ui
                    .interact(star, ui.id().with("star"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(if e.pinned {
                        "Odebrat z oblíbených"
                    } else {
                        "Přidat k oblíbeným"
                    });
                let tint = if e.pinned || hit.hovered() || hit.has_focus() {
                    color(2)
                } else {
                    swatch().sub
                };
                if show_tools || hit.has_focus() || e.pinned {
                    center(
                        ui.painter(),
                        star.center(),
                        if e.pinned { "★" } else { "☆" },
                        17.,
                        tint,
                    );
                }
                if hit.clicked() {
                    action = Some(Action::Pin(e.clone()));
                }
                gear = star.translate(vec2(0., half));
            }
            if personal::gear_when(ui, gear, "list", title, show_tools || (active && !fluent)) {
                action = Some(settings());
            }
        }
        action
    }
}

impl BitWave {
    pub(in crate::app) fn room_sidebar(
        &mut self,
        ui: &mut Ui,
        layout: &room_layout::RoomLayout,
    ) -> bool {
        let ctx = ui.ctx();
        let mut nav = std::mem::take(&mut self.hub.sidebar);
        nav.sections_expanded &= swatch().fluent;
        nav.voice_selected &= layout.members.is_some() || self.members_drawer;
        if layout.can_dock {
            nav.temporary |= nav.drawer && nav.collapsed;
            nav.drawer = false;
        } else if nav.temporary {
            nav.drawer = true;
        }
        if nav.sections_expanded {
            if self.room_shortcuts_enabled(ctx)
                && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            {
                nav.sections_expanded = false;
                ctx.request_repaint();
            }
        } else if self.room_shortcuts_enabled(ctx) {
            if !ctx.wants_keyboard_input()
                && ctx.input_mut(|i| {
                    let shortcut = i.consume_key(Modifiers::NONE, Key::Slash);
                    // Czech layouts can produce the character via Shift + 7.
                    let before = i.events.len();
                    i.events
                        .retain(|e| !matches!(e, eframe::egui::Event::Text(s) if s == "/"));
                    shortcut || before != i.events.len()
                })
            {
                nav.temporary = nav.collapsed;
                nav.drawer = !layout.can_dock;
                nav.focus = true;
            }
            if (nav.drawer
                || nav.temporary
                || ctx.memory(|m| m.has_focus(Id::new("sidebar-room-query")))
                || (!ctx.wants_keyboard_input()
                    && (!nav.query.is_empty() || nav.filter != RoomFilter::All)))
                && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            {
                nav.clear();
                ctx.memory_mut(|m| m.surrender_focus(Id::new("sidebar-room-query")));
            }
        }
        let sections = nav.sections_expanded;
        let (progress, rooms_progress) = if swatch().fluent && self.effects.moving {
            let rooms = !sections && (nav.drawer || layout.rail.width() > FLUENT_RAIL);
            (
                transition(
                    ui,
                    Id::new("sections-open"),
                    u8::from(sections) as f32,
                    0.18,
                ),
                transition(ui, Id::new("rooms-open"), u8::from(rooms) as f32, 0.18),
            )
        } else {
            (1., 1.)
        };
        let action = if nav.drawer || sections {
            // The compact call bar is outside the room and remains usable.
            let area = ui.max_rect().with_max_y(layout.main.bottom());
            Area::new(Id::new(("rooms-drawer", sections)))
                .order(Order::Foreground)
                .movable(false)
                .fixed_pos(area.min)
                .constrain(false)
                .fade_in(false)
                .show(ctx, |ui| {
                    ui.set_min_size(area.size());
                    let width = if sections {
                        layout.rail.width().max(264.)
                    } else if swatch().fluent {
                        264.
                    } else {
                        272.
                    };
                    let drawer = area.with_max_x(area.left() + width);
                    if swatch().fluent {
                        if sections {
                            ui.painter().rect_filled(drawer, 0, swatch().input);
                        } else {
                            let mut surface =
                                ui.new_child(UiBuilder::new().id_salt("surface").max_rect(drawer));
                            reveal_rooms(&mut surface, drawer, rooms_progress);
                            self.room_surface(&surface, drawer, fluent::Strip::Drawer);
                        }
                    }
                    let shade = area.with_min_x(drawer.right());
                    ui.painter()
                        .rect_filled(shade, 0, Color32::from_black_alpha(140));
                    if ui
                        .interact(shade, ui.id().with("close"), Sense::click())
                        .clicked()
                    {
                        if sections {
                            nav.sections_expanded = false;
                        } else {
                            nav.clear();
                        }
                        ctx.request_repaint();
                        return None;
                    }
                    if sections {
                        nav.moving = self.effects.moving;
                        let mini = !nav.drawer && layout.rail.width() <= FLUENT_RAIL;
                        let r = drawer.translate(vec2(-16. * (1. - progress), 0.));
                        ui.multiply_opacity(0.65 + 0.35 * progress);
                        return nav.fluent_rail(ui, r, self, layout.can_dock, mini);
                    }
                    reveal_rooms(ui, drawer, rooms_progress);
                    nav.show(ui, drawer, self, false)
                })
                .inner
        } else {
            let mut list =
                ui.new_child(UiBuilder::new().id_salt("room-rail").max_rect(layout.rail));
            reveal_rooms(&mut list, layout.rail, rooms_progress);
            nav.show(&mut list, layout.rail, self, layout.can_dock)
        };
        self.hub.sidebar = nav;
        let Some(action) = action else {
            return false;
        };
        match action {
            Action::VoicePanel => {
                self.hub.sidebar.clear();
                let visible = layout.members.is_some() || self.members_drawer;
                self.hub.sidebar.voice_selected = !visible;
                if layout.can_dock {
                    self.hub.members_hidden = visible;
                    self.hub.members_shown = !visible;
                } else {
                    self.members_drawer = !visible;
                }
                ui.ctx().request_repaint();
            }
            Action::Quick => {
                self.hub.sidebar.clear();
                self.open_quick();
            }
            Action::Preferences => {
                self.hub.sidebar.clear();
                self.open_tab(Tab::Voice);
            }
            Action::Reorder(source, target) => {
                if let Err(e) = self.find.saved().move_favorite(source, target) {
                    self.error = e.to_string();
                }
            }
            Action::Navigate(dest) => {
                self.hub.sidebar.clear();
                match dest {
                    Destination::Friends => self.open_friends(false),
                    Destination::Messages => self.open_friends(true),
                    Destination::Downloads => self.open_downloads(),
                }
            }
            Action::Select(id) => {
                self.hub.sidebar.clear();
                if self.tab_id != id {
                    self.hub.select(id);
                }
            }
            Action::Join(e) => {
                self.hub.sidebar.clear();
                self.find.rooms.next = Some(e);
            }
            Action::Add => return true,
            Action::Settings(id) => {
                self.hub.sidebar.clear();
                if self.tab_id == id {
                    self.open_tab(Tab::Room);
                } else {
                    self.hub.settings(id);
                }
            }
            Action::Edit(e) => {
                self.hub.sidebar.clear();
                self.edit_saved(&e);
            }
            Action::Pin(e) => {
                if let Err(err) = self
                    .find
                    .saved()
                    .preferences(&e.code, e.icon, !e.pinned, e.nickname)
                {
                    self.error = err.to_string();
                }
            }
            Action::Assign(code, name) => {
                if let Err(err) = self.find.saved().assign_folder(&code, name.as_deref()) {
                    self.error = err.to_string();
                }
            }
            Action::Folders(editor) => {
                self.hub.sidebar.clear();
                self.find.rooms.folders = Some(editor);
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Event as E;

    fn nav_frame(
        app: &BitWave,
        width: f32,
    ) -> impl FnMut(Vec<E>) -> (Option<Action>, FullOutput) + '_ {
        let ctx = Context::default();
        let mut nav = Sidebar::default();
        move |events| {
            let mut action = None;
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 860., 600.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        action = nav.show(ui, rect(0., 0., width, 600.), app, true);
                    });
                },
            );
            (action, out)
        }
    }

    fn pointer(pos: Pos2, pressed: bool) -> Vec<E> {
        vec![
            E::PointerMoved(pos),
            E::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn fluent_buttons_and_room_rows_follow_the_compact_rail() {
        crate::design::activate(Appearance {
            scheme: Scheme::Fluent,
            ..Default::default()
        });
        let mut app = BitWave::default();
        app.find.title = "Výpravy".into();
        app.find.history = Some(History::default());
        app.find.ephemeral = false;
        app.room.join(1, "Eva".into()).unwrap();
        app.alerts.unread = 108;
        for width in [60., 264., 296., 316.] {
            let mut frame = nav_frame(&app, width);
            let (_, out) = frame(vec![]);
            let printed = |label: &str| {
                out.shapes
                    .iter()
                    .any(|entry| matches!(&entry.shape,Shape::Text(t) if t.galley.text()==label))
            };
            for label in [
                "Místnosti",
                "PŘIPOJENÉ",
                "1 / 10 členů",
                "Výpravy",
                "Přidat místnost",
            ] {
                assert_eq!(printed(label), width > 60., "{label} at {width}");
            }
            assert!(printed("99+"));
            let mut click = |y| {
                let at = pos2(30., y);
                assert!(frame(pointer(at, true)).0.is_none());
                frame(pointer(at, false)).0
            };
            assert!(matches!(
                click(128.),
                Some(Action::Navigate(Destination::Friends))
            ));
            assert!(matches!(
                click(180.),
                Some(Action::Navigate(Destination::Messages))
            ));
            assert!(matches!(click(232.), Some(Action::VoicePanel)));
            assert!(matches!(
                click(516.),
                Some(Action::Navigate(Destination::Downloads))
            ));
            assert!(matches!(click(566.), Some(Action::Quick)));
        }
        crate::design::activate(Appearance {
            scheme: Scheme::Emerald,
            ..Default::default()
        });
    }

    #[test]
    fn fluent_destinations_fit_the_shortest_rail_with_either_title_bar() {
        for h in [380., 416., 514., 600., 1000.] {
            for (menu, labeled) in [(true, true), (true, false), (false, false)] {
                let rail = rect(0., 36., FLUENT_RAIL, h);
                let mut end = rail.top() + if menu { 46. } else { 0. };
                for section in Section::visible(labeled) {
                    let y = section.center_y(rail, menu, labeled);
                    assert!(
                        y - 19. >= end - 0.01,
                        "{} overlaps previous row",
                        section.label()
                    );
                    end = y + 19.;
                }
                assert!(end <= rail.bottom());
            }
        }
    }

    #[test]
    fn fluent_expanded_sections_dismiss_and_route_without_losing_the_draft() {
        crate::design::activate(Appearance {
            scheme: Scheme::Fluent,
            ..Default::default()
        });
        let ctx = Context::default();
        let mut app = BitWave {
            draft: "Rozepsáno".into(),
            ..Default::default()
        };
        app.hub.sidebar.collapsed = true;
        app.hub.sidebar.query = "Klub".into();
        let area = rect(0., 0., 860., 538.);
        let frame = |app: &mut BitWave, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(area),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let layout = app.room_layout(area);
                        app.room_sidebar(ui, &layout);
                    });
                },
            )
        };
        let click = |app: &mut BitWave, pos| {
            frame(app, pointer(pos, true));
            frame(app, pointer(pos, false));
        };
        let open =
            |app: &mut BitWave| {
                frame(app, vec![]);
                click(app, pos2(30., 23.));
                assert!(app.hub.sidebar.sections_expanded);
                frame(app, vec![]);
                let out = frame(app, vec![]);
                for section in Section::ORDER {
                    assert!(out.shapes.iter().any(|entry| {
                    matches!(&entry.shape, Shape::Text(t) if t.galley.text() == section.label())
                }), "missing {}", section.label());
                }
            };
        open(&mut app);
        frame(
            &mut app,
            vec![E::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(!app.hub.sidebar.sections_expanded);
        open(&mut app);
        click(&mut app, pos2(600., 240.));
        assert!(!app.hub.sidebar.sections_expanded);
        assert_eq!(app.hub.sidebar.query, "Klub");
        open(&mut app);
        click(&mut app, pos2(130., 180.));
        assert!(!app.hub.sidebar.sections_expanded && app.hub.sidebar.collapsed);
        assert!(app.social.open && app.social.conversations);
        assert_eq!(app.draft, "Rozepsáno");
        crate::design::activate(Appearance {
            scheme: Scheme::Emerald,
            ..Default::default()
        });
    }

    #[test]
    fn quick_links_work_in_both_sidebar_modes() {
        let app = BitWave::default();
        for width in [64., 232.] {
            let mut frame = nav_frame(&app, width);
            assert!(frame(vec![]).0.is_none());
            for (i, dest) in [
                Destination::Friends,
                Destination::Messages,
                Destination::Downloads,
            ]
            .into_iter()
            .enumerate()
            {
                let at = pos2(32., 97. + i as f32 * 36.);
                assert!(frame(pointer(at, true)).0.is_none());
                assert!(
                    matches!(frame(pointer(at,false)).0,Some(Action::Navigate(target)) if target==dest)
                );
            }
        }
    }

    #[test]
    fn favorite_strip_reorders_without_entering_and_honors_titlebar_offset() {
        let mut app = BitWave::default();
        let mut nav = Sidebar::default();
        let mut h = History::default();
        for id in 1..=3 {
            let code = format!("saved-{id}");
            nav.tags.insert(Id::new(&code), Some([id; 16]));
            h.entries.push(Saved {
                title: format!("Klub {id}"),
                code,
                pinned: true,
                ..Default::default()
            });
        }
        app.find.history = Some(h);
        app.find.ephemeral = false;
        // The narrow icon strip is independent of the current list filter.
        nav.query = "Bez výsledků".into();
        let ctx = Context::default();
        let mut frame = |events| {
            let mut action = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 1280., 720.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        action = nav.show(ui, rect(0., 36., 310., 600.), &app, true);
                    });
                },
            );
            action
        };
        let recent = pos2(30., 72.);
        let first = pos2(30., 173.);
        let last = pos2(30., 277.);
        assert!(frame(vec![]).is_none());
        assert!(frame(pointer(recent, true)).is_none());
        assert!(matches!(frame(pointer(recent, false)), Some(Action::Quick)));
        assert!(frame(pointer(first, true)).is_none());
        assert!(frame(vec![E::PointerMoved(first + vec2(0., 16.))]).is_none());
        assert!(frame(vec![E::PointerMoved(last)]).is_none());
        assert!(
            matches!(frame(pointer(last,false)),Some(Action::Reorder(a,b)) if a==[1;16] && b==[3;16])
        );
    }

    #[test]
    fn dragging_a_saved_room_to_a_folder_does_not_open_it() {
        let mut h = History::default();
        h.folders.save_name(None, "Hry").unwrap();
        h.entries.push(Saved {
            code: "saved-room".into(),
            title: "Výpravy".into(),
            ..Default::default()
        });
        let mut app = BitWave::default();
        app.find.ephemeral = false;
        app.find.history = Some(h);
        let mut frame = nav_frame(&app, 232.);
        let label = |out: FullOutput, name: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == name => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        assert!(frame(vec![]).0.is_none());
        let from = label(frame(vec![]).1, "Výpravy");
        assert!(frame(pointer(from, true)).0.is_none());
        assert!(
            frame(vec![E::PointerMoved(from - vec2(0., 24.))])
                .0
                .is_none()
        );
        let to = label(frame(vec![]).1, "Hry");
        assert!(frame(vec![E::PointerMoved(to)]).0.is_none());
        assert!(
            matches!(frame(pointer(to,false)).0,Some(Action::Assign(code,Some(folder))) if code=="saved-room" && folder=="Hry")
        );
    }

    #[test]
    fn search_matches_czech_titles_and_decomposed_letters() {
        assert_eq!(fold("Žluťoučký kůň"), "zlutoucky kun");
        assert_eq!(fold("VečeřE"), fold("Vec\u{30c}er\u{30c}e"));
    }

    #[test]
    fn connected_rooms_merge_by_tag_and_keep_tab_order() {
        let room = Room::default();
        let live = |id| Online {
            id,
            title: "Herní večer",
            tag: Some([id as u8; 16]),
            room: &room,
            unread: 3,
            unread_mentions: 0,
            notices: Default::default(),
            calling: false,
            requesting: false,
            presenting: false,
        };
        let mut h = History::default();
        let mut nav = Sidebar::default();
        for id in 1..=4 {
            let code = format!("saved-{id}");
            nav.tags.insert(Id::new(&code), Some([id; 16]));
            h.entries.push(Saved {
                code,
                title: "Herní večer".into(),
                pinned: id == 2 || id == 3,
                ..Default::default()
            });
        }
        let open = || [live(2), live(1)].into_iter();
        let rows = nav.entries(open(), Some(&h), false);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].live.as_ref().unwrap().id, 1);
        assert!(!rows[0].pinned() && rows[1].pinned());
        assert_eq!(rows[1].live.as_ref().unwrap().unread, 3);
        assert_eq!(nav.entries(open(), Some(&h), true).len(), 3);
        nav.filter = RoomFilter::Favorites;
        nav.query = "herni vecer".into();
        let mut rows = nav.entries(open(), Some(&h), false);
        nav.filter_rows(&mut rows, Some(&h));
        assert_eq!(rows.len(), 2);
        assert!(rows[0].live.is_some() && rows[1].live.is_none());
        nav.query = "nic".into();
        nav.filter_rows(&mut rows, Some(&h));
        assert!(rows.is_empty());
        assert_eq!(nav.entries(open(), None, true).len(), 2);
    }

    #[test]
    fn narrow_drawer_search_and_dismiss_keep_both_panels_independent() {
        let ctx = Context::default();
        let mut a = BitWave {
            me: Some(1),
            ..Default::default()
        };
        a.room.join(1, "Eva".into()).unwrap();
        a.find.title = "Výpravy".into();
        a.draft = "Koncept".into();
        a.find.ephemeral = true;
        let frame = |app: &mut BitWave, w, events| {
            let area = rect(0., 0., w, 538.);
            ctx.run(
                RawInput {
                    screen_rect: Some(area),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let layout = room_layout::RoomLayout::new(
                            area,
                            app.hub.members_hidden,
                            app.hub.sidebar.is_collapsed(),
                        );
                        app.room_sidebar(ui, &layout);
                    });
                },
            )
        };
        let key = |key| {
            [true, false]
                .into_iter()
                .map(|pressed| E::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect()
        };
        let click = |app: &mut BitWave, width, x, y| {
            let pos = pos2(x, y);
            for pressed in [true, false] {
                frame(
                    app,
                    width,
                    vec![
                        E::PointerMoved(pos),
                        E::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        frame(&mut a, 860., vec![]);
        click(&mut a, 860., 32., 36.);
        assert!(a.hub.sidebar.drawer);
        for _ in 0..3 {
            frame(&mut a, 860., vec![]);
        }
        frame(&mut a, 860., vec![E::Text("vypravyy".into())]);
        frame(&mut a, 860., key(Key::Enter));
        assert!(a.hub.sidebar.drawer);
        frame(&mut a, 860., key(Key::Backspace));
        assert_eq!(a.hub.sidebar.query, "vypravy");
        click(&mut a, 860., 500., 230.);
        assert!(!a.hub.sidebar.drawer && a.hub.sidebar.query.is_empty());
        frame(&mut a, 1040., vec![]);
        frame(&mut a, 1040., vec![]);
        let layout =
            room_layout::RoomLayout::new(rect(0., 0., 1040., 538.), a.hub.members_hidden, false);
        click(&mut a, 1040., layout.rail.right() - 31., 36.);
        assert!(a.hub.sidebar.collapsed && !a.hub.members_hidden);
        frame(&mut a, 860., vec![]);
        click(&mut a, 860., 32., 36.);
        assert!(a.hub.sidebar.drawer && a.hub.sidebar.collapsed);
        for _ in 0..3 {
            frame(&mut a, 860., vec![]);
        }
        click(&mut a, 860., 240., 36.);
        assert!(!a.hub.sidebar.drawer && a.hub.sidebar.collapsed);
        frame(&mut a, 1040., vec![]);
        frame(&mut a, 1040., vec![E::Text("/".into())]);
        assert!(a.hub.sidebar.collapsed && !a.hub.sidebar.is_collapsed());
        assert!(!a.hub.sidebar.drawer);
        frame(&mut a, 1040., vec![]);
        frame(&mut a, 1040., key(Key::Escape));
        assert!(a.hub.sidebar.is_collapsed());
        assert_eq!(a.draft, "Koncept");
    }
}
