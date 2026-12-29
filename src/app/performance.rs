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
}

fn profiles(ui: &mut Ui, current: &mut Profile, priority: &mut Priority, busy: bool) {
    let before = (*current, *priority);
    heading(ui, "Obsah sdílení");
    ui.add_enabled_ui(!busy,|ui|{
        ui.horizontal_wrapped(|ui|{
            for (p,name) in Profile::ALL.into_iter().zip(["Auto","Desktop","Gaming","Cinema","Economy"]){
                ui.selectable_value(current,p,name);
            }
        });
        hint(ui,match current {
            Profile::Auto=>"Přizpůsobí kompresi podle aktuálního pohybu a datového toku.",
            Profile::Desktop=>"Čitelný text a jemné hrany při práci s okny a dokumenty.",
            Profile::Gaming=>"Rychlá odezva při pohybu. Vhodné při hraní her.",
            Profile::Cinema=>"Plynulé změny kvality při přehrávání videa.",
            Profile::Economy=>"Úspornější přenos a méně časté aktualizace náhledu.",
        });
        ui.separator();
        heading(ui,"Při dlouhodobém přetížení");
        ui.horizontal_wrapped(|ui|{
            for (p,name) in Priority::ALL.into_iter().zip(["Pevná kvalita","Plynulost","Rozlišení"]){
                ui.selectable_value(priority,p,name);
            }
        });
        hint(ui,match priority {
            Priority::Fixed=>"Zachová dohodnuté rozlišení a FPS. Přizpůsobení datového toku síti se nastavuje zvlášť.",
            Priority::Smooth=>"Nejdřív sníží rozlišení až k 1080p. Po ustálení obnoví kvalitu po krocích.",
            Priority::Resolution=>"Zachová dohodnuté rozlišení a dočasně sníží FPS.",
        });
    });
    if (*current, *priority) != before {
        current.configure(*priority);
    }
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
                ui.selectable_value(current, mode, title);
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
            reads,
            encoders,
            changes,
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
            read,
            upload,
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
            ui.label(format!("Vytvořené kodéry {encoders}   ·   Změny QP za běhu {changes}"));
            ui.label(format!("Uvolnění a zmenšení bufferů {shrinks}   ·   Dodatečná čtení AV1 {reads}"));
            ui.label(format!("Snímky při nedostatku paměti {limited}   ·   Plná fronta {full}×"));
            ui.label(format!("Dokončení GPU {callbacks}   ·   Blokující čekání {waits}×"));
            hint(ui,&format!("Poslední měření v µs   ·   Převod {pack}   ·   Čtení AV1 {read}   ·   Nahrání {upload}   ·   Zobrazení {display}   ·   Náhled {preview}   ·   HDR {hdr}"));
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
        if let Some((qp, activity)) = s.content {
            ui.colored_label(
                swatch().accent,
                format!(
                    "{activity}   ·   QP {qp}   ·   Cíl {:.1} Mb/s",
                    m.target as f64 / 1000.
                ),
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
        ui.label(format!(
            "Vynecháno ve frontách odesílání {}×",
            s.count(Stage::NetworkDrop)
        ));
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
                panel.report = m.report();
            }
        }
        ui.ctx().request_repaint_after(refresh);
        card(ui, |ui| panel.hardware(ui));
        if let Some((_, mine)) = selected {
            card(ui, |ui| panel.stream(ui, mine));
        }
        card(ui, |ui| {
            policy(ui, &mut self.preferences.queue, panel.benchmark.running())
        });
        card(ui, |ui| {
            profiles(
                ui,
                &mut self.preferences.profile,
                &mut self.preferences.priority,
                panel.benchmark.running(),
            )
        });
        card(ui, |ui| panel.benchmark.ui(ui, busy));
    }
}
