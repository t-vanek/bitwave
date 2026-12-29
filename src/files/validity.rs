//! Lifetimes start once the source has been hashed. Sign an absolute UTC
//! deadline so history sync, caption edits and resume cannot restart the timer.
use super::Meta;
use crate::net::archive::now;
use anyhow::{Result, ensure};
use eframe::egui;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lifetime {
    Quarter,
    Hour,
    #[default]
    Day,
    Week,
    Month,
    Original,
    #[cfg(test)]
    Seconds(u64),
}
impl Lifetime {
    pub fn original_only(self) -> bool {
        self == Self::Original
    }
    pub fn start(self) -> Validity {
        self.at(now())
    }
    fn at(self, stamp: u64) -> Validity {
        let seconds: u64 = match self {
            Self::Quarter => 900,
            Self::Hour => 3600,
            Self::Day => 86400,
            Self::Week => 7 * 86400,
            Self::Month => 30 * 86400,
            Self::Original => return Validity::Original,
            #[cfg(test)]
            Self::Seconds(n) => n,
        };
        Validity::Until(stamp.saturating_add(seconds.saturating_mul(1000)))
    }
    fn label(self) -> &'static str {
        match self {
            Self::Quarter => "15 minut",
            Self::Hour => "1 hodina",
            Self::Day => "24 hodin",
            Self::Week => "7 dní",
            Self::Month => "30 dní",
            Self::Original => "Do přesunutí",
            #[cfg(test)]
            Self::Seconds(_) => "Test",
        }
    }
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let selector = egui::ComboBox::from_id_salt("offer-lifetime")
            .width(145.)
            .selected_text(self.label())
            .show_ui(ui, |ui| {
                for option in [
                    Self::Quarter,
                    Self::Hour,
                    Self::Day,
                    Self::Week,
                    Self::Month,
                    Self::Original,
                ] {
                    ui.selectable_value(self, option, option.label());
                }
            });
        let hint = if self.original_only() {
            "Stahuje se jen od tebe. Zůstaň připojený a původní soubor nepřesouvej ani nepřejmenovávej."
        } else {
            "Čas běží od přípravy nabídky. Po vypršení platnosti se zastaví i rozpracovaná stahování."
        };
        selector.response.on_hover_text(hint);
    }
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Validity {
    #[default]
    Legacy,
    Until(u64),
    Original,
}
impl Validity {
    // Keep on-disk keys for pre-0.74 records byte-for-byte unchanged.
    pub fn binding(self) -> Option<[u8; 9]> {
        let mut bytes = [0; 9];
        match self {
            Self::Legacy => return None,
            Self::Until(stamp) => {
                bytes[0] = 1;
                bytes[1..].copy_from_slice(&stamp.to_le_bytes());
            }
            Self::Original => bytes[0] = 2,
        }
        Some(bytes)
    }
    fn expired_at(self, t: u64) -> bool {
        matches!(self, Self::Until(end) if t >= end)
    }
}

impl Meta {
    pub fn expired(&self) -> bool {
        self.validity.expired_at(now())
    }
    pub fn ensure_active(&self) -> Result<()> {
        ensure!(!self.expired(), "Platnost nabídky souboru vypršela.");
        Ok(())
    }
    pub fn original_only(&self) -> bool {
        self.validity == Validity::Original
    }
    pub fn validity_label(&self) -> String {
        match self.validity {
            Validity::Legacy => String::new(),
            Validity::Original => "Do přesunutí".into(),
            Validity::Until(_) if self.expired() => "Platnost vypršela".into(),
            Validity::Until(t) => i64::try_from(t)
                .ok()
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map(|dt| {
                    dt.with_timezone(&chrono::Local)
                        .format("Do %d. %m. %H:%M")
                        .to_string()
                })
                .unwrap_or_else(|| "Neplatná nabídka".into()),
        }
    }
    pub fn repaint_at_expiry(&self, ctx: &egui::Context) {
        if let Validity::Until(end) = self.validity
            && let Some(ms) = end.checked_sub(now())
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(ms.saturating_add(1)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn countdown_is_absolute_and_excludes_the_deadline() {
        let start = 1_800_000_000_123;
        let expiry = Lifetime::default().at(start);
        assert_eq!(expiry, Validity::Until(start + 86_400_000));
        assert!(!expiry.expired_at(start + 86_399_999));
        assert!(expiry.expired_at(start + 86_400_000));
        assert!(!Lifetime::Original.at(start).expired_at(u64::MAX));
        assert_eq!(Validity::Legacy.binding(), None);
        assert_ne!(expiry.binding(), Validity::Original.binding());
    }
}
