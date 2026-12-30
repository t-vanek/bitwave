use super::*;
use crate::net::volunteer::Service;

#[derive(Default)]
pub(super) struct Nodes {
    pub enabled: bool,
    pub tcp: String,
    pub options: crate::net::autonet::Options,
    pub seed: Option<mainline::Dht>,
    pub seed_error: Option<String>,
    pub monitor: Option<crate::net::autonet::Monitor>,
    pub status: String,
    pub service: Option<Service>,
}

impl Nodes {
    pub fn fallback(&self) -> crate::net::volunteer::Fallback {
        if self.enabled && !self.tcp.trim().is_empty() {
            crate::net::volunteer::Fallback::Tcp(self.tcp.trim().to_owned())
        } else {
            self.enabled.into()
        }
    }
    pub fn discover(&self) -> bool {
        self.enabled && self.tcp.trim().is_empty()
    }
}
impl BitWave {
    pub(super) fn node_options(&mut self, ui: &mut Ui) {
        use settings_ui::{card, heading, hint, switch};
        let connected = self.any_session();
        card(ui, |ui| {
            heading(ui, "Stav připojení");
            let monitor = self
                .nodes
                .monitor
                .get_or_insert_with(crate::net::autonet::Monitor::start);
            ui.colored_label(swatch().accent, monitor.summary());
            ui.ctx().request_repaint_after(Duration::from_secs(2));
            if self.ticket.starts_with("oz5-") {
                let peers = self.room.members.values().filter(|m| Some(m.id) != self.me);
                let mut direct = 0;
                let mut member = 0;
                let mut volunteer = 0;
                for peer in peers {
                    if peer.volunteer {
                        volunteer += 1;
                    } else if peer.via.is_some() {
                        member += 1;
                    } else {
                        direct += 1;
                    }
                }
                ui.label(format!("Přímo   {direct}     ·     Přes člena   {member}     ·     Přes dobrovolný uzel   {volunteer}"));
                ui.collapsing("Podrobnosti připojení",|ui|{
            for line in [&self.find.dht_status, &self.find.nat_status] {
                if !line.is_empty() {
                    ui.label(line);
                }
            }
            if let Some(session) = &self.session {
                let mapping = session.metrics.mapping.lock().unwrap().clone();
                if !mapping.is_empty() {
                    ui.label(mapping);
                }
                let rows = session.metrics.topology.lock().unwrap().clone();
                if !rows.is_empty() {
                    ui.collapsing("Topologie spojení",|ui|{
                        ui.label("Cesty z tohoto zařízení · RTT, ztráty a odhad odesílání za poslední interval");
                        for row in rows{
                            let Some(member)=self.room.members.get(&row.id) else{continue};
                            let via=if member.volunteer{
                                row.tcp.map_or_else(||"DHT · dvojice".into(),|n|if self.nodes.discover(){format!("Auto · TCP {n}")}else{format!("TCP {n}")})
                            }else if let Some(hop)=member.via.and_then(|id|self.room.members.get(&id)){
                                format!("přes {}",hop.name)
                            }else{"přímo".to_string()};
                            ui.colored_label(swatch().accent,format!("Já → {via} → {}",member.name));
                            let remote=row.remote.map_or_else(||"—".into(),|n|format!("{:.2} Mb/s",n as f32/1000.));
                            ui.label(format!("{} ms · {:.1} % · odesílám {:.2} Mb/s · člen celkem {remote}",row.ms,row.loss,row.upload as f32/1000.));
                        }
                    });
                }
            }
            });
                if self.nodes.enabled
                    && (self.nodes.discover() || direct + member + volunteer == 0)
                    && !self.nodes.status.is_empty()
                {
                    ui.label(&self.nodes.status);
                }
            } else if !connected {
                ui.label("Po vstupu do místnosti BitWave automaticky vyhledá ostatní členy.");
            } else {
                ui.label("Používám nastavení připojení podle pozvánky.");
            }
            if crate::net::autonet::network_env("STUN")
                .is_ok_and(|s| s.is_empty() || s.eq_ignore_ascii_case("off"))
            {
                ui.label("STUN je vypnutý v nastavení prostředí.");
            }
            if crate::net::autonet::network_env_os("UDP_PORT").is_some()
                || crate::net::autonet::network_env_os("PUBLIC_ADDR").is_some()
            {
                ui.label("Ruční nastavení UDP portu nebo veřejné adresy má přednost.");
            }
        });
        card(ui, |ui| {
            if ui
                .add_enabled_ui(!connected, |ui| {
                    switch(
                        ui,
                        &mut self.nodes.enabled,
                        "Povolit záložní spojení přes dobrovolný uzel",
                    )
                })
                .inner
                .changed()
            {
                self.find.browser = None;
            }
            hint(
                ui,
                "Pomůže, když přímé spojení nefunguje. Až tři uzly mohou vidět tvoji IP adresu, dočasné identifikátory, čas a objem provozu i při přímém spojení.",
            );
            if connected {
                ui.label("Nastavení připojení můžeš změnit po opuštění všech místností.");
            }
            if self.nodes.discover() {
                ui.colored_label(swatch().accent, "Automatický výběr uzlů");
                hint(
                    ui,
                    "Bez UDP potřebuješ pozvánku s dostupným TCP uzlem nebo uložený kontakt. Uložené kontakty platí sedm dní.",
                );
                if let Some(s) = &self.session {
                    let count = s.public_relays();
                    if count == 0 {
                        ui.label("Pro členy bez UDP zkopíruj pozvánku až po připojení k uzlu.");
                    } else {
                        ui.colored_label(
                            swatch().accent,
                            format!("Veřejné TCP uzly v pozvánce · {count}"),
                        );
                    }
                }
            }
            let manual = !self.nodes.tcp.trim().is_empty();
            if manual {
                if !crate::net::volunteer::valid_target(&self.nodes.tcp) {
                    ui.colored_label(ROSE, "Zkontroluj adresy a porty TCP uzlů.");
                } else if self.nodes.enabled {
                    ui.colored_label(swatch().accent, "Používáš pouze vlastní uzly");
                } else {
                    hint(ui, "Pro použití zadaných uzlů povol záložní spojení.");
                }
            }
            CollapsingHeader::new("Vlastní TCP uzly").default_open(manual).show(ui,|ui|{
            hint(ui,"Zadejte všichni stejné adresy oddělené čárkou. Nejvýše tři IPv4 adresy nebo domény s volitelným portem. Výchozí port je 42541.");
            if ui.add_enabled(!connected, TextBox::new(&mut self.nodes.tcp, 780).hint("Prázdné pole · automatický výběr")).changed(){self.find.browser=None;}
        });
        });
        card(ui, |ui| {
            heading(ui, "Pokročilé možnosti");
            ui.collapsing("STUN, vstupní uzly DHT a mapování portu",|ui|{
            use crate::net::autonet;
            let opts=&mut self.nodes.options;
            ui.label("STUN · až 4 adresy host:port oddělené čárkou. Prázdné pole zkusí Cloudflare a při výpadku Google. Pro vypnutí zadej off.");
            let enabled=!connected;
            if connected {hint(ui,"Pro změnu síťových parametrů nejprve opusť všechny připojené místnosti.");}
            if ui.add_enabled(enabled, TextBox::new(&mut opts.stun, 1040)).changed(){self.find.browser=None;}
            if !opts.stun.trim().is_empty() && autonet::stun(&opts.stun).is_err(){ui.colored_label(ROSE,"Neplatný seznam. STUN nebude k dispozici.");}
            ui.label("Vstupní uzly DHT · až 8 adres IPv4:port oddělených čárkou. Prázdné pole ponechá veřejné výchozí uzly.");
            if ui.add_enabled(enabled, TextBox::new(&mut opts.bootstrap, 200)).changed(){self.find.browser=None;}
            if autonet::bootstrap(&opts.bootstrap).is_err(){ui.colored_label(ROSE,"Neplatné kontakty. DHT nebude k dispozici.");}
            ui.label("Nastavení STUN a vstupních uzlů DHT v proměnných prostředí má přednost. Změny platí po zavření nastavení pro nové připojení.");
            ui.add_enabled_ui(enabled, |ui| switch(ui, &mut opts.mapping,"Povolit dočasné mapování UDP portu přes PCP / NAT-PMP"));
            ui.label("Router může zpřístupnit UDP port místnosti z internetu. Týká se jen přímého spojení, pravidla firewallu se nemění.");
        });
            ui.collapsing("Provoz vstupního uzlu DHT",|ui|{
            ui.label("Uzel odpovídá na veřejné požadavky Mainline na UDP 42542 a používá výše zadané kontakty. Spouští se jen ručně.");
            if self.nodes.seed.is_some(){
                if ui.action_button("Zastavit uzel DHT").clicked(){self.nodes.seed=None;}
            }else if ui.action_button("Spustit vstupní uzel DHT").clicked(){
                match crate::net::autonet::start_seed(&self.nodes.options.bootstrap){
                    Ok(seed)=>{self.nodes.seed=Some(seed);self.nodes.seed_error=None;}
                    Err(e)=>self.nodes.seed_error=Some(e.to_string()),
                }
            }
            if let Some(error)=&self.nodes.seed_error{ui.colored_label(ROSE,error);}
        });
            let running = self.nodes.service.as_ref().is_some_and(Service::active);
            if running {
                ui.colored_label(swatch().accent, "Tvůj TCP uzel je spuštěný");
            }
            ui.collapsing("Provoz vlastního TCP uzlu",|ui|{
        ui.label("Uzel musí být dostupný na TCP 42541. Pro soukromé použití předej adresu členům. Zveřejnění v DHT nabídne uzel ostatním i pro skupinové spojení.");
        ui.label("Sdílený limit je 32 Mb/s. Skupinový uzel propojuje členy místnosti podle dostupné kapacity uzlu. Starší režim podporuje dvě dvojice. Uzel běží i po opuštění místnosti až do zastavení nebo ukončení aplikace.");
        ui.add_space(8.);
        if let Some(service) = &self.nodes.service {
            ui.label(service.status());
            if ui
                .action_button(if service.active() {
                    "Zastavit uzel"
                } else {
                    "Zavřít hlášení"
                })
                .clicked()
            {
                self.nodes.service = None;
            }
        } else if ui.action_button("Spustit TCP uzel bez zveřejnění v DHT").clicked() {
            self.nodes.service = Some(Service::start(false));
        } else if ui.action_button("Zveřejnit adresu a spustit uzel").clicked() {
            self.nodes.service = Some(Service::start(true));
        }
        });
        });
    }
}
