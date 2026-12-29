//! A separate confirmation flow. No welcome chime, application launch or
//! install action is reachable from an uninstall completion or failure.
use super::*;
use setup::removal::Outcome;

// The registered Windows uninstaller has no embedded setup bundle. Use the
// same consent UI and checks without enabling the installer's other pages.
struct Standalone {
    removal: Removal,
    en: bool,
    started: Instant,
    motion: bool,
}

pub(crate) fn uninstall(root: PathBuf, state: State) -> Result<()> {
    let mut removal = Removal::new(root, state);
    removal.review();
    let prefs = unsafe { bue_preferences() };
    let en = prefs & 1 != 0;
    window(
        en,
        Standalone {
            removal,
            en,
            started: Instant::now(),
            motion: prefs & 2 != 0,
        },
    )
}

impl eframe::App for Standalone {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.removal.running() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                setup_icons::track_input(ctx);
                ui.painter()
                    .rect_filled(ui.max_rect(), 0, ui.visuals().panel_fill);
                let phase = glow_phase(ui, self.started.elapsed(), Duration::ZERO, self.motion);
                draw_header(ui, &mut self.en, None, phase);
                if self.removal.show(ui, self.en, None) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
    }
}

enum Phase {
    Offer,
    Review,
    ConfirmErase,
    Working(mpsc::Receiver<Result<Outcome>>),
    Failed(String),
    Done(Outcome),
}

pub(super) struct Removal {
    root: PathBuf,
    expected: State,
    phase: Phase,
    busy: bool,
    checked: Instant,
    requested: bool,
    erase: bool,
    understood: bool,
}

impl Wizard {
    pub(super) fn removing(&self) -> bool {
        self.removal.as_ref().is_some_and(Removal::open)
    }
    pub(super) fn offer_removal(&self) -> bool {
        !self.portable
            && !self.info
            && self.step == 0
            && self.completed_at.is_none()
            && self
                .removal
                .as_ref()
                .is_some_and(|r| !r.open() && r.root == Path::new(self.path()))
    }
}

impl Removal {
    pub(super) fn detect() -> Option<Self> {
        let (root, expected) = setup::removal::detected()?;
        Some(Self::new(root, expected))
    }

    fn new(root: PathBuf, expected: State) -> Self {
        Self {
            root,
            expected,
            phase: Phase::Offer,
            busy: false,
            checked: Instant::now(),
            requested: false,
            erase: false,
            understood: false,
        }
    }
    pub(super) fn open(&self) -> bool {
        !matches!(self.phase, Phase::Offer)
    }
    pub(super) fn running(&self) -> bool {
        matches!(self.phase, Phase::Working(_))
    }
    pub(super) fn review(&mut self) {
        self.phase = Phase::Review;
        self.erase = false;
        self.understood = false;
        self.check_busy();
        self.checked = Instant::now();
        self.requested = false;
    }

    fn check_busy(&mut self) {
        match diagnostics::check_busy(&self.root, &self.expected) {
            Ok(busy) => {
                self.busy = busy;
                if busy {
                    self.phase = Phase::Review;
                    self.erase = false;
                    self.understood = false;
                }
            }
            Err(e) => {
                self.phase = Phase::Failed(format!(
                    "Nelze ověřit přístup ke složce tohoto účtu. / Cannot check access to the folder for this account. {e:#}"
                ))
            }
        }
    }

    fn begin(&mut self, bundle: Option<Arc<setup::Bundle>>) {
        if self.busy {
            return;
        }
        match self.phase {
            Phase::Review if self.erase => {
                self.understood = false;
                self.phase = Phase::ConfirmErase;
                return;
            }
            Phase::Review => {}
            Phase::ConfirmErase if self.erase && self.understood => {}
            _ => return,
        }
        let erase = self.erase;
        let (tx, rx) = mpsc::channel();
        self.phase = Phase::Working(rx);
        let root = self.root.clone();
        let state = self.expected.clone();
        std::thread::spawn(move || {
            let result = (|| {
                if let Some(b) = &bundle {
                    b.check()?;
                }
                setup::removal::confirmed(&root, &state, bundle.is_none(), erase)
            })();
            let _ = tx.send(result);
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        match &self.phase {
            Phase::Working(rx) => match rx.try_recv() {
                Ok(Ok(outcome)) => self.phase = Phase::Done(outcome),
                Ok(Err(e)) => self.phase = Phase::Failed(format!("{e:#}")),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.phase = Phase::Failed(
                        "Odinstalace byla přerušena. / Uninstall was interrupted.".into(),
                    )
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(60))
                }
            },
            Phase::Review | Phase::ConfirmErase => {
                if self.checked.elapsed() >= Duration::from_millis(700) {
                    self.checked = Instant::now();
                    self.check_busy();
                }
                ctx.request_repaint_after(Duration::from_millis(730));
            }
            _ => {}
        }
    }

    fn summary(&mut self, ui: &mut egui::Ui, en: bool) {
        let l = translate(en);
        let mint = accent(ui);
        let danger = ui.visuals().error_fg_color;
        let title = match self.phase {
            Phase::ConfirmErase => l(
                "Trvale smazat místní profil?",
                "Permanently delete your local profile?",
            ),
            Phase::Working(_) if self.erase => l(
                "Odebírám BitWave a osobní data…",
                "Removing BitWave and your data…",
            ),
            Phase::Working(_) => l("Odebírám BitWave…", "Uninstalling BitWave…"),
            Phase::Failed(_) => l("Odinstalace se nezdařila", "Uninstall failed"),
            Phase::Done(_) => l("BitWave byl odinstalován", "BitWave was uninstalled"),
            _ => l("Odinstalovat BitWave?", "Uninstall BitWave?"),
        };
        ui.heading(title);
        ui.add_space(5.);
        if matches!(self.phase, Phase::ConfirmErase) {
            Icon::Remove.caption(
                ui,
                RichText::new(l("Tento krok nelze vrátit", "This cannot be undone")).strong(),
                danger,
            );
            ui.label(l(
                "Smažeš svou identitu, klíče, zprávy, přílohy v historii, kontakty, uložené místnosti a nastavení. Bez zálohy o identitu přijdeš.",
                "This deletes your identity, keys, messages, cached attachments, contacts, saved rooms and settings. Without a backup you will lose your identity."
            ));
            ui.strong(l(
                "Profil sdílejí všechny kopie BitWave pod tímto účtem Windows, včetně přenosné verze.",
                "All BitWave copies under this Windows account share the profile, including portable copies."
            ));
            ui.label(l(
                "Stažené soubory, exportované zálohy a zprávy u dalších členů zůstanou zachované.",
                "Downloads, exported backups and other members’ copies of messages will remain.",
            ));
            ui.add_space(6.);
            ui.checkbox(
                &mut self.understood,
                l(
                    "Rozumím, že o místní data přijdu.",
                    "I understand I will lose my local data.",
                ),
            );
            return;
        }
        egui::Frame::new()
            .fill(ui.visuals().window_fill)
            .corner_radius(6)
            .inner_margin(14)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                Icon::Folder.caption(
                    ui,
                    RichText::new(format!(
                        "BitWave {}  ·  {}",
                        self.expected.current.version,
                        l("Pro můj účet", "For my account")
                    ))
                    .strong(),
                    mint,
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(self.root.to_string_lossy())
                            .size(13.)
                            .color(ui.visuals().weak_text_color()),
                    )
                    .wrap(),
                );
            });
        ui.add_space(8.);
        if self.busy && matches!(self.phase, Phase::Review) {
            ui.add_space(6.);
            ui.strong(l("BitWave stále běží", "BitWave is still running"));
            ui.label(if self.requested {
                l("Potvrď ukončení v BitWave nebo ho zavři přes ikonu u hodin. Potom odinstalaci znovu potvrď.","Confirm exit in BitWave or quit from the notification area. Then confirm uninstall.")
            } else {
                l("Nejdřív ukonči BitWave. Přeruší se hovory i sdílení obrazovky.","Quit BitWave first. Calls and screen sharing will end.")
            });
        }
        if let Phase::Failed(error) = &self.phase {
            if error.contains("os error 5)") {
                ui.colored_label(
                    danger,
                    l(
                        "Tvůj účet nemá přístup ke složce. Zkontroluj oprávnění k zápisu.",
                        "Your account cannot access the folder. Check its write permissions.",
                    ),
                );
            }
            ui.colored_label(danger, localized_error(error, en));
            if self.erase {
                ui.label(l(
                    "Mazání profilu se nespustilo.",
                    "Profile deletion did not start.",
                ));
            }
            return;
        } else if let Phase::Done(result) = &self.phase {
            if result.leftovers {
                ui.label(l(
                    "Ve složce zůstaly další soubory. Můžeš je zkontrolovat v Průzkumníku.",
                    "Other files remain in the folder. You can review them in File Explorer.",
                ));
            }
            if let Some(warning) = &result.warning {
                ui.colored_label(danger, localized_error(warning, en));
                return;
            }
            if self.erase {
                Icon::Shield.caption(
                    ui,
                    RichText::new(l("Místní profil byl odstraněn", "Local profile removed"))
                        .strong(),
                    mint,
                );
                ui.label(l(
                    "Stažené soubory a exportované zálohy zůstaly zachované.",
                    "Downloads and exported backups were kept.",
                ));
                return;
            }
        } else if !self.busy {
            Icon::Remove.caption(
                ui,
                RichText::new(l("Co se odstraní", "What will be removed")).strong(),
                danger,
            );
            ui.label(l(
                "Aplikace, aktualizace, zástupci a automatický start.",
                "The app, updates, shortcuts and automatic startup.",
            ));
        }
        ui.add_space(8.);
        if matches!(self.phase, Phase::Review) && !self.busy {
            ui.checkbox(
                &mut self.erase,
                l(
                    "Smazat i všechna místní data BitWave",
                    "Also delete all local BitWave data",
                ),
            );
        }
        if self.erase {
            ui.colored_label(danger, l(
                "Smaže se i identita, historie zpráv a nastavení všech kopií BitWave na tomto účtu.",
                "This includes the identity, chat history and settings shared by all BitWave copies on this account."
            ));
            return;
        }
        Icon::Shield.caption(
            ui,
            RichText::new(l(
                "Tvoje data zůstanou v počítači",
                "Your data stays on this PC",
            ))
            .strong(),
            mint,
        );
        ui.label(l(
            "Zachováš si identitu, zprávy, místnosti a nastavení.",
            "Your identity, chats, rooms and settings are kept.",
        ));
    }

    fn confirm_button(&mut self, ui: &mut egui::Ui, en: bool, bundle: Option<&Arc<setup::Bundle>>) {
        let l = translate(en);
        if self.busy {
            if Icon::Exit
                .button(
                    ui,
                    l("Požádat o ukončení", "Request exit"),
                    vec2(0., ACTION_HEIGHT),
                )
                .clicked()
            {
                diagnostics::client(&self.root, &self.expected, true);
                self.requested = true;
            }
        } else {
            let color = ui.visuals().error_fg_color;
            let ink = if ui.visuals().dark_mode {
                INK
            } else {
                Color32::WHITE
            };
            let final_step = matches!(self.phase, Phase::ConfirmErase);
            let label = if final_step {
                l("Smazat a odinstalovat", "Delete and uninstall")
            } else if self.erase {
                l("Pokračovat…", "Continue…")
            } else {
                l("Odinstalovat BitWave", "Uninstall BitWave")
            };
            ui.add_enabled_ui(!final_step || self.understood, |ui| {
                if ui
                    .push_id(("confirm-uninstall", final_step), |ui| {
                        ui.add_sized(
                            [220., ACTION_HEIGHT],
                            egui::Button::new(RichText::new(label).color(ink).strong()).fill(color),
                        )
                    })
                    .inner
                    .clicked()
                {
                    self.begin(bundle.cloned());
                    ui.ctx().request_repaint();
                }
            });
        }
    }

    // Only the explicit red action can begin removal. A request to close a
    // running client never continues automatically when its lock is released.
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        en: bool,
        bundle: Option<&Arc<setup::Bundle>>,
    ) -> bool {
        self.poll(ui.ctx());
        let l = translate(en);
        let mut back = false;
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(24, 18))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt((
                        "remove-info",
                        self.busy,
                        std::mem::discriminant(&self.phase),
                    ))
                    .auto_shrink([false, false])
                    .max_height((ui.available_height() - 84.).max(1.))
                    .show(ui, |ui| self.summary(ui, en));
                ui.separator();
                ui.add_space(5.);
                if matches!(self.phase, Phase::Done(_)) {
                    if Icon::Exit.primary(ui, l("Zavřít", "Close"), true).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                } else if self.running() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(l(
                            "Počkej na dokončení odinstalace.",
                            "Please wait for removal to finish.",
                        ));
                    });
                } else {
                    back = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    ui.horizontal(|ui| {
                        let cancel = bundle.is_none() && !matches!(self.phase, Phase::ConfirmErase);
                        back |= Icon::Back
                            .button(
                                ui,
                                if cancel {
                                    l("Zrušit", "Cancel")
                                } else {
                                    l("Zpět", "Back")
                                },
                                vec2(104., ACTION_HEIGHT),
                            )
                            .hint(l("Zrušit tento krok", "Cancel this step"))
                            .clicked();
                        if !back && matches!(self.phase, Phase::Review | Phase::ConfirmErase) {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    self.confirm_button(ui, en, bundle);
                                },
                            );
                        }
                    });
                }
            });
        if back && matches!(self.phase, Phase::ConfirmErase) {
            self.review();
            return false;
        }
        back
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wizard(root: &Path) -> Result<Wizard> {
        let mut wizard = Wizard::new(
            setup::Bundle {
                image: vec![],
                split: 0,
            },
            root.to_owned(),
            root.with_file_name("ZIP"),
        );
        let state = State::read(root)?;
        wizard.removal = Some(Removal::new(root.to_owned(), state.clone()));
        wizard.report = Some(Report::default());
        wizard.scan = Some(Ok(Scan {
            state: Some(state),
            ..Default::default()
        }));
        wizard.en = false;
        wizard.motion = false;
        Ok(wizard)
    }

    fn frame(
        w: &mut Wizard,
        ctx: &egui::Context,
        width: f32,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 485.));
        ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        if let Some(action) = w.page(ui) {
                            assert!(screen.contains_rect(action.rect), "{:?}", action.rect);
                            if action.clicked() {
                                w.activate();
                            }
                        }
                        assert!(
                            ui.min_rect().width() <= screen.width() + 1.,
                            "{:?}",
                            ui.min_rect()
                        );
                    });
            },
        )
    }

    fn point(output: &egui::FullOutput, text: &str) -> Option<egui::Pos2> {
        output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == text => Some(t.pos + t.galley.size() * 0.5),
            _ => None,
        })
    }

    #[test]
    fn only_account_installation_offers_removal_and_escape_cancels() -> Result<()> {
        let (_temp, root, _) = crate::tests::fresh()?;
        let mut w = wizard(&root)?;
        assert!(w.offer_removal());
        w.portable = true;
        assert!(!w.offer_removal());
        w.portable = false;
        let old = std::mem::replace(&mut w.paths[0], "D:/unrelated".to_owned());
        assert!(!w.offer_removal());
        w.paths[0] = old;
        let ctx = egui::Context::default();
        configure(&ctx);
        for _ in 0..3 {
            frame(&mut w, &ctx, 410., vec![]);
        }
        let out = frame(&mut w, &ctx, 410., vec![]);
        let pos = point(&out, "Odinstalovat…").expect("secondary button");
        for pressed in [true, false] {
            frame(
                &mut w,
                &ctx,
                410.,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(w.removing() && !w.ready() && w.step == 0);
        let out = frame(&mut w, &ctx, 410., vec![]);
        assert!(point(&out, "Odinstalovat BitWave").is_some());
        assert!(!w.removal.as_ref().unwrap().running());
        frame(
            &mut w,
            &ctx,
            410.,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!w.removing() && w.step == 0 && w.completed_at.is_none());
        State::read(&root)?.current.checked_app(&root)?;
        Ok(())
    }

    #[test]
    fn erasure_requires_fresh_consent_for_both_entry_points() -> Result<()> {
        let (_temp, root, _) = crate::tests::fresh()?;
        for en in [false, true] {
            let ctx = egui::Context::default();
            configure(&ctx);
            let mut w = wizard(&root)?;
            w.en = en;
            let l = translate(en);
            let removal = w.removal.as_mut().unwrap();
            removal.review();
            assert!(!removal.erase && !removal.understood);
            removal.erase = true;
            removal.begin(Some(w.bundle.clone()));
            assert!(matches!(removal.phase, Phase::ConfirmErase));
            removal.begin(None);
            assert!(!removal.running());
            let out = frame(&mut w, &ctx, 410., vec![]);
            assert!(point(&out, l("Smazat a odinstalovat", "Delete and uninstall")).is_some());
            w.removal.as_mut().unwrap().understood = true;
            frame(
                &mut w,
                &ctx,
                410.,
                vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
            let removal = w.removal.as_mut().unwrap();
            assert!(matches!(removal.phase, Phase::Review));
            assert!(!removal.erase && !removal.understood);
            removal.erase = true;
            removal.begin(None);
            assert!(matches!(removal.phase, Phase::ConfirmErase) && !removal.understood);
            removal.begin(Some(w.bundle.clone()));
            assert!(!removal.running());
        }
        Ok(())
    }

    #[test]
    fn confirmation_and_result_fit_both_languages_without_install_or_launch() -> Result<()> {
        let (_temp, root, _) = crate::tests::fresh()?;
        for (en, width) in [(true, 410.), (false, 410.), (true, 592.), (false, 592.)] {
            let ctx = egui::Context::default();
            configure(&ctx);
            if en {
                ctx.set_theme(egui::ThemePreference::Light);
            }
            let mut w = wizard(&root)?;
            w.en = en;
            let l = translate(en);
            let removal = w.removal.as_mut().unwrap();
            removal.review();
            removal.busy = true;
            removal.begin(Some(w.bundle.clone()));
            assert!(!removal.running());
            let out = frame(&mut w, &ctx, width, vec![]);
            assert!(point(&out, l("Požádat o ukončení", "Request exit")).is_some());
            w.removal.as_mut().unwrap().busy = false;
            let out = frame(&mut w, &ctx, width, vec![]);
            let pos = point(&out, l("Odinstalovat BitWave", "Uninstall BitWave")).unwrap();
            assert!(pos.y > 360. && pos.y < 470. && pos.x < width);
            let (tx, rx) = mpsc::channel();
            w.removal.as_mut().unwrap().phase = Phase::Working(rx);
            assert!(
                tx.send(Ok(Outcome {
                    leftovers: true,
                    warning: None
                }))
                .is_ok()
            );
            w.update_checks(|_| panic!("no welcome sound"));
            let out = frame(&mut w, &ctx, width, vec![]);
            assert!(point(&out, l("Zavřít", "Close")).is_some());
            assert!(w.completed_at.is_none() && !w.ready());
            assert!(point(&out, l("Spustit BitWave", "Launch BitWave")).is_none());
        }
        Ok(())
    }
}
