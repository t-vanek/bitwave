//! Styles are defined next to the Rust components. Static declarations become
//! string constants at compile time. Mode selectors follow the same data as the UI.
use crate::preview::MODES;
use std::fmt::Write;

macro_rules! rules {
    ($($selector:literal { $($property:literal : $value:literal),+ $(,)? })+) => {
        concat!($($selector, "{", $($property, ":", $value, ";",)+ "}\n",)+)
    };
}

pub fn stylesheet() -> String {
    let mut css = String::from(BASE);
    css.push_str(ROOM);
    for mode in MODES {
        writeln!(
            css,
            ".showcase:not(:has(input[value={0}]:checked)) [data-mode={0}]{{display:none}}",
            mode.id
        )
        .unwrap();
    }
    css.push_str(SECTIONS);
    css.push_str(RESPONSIVE);
    css
}

const BASE: &str = rules! {
    "@font-face" {
        "font-family": "Manrope",
        "font-weight": "200 800",
        "font-display": "swap",
        "src": "url(assets/manrope-latin-ext-wght-normal.woff2) format(\"woff2\")",
        "unicode-range": "U+100-24F, U+259, U+2C7, U+2DD, U+1E80-1E85, U+1E9E, U+1EF2-1EF9",
    }
    "@font-face" {
        "font-family": "Manrope",
        "font-weight": "200 800",
        "font-display": "swap",
        "src": "url(assets/manrope-latin-wght-normal.woff2) format(\"woff2\")",
        "unicode-range": "U+0-FF, U+2013-2014, U+2018-201A, U+201C-201E, U+2022, U+2026, U+2039-203A",
    }
    ":root" {
        "color-scheme": "dark",
        "--night": "#070b15",
        "--mint": "#66ebc7",
        "--white": "#f7f9ff",
        "--soft": "#bac4d8",
        "--line": "#ffffff20",
        "font": "500 100%/1.6 Manrope, \"Segoe UI\", sans-serif",
        "background": "var(--night)",
        "color": "var(--white)",
        "scroll-behavior": "smooth",
        "scroll-padding-top": "2rem",
    }
    "*" { "box-sizing": "border-box" }
    "body, p, h1, h2, h3, ol, button, dialog" { "margin": "0" }
    "body" { "isolation": "isolate", "position": "relative" }
    "a" { "text-decoration": "none", "color": "inherit" }
    "button" {
        "font": "inherit",
        "color": "inherit",
        "border": "0",
        "padding": "0",
        "background": "none",
        "cursor": "pointer",
    }
    "svg" {
        "width": "1.3em",
        "height": "1.3em",
        "fill": "none",
        "stroke": "currentColor",
        "stroke-width": "1.8",
        "stroke-linejoin": "round",
        "stroke-linecap": "round",
        "flex": "none",
    }
    ".icons" { "position": "absolute", "width": "0", "height": "0", "overflow": "hidden" }
    "img" { "display": "block", "width": "100%", "height": "auto" }
    ":focus-visible" { "outline": "3px solid white", "outline-offset": "4px" }
    "::selection" { "color": "#042820", "background": "var(--mint)" }
    ".skip" {
        "position": "absolute",
        "top": "-10rem",
        "left": "1rem",
        "z-index": "4",
        "background": "var(--night)",
        "padding": "1rem",
    }
    ".skip:focus" { "top": "1rem" }
    ".wrap, .content, .showcase" { "width": "min(89%, 75rem)", "margin-inline": "auto" }
    ".sky" {
        "position": "absolute",
        "inset": "0 0 auto",
        "z-index": "-1",
        "height": "clamp(44rem, 55vw, 56rem)",
        "background": "linear-gradient(180deg, #040b19aa, #04081915 23%, transparent 65%, var(--night) 100%), url(assets/aurora.webp) center top / 100% 100% no-repeat",
    }
    ".topbar, .desktop, .brand, .button, .actions, .spec, footer" { "display": "flex", "align-items": "center" }
    ".topbar" { "height": "5.75rem", "justify-content": "space-between", "position": "relative", "z-index": "2" }
    ".brand" { "gap": ".65rem", "font-size": "1.625rem", "letter-spacing": "-.05em", "font-weight": "800" }
    ".brand svg" { "width": "1.5em", "height": "1.5em" }
    "nav" { "gap": "clamp(1.6rem, 3.1vw, 3rem)", "font-size": ".96rem", "font-weight": "650", "color": "#e4e9f4" }
    "nav a, footer a" { "transition": "color .18s" }
    "nav a:hover, footer a:hover" { "color": "var(--mint)" }
    ".menu, #nav" { "display": "none" }
    ".button" {
        "justify-content": "center",
        "gap": ".75rem",
        "min-height": "3.6rem",
        "border": "1px solid transparent",
        "border-radius": ".9rem",
        "font-size": "1.05rem",
        "font-weight": "750",
        "padding": ".8rem 1.625rem",
        "letter-spacing": "-.015em",
        "transition": "background .2s, border-color .2s, transform .2s, box-shadow .2s",
    }
    ".button.small" {
        "font-size": ".95rem",
        "min-height": "2.8rem",
        "gap": ".55rem",
        "padding": ".55rem 1.2rem",
        "border-radius": ".75rem",
    }
    ".primary" { "color": "#06241f", "background": "var(--mint)", "box-shadow": "0 4px 28px #41f3c022" }
    ".glass" { "background": "#152038d6", "border-color": "#e2eaff44" }
    ".primary:hover" { "background": "#8af9db", "box-shadow": "0 4px 32px #51f0c63b" }
    ".glass:hover" { "background": "#303e59ac", "border-color": "#ffffff88" }
    ".button:hover" { "transform": "translateY(-2px)" }
    ".button:active" { "transform": "translateY(0)" }
    ".intro" { "text-align": "center", "padding": "clamp(2.5rem, 5.5vh, 4.5rem) 1.25rem 0" }
    "h1" {
        "font-size": "clamp(3.2rem, 6.42vw, 6rem)",
        "letter-spacing": "-.05em",
        "word-spacing": ".04em",
        "line-height": "1.12",
        "font-weight": "800",
        "color": "white",
        "text-wrap": "balance",
    }
    "h1 span" { "color": "var(--mint)" }
    ".intro p" {
        "font-size": "clamp(1.1rem, 1.45vw, 1.35rem)",
        "line-height": "1.55",
        "margin": "1.25rem auto 0",
        "color": "#dee5f3",
        "text-wrap": "balance",
        "letter-spacing": "-.01em",
        "text-shadow": "0 1px 12px #030816",
    }
    ".actions" { "margin-top": "1.9rem", "justify-content": "center", "gap": ".9rem" }
    ".actions .glass svg" { "width": "1.4em", "height": "1.4em" }
    ".spec" {
        "color": "#c1ccdf",
        "font-size": ".875rem",
        "margin-top": "1rem",
        "justify-content": "center",
        "gap": ".75rem",
        "font-weight": "550",
        "text-shadow": "0 1px 6px #000",
    }
    ".spec span" { "opacity": ".8" }
};

const ROOM: &str = concat!(
    rules! {
        ".showcase" { "width": "min(84%, 62rem)", "margin-top": "clamp(2.5rem, 5vh, 4rem)" }
        ".frame" {
            "background": "linear-gradient(115deg, #6be4da55, #e1ebff1a 33%, #c5cbff24 70%, #9f8bee52)",
            "border": "1px solid #e4faff50",
            "border-radius": "1.7rem",
            "padding": ".5rem",
            "box-shadow": "0 30px 90px #0008, 0 0 36px #a0bbff18",
            "backdrop-filter": "blur(18px)",
        }
        ".app" {
            "--bar-height": "4.25rem",
            "--gutter": "clamp(1rem, 1.7vw, 1.5rem)",
            "display": "grid",
            "grid-template-columns": "24% minmax(0, 1fr)",
            "grid-template-rows": "var(--bar-height) auto",
            "border-radius": "1.2rem",
            "overflow": "hidden",
            "background": "#101520",
            "border": "1px solid #0a111c",
        }
        ".app-brand, .room-bar, .members, .encrypted, .person, .connection, .live, .chat-line, .modes, .modes label" {
            "display": "flex",
            "align-items": "center",
        }
        ".app-brand, .room-bar" {
            "background": "#171d2d",
            "border-bottom": "1px solid var(--line)",
            "padding-inline": "var(--gutter)",
        }
        ".app-brand" { "font-size": "1.25rem", "font-weight": "800", "gap": ".6rem", "letter-spacing": "-.05em" }
        ".app-brand svg" { "width": "1.55em", "height": "1.55em" }
        ".app-brand, .side" { "border-right": "1px solid var(--line)" }
        ".room-bar" { "font-size": "1.1rem", "font-weight": "750", "gap": ".6rem", "letter-spacing": "-.02em" }
        ".room-bar > svg" { "color": "#b7c2d9", "width": "1.13em" }
        ".members, .encrypted" {
            "gap": ".42rem",
            "color": "#aeb9d0",
            "font-size": ".875rem",
            "font-weight": "600",
            "letter-spacing": "0",
        }
        ".members" { "margin-left": ".5rem", "padding-left": "1.1rem", "border-left": "1px solid #ffffff2b" }
        ".encrypted" { "margin-left": "auto", "color": "var(--mint)" }
        ".side" {
            "padding": "1.55rem var(--gutter)",
            "background": "#141a29",
            "display": "flex",
            "flex-direction": "column",
        }
        ".side-title" {
            "font-size": ".78rem",
            "color": "#a8b4cd",
            "letter-spacing": ".095em",
            "text-transform": "uppercase",
            "font-weight": "750",
            "margin-bottom": ".6rem",
        }
        ".side-title span" {
            "margin-left": ".25rem",
            "padding": ".04rem .4rem",
            "border-radius": ".35rem",
            "background": "#293044",
            "color": "#cfdaee",
        }
        ".person" { "gap": ".8rem", "font-size": ".96rem", "font-weight": "650", "min-height": "3.75rem" }
        ".person small" { "font-size": ".85em", "font-weight": "500", "color": "#adb7cb", "margin-left": "-.55rem" }
        ".avatar" {
            "display": "block",
            "background": "url(assets/avatary.webp) 0 0 / 200% 200%",
            "width": "2.4rem",
            "aspect-ratio": "1",
            "border-radius": "50%",
            "flex": "none",
        }
        ".eliska" { "background-position": "100% 0" }
        ".fox" { "background-position": "0 100%" }
        ".adam" { "background-position": "100% 100%" }
        ".speaking .avatar, .speakers .matej" { "outline": "2px solid var(--mint)", "outline-offset": "2px" }
        ".person svg, .wave" { "margin-left": "auto", "width": "1.15rem", "color": "#97a5bc" }
        ".wave" { "display": "flex", "gap": "2px", "align-items": "center", "width": "1.2rem", "height": "1.4rem" }
        ".wave i" {
            "background": "var(--mint)",
            "height": "42%",
            "width": "3px",
            "border-radius": "5px",
            "animation": "pulse .7s ease infinite alternate",
        }
        ".wave i:nth-child(2)" { "height": "78%", "animation-delay": "-.55s" }
        ".wave i:nth-child(3)" { "height": "100%", "animation-delay": "-.3s" }
        ".wave i:nth-child(4)" { "height": "65%", "animation-delay": "-.85s" }
    },
    "@keyframes pulse{\n",
    rules! {
        "from" { "transform": "scaleY(.5)" }
        "to" { "transform": "scaleY(1.08)" }
    },
    "}\n",
    rules! {
        ".connection" {
            "margin-top": "auto",
            "padding-top": "1rem",
            "border-top": "1px solid var(--line)",
            "gap": ".5rem",
            "font-size": ".875rem",
            "font-weight": "650",
            "color": "var(--mint)",
        }
        ".stage" { "padding": "1.25rem 1.25rem 0", "min-width": "0" }
        ".scene" { "aspect-ratio": "2.32", "border-radius": ".85rem", "position": "relative", "overflow": "hidden" }
        ".scene > img" { "height": "100%", "object-fit": "cover" }
        ".live, .enlarge, dialog button" {
            "position": "absolute",
            "color": "white",
            "background": "#050817c9",
            "backdrop-filter": "blur(10px)",
            "border-radius": ".55rem",
        }
        ".live" {
            "left": "1rem",
            "top": "1rem",
            "gap": ".55rem",
            "padding": ".45rem .8rem",
            "font-size": ".84rem",
            "font-weight": "650",
        }
        ".live svg" { "color": "var(--mint)" }
        ".enlarge, dialog button" {
            "display": "grid",
            "place-items": "center",
            "height": "2.55rem",
            "width": "2.55rem",
        }
        ".enlarge" { "right": "1rem", "bottom": "1rem" }
        ".enlarge:hover, dialog button:hover" { "background": "#030613" }
        ".chat-line" { "min-height": "5.65rem", "gap": ".85rem", "color": "#e2e8f4", "font-size": ".94rem" }
        ".chat-line strong" { "color": "#ffaab6", "font-size": ".9rem", "margin-right": ".4rem" }
        ".chat-line time" { "font-size": ".8rem", "color": "#a4afc7" }
        ".speakers" {
            "background": "linear-gradient(#0d142973, #080d1b73), url(assets/aurora.webp) center / cover",
            "display": "flex",
            "align-items": "center",
            "justify-content": "space-evenly",
            "font-weight": "700",
            "text-align": "center",
        }
        ".speakers .avatar" { "width": "clamp(3rem, 7vw, 5.6rem)", "margin-bottom": ".6rem" }
        ".conversation" {
            "display": "flex",
            "flex-direction": "column",
            "justify-content": "space-evenly",
            "gap": ".3rem",
            "align-items": "flex-start",
        }
        ".conversation p" {
            "background": "#212a40",
            "border-radius": ".3rem 1rem 1rem",
            "padding": ".55rem 1rem",
            "font-size": ".94rem",
        }
        ".conversation b" { "color": "#f5bb85", "margin-right": ".6rem" }
        ".conversation .mine" {
            "align-self": "flex-end",
            "background": "#173a3e",
            "border-radius": "1rem .3rem 1rem 1rem",
        }
        ".mine b" { "color": "var(--mint)" }
        ".modes" { "justify-content": "center", "gap": ".4rem", "margin": "2.5rem auto 1rem" }
        ".modes input" {
            "position": "absolute",
            "inset": "0",
            "width": "100%",
            "height": "100%",
            "margin": "0",
            "opacity": "0",
            "cursor": "pointer",
        }
        ".modes label:has(:focus-visible)" { "outline": "3px solid white", "outline-offset": "4px" }
        ".modes label" {
            "position": "relative",
            "border-radius": "2rem",
            "font-weight": "700",
            "font-size": ".98rem",
            "padding": ".7rem 1.25rem",
            "color": "var(--soft)",
            "border": "1px solid transparent",
        }
        ".modes svg" { "margin-right": ".6rem" }
        ".modes span" { "margin-left": ".25em" }
        ".modes label:has(:checked)" { "color": "var(--mint)", "background": "#66ebc715", "border-color": "#66ebc749" }
        ".modes label:hover" { "background": "#ffffff12" }
        ".descriptions" {
            "color": "var(--soft)",
            "text-align": "center",
            "max-width": "41rem",
            "min-height": "3.5rem",
            "margin": "auto",
            "line-height": "1.75",
            "text-wrap": "pretty",
        }
    },
);

const SECTIONS: &str = rules! {
    ".content" { "max-width": "65rem", "margin-block": "clamp(5.5rem, 10vw, 9.5rem)" }
    "h2" {
        "font-size": "clamp(2.2rem, 3.5vw, 3.3rem)",
        "line-height": "1.16",
        "letter-spacing": "-.05em",
        "text-wrap": "balance",
    }
    "h3" { "font-size": "1.4rem", "letter-spacing": "-.035em", "margin-bottom": ".65rem" }
    ".content p, .download p" { "color": "var(--soft)", "line-height": "1.8", "text-wrap": "pretty" }
    ".content b" { "color": "#dce5f6" }
    ".steps h2, .download" { "text-align": "center" }
    ".steps ol" {
        "display": "grid",
        "grid-template-columns": "repeat(3, 1fr)",
        "list-style": "none",
        "padding": "0",
        "gap": "6%",
        "margin-top": "3.5rem",
    }
    ".steps li" { "position": "relative" }
    ".steps li > svg" {
        "width": "3.3rem",
        "height": "3.3rem",
        "border-radius": "1rem",
        "padding": ".8rem",
        "color": "var(--mint)",
        "background": "#152e30",
        "margin-bottom": "1rem",
    }
    ".steps li:nth-child(2) svg" { "color": "#b7adff", "background": "#262240" }
    ".steps li:nth-child(3) svg" { "color": "#94ceff", "background": "#162a41" }
    ".steps li:not(:last-child)::after" {
        "content": "\"\"",
        "position": "absolute",
        "top": "1.6rem",
        "right": "-9%",
        "left": "30%",
        "border-top": "1px dashed #7786ac66",
    }
    ".privacy, .faq" {
        "display": "grid",
        "align-items": "center",
        "gap": "7%",
        "grid-template-columns": "1.1fr 1fr",
    }
    ".privacy img" { "border-radius": "1.4rem" }
    ".privacy .eyebrow" {
        "color": "var(--mint)",
        "display": "flex",
        "align-items": "center",
        "gap": ".55rem",
        "margin-bottom": ".9rem",
        "font-weight": "700",
    }
    ".privacy h2" { "margin-bottom": "1.5rem" }
    ".privacy p + p" { "margin-top": "1rem" }
    ".faq" { "grid-template-columns": "1fr 1.8fr", "align-items": "start" }
    ".faq h2" { "padding-top": "1rem" }
    "details" { "border-top": "1px solid var(--line)" }
    "details:last-child" { "border-bottom": "1px solid var(--line)" }
    "summary" {
        "display": "flex",
        "align-items": "center",
        "justify-content": "space-between",
        "gap": "1rem",
        "list-style": "none",
        "cursor": "pointer",
        "font-size": "1.12rem",
        "padding": "1.35rem 0",
        "font-weight": "650",
        "letter-spacing": "-.02em",
    }
    "summary::-webkit-details-marker" { "display": "none" }
    "summary::after" {
        "content": "\"+\"",
        "color": "var(--soft)",
        "font-size": "1.7rem",
        "font-weight": "400",
        "line-height": "1",
    }
    "details[open] summary::after" { "content": "\"−\"" }
    "details[open] summary, summary:hover" { "color": "var(--mint)" }
    "details p" { "padding": "0 1.75rem 1.5rem 0" }
    ".download" {
        "padding": "6rem 1rem",
        "background": "linear-gradient(var(--night), #0c172d78 45%, #050a15c9), url(assets/aurora.webp) center / cover",
    }
    ".download p" { "margin-top": "1rem", "color": "#dbe3f4" }
    ".download .hint" { "font-size": ".92rem" }
    ".download small" { "font-size": ".8rem", "font-weight": "650", "opacity": ".8" }
    "footer" {
        "justify-content": "space-between",
        "padding-block": "2rem",
        "color": "var(--soft)",
        "font-size": ".95rem",
    }
    "footer .brand" { "color": "var(--white)", "font-size": "1.25rem" }
    "dialog" {
        "padding": "0",
        "border": "0",
        "margin": "auto",
        "border-radius": "1rem",
        "width": "min(94vw, 187vh, 108rem)",
        "max-width": "none",
    }
    "dialog button" { "right": "1rem", "top": "1rem" }
    "dialog::backdrop" { "background": "#01050edf", "backdrop-filter": "blur(8px)" }
    "body:has(dialog[open])" { "overflow": "hidden" }
};

const RESPONSIVE: &str = concat!(
    "@media (min-width: 761px) and (max-height: 790px){\n",
    rules! {
        ".topbar" { "height": "5rem" }
        ".intro" { "padding-top": "2.1rem" }
        "h1" { "font-size": "min(6.5vw, 5rem)" }
        ".intro p" { "margin-top": "1rem", "font-size": "1.18rem" }
        ".actions" { "margin-top": "1.5rem" }
        ".spec" { "margin-top": ".75rem" }
        ".showcase" { "margin-top": "2.2rem" }
        ".sky" { "height": "43rem" }
    },
    "}\n",
    "@media (max-width: 1020px){\n",
    rules! {
        ".wrap" { "width": "92%" }
        ".showcase" { "width": "92%" }
        ".side" { "padding-block": "1rem" }
        ".person" { "min-height": "3.25rem", "gap": ".65rem" }
        ".person .avatar" { "width": "2rem" }
        ".stage" { "padding": "1rem 1rem 0" }
        ".scene" { "aspect-ratio": "2.08" }
        ".app" { "--bar-height": "3.8rem", "grid-template-columns": "25% 1fr" }
        ".chat-line" { "min-height": "4.7rem" }
        ".privacy img" { "height": "100%", "object-fit": "cover" }
        ".steps ol" { "gap": "4%" }
    },
    "}\n",
    "@media (max-width: 850px){\n",
    rules! {
        ".topbar" { "height": "4.8rem", "gap": ".8rem" }
        ".brand" { "font-size": "1.4rem" }
        ".small" { "margin-left": "auto" }
        ".menu:not([popover]), #close-nav:popover-open" {
            "display": "grid",
            "place-items": "center",
            "width": "2.5rem",
            "height": "2.65rem",
            "font-size": "1.2rem",
        }
        ".desktop" { "display": "none" }
        ".topbar:has(:popover-open) .menu:not([popover])" { "visibility": "hidden" }
        "#close-nav:popover-open" {
            "position": "absolute",
            "inset": "0 4% auto auto",
            "margin": "1.075rem 0 0",
            "background": "transparent",
            "color": "white",
        }
        "#close-nav:popover-open + #nav" {
            "display": "block",
            "margin": "0 auto",
            "position": "absolute",
            "inset": "100% 0 auto",
            "background": "#101725",
            "border": "1px solid var(--line)",
            "box-shadow": "0 1.25rem 2rem #01030a70",
            "border-radius": "1rem",
            "width": "100%",
            "padding": ".5rem",
        }
        "nav a" { "display": "block", "padding": ".85rem 1rem" }
        ".app" { "grid-template-columns": "27% 1fr", "--gutter": ".9rem" }
        ".person, .chat-line" { "font-size": ".875rem" }
        ".connection" { "display": "none" }
        ".steps ol" { "grid-template-columns": "1fr", "gap": "1.8rem", "margin-top": "2.2rem" }
        ".steps li" { "padding-left": "4.6rem" }
        ".steps li > svg" { "position": "absolute", "top": ".1rem", "left": "0" }
        ".steps li:not(:last-child)::after" { "display": "none" }
        ".steps h2" { "text-align": "left" }
        ".content" { "max-width": "37rem" }
        ".privacy, .faq" { "grid-template-columns": "1fr", "gap": "2rem" }
        ".privacy img" { "height": "auto", "max-height": "22rem", "object-position": "center 70%" }
    },
    "}\n",
    "@media (max-width: 720px){\n",
    rules! {
        ".sky" {
            "height": "42rem",
            "background-size": "100% 100%, 135% 100%",
            "background-image": "linear-gradient(#030a17d9, #030c1eaa 30%, #04122b65 55%, transparent 76%, var(--night)), url(assets/aurora.webp)",
        }
        ".intro" { "padding-top": "3rem" }
        "h1" {
            "font-size": "clamp(3rem, 10.4vw, 4.2rem)",
            "max-width": "8em",
            "margin": "auto",
            "line-height": "1.04",
        }
        ".intro p" { "font-size": "1.05rem", "max-width": "27rem", "margin-top": "1.35rem" }
        ".actions" { "flex-direction": "column", "gap": ".75rem", "margin-top": "1.55rem" }
        ".button:not(.small)" {
            "width": "min(100%, 19rem)",
            "min-height": "3.25rem",
            "font-size": "1rem",
            "padding": ".65rem 1rem",
        }
        ".glass:not(.small)" { "background": "#10192bd1" }
        ".spec" { "font-size": ".8125rem", "gap": ".5rem", "margin-top": ".8rem" }
        ".app-brand, .side" { "display": "none" }
        ".frame" { "padding": ".3rem", "border-radius": "1.25rem" }
        ".app" { "grid-template-columns": "minmax(0, 1fr)", "border-radius": "1rem", "--bar-height": "3.4rem" }
        ".room-bar" { "font-size": "1rem", "gap": ".4rem", "padding": "0 .85rem" }
        ".members, .encrypted" { "font-size": ".78rem", "gap": ".3rem" }
        ".members" { "margin-left": ".2rem", "padding-left": ".6rem" }
        ".stage" { "padding": ".65rem .65rem 0" }
        ".scene" { "aspect-ratio": "1.68", "min-height": "12.5rem", "border-radius": ".65rem" }
        ".live" { "top": ".6rem", "left": ".6rem", "padding": ".3rem .6rem", "font-size": ".75rem" }
        ".enlarge" { "right": ".6rem", "bottom": ".6rem", "width": "2.35rem", "height": "2.35rem" }
        ".chat-line" { "min-height": "4.35rem", "gap": ".65rem" }
        ".chat-line .avatar" { "width": "2rem" }
        ".conversation" { "gap": ".2rem" }
        ".conversation p" { "font-size": ".84rem", "padding": ".4rem .55rem" }
        ".speakers" { "font-size": ".84rem" }
        ".modes" { "margin-top": "1.6rem", "gap": ".2rem" }
        ".modes label" { "font-size": ".9rem", "padding": ".6rem .8rem" }
        ".modes svg" { "margin-right": ".4rem" }
        ".modes span" { "display": "none" }
        ".descriptions" { "min-height": "7rem", "padding-inline": ".5rem" }
        ".download" { "padding-block": "4rem" }
        ".download p" { "text-wrap": "balance" }
    },
    "}\n",
    "@media (max-width: 480px){\n",
    rules! {
        ".brand" { "font-size": "1.25rem", "gap": ".5rem" }
        ".topbar" { "gap": ".4rem", "height": "4.4rem" }
        "#close-nav:popover-open" { "margin-top": ".875rem" }
        ".button.small" { "font-size": ".87rem", "padding": ".5rem .85rem", "min-height": "2.45rem" }
        ".intro" { "padding-top": "2.4rem", "padding-inline": "1rem" }
        "h1" { "font-size": "12.6vw" }
        ".intro p" { "font-size": "1rem", "max-width": "22rem", "text-wrap": "pretty" }
        ".showcase" { "margin-top": "2.2rem", "width": "94%" }
        ".content" { "margin-block": "4.75rem" }
        ".steps li" { "padding-left": "3.7rem" }
        ".steps li > svg" { "width": "2.8rem", "height": "2.8rem", "padding": ".65rem", "border-radius": ".75rem" }
        "h3" { "font-size": "1.18rem", "margin-bottom": ".35rem" }
        "summary" { "font-size": "1rem" }
        "footer .brand" { "font-size": "1.08rem" }
    },
    "}\n",
    "@media (max-width: 380px){\n",
    rules! {
        ".members" { "display": "none" }
        ".modes label" { "padding-inline": ".56rem" }
        ".conversation p" { "font-size": ".8rem" }
        ".scene" { "min-height": "13.5rem" }
    },
    "}\n",
    "@media (prefers-reduced-motion: reduce){\n",
    rules! {
        ":root" { "scroll-behavior": "auto" }
        "*, *::before, *::after" { "animation": "none !important", "transition": "none !important" }
    },
    "}\n",
);
