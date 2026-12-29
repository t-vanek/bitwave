use crate::{
    VERSION, comparison, features,
    icons::{icon, sprite},
    preview, release,
};
use maud::{DOCTYPE, Markup, html};
use std::{fs, io, path::Path};

pub struct Downloads {
    installer: &'static str,
    installer_size: u64,
    portable_size: u64,
}

impl Downloads {
    pub fn read(dir: &Path, sites: bool) -> io::Result<Self> {
        let installer = if sites {
            release::PACKED_INSTALLER
        } else {
            release::INSTALLER
        };
        Ok(Self {
            installer,
            installer_size: fs::metadata(dir.join(installer))?.len(),
            portable_size: fs::metadata(dir.join(release::PORTABLE))?.len(),
        })
    }
}

pub fn render(files: &Downloads) -> Markup {
    html! {
        (DOCTYPE)
        html lang="cs" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="theme-color" content="#070c18";
                title { "BitWave – Soukromé hovory a soubory až do 100 GiB" }
                meta name="description" content="Chat, hovory a sdílení obrazovky až pro 10 lidí ve Windows 11. Bez registrace a vlastního serveru. Porovnej BitWave s Discordem, TeamSpeakem, Signalem a Zoomem.";
                link rel="icon" href="assets/BitWave.ico";
                link rel="preload" href="assets/aurora.webp" as="image";
                link rel="stylesheet" href="style.css";
            }
            body #uvod {
                (sprite())
                a.skip href="#obsah" { "Přeskočit na obsah" }
                .sky aria-hidden="true" {}
                (header())
                main #obsah {
                    (intro())
                    (preview::room())
                    (features::benefits())
                    (features::sharing())
                    (comparison::render())
                    (features::release_notes())
                    (guide())
                    (faq())
                    (downloads(files))
                }
                footer.wrap {
                    (brand())
                    a href="#uvod" { "Zpět nahoru" }
                }
                (preview::viewer())
            }
        }
    }
}

fn brand() -> Markup {
    html! { a.brand href="#uvod" aria-label="BitWave, úvod" { (icon("logo")) "BitWave" } }
}

fn header() -> Markup {
    let links = html! {
        a href="#funkce" { "Funkce" }
        a href="#vyhody" { "Výhody" }
        a href="#srovnani" { "Srovnání" }
        a href="#jak-zacit" { "Jak začít" }
        a href="#dotazy" { "Časté dotazy" }
    };
    html! {
        header.wrap.topbar {
            (brand())
            nav.desktop aria-label="Hlavní navigace" { (links) }
            a.button.glass.small href="#stahnout" { (icon("download")) "Stáhnout" }
            button.menu aria-label="Otevřít navigaci" aria-controls="nav" popovertarget="close-nav" {
                (icon("menu"))
            }
            // A link is outside the popover, so activating it dismisses the menu.
            button.menu #close-nav popover="auto" autofocus popovertarget="close-nav" popovertargetaction="hide"
                aria-label="Zavřít navigaci" { (icon("close")) }
            nav #nav aria-label="Hlavní navigace" { (links) }
        }
    }
}

fn intro() -> Markup {
    html! {
        section.intro aria-labelledby="headline" {
            h1 #headline { "Spolu na jedné " span { "vlně." } }
            p {
                "Soukromý chat a hovory až pro 10 lidí bez registrace."
                br; " Sdílej obrazovku i soubory až do " a href="#soubory" { "100 GiB" } "."
            }
            .actions {
                a.button.primary href="#stahnout" { (icon("windows")) "Stáhnout pro Windows" }
                a.button.glass href="#srovnani" { (icon("compare")) "Porovnat aplikace" }
            }
            .spec {
                "Windows 11 24H2+ " span { "·" } " x64 " span { "·" }
                a href="#novinky" { "Novinky ve verzi " (VERSION) }
                .print-version { "BitWave " (VERSION) " · Instalace bez práv správce" }
            }
        }
    }
}

fn guide() -> Markup {
    html! {
        section.content.steps #jak-zacit {
            h2 { "Jak začít" }
            ol {
                li {
                    (icon("plus"))
                    h3 { "Vytvoř místnost" }
                    p { "Na obrazovce Domů vyber " b { "Vytvořit místnost" } ". Zvol si přezdívku, pojmenuj místnost a potvrď vytvoření." }
                }
                li {
                    (icon("copy"))
                    h3 { "Pozvi přátele" }
                    p { "Přes " b { "Pozvat přátele" } " zkopíruj kód. Přátelé ho vloží přes " b { "Mám pozvánku" } ". Případné heslo jim pošli zvlášť." }
                }
                li {
                    (icon("headset"))
                    h3 { "Připoj se k hovoru" }
                    p { "Zvol " b { "Připojit k hovoru" } ". Ostatní hned uslyšíš. Mikrofon máš zpočátku ztlumený, zapneš ho ve spodní liště." }
                }
            }
        }
    }
}

fn faq() -> Markup {
    let questions = [
        (
            "Potřebuji účet nebo vlastní server?",
            html! {
                "Ne. Stačí si zvolit přezdívku. BitWave vytvoří identitu na tvém počítači a propojí tě s ostatními. Žádný server nemusíš spravovat."
            },
        ),
        (
            "Co potřebuji ke sdílení obrazovky?",
            html! {
                "Grafika vysílajícího musí umět hardwarově kódovat AV1 přes Direct3D 12 a grafika diváka ho musí umět dekódovat. Podporu ověříš v instalátoru přes " b { "Podrobnosti → Technické informace" } ". Bez dekodéru můžeš dál psát a mluvit."
            },
        ),
        (
            "Můžu sledovat sdílení při práci v jiném okně?",
            html! {
                "Ano. Vedle volby Celá obrazovka vyber " b { "Obraz v obraze" } ". Plovoucí okno můžeš posouvat a měnit jeho velikost. Zůstane vidět i po minimalizaci BitWave. Dvojklikem se vrátíš do místnosti."
            },
        ),
        (
            "Kde najdu starší zprávu nebo soubor?",
            html! {
                "Stiskni " kbd { "Ctrl + K" } " a zadej název místnosti, přezdívku nebo část zprávy. V otevřené místnosti můžeš prohledat i dostupnou historii. Přes ikonu složky v záhlaví najdeš sdílené soubory a frontu stahování."
            },
        ),
        (
            "Musím při posílání souboru zůstat online?",
            html! {
                "Ano, pokud soubor posíláš soukromě, zvolíš " b { "Do přesunutí" } " nebo má místnost zapnuté " b { "Jen zprávy od připojení" } ". V místnosti se sdílenou historií můžou soubor s časovým limitem poskytovat i ostatní, pokud mají dohromady všechny potřebné části. Pro nové nabídky potřebují obě strany verzi 0.74.0 nebo novější."
            },
        ),
        (
            "Jak se liší veřejná místnost od soukromé?",
            html! {
                "Soukromá místnost vyžaduje pozvánku. Veřejnou může kdokoli najít a připojit se, pokud je v ní místo. Noví členové běžně uvidí i dostupnou historii. Při založení ji můžeš omezit volbou " b { "Jen zprávy od připojení" } "."
            },
        ),
        (
            "Co chrání šifrování a kdo vidí moji IP adresu?",
            html! {
                "Šifrování chrání obsah při přenosu. Kvůli spojení mezi účastníky mohou další členové vidět tvoji IP adresu. Pro místní identitu a historii můžeš zapnout i ochranu pomocí TPM 2.0 a Windows Hello."
            },
        ),
        (
            "Můžu být ve více místnostech najednou?",
            html! {
                "Ano, místnosti přepínáš v levém panelu. Hovor a sdílení obrazovky běží vždy v jedné místnosti a při přechodu do jiného chatu pokračují."
            },
        ),
        (
            "Na kterých zařízeních BitWave funguje?",
            html! {
                "BitWave vyžaduje počítač s procesorem x64 a Windows 11 ve verzi 24H2 (sestavení 26100) nebo novější. Verzi systému zjistíš v nabídce " b { "Nastavení → Systém → O systému" } "."
            },
        ),
        (
            "Jak přejdu ze starší verze?",
            html! {
                "Zálohuj profil. Verze před 0.85.0 ukonči ručně i u hodin ve Windows. Spusť " b { (release::INSTALLER) } " a vyber stávající složku a stejný typ instalace. U verze 0.67.0 nebo starší nejdřív vypni automatické spouštění a odinstaluj program se zachováním profilu. Přenosný ZIP rozbal do prázdné složky."
            },
        ),
        (
            "Co zůstane po odinstalaci?",
            html! {
                "V instalátoru otevři " b { "Odinstalovat…" } ", zkontroluj verzi a složku a potvrď odebrání. Identita, klíče, nastavení, historie i vlastní soubory zůstanou v počítači. Přenosné kopie instalátor neodebírá."
            },
        ),
    ];
    html! {
        section.content.faq #dotazy {
            h2 { "Časté dotazy" }
            div {
                @for (question, answer) in questions {
                    details { summary { (question) } p { (answer) } }
                }
            }
        }
    }
}

fn size_mb(bytes: u64) -> String {
    let tenths = (bytes + 50_000) / 100_000;
    if tenths.is_multiple_of(10) {
        format!("{} MB", tenths / 10)
    } else {
        format!("{},{} MB", tenths / 10, tenths % 10)
    }
}

fn downloads(files: &Downloads) -> Markup {
    let packed = files.installer == release::PACKED_INSTALLER;
    html! {
        section.download #stahnout aria-labelledby="download-title" {
            h2 #download-title { "Stáhnout BitWave" }
            p { "Verze " (VERSION) " pro Windows 11 24H2 a novější (x64) · Bez práv správce" }
            .actions {
                a.button.primary href={ "downloads/" (files.installer) } download {
                    (icon("windows")) "Instalátor "
                    small { (if packed { "ZIP" } else { "EXE" }) " · " (size_mb(files.installer_size)) }
                }
                a.button.glass href={ "downloads/" (release::PORTABLE) } download {
                    (icon("download")) "Přenosná verze " small { "ZIP · " (size_mb(files.portable_size)) }
                }
            }
            p.hint {
                @if packed {
                    "Instalační ZIP rozbal a spusť " b { (release::INSTALLER) } ". "
                }
                "Přenosný ZIP rozbal do prázdné složky a spusť " b { "BitWave.exe" } " z hlavní složky. Profil zůstává u tvého účtu Windows."
            }
            p.notice {
                "Toto sestavení nemá podpis Windows Authenticode. "
                a href="downloads/SHA256SUMS.txt" { "Kontrolní součty SHA-256" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_builds_have_working_download_metadata() {
        for (installer, kind) in [
            (release::INSTALLER, "EXE"),
            (release::PACKED_INSTALLER, "ZIP"),
        ] {
            let markup = downloads(&Downloads {
                installer,
                installer_size: 34_237_989,
                portable_size: 26_601_791,
            })
            .into_string();
            assert!(markup.contains(&format!("downloads/{installer}")));
            assert!(markup.contains(&format!("{kind} · 34,2 MB")));
            assert!(markup.contains(&format!("downloads/{}", release::PORTABLE)));
            assert!(markup.contains("ZIP · 26,6 MB"));
            assert!(markup.contains("downloads/SHA256SUMS.txt"));
            assert!(markup.contains(VERSION));
        }
    }

    #[test]
    fn release_link_leads_to_current_installer_notes() {
        let markup = features::release_notes().into_string();
        assert!(intro().into_string().contains("href=\"#novinky\""));
        assert!(markup.contains("id=\"novinky\""));
        assert!(markup.contains(&format!("Co je nového v BitWave {VERSION}")));
        assert!(markup.contains("href=\"#stahnout\""));
        assert!(
            std::path::Path::new(crate::ROOT)
                .join("assets/instalator.png")
                .is_file()
        );
    }

    #[test]
    fn each_theme_changes_the_preview_palette() {
        let markup = preview::room().into_string();
        let css = crate::styles::stylesheet();
        assert_eq!(markup.matches("<option ").count(), preview::THEMES.len());
        for (name, base, panel, accent) in preview::THEMES {
            assert!(markup.contains(&format!("<option value=\"{name}\">{name}</option>")));
            assert!(css.contains(&format!(
                ".app:has(option[value=\"{name}\"]:checked){{--base:{base};--panel:{panel};--mint:{accent}}}"
            )));
        }
    }

    #[test]
    fn every_comparison_has_a_control_four_criteria_and_sources() {
        let markup = comparison::render().into_string();
        let css = crate::styles::stylesheet();
        assert_eq!(markup.matches(" checked").count(), 1);
        assert_eq!(
            markup.matches("<table ").count(),
            comparison::PRODUCTS.len()
        );
        assert_eq!(
            markup.matches("scope=\"row\"").count(),
            4 * comparison::PRODUCTS.len()
        );
        assert_eq!(
            markup.matches("href=\"https://").count(),
            3 * comparison::PRODUCTS.len()
        );
        for product in comparison::PRODUCTS {
            let id = product.id;
            assert!(markup.contains(&format!("name=\"produkt\" value=\"{id}\"")));
            assert!(markup.contains(&format!("aria-controls=\"proti-{id}\"")));
            assert_eq!(markup.matches(&format!("id=\"proti-{id}\"")).count(), 1);
            assert!(markup.contains(&format!("data-product=\"{id}\"")));
            assert!(css.contains(&format!("input[value={id}]:checked)) [data-product={id}]")));
        }
    }

    #[test]
    fn every_expiry_has_an_outcome_and_the_default_is_one_day() {
        let markup = features::sharing().into_string();
        let css = crate::styles::stylesheet();
        assert_eq!(markup.matches(" checked").count(), 1);
        assert!(markup.contains("aria-controls=\"platnost-h24\" checked"));
        for expiry in features::EXPIRY {
            let id = expiry.id;
            assert!(markup.contains(&format!("name=\"platnost\" value=\"{id}\"")));
            assert!(markup.contains(&format!("aria-controls=\"platnost-{id}\"")));
            assert_eq!(markup.matches(&format!("id=\"platnost-{id}\"")).count(), 1);
            assert!(markup.contains(&format!("data-expiry=\"{id}\"")));
            assert!(css.contains(&format!("input[value={id}]:checked)) [data-expiry={id}]")));
        }
    }

    #[test]
    fn each_mode_has_a_control_a_panel_and_a_description_without_scripts() {
        let markup = preview::room().into_string();
        let css = crate::styles::stylesheet();
        assert!(!markup.contains("<script"));
        assert_eq!(
            markup.matches("type=\"radio\"").count(),
            preview::MODES.len()
        );
        assert_eq!(markup.matches(" checked").count(), 1);
        for mode in preview::MODES {
            let id = mode.id;
            assert!(markup.contains(&format!("aria-controls=\"{id}\"")));
            assert!(markup.contains(&format!("id=\"{id}\"")));
            assert_eq!(markup.matches(&format!("data-mode=\"{id}\"")).count(), 2);
            assert!(css.contains(&format!("input[value={id}]:checked")));
        }
    }
}
