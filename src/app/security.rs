use super::*;

impl BitWave {
    pub(super) fn security_indicator(&mut self, ui: &mut Ui, me: Peer, area: Rect) {
        let (ready, total) = self.room.hybrid_links(me);
        let (label, tint) = if total == 0 {
            ("Šifrování povinné".to_owned(), SUB)
        } else if ready == total && self.room.reported_pairs < self.room.other_pairs() {
            (format!("Moje spojení {ready}/{total} · šifrováno"), IRIS)
        } else if ready == total {
            (format!("Šifrováno · {ready}/{total} spojení"), MINT)
        } else {
            (format!("Obnovuji spojení · {ready}/{total}"), ROSE)
        };
        let res = ui.allocate_rect(area, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Zprávy, hovory i obraz vyžadují šifrování. Kliknutím zobrazíš ověření svých spojení i hlášení ostatních členů.");
        let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
        if res.hovered() {
            p.rect_filled(area, 6, FIELD);
        }
        icon(&p, area.left_center() + vec2(10., 0.), Icon::Shield, tint);
        fit_text(&p, area.with_min_x(area.left() + 24.), &label, 13., tint);
        if res.clicked() {
            self.open_tab(Tab::Room);
        }
    }

    pub(super) fn security_details(&self, ui: &mut Ui, me: Peer) {
        let (ready, total) = self.room.hybrid_links(me);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Zabezpečení přenosu").strong().color(TEXT));
            if total == 0 {
                ui.colored_label(SUB, "Čekám na další členy");
            } else if ready == total {
                ui.colored_label(MINT, format!("Ověřeno {ready} z {total} spojení"));
            } else {
                ui.colored_label(
                    ROSE,
                    format!("Obnovuji spojení · ověřeno {ready} z {total}"),
                );
            }
        });
        ui.collapsing("Podrobnosti zabezpečení",|ui|{
        ui.label("Zprávy, přílohy, hlas, obraz i sdílený zvuk chrání ChaCha20-Poly1305. Každé spojení používá vlastní klíče.");
        ui.label("Identita a nové zprávy vyžadují oba podpisy Ed25519 + ML-DSA-65. Otisky porovnáš v nastavení identity.");
        ui.label("TLS 1.3 vyžaduje X25519MLKEM768. Všichni členové potřebují BitWave 0.40.0 nebo novější.");
        for member in self.room.members.values().filter(|m| m.id != me) {
            let path = if member.volunteer {
                "Dobrovolný uzel · TLS + QUIC".to_string()
            } else if let Some(id) = member.via {
                self.room.members.get(&id).map_or_else(
                    || "Hledám prostředníka".to_owned(),
                    |hop| format!("Přes člena {} · QUIC", hop.name),
                )
            } else if self.ticket.starts_with("oz4-") {
                "Síť Iroh · QUIC".to_owned()
            } else {
                "Přímo · QUIC".to_owned()
            };
            ui.horizontal_wrapped(|ui| {
                if member.hybrid {
                    ui.colored_label(MINT, "X25519MLKEM768 · ML-DSA-65");
                } else {
                    ui.colored_label(ROSE, "Čekám na spojení");
                }
                ui.label(RichText::new(&member.name).strong());
                ui.colored_label(SUB, path);
            });
        }
        let pairs = self.room.other_pairs();
        if pairs > 0 {
            ui.colored_label(
                if pairs == self.room.reported_pairs {
                    MINT
                } else {
                    IRIS
                },
                format!(
                    "Spojení mezi ostatními členy · obě strany hlásí PQ u {} z {pairs} dvojic",
                    self.room.reported_pairs
                ),
            );
            ui.small("Tato spojení nemůže tvé zařízení přímo ověřit. Platí jen čerstvá hlášení obou stran.");
        }
        ui.small("Starší zprávy si zachovávají původní podpis Ed25519. Ověření klíčů nepotvrzuje skutečné jméno člověka.");
        });
    }
}
