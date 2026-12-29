//! Small, deterministic clause templates. No personal names or contents from a room.
use super::*;
#[derive(Default, Hash, Clone, Copy)]
pub(in crate::app) struct Activity {
    pub call: bool,
    pub muted: bool,
    pub viewing: bool,
    pub sharing: bool,
    pub downloading: bool,
}
impl Activity {
    pub(super) fn continuation(self, line: &str) -> Option<&'static str> {
        for (on, stem, end) in [
            (self.call, "za chvíli", " se připojím k hovoru."),
            (self.viewing, "nevidím", " sdílenou obrazovku."),
            (self.muted, "mám", " vypnutý mikrofon."),
            (self.downloading, "ještě se", " mi stahuje soubor."),
            (self.sharing, "vidíte", " moji obrazovku?"),
        ] {
            if on
                && let Some((head, typed)) = line.rsplit_once(stem)
                && suggest::boundary(head)
                && let Some(s) = end.strip_prefix(typed)
                && !s.trim().is_empty()
            {
                return Some(s);
            }
        }
        None
    }
}
// Keep case, number and accusative agreement explicit within each group.
// Only enumerate forms for the matching stem. Never store the full product.
const ASK: &[&str] = &[
    "můžeš mi",
    "můžeš mi prosím",
    "mohl bys mi",
    "mohl bys mi prosím",
    "mohla bys mi",
    "mohla bys mi prosím",
    "můžete mi",
    "můžete mi prosím",
    "mohli byste mi",
    "mohli byste mi prosím",
    "pošleš mi",
    "pošlete mi",
];
const OBJECTS: &[&str] = &[
    "pozvánku",
    "odkaz",
    "soubor",
    "obrázek",
    "fotku",
    "video",
    "snímek obrazovky",
    "adresu",
    "zprávu",
    "kontakt",
    "odkaz na server",
    "odkaz na schůzku",
    "odkaz na hovor",
    "pozvánku do místnosti",
    "název hry",
    "nastavení",
    "výsledek",
    "seznam",
    "podklady",
    "dokument",
    "aktualizaci",
    "ukázku",
    "prezentaci",
    "záznam",
];
const TIME: &[&str] = &[
    "za chvíli",
    "za pět minut",
    "za deset minut",
    "za čtvrt hodiny",
    "za půl hodiny",
    "za hodinu",
    "za dvě hodiny",
    "dnes večer",
    "zítra ráno",
    "zítra odpoledne",
    "zítra večer",
    "po práci",
    "po obědě",
    "v pátek",
    "o víkendu",
    "v pondělí",
    "v sedm",
    "v osm",
    "v devět",
    "ve čtvrtek",
];
const EVENTS: &[&str] = &[
    "připojím se",
    "dorazím",
    "ozvu se",
    "zavolám ti",
    "zavolám vám",
    "napíšu ti",
    "napíšu vám",
    "přijdu",
    "budu doma",
    "budu zpátky",
    "vrátím se",
    "mám čas",
    "pošlu to",
    "vyzkouším to",
    "zapnu to",
    "spustím to",
    "mrknu na to",
    "zkusím to",
    "budeme hrát",
    "začneme",
    "potkáme se",
    "uvidíme se",
    "dám vědět",
    "pošlu pozvánku",
    "nahraju soubor",
    "dokončím to",
    "přidám se",
    "zkontroluju to",
    "podívám se na to",
    "přijdu na hovor",
    "budu online",
];
const ADVERBS: &[&str] = &[
    "",
    " znovu",
    " ještě jednou",
    " prosím",
    " taky",
    " rovnou",
    " ještě",
    " případně",
    " potom",
    " pak",
];
pub(super) fn templates(context: &str, cancel: &impl Fn() -> bool) -> Vec<String> {
    let mut list = vec![];
    let mut push = |s: String, tail: &str| {
        if let Some(end) = s.strip_prefix(tail)
            && !end.trim().is_empty()
            && !list.iter().any(|w| w == end)
        {
            list.push(end.to_owned());
        }
        list.len() >= 4
    };
    for &stem in EVENTS {
        if let Some((head, tail)) = context.rsplit_once(stem)
            && suggest::boundary(head)
        {
            for t in TIME {
                if push(format!(" {t}."), tail) {
                    return list;
                }
            }
        }
    }
    for (i, &stem) in ASK.iter().enumerate().rev() {
        if let Some((head, tail)) = context.rsplit_once(stem)
            && suggest::boundary(head)
        {
            let actions: &[&str] = if i >= 10 {
                &[""]
            } else {
                &[" poslat", " přeposlat", " ukázat"]
            };
            for &verb in actions {
                for &adv in ADVERBS {
                    if cancel() {
                        return vec![];
                    }
                    if adv == " prosím" && stem.contains("prosím") {
                        continue;
                    }
                    let prefix = format!("{adv}{verb} ");
                    if !prefix.starts_with(tail) && !tail.starts_with(&prefix) {
                        continue;
                    }
                    for obj in OBJECTS {
                        if push(format!("{prefix}{obj}?"), tail) {
                            return list;
                        }
                    }
                }
            }
        }
    }
    list
}
#[test]
fn suffixes_keep_the_typed_part() {
    assert!(
        templates("mohla bys mi prosím přeposlat sní", &|| false)
            .contains(&"mek obrazovky?".to_owned())
    );
    assert!(templates("připojím se za pět", &|| false).contains(&" minut.".to_owned()));
    assert!(Activity::default().continuation("vidíte").is_none());
}
