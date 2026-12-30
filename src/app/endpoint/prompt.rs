use super::*;

pub(super) enum Purpose {
    Unlock,
    Policy(Policy),
    Password,
    Operation(&'static str, Box<dyn FnOnce(&mut BitWave)>),
}
impl Purpose {
    fn title(&self) -> &'static str {
        match self {
            Self::Unlock => "Odemknout BitWave",
            Self::Policy(p) if !p.enabled => "Vypnout zámek aplikace",
            Self::Policy(_) => "Nastavit ochranu BitWave",
            Self::Password => "Změnit místní heslo",
            Self::Operation(label, _) => label,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Step {
    Hello,
    Password,
    PairHello,
    NewPassword,
    Recovery,
}
enum Work {
    Hello(Receiver<Result<(), &'static str>>),
    Password(Receiver<Result<Option<Verifier>, String>>),
}
enum Command {
    Submit,
    Cancel,
    Wait,
    Recover,
    Back,
}
pub(super) struct Challenge {
    purpose: Purpose,
    step: Step,
    pass: Zeroizing<String>,
    repeat: Zeroizing<String>,
    error: String,
    work: Option<Work>,
}
impl Challenge {
    pub(super) fn new(purpose: Purpose, current: Policy) -> Self {
        let step = if current.enabled {
            if current.hello {
                Step::Hello
            } else {
                Step::Password
            }
        } else if matches!(purpose,Purpose::Policy(p) if p.enabled && p.hello) {
            Step::PairHello
        } else {
            Step::NewPassword
        };
        Self {
            purpose,
            step,
            pass: Default::default(),
            repeat: Default::default(),
            error: String::new(),
            work: None,
        }
    }

    pub(super) fn working(&self) -> bool {
        self.work.is_some()
    }
    fn set_step(&mut self, step: Step) {
        self.step = step;
        self.pass = Default::default();
        self.repeat = Default::default();
        self.error.clear();
        self.work = None;
    }

    fn submit(&mut self, endpoint: &Endpoint) {
        self.error.clear();
        match self.step {
            Step::Hello | Step::PairHello => {
                self.work = Some(Work::Hello(native::verify(self.purpose.title())));
            }
            step => {
                let setting = step == Step::NewPassword;
                if setting
                    && (self.pass.trim().chars().count() < 12 || self.pass.chars().count() > 256)
                {
                    self.error = "Zvol heslo o 12 až 256 znacích.".into();
                    return;
                }
                if setting && self.pass != self.repeat {
                    self.error = "Zadaná hesla se liší.".into();
                    return;
                }
                if !setting && endpoint.retry.is_some_and(|t| t > Instant::now()) {
                    return;
                }
                let (tx, rx) = mpsc::channel();
                let pass = std::mem::take(&mut self.pass);
                self.repeat = Default::default();
                let verifier = endpoint.record.verifier.clone();
                // Password derivation must not delay the media stop on Win+L.
                let spawned = std::thread::Builder::new()
                    .name("BitWave lock".into())
                    .spawn(move || {
                        let res = if setting {
                            Verifier::new(&pass).map(Some).map_err(|e| e.to_string())
                        } else if verifier.is_some_and(|v| v.matches(&pass)) {
                            Ok(None)
                        } else {
                            Err("Nesprávné místní heslo.".to_owned())
                        };
                        let _ = tx.send(res);
                    });
                if spawned.is_ok() {
                    self.work = Some(Work::Password(rx));
                } else {
                    self.error = "Nepodařilo se spustit ověření.".into();
                }
            }
        }
    }

    fn result(&mut self, endpoint: &mut Endpoint) -> Option<Option<Verifier>> {
        let result = match self.work.as_ref()? {
            Work::Hello(rx) => rx
                .try_recv()
                .map(|r| r.map(|_| None).map_err(str::to_owned)),
            Work::Password(rx) => rx.try_recv(),
        };
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            return None;
        }
        self.work = None;
        match result {
            Ok(Ok(verifier)) => {
                endpoint.reset_attempts();
                Some(verifier)
            }
            Ok(Err(e)) => {
                self.error = e;
                if self.step == Step::Hello
                    && matches!(self.purpose, Purpose::Unlock)
                    && !cfg!(test)
                {
                    // A dismissed challenge is not evidence that Hello is
                    // unavailable. Offer recovery only after a separate check.
                    endpoint.refresh_hello();
                }
                if matches!(self.step, Step::Password | Step::Recovery) {
                    endpoint.failed();
                }
                None
            }
            Err(_) => {
                self.error = "Ověření se přerušilo. Zkus to znovu.".into();
                None
            }
        }
    }

    // Only consume the one action that was displayed when verification began.
    // Replacing a challenge on lock drops the old channel, even for late Hello results.
    fn finish(mut self, app: &mut BitWave, fresh: Option<Verifier>) {
        let current = app.endpoint.policy();
        let mut policy = current;
        let mut recover = false;
        match self.purpose {
            Purpose::Unlock if self.step == Step::Recovery => {
                if app.endpoint.device.status == DeviceStatus::Requested {
                    if let Err(e) = vault::cancel_setup() {
                        self.error = e.to_string();
                        app.endpoint.challenge = Some(self);
                        return;
                    }
                    app.endpoint.device.status = DeviceStatus::Off;
                    app.endpoint.device.deferred = false;
                }
                policy = Policy {
                    hello: false,
                    profile: Profile::Standard,
                    ..current
                };
                recover = true;
            }
            Purpose::Unlock => {
                app.unlock_endpoint();
                return;
            }
            Purpose::Operation(label, action) => {
                app.endpoint.note(label);
                action(app);
                return;
            }
            Purpose::Policy(p) => {
                if p.enabled && p.hello && self.step == Step::Password {
                    self.set_step(Step::PairHello);
                    app.endpoint.challenge = Some(self);
                    return;
                }
                policy = p;
            }
            Purpose::Password => {}
        }
        if policy.enabled
            && fresh.is_none()
            && (!current.enabled || matches!(self.purpose, Purpose::Password))
        {
            self.set_step(Step::NewPassword);
            app.endpoint.challenge = Some(self);
            return;
        }
        let verifier = if policy.enabled {
            fresh.or_else(|| app.endpoint.record.verifier.clone())
        } else {
            None
        };
        if let Err(e) = app.endpoint.commit(Record { policy, verifier }) {
            self.error = format!("Nastavení se nepodařilo uložit. {e}");
            app.endpoint.challenge = Some(self);
            return;
        }
        if recover {
            app.endpoint.note("Obnova přístupu místním heslem");
            app.unlock_endpoint();
        }
        app.open_tab(Tab::Security);
    }

    fn draw(&mut self, ui: &mut Ui, retry: Option<Instant>, unavailable: bool) -> Command {
        let mut command = Command::Wait;
        let unlock = matches!(self.purpose, Purpose::Unlock);
        let hello = matches!(self.step, Step::Hello | Step::PairHello);
        let setup = self.step == Step::NewPassword;
        let recovery = self.step == Step::Recovery;
        let waiting = self.work.is_some();
        let seconds = retry.map_or(0, |t| {
            t.saturating_duration_since(Instant::now())
                .as_millis()
                .div_ceil(1000)
        });
        ui.heading(
            RichText::new(self.purpose.title())
                .color(swatch().text)
                .size(23.),
        );
        ui.add_space(6.);
        let explanation = match self.step {
            Step::Hello => "Potvrď tuto akci pomocí Windows Hello.",
            Step::PairHello => "Nejdřív ověř, že Windows Hello na tomto zařízení funguje.",
            Step::Password => "Zadej místní heslo BitWave pro tento počítač.",
            Step::NewPassword => {
                "Zvol místní heslo o alespoň 12 znacích. Uschovej si ho pro případ, že Windows Hello přestane fungovat. Heslo zálohy identity je samostatné."
            }
            Step::Recovery => {
                "Nouzové obnovení přepne ochranu na Standardní profil s místním heslem. Windows Hello pak můžeš znovu zapnout v nastavení."
            }
        };
        ui.label(RichText::new(explanation).color(if recovery { ROSE } else { swatch().sub }));
        ui.add_space(8.);
        let mut enter = false;
        if !hello && !waiting {
            for confirm in [false, true] {
                if confirm && !setup {
                    break;
                }
                let value = if confirm {
                    &mut self.repeat
                } else {
                    &mut self.pass
                };
                let label = ui.label(if confirm {
                    "Potvrzení hesla"
                } else if setup {
                    "Nové místní heslo"
                } else {
                    "Místní heslo BitWave"
                });
                let response = ui
                    .add(
                        TextBox::secret(value, 256)
                            .id_salt(("endpoint-password", confirm))
                            .hint(if confirm {
                                "Zopakuj heslo"
                            } else if setup {
                                "Alespoň 12 znaků"
                            } else {
                                "Zadej heslo"
                            }),
                    )
                    .labelled_by(label.id);
                enter |= response.lost_focus()
                    && ui.input(|i| i.key_pressed(Key::Enter))
                    && (!setup || confirm);
            }
        }
        if !self.error.is_empty() {
            ui.colored_label(ROSE, &self.error);
        }
        if !hello && !setup && seconds > 0 {
            ui.label(format!("Další pokus za {seconds} s"));
        }
        ui.add_space(10.);
        if waiting {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Čekám na ověření…");
            });
        } else {
            let enabled = hello || (!self.pass.is_empty() && (setup || seconds == 0));
            let label = if hello {
                "Ověřit přes Windows Hello"
            } else if setup {
                "Uložit heslo"
            } else if recovery {
                "Obnovit a přepnout profil"
            } else if unlock {
                "Odemknout"
            } else {
                "Potvrdit"
            };
            if ui
                .add_enabled(
                    enabled,
                    settings_ui::primary(label)
                        .min_size(vec2(ui.available_width(), TEXT_BOX_HEIGHT)),
                )
                .clicked()
                || (enabled && enter)
            {
                command = Command::Submit;
            }
            if unlock
                && self.step == Step::Hello
                && !self.error.is_empty()
                && unavailable
                && ui.link("Obnovit přístup místním heslem").clicked()
            {
                command = Command::Recover;
            }
            if recovery && ui.link("Zpět k Windows Hello").clicked() {
                command = Command::Back;
            }
        }
        if !unlock
            && (ui.action_button("Zrušit").clicked() || ui.input(|i| i.key_pressed(Key::Escape)))
        {
            command = Command::Cancel;
        }
        command
    }
}

impl BitWave {
    pub(super) fn draw_endpoint(&mut self, ctx: &Context) {
        let mut challenge = self.endpoint.challenge.take();
        if let Some(task) = challenge.as_mut()
            && !self.endpoint.status.session_blocked
            && let Some(result) = task.result(&mut self.endpoint)
        {
            challenge.take().unwrap().finish(self, result);
            ctx.request_repaint();
            return;
        }
        let mut command = Command::Wait;
        CentralPanel::default().frame(Frame::NONE.fill(swatch().bg)).show(ctx,|ui|{
            let r=ui.max_rect();
            if swatch().fluent {
                glass_header(ui,r.with_max_y(r.top()+r.height()*0.72));
            }
            let width=(r.width()-72.).clamp(280.,392.);
            let mut box_ui=ui.new_child(UiBuilder::new().max_rect(rect(r.center().x-width/2.-26.,(r.center().y-196.).max(r.top()+12.),width+52.,440.)));
            let frame=if swatch().fluent {window_frame().fill(swatch().panel)} else {
                Frame::new().fill(swatch().panel).stroke(Stroke::new(1.0_f32,swatch().border)).corner_radius(18)
            };
            frame.inner_margin(26).show(&mut box_ui,|ui|{
                crate::design::controls::apply(ui.style_mut());
                ui.set_width(width);
                ui.horizontal(|ui|{
                    let (r,_)=ui.allocate_exact_size(vec2(24.,26.),Sense::hover());
                    icon(ui.painter(),r.center(),Icon::Shield,swatch().accent);
                    ui.label(RichText::new("BitWave   /   Zabezpečení").strong().color(swatch().accent));
                });
                ui.add_space(16.);
                if let Some(e)=&self.endpoint.fault {
                    ui.heading("BitWave je uzamčený");
                    ui.colored_label(ROSE,e);
                    ui.label("Ověř přístup k původnímu profilu Windows a restartuj aplikaci. Nastavení nebylo přepsáno.");
                } else if self.endpoint.status.session_blocked {
                    ui.label("Pro pokračování odemkni relaci Windows.");
                } else if self.endpoint.locked && self.endpoint.device.needed() {
                    self.render_device(ui);
                } else if let Some(task)=challenge.as_mut() {
                    command=task.draw(ui,self.endpoint.retry,self.endpoint.recovery_available);
                } else {
                    ui.label("Přenos médií byl zastaven.");
                }
            });
        });
        if let Some(mut task) = challenge {
            match command {
                Command::Cancel => {
                    ctx.request_repaint();
                    return;
                }
                Command::Recover => task.set_step(Step::Recovery),
                Command::Back => task.set_step(Step::Hello),
                Command::Submit => task.submit(&self.endpoint),
                Command::Wait => {}
            }
            self.endpoint.challenge = Some(task);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn render(app: &mut BitWave) -> FullOutput {
        let ctx = Context::default();
        ctx.run(
            RawInput {
                screen_rect: Some(rect(0., 0., 860., 590.)),
                ..Default::default()
            },
            |ctx| app.draw_endpoint(ctx),
        )
    }
    #[test]
    fn idle_lock_and_session_events_take_priority() {
        let mut endpoint = Endpoint::default();
        let mut status = native::Status {
            idle_seconds: Some(3600),
            ..Default::default()
        };
        assert!(endpoint.reason(status).is_none());
        status.lock_requested = true;
        assert!(endpoint.reason(status).is_some());
        status.lock_requested = false;
        for profile in [Profile::Standard, Profile::Enhanced, Profile::Maximum] {
            endpoint.record.policy = Policy::for_profile(profile);
            let seconds = u32::from(endpoint.policy().idle_minutes) * 60;
            status.idle_seconds = Some(seconds - 1);
            assert!(endpoint.reason(status).is_none());
            status.idle_seconds = Some(seconds);
            assert!(endpoint.reason(status).is_some());
            assert_eq!(endpoint.can_connect(), profile == Profile::Standard);
        }
        status.idle_seconds = Some(0);
        status.emergency = true;
        assert!(endpoint.reason(status).is_some());
        endpoint.fault = Some("test".into());
        endpoint.record.policy = Policy::default();
        assert!(!endpoint.can_connect());
    }
    #[test]
    fn lock_revokes_pending_confirmation_and_never_renders_the_previous_chat() {
        let mut app = BitWave::default();
        app.endpoint.record.policy = Policy::for_profile(Profile::Enhanced);
        app.add(None, "private chat contents".into());
        app.authorize("Test", |_| panic!("stale confirmation executed"));
        let (send, recv) = mpsc::channel();
        app.endpoint.challenge.as_mut().unwrap().work = Some(Work::Hello(recv));
        app.lock_endpoint("Test lock");
        assert!(send.send(Ok(())).is_err());
        assert!(app.endpoint.locked && app.media_locked() && app.alerts.private);
        assert!(app.chat.is_empty() && app.find.history.is_none());
        let output = render(&mut app);
        assert!(!output.shapes.iter().any(|entry|matches!(&entry.shape,Shape::Text(t) if t.galley.text().contains("private chat contents"))));
        let (send, recv) = mpsc::channel();
        app.endpoint.challenge.as_mut().unwrap().work = Some(Work::Hello(recv));
        send.send(Err("cancel")).unwrap();
        render(&mut app);
        assert!(app.endpoint.locked && app.media_locked());
        app.endpoint.status.session_blocked = true;
        app.unlock_endpoint();
        assert!(app.endpoint.locked);
        app.endpoint.status.session_blocked = false;
        let (send, recv) = mpsc::channel();
        app.endpoint.challenge.as_mut().unwrap().work = Some(Work::Hello(recv));
        send.send(Ok(())).unwrap();
        render(&mut app);
        assert!(!app.endpoint.locked && !app.media_locked() && !app.alerts.private);
        assert!(app.call.is_none() && app.sharing.is_none());
    }
    #[test]
    fn approval_runs_one_action_and_policy_changes_require_existing_method() {
        let mut app = BitWave::default();
        app.endpoint.record.policy = Policy::for_profile(Profile::Enhanced);
        app.authorize("Test", |app| app.name.push('x'));
        assert!(app.name.is_empty());
        let (send, recv) = mpsc::channel();
        let task = app.endpoint.challenge.as_mut().unwrap();
        assert_eq!(task.step, Step::Hello);
        task.work = Some(Work::Hello(recv));
        send.send(Ok(())).unwrap();
        render(&mut app);
        assert_eq!(app.name, "x");
        assert!(app.endpoint.challenge.is_none());
        app.request_endpoint_policy(Policy::default());
        let confirmation = app.endpoint.challenge.take().unwrap();
        assert_eq!(confirmation.step, Step::Hello);
        assert!(app.endpoint.policy().enabled);
        app.endpoint.record.policy = Policy::for_profile(Profile::Standard);
        app.request_endpoint_policy(Policy::for_profile(Profile::Maximum));
        let confirmation = app.endpoint.challenge.take().unwrap();
        assert_eq!(confirmation.step, Step::Password);
        confirmation.finish(&mut app, None);
        assert_eq!(app.endpoint.challenge.unwrap().step, Step::PairHello);
        assert!(!app.endpoint.record.policy.hello);
    }
    #[test]
    fn enrollment_and_password_unlock_only_after_matching_verification() {
        let mut app = BitWave::default();
        app.request_endpoint_policy(Policy::for_profile(Profile::Enhanced));
        let setup = app.endpoint.challenge.take().unwrap();
        assert_eq!(setup.step, Step::PairHello);
        setup.finish(&mut app, None);
        let mut setup = app.endpoint.challenge.take().unwrap();
        assert_eq!(setup.step, Step::NewPassword);
        setup.pass.push_str("test for confirm");
        setup.repeat.push_str("test mismatch");
        setup.submit(&app.endpoint);
        assert!(!setup.error.is_empty() && setup.work.is_none() && !app.endpoint.policy().enabled);
        let phrase = "local test passphrase";
        app.endpoint.record = Record {
            policy: Policy::for_profile(Profile::Standard),
            verifier: Some(Verifier::new(phrase).unwrap()),
        };
        app.lock_endpoint("test");
        for (input, expected) in [("not the test passphrase", false), (phrase, true)] {
            let mut challenge = app.endpoint.challenge.take().unwrap();
            assert_eq!(challenge.step, Step::Password);
            challenge.pass.push_str(input);
            challenge.submit(&app.endpoint);
            assert!(challenge.pass.is_empty());
            let start = Instant::now();
            let verified = loop {
                if let Some(result) = challenge.result(&mut app.endpoint) {
                    challenge.finish(&mut app, result);
                    break true;
                }
                if challenge.work.is_none() {
                    assert!(app.endpoint.retry.is_some());
                    app.endpoint.retry = None;
                    app.endpoint.challenge = Some(challenge);
                    break false;
                }
                assert!(start.elapsed() < Duration::from_secs(8));
                std::thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(verified, expected);
            assert_eq!(app.endpoint.locked, !expected);
        }
    }
}
