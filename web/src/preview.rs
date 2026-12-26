use crate::icons::icon;
use maud::{Markup, html};

const MEMBERS: [(&str, &str); 4] = [
    ("matej", "Matěj"),
    ("eliska", "Eliška"),
    ("fox", "Fox"),
    ("adam", "Adam"),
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
        description: "Ukaž ostatním jedno okno i se zvukem aplikace, nebo celý monitor bez systémového zvuku. V místnosti může vysílat vždy jeden člověk.",
        scene: screen,
    },
    Mode {
        id: "hovor",
        title: "Hovor",
        icon: "mic",
        reply: "Už vás slyším, můžeme hrát!",
        description: "Nejdřív se připojíš jen k poslechu. Mikrofon zapneš, až budeš chtít mluvit. Můžeš si nastavit i mluvení při držení klávesy.",
        scene: call,
    },
    Mode {
        id: "zpravy",
        title: "Chat",
        icon: "chat",
        reply: "Platí, za chvíli jsem tam.",
        description: "Odpověz na konkrétní zprávu, přidej reakci nebo pošli obrázek. Důležité zprávy si můžeš připnout a v historii vyhledávat.",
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
                        span.members { (icon("users")) (MEMBERS.len()) " / 10" }
                        span.encrypted { (icon("shield")) "Šifrováno" }
                    }
                    (sidebar())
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

fn sidebar() -> Markup {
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
            .connection { (icon("headset")) "Hovor připojen" }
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
            p.mine { b { "Adam" } "Prozkoumáme ty ostrovy?" }
            p { b { "Eliška" } "Jasně! Kde se potkáme?" }
            p { b { "Fox" } "U toho hradu nad vodopádem." }
        }
    }
}
