//! Settings edits are a proposal. Only the authenticated endpoint controller
//! can replace the active policy or change its recovery password.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum Profile {
    Standard,
    Enhanced,
    Maximum,
}

impl Profile {
    fn title(self) -> &'static str {
        match self {
            Self::Standard => "Standardní",
            Self::Enhanced => "Zvýšený",
            Self::Maximum => "Maximální",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    pub enabled: bool,
    pub profile: Profile,
    pub hello: bool,
    pub idle_minutes: u16,
    pub clear_clipboard: bool,
    pub absence_minutes: u16,
}

impl Default for Policy {
    fn default() -> Self {
        let mut policy = Self::for_profile(Profile::Enhanced);
        policy.enabled = false;
        policy
    }
}

impl Policy {
    pub(super) fn for_profile(profile: Profile) -> Self {
        Self {
            enabled: true,
            profile,
            hello: profile != Profile::Standard,
            idle_minutes: match profile {
                Profile::Standard => 15,
                Profile::Enhanced => 5,
                Profile::Maximum => 1,
            },
            clear_clipboard: true,
            absence_minutes: 0,
        }
    }

    pub(super) fn valid(self) -> bool {
        (1..=60).contains(&self.idle_minutes)
            && matches!(self.absence_minutes, 0 | 1 | 5 | 15)
            && (self.profile == Profile::Standard || self.hello)
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Draft {
    saved: Policy,
    pending: Policy,
}

impl Draft {
    pub(super) fn new(saved: Policy) -> Self {
        Self {
            saved,
            pending: saved,
        }
    }

    fn select(&mut self, profile: Profile) {
        self.pending = Policy {
            clear_clipboard: self.pending.clear_clipboard,
            absence_minutes: self.pending.absence_minutes,
            ..Policy::for_profile(profile)
        };
    }

    fn needs_hello(&self) -> bool {
        self.pending.enabled && self.pending.hello && !(self.saved.enabled && self.saved.hello)
    }

    fn can_save(&self, hello: Option<bool>, conflict: Option<&str>) -> bool {
        self.pending.valid()
            && (!self.needs_hello() || hello == Some(true))
            && (!self.pending.enabled || self.saved.enabled || conflict.is_none())
    }
}

impl BitWave {
    pub(super) fn endpoint_options(&mut self, ui: &mut Ui) {
        let saved = self.endpoint.policy();
        let hello = self.endpoint.hello_available();
        let conflict = self.keys.config.lock_conflict();
        let required = self.endpoint.vault_required();
        let draft = &mut self.preferences.protection;
        if draft.saved != saved {
            *draft = Draft::new(saved);
        }
        let mut lock = false;
        let mut password = false;
        let mut refresh = false;
        if let Some(error) = self.endpoint.save_error() {
            ui.colored_label(ROSE, error);
        }
        settings_ui::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                settings_ui::heading(ui, "Zámek aplikace");
                let (state, color) = if saved.enabled {
                    (saved.profile.title(), swatch().accent)
                } else {
                    ("Vypnutý", swatch().sub)
                };
                ui.label(RichText::new(state).color(color).strong());
                if saved.enabled {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        lock = ui.button("Zamknout nyní").clicked();
                        if !required {
                            password = ui.button("Změnit heslo…").clicked();
                        }
                    });
                }
            });
            if required {
                settings_ui::hint(ui, "Šifrování dat vyžaduje zámek s Windows Hello.");
            } else {
                settings_ui::switch(ui, &mut draft.pending.enabled, "Vyžadovat odemčení BitWave");
            }
            if draft.pending.enabled {
                ui.horizontal(|ui| {
                    let columns = if required { 2. } else { 3. };
                    let width = (ui.available_width()
                        - (columns - 1.) * ui.spacing().item_spacing.x)
                        / columns;
                    for profile in [Profile::Standard, Profile::Enhanced, Profile::Maximum] {
                        if required && profile == Profile::Standard {
                            continue;
                        }
                        let selected = draft.pending.profile == profile;
                        let button =
                            Button::new(RichText::new(profile.title()).color(if selected {
                                swatch().accent
                            } else {
                                swatch().text
                            }))
                            .selected(selected)
                            .fill(if selected {
                                swatch().selected
                            } else {
                                swatch().input
                            })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if selected {
                                    swatch().accent
                                } else {
                                    swatch().border
                                },
                            ))
                            .corner_radius(radius(8));
                        if ui.add_sized([width, 35.], button).clicked() && !selected {
                            draft.select(profile);
                        }
                    }
                });
                let policy = &mut draft.pending;
                if policy.profile == Profile::Standard {
                    settings_ui::hint(
                        ui,
                        "Místnosti mohou zůstat připojené i při zamčení. K odemčení použiješ heslo BitWave nebo Windows Hello.",
                    );
                    settings_ui::switch(ui, &mut policy.hello, "Používat Windows Hello");
                } else {
                    if policy.profile == Profile::Enhanced {
                        ui.label(
                            RichText::new("Doporučený profil")
                                .color(swatch().accent)
                                .size(13.),
                        );
                    } else {
                        settings_ui::hint(
                            ui,
                            "BitWave se zamkne i při skrytí do oznamovací oblasti.",
                        );
                    }
                    settings_ui::hint(
                        ui,
                        "Při zamčení se odpojí všechny místnosti. Po odemčení se znovu připojí jen uložené místnosti se zapnutou obnovou.",
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label("Zamknout po nečinnosti");
                    ui.add(Slider::new(&mut policy.idle_minutes, 1..=60).suffix(" min"));
                });
                if policy.hello {
                    let (status, color) = match hello {
                        Some(true) => ("Windows Hello je dostupné.", swatch().accent),
                        Some(false) => ("Windows Hello není dostupné.", ROSE),
                        None => ("Ověřuji dostupnost Windows Hello…", swatch().sub),
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(status).color(color));
                        if hello.is_some() {
                            refresh = ui.button("Opakovat kontrolu").clicked();
                        }
                    });
                    if hello == Some(false) && required {
                        settings_ui::hint(
                            ui,
                            "V nastavení Windows obnov Windows Hello. Po změně klíčů zvol na zamčené obrazovce obnovení přístupu pomocí kódu.",
                        );
                    } else if hello == Some(false) && saved.enabled && saved.hello {
                        settings_ui::hint(
                            ui,
                            "Zvol Zamknout nyní a pak Ověřit přes Windows Hello. Pokud se potvrdí nedostupnost, vyber Obnovit přístup místním heslem. Obnova nastaví Standardní profil bez Windows Hello.",
                        );
                    } else if hello == Some(false) {
                        settings_ui::hint(
                            ui,
                            "Nastav Windows Hello v možnostech přihlášení Windows nebo vyber Standardní profil s heslem.",
                        );
                    }
                    if !saved.enabled {
                        settings_ui::hint(
                            ui,
                            "Při aktivaci si zvolíš také místní heslo pro případ nedostupnosti Windows Hello.",
                        );
                    }
                } else if !saved.enabled {
                    settings_ui::hint(
                        ui,
                        "Při aktivaci si vytvoříš místní heslo pro odemykání BitWave.",
                    );
                }
                if !saved.enabled
                    && let Some(name) = conflict
                {
                    ui.colored_label(ROSE, format!("Ctrl + Shift + L už používá akce „{name}“. Před zapnutím zámku ji změň v Klávesových zkratkách."));
                } else if saved.enabled && !self.endpoint.shortcut_available() {
                    ui.colored_label(
                        ROSE,
                        "Ctrl + Shift + L není dostupné. K uzamčení použij tlačítko Zamknout nyní.",
                    );
                } else {
                    settings_ui::hint(ui, "Rychlé zamknutí    Ctrl + Shift + L");
                }
            } else if saved.enabled {
                ui.colored_label(
                    ROSE,
                    "Po potvrzení se BitWave otevře bez ověření uživatele.",
                );
            } else {
                settings_ui::hint(
                    ui,
                    "Pro tento počítač doporučujeme zvýšenou ochranu s Windows Hello a automatickým zamknutím po pěti minutách.",
                );
            }
        });
        settings_ui::card(ui, |ui| {
            settings_ui::heading(ui, "Soukromí na tomto počítači");
            if self.endpoint.session_watch() {
                settings_ui::hint(
                    ui,
                    "Při zamčení Windows se zastaví mikrofon, sdílení obrazovky i zvuk sdíleného okna. Po návratu přenos spustíš ručně.",
                );
            } else {
                ui.colored_label(ROSE, "Sledování uzamčení Windows není dostupné. Před odchodem ručně ukonči hovor i sdílení.");
            }
            ui.label("Ukončit sdílení, když jsem v místnosti sám");
            ui.horizontal_wrapped(|ui| {
                for (minutes, label) in [
                    (0, "Vypnuto"),
                    (1, "Po 1 min"),
                    (5, "Po 5 min"),
                    (15, "Po 15 min"),
                ] {
                    ui.selectable_value(&mut draft.pending.absence_minutes, minutes, label);
                }
            });
            settings_ui::hint(
                ui,
                "Po zvolené době se sdílení ukončí i při ztrátě všech diváků během delšího výpadku sítě. Poté ho spustíš ručně.",
            );
            settings_ui::switch(
                ui,
                &mut draft.pending.clear_clipboard,
                "Smazat pozvánku ze schránky po 30 sekundách",
            );
            settings_ui::hint(
                ui,
                "Novější obsah zůstane zachovaný. BitWave vyřadí kopírovanou pozvánku z historie a synchronizace schránky Windows.",
            );
        });
        let unchanged = draft.pending == draft.saved;
        self.vault_options(ui, unchanged);
        let mut identity = false;
        settings_ui::card(ui, |ui| {
            ui.horizontal(|ui| {
                settings_ui::heading(ui, "Poslední události");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    identity = ui.button("Spravovat zařízení").clicked();
                });
            });
            settings_ui::hint(ui, "Jen v této relaci, od nejnovějších.");
            let mut events = self.endpoint.events().peekable();
            if events.peek().is_none() {
                ui.label("Zatím žádné události.");
            }
            for event in events {
                ui.label(event);
            }
        });
        if identity {
            self.open_tab(Tab::Identity);
        } else if lock {
            self.request_endpoint_lock();
        } else if password {
            self.request_endpoint_password();
        } else if refresh {
            self.endpoint.refresh_hello();
        }
    }

    pub(super) fn endpoint_actions(&mut self, ui: &mut Ui) -> bool {
        let draft = self.preferences.protection;
        let changed = draft.pending != draft.saved;
        let allowed = draft.can_save(
            self.endpoint.hello_available(),
            self.keys.config.lock_conflict(),
        );
        let hint = if !changed {
            "Platí pro tento účet Windows."
        } else if !allowed {
            "Nejdřív vyřeš upozornění nahoře."
        } else {
            "Změny čekají na potvrzení."
        };
        settings_ui::hint(ui, hint);
        let mut close = false;
        let mut apply = false;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (label, fill) = match (changed, draft.saved.enabled, draft.pending.enabled) {
                (false, _, _) => ("Hotovo", swatch().accent),
                (true, false, true) => ("Zapnout zámek…", swatch().accent),
                (true, true, false) => ("Vypnout zámek…", ROSE),
                _ => ("Uložit změny", swatch().accent),
            };
            let button = Button::new(RichText::new(label).color(swatch().ink).size(15.))
                .min_size(vec2(150., 36.))
                .corner_radius(radius(9))
                .fill(fill);
            if ui.add_enabled(!changed || allowed, button).clicked() {
                close = !changed;
                apply = changed;
            }
            if changed && ui.button("Zrušit změny").clicked() {
                self.preferences.protection.pending = self.preferences.protection.saved;
            }
        });
        if apply {
            self.request_endpoint_policy(self.preferences.protection.pending);
        }
        close
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_selection_preserves_privacy_and_checks_prerequisites() {
        let mut draft = Draft::default();
        assert!(!draft.pending.enabled && draft.pending.clear_clipboard);
        assert_eq!(draft.pending.profile, Profile::Enhanced);
        assert_eq!(draft.pending.absence_minutes, 0);
        draft.pending.clear_clipboard = false;
        draft.pending.absence_minutes = 5;
        for (profile, minutes, hello) in [
            (Profile::Standard, 15, false),
            (Profile::Enhanced, 5, true),
            (Profile::Maximum, 1, true),
        ] {
            draft.select(profile);
            assert!(draft.pending.enabled && !draft.pending.clear_clipboard);
            assert_eq!(draft.pending.idle_minutes, minutes);
            assert_eq!(draft.pending.absence_minutes, 5);
            assert_eq!(draft.pending.hello, hello);
            assert!(draft.can_save(Some(true), None));
            assert!(!draft.can_save(Some(true), Some("Push to Talk")));
            assert_eq!(draft.can_save(None, None), !hello);
            assert_eq!(draft.can_save(Some(false), None), !hello);
            assert_eq!(draft.saved, Policy::default());
        }
        draft.pending.hello = false;
        assert!(!draft.pending.valid());
        draft.pending.hello = true;
        for minutes in [0, 61, u16::MAX] {
            draft.pending.idle_minutes = minutes;
            assert!(!draft.pending.valid());
        }
    }

    #[test]
    fn sharing_timeout_is_independent_of_app_lock() {
        let mut draft = Draft::default();
        for minutes in [0, 1, 5, 15, 2, 60, u16::MAX] {
            draft.pending.absence_minutes = minutes;
            assert_eq!(
                draft.can_save(None, None),
                matches!(minutes, 0 | 1 | 5 | 15)
            );
            assert!(!draft.pending.enabled);
        }
    }

    #[test]
    fn security_tab_renders_and_discards_unsaved_policy() {
        let ctx = Context::default();
        let mut app = BitWave::default();
        app.open_tab(Tab::Security);
        let saved = app.endpoint.policy();
        app.preferences.protection.select(Profile::Maximum);
        app.preferences.protection.pending.absence_minutes = 15;
        let render = |app: &mut BitWave| {
            let input = RawInput {
                screen_rect: Some(rect(0., 0., 860., 590.)),
                ..Default::default()
            };
            ctx.run(input, |ctx| app.settings_window(ctx))
        };
        for _ in 0..3 {
            let _ = render(&mut app);
        }
        let output = render(&mut app);
        for expected in [
            "Zabezpečení",
            "Zámek aplikace",
            "Maximální",
            "Zrušit změny",
            "BitWave se zamkne i při skrytí do oznamovací oblasti.",
        ] {
            assert!(
                output.shapes.iter().any(|entry| {
                    matches!(&entry.shape, Shape::Text(t) if t.galley.text() == expected)
                }),
                "Missing label {expected}"
            );
        }
        app.close_tabs();
        app.open_tab(Tab::Security);
        assert_eq!(app.endpoint.policy(), saved);
        assert_eq!(app.preferences.protection.pending, saved);
        let output = render(&mut app);
        assert!(output.shapes.iter().any(|entry| {
            matches!(&entry.shape, Shape::Text(t) if t.galley.text() == "Ukončit sdílení, když jsem v místnosti sám")
        }));
    }
}
