//! Routes inside the settings dialog. A pending route never implies permission to save.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Destination {
    Close,
    Page(Tab, usize, &'static str),
    Source,
}
use Destination::*;

#[derive(Default)]
pub(super) struct Navigation {
    pub query: String,
    pub section: usize,
    pub focus: Option<&'static str>,
    pub pending: Option<Destination>,
    pub after_auth: Option<Destination>,
    pub confirm_quality: bool,
    pub quality_valid: bool,
    pub confirm_storage: bool,
    pub sample_until: Option<Instant>,
    pub notices: Option<Vec<(String, crate::net::history::ambience::Notices)>>,
    pub saved: Option<Instant>,
}

const LINKS: &[(Tab, usize, &str, &str, &str)] = &[
    (
        Tab::Voice,
        0,
        "Mikrofon a sluchátka",
        "zařízení vstup výstup hlasitost citlivost zvuk ikona reproduktory baterie Bluetooth USB",
        "",
    ),
    (
        Tab::Voice,
        0,
        "Automaticky přepínat na sluchátka",
        "připojení odpojení zařízení automatické přepínání mikrofon poslech",
        "Automaticky přepínat na sluchátka",
    ),
    (
        Tab::Voice,
        0,
        "Test mikrofonu",
        "nahrávka přehrát kontrola zvuk",
        "Test mikrofonu",
    ),
    (
        Tab::Voice,
        0,
        "Potlačení ruchu",
        "filtrace ozvěna šum RNNoise mikrofon",
        "Potlačení ruchu",
    ),
    (
        Tab::Voice,
        0,
        "Hlasy účastníků",
        "prostorový zvuk hlasitost vyrovnání",
        "Hlasy účastníků",
    ),
    (
        Tab::Voice,
        1,
        "Zvukové pozadí",
        "ambient drift déšť zvuk atmosféra",
        "",
    ),
    (
        Tab::Sharing,
        0,
        "Základní nastavení sdílení",
        "kvalita obrazu profil rozlišení monitor okno fps filtr hlasitost mono zvuk nahrávání MKV MP4",
        "",
    ),
    (
        Tab::Sharing,
        2,
        "Pokročilé nastavení obrazu",
        "sdílení kvalita bitrate datový tok barvy HDR AV1 H.264 H.265 VP8 VP9 enkodér encoder kodek GPU CPU D3D12VA NVENC AMF QSV",
        "",
    ),
    (
        Tab::Sharing,
        0,
        "Obraz v obraze",
        "pip minimalizace",
        "Obraz v obraze při minimalizaci",
    ),
    (
        Tab::Sharing,
        1,
        "Profil a přetížení GPU",
        "obsah sdílení hry práce filmy komprese priorita plynulost",
        "",
    ),
    (
        Tab::Chat,
        0,
        "Psaní a odesílání",
        "enter odstavce editor rozepsané zprávy koncepty",
        "",
    ),
    (
        Tab::Chat,
        1,
        "Potvrzení zpráv",
        "odeslání doručení přečtení soukromí",
        "",
    ),
    (
        Tab::Chat,
        2,
        "Pravopis a našeptávač",
        "slovník doplňování překlepy čeština diakritika zkratky",
        "",
    ),
    (
        Tab::Chat,
        3,
        "Formátování a vkládání",
        "markdown tabulky mezery odsazení kód schránka kopírování zvýraznění syntaxe živý náhled formátování výběr textu lišta dlouhé zprávy",
        "",
    ),
    (Tab::Chat, 4, "Diagnostika chatu", "problikávání výkon", ""),
    (
        Tab::Notifications,
        0,
        "Oznámení a náhledy zpráv",
        "windows toast upozornění obsah text soukromí odznak ikona výjimky zmínky",
        "",
    ),
    (
        Tab::Notifications,
        0,
        "Výjimky v místnostech",
        "výjimka náhledy soukromí přepsání",
        "Výjimky v místnostech",
    ),
    (
        Tab::Notifications,
        1,
        "Zvuky oznámení",
        "vyzvánění příchod hlasitost hovor odchod zprávy tón příchozí zprávy",
        "",
    ),
    (
        Tab::Shortcuts,
        0,
        "Klávesové zkratky",
        "push to talk ptt klávesy ztlumit rychlé ovládání vyhledávání příkazy historie navigace vyhledat místnost ctrl+k ctrl+f alt ← → /",
        "",
    ),
    (Tab::Identity, 0, "Moje identita", "veřejný klíč otisk", ""),
    (Tab::Identity, 1, "Ověřit propojení", "důkazy podpisy", ""),
    (
        Tab::Identity,
        2,
        "Kontakty a zařízení",
        "spravovat zařízení odvolat ověření",
        "",
    ),
    (
        Tab::Identity,
        3,
        "Podepsaná historie",
        "merkle dag konflikty",
        "",
    ),
    (
        Tab::Identity,
        4,
        "Záloha a obnova identity",
        "obnovit export heslo podpisové klíče Ed25519 ML-DSA-65",
        "",
    ),
    (
        Tab::Security,
        0,
        "Zámek aplikace",
        "zabezpečení Windows Hello soukromí profil ochrana",
        "",
    ),
    (
        Tab::Security,
        0,
        "Soukromí na tomto počítači",
        "schránka časový limit ukončit sdílení",
        "Soukromí na tomto počítači",
    ),
    (
        Tab::Security,
        0,
        "Šifrování identity a historie",
        "tpm obnova kód",
        "Šifrování identity a historie",
    ),
    (
        Tab::General,
        0,
        "Spuštění po přihlášení",
        "aplikace windows po startu automaticky tray hlavní panel rychlé akce",
        "",
    ),
    (
        Tab::General,
        0,
        "Automatický stav",
        "přítomnost online pryč nečinnost windows afk dostupnost",
        "Automatický stav",
    ),
    (
        Tab::Network,
        0,
        "Síť a připojení",
        "uzly tcp dht porty udp stun relay záložní",
        "",
    ),
    (
        Tab::Storage,
        0,
        "Využití úložiště",
        "disk statistiky historie místo",
        "",
    ),
    (
        Tab::Storage,
        0,
        "Přenos souborů",
        "sdílet bloky upload",
        "Přenos souborů",
    ),
    (
        Tab::Storage,
        0,
        "Mezipaměť GIFů",
        "giphy vymazat cache",
        "GIFy z GIPHY",
    ),
    (
        Tab::Storage,
        0,
        "Přijaté přílohy",
        "limit úklid uvolnit dobu uchování",
        "Přijaté přílohy",
    ),
    (
        Tab::Storage,
        0,
        "Komprese podpisů",
        "kompakce experimentální merkle",
        "Autorské podpisy",
    ),
    (
        Tab::Updates,
        0,
        "Aktualizace",
        "verze vyhledat automatické instalace",
        "",
    ),
    (
        Tab::Look,
        0,
        "Motiv a písmo",
        "vzhled barva zvýraznění záře animace pohyb acrylic",
        "",
    ),
    (
        Tab::Look,
        0,
        "Písmo a řádkování",
        "font velikost písma avatar rozestupy",
        "Písmo",
    ),
    (
        Tab::Look,
        1,
        "Navigace a seznam členů",
        "okno navrchu titulková lišta panely statistiky přenosu sdílení fps",
        "",
    ),
    (
        Tab::Look,
        2,
        "Vzhled chatu",
        "pozadí bubliny vzor barva zvýraznění",
        "",
    ),
    (
        Tab::Performance,
        0,
        "Výkon videa",
        "gpu šetřit videopaměť enkodér fronta latence av1 vram měření test 4k benchmark",
        "",
    ),
    (
        Tab::Logging,
        0,
        "Místní protokoly",
        "diagnostika BitWave.log události spuštění záznamy živý výpis",
        "",
    ),
    (Tab::Logging, 1, "Nastavení logování", "úroveň diagnostika uchování kategorie protokoly", ""),
    (Tab::Logging, 2, "Úložiště protokolů", "export zip vymazat soubory logy", ""),
];

pub(super) fn fold(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'č' => 'c',
            'ď' => 'd',
            'é' | 'ě' => 'e',
            'í' => 'i',
            'ň' => 'n',
            'ó' => 'o',
            'ř' => 'r',
            'š' => 's',
            'ť' => 't',
            'ú' | 'ů' => 'u',
            'ý' => 'y',
            'ž' => 'z',
            x => x,
        })
        .collect()
}
const SEARCH_HINT: &str = "Hledat v nastavení";

pub(super) fn submit_search(ui: &Ui) -> bool {
    let id = ui.make_persistent_id(SEARCH_HINT);
    ui.memory(|m| m.has_focus(id)) && ui.input(|i| i.key_pressed(Key::Enter))
}

pub(super) fn search(ui: &mut Ui, query: &str, submit: bool) -> Option<Destination> {
    let q = fold(query);
    let mut go = None;
    let mut count = 0;
    settings_ui::heading(ui, "Výsledky hledání");
    for &(tab, section, label, extra, anchor) in LINKS {
        let title = settings_ui::title(tab);
        let tokens = fold(&format!("{title} {label} {extra}"));
        if q.split_whitespace().all(|word| tokens.contains(word)) {
            let name = format!("{title}   ›   {label}");
            if search_result(
                ui,
                &name,
                settings_ui::page_icon(tab),
                None,
                count == 0 && submit,
            ) {
                go = Some(Page(tab, section, anchor));
            }
            count += 1;
        }
    }
    if count == 0 {
        no_results(ui);
    }
    go
}

pub(super) fn no_results(ui: &mut Ui) {
    ui.label("Žádná shoda. Zkus kratší výraz, třeba mikrofon nebo FPS.");
}

pub(super) fn search_result(
    ui: &mut Ui,
    name: &str,
    glyph: Icon,
    scope: Option<&str>,
    submit: bool,
) -> bool {
    let (r, selected) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::click());
    let selected = selected.on_hover_cursor(CursorIcon::PointingHand);
    selected.widget_info(|| {
        let label = scope.map_or_else(|| name.to_owned(), |scope| format!("{name} · {scope}"));
        WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label)
    });
    let c = swatch();
    let hot = selected.hovered() || selected.has_focus() || selected.is_pointer_button_down_on();
    let p = ui.painter();
    let (fill, edge) = controls::interaction(&selected, c.panel, Color32::TRANSPARENT);
    panel(p, r, 8, fill, edge);
    controls::reveal(p, &selected, r);
    if selected.gained_focus() {
        selected.scroll_to_me(None);
    }
    icon(p, r.left_center() + vec2(21., 0.), glyph, c.accent);
    let mut label = r.shrink2(vec2(42., 0.));
    if let Some(scope) = scope {
        let split = label.right() - 150.;
        fit_text(p, label.with_min_x(split), scope, 13., c.sub);
        label.max.x = split - 8.;
    }
    fit_text(p, label, name, 15., c.text);
    icon(
        p,
        r.right_center() - vec2(21., 0.),
        Icon::Arrow,
        if hot { c.accent } else { c.sub },
    );
    ui.is_enabled() && (selected.clicked() || submit)
}

pub(super) fn search_input(ui: &mut Ui, bounds: Rect, query: &mut String) {
    if ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F)) {
        let id = ui.make_persistent_id(SEARCH_HINT);
        ui.memory_mut(|m| m.request_focus(id));
    }
    search_field(ui, bounds, query, SEARCH_HINT, 64, Some("Ctrl + F"));
}
pub(super) fn sections(tab: Tab) -> &'static [(&'static str, Icon)] {
    match tab {
        Tab::Logging => &[("Události", Icon::History), ("Nastavení", Icon::Settings), ("Úložiště", Icon::Storage)],
        Tab::Chat => &[
            ("Psaní", Icon::Edit),
            ("Potvrzení", Icon::Check),
            ("Pravopis", Icon::Spelling),
            ("Formátování", Icon::Format),
            ("Diagnostika", Icon::Performance),
        ],
        Tab::Notifications => &[("Upozornění", Icon::Bell), ("Zvuky", Icon::Speaker)],
        Tab::Voice => &[("Hovor", Icon::Mic), ("Zvukové pozadí", Icon::Wave)],
        Tab::Sharing => &[
            ("Základní", Icon::Display),
            ("Profil a GPU", Icon::Performance),
            ("Pokročilé", Icon::Settings),
        ],
        _ => &[],
    }
}
pub(super) fn anchor(ui: &Ui, label: &str, rect: Rect) {
    if ui
        .ctx()
        .data(|d| d.get_temp::<&'static str>(Id::new("setting-anchor")))
        == Some(label)
    {
        ui.scroll_to_rect(rect, Some(Align::Center));
    }
}
impl BitWave {
    fn navigate_settings(&mut self, to: Destination) {
        self.preferences.nav.pending = None;
        self.preferences.nav.query.clear();
        match to {
            Close => self.close_tabs(),
            Source => {
                self.close_tabs();
                self.choose_source();
            }
            Page(tab, n, focus) => {
                self.open_tab(tab);
                self.effects.preview = false;
                self.preferences.nav.section = n;
                self.preferences.nav.focus = Some(focus);
                if tab == Tab::Identity {
                    self.identity.select_page(n);
                }
                if tab == Tab::Look {
                    self.preferences.look_page = match n {
                        1 => appearance::Section::Panels,
                        2 => appearance::Section::Chat,
                        _ => appearance::Section::Style,
                    };
                }
            }
        }
    }

    pub(super) fn guard_settings(&mut self, to: Destination) {
        // Shell notifications must not replace a room editor with a live draft.
        if self.preferences.tab == Some(Tab::Room)
            && (self.room_dirty() || self.preferences.editor.confirm.is_some())
        {
            return;
        }
        let nav = &self.preferences.nav;
        if nav.pending.is_some() || nav.after_auth.is_some() {
            return;
        }
        let leaving = !matches!(to, Page(tab,_,_) if self.preferences.tab==Some(tab));
        let confirm = match self.preferences.tab {
            Some(Tab::Security) => self.preferences.protection.changed(),
            Some(Tab::Sharing) => nav.confirm_quality && self.draft_quality != self.quality,
            Some(Tab::Performance) => self.performance.benchmark.running(),
            _ => false,
        };
        if leaving && confirm {
            self.preferences.nav.query.clear();
            self.preferences.nav.pending = Some(to);
        } else {
            self.navigate_settings(to);
        }
    }
    pub(super) fn apply_quality_draft(&mut self) {
        self.with_owner(|a| {
            if let Some(share) = &a.sharing {
                share.configure(a.local.quality(a.draft_quality));
            }
            a.quality = a.draft_quality;
        });
        self.preferences.dirty = true;
        self.flush_media();
    }
    pub(super) fn continue_after_auth(&mut self) {
        if !self.endpoint.pending_screen()
            && let Some(to) = self.preferences.nav.after_auth.take()
        {
            // Cancellation, rejected policy or a disk error leaves the editor open.
            if self.preferences.protection.pending == self.endpoint.policy() {
                self.navigate_settings(to);
            }
        }
    }
    pub(super) fn confirm_navigation(&mut self, ctx: &Context) {
        let Some(to) = self.preferences.nav.pending else {
            return;
        };
        let security = self.preferences.tab == Some(Tab::Security);
        let measurement = self.preferences.tab == Some(Tab::Performance);
        let mut save = false;
        let mut discard = false;
        let mut stay = false;
        let m = window_modal(Id::new("settings-leave"), 22).show(ctx, |ui| {
            settings_ui::control_style(ui);
            ui.set_width(460.);
            ui.heading(if measurement {
                "Zastavit měření?"
            } else {
                "Máš neuložené změny"
            });
            if measurement {
                let elapsed = self.performance.benchmark.progress_seconds();
                ui.label(format!("Změřeno · {} min {} s", elapsed / 60, elapsed % 60));
            }
            ui.label(if measurement {
                "Při odchodu z karty se rozpracovaný test ukončí."
            } else if security {
                "Uložená pravidla zabezpečení zatím platí beze změny."
            } else {
                "Návrh kvality se bez potvrzení nepoužije ani po ukončení přenosu."
            });
            let allowed = if security {
                self.can_save_protection()
            } else {
                self.preferences.nav.quality_valid
            };
            if !measurement && !allowed {
                ui.colored_label(ROSE, "Nejdřív vyřeš upozornění na kartě.");
            }
            ui.horizontal_wrapped(|ui| {
                stay = ui.action_button("Zůstat").clicked();
                if !measurement {
                    save = ui
                        .add_enabled(
                            allowed,
                            controls::secondary(if security {
                                "Uložit a pokračovat"
                            } else {
                                "Použít a pokračovat"
                            }),
                        )
                        .clicked();
                }
                discard = ui
                    .action_button(
                        RichText::new(if measurement {
                            "Zastavit a pokračovat"
                        } else {
                            "Zahodit"
                        })
                        .color(ROSE),
                    )
                    .clicked();
            });
        });
        if save {
            self.preferences.nav.pending = None;
            if security {
                self.preferences.nav.after_auth = Some(to);
                self.request_endpoint_policy(self.preferences.protection.pending);
            } else {
                self.apply_quality_draft();
                if self.preferences.error.is_none() {
                    self.navigate_settings(to);
                }
            }
        } else if discard {
            self.navigate_settings(to);
        } else if stay || m.should_close() {
            self.preferences.nav.pending = None;
        }
    }
}
#[test]
fn search_accepts_unaccented_czech_and_has_valid_destinations() {
    assert_eq!(fold("PŘÍLOHY a síť"), "prilohy a sit");
    for &(tab, section, _, _, _) in LINKS {
        let len = match tab {
            Tab::Look => 3,
            Tab::Identity => 5,
            _ => sections(tab).len().max(1),
        };
        assert!(section < len);
    }
    for (tab, _, _) in settings_ui::PAGES {
        assert!(LINKS.iter().any(|e| e.0 == tab));
    }
}
