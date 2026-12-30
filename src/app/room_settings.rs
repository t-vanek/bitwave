//! One navigation for local preferences, the member's profile and signed room cards.
use super::*;
use crate::net::custom::Slot;
use personal::Section;

const NAME_ERROR: &str = "Seznam a připojení · zadej název (1–24 znaků).";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Page(Section),
    Card(Slot),
    Reset,
    Close,
}
impl Section {
    fn local(self) -> bool {
        !matches!(self, Self::Badge | Self::Access | Self::Shared)
    }
}

// Prefer the visible page name to a passing mention in its search terms.
// For multi-word queries the weakest match determines the rank.
fn search_rank(query: &str, title: &str, terms: &str) -> Option<u8> {
    let title = settings_nav::fold(title);
    if title == query {
        return Some(0);
    }
    if title.starts_with(query) {
        return Some(1);
    }
    let terms = settings_nav::fold(terms);
    let mut rank = 2;
    for word in query.split_whitespace() {
        let score = if title.split_whitespace().any(|part| part.starts_with(word)) {
            2
        } else if terms.split_whitespace().any(|part| part == word) {
            3
        } else if terms.split_whitespace().any(|part| part.starts_with(word)) {
            4
        } else if title.contains(word) || terms.contains(word) {
            5
        } else {
            return None;
        };
        rank = rank.max(score);
    }
    Some(rank)
}

#[test]
fn room_search_prioritizes_titles_then_whole_keywords() {
    let rank = |title, terms| search_rank("zvuk", title, terms).unwrap();
    assert!(rank("Zvuk", "") < rank("Zvukové pozadí", ""));
    assert!(rank("Zvukové pozadí", "") < rank("Emoji a zvuky", ""));
    assert!(rank("Emoji a zvuky", "") < rank("Hovor", "mikrofon zvuk"));
    assert!(rank("Hovor", "mikrofon zvuk") < rank("Oznámení", "zvuky tón"));
    assert!(search_rank("zvuk hovor", "Hovor", "mikrofon zvuk").is_some());
    assert!(search_rank("zvuk hovor", "Zvukové pozadí", "atmosféra").is_none());
}

impl BitWave {
    pub(super) fn room_dirty(&mut self) -> bool {
        let e = &self.preferences.editor;
        if e.section == Section::Shared {
            return self.my_room_key().is_some_and(|me| {
                e.studio.busy(me)
                    || (e.studio.active(me) == Some(Slot::Profile(me)) && self.badge_dirty())
            });
        }
        if e.section == Section::Access {
            return self.access.edit.unsaved();
        }
        if e.section == Section::Badge {
            return self.find.rooms.portrait.busy()
                || self.find.rooms.portrait.change.is_some()
                || self.find.rooms.nickname.trim() != self.name.trim();
        }
        e.initial != (e.draft, e.choice)
            || e.image.busy()
            || e.image.change.is_some()
            || (e.detached.is_none() && (self.find.local_changes() || self.local_badge_changed()))
    }

    fn room_waiting(&self) -> bool {
        let e = &self.preferences.editor;
        match e.section {
            Section::Shared => e.studio.waiting() || self.find.rooms.portrait.busy(),
            Section::Access => self.access.edit.pending(),
            _ => e.image.busy() || (e.detached.is_none() && self.find.rooms.portrait.busy()),
        }
    }

    pub(super) fn request_room_action(&mut self, action: Action) {
        if self.room_waiting() || self.preferences.editor.confirm.is_some() {
            return;
        }
        self.effects.preview = false;
        let current = self.preferences.editor.section;
        // Local pages share a single draft and one Save operation.
        if let Action::Page(to) = action
            && to.local()
            && current.local()
        {
            self.preferences.editor.section = to;
        } else if self.room_dirty() {
            self.preferences.editor.confirm = Some(action);
        } else {
            self.apply_room_action(action);
        }
    }

    fn apply_room_action(&mut self, action: Action) {
        if action == Action::Close {
            self.close_tabs();
            return;
        }
        let e = &self.preferences.editor;
        let active = self.my_room_key().and_then(|me| e.studio.active(me));
        let current = e.section;
        if current == Section::Access {
            self.access.edit = Default::default();
        }
        if !matches!(action, Action::Card(_) | Action::Page(Section::Access))
            || matches!(action, Action::Card(Slot::Profile(_)))
        {
            self.prepare_room();
        }
        let e = &mut self.preferences.editor;
        e.error = None;
        e.studio.clear();
        match action {
            Action::Card(slot) => {
                e.section = Section::Shared;
                e.studio.select(&self.media.board, slot);
            }
            Action::Page(to) => e.section = to,
            Action::Reset => {
                if let Some(slot) = active
                    && current == Section::Shared
                {
                    e.studio.select(&self.media.board, slot);
                }
            }
            Action::Close => unreachable!(),
        }
    }

    pub(super) fn confirm_room_action(&mut self, ctx: &Context) {
        let Some(action) = self.preferences.editor.confirm else {
            return;
        };
        let mut save = false;
        let mut discard = false;
        let mut cancel = false;
        let m = window_modal(Id::new(("discard-room", self.tab_id)), 22).show(ctx, |ui| {
            settings_ui::control_style(ui);
            ui.set_width(486.);
            ui.heading("Neuložené změny");
            ui.label(if self.preferences.editor.section.local() {
                "Uložením nebo zahozením ovlivníš všechny úpravy v části „Jen pro mě“."
            } else {
                "Rozepsané změny na této stránce se ztratí. Ostatním členům se nic neodešle."
            });
            ui.add_space(8.);
            ui.horizontal(|ui| {
                cancel = ui.action_button("Pokračovat v úpravách").clicked();
                if self.preferences.editor.section.local() && action != Action::Reset {
                    save = ui
                        .add_enabled(
                            !self.invalid_local_name(),
                            controls::secondary("Uložit a pokračovat"),
                        )
                        .on_disabled_hover_text(NAME_ERROR)
                        .clicked();
                }
                discard = ui
                    .action_button(RichText::new("Ano, zahodit").color(ROSE))
                    .clicked();
            });
        });
        if save {
            self.preferences.editor.confirm = None;
            if self.save_local_settings() {
                self.apply_room_action(action);
            }
        } else if discard || cancel || m.should_close() {
            self.preferences.editor.confirm = None;
            if discard {
                self.apply_room_action(action);
            }
        }
    }

    pub(super) fn room_navigation(&mut self, ui: &mut Ui, body: &mut Rect, submit: bool) {
        use self::Action::{Card, Page};
        let e = &self.preferences.editor;
        let key = self.my_room_key();
        let current = if e.section == Section::Shared {
            key.map(|me| {
                Card(e.studio.active(me).unwrap_or_else(|| {
                    if self.media.board.owner().is_some() {
                        Slot::Style
                    } else {
                        Slot::Profile(me)
                    }
                }))
            })
        } else {
            Some(Page(e.section))
        };
        let detached = e.detached.is_some();
        let managed = self.media.board.owner().is_some();
        let filter = settings_nav::fold(self.preferences.nav.query.trim());
        let searching = !filter.is_empty();
        let c = swatch();
        // Search replaces the editor without navigating away from its draft.
        let side = if searching {
            *body
        } else {
            let side = body.with_max_x(body.left() + if body.width() < 885. { 182. } else { 210. });
            body.min.x = side.right() + 15.;
            ui.painter()
                .vline(side.right(), side.y_range(), Stroke::new(1_f32, c.border));
            side
        };
        let mut nav = ui.new_child(UiBuilder::new().max_rect(side).id_salt("room-nav"));
        if self.room_waiting() {
            nav.disable();
        }
        let can_moderate = managed && key.is_some_and(|me| self.media.board.privileges(me) != 0);
        let rows = if can_moderate { 15. } else { 14. };
        let step = ((side.height() - 55.) / rows).floor().clamp(22., 40.);
        let mut pick = None;
        let mut hits = Vec::new();
        ScrollArea::vertical()
            .id_salt(("sections", searching))
            .max_height(side.height())
            .show(&mut nav, |ui| {
                if searching {
                    ui.set_width(side.width() - 12.);
                    settings_ui::heading(ui, "Výsledky hledání");
                } else {
                    ui.spacing_mut().item_spacing.y = 0.;
                }
                let mut group = "";
                let mut item = |title: &'static str, entry: Option<(Action, Icon)>| {
                    if searching {
                        let Some((action, glyph)) = entry else {
                            group = title;
                            return;
                        };
                        let terms = match title {
                            "Seznam a připojení" => {
                                "název značka oblíbená oblíbené připnout po restartu obnovit automatické připojení přeposílání sítě data p2p relay dht nat textové zkratky"
                            }
                            "Můj vzhled" => {
                                "obrázek ikona motiv barvy vzor pozadí zvýraznění animace omezit pohyb kompaktní zprávy jas krytí společný vzhled uvítání"
                            }
                            "Hovor" => {
                                "mikrofon hluk ruch šum ozvěna ozvěny zvuk potlačení citlivost hlasitost push to talk ptt automaticky připojit k poslechu prostorový rnnoise"
                            }
                            "Oznámení" => {
                                "náhled zprávy ztišit vyzvánění zvuky hlasitost tón zmínky odpovědi příchody odchody"
                            }
                            "Zvukové pozadí" => "zvuky členů ztišit hlasitost ticho atmosféra ukázka",
                            "Video" => {
                                "sdílení obrazovky fps snímky rozlišení monitor datový tok bitrate hdr av1 enkodér encoder kodek gpu cpu d3d12va nvenc amf qsv barvy obraz v obraze pip plovoucí okno"
                            }
                            "Moderování" => "moderátor správce omezení zákaz vstupu varování historie zásahů mikrofon",
                            "Přístup" => {
                                "soukromí heslo pozvánka šifrování bezpečnost zabezpečení historie vstup veřejná soukromá"
                            }
                            "Jméno a avatar" => "přezdívka profil obrázek",
                            "Můj profil" => "jméno avatar obrázek přezdívka banner o mně barva zvuk vstupu",
                            "Vzhled místnosti" => "ikona název banner značka záhlaví motiv barva vzor záře zvuk",
                            "Uvítání" => "pravidla popis pozadí pozvánky",
                            "Pozadí chatu" => "obrázek tapeta konverzace",
                            "Emoji a zvuky" => "samolepky smajlíky obrázek vlastní wav",
                            "Kapacita místnosti" => "maximum limit počet členů lidí účastníků",
                            "Role a práva" => "oprávnění přiřazení členů správa sdílení obrazovky výchozí",
                            _ => "",
                        };
                        if let Some(rank) = search_rank(&filter, title, terms) {
                            hits.push((rank, group, title, glyph, action));
                        }
                        return;
                    }
                    let (r, hit) = ui.allocate_exact_size(
                        vec2(side.width() - 9., if entry.is_some() { step } else { 27. }),
                        if entry.is_some() {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    let Some((action, glyph)) = entry else {
                        text(ui.painter(), r.left() + 9., r.center().y, title, 13., c.sub);
                        let x = r.left() + if title == "Jen pro mě" { 87. } else { 136. };
                        ui.painter().hline(
                            x..=r.right() - 6.,
                            r.center().y,
                            Stroke::new(1_f32, c.border),
                        );
                        return;
                    };
                    let selected = Some(action) == current;
                    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
                    hit.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::SelectableLabel,
                            ui.is_enabled(),
                            selected,
                            title,
                        )
                    });
                    if hit.clicked() && !selected {
                        pick = Some(action);
                    }
                    if hit.gained_focus() {
                        hit.scroll_to_me(None);
                    }
                    navigation_row(ui.painter(), r.shrink2(vec2(0., 1.)), &hit, selected);
                    icon(
                        ui.painter(),
                        r.left_center() + vec2(18., 0.),
                        glyph,
                        if selected { c.accent } else { c.sub },
                    );
                    text(
                        ui.painter(),
                        r.left() + 35.,
                        r.center().y,
                        title,
                        14.,
                        if selected { c.accent } else { c.text },
                    );
                };
                item("Jen pro mě", None);
                if !detached {
                    item(
                        "Seznam a připojení",
                        Some((Page(Section::General), Icon::Folder)),
                    );
                }
                for (s, label, glyph) in [
                    (Section::Look, "Můj vzhled", Icon::Image),
                    (Section::Alerts, "Oznámení", Icon::Bell),
                    (Section::Audio, "Hovor", Icon::Phone),
                    (Section::Ambient, "Zvukové pozadí", Icon::Wave),
                    (Section::Video, "Video", Icon::Display),
                ] {
                    item(label, Some((Page(s), glyph)));
                }
                if !detached {
                    item("Pro členy místnosti", None);
                    if let Some(me) = key {
                        item("Můj profil", Some((Card(Slot::Profile(me)), Icon::Person)));
                        if managed {
                            item(
                                "Vzhled místnosti",
                                Some((Card(Slot::Style), Icon::Settings)),
                            );
                            item("Uvítání", Some((Card(Slot::Welcome), Icon::Chat)));
                            item("Pozadí chatu", Some((Card(Slot::Wall), Icon::Image)));
                            item("Emoji a zvuky", Some((Card(Slot::Pack), Icon::Smile)));
                            item("Kapacita místnosti", Some((Card(Slot::Capacity), Icon::Person)));
                            item("Role a práva", Some((Card(Slot::Policy), Icon::Shield)));
                            if can_moderate {
                                item("Moderování", Some((Page(Section::Moderation), Icon::Shield)));
                            }
                        }
                    } else {
                        item("Jméno a avatar", Some((Page(Section::Badge), Icon::Edit)));
                    }
                    item(if self.media.membership.is_some(){"Členství a zařízení"}else{"Přístup"}, Some((Page(Section::Access), Icon::Network)));
                }
                if !searching {
                    return;
                }
                let Some(&(_, first_group, ..)) = hits.first() else {
                    settings_nav::no_results(ui);
                    return;
                };
                // Keep scope apparent even when ranked results alternate between groups.
                let mixed = hits.iter().any(|row| row.1 != first_group);
                if !mixed {
                    settings_ui::heading(ui, first_group);
                }
                hits.sort_by_key(|row| row.0);
                for (i, (_, group, title, glyph, action)) in hits.into_iter().enumerate() {
                    if settings_nav::search_result(ui, title, glyph, mixed.then_some(group), submit && i == 0) {
                        pick = Some(action);
                    }
                }
            });
        if let Some(action) = pick {
            self.preferences.nav.query.clear();
            if Some(action) != current {
                self.request_room_action(action);
            }
        }
    }

    pub(super) fn room_footer(&mut self, ui: &mut Ui) {
        let dirty = self.room_dirty();
        let waiting = self.room_waiting();
        let e = &self.preferences.editor;
        let status = if !dirty
            && e.section.local()
            && self
                .preferences
                .nav
                .saved
                .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
        {
            if self.find.ephemeral && e.detached.is_none() {
                "Použito pro tuto návštěvu"
            } else {
                "Uloženo · jen pro mě"
            }
        } else if waiting {
            "Probíhá zpracování…"
        } else if e.section == Section::Shared {
            if e.studio.done && !dirty {
                "Zveřejněno pro členy místnosti"
            } else if dirty {
                "Nezveřejněné změny · jen tato stránka"
            } else if let Some(me) = self.my_room_key()
                && e.studio
                    .active(me)
                    .is_some_and(|k| !self.media.board.allows(me, k))
            {
                "Jen pro čtení"
            } else {
                "Bez změn · pro členy místnosti"
            }
        } else if e.section == Section::Access {
            if dirty {
                "Neuložené změny přístupu"
            } else {
                ""
            }
        } else if e.section == Section::Badge {
            match (dirty, self.find.ephemeral) {
                (true, true) => "Pro všechny členy · na zařízení jen do odchodu",
                (true, false) => "Změny uvidí všichni členové místnosti",
                (false, true) => "Bez změn · dočasná návštěva",
                (false, false) => "Bez změn · můj profil v místnosti",
            }
        } else if e.detached.is_some() {
            if dirty {
                "Neuložené změny · bez připojení"
            } else {
                "Jen pro mě · bez připojení"
            }
        } else if self.find.ephemeral {
            if dirty {
                "Neuložené změny · jen pro tuto návštěvu"
            } else {
                "Bez změn · jen pro tuto návštěvu"
            }
        } else if dirty {
            "Neuložené změny · jen pro mě"
        } else {
            "Bez změn · jen pro mě"
        };
        let size = [ui.available_width() - 300., 32.];
        if e.section.local() && self.invalid_local_name() {
            let link = RichText::new(NAME_ERROR).color(ROSE).size(14.).underline();
            if ui
                .add_enabled(!waiting, |ui: &mut Ui| {
                    settings_ui::error_link(ui, size, link)
                })
                .on_hover_text("Opravit název na kartě Seznam a připojení")
                .clicked()
            {
                self.preferences.nav.query.clear();
                self.preferences.nav.focus = Some("");
                self.request_room_action(Action::Page(Section::General));
            }
        } else if let Some(error) = e.error.as_deref() {
            settings_ui::save_error(ui, size, error, error);
        } else if !status.is_empty() {
            ui.add_sized(
                size,
                Label::new(RichText::new(status).color(swatch().sub).size(14.)).truncate(),
            )
            .on_hover_text(status);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if matches!(self.preferences.editor.section, Section::Access | Section::Moderation) {
                if ui
                    .add_enabled(!waiting, controls::secondary("Zavřít"))
                    .clicked()
                {
                    self.request_room_action(Action::Close);
                }
            } else {
                self.room_actions(ui, dirty);
            }
        });
    }
}
