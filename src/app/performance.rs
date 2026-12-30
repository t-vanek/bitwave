use super::*;
use crate::metrics::{Counters, Priority, Profile, QueueMode, Report, Stage};
use settings_ui::{card, heading, hint};

#[derive(Default)]
pub(super) struct Panel {
    pub(super) benchmark: crate::av1::benchmark::Benchmark,
    adapter: Option<String>,
    updated: Option<Instant>,
    selected: Option<(u64, bool)>,
    memory: [u64; 8],
    stats: [u64; 8],
    gpu: [u64; 9],
    report: Report,
    video: Counters,
    history: Vec<crate::metrics::RateStatus>,
}

pub(super) fn modes(ui: &mut Ui, current: &mut crate::metrics::RateMode) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        for option in crate::metrics::RateMode::ALL {
            settings_ui::choose(ui, current, option, option.label()).on_hover_text(option.hint());
        }
    });
}

pub(super) fn bitrate_number(kbps: u32) -> String {
    format!("{:.1}", kbps as f64 / 1000.)
        .trim_end_matches(".0")
        .replace('.', ",")
}

fn parse_mbps(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

pub(super) fn bitrate_slider(ui: &mut Ui, kbps: &mut u32, title: Id) {
    let mut mbps = *kbps as f32 / 1000.;
    let input = Slider::new(&mut mbps, 0.5..=100.)
        .step_by(0.5)
        .fixed_decimals(1)
        .custom_formatter(|n, _| bitrate_number((n * 1000.).round() as u32))
        .custom_parser(parse_mbps)
        .suffix(" Mb/s");
    if ui
        .add(settings_ui::slider(input))
        .labelled_by(title)
        .changed()
    {
        *kbps = (mbps * 1000.).round() as u32;
    }
}

#[test]
fn bitrate_labels_match_quality_and_accept_both_decimal_separators() {
    for (kbps, text) in [(500, "0,5"), (8000, "8"), (8500, "8,5"), (100000, "100")] {
        let q = crate::video::Quality {
            kbps,
            ..Default::default()
        };
        assert_eq!(bitrate_number(kbps), text);
        assert!(q.label().ends_with(&format!("  {text} Mb/s")));
        assert_eq!(parse_mbps(text), Some(kbps as f64 / 1000.));
    }
    assert_eq!(parse_mbps("8.5"), Some(8.5));
    assert_eq!(parse_mbps("NaN"), None);
}

pub(super) fn recommend(
    ui: &mut Ui,
    output: crate::video::negotiation::Offer,
    current: u32,
) -> Option<u32> {
    let (suggested, floor) = crate::metrics::guide(output);
    let mut apply = false;
    ui.horizontal_wrapped(|ui|{
        ui.label(RichText::new(format!("Doporučeno {} Mb/s  ·  Hranice kvality {} Mb/s",bitrate_number(suggested),bitrate_number(floor))).size(13.).color(swatch().sub))
            .on_hover_text("Odhad podle počtu pixelů, FPS a barev. Při trvalém přetížení může tok klesnout i pod tuto hranici.");
        if current!=suggested {
            apply=ui.action_button("Použít doporučení").on_hover_text("Změní pouze limit datového toku.").clicked();
        }
    });
    apply.then_some(suggested)
}

fn rate_graph(ui: &mut Ui, samples: &[crate::metrics::RateStatus]) {
    if samples.len() < 2 {
        return;
    }
    let actual = swatch().accent;
    let target = swatch().sub;
    let estimate = Color32::from_rgb(240, 175, 88);
    let received = Color32::from_rgb(163, 155, 250);
    let peak = samples
        .iter()
        .map(|r| {
            r.sample_target
                .max(r.actual.unwrap_or(0))
                .max(r.capacity.unwrap_or(0))
                .max(r.received.unwrap_or_default().min(150_000))
        })
        .max()
        .unwrap_or(1)
        .max(1);
    let fmt = |v: Option<u32>| {
        v.map_or_else(
            || "—".to_owned(),
            |v| format!("{:.1}", v as f64 / 1000.).replace('.', ","),
        )
    };
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(target, "Cíl");
        ui.colored_label(actual, "Video");
        ui.colored_label(estimate, "Odhad kapacity");
        ui.colored_label(received, "Příjem");
        ui.small(format!(
            "0–{} Mb/s · {} vzorků",
            fmt(Some(peak)),
            samples.len()
        ));
    });
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 80.), Sense::hover());
    let p = ui.painter_at(rect);
    let bounds = rect.shrink(3.);
    let step = bounds.width().max(1.) / 59.;
    let x = |i: usize| bounds.right() - (samples.len() - 1 - i) as f32 * step;
    let y = |kbps: u32| bounds.bottom() - bounds.height() * kbps as f32 / peak as f32;
    for n in 0..=4 {
        let v = y(peak / 4 * n);
        p.line_segment(
            [pos2(bounds.left(), v), pos2(bounds.right(), v)],
            Stroke::new(1_f32, target.gamma_multiply(0.18)),
        );
    }
    for (index, color) in [target, actual, estimate, received].into_iter().enumerate() {
        let mut last = None;
        for (i, s) in samples.iter().enumerate() {
            let value = [
                (s.sample_target > 0).then_some(s.sample_target),
                s.actual,
                s.capacity,
                s.received,
            ][index];
            if let Some(k) = value {
                let point = pos2(x(i), y(k));
                if let Some(prev) = last
                    && i > 0
                    && s.tick == samples[i - 1].tick + 1
                {
                    p.line_segment(
                        [prev, point],
                        Stroke::new(if index == 1 { 2.6_f32 } else { 1.25_f32 }, color),
                    );
                }
                last = Some(point);
            } else {
                last = None;
            }
        }
    }
    if let Some(at) = response.hover_pos() {
        let i = ((at.x - x(0)) / step)
            .round()
            .clamp(0., (samples.len() - 1) as f32) as usize;
        let s = samples[i];
        p.line_segment(
            [pos2(x(i), bounds.top()), pos2(x(i), bounds.bottom())],
            Stroke::new(1_f32, target),
        );
        response.on_hover_text(format!(
            "Cíl intervalu {} Mb/s · Video {} Mb/s\nDalší cíl {} Mb/s · Odhad kapacity {} Mb/s\nHlášený příjem {} Mb/s · {}",
            fmt((s.sample_target > 0).then_some(s.sample_target)),
            fmt(s.actual),
            fmt(Some(s.target)),
            fmt(s.capacity),
            fmt(s.received),
            s.network
        ));
    }
}

fn rate_panel(ui: &mut Ui, m: Counters, history: &[crate::metrics::RateStatus]) {
    let r = m.rate;
    if r.target == 0 {
        return;
    }
    let mb = |v: u32| format!("{:.1}", v as f64 / 1000.).replace('.', ",");
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.strong("Datový tok");
        ui.colored_label(swatch().accent, r.mode.label());
        ui.label(format!("·  {}", r.network));
    });
    ui.label(format!(
        "Limit {} Mb/s   ·   Cíl {} Mb/s",
        mb(r.limit),
        mb(r.target)
    ));
    if r.sample_target == 0
        && let Some(sent) = r.actual
    {
        ui.label(format!(
            "Skutečný tok {} Mb/s · změna nastavení během měření",
            mb(sent)
        ));
    } else if let Some(sent) = r.actual {
        let pct = sent as f32 / r.sample_target.max(1) as f32 * 100.;
        ui.label(format!("Skutečný tok {} Mb/s   ·   Využití cíle {pct:.0} %",mb(sent)))
            .on_hover_text("Objem zakódovaného videa před rozesláním. Na statické ploše je přirozeně nižší. Využití se počítá vůči cíli z měřeného intervalu.");
    }
    if let Some(kbps) = m.link.received_kbps {
        ui.label(format!("Hlášený příjem {} Mb/s · {} FPS · hlásí {} z {}",mb(kbps),m.link.received_fps.unwrap_or_default(),m.link.receivers,m.link.viewers))
          .on_hover_text("Dolní medián přijatých dat po ověření a seřazení snímků u diváků. Snímky ještě nemusely být vykreslené.");
        if let Some(slowest) = m.link.min_received_kbps
            && slowest < kbps
        {
            ui.small(format!("Nejnižší hlášený příjem {} Mb/s", mb(slowest)));
        }
        if let Some(lowest) = m.link.min_received_fps
            && m.link.received_fps.is_some_and(|fps| lowest < fps)
        {
            ui.small(format!("Nejnižší hlášená frekvence {lowest} FPS"))
                .on_hover_text("Nejnižší frekvence mezi aktuálními hlášeními. Nejnižší datový tok může patřit jinému divákovi.");
        }
    } else if m.link.viewers > 0 {
        ui.label("Čekám na měření příjmu u diváků.");
    }
    if let Some(loss) = m.link.video_loss {
        ui.label(format!("Vynechané snímky {:.2} % · {} z {} · hlásí {} z {}", loss,
            m.link.skipped_frames, m.link.expected_frames, m.link.coverage_viewers, m.link.viewers))
            .on_hover_text("Mezery v pořadí ověřených snímků u diváků před dekódováním. Opravené pořadí a ostatní provoz QUIC se nezapočítávají.");
    } else if m.link.viewers > 0 {
        ui.small("Zatím není dost údajů o vynechaných snímcích.");
    }
    if let Some(ceiling) = r.recovery_ceiling {
        ui.label(format!("Obnova k ověřenému cíli {} Mb/s", mb(ceiling)))
            .on_hover_text("Předchozí stabilní nastavení. Další krok závisí na odtoku videa a potvrzení všech diváků.");
    }
    if m.link.paced_ticks > 0 && r.mode != crate::metrics::RateMode::Manual {
        ui.label("Plné síťové fronty · odesílání dočasně zpomaluje");
    }
    if m.link.total_video_kbps > 0 {
        ui.label(format!("Odeslané video celkem · {} Mb/s", mb(m.link.total_video_kbps)))
            .on_hover_text("Všechny dokončené zápisy videa včetně kopií pro jednotlivé diváky a úsporné varianty. Bez režie přenosového protokolu.");
    }
    if m.link.economy_viewers > 0 {
        ui.label(format!("Úsporná varianta · {} diváků · {} výpadků odeslání",m.link.economy_viewers,m.link.economy_drops))
            .on_hover_text("Diváci s dlouhodobě pomalejším příjmem dostávají samostatně kódovaný obraz se sníženým tokem.");
    }
    if let Some(kbps) = m.link.slow_write_kbps {
        ui.label(format!("Odtok při zahlcení · {} Mb/s",mb(kbps)))
            .on_hover_text("Odhad z času dokončených zápisů všech vytížených cest. Zahrnuje čekání na uvolnění front.");
    }
    rate_graph(ui, history);
    let estimate = r.capacity.map_or_else(
        || "čekám na dostatečný provoz".to_owned(),
        |v| format!("{} Mb/s", mb(v)),
    );
    ui.label(format!("Odhad kapacity pro video · {estimate}"))
        .on_hover_text("Orientační tok dosažený na aktivních cestách. Vychází z dokončených zápisů videa bez souborů a zvuku. Opakovaný nedostatek při dostatečném provozu omezí růst cíle. Volnou kapacitu celé přípojky nelze takto změřit. Mezery v grafu značí nedostatek dat.");
    hint(
        ui,
        &format!(
            "Aktivní cesty {}   ·   Zatížené {}   ·   Měřený odtok {}",
            m.link.active_paths, m.link.strained_paths, m.link.measured_paths
        ),
    );
    if m.link.isolated_paths > 0 {
        ui.label(format!(
            "Přesměrování přes jiné účastníky · {} cest",
            m.link.isolated_paths
        ));
    }
    if r.capacity_limited {
        ui.label("Měřený tok videa omezuje další zvýšení kvality.");
    }
    if !m.format_note.is_empty() {
        ui.label(m.format_note);
    }
    if m.link.volunteer && r.mode != crate::metrics::RateMode::Manual {
        ui.label(format!("Průběžný rozpočet relay {} Mb/s", mb(r.cap)));
    }
    if r.mode != crate::metrics::RateMode::Manual {
        if r.limit < r.floor {
            ui.label("Tvůj limit je pod doporučenou hranicí. Samotný limit nesníží rozlišení ani FPS.")
                .on_hover_text("Při přetížení přenosu se formát přizpůsobí, až když tok klesne i pod tvůj limit. Pro ostřejší obraz můžeš limit zvýšit.");
        }
        ui.colored_label(
            if r.constrained() { ROSE } else { swatch().sub },
            format!(
                "Hranice kvality {} Mb/s{}",
                mb(r.floor),
                if r.constrained() {
                    "  ·  Nedostatek kapacity"
                } else {
                    ""
                }
            ),
        );
    }
    if let Some(t) = r.changed_at {
        ui.label(format!(
            "{}  ·  {} → {} Mb/s  ·  před {} s",
            r.last_change,
            mb(r.previous),
            mb(r.target),
            t.elapsed().as_secs()
        ));
    } else {
        hint(ui, r.last_change);
    }
    let gpu = if m.gpu_limited {
        "Přetížené"
    } else if m.gpu_recovering {
        "Čeká na obnovení formátu"
    } else {
        "Bez omezení"
    };
    hint(
        ui,
        &format!("GPU · {gpu}   ·   Vynecháno na GPU {}", m.gpu_skips),
    );
    ui.separator();
}

pub(super) fn profile_buttons(ui: &mut Ui, current: &mut Profile) {
    ui.horizontal_wrapped(|ui| {
        for (profile, name) in Profile::ALL.into_iter().zip(["Auto", "Práce", "Hry", "Filmy", "Úsporný"]) {
            settings_ui::choose(ui, current, profile, name).on_hover_text(profile_hint(profile));
        }
    });
}

pub(super) fn profile_hint(profile: Profile) -> &'static str {
    match profile {
        Profile::Auto => "Přizpůsobí kompresi podle aktuálního pohybu a datového toku.",
        Profile::Desktop => "Čitelný text a jemné hrany při práci s okny a dokumenty.",
        Profile::Gaming => "Rychlá odezva při pohybu. Vhodné při hraní her.",
        Profile::Cinema => "Plynulé změny kvality při přehrávání videa.",
        Profile::Economy => "Úspornější přenos a méně časté aktualizace náhledu.",
    }
}

impl BitWave {
    pub(super) fn live_profiles(&mut self, ui: &mut Ui, area: Rect) {
        let c = swatch();
        let hit = labeled_button_response(
            ui,
            area,
            if area.width() >= 130. { "Kvalita" } else { "" },
            Some(Icon::More),
            c.field,
            c.text,
            "Kvalita videa a výkon",
        )
        .on_hover_text("Kvalita videa a výkon");
        context_menu::surface(ui, Popup::menu(&hit), 354., |ui| {
            settings_ui::control_style(ui);
            ui.spacing_mut().item_spacing.y = 7.;
            heading(ui, "Profil videa");
            let mut selected = self.preferences.profile;
            profile_buttons(ui, &mut selected);
            if selected != self.preferences.profile {
                let mut presets = self.preferences.presets.clone();
                let mut quality = self.quality;
                let mut priority = self.preferences.priority;
                presets.switch(self.preferences.profile, selected, &mut quality, &mut priority);
                let effective = self.local.quality(quality);
                match self.video_profile(ui.ctx(), effective).output(effective) {
                    Ok(_) => {
                        self.preferences.presets = presets;
                        self.preferences.priority = priority;
                        self.preferences.profile = selected;
                        selected.configure(priority);
                        self.draft_quality = quality;
                        self.apply_quality_draft();
                    }
                    Err(reason) => self.error = format!("Profil nelze použít. {reason}"),
                }
            }
            hint(ui, profile_hint(self.preferences.profile));
            hint(ui, "Volba se použije hned a uloží se i pro příště. Vlastní hodnoty místnosti mají přednost.");
            ui.separator();
            if context_menu::item(ui, Icon::Performance, "Výkon videa") {
                self.open_tab(Tab::Performance);
                ui.close();
            }
            if context_menu::item(ui, Icon::Settings, "Podrobné nastavení a nahrávání") {
                self.open_tab(Tab::Sharing);
                ui.close();
            }
        });
    }
}

pub(super) fn profiles(
    ui: &mut Ui,
    panel: &mut super::preferences::Panel,
    quality: &mut crate::video::Quality,
    busy: bool,
) -> bool {
    let (current, priority) = (&mut panel.profile, &mut panel.priority);
    let before = (*current, *priority);
    heading(ui, "Obsah sdílení");
    ui.add_enabled_ui(!busy,|ui|{
        profile_buttons(ui, current);
        panel.presets.switch(before.0, *current, quality, priority);
        hint(ui, profile_hint(*current));
        ui.separator();
        heading(ui,"Při dlouhodobém přetížení GPU");
        ui.horizontal_wrapped(|ui|{
            for (p,name) in Priority::ALL.into_iter().zip(["Pevná kvalita","Plynulost","Rozlišení"]){
                settings_ui::choose(ui, priority,p,name);
            }
        });
        hint(ui,match priority {
            Priority::Fixed=>"Zátěž GPU nezmění rozlišení ani FPS. Reakci na nedostatek přenosové kapacity zvolíš v nastavení sdílení.",
            Priority::Smooth=>"Nejdřív sníží rozlišení až k 1080p. Po ustálení obnoví kvalitu po krocích.",
            Priority::Resolution=>"Zachová dohodnuté rozlišení a dočasně sníží FPS.",
        });
    });
    if (*current, *priority) != before {
        current.configure(*priority);
    }
    hint(
        ui,
        if busy {
            "Při sdílení použij nabídku Kvalita videa přímo nad obrazem. Během testu profil změnit nelze."
        } else {
            "Každý profil si pamatuje vlastní nastavení kvality a prioritu GPU."
        },
    );
    *current != before.0
}

fn policy(ui: &mut Ui, current: &mut QueueMode, busy: bool) {
    heading(ui, "Fronta GPU");
    let previous = *current;
    ui.add_enabled_ui(!busy, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (mode, title) in QueueMode::ALL.into_iter().zip([
                "Automaticky",
                "Nízká latence",
                "Vyvážená",
                "Výkon",
            ]) {
                settings_ui::choose(ui, current, mode, title);
            }
        });
    });
    if *current != previous {
        current.configure();
    }
    let (min, max) = current.bounds();
    let note = match current {
        QueueMode::Auto => "Přizpůsobí frontu zpoždění při kódování i přehrávání.",
        QueueMode::Latency => "Dává přednost rychlé odezvě při pohybu.",
        QueueMode::Balanced => "Udržuje menší rezervu pro výkyvy výkonu.",
        QueueMode::Performance => "Povolí více souběžných snímků za cenu vyšší latence.",
    };
    hint(
        ui,
        &format!(
            "{min}–{max} souběžných snímků. {note} Při nedostatku paměti se limit dočasně sníží na jeden."
        ),
    );
}

impl Panel {
    fn hardware(&self, ui: &mut Ui) {
        heading(ui, self.adapter.as_deref().unwrap_or("DirectX 12  ·  AV1"));
        let [
            used,
            budget,
            tight,
            shrinks,
            _reads,
            encoders,
            _changes,
            limited,
        ] = self.memory;
        if budget > 0 {
            let percent = used as f64 / budget as f64;
            ui.label(format!(
                "Paměť GPU pro BitWave   {:.0} / {:.0} MiB   ·   {:.0} % rozpočtu",
                used as f64 / 1048576.,
                budget as f64 / 1048576.,
                100. * percent
            ));
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.), Sense::hover());
            ui.painter().rect_filled(r, 3., swatch().input);
            ui.painter().rect_filled(
                r.with_max_x(r.left() + r.width() * percent.min(1.) as f32),
                3.,
                if tight != 0 { ROSE } else { swatch().accent },
            );
            if tight != 0 {
                ui.colored_label(ROSE, "Omezená fronta kvůli paměti GPU");
            }
        } else {
            hint(ui, "Rozpočet paměti GPU není dostupný.");
        }
        let [
            pack,
            _read,
            _upload,
            display,
            preview,
            hdr,
            callbacks,
            waits,
            full,
        ] = self.gpu;
        let [
            live,
            created,
            released,
            sdr,
            allocated,
            reused,
            pending,
            lost,
        ] = self.stats;
        ui.collapsing("Podrobnosti od spuštění", |ui| {
            ui.label(format!("HDR textury dekodéru {live}   ·   Vytvořeno {created}   ·   Uvolněno {released}"));
            ui.label(format!("HDR snímky pouze pro SDR {sdr}   ·   Ztráty GPU {lost}"));
            ui.label(format!("Události GPU   ·   Vytvořeno {allocated}   ·   Opakovaně použito {reused}   ·   Aktivní {pending}"));
            ui.label(format!("FFmpeg · vytvořené kodéry {encoders}   ·   libavcodec {}", crate::av1::ffmpeg_version().unwrap_or_default()));
            ui.label(format!("Uvolnění a zmenšení bufferů {shrinks}"));
            ui.label(format!("Snímky při nedostatku paměti {limited}   ·   Plná fronta {full}×"));
            ui.label(format!("Události dokončení {callbacks}   ·   Čekání v adaptéru {waits}×"));
            hint(ui,&format!("Poslední měření v µs   ·   Převod {pack}   ·   Zobrazení {display}   ·   Náhled {preview}   ·   HDR {hdr}"));
        });
    }

    fn stream(&self, ui: &mut Ui, mine: bool) {
        heading(
            ui,
            if mine {
                "Odesílané video"
            } else {
                "Přijímané video"
            },
        );
        let m = self.video;
        let s = &self.report;
        if m.link.unsupported_video > 0 {
            ui.colored_label(
                ROSE,
                format!(
                    "Bez podpory AV1 · {}. Na těchto zařízeních nebude vidět obraz.",
                    m.link.unsupported_video
                ),
            );
        }
        if m.link.unconfirmed_video > 0 {
            hint(
                ui,
                &format!(
                    "Nepotvrzená kompatibilita · {}. Při potížích aktualizujte BitWave na obou stranách.",
                    m.link.unconfirmed_video
                ),
            );
        }
        if m.link.legacy_timing > 0 {
            hint(
                ui,
                "Starší klient v místnosti. Měření od zachycení vyžaduje podporu všech účastníků.",
            );
        }
        if m.link.voice_yields > 0 {
            hint(
                ui,
                &format!(
                    "Přednost hlasu při zahlcení · odložených zápisů videa za interval {}",
                    m.link.voice_yields
                ),
            );
        }
        if m.size.0 != 0 {
            ui.label(format!(
                "{} × {}   ·   Fronta {} / {}   ·   Zpracování {:.2} ms",
                m.size.0,
                m.size.1,
                m.in_flight,
                m.limit,
                m.latency_us as f64 / 1000.
            ));
        }
        if !mine && m.receive_limit > 0 {
            ui.label(format!(
                "Čekání před dekódováním {:.2} ms   ·   Kolísání {:.2} ms   ·   Limit {} sn.",
                m.receive_wait_us as f64 / 1000.,
                m.jitter_us as f64 / 1000.,
                m.receive_limit
            ));
        }
        if !mine && m.received_to_ui_us > 0 {
            if let Some((delay, uncertainty)) = m.capture_to_ui {
                ui.label(format!("Zachycení → rozhraní · přibližně {:.1} ms (± {:.1} ms)",delay as f64/1000.,uncertainty as f64/1000.))
                    .on_hover_text("Od převzetí snímku po jeho předání rozhraní. Odhad nejistoty podle cesty sítí. Nezahrnuje odezvu displeje.");
            }
            let audio = if m.audio_target_ms > 0 {
                format!("   ·   Cíl zvuku okna {} ms", m.audio_target_ms)
            } else {
                String::new()
            };
            hint(
                ui,
                &format!(
                    "Od přijetí celého snímku po převzetí rozhraním {:.1} ms{audio}",
                    m.received_to_ui_us as f64 / 1000.
                ),
            );
        }
        if mine {
            rate_panel(ui, m, &self.history);
        }
        if let Some((qindex, activity)) = s.content {
            ui.colored_label(
                swatch().accent,
                format!("{activity}   ·   Index kvantizace {qindex}"),
            );
        }
        let rows: &[_] = if mine {
            &[
                (Stage::Source, "Zdroj"),
                (Stage::Capture, "Převzetí"),
                (Stage::Converted, "Převod"),
                (Stage::Fresh, "Nový vstup"),
                (Stage::Complete, "Kodér"),
            ]
        } else {
            &[
                (Stage::Complete, "Dekodér"),
                (Stage::Published, "Předání"),
                (Stage::Presented, "Rozhraní"),
            ]
        };
        Grid::new("video-performance")
            .spacing(vec2(12., 5.))
            .show(ui, |ui| {
                for label in ["Fáze", "FPS", "P95", "P99", "Max.", "> 25 ms"] {
                    ui.colored_label(swatch().sub, label);
                }
                ui.end_row();
                for &(stage, label) in rows {
                    let Some(row) = s.row(stage) else { continue };
                    ui.label(label);
                    if matches!(stage, Stage::Source) {
                        ui.label("—");
                    } else {
                        ui.label(row.fps.to_string());
                    }
                    if let Some(intervals) = row.intervals {
                        for us in intervals {
                            ui.label(format!("{:.1}", us as f64 / 1000.));
                        }
                    } else {
                        for _ in 0..3 {
                            ui.label("—");
                        }
                    }
                    ui.label(row.late.to_string());
                    ui.end_row();
                }
            });
        hint(
            ui,
            "FPS za poslední sekundu. Intervaly v ms z posledních 300 snímků. P99 označuje čas, do kterého se vešlo 99 % intervalů.",
        );
        if mine {
            hint(
                ui,
                "Zdroj používá čas Windows. Statická plocha může dodávat méně snímků.",
            );
            ui.label(format!(
                "Opakováno {}   ·   Nahrazeno {}   ·   Obsazený převod {}   ·   Velký snímek {}×",
                s.count(Stage::Repeat),
                s.count(Stage::Replaced),
                s.count(Stage::CaptureBusy),
                s.count(Stage::Oversize)
            ));
        } else {
            hint(
                ui,
                "Rozhraní měří převzetí snímku aplikací. Obnovování monitoru není součástí měření.",
            );
            ui.label(format!(
                "Vynecháno při příjmu a dekódování {}",
                s.count(Stage::DecodeDrop)
            ));
        }
        if mine {
            ui.label(format!(
                "Zahozeno při předání do aplikace {}×",
                s.count(Stage::InputDrop)
            ));
        }
        ui.label(format!(
            "Zahozeno ve frontách příjemců {}×",
            m.network_drops
        ))
        .on_hover_text("Počítá neodeslané kopie snímků včetně přeposílání na další zařízení.");
    }
}

impl BitWave {
    pub(super) fn performance_ui(&mut self, ui: &mut Ui) {
        let busy = self.media_busy();
        let background = self.hub.video_stats();
        let active = background
            .filter(|(_, mine, _)| *mine)
            .or_else(|| {
                self.session.as_ref().and_then(|s| {
                    self.room
                        .sharing
                        .map(|id| (self.tab_id, Some(id) == self.me, s.metrics.as_ref()))
                })
            })
            .or(background);
        let panel = &mut self.performance;
        let selected = active.map(|(tab, mine, _)| (tab, mine));
        let refresh = Duration::from_millis(500);
        if panel.updated.is_none_or(|last| last.elapsed() >= refresh) || selected != panel.selected
        {
            if panel.adapter.is_none() {
                panel.adapter = crate::av1::adapter_name();
            }
            panel.updated = Some(Instant::now());
            panel.selected = selected;
            panel.memory = crate::av1::memory();
            panel.stats = crate::av1::stats();
            panel.gpu = crate::av1::timings();
            if let Some((_, _, m)) = active {
                panel.video = m.snapshot();
                panel.history = m.rate_history();
                panel.report = m.report();
            }
        }
        ui.ctx().request_repaint_after(refresh);
        card(ui, |ui| panel.hardware(ui));
        if let Some((_, mine)) = selected {
            card(ui, |ui| panel.stream(ui, mine));
        }
        let measurements = active
            .map(|(_, _, m)| m)
            .or_else(|| self.session.as_ref().map(|s| s.metrics.as_ref()));
        if let Some(m) = measurements
            && (active.is_some() || m.trial.status().is_some())
        {
            card(ui, |ui| {
                ui.label(RichText::new("Měření plynulosti").strong());
                match m.trial.status() {
                    None => {
                        hint(
                            ui,
                            "Po dobu 30 minut se místně zaznamenávají jen číselné údaje po sekundách. Měření pokračuje i po zavření nastavení.",
                        );
                        if ui.action_button("Spustit měření").clicked() {
                            m.trial.start();
                        }
                    }
                    Some((seconds, running)) => {
                        let state = if running {
                            "Probíhá měření"
                        } else {
                            "Měření dokončeno"
                        };
                        ui.label(format!(
                            "{state} · {:02}∶{:02} / 30∶00",
                            seconds / 60,
                            seconds % 60
                        ));
                        ui.horizontal_wrapped(|ui|{
                            if running && ui.action_button("Zastavit měření").clicked(){m.trial.stop();}
                            if ui.action_button("Kopírovat CSV").on_hover_text("Počty a mezery mezi snímky u enkodéru nebo dekodéru, tok a odezva. Bez obrazu, jmen a síťových adres.").clicked()
                                && let Some(csv)=m.trial.csv(){ui.ctx().copy_text(csv);}
                            if !running && ui.action_button("Zahodit měření").clicked(){m.trial.clear();}
                        });
                        hint(
                            ui,
                            "Výsledek zkopíruj před opuštěním místnosti. Po ukončení aplikace se smaže.",
                        );
                    }
                }
            });
        }
        card(ui, |ui| {
            policy(ui, &mut self.preferences.queue, panel.benchmark.running());
            ui.separator();
            let mut save = self.preferences.conserve_vram;
            ui.add_enabled_ui(!panel.benchmark.running(), |ui| {
                let save_memory =
                    settings_ui::switch(ui, &mut save, "Šetřit videopaměť při sdílení");
                settings_ui::control_help(
                    save_memory,
                    "Při úspoře paměti BitWave nepřipravuje druhý enkodér předem.",
                );
            });
            if save != self.preferences.conserve_vram {
                self.preferences.conserve_vram = save;
                crate::metrics::PREPARE_ENCODER.store(!save, std::sync::atomic::Ordering::Relaxed);
            }
            hint(
                ui,
                "U 1440p a 4K může změna kvality chvíli trvat. Při nedostatku paměti se úspora zapne automaticky.",
            );
        });
        card(ui, |ui| panel.benchmark.ui(ui, busy));
        if panel.benchmark.running() {
            hint(
                ui,
                "Měření běží. Minimalizace, skrytí okna nebo začátek hovoru test zastaví.",
            );
        }
        if ui.link("Obsah sdílení a priorita GPU →").clicked() {
            self.guard_settings(settings_nav::Destination::Page(Tab::Sharing, 1, ""));
        }
    }
}
