//! The room avatar and the compact footer share one desktop-wide presence.
use super::ui::state;
use super::*;
use chrono::{DateTime, Local};

#[derive(Default)]
pub(super) enum Menu {
    #[default]
    Main,
    Duration,
    Note {
        draft: String,
        focus: bool,
    },
}

fn tomorrow(now: DateTime<Local>) -> Option<i64> {
    let date = now.date_naive().succ_opt()?;
    // Some zones skip local midnight when the clocks move forward.
    (0..24).find_map(|hour| {
        let local = date.and_hms_opt(hour, 0, 0)?.and_local_timezone(Local);
        local.earliest().map(|t| t.timestamp())
    })
}

#[test]
fn quiet_timer_until_tomorrow_uses_local_midnight_across_years() {
    use chrono::TimeZone;
    let evening = Local
        .with_ymd_and_hms(2026, 12, 31, 23, 45, 0)
        .single()
        .unwrap();
    let midnight = Local
        .with_ymd_and_hms(2027, 1, 1, 0, 0, 0)
        .single()
        .unwrap();
    assert_eq!(tomorrow(evening), Some(midnight.timestamp()));
}

impl BitWave {
    pub(super) fn save_presence(
        &mut self,
        status: Presence,
        timer: Option<QuietTimer>,
        note: Option<String>,
    ) -> bool {
        let note = note.map(|s| s.trim().to_owned());
        if let Some(text) = &note
            && !Signal::Presence(Presence::Online, text.clone()).valid()
        {
            self.social.error = "Stavová zpráva může mít až 100 znaků bez řídicích znaků.".into();
            return false;
        }
        let editing = note.is_some();
        if !self.social.store(|b| {
            b.status = status;
            b.quiet_timer = timer;
            if let Some(text) = note {
                b.note = text;
            }
        }) {
            return false;
        }
        if editing {
            self.social.note.clone_from(&self.social.book.note);
        }
        self.presence_changed();
        true
    }

    pub(super) fn presence_changed(&mut self) {
        let status = self.social.book.status;
        if status != Presence::Online {
            self.social.auto_away = false;
        }
        self.alerts.quiet = status == Presence::Busy;
        if matches!(status, Presence::Busy | Presence::Invisible)
            && self
                .social
                .call
                .as_ref()
                .is_some_and(|c| c.phase == Phase::Incoming)
        {
            self.finish_direct(true);
        }
        for chat in self.social.links.values_mut() {
            chat.announced = None;
        }
    }

    pub(super) fn start_quiet(&mut self, until: Option<i64>) -> bool {
        let book = &self.social.book;
        let resume = match book.status {
            Presence::Busy => book.quiet_timer.map_or(Presence::Online, |t| t.resume),
            status => status,
        };
        let timer = until.map(|until| QuietTimer { until, resume });
        self.save_presence(Presence::Busy, timer, None)
    }

    pub(in crate::app) fn check_quiet_timer(&mut self, ctx: &Context) {
        let Some(timer) = self.social.book.quiet_timer else {
            return;
        };
        let remaining = timer.until - chrono::Utc::now().timestamp();
        if remaining > 0 {
            ctx.request_repaint_after(Duration::from_secs(remaining as u64));
            return;
        }
        // Expiry also applies after sleep or restart. A failed disk write must
        // not silence the running app or cause a write on every frame.
        self.social.book.status = timer.resume;
        self.social.book.quiet_timer = None;
        self.presence_changed();
        if let Err(e) = self.social.book.save() {
            self.social.error = format!("Konec režimu Nerušit se nepodařilo uložit. {e}");
        }
    }

    fn status_label(&self) -> String {
        if let Some(timer) = self.social.book.quiet_timer
            && let Some(t) = DateTime::from_timestamp(timer.until, 0)
        {
            return format!("Nerušit do {}", t.with_timezone(&Local).format("%H:%M"));
        }
        if self.social.auto_away {
            return "Pryč · automaticky".into();
        }
        state(self.social.effective_status()).0.into()
    }

    fn profile_identity(&mut self, ui: &Ui, r: Rect, me: Peer, header: bool) {
        let c = swatch();
        let size = if header { 40. } else { 34. };
        let at = r.left_center() + vec2(size / 2. + 3., 0.);
        let image = self.room.members[&me]
            .profile
            .and_then(|key| self.media.names.avatar(&key));
        if !self.media.portraits.draw(ui, at, size, image) {
            avatar_sized(ui.painter(), at, &self.name, me, size);
        }
        let (_, tint) = state(self.social.effective_status());
        let dot = at + Vec2::splat(size * 0.39);
        ui.painter().circle_filled(
            dot,
            6.5,
            if header {
                context_menu::background()
            } else {
                c.panel
            },
        );
        ui.painter().circle_filled(dot, 4.8, tint);
        if r.width() <= 44. {
            return;
        }
        let title = r.with_min_x(r.left() + size + 12.).with_max_y(r.center().y);
        fit_text(
            ui.painter(),
            title,
            &self.name,
            if header { 17. } else { 14. },
            c.text,
        );
        let status = if header {
            self.status_label()
        } else {
            state(self.social.effective_status()).0.into()
        };
        fit_text(
            ui.painter(),
            title.translate(vec2(0., title.height())),
            &status,
            13.,
            c.sub,
        );
    }

    pub(in crate::app) fn profile_button(&mut self, ui: &mut Ui, r: Rect, me: Peer) {
        let hit = ui
            .interact(r, ui.id().with("room-profile"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{} · {}\nProfil a stav",
                self.name,
                self.status_label()
            ));
        hit.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), "Profil a stav")
        });
        let (fill, edge) = controls::interaction(&hit, Color32::TRANSPARENT, Color32::TRANSPARENT);
        panel(ui.painter(), r, 6, fill, edge);
        controls::reveal(ui.painter(), &hit, r);
        self.profile_identity(ui, r, me, false);
        if !ui.is_enabled()
            || self.media_locked()
            || self.alerts.private
            || self.endpoint.updating()
        {
            return;
        }
        let opened = hit.id.with("opened");
        if hit.clicked() {
            self.social.profile_menu = Menu::Main;
            ui.data_mut(|d| d.insert_temp(opened, Instant::now()));
        }
        let progress = if self.effects.moving {
            ui.data(|d| d.get_temp::<Instant>(opened))
                .map_or(1., |t| motion::progress(t, 150.))
        } else {
            1.
        };
        let popup = Popup::from_toggle_button_response(&hit)
            .align(RectAlign::TOP_START)
            .gap(2. + 6. * progress)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        let frame = context_menu::frame(ui).fill(context_menu::background().gamma_multiply(0.97));
        popup.frame(frame).width(258.).show(|ui| {
            context_menu::layout(ui, 258.);
            if progress < 1. {
                ui.multiply_opacity(0.65 + 0.35 * progress);
                ui.ctx().request_repaint();
            }
            let (header, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
            self.profile_identity(ui, header, me, true);
            ui.separator();
            match self.social.profile_menu {
                Menu::Main => self.profile_actions(ui),
                Menu::Duration => self.quiet_options(ui),
                Menu::Note { .. } => self.profile_note(ui),
            }
            if !self.social.error.is_empty() {
                ui.colored_label(ROSE, &self.social.error);
            }
        });
    }

    fn profile_actions(&mut self, ui: &mut Ui) {
        let note = &self.social.book.note;
        let label = if note.is_empty() {
            "Nastavit vlastní zprávu"
        } else {
            note.as_str()
        };
        if context_menu::row(ui, Icon::Edit, label, false)
            .on_hover_text("Upravit stavovou zprávu")
            .clicked()
        {
            self.social.profile_menu = Menu::Note {
                draft: note.clone(),
                focus: true,
            };
        }
        ui.separator();
        for status in [
            Presence::Online,
            Presence::Away,
            Presence::Busy,
            Presence::Invisible,
        ] {
            if status_row(ui, status, status == self.social.effective_status()).clicked() {
                if status == Presence::Busy {
                    self.social.profile_menu = Menu::Duration;
                } else if self.save_presence(status, None, None) {
                    ui.close();
                }
            }
        }
        ui.separator();
        if context_menu::item(ui, Icon::Person, "Upravit profil") {
            ui.close();
            self.open_tab(Tab::Room);
            self.preferences.editor.section = personal::Section::Badge;
        }
        if context_menu::item(ui, Icon::Image, "Přizpůsobit vzhled") {
            ui.close();
            self.open_tab(Tab::Look);
        }
        if context_menu::item(ui, Icon::AppSettings, "Nastavení aplikace") {
            ui.close();
            self.open_app_settings();
        }
        ui.separator();
        let (_, connection, _) = self.connection_status();
        if context_menu::row(ui, Icon::Network, "Informace o připojení", false)
            .on_hover_text(connection)
            .clicked()
        {
            ui.close();
            self.open_tab(Tab::Network);
        }
    }

    fn quiet_options(&mut self, ui: &mut Ui) {
        if context_menu::item(ui, Icon::Back, "Nerušit") {
            self.social.profile_menu = Menu::Main;
        }
        ui.label(
            RichText::new("Zprávy přijdou tiše. Příchozí osobní hovory se odmítnou.")
                .color(swatch().sub),
        );
        ui.separator();
        for (label, minutes) in [("15 minut", 15), ("1 hodina", 60), ("4 hodiny", 240)] {
            if context_menu::item(ui, Icon::History, label)
                && self.start_quiet(Some(Local::now().timestamp() + minutes * 60))
            {
                ui.close();
            }
        }
        if context_menu::action_row(ui, Icon::History, "Do zítřka", false, "00:00").clicked() {
            if let Some(until) = tomorrow(Local::now()) {
                if self.start_quiet(Some(until)) {
                    ui.close();
                }
            } else {
                self.social.error = "Začátek zítřejšího dne se nepodařilo určit.".into();
            }
        }
        if context_menu::item(ui, Icon::Silent, "Dokud stav nezměním") && self.start_quiet(None) {
            ui.close();
        }
    }

    fn profile_note(&mut self, ui: &mut Ui) {
        settings_ui::control_style(ui);
        if context_menu::item(ui, Icon::Back, "Stavová zpráva") {
            self.social.profile_menu = Menu::Main;
            return;
        }
        let Menu::Note { draft, focus } = &mut self.social.profile_menu else {
            return;
        };
        let limit = crate::net::social::STATUS_LIMIT;
        let edit = ui.add(
            TextBox::new(draft, limit)
                .hint("Moje zpráva pro přátele")
                .id_salt("profile-note"),
        );
        if std::mem::take(focus) {
            edit.request_focus();
        }
        ui.label(RichText::new(format!("{} / {limit}", draft.chars().count())).color(swatch().sub));
        let save = ui.add(controls::primary("Uložit")).clicked()
            || (edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
        if save {
            let note = draft.clone();
            let book = &self.social.book;
            if self.save_presence(book.status, book.quiet_timer, Some(note)) {
                ui.close();
            }
        }
    }
}

fn status_row(ui: &mut Ui, status: Presence, selected: bool) -> Response {
    let (label, tint) = state(status);
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 31.), Sense::click());
    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
    hit.widget_info(|| {
        WidgetInfo::selected(WidgetType::RadioButton, ui.is_enabled(), selected, label)
    });
    let c = swatch();
    let base = if selected {
        c.selected
    } else {
        Color32::TRANSPARENT
    };
    let (fill, edge) = controls::interaction(&hit, base, Color32::TRANSPARENT);
    panel(ui.painter(), r, 5, fill, edge);
    controls::reveal(ui.painter(), &hit, r);
    ui.painter()
        .circle_filled(r.left_center() + vec2(17., 0.), 5., tint);
    fit_text(
        ui.painter(),
        r.with_min_x(r.left() + 36.),
        label,
        14.,
        c.text,
    );
    if selected {
        icon(
            ui.painter(),
            r.right_center() - vec2(17., 0.),
            Icon::Check,
            c.accent,
        );
    }
    if status == Presence::Busy {
        icon(
            ui.painter(),
            r.right_center() - vec2(if selected { 43. } else { 17. }, 0.),
            Icon::Arrow,
            c.sub,
        );
    }
    if status == Presence::Invisible {
        hit.on_hover_text("Přátelům se zobrazíš offline. Členové společné místnosti tě dál vidí.")
    } else {
        hit
    }
}
