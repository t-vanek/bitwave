use crate::icons::icon;
use maud::{Markup, html};

const MEMBERS: [(&str, &str); 4] = [
    ("matej", "Matěj"),
    ("eliska", "Eliška"),
    ("fox", "Fox"),
    ("adam", "Adam"),
];

// Name, background, panel and accent from the desktop client's theme palette.
pub const THEMES: [(&str, &str, &str, &str); 6] = [
    ("Fluent Dark", "#14171e", "#1b222c", "#72f4c9"),
    ("Emerald", "#0e131c", "#161e2b", "#60e6c1"),
    ("Ocean", "#09131f", "#102338", "#70caff"),
    ("Midnight", "#100f20", "#1b1a31", "#bba4ff"),
    ("Graphite", "#151617", "#202124", "#ffc47a"),
    ("OLED", "#000000", "#0a0a0c", "#63efd0"),
];

pub struct Mode {
    pub id: &'static str,
    title: &'static str,
    icon: &'static str,
    reply: &'static str,
    description: &'static str,
    scene: fn() -> Markup,
}

pub const MODES: [Mode; 3] = [
    Mode {
        id: "sdileni",
        title: "Sdílení",
        icon: "screen",
        reply: "Ten výhled je nádherný! 😍",
        description: "Sdílej okno se zvukem aplikace nebo celý monitor bez systémového zvuku. S vhodnou grafikou a připojením zvládne BitWave až 4K HDR při 60 FPS.",
        scene: screen,
    },
    Mode {
        id: "hovor",
        title: "Hovor",
        icon: "mic",
        reply: "Už vás slyším, můžeme hrát!",
        description: "Připojíš se se ztlumeným mikrofonem. Každému můžeš nastavit vlastní hlasitost. I z jiného chatu se jedním kliknutím vrátíš do hovoru.",
        scene: call,
    },
    Mode {
        id: "zpravy",
        title: "Chat",
        icon: "chat",
        reply: "Platí, za chvíli jsem tam.",
        description: "Přes Ctrl + K najdeš zprávy, lidi i místnosti. Kamarádovi můžeš napsat nebo zavolat soukromě, když jste oba online.",
        scene: chat,
    },
];

pub fn room() -> Markup {
    html! {
        section.showcase #funkce aria-label="Interaktivní ukázka funkcí BitWave" {
            .frame {
                .app {
                    .app-brand { (icon("logo")) "BitWave" }
                    .room-bar {
                        (icon("lock")) "Herní večer"
                        span.members { (icon("users")) (MEMBERS.len()) " / 128" }
                        span.encrypted { (icon("shield")) span { "Šifrováno" } }
                        label.theme {
                            (icon("palette"))
                            select name="motiv" aria-label="Motiv ukázky" title="Vyzkoušej si jiný motiv" {
                                @for (name, ..) in THEMES {
                                    option value=(name) { (name) }
                                }
                            }
                        }
                    }
                    (rooms())
                    .stage {
                        @for mode in MODES {
                            div id=(mode.id) data-mode=(mode.id) {
                                ((mode.scene)())
                                .chat-line {
                                    i.avatar.eliska {}
                                    div {
                                        strong { "Eliška" } " " time { "20:14" }
                                        p { (mode.reply) }
                                    }
                                }
                            }
                        }
                    }
                    (members())
                }
            }
            .modes role="radiogroup" aria-label="Přepnout ukázku" {
                @for (i, mode) in MODES.iter().enumerate() {
                    label {
                        input type="radio" name="ukazka" value=(mode.id) aria-controls=(mode.id) checked[i == 0];
                        (icon(mode.icon)) (mode.title)
                        @if mode.id == "sdileni" { span { " obrazovky" } }
                    }
                }
            }
            .descriptions aria-live="polite" {
                @for mode in MODES {
                    p data-mode=(mode.id) { (mode.description) }
                }
            }
        }
    }
}

fn rooms() -> Markup {
    html! {
        .rooms aria-hidden="true" {
            .side-title { "Místnosti" }
            .room.selected { (icon("gamepad")) "Herní večer" }
            .room { (icon("chat")) "Deskovky" span { "2" } }
            .room { (icon("headset")) "Hudební klub" }
            .room { (icon("users")) "Náš tým" }
            .connection { (icon("headset")) "V hovoru" }
        }
    }
}

fn members() -> Markup {
    html! {
        .side aria-hidden="true" {
            .side-title { "V hovoru " span { (MEMBERS.len()) } }
            @for (id, name) in MEMBERS {
                .person.speaking[id == "matej"] {
                    i.avatar.(id) {} (name)
                    @if id == "adam" { small { "(ty)" } }
                    @if id == "matej" {
                        .wave { @for _ in 0..5 { i {} } }
                    } @else {
                        (icon(if id == "fox" { "muted" } else { "mic" }))
                    }
                }
            }
        }
    }
}

fn image() -> Markup {
    html! {
        img src="assets/ostrovy.webp" width="1720" height="733"
            alt="Ukázka sdílené hry s cestovatelem, který pozoruje hrad na plovoucím ostrově." fetchpriority="high";
    }
}

fn screen() -> Markup {
    html! {
        .scene {
            (image())
            .live { (icon("screen")) "Matěj sdílí obrazovku" }
            button.enlarge aria-label="Zvětšit sdílenou obrazovku" aria-haspopup="dialog"
                commandfor="obraz" command="show-modal" { (icon("expand")) }
        }
    }
}

pub fn viewer() -> Markup {
    html! {
        dialog #obraz closedby="any" aria-label="Ukázka sdílené obrazovky" {
            form method="dialog" { button aria-label="Zavřít" autofocus { (icon("close")) } }
            (image())
        }
    }
}

fn call() -> Markup {
    html! {
        .scene.speakers {
            @for (id, name) in MEMBERS {
                div { i.avatar.(id) {} (name) }
            }
        }
    }
}

fn chat() -> Markup {
    html! {
        .scene.conversation {
            p { b { "Matěj" } "Co si dneska zahrajeme?" }
            p.mine { b { "Ty" } "Prozkoumáme ty ostrovy?" }
            p { b { "Eliška" } "Jasně! Kde se potkáme?" }
            p { b { "Fox" } "U toho hradu nad vodopádem." }
        }
    }
}
