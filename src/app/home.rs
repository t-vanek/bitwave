//! The landing page never starts discovery or probes a peer. Only an explicit
//! visit to Search opens the browser. The form drafts live in this tab.
use super::*;
use crate::net::{self, nearby::Tag};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Page {
    #[default]
    Start,
    Create,
    Invite,
    Search,
    Saved(Tag),
}

#[derive(Default)]
pub(super) struct State {
    page: Page,
    title: String,
    public: bool,
    private_live_only: bool,
    pub(super) capacity: crate::room::RoomCapacity,
    public_history: Option<bool>,
    require_password: bool,
    nick: [Option<String>; 4],
    transient: [Option<bool>; 4],
    entered: Option<Instant>,
    pub(super) name_error: bool,
    detail_error: bool,
    tags: std::collections::HashMap<Id, Option<Tag>>,
}

// Only retain form inputs during navigation. Credentials, a running discovery
// browser, error state and dialogs never follow the user into a different tab.
pub(super) struct Draft {
    state: State,
    page: Page,
    live_only: bool,
    invite: zeroize::Zeroizing<String>,
}

impl State {
    pub(super) fn retry_invite(&mut self) {
        self.page = Page::Invite;
    }
}

impl Page {
    fn index(self) -> usize {
        match self {
            Self::Start | Self::Saved(_) => 0,
            Self::Create => 1,
            Self::Invite => 2,
            Self::Search => 3,
        }
    }
}

fn action(ui: &mut Ui, r: Rect, glyph: Icon, label: &str, detail: &str, primary: bool) -> bool {
    let c = swatch();
    let hit = ui
        .allocate_rect(r, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    hit.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            ui.is_enabled(),
            format!("{label} · {detail}"),
        )
    });
    let p = ui.painter();
    let fg = if primary { c.ink } else { c.text };
    let tint = if primary { c.ink } else { c.accent };
    let (fill, edge) = if primary {
        controls::primary_colors(&hit)
    } else {
        controls::interaction(&hit, c.panel, Color32::TRANSPARENT)
    };
    panel(p, r, 2, fill, edge);
    let at = pos2(r.left() + 34., r.center().y);
    p.rect_filled(
        Rect::from_center_size(at, Vec2::splat(40.)),
        2,
        if primary {
            Color32::from_black_alpha(18)
        } else {
            c.selected
        },
    );
    controls::reveal(p, &hit, r);
    icon(p, at, glyph, tint);
    let x = r.left() + 68.;
    let width = r.width() - 118.;
    fit_text(p, rect(x, at.y - 23., width, 24.), label, 17., fg);
    fit_text(
        p,
        rect(x, at.y + 2., width, 21.),
        detail,
        14.,
        if primary { c.ink } else { c.sub },
    );
    icon(p, pos2(r.right() - 26., at.y), Icon::Arrow, tint);
    hit.on_hover_text(detail).clicked()
}

fn info(ui: &mut Ui, area: Rect, value: &str, color: Color32) {
    let p = ui.painter();
    let galley = p.layout(
        value.to_owned(),
        FontId::proportional(14.),
        color,
        area.width(),
    );
    let pos = pos2(
        area.left(),
        area.top() + ((area.height() - galley.size().y) * 0.5).max(0.),
    );
    p.with_clip_rect(area.intersect(ui.clip_rect()))
        .galley(pos, galley, color);
    ui.interact(
        area,
        ui.id().with(("home-info", area.top().to_bits())),
        Sense::hover(),
    )
    .on_hover_text(value);
}

impl BitWave {
    pub(super) fn clear_room_invite(&mut self, tag: Tag, code: &str) {
        let matches = |s: &str| {
            net::nearby::room_tag(s.trim()) == Some(tag)
                || net::matches_locked_invite(code, s.trim())
        };
        if matches(&self.invite) {
            self.invite.clear();
        }
        if let Some(draft) = &mut self.hub.lobby_draft
            && matches(&draft.invite)
        {
            draft.invite.clear();
        }
        if self.find.home.page == Page::Saved(tag) {
            self.home_page(Page::Start);
        }
    }

    pub(super) fn save_lobby_draft(&mut self) {
        let page = self.find.home.page;
        self.home_page(Page::Start);
        let mut state = std::mem::take(&mut self.find.home);
        state.tags.clear();
        self.hub.lobby_draft = Some(Draft {
            state,
            page,
            live_only: self.find.live_only,
            invite: zeroize::Zeroizing::new(std::mem::take(&mut self.invite)),
        });
    }

    pub(super) fn restore_lobby_draft(&mut self) {
        if let Some(mut draft) = self.hub.lobby_draft.take() {
            self.find.home = draft.state;
            self.find.live_only = draft.live_only;
            self.invite = std::mem::take(&mut *draft.invite);
            if matches!(draft.page, Page::Invite | Page::Create) {
                self.home_page(draft.page);
            }
        }
    }

    pub(super) fn go_home(&mut self) {
        self.add_room();
        if self.session.is_none() {
            self.home_page(Page::Start);
        }
    }

    pub(super) fn show_add_room_menu(&mut self) {
        if self.session.is_none() || self.in_room() {
            self.find.rooms.adding = true;
        }
    }

    // Keep the active chat (and any unfinished form) intact until a choice is made.
    pub(super) fn add_room_dialog(&mut self, ctx: &Context) {
        if !self.find.rooms.adding {
            return;
        }
        if self.media_locked()
            || self.alerts.private
            || self.endpoint.updating()
            || (self.session.is_some() && !self.in_room())
        {
            self.find.rooms.adding = false;
            return;
        }
        let mut choice = None;
        let modal = Self::dialog("add-room").show(ctx, |ui| {
            Self::dialog_style(ui);
            ui.set_width(448.);
            ui.heading("Přidat místnost");
            for (dest, glyph, title, detail) in [
                (
                    Page::Invite,
                    Icon::Members,
                    "Mám pozvánku",
                    "Vlož kód od někoho z místnosti.",
                ),
                (
                    Page::Create,
                    Icon::Plus,
                    "Vytvořit místnost",
                    "Založ soukromou nebo veřejnou místnost.",
                ),
                (
                    Page::Search,
                    Icon::Search,
                    "Najít veřejnou místnost",
                    "Síť a internet · při ověření ostatní uvidí tvoji IP.",
                ),
            ] {
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 70.), Sense::hover());
                if action(ui, r, glyph, title, detail, false) {
                    choice = Some(dest);
                }
            }
            ui.action_button("Zrušit").clicked()
        });
        if modal.inner || modal.should_close() || choice.is_some() {
            self.find.rooms.adding = false;
        }
        if let Some(page) = choice {
            self.open_room_form(page);
            ctx.request_repaint();
        }
    }

    fn open_room_form(&mut self, page: Page) {
        self.add_room();
        self.home_page(page);
    }

    pub(super) fn jump_room_form(&mut self, create: bool) {
        self.open_room_form(if create { Page::Create } else { Page::Invite });
    }

    pub(super) fn new_managed_room(&mut self, title: String, live_only: bool) {
        self.home_page(Page::Create);
        self.find.title = title;
        self.find.public = false;
        self.find.live_only = live_only;
        self.access.enabled = false;
    }
    fn home_page(&mut self, page: Page) {
        let home = &mut self.find.home;
        if page == home.page {
            return;
        }
        let old = home.page.index();
        home.nick[old] = Some(self.name.clone());
        home.transient[old] = Some(self.find.ephemeral);
        if home.page == Page::Create {
            home.title = std::mem::take(&mut self.find.title);
            home.public = self.find.public;
            if !home.public {
                home.require_password = self.access.enabled;
            }
        }
        let idx = page.index();
        if let Some(name) = home.nick[idx].take() {
            self.name = name;
        }
        if let Some(value) = home.transient[idx] {
            self.find.ephemeral = value;
        }
        self.access = Default::default();
        self.find.public = false;
        self.find.title.clear();
        if page == Page::Create {
            self.find.title = std::mem::take(&mut home.title);
            self.find.public = home.public;
            self.access.enabled = !home.public && home.require_password;
        }
        self.join = matches!(page, Page::Invite | Page::Search | Page::Saved(_));
        self.find.active = page == Page::Search;
        self.find.browser = None;
        self.error.clear();
        home.page = page;
        home.entered = Some(Instant::now());
        home.name_error = false;
        home.detail_error = false;
    }

    pub(super) fn home_saved_name(&mut self, tag: Tag) {
        self.home_page(Page::Saved(tag));
        self.find.home.name_error = true;
    }

    pub(super) fn home_body(&mut self, ui: &mut Ui, area: Rect) {
        if self.find.active && self.find.home.page != Page::Search {
            self.find.home.page = Page::Search;
        }
        let page = self.find.home.page;
        let mut body = ui.new_child(
            UiBuilder::new()
                .id_salt(("home", page.index()))
                .max_rect(area),
        );
        body.set_clip_rect(area.intersect(ui.clip_rect()));
        let ui = &mut body;
        if let Some(start) = self.find.home.entered {
            let f = motion::progress(start, 145.);
            if self.effects.moving && f < 1. && !self.remote_media() {
                ui.multiply_opacity(0.75 + 0.25 * f);
                ui.ctx().request_repaint();
            } else {
                self.find.home.entered = None;
            }
        }
        if page == Page::Start {
            self.landing(ui, area);
        } else {
            self.home_form(ui, area, page);
        }
    }

    fn landing(&mut self, ui: &mut Ui, r: Rect) {
        let c = swatch();
        let returning = !self.find.saved().entries.is_empty()
            || self.hub.connected()
            || self.quick_friends().next().is_some();
        let wide = returning && r.width() >= 900.;
        let w = (r.width() - 56.).min(if wide { 900. } else { 536. });
        let x = r.center().x - w / 2.;
        let top = (r.center().y - if returning && !wide { 247. } else { 200. }).max(r.top() + 14.);
        let p = ui.painter().clone();
        text(
            &p,
            x,
            top + 15.,
            if returning {
                "Domů"
            } else {
                "Vítej v BitWave"
            },
            28.,
            c.text,
        );
        text(
            &p,
            x,
            top + 51.,
            if returning {
                "Pokračuj v konverzaci nebo otevři další místnost."
            } else {
                "Připoj se k přátelům nebo založ vlastní místnost."
            },
            15.,
            c.sub,
        );
        if !returning {
            let choices = [
                (
                    Page::Invite,
                    Icon::Members,
                    "Mám pozvánku",
                    "Vlož kód od někoho z místnosti.",
                ),
                (
                    Page::Create,
                    Icon::Plus,
                    "Vytvořit místnost",
                    "Založ soukromou nebo veřejnou místnost.",
                ),
                (
                    Page::Search,
                    Icon::Search,
                    "Najít místnost",
                    "Síť a internet · při ověření ostatní uvidí tvoji IP.",
                ),
            ];
            for (i, (dest, glyph, title, hint)) in choices.into_iter().enumerate() {
                if action(
                    ui,
                    rect(x, top + 92. + i as f32 * 91., w, 79.),
                    glyph,
                    title,
                    hint,
                    i == 0,
                ) {
                    self.home_page(dest);
                }
            }
        } else {
            let left = if wide { (w - 28.) * 0.56 } else { w };
            let y = top + 91.;
            let mut rows = 0;
            let mut switch = None;
            let mut saved_choice = None;
            let slots = if wide { 3 } else { 2 };
            let home = &self.quick;
            let mut active: Vec<_> = self.hub.parked().collect();
            active.sort_by_key(|room| home.rank(room.tag).unwrap_or(usize::MAX));
            text(&p, x, y, "Pokračovat", 17., c.text);
            for room in active.iter().take(slots) {
                let mut note = format!("Otevřeno  ·  {}", room_status(room.room));
                if room.unread > 0 {
                    note.push_str(&format!("  ·  {} nových", room.unread));
                }
                if action(
                    ui,
                    rect(x, y + 21. + rows as f32 * 80., left, 70.),
                    Icon::Chat,
                    room.title,
                    &note,
                    rows == 0,
                ) {
                    switch = Some(room.id);
                }
                rows += 1;
            }
            if rows < slots {
                let saved = self.find.history.get_or_insert_with(Default::default);
                // Presentation only. Always recheck the selected entry when connecting.
                let tags = &mut self.find.home.tags;
                if tags.len() > saved.entries.len().saturating_mul(2) {
                    tags.clear();
                }
                let mut entries: Vec<_> = saved
                    .entries
                    .iter()
                    .filter_map(|s| {
                        let tag = (*tags.entry(Id::new(&s.code)).or_insert_with(|| s.tag()))?;
                        if active.iter().any(|room| room.tag == Some(tag)) {
                            return None;
                        }
                        Some((home.rank(Some(tag)).unwrap_or(usize::MAX), s, tag))
                    })
                    .collect();
                entries.sort_by_key(|e| e.0);
                for (_, e, tag) in entries
                    .into_iter()
                    .filter(|(_, s, _)| !net::epoch::expired(&s.code))
                    .take(slots - rows)
                {
                    let count = saved.reads.count(tag);
                    let mut note = if count > 0 {
                        format!("{count} nepřečtených")
                    } else {
                        "Uložená místnost".into()
                    };
                    note.push_str("  ·  Připojit se");
                    if action(
                        ui,
                        rect(x, y + 21. + rows as f32 * 80., left, 70.),
                        Icon::Chat,
                        &e.title,
                        &note,
                        rows == 0,
                    ) {
                        saved_choice = Some(e.clone());
                    }
                    rows += 1;
                }
            }
            if rows == 0 {
                text(&p, x, y + 44., "Žádná místnost k obnovení.", 14., c.sub);
                rows = 1;
            }
            if let Some(id) = switch {
                self.hub.select(id);
            }
            if let Some(e) = saved_choice {
                self.enter_saved(e);
                return;
            }
            let col = if wide { x + left + 28. } else { x };
            let span = if wide { w - left - 28. } else { w };
            let fy = if wide { y } else { y + rows as f32 * 80. + 44. };
            self.home_people(ui, rect(col, fy - 13., span, 85.));
            if wide {
                for (i, (page, glyph, label)) in [
                    (Page::Invite, Icon::Members, "Mám pozvánku"),
                    (Page::Create, Icon::Plus, "Vytvořit místnost"),
                    (Page::Search, Icon::Search, "Najít místnost"),
                ]
                .into_iter()
                .enumerate()
                {
                    if button(
                        ui,
                        rect(col, fy + 94. + i as f32 * 56., span, 46.),
                        label,
                        Some(glyph),
                        c.field,
                        c.text,
                    ) {
                        self.home_page(page);
                    }
                }
            } else {
                let y = fy + 98.;
                let step = (w + 8.) / 3.;
                for (i, (dest, label)) in [
                    (Page::Invite, "Mám pozvánku"),
                    (Page::Create, "Vytvořit"),
                    (Page::Search, "Najít místnost"),
                ]
                .into_iter()
                .enumerate()
                {
                    if button(
                        ui,
                        rect(x + i as f32 * step, y, step - 8., 46.),
                        label,
                        None,
                        c.field,
                        c.text,
                    ) {
                        self.home_page(dest);
                    }
                }
            }
        }
        if !self.error.is_empty() {
            info(ui, rect(x, r.bottom() - 61., w, 53.), &self.error, ROSE);
        }
    }

    fn home_people(&mut self, ui: &mut Ui, r: Rect) {
        let c = swatch();
        let p = ui.painter().clone();
        text(&p, r.left(), r.top() + 13., "Přátelé online", 17., c.text);
        if button(
            ui,
            rect(r.right() - 105., r.top() - 2., 105., 31.),
            "Všichni",
            Some(Icon::Members),
            Color32::TRANSPARENT,
            c.accent,
        ) {
            self.open_friends(false);
        }
        let mut selected = None;
        let width = (r.width() - 8.) / 2.;
        let mut count = 0;
        for (i, (key, name)) in self.home_friends().take(2).enumerate() {
            count += 1;
            let tile = rect(
                r.left() + i as f32 * (width + 8.),
                r.top() + 39.,
                width,
                43.,
            );
            let hit = ui
                .allocate_rect(tile, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            hit.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::Button,
                    ui.is_enabled(),
                    format!("Napsat · {name}"),
                )
            });
            let (fill, edge) = controls::interaction(&hit, c.panel, Color32::TRANSPARENT);
            panel(&p, tile, 2, fill, edge);
            controls::reveal(&p, &hit, tile);
            p.circle_filled(pos2(tile.left() + 15., tile.center().y), 4., c.accent);
            fit_text(
                &p,
                tile.with_min_x(tile.left() + 30.)
                    .with_max_x(tile.right() - 10.),
                name,
                15.,
                c.text,
            );
            if hit.on_hover_text(format!("Napsat · {name}")).clicked() {
                selected = Some(key);
            }
        }
        if count == 0 {
            text(
                &p,
                r.left(),
                r.top() + 56.,
                "Žádní přátelé právě nejsou online.",
                14.,
                c.sub,
            );
        }
        if let Some(key) = selected {
            self.quick_message(key);
        }
    }

    fn home_form(&mut self, ui: &mut Ui, r: Rect, page: Page) {
        let c = swatch();
        let p = ui.painter().clone();
        let w = (r.width() - 86.).min(if page == Page::Search { 720. } else { 484. });
        let x = r.center().x - w / 2.;
        let y = if page == Page::Search {
            r.top() + 12.
        } else {
            (r.center().y - 266.).max(r.top() + 2.)
        };
        let outer = |dy, h| rect(x - 16., y + dy, w + 32., h);
        let back = !c.fluent
            && button(
                ui,
                rect(x - 16., y + 3., 84., 32.),
                "Domů",
                Some(Icon::Home),
                c.field,
                c.text,
            );
        let title = match page {
            Page::Create => "Nová místnost",
            Page::Search => "Najít místnost",
            Page::Invite => "Připojit se",
            Page::Saved(_) => "Uložená místnost",
            Page::Start => return,
        };
        text(
            &p,
            if c.fluent { x - 16. } else { x + 86. },
            y + 18.,
            title,
            24.,
            c.text,
        );
        if back {
            self.home_page(Page::Start);
            return;
        }
        let saved = if let Page::Saved(tag) = page {
            let Some(entry) = self
                .find
                .saved()
                .entries
                .iter()
                .find(|e| e.tag() == Some(tag))
                .cloned()
            else {
                self.home_page(Page::Start);
                self.error = "Místnost už není v seznamu.".into();
                return;
            };
            fit_text(&p, outer(50., 38.), &entry.title, 18., c.accent);
            Some(entry)
        } else {
            let tabs = outer(43., 44.);
            p.hline(tabs.x_range(), tabs.bottom(), Stroke::new(1_f32, c.border));
            let third = tabs.width() / 3.;
            for (i, (dest, label)) in [
                (Page::Create, "Vytvořit"),
                (Page::Invite, "Mám pozvánku"),
                (Page::Search, "Najít místnost"),
            ]
            .into_iter()
            .enumerate()
            {
                let tab = rect(
                    tabs.left() + third * i as f32,
                    tabs.top(),
                    third,
                    tabs.height(),
                );
                if fluent_tab(ui, tab, label, page == dest).clicked() && dest != page {
                    self.home_page(dest);
                    return;
                }
            }
            None
        };
        let bottom = match page {
            Page::Create => y + 463.,
            Page::Search => r.bottom() - 12.,
            Page::Invite => y + 361.,
            _ => y + 209.,
        };
        p.rect_filled(outer(101., bottom - y - 101.), 2, c.panel);
        let name_invalid = self.find.home.name_error && !valid_name(&self.name);
        text(
            &p,
            x,
            y + 123.,
            if name_invalid {
                "Zadej přezdívku (1 až 24 znaků)."
            } else {
                "Tvoje přezdívka · povinná"
            },
            15.,
            if name_invalid { ROSE } else { c.text },
        );
        let name = field(
            ui,
            rect(x, y + 140., w, 41.),
            &mut self.name,
            "Přezdívka v místnosti",
            24,
            false,
        );
        if name.changed() {
            self.find.home.name_error = false;
            self.error.clear();
        }
        if page == Page::Search {
            info(
                ui,
                rect(x, y + 188., w, 41.),
                "Vyhledávání probíhá v místní síti i na internetu. Při ověření uvidí protistrana tvoji IP adresu.",
                c.sub,
            );
            self.discovery(ui, x, y + 235., w, bottom - 12.);
            if !name_invalid && self.find.home.name_error {
                name.request_focus();
            }
            return;
        }
        let mut submit = name.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let input = rect(x, y + 218., w, 41.);
        let error = self.find.home.detail_error;
        if page == Page::Create {
            let label = if error {
                if self.find.public {
                    "Zadej veřejný název (1 až 24 znaků)."
                } else {
                    "Zkontroluj název místnosti."
                }
            } else if self.find.public {
                "Název místnosti · veřejně viditelný"
            } else {
                "Název místnosti · volitelné"
            };
            text(
                &p,
                x,
                y + 201.,
                label,
                15.,
                if error { ROSE } else { c.text },
            );
            let number = input.with_min_x(input.right() - 84.);
            text(&p, number.left(), y + 201., "Max. členů", 14., c.text);
            ui.put(
                number,
                DragValue::new(&mut self.find.home.capacity.0).range(2..=crate::room::CAPACITY),
            )
            .on_hover_text(
                "Počet členů včetně tebe. Kliknutím zadáš číslo. Kapacitu můžeš změnit i později.",
            );
            let title = field(
                ui,
                input.with_max_x(number.left() - 12.),
                &mut self.find.title,
                "Například Herní večery",
                24,
                false,
            );
            if title.changed() {
                self.find.home.detail_error = false;
                self.error.clear();
            }
            submit |= title.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let half = (w - 8.) / 2.;
            for (public, label, symbol) in [
                (false, "Soukromá", Icon::Shield),
                (true, "Veřejná", Icon::Network),
            ] {
                let active = self.find.public == public;
                let start = if public { x + half + 8. } else { x };
                if button(
                    ui,
                    rect(start, y + 270., half, 36.),
                    label,
                    Some(symbol),
                    if active { c.selected } else { c.input },
                    if active { c.accent } else { c.sub },
                ) && !active
                {
                    if public {
                        self.find.home.require_password = self.access.enabled;
                        self.find.home.private_live_only = self.find.live_only;
                        self.find.home.public_history = None;
                        self.find.live_only = true;
                    } else {
                        self.find.live_only = self.find.home.private_live_only;
                    }
                    self.access.enabled = !public && self.find.home.require_password;
                    self.find.public = public;
                    self.find.home.detail_error = false;
                    self.error.clear();
                }
            }
            if self.find.public {
                text(
                    &p,
                    x,
                    y + 325.,
                    "Veřejně v síti i na internetu · zvol historii",
                    14.,
                    c.sub,
                );
                for (idx, (share, label)) in [(false, "Jen nové zprávy"), (true, "Celá historie")]
                    .into_iter()
                    .enumerate()
                {
                    let selected = self.find.home.public_history == Some(share);
                    let area = rect(x + idx as f32 * (half + 8.), y + 342., half, 32.);
                    if button(
                        ui,
                        area,
                        label,
                        selected.then_some(Icon::Check),
                        if selected { c.selected } else { c.field },
                        if selected { c.accent } else { c.text },
                    ) {
                        self.find.home.public_history = Some(share);
                        self.find.live_only = !share;
                    }
                }
            } else {
                let mut share = !self.find.live_only;
                if settings_ui::switch_at(ui,rect(x, y + 311., w, 30.),&mut share,"Sdílet historii s novými členy")
                    .on_hover_text("Volbu nelze po založení změnit. I bez starších zpráv se přenášejí podepsaná metadata historie.").changed() {
                    self.find.live_only = !share;
                }
                if settings_ui::switch_at(ui,rect(x,y+343.,half,30.),&mut self.access.enabled,"Vyžadovat heslo")
                    .on_hover_text("Heslo nastavíš v dalším kroku. Pošli ho odděleně od pozvánky.").changed() && self.access.enabled{
                    self.access.approvals=false;
                }
                if settings_ui::switch_at(ui,rect(x+half+8.,y+343.,half,30.),&mut self.access.approvals,"Schvalovat vstup")
                    .on_hover_text("Vstup s osobním schválením vlastníkem. Pozvánka sama nestačí.").changed() && self.access.approvals{
                    self.access.enabled=false;
                    self.find.ephemeral=false;
                }
            }
            let public = self.find.public;
            let share = !self.find.live_only;
            let message = match (public, share, self.access.enabled) {
                (false,_,false) if self.access.approvals=>"Vstup a nová zařízení schvaluje vlastník. Místnost bude uložená. V dalším kroku vybereš úroveň ochrany.",
                (true, _, _) if self.find.home.public_history.is_none() => {
                    "Vstoupit může kdokoli. Rozhodni, zda uvidí i starší zprávy a přílohy. Volbu nelze změnit."
                }
                (true, true, _) => {
                    "Kdokoli může vstoupit a číst i starší zprávy a přílohy. Sdílení historie po založení nezměníš."
                }
                (true, false, _) => {
                    "Kdokoli může vstoupit. Uvidí jen nové zprávy. Sdílení historie po založení nezměníš."
                }
                (false, true, true) => {
                    "S pozvánkou a heslem členové uvidí i starší zprávy a přílohy. Sdílení historie po založení nezměníš."
                }
                (false, true, false) => {
                    "S pozvánkou členové uvidí i starší zprávy a přílohy. Sdílení historie po založení nezměníš."
                }
                (false, false, true) => {
                    "S pozvánkou a heslem členové uvidí jen nové zprávy. Sdílení historie po založení nezměníš."
                }
                (false, false, false) => {
                    "S pozvánkou členové uvidí jen nové zprávy. Sdílení historie po založení nezměníš."
                }
            };
            let warn = public && share && self.find.home.public_history.is_some();
            let tint = if warn { ROSE } else { c.sub };
            let bar = rect(x, y + 410., w, 45.);
            p.rect_filled(
                bar,
                2,
                if warn {
                    c.input.lerp_to_gamma(ROSE, 0.10)
                } else {
                    c.input
                },
            );
            p.rect_filled(
                bar.with_max_x(x + 3.),
                0,
                if warn { ROSE } else { c.accent },
            );
            info(ui, bar.shrink2(vec2(12., 0.)), message, tint);
        } else if page == Page::Invite {
            text(&p, x, y + 201., "Kód pozvánky", 15., c.text);
            let code = field(
                ui,
                input,
                &mut self.invite,
                "Vlož kód pozvánky…",
                net::epoch::MAX_CODE,
                true,
            );
            if code.changed() {
                self.error.clear();
                self.find.home.detail_error = false;
                if net::invitation_mode(&self.invite).is_some()
                    && let Some(nick) = self.find.nickname(self.invite.trim())
                {
                    self.name = nick;
                }
            }
            if submit {
                code.request_focus();
            }
            submit = code.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let value = self.invite.trim();
            let (message, tint) = if value.is_empty() {
                if error {
                    ("Vlož pozvánku do místnosti.".to_owned(), ROSE)
                } else {
                    ("Vlož celý kód od někoho z místnosti.".to_owned(), c.sub)
                }
            } else if let Some(live) = net::invitation_mode(value) {
                if net::membership::required(value){
                    ("Žádost o vstup · profil i zařízení musí potvrdit vlastník.".to_owned(),c.accent)
                }else if net::needs_password(value) {
                    let stored = net::remembered(value, &self.find.saved().entries).is_some();
                    (
                        if stored {
                            "Chráněná pozvánka · přístup je uložený na tomto zařízení."
                        } else {
                            "Chráněná pozvánka · v dalším kroku zadej heslo."
                        }
                        .to_owned(),
                        c.accent,
                    )
                } else {
                    let room = if let Some(title) = net::public_title(value) {
                        format!("Veřejná · {title}")
                    } else if let Some(tag) = net::nearby::room_tag(value) {
                        let label = self
                            .find
                            .saved()
                            .entries
                            .iter()
                            .find(|e| e.tag() == Some(tag))
                            .map(|e| e.title.clone())
                            .unwrap_or_else(|| net::nearby::label(tag));
                        format!("Soukromá · {label}")
                    } else {
                        "Soukromá místnost".into()
                    };
                    (
                        format!(
                            "{room} · {}",
                            if live {
                                "jen nové zprávy"
                            } else {
                                "včetně historie"
                            }
                        ),
                        c.accent,
                    )
                }
            } else {
                ("Neplatný formát pozvánky. Vlož celý kód.".to_owned(), ROSE)
            };
            info(ui, rect(x, y + 267., w, 44.), &message, tint);
        }
        if saved.is_none() {
            let force_saved=page==Page::Create && !self.find.public && self.access.approvals;
            if force_saved{self.find.ephemeral=false;}
            let mut remember = !self.find.ephemeral;
            let row = if page == Page::Create {
                y + 375.
            } else {
                y + 316.
            };
            if !force_saved && settings_ui::switch_at(ui,rect(x,row,w,30.),&mut remember,"Zapamatovat místnost na tomto zařízení")
                .on_hover_text("Po vypnutí se návštěva neuloží ani neobnoví po restartu. Identita zůstane stejná a ostatní členové mohou mít své kopie.").changed(){
                self.find.ephemeral = !remember;
            }
        }
        let caption = if self.join {
            "Připojit se"
        } else if self.access.approvals && !self.find.public {
            "Nastavit schvalování"
        } else if self.access.enabled && !self.find.public {
            "Pokračovat k heslu"
        } else {
            "Vytvořit místnost"
        };
        let action = bottom + 12.;
        let blocked = (page == Page::Invite && net::invitation_mode(self.invite.trim()).is_none())
            || (page == Page::Create
                && self.find.public
                && self.find.home.public_history.is_none());
        let target = rect(x - 16., action, w + 32., 46.);
        if blocked {
            p.rect_filled(target, 2, c.field);
            center(&p, target.center(), caption, 15., c.sub);
            let disabled = ui.allocate_rect(target, Sense::hover());
            disabled.widget_info(|| WidgetInfo::labeled(WidgetType::Button, false, caption));
            disabled.on_hover_text(if self.join {
                "Vlož platnou pozvánku."
            } else {
                "Nejdřív vyber, které zprávy uvidí noví členové."
            });
        } else if button(
            ui,
            target,
            caption,
            Some(if self.join { Icon::Arrow } else { Icon::Plus }),
            c.accent,
            c.ink,
        ) || submit
        {
            self.error.clear();
            if !valid_name(&self.name) {
                self.find.home.name_error = true;
                name.request_focus();
            } else if let Some(entry) = saved {
                self.enter_saved(entry);
            } else if (self.join && net::invitation_mode(self.invite.trim()).is_none())
                || (!self.join && self.find.public && !net::valid_title(self.find.title.trim()))
                || (!self.join
                    && !self.find.public
                    && !self.find.title.trim().is_empty()
                    && !valid_name(&self.find.title))
            {
                self.find.home.detail_error = true;
                let hint = if self.join {
                    "Vlož kód pozvánky…"
                } else {
                    "Například Herní večery"
                };
                ui.memory_mut(|m| m.request_focus(ui.make_persistent_id(hint)));
            } else {
                self.find.title = self.find.title.trim().to_owned();
                self.submit_room();
            }
        }
        self.password_dialog(ui.ctx());
        if !self.error.is_empty() {
            info(
                ui,
                rect(
                    x - 16.,
                    action + 49.,
                    w + 32.,
                    (r.bottom() - action - 50.).clamp(1., 60.),
                ),
                &self.error,
                ROSE,
            );
        }
    }
}

pub(super) fn room_status(room: &Room) -> String {
    if room.members.is_empty() {
        return "Připojování…".into();
    }
    let mut status = format!("{} / {} členů", room.members.len(), room.capacity.0);
    if room.sharing.is_some() {
        status.push_str(" · Sdílení");
    }
    if room.listener_count() > 0 {
        status.push_str(" · Hovor");
    }
    status
}
