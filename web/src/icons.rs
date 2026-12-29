use maud::{Markup, html};

pub fn icon(id: &str) -> Markup {
    html! {
        svg aria-hidden="true" {
            use href={ "#" (id) } {}
        }
    }
}

pub fn sprite() -> Markup {
    html! {
        svg.icons xmlns="http://www.w3.org/2000/svg" aria-hidden="true" {
            symbol id="logo" viewBox="0 0 32 32" {
                rect width="32" height="32" rx="9" fill="#66ebc7" stroke="none" {}
                path d="M7.8 13.5v5M11.9 10v12M16 6v20M20.1 11v10M24.2 13v6" stroke="#082626" stroke-width="2.6" {}
            }
            symbol id="windows" viewBox="0 0 24 24" {
                path stroke="none" fill="currentColor" d="M1 1h10.2v10.2H1zm11.8 0H23v10.2H12.8zM1 12.8h10.2V23H1zm11.8 0H23V23H12.8z" {}
            }
            symbol id="download" viewBox="0 0 24 24" {
                path d="M12 3v12m-5-5 5 5 5-5M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4" {}
            }
            symbol id="palette" viewBox="0 0 24 24" {
                path d="M12 2a10 10 0 1 0 0 20c1.9 0 2.8-1.6 1.8-3.1-1.1-1.7-.4-3.4 1.6-3.4H18c2.6 0 4-2.1 4-4.4C22 6 17.4 2 12 2Z" {}
                path d="M6.4 12h.1m2.2-4.7h.1m5-.7h.1m3.7 3.6h.1" stroke-width="2.6" {}
            }
            symbol id="compare" viewBox="0 0 24 24" {
                path d="M12 2v20M8 5H4a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h4M16 5h4a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-4" {}
            }
            symbol id="clock" viewBox="0 0 24 24" {
                circle cx="12" cy="12" r="9" {}
                path d="M12 7v5l3 2" {}
            }
            symbol id="film" viewBox="0 0 24 24" {
                rect x="2" y="3" width="20" height="18" rx="2" {}
                path d="M7 3v18M17 3v18M2 12h20M2 7.5h5m10 0h5M2 16.5h5m10 0h5" {}
            }
            symbol id="gamepad" viewBox="0 0 24 24" {
                path d="M6.5 5.5h11c2.4 0 3.2 2.2 3.7 4.3l1 5.4c.7 4.2-2.2 5.2-4.1 3.1L15.5 15h-7l-2.6 3.3c-1.9 2.1-4.8 1.1-4.1-3.1l1-5.4c.5-2.1 1.3-4.3 3.7-4.3ZM5.5 10.4h4m-2-2v4m8-1.2h.1m2.5-2.1h.1" {}
            }
            symbol id="lock" viewBox="0 0 24 24" {
                rect x="4.5" y="10" width="15" height="11" rx="2.5" {}
                path d="M7.5 10V7a4.5 4.5 0 0 1 9 0v3M12 14.5v2" {}
            }
            symbol id="shield" viewBox="0 0 24 24" {
                path d="M12 2 3.8 5.3v6C3.8 16.7 8 20 12 22c4-2 8.2-5.3 8.2-10.7v-6ZM8.5 11.8l2.4 2.5 4.9-5" {}
            }
            symbol id="plus" viewBox="0 0 24 24" {
                path d="M5 12h14M12 5v14" {}
            }
            symbol id="close" viewBox="0 0 24 24" {
                path d="m6 6 12 12M6 18 18 6" {}
            }
            symbol id="menu" viewBox="0 0 24 24" {
                path d="M3 6h18M3 12h18M3 18h18" {}
            }
            symbol id="users" viewBox="0 0 24 24" {
                circle cx="9" cy="8" r="3.5" {}
                path d="M2.5 20v-1a5 5 0 0 1 5-5h3a5 5 0 0 1 5 5v1m0-15.5a3.5 3.5 0 0 1 0 7m2.5 3c2 .6 3.5 2 3.5 5.5" {}
            }
            symbol id="mic" viewBox="0 0 24 24" {
                rect x="9" y="2" width="6" height="13" rx="3" {}
                path d="M5 10v1.5a7 7 0 0 0 14 0V10m-7 9v3" {}
            }
            symbol id="muted" viewBox="0 0 24 24" {
                path d="m2 2 20 20M9 5a3 3 0 0 1 6 0v6M9 9v3a3 3 0 0 0 4.7 2.5M5 10v2a7 7 0 0 0 12 4.8m2-3.8v-3m-7 9v3" {}
            }
            symbol id="screen" viewBox="0 0 24 24" {
                rect x="2" y="3.5" width="20" height="14" rx="2" {}
                path d="M12 18v3m-4 0h8" {}
            }
            symbol id="expand" viewBox="0 0 24 24" {
                path d="M3 9V4h5m8 0h5v5m0 6v5h-5m-8 0H3v-5" {}
            }
            symbol id="chat" viewBox="0 0 24 24" {
                path d="M5.5 18H5a2 2 0 0 1-2-2V5.5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2V16a2 2 0 0 1-2 2h-8l-5.5 3.5ZM7.5 9h9m-9 4h6" {}
            }
            symbol id="headset" viewBox="0 0 24 24" {
                path d="M3 15v-3a9 9 0 0 1 18 0v3M5 13h2a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H5a2 2 0 0 1-2-2v-4a2 2 0 0 1 2-2Zm14 0h-2a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2a2 2 0 0 0 2-2v-4a2 2 0 0 0-2-2Z" {}
            }
            symbol id="copy" viewBox="0 0 24 24" {
                rect x="8" y="8" width="13" height="13" rx="2.5" {}
                path d="M15.5 5.5V5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v8.5a2 2 0 0 0 2 2h.5" {}
            }
        }
    }
}
