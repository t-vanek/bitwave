use super::*;
mod mix;
use crate::audio::{List, Noise, Port, Settings, Trial};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Default)]
pub(super) struct Panel {
    mic: List,
    speakers: List,
    pub trial: Trial,
    message: String,
    selected: Option<[u8; 32]>,
    undo: Option<(
        Settings,
        crate::audio::MixSettings,
        u8,
        u8,
        crate::audio::Routing,
    )>,
}

fn devices(ui: &mut Ui, title: &str, list: &List) -> Option<usize> {
    let title_id = ui
        .horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 22.;
            let (r, _) = ui.allocate_exact_size(vec2(19., 22.), Sense::hover());
            icon(
                ui.painter(),
                r.center(),
                if title == "Mikrofon" {
                    Icon::Mic
                } else {
                    Icon::Speaker
                },
                swatch().accent,
            );
            settings_ui::heading_label(ui, title)
        })
        .inner;
    let mut choice = None;
    let label = list
        .ports
        .get(list.selected)
        .map_or("Zařízení není dostupné", Port::label);
    let response = settings_ui::combo(title)
        .width(ui.available_width())
        .selected_text(label)
        .show_ui(ui, |ui| {
            for (index, port) in list.ports.iter().enumerate() {
                let selected = index == list.selected;
                if ui.selectable_label(selected, port.label()).clicked()
                    && (!selected || !list.missing)
                {
                    choice = Some(index);
                }
            }
        });
    if response.response.has_focus() {
        settings_ui::hint(ui, label);
    }
    response.response.labelled_by(title_id).on_hover_text(label);
    choice
}

fn fader(ui: &mut Ui, title: &str, setting: &AtomicU8, max: u8) {
    let mut value = setting.load(Ordering::Relaxed);
    if settings_ui::slider_row(ui, title, Slider::new(&mut value, 0..=max).suffix(" %")).changed() {
        setting.store(value.min(max), Ordering::Relaxed);
    }
}

impl BitWave {
    pub(super) fn scan_audio(&mut self) {
        self.voice.message.clear();
        match List::scan(true, &self.ports.mic) {
            Ok(m) => self.voice.mic = m,
            Err(e) => self.voice.message = format!("Mikrofony nelze načíst. {e}"),
        }
        match List::scan(false, &self.ports.speaker) {
            Ok(s) => self.voice.speakers = s,
            Err(e) => self.voice.message = format!("Výstupy nelze načíst. {e}"),
        }
        if self.voice.mic.missing || self.voice.speakers.missing {
            self.voice.message =
                "Vybrané zařízení je odpojené. Vyber jiné nebo obnov seznam.".into();
        }
    }

    fn set_microphone(&mut self, index: usize) {
        let port = self.voice.mic.ports[index].clone();
        self.voice.message.clear();
        self.voice.mic.selected = index;
        self.ports.mic = port;
        let ptt = self.use_ptt();
        if let Some(audio) = &mut self.social.audio {
            audio.mute();
            self.social.sync_audio();
            self.voice.message = "Nový mikrofon zapni v soukromém hovoru.".into();
        }
        if let Some(call) = &mut self.call
            && call.mic()
        {
            let tx = self.session.as_ref().unwrap().tx.clone();
            if ptt {
                call.mute();
                self.sync_call();
            } else if let Err(e) = call.enable(tx, &self.ports.mic, None) {
                self.voice.message = format!("Mikrofon je vypnutý. {e}");
                self.sync_call();
            }
        }
        if self.voice.mic.missing {
            self.scan_audio();
        }
    }

    fn set_speaker(&mut self, index: usize) -> anyhow::Result<()> {
        let port = self.voice.speakers.ports[index].clone();
        let replacement = if self.playback.is_some() {
            let session = self.session.as_ref().unwrap();
            Some(
                session
                    .track
                    .play(session.mixer.app_tap(), &port, self.voice_settings.clone())?,
            )
        } else {
            None
        };
        if let Some(call) = &mut self.social.audio {
            call.switch_output(&port)?;
        }
        if let Some(call) = &mut self.call {
            call.switch_output(&port)?;
        }
        self.playback = replacement;
        self.ports.speaker = port;
        self.voice.speakers.selected = index;
        self.voice.message.clear();
        if self.voice.speakers.missing {
            self.scan_audio();
        }
        Ok(())
    }

    fn start_trial(&mut self) {
        if let Some(audio) = &mut self.social.audio {
            audio.mute();
            self.social.sync_audio();
        }
        if let Some(call) = &mut self.call
            && call.mic()
        {
            call.mute();
            self.sync_call();
        }
        self.voice.message.clear();
        if let Err(e) = self.voice.trial.record(
            &self.ports,
            self.social
                .audio_target()
                .or(self.session.as_ref())
                .map(|s| &s.mixer),
            self.voice_settings.clone(),
        ) {
            self.voice.message = format!("Test nelze spustit. {e}");
        }
    }

    fn trial_controls(&mut self, ui: &mut Ui) {
        let recording = self.voice.trial.recording();
        let playing = self.voice.trial.playing();
        let live = self.active_mic();
        let ready = self.voice.trial.ready();
        let peak = self.voice_settings.level.load(Ordering::Relaxed) as f32 / 100.;
        let level = ui
            .ctx()
            .animate_value_with_time(Id::new("voice-peak"), peak, 0.08);
        let progress = self.voice.trial.progress();
        let msg = if recording {
            format!("Nahrávám  ·  {:.1} / 5 s", progress * 5.)
        } else if playing {
            format!("Přehrávám  ·  {:.1} / 5 s", progress * 5.)
        } else if ready {
            "Test dokončen".into()
        } else if live {
            "Mikrofon je zapnutý".into()
        } else {
            "Mikrofon je vypnutý".into()
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 22.;
            settings_ui::heading(ui, "Test mikrofonu");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(msg).color(if live || recording || playing {
                    swatch().accent
                } else {
                    swatch().sub
                }));
            });
        });
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.), Sense::hover());
        ui.painter().rect_filled(r, 4, swatch().bg);
        let fill = if playing {
            progress
        } else if live || recording {
            level.sqrt().min(1.)
        } else {
            0.
        };
        if fill > 0.001 {
            ui.painter().rect_filled(
                Rect::from_min_size(r.min, vec2(r.width() * fill, r.height())),
                4,
                if level > 0.9 && !playing {
                    ROSE
                } else {
                    swatch().accent
                },
            );
        }
        if (live || recording || playing || ready)
            && let Some(message) = self.voice_settings.health.lock().unwrap().message()
        {
            ui.label(RichText::new(message).color(ROSE));
        }
        let width = ui.available_width().min(310.);
        if recording || playing {
            if ui
                .add_sized(
                    [width, TEXT_BOX_HEIGHT],
                    controls::secondary("Zastavit test"),
                )
                .clicked()
            {
                self.voice.trial = Trial::default();
            }
        } else {
            ui.horizontal(|ui| {
                let w = if ready { (width - 8.) / 2. } else { width };
                let title = if ready {
                    "Nahrát znovu"
                } else {
                    "Spustit test · 5 s"
                };
                if ui
                    .add_sized([w, TEXT_BOX_HEIGHT], controls::secondary(title))
                    .clicked()
                {
                    self.start_trial();
                }
                if ready
                    && ui
                        .add_sized([w, TEXT_BOX_HEIGHT], controls::secondary("Přehrát znovu"))
                        .clicked()
                    && let Err(e) = self
                        .voice
                        .trial
                        .play(&self.ports.speaker, self.voice_settings.clone())
                {
                    self.voice.message = format!("Přehrání selhalo. {e}");
                }
            });
        }
        let hint = if live {
            "Test tě v hovoru ztlumí. Po testu zapni mikrofon ručně."
        } else {
            if self.voice_settings.silent() {
                "Poslech je vypnutý. Před testem ho zapni v místnosti."
            } else {
                "Uslyšíš svůj hlas po filtraci. Nahrávka se při odchodu ze záložky smaže."
            }
        };
        ui.label(
            RichText::new(hint)
                .color(if live { swatch().accent } else { swatch().sub })
                .size(13.),
        );
    }

    pub(super) fn voice_options(&mut self, ui: &mut Ui) {
        if let Err(e) = self
            .voice
            .trial
            .poll(&self.ports.speaker, self.voice_settings.clone())
        {
            self.voice.message = e.to_string();
        }
        let mut settings = self.voice_settings.get();
        let active = self.voice.trial.active();
        let compact = ui.available_width() < 645.;
        ui.columns(if compact { 1 } else { 2 }, |cols| {
            settings_ui::card(&mut cols[0], |ui| {
                ui.add_enabled_ui(!active, |ui| {
                    if let Some(index) = devices(ui, "Mikrofon", &self.voice.mic) {
                        self.set_microphone(index);
                    }
                });
                fader(ui, "Citlivost", &self.voice_settings.microphone, 200);
            });
            settings_ui::card(&mut cols[usize::from(!compact)], |ui| {
                ui.add_enabled_ui(!active, |ui| {
                    if let Some(index) = devices(ui, "Výstupní zařízení", &self.voice.speakers)
                        && let Err(e) = self.set_speaker(index)
                    {
                        self.voice.message = format!("Výstup nelze přepnout. {e}");
                    }
                });
                fader(ui, "Hlasitost", &self.voice_settings.volume, 100);
            });
        });
        settings_ui::card(ui, |ui| self.trial_controls(ui));
        settings_ui::card(ui, |ui| {
            settings_ui::heading(ui, "Potlačení ruchu");
            ui.horizontal_wrapped(|ui| {
                for (mode, label) in [
                    (Noise::Off, "Vypnuto"),
                    (Noise::Mild, "Mírné"),
                    (Noise::Normal, "Střední"),
                    (Noise::Strong, "Silné"),
                    (Noise::Neural, "AI · RNNoise"),
                ] {
                    let selected = settings.noise == mode;
                    if ui
                        .add_sized(
                            [
                                if mode == Noise::Neural { 116. } else { 84. },
                                TEXT_BOX_HEIGHT,
                            ],
                            settings_ui::choice(label, selected),
                        )
                        .on_hover_text("Pokud hlas zní nepřirozeně, zkus mírnější potlačení.")
                        .clicked()
                    {
                        settings.noise = mode;
                    }
                }
            });
            if settings.noise == Noise::Neural {
                settings_ui::hint(
                    ui,
                    "RNNoise potlačuje okolní ruch přímo na tomto počítači. Výsledek si můžeš poslechnout v testu mikrofonu.",
                );
            }
            ui.separator();
            settings_ui::switch(ui, &mut settings.echo, "Potlačit ozvěnu")
                .on_hover_text("Omezí návrat zvuku z reproduktorů do mikrofonu.");
            settings_ui::switch(ui, &mut settings.peaks, "Omezit hlasité špičky a lupnutí")
                .on_hover_text("Po náhlé špičce se hlasitost postupně vrátí na původní úroveň.");
        });
        settings_ui::card(ui, |ui| self.voice_mix(ui));
        if !self.voice.message.is_empty() {
            ui.add(Label::new(RichText::new(&self.voice.message).color(ROSE)).truncate())
                .on_hover_text(&self.voice.message);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !active,
                    controls::secondary("Obnovit výchozí").min_size(vec2(165., TEXT_BOX_HEIGHT)),
                )
                .clicked()
            {
                self.voice.undo = Some((
                    settings,
                    self.voice_settings.mix.lock().unwrap().clone(),
                    self.voice_settings.microphone.load(Ordering::Relaxed),
                    self.voice_settings.volume.load(Ordering::Relaxed),
                    self.ports.clone(),
                ));
                settings = Settings::default();
                {
                    let mut mix = self.voice_settings.mix.lock().unwrap();
                    mix.automatic = true;
                    mix.spatial = false;
                }
                self.voice_settings.microphone.store(100, Ordering::Relaxed);
                self.voice_settings.volume.store(100, Ordering::Relaxed);
                if !self.voice.mic.ports.is_empty() {
                    self.set_microphone(0);
                }
                if !self.voice.speakers.ports.is_empty()
                    && let Err(e) = self.set_speaker(0)
                {
                    self.voice.message = format!("Výstup nelze přepnout. {e}");
                }
            }
            if ui
                .add_enabled(
                    !active,
                    controls::secondary("Znovu načíst zařízení")
                        .min_size(vec2(165., TEXT_BOX_HEIGHT)),
                )
                .clicked()
            {
                self.scan_audio();
            }
            if self.voice.undo.is_some()
                && ui
                    .add_enabled(!active, controls::secondary("Vrátit reset"))
                    .clicked()
                && let Some((before, mix, mic, vol, ports)) = self.voice.undo.take()
            {
                settings = before;
                *self.voice_settings.mix.lock().unwrap() = mix;
                self.voice_settings.microphone.store(mic, Ordering::Relaxed);
                self.voice_settings.volume.store(vol, Ordering::Relaxed);
                let mic = self.voice.mic.ports.iter().position(|p| *p == ports.mic);
                if let Some(i) = mic {
                    self.set_microphone(i);
                }
                if let Some(j) = self
                    .voice
                    .speakers
                    .ports
                    .iter()
                    .position(|p| *p == ports.speaker)
                {
                    if let Err(e) = self.set_speaker(j) {
                        self.voice.message = e.to_string();
                    }
                } else {
                    self.voice.message = "Původní výstup není dostupný.".into();
                }
                if mic.is_none() {
                    self.voice.message = "Původní mikrofon není dostupný.".into();
                }
            }
        });
        settings_ui::card(ui, |ui| {
            settings_ui::switch(
                ui,
                &mut self.preferences.auto_listen,
                "Připojit se k poslechu při zahájení hovoru",
            );
            settings_ui::hint(
                ui,
                "Platí jen pro otevřený chat. Mikrofon i Push to Talk zůstanou zablokované do ručního zapnutí.",
            );
        });
        self.voice_settings.set(settings);
        if self.voice.trial.active() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}
