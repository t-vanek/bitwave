use crate::{VERSION, icons::icon};
use maud::{Markup, html};

pub struct Comparison {
    pub id: &'static str,
    label: &'static str,
    edition: &'static str,
    // Narrow the comparison to a particular use case, plan and group type.
    rows: [(&'static str, &'static str, &'static str); 4],
    takeaway: &'static str,
    sources: &'static [(&'static str, &'static str)],
}

const WINDOWS: &str = "Windows 11 od verze 24H2 (x64)";
const CAPACITY: &str = "Nastavitelná kapacita 2 až 128 lidí";
const INVITE: &str = "Kód pozvánky, volitelně i heslo";

pub const PRODUCTS: &[Comparison] = &[
    Comparison {
        id: "discord",
        label: "Discord",
        edition: "Discord bez Nitro",
        rows: [
            (
                "První spuštění na PC",
                "Stačí přezdívka, bez registrace",
                "Registrace účtu pomocí e-mailu",
            ),
            (
                "Soukromá skupina",
                CAPACITY,
                "Až 10 členů ve skupinovém chatu bez Nitro",
            ),
            (
                "Jeden soubor",
                "Přímý přenos souborů až do 32 736 GiB",
                "Standardně 20 MB na soubor",
            ),
            ("Kde funguje", WINDOWS, "Počítač, prohlížeč i mobil"),
        ],
        takeaway: "Záznam ze hry o velikosti 4,8 GiB pošleš v BitWave vcelku a můžeš určit, kdy sdílení skončí. Pro přátele na mobilu je praktičtější Discord.",
        sources: &[
            (
                "Registrace",
                "https://support.discord.com/hc/en-us/articles/31676852332439-Discord-Sign-Up-and-Registration-Guide",
            ),
            (
                "Skupinový chat",
                "https://support.discord.com/hc/en-us/articles/223657667-Group-Chat-and-Calls",
            ),
            (
                "Přílohy",
                "https://support.discord.com/hc/en-us/articles/25444343291031-File-Attachments-FAQ",
            ),
        ],
    },
    Comparison {
        id: "teamspeak",
        label: "TeamSpeak",
        edition: "TeamSpeak 3",
        rows: [
            (
                "Vlastní prostor",
                "Založíš místnost v aplikaci",
                "Nastavíš vlastní server nebo využiješ hosting",
            ),
            ("Připojení", INVITE, "Adresa nebo přezdívka serveru"),
            (
                "Kapacita",
                CAPACITY,
                "Až 32 míst na bezplatném vlastním serveru pro nekomerční použití",
            ),
            (
                "Správa",
                "Členové se propojí bez stálého hostitele",
                "Na serveru spravuješ kanály a oprávnění",
            ),
        ],
        takeaway: "V BitWave může malá parta začít bez správy serveru. TeamSpeak ocení komunita, která potřebuje víc míst a vlastní pravidla pro jednotlivé kanály.",
        sources: &[
            (
                "Vlastní server TS3",
                "https://support.teamspeak.com/hc/en-us/articles/360002712958-How-do-I-set-up-my-own-non-commercial-TS3-server",
            ),
            (
                "Připojení",
                "https://support.teamspeak.com/hc/en-us/articles/360002743497-How-do-I-connect-to-a-server-on-TeamSpeak",
            ),
            (
                "Hosting a správa",
                "https://www.teamspeak.com/en/features/licensing/",
            ),
        ],
    },
    Comparison {
        id: "signal",
        label: "Signal",
        edition: "Signal",
        rows: [
            (
                "Začátek na PC",
                "Bez telefonu, identita vznikne na počítači",
                "Signal Desktop nejprve propojíš s mobilem",
            ),
            ("Skupinový hovor", CAPACITY, "Až 75 lidí v hovoru"),
            (
                "Pozvání k hovoru",
                "Kód soukromé místnosti",
                "Hovor ve skupině nebo odkaz na hovor",
            ),
            (
                "Kde funguje",
                WINDOWS,
                "Android, iOS, Windows, macOS a Linux",
            ),
        ],
        takeaway: "BitWave spustíš přímo na počítači bez párování s telefonem. Signal dává smysl pro větší skupinu nebo přátele na různých zařízeních.",
        sources: &[
            (
                "Instalace",
                "https://support.signal.org/hc/en-us/articles/360008216551-Installing-Signal",
            ),
            (
                "Skupinové volání",
                "https://support.signal.org/hc/en-us/articles/360052977792-Group-Video-Calling",
            ),
            (
                "Odkazy na hovory",
                "https://support.signal.org/hc/en-us/articles/7860719423002-How-to-create-and-share-call-links",
            ),
        ],
    },
    Comparison {
        id: "zoom",
        label: "Zoom",
        edition: "Zoom Basic",
        rows: [
            (
                "Založení hovoru",
                "V aplikaci bez registrace",
                "Pořadatel potřebuje účet Zoom",
            ),
            (
                "Délka hovoru",
                "Bez časového limitu pro aktivní hovor",
                "Většina schůzek končí po 40 minutách",
            ),
            ("Kapacita", CAPACITY, "Standardně až 100 lidí na schůzce"),
            (
                "Připojení hostů",
                "Přes aplikaci BitWave s pozvánkou",
                "Podle nastavení i bez účtu nebo z prohlížeče",
            ),
        ],
        takeaway: "Na večer s přáteli v BitWave nemusíš po 40 minutách zakládat další hovor. Zoom Basic pojme víc hostů a umožňuje připojení z prohlížeče.",
        sources: &[
            (
                "Délka schůzky",
                "https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0067966",
            ),
            (
                "Počet účastníků",
                "https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0068002",
            ),
            (
                "Přístup hostů",
                "https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0059553",
            ),
        ],
    },
];

pub fn render() -> Markup {
    html! {
        section.content.comparison #srovnani aria-labelledby="porovnani" {
            h2 #porovnani { "Jak si stojí " span { "BitWave?" } }
            .choices.products role="radiogroup" aria-label="Porovnat BitWave s aplikací" {
                @for (i, product) in PRODUCTS.iter().enumerate() {
                    label {
                        input type="radio" name="produkt" value=(product.id)
                            aria-controls={ "proti-" (product.id) } checked[i == 0];
                        (product.label)
                    }
                }
            }
            div aria-live="polite" {
                @for product in PRODUCTS {
                    article id={ "proti-" (product.id) } data-product=(product.id) {
                        table aria-label={ "Srovnání BitWave a " (product.edition) } {
                            thead {
                                tr {
                                    th scope="col" { "Kritérium" }
                                    th scope="col" { (icon("logo")) "BitWave" }
                                    th scope="col" { (product.edition) }
                                }
                            }
                            tbody {
                                @for (criterion, us, them) in product.rows {
                                    tr {
                                        th scope="row" { (criterion) }
                                        td { (us) }
                                        td { (them) }
                                    }
                                }
                            }
                        }
                        p.takeaway { (product.takeaway) }
                        .sources {
                            span { "Zdroje pro " (product.label) }
                            @for (title, url) in product.sources {
                                a href=(url) target="_blank" rel="noopener noreferrer" { (title) }
                            }
                        }
                    }
                }
            }
            p.reviewed { "BitWave " (VERSION) " · Údaje z dokumentace výrobců ověřeny " time datetime="2026-12-28" { "28. 12. 2026" } "." }
        }
    }
}
