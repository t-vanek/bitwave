use crate::{VERSION, icons::icon};
use maud::{Markup, html};

pub fn benefits() -> Markup {
    html! {
        section.content.benefits #vyhody aria-labelledby="proc" {
            img src="assets/vecer.webp" alt="" width="1152" height="864" loading="lazy";
            div {
                p.eyebrow { (icon("logo")) "Proč BitWave" }
                h2 #proc { "Místnost pro celou partu." }
                ul {
                    li {
                        (icon("headset"))
                        div {
                            h3 { "Hovor pokračuje, i když odejdeš" }
                            p { "Nikdo nemusí spravovat server. Když zakladatel místnosti vypne počítač, ostatní můžou dál mluvit a psát si." }
                        }
                    }
                    li #soukromi {
                        (icon("lock"))
                        div {
                            h3 { "Vstup na pozvánku" }
                            p { "Nová místnost je soukromá. K pozvánce můžeš přidat heslo. BitWave šifruje chat, zvuk i obraz při přenosu." }
                        }
                    }
                    li {
                        (icon("users"))
                        div {
                            h3 { "Každá místnost může vypadat jinak" }
                            p { "Pro partu vyber ikonu, banner a pravidla. U sebe si můžeš upravit barvy, zvuk i oznámení, aniž to změníš ostatním." }
                        }
                    }
                }
            }
        }
    }
}

pub fn release_notes() -> Markup {
    html! {
        section.content.install #novinky aria-labelledby="instalace" {
            div {
                p.eyebrow { (icon("windows")) "Co je nového v BitWave " (VERSION) }
                h2 #instalace { "Instalace " span { "bez práv správce." } }
                p { "BitWave nainstaluješ i odebereš pod svým účtem Windows. V jednom průvodci můžeš aplikaci také aktualizovat nebo opravit." }
                p { "Nová volba " b { "Odinstalovat…" } " odebere program. Tvoje identita, nastavení a historie zůstanou v počítači." }
                p { "Pro nový průvodce stáhni instalátor EXE. Balíček .bwupdate aktualizuje jen aplikaci." }
                a.button.primary href="#stahnout" { (icon("download")) "Stáhnout BitWave " (VERSION) }
            }
            .setup-preview {
                a href="assets/instalator.png" target="_blank" rel="noopener" title="Zvětšit snímek instalátoru" {
                    img src="assets/instalator.png" loading="lazy" width="592" height="596"
                        alt="Zvětšit snímek instalátoru s volbami Pro můj účet, Přenosná kopie a Odinstalovat.";
                }
            }
        }
    }
}

pub struct Expiry {
    pub id: &'static str,
    title: &'static str,
    result: &'static str,
}

// Example offer sent at 20:15. Nothing on the visitor's device is read or sent.
pub const EXPIRY: &[Expiry] = &[
    Expiry {
        id: "m15",
        title: "15 minut",
        result: "Nabídka vyprší dnes ve 20:30.",
    },
    Expiry {
        id: "h1",
        title: "1 hodina",
        result: "Nabídka vyprší dnes ve 21:15.",
    },
    Expiry {
        id: "h24",
        title: "24 hodin",
        result: "Nabídka vyprší zítra ve 20:15.",
    },
    Expiry {
        id: "d7",
        title: "7 dní",
        result: "Nabídka vyprší za týden ve 20:15.",
    },
    Expiry {
        id: "d30",
        title: "30 dní",
        result: "Nabídka vyprší za 30 dní ve 20:15.",
    },
    Expiry {
        id: "move",
        title: "Do přesunutí",
        result: "Musíš zůstat online. Jakmile BitWave zjistí přesun nebo přejmenování souboru, sdílení skončí.",
    },
];

pub fn sharing() -> Markup {
    html! {
        section.content.sharing #soubory aria-labelledby="prenos" {
            div {
                p.eyebrow { (icon("clock")) "Sdílení s nastavitelnou platností" }
                h2 #prenos { "Sdílej " span { "velké soubory" } " vcelku." }
                p { "Přetáhni do chatu celý záznam ze hry a nastav, jak dlouho půjde stáhnout. V každé místnosti můžeš stahovat až tři soubory najednou a po výpadku pokračovat." }
                p { "Chceš přenos zastavit dřív? Potvrď " b { "Ukončit sdílení" } ". Jakmile ostatní dostanou zprávu o ukončení, přenos se zastaví. Stažené kopie jim zůstanou." }
            }
            .offer {
                .file-info {
                    .thumbnail { (icon("film")) }
                    div {
                        strong { "Herní večer.mp4" }
                        small { "4,8 GiB · Odesláno ve 20:15" }
                    }
                }
                fieldset {
                    legend { "Jak dlouho půjde soubor stáhnout?" }
                    .choices.periods {
                        @for expiry in EXPIRY {
                            label {
                                input type="radio" name="platnost" value=(expiry.id)
                                    aria-controls={ "platnost-" (expiry.id) } checked[expiry.id == "h24"];
                                (expiry.title)
                            }
                        }
                    }
                }
                .expiry-result aria-live="polite" {
                    (icon("clock"))
                    @for expiry in EXPIRY {
                        span id={ "platnost-" (expiry.id) } data-expiry=(expiry.id) { (expiry.result) }
                    }
                }
                details.stop-demo {
                    summary {
                        span { "Ukončit sdílení v ukázce" }
                        span { "Zopakovat ukázku" }
                    }
                    div {
                        strong { "Sdílení ukončeno" }
                        p { "V chatu zůstane název souboru, popisek a reakce. Pokud ho budeš chtít sdílet znovu, pošli ho do chatu ještě jednou." }
                    }
                }
            }
        }
    }
}
