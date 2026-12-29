//! One navigation for local preferences, the member's profile and signed room cards.
use super::*;
use crate::net::custom::Slot;
use personal::Section;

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

impl BitWave {
    pub(super) fn room_dirty(&mut self) -> bool {
        let e = &self.preferences.editor;
        if e.section == Section::Shared {
            return self.my_room_key().is_some_and(|me| e.studio.busy(me));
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
            Section::Shared => e.studio.waiting(),
            Section::Access => self.access.edit.pending(),
            _ => e.image.busy() || (e.detached.is_none() && self.find.rooms.portrait.busy()),
        }
    }

    pub(super) fn request_room_action(&mut self, action: Action) {
        if self.room_waiting() || self.preferences.editor.confirm.is_some() {
            return;
        }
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
        if !matches!(action, Action::Card(_) | Action::Page(Section::Access)) {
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
        let mut discard = false;
        let mut cancel = false;
        let m = window_modal(Id::new(("discard-room", self.tab_id)), 22).show(ctx, |ui| {
            settings_ui::style(ui);
            ui.set_width(396.);
            ui.heading("Zahodit neuložené změny?");
            ui.label(if self.preferences.editor.section.local() {
                "Přijdeš o rozepsané změny ve všech částech „Jen pro mě“."
            } else {
                "Rozepsané změny na této stránce se ztratí. Ostatním členům se nic neodešle."
            });
            ui.add_space(8.);
            ui.horizontal(|ui| {
                cancel = ui.button("Pokračovat v úpravách").clicked();
                discard = ui
                    .button(RichText::new("Ano, zahodit").color(ROSE))
                    .clicked();
            });
        });
        if discard || cancel || m.should_close() {
            self.preferences.editor.confirm = None;
            if discard {
                self.apply_room_action(action);
            }
        }
    }

    pub(super) fn room_navigation(&mut self, ui: &mut Ui, body: &mut Rect) {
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
        let side = body.with_max_x(body.left() + if body.width() < 885. { 182. } else { 210. });
        body.min.x = side.right() + 15.;
        let c = swatch();
        ui.painter()
            .vline(side.right(), side.y_range(), Stroke::new(1_f32, c.border));
        let mut nav = ui.new_child(UiBuilder::new().max_rect(side).id_salt("room-nav"));
        if self.room_waiting() {
            nav.disable();
        }
        let step = ((side.height() - 55.) / 14.).floor().clamp(24., 40.);
        let mut pick = None;
        ScrollArea::vertical()
            .id_salt("sections")
            .max_height(side.height())
            .show(&mut nav, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let mut item = |title: &str, entry: Option<(Action, Icon)>| {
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
                    item("Můj seznam", Some((Page(Section::General), Icon::Folder)));
                }
                for (s, label, glyph) in [
                    (Section::Look, "Můj vzhled", Icon::Image),
                    (Section::Alerts, "Oznámení", Icon::Bell),
                    (Section::Audio, "Hovor", Icon::Phone),
                    (Section::Ambient, "Zvukové pozadí", Icon::Speaker),
                    (Section::Video, "Video", Icon::Display),
                ] {
                    item(label, Some((Page(s), glyph)));
                }
                if detached {
                    return;
                }
                item("Pro členy místnosti", None);
                item("Jméno a avatar", Some((Page(Section::Badge), Icon::Edit)));
                if let Some(me) = key {
                    item(
                        "Profil a banner",
                        Some((Card(Slot::Profile(me)), Icon::Members)),
                    );
                    if managed {
                        item(
                            "Vzhled místnosti",
                            Some((Card(Slot::Style), Icon::Settings)),
                        );
                        item("Uvítání", Some((Card(Slot::Welcome), Icon::Chat)));
                        item("Pozadí chatu", Some((Card(Slot::Wall), Icon::Image)));
                        item("Emoji a zvuky", Some((Card(Slot::Pack), Icon::Smile)));
                        item("Role a práva", Some((Card(Slot::Policy), Icon::Shield)));
                    }
                }
                item("Přístup", Some((Page(Section::Access), Icon::Network)));
            });
        if let Some(action) = pick {
            self.request_room_action(action);
        }
    }

    pub(super) fn room_footer(&mut self, ui: &mut Ui) {
        let dirty = self.room_dirty();
        let waiting = self.room_waiting();
        let e = &self.preferences.editor;
        let status = if waiting {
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
                "Zabezpečení a pravidla vstupu"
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
        let (msg, color) = e
            .error
            .as_deref()
            .map_or((status, swatch().sub), |err| (err, ROSE));
        ui.add_sized(
            [ui.available_width() - 300., 32.],
            Label::new(RichText::new(msg).color(color).size(14.)).truncate(),
        )
        .on_hover_text(msg);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if self.preferences.editor.section == Section::Access {
                if ui.add_enabled(!waiting, Button::new("Zavřít")).clicked() {
                    self.request_room_action(Action::Close);
                }
            } else {
                self.room_actions(ui, dirty);
            }
        });
    }
}
