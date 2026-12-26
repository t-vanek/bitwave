use crate::{
    VERSION,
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
                title { "BitWave – Chat, hovory a sdílení obrazovky pro Windows" }
                meta name="description" content="Vytvoř si v BitWave soukromou místnost až pro 10 lidí. Pište si, povídejte si a sdílejte obrazovku bez registrace. Pro Windows 11.";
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
                    (guide())
                    (privacy())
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
        a href="#jak-zacit" { "Jak začít" }
        a href="#soukromi" { "Soukromí" }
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
                "Soukromý chat, hovory a sdílení obrazovky až pro 10 lidí."
                br; " Bez registrace. Stačí pozvánka."
            }
            .actions {
                a.button.primary href="#stahnout" { (icon("windows")) "Stáhnout pro Windows" }
                a.button.glass href="#funkce" { (icon("play")) "Jak to funguje" }
            }
            .spec { "Windows 11 24H2+ " span { "·" } " x64 " span { "·" } " Verze " (VERSION) }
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
                    p { "V BitWave vyber " b { "Vytvořit" } ", zadej svou přezdívku a pojmenuj místnost. Potvrď volbou " b { "Vytvořit místnost" } "." }
                }
                li {
                    (icon("copy"))
                    h3 { "Pozvi přátele" }
                    p { "Klikni na " b { "Kopírovat pozvánku" } " a pošli kód soukromě přátelům. Ti ho v BitWave vloží na kartě " b { "Pozvánka" } "." }
                }
                li {
                    (icon("headset"))
                    h3 { "Připoj se k hovoru" }
                    p { "V místnosti vyber " b { "Připojit se k hovoru" } ". Nejdřív uslyšíš ostatní. Až budeš chtít něco říct, zapni mikrofon." }
                }
            }
        }
    }
}

fn privacy() -> Markup {
    html! {
        section.content.privacy #soukromi {
            img src="assets/vecer.webp" alt="" width="1152" height="864" loading="lazy";
            div {
                p.eyebrow { (icon("shield")) "Soukromí" }
                h2 { "Kdo se přidá, je na tobě." }
                p { "Nová místnost je ve výchozím nastavení soukromá. Ke vstupu je potřeba pozvánka. Pokud chceš, přidej i heslo a pošli ho zvlášť." }
                p { "BitWave šifruje zprávy, hovor i sdílený obraz při přenosu. Na svém počítači můžeš navíc zapnout ochranu identity a historie pomocí TPM 2.0 a Windows Hello." }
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
            "Co se stane, když zakladatel odejde?",
            html! {
                "Ostatní můžou pokračovat v hovoru i chatu. Místnost funguje dál bez stálého hostitele. Celkem se do ní vejde 10 lidí včetně zakladatele."
            },
        ),
        (
            "Jak se liší veřejná místnost od soukromé?",
            html! {
                "Soukromá místnost vyžaduje pozvánku. Veřejnou může kdokoli najít a připojit se, pokud je v ní místo. Noví členové běžně uvidí i dostupnou historii. Při založení ji můžeš omezit volbou " b { "Jen zprávy od připojení" } "."
            },
        ),
        (
            "Vidí ostatní moji IP adresu?",
            html! {
                "Mohou ji vidět. BitWave využívá spojení mezi účastníky. Šifrování chrání obsah komunikace, ale nezajišťuje anonymitu."
            },
        ),
        (
            "Můžu být ve více místnostech najednou?",
            html! {
                "Ano, mezi chaty můžeš přepínat pomocí karet. Hovor a sdílení obrazovky běží vždy v jedné místnosti a při přepnutí karty pokračují."
            },
        ),
        (
            "Na kterých zařízeních BitWave funguje?",
            html! {
                "BitWave vyžaduje počítač s procesorem x64 a Windows 11 ve verzi 24H2 (sestavení 26100) nebo novější. Verzi systému zjistíš v nabídce " b { "Nastavení → Systém → O systému" } "."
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
            p { "Verze " (VERSION) " pro Windows 11 24H2 a novější (x64)" }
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
                    "Rozbal ZIP a spusť " b { (release::INSTALLER) } ", u přenosné verze "
                } @else {
                    "Přenosnou verzi rozbal do nové složky a spusť z ní "
                }
                b { "BitWave.exe" } "."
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
                installer_size: 28_913_481,
                portable_size: 21_019_773,
            })
            .into_string();
            assert!(markup.contains(&format!("downloads/{installer}")));
            assert!(markup.contains(&format!("{kind} · 28,9 MB")));
            assert!(markup.contains(&format!("downloads/{}", release::PORTABLE)));
            assert!(markup.contains("ZIP · 21 MB"));
            assert!(markup.contains(VERSION));
        }
    }

    #[test]
    fn each_mode_has_a_control_a_panel_and_a_description_without_scripts() {
        let markup = render(&Downloads {
            installer: release::INSTALLER,
            installer_size: 1,
            portable_size: 1,
        })
        .into_string();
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
