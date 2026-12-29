//! Deterministic Czech phrase rules. The query ends at the caret. Never
//! silently rewrite a valid homograph, a participant name, or a protected span.
use super::*;
use suggest::{Kind, Offer};
const ACCENTS: &[&str] = &[
    "mám tě ráda",
    "mám tě rád",
    "mám vás ráda",
    "mám vás rád",
    "jsem ráda",
    "moc ráda",
    "budu ráda",
    "ráda bych",
    "ráda se připojím",
    "dobrá rada",
    "dobrá rada nad zlato",
    "díky za radu",
    "díky za pomoc",
    "další řada sedadel",
    "první řada sedadel",
    "poslední řada sedadel",
    "řada lidí",
    "řada možností",
    "řada sedadel",
    "nová řada seriálu",
    "máme čas",
    "máš čas",
    "mám čas",
    "pošlu ti",
    "pošlu vám",
    "pošlu ti pozvánku",
    "připojím se",
    "můžeme si",
    "můžeme si zavolat",
    "dneska bohužel",
    "za chvíli",
    "už se připojuji",
    "dobrý den",
    "dobré ráno",
    "dobrý večer",
    "děkuji za zprávu",
    "příliš žluťoučký kůň",
    "ty jsi",
    "můj účet",
    "to se mi líbí",
    "můžeš mi prosím",
    "můžeš mi poslat",
    "přijdu později",
    "vidím tě",
    "slyším tě",
    "nemám čas",
    "měj se",
    "co děláš",
    "jak se máš",
    "co říkáš",
    "díky za",
    "těším se",
    "ozvu se",
    "po práci",
    "zítra ráno",
    "až budu doma",
    "krásný den",
];
const GRAMMAR: &[(&str, &str)] = &[
    ("nevím zda", "nevím, zda"),
    ("řekni mi kdy", "řekni mi, kdy"),
    ("potřebuji aby", "potřebuji, aby"),
    ("jsem rád že", "jsem rád, že"),
    ("jsem ráda že", "jsem ráda, že"),
    ("chci aby", "chci, aby"),
    ("myslíš že", "myslíš, že"),
    ("napiš mi až", "napiš mi, až"),
    ("ozvi se až", "ozvi se, až"),
    ("děti si hrali", "děti si hrály"),
    ("děti si hráli", "děti si hrály"),
    ("děti běželi", "děti běžely"),
    ("děti byli", "děti byly"),
    ("děti přišli", "děti přišly"),
    ("děti chtěli", "děti chtěly"),
    ("děti šli", "děti šly"),
    ("holky přišli", "holky přišly"),
    ("holky šli", "holky šly"),
    ("kluci přišly", "kluci přišli"),
    ("kluci šly", "kluci šli"),
    ("kluci si hrály", "kluci si hráli"),
    ("by jsme mohli", "bychom mohli"),
    ("by jsme mohly", "bychom mohly"),
    ("by jsme", "bychom"),
    ("by jste", "byste"),
    ("by jsi", "bys"),
    ("by jsem", "bych"),
    ("aby jsme", "abychom"),
    ("aby jste", "abyste"),
    ("kdyby jsme", "kdybychom"),
    ("kdyby jste", "kdybyste"),
    ("by jsme si", "bychom si"),
    ("mě se líbí", "mně se líbí"),
    ("ke mě", "ke mně"),
    ("ode mně", "ode mě"),
    ("beze mně", "beze mě"),
    ("s tebou by jsme", "s tebou bychom"),
    ("máš pravdu že", "máš pravdu, že"),
    ("myslím že", "myslím, že"),
    ("doufám že", "doufám, že"),
    ("vím že", "vím, že"),
    ("nevím jestli", "nevím, jestli"),
    ("dej vědět až", "dej vědět, až"),
];
// A known subject, a bounded run of particles or time adverbs and a
// plural past tense. Reject other nouns, conjunctions and uncertain forms.
const SUBJECTS: &[(&str, char)] = &[
    ("děti", 'y'),
    ("holky", 'y'),
    ("ženy", 'y'),
    ("dívky", 'y'),
    ("kamarádky", 'y'),
    ("kluci", 'i'),
    ("muži", 'i'),
    ("chlapci", 'i'),
    ("hráči", 'i'),
    ("kamarádi", 'i'),
    ("rodiče", 'i'),
    ("auta", 'a'),
    ("města", 'a'),
    ("okna", 'a'),
    ("zvířata", 'a'),
];
const BETWEEN: &[&str] = &[
    "si",
    "se",
    "už",
    "včera",
    "dnes",
    "dneska",
    "ráno",
    "večer",
    "odpoledne",
    "vždycky",
    "pořád",
    "zase",
    "také",
    "taky",
    "spolu",
    "dlouho",
    "tam",
    "tu",
    "právě",
    "opět",
    "ještě",
    "nakonec",
    "asi",
    "pak",
    "hned",
    "doma",
    "opravdu",
    "často",
    "moc",
    "předtím",
    "potom",
    "později",
    "brzy",
    "najednou",
    "venku",
];
fn plausible_subject(before: &str, noun: &str, accents: bool) -> bool {
    if !SUBJECTS
        .iter()
        .any(|(s, _)| noun == *s || accents && fits(noun, s))
    {
        return true;
    }
    // A noun at the end of "Rodiče děti viděli" is an object. Accept
    // only a short, unambiguous lead-in since the last clause boundary.
    let prefix = before
        .rsplit(['\n', ',', '!', '?', '.', ';', ':'])
        .next()
        .unwrap_or_default();
    for (i, word) in prefix.split_whitespace().rev().enumerate() {
        if i >= 6 {
            return false;
        }
        if !word.chars().any(char::is_alphabetic) {
            continue;
        }
        let w = normalized(word);
        if !BETWEEN.iter().any(|s| *s == w || accents && fits(&w, s))
            && !matches!(w.as_str(), "že" | "když" | "jak" | "proč" | "kdy" | "kde")
        {
            return false;
        }
    }
    true
}

fn agreement(raw: &str, accents: bool) -> Option<String> {
    const STEMS: &[&str] = &[
        "byl",
        "hrál",
        "šl",
        "přišl",
        "běžel",
        "chtěl",
        "měl",
        "odešl",
        "dorazil",
        "přijel",
        "nechal",
        "dohrál",
        "zavolal",
        "přestal",
        "přečetl",
        "pozval",
        "zvládl",
        "použil",
        "domluvil",
        "nastavil",
        "zapnul",
        "vypnul",
        "řešil",
        "poslouchal",
        "povídal",
        "vyzkoušel",
        "viděl",
        "potřeboval",
        "čekal",
        "napsal",
        "začal",
        "dokončil",
        "připojil",
        "vrátil",
        "zůstal",
        "udělal",
        "mluvil",
        "řekl",
        "volal",
        "poslal",
        "skončil",
        "vyhrál",
        "prohrál",
        "pracoval",
        "slyšel",
        "četl",
        "učil",
        "smál",
        "díval",
        "potkal",
        "zapomněl",
        "trénoval",
        "stál",
        "jel",
        "spal",
        "otevřel",
        "zavřel",
    ];
    let mut parts = raw.split(' ');
    let first = parts.next()?;
    let (subject, ending) = SUBJECTS
        .iter()
        .find(|(w, _)| first == *w || accents && fits(first, w))?;
    let verb = parts.next_back()?;
    let mut output = subject.to_string();
    for middle in parts {
        // Only neutral adverbs and clitics can intervene.
        let token = BETWEEN
            .iter()
            .find(|s| **s == middle || accents && fits(middle, s))?;
        output.push(' ');
        output.push_str(token);
    }
    let old = verb.chars().last()?;
    if !matches!(old, 'i' | 'y' | 'a') || old == *ending || (old == 'a' && *ending != 'a') {
        return None;
    }
    let stem = verb.strip_suffix(old)?;
    let (negative, base) = stem.strip_prefix("ne").map_or(("", stem), |s| ("ne", s));
    let correct = STEMS
        .iter()
        .find(|s| **s == base || accents && fits(base, s))?;
    Some(format!("{output} {negative}{correct}{ending}"))
}

// Accept already-present correct diacritics. Never convert an accented
// letter to a different accented letter on an accent-only rule.
fn fits(raw: &str, form: &str) -> bool {
    raw.chars().count() == form.chars().count()
        && raw
            .chars()
            .zip(form.chars())
            .all(|(a, b)| a == b || a.is_ascii() && lexicon::fold(&b.to_string()) == a.to_string())
}

// Limit corrections to unambiguous frames. More than one grammatical
// interpretation should leave a valid word alone.
fn inflection(s: &str, before: &str) -> Option<String> {
    let (a, b) = s.split_once(' ')?;
    let fixed = match (a, b) {
        ("bez", "kamarád") => "kamaráda",
        ("bez", "mikrofon") => "mikrofonu",
        ("bez", "zvuk") => "zvuku",
        ("bez", "obraz") => "obrazu",
        ("bez", "připojení") => return None,
        ("bez", "heslo") => "hesla",
        ("bez", "pozvánka") => "pozvánky",
        ("do", "místnost") => "místnosti",
        ("do", "hovor") => "hovoru",
        ("do", "chat") => "chatu",
        ("ke", "kamarád") => "kamarádovi",
        ("s", "kamarád") => "kamarádem",
        ("s", "mikrofon") => "mikrofonem",
        // "se" can also belong to a reflexive verb ("Seká se zvuk").
        // Require an explicit noun phrase before suggesting instrumental.
        ("se", "zvuk")
            if matches!(
                before
                    .split_whitespace()
                    .next_back()?
                    .to_lowercase()
                    .as_str(),
                "problém"
                    | "problémy"
                    | "video"
                    | "obraz"
                    | "záznam"
                    | "obrazovku"
                    | "sdílení"
                    | "nahrávku"
                    | "hovor"
            ) =>
        {
            "zvukem"
        }
        ("naše", "kamarádi") => return Some("naši kamarádi".into()),
        ("moji", "kamarádky") => return Some("moje kamarádky".into()),
        (x, y)
            if x == y
                && matches!(
                    x,
                    "jsem"
                        | "jsi"
                        | "jsme"
                        | "jste"
                        | "mám"
                        | "máš"
                        | "bude"
                        | "jako"
                        | "prosím"
                        | "můžu"
                        | "můžeme"
                        | "budu"
                ) =>
        {
            return Some(x.to_owned());
        }
        _ => return None,
    };
    Some(format!("{a} {fixed}"))
}

pub(super) fn correction(d: &Draft<'_>) -> Option<Offer> {
    let o = d.options;
    if !o.smart || !(o.grammar || (o.context && o.accents)) {
        return None;
    }
    let text = d.text;
    let trimmed = text.trim_end_matches(' ');
    let end = trimmed.len();
    // A multiword mention may still be in progress even when its first
    // word is unknown. Do not repair a suffix of the possible display name.
    let segment = trimmed.rsplit(['\n', ',', '!', '?', '.', ';']).next()?;
    if let Some((before, after)) = segment.rsplit_once('@')
        && mentions::starts_here(before)
        && after.split_whitespace().take(5).count() <= 4
    {
        return None;
    }
    let mut start = end;
    let mut result = None;
    for _ in 0..7 {
        let front = trimmed[..start].trim_end_matches(' ');
        let before = front.trim_end_matches(|c: char| c.is_alphabetic() || is_combining_mark(c));
        if before.len() == front.len() || !suggest::boundary(before) {
            break;
        }
        start = before.len();
        let raw = &trimmed[start..];
        if raw.len() > 96 || raw.chars().skip(1).any(char::is_uppercase) {
            break;
        }
        let lower = normalized(raw);
        let token = lower.split_whitespace().next()?;
        if d.personal.contains(token) || cache::name_words(d.names).any(|s| s == token) {
            break;
        }
        if front.len() == end {
            continue;
        }
        if o.grammar
            && let Some(s) = inflection(&lower, before)
        {
            if protected(text, Options::default())[start..end].contains(&true) {
                return None;
            }
            return suggest::offer(
                text,
                start,
                Kind::Grammar,
                vec![case_like(raw, s) + &text[end..]],
            );
        }
        if o.grammar && !plausible_subject(before, token, o.context && o.accents) {
            continue;
        }
        if o.grammar
            && let Some(fixed) = agreement(&lower, o.accents && o.context)
        {
            if protected(text, Options::default())[start..end].contains(&true) {
                return None;
            }
            result = suggest::offer(
                text,
                start,
                Kind::Grammar,
                vec![case_like(raw, fixed) + &text[end..]],
            );
            continue;
        }
        let folded = lexicon::fold(&lower);
        let grammar = o
            .grammar
            .then(|| {
                GRAMMAR.iter().find(|(from, _)| {
                    if o.accents && o.context {
                        lexicon::fold(from) == folded && fits(&lower, from)
                    } else {
                        *from == lower
                    }
                })
            })
            .flatten();
        let (kind, fixed) = if let Some((_, fixed)) = grammar {
            (Kind::Grammar, *fixed)
        } else if o.accents
            && o.context
            && let Some(&fixed) = ACCENTS
                .iter()
                .find(|s| **s != lower && lexicon::fold(s) == folded && fits(&lower, s))
        {
            (Kind::Accent, fixed)
        } else {
            continue;
        };
        if protected(text, Options::default())[start..end].contains(&true) {
            return None;
        }
        let fixed = case_like(raw, fixed.to_owned()) + &text[end..];
        result = suggest::offer(text, start, kind, vec![fixed]);
    }
    result
}

// Short, editorially chosen completions for work, games and everyday chat.
const NEXT: &[(&str, &[&str])] = &[
    ("pošlu ti", &["pozvánku", "odkaz", "soubor"]),
    ("pošlu vám", &["pozvánku", "odkaz", "soubor"]),
    ("pošli mi", &["odkaz", "pozvánku", "soubor"]),
    ("díky za", &["pomoc", "zprávu", "pozvání"]),
    ("děkuji za", &["pomoc", "zprávu", "pozvání"]),
    ("můžeme si", &["zavolat", "zahrát", "promluvit"]),
    ("dneska bohužel", &["nestíhám", "nemůžu", "nepřijdu"]),
    ("zapnu", &["mikrofon", "kameru", "sdílení"]),
    ("vypnu", &["mikrofon", "kameru", "sdílení"]),
    ("pošli", &["odkaz", "soubor", "pozvánku"]),
    ("zahrajeme si", &["večer", "zítra", "spolu"]),
    ("přijď na", &["server", "hlas", "schůzku"]),
    ("připoj se na", &["server", "hlas", "hovor"]),
    ("potřebuju", &["pomoc", "poradit", "chvíli"]),
    ("pošli mi prosím", &["odkaz", "fotku", "pozvánku"]),
    ("máš", &["čas", "chvilku", "mikrofon"]),
    ("zítra", &["ráno", "večer", "odpoledne"]),
    ("můžu ti", &["zavolat", "pomoct", "poslat"]),
    ("zapni", &["mikrofon", "sdílení", "zvuk"]),
    ("sdílení", &["obrazovky", "souborů", "videa"]),
    ("nahraju", &["soubor", "video", "obrázek"]),
    ("dobrou", &["noc", "chuť"]),
    ("jsem na", &["cestě", "serveru", "telefonu"]),
    ("dnes", &["večer", "ráno", "odpoledne"]),
    ("mám", &["čas", "dotaz", "problém"]),
    ("ahoj", &["všem", "lidi", "kamarádi"]),
];
pub(super) fn next(before: &str) -> Option<&'static [&'static str]> {
    NEXT.iter()
        .filter(|(stem, _)| before.strip_suffix(stem).is_some_and(suggest::boundary))
        .max_by_key(|(stem, _)| stem.len())
        .map(|(_, words)| *words)
}
// Index observed bigrams and trigrams in the bundled phrases. A repeated pair
// is a stronger signal than a single occurrence. No private text enters this map.
type Grams = HashMap<String, Vec<String>>;
fn index() -> &'static Grams {
    static MAP: OnceLock<Grams> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut counts: HashMap<String, HashMap<String, usize>> = HashMap::new();
        for &(stem, endings) in suggest::PHRASES {
            for end in endings {
                let line = format!("{stem}{end}");
                for sentence in line.split([',', '!', '.', '?']) {
                    let words: Vec<_> = sentence.split_whitespace().collect();
                    for i in 1..words.len() {
                        for size in 1..=i.min(2) {
                            *counts
                                .entry(words[i - size..i].join(" "))
                                .or_default()
                                .entry(words[i].to_owned())
                                .or_default() += 1;
                        }
                    }
                }
            }
        }
        counts
            .into_iter()
            .map(|(k, list)| {
                let mut list: Vec<_> = list
                    .into_iter()
                    .filter(|(_, n)| *n >= 2 || k.contains(' '))
                    .collect();
                list.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
                (k, list.into_iter().take(6).map(|p| p.0).collect())
            })
            .collect()
    })
}
pub(super) fn grams(before: &str) -> &'static [String] {
    let mut it = before.rsplit(|c: char| !c.is_alphabetic());
    let last = it.next().unwrap_or_default();
    if last.is_empty() {
        return &[];
    }
    if let Some(prev) = it.next()
        && let Some(list) = index().get(&format!("{prev} {last}"))
        && !list.is_empty()
    {
        return list;
    }
    index().get(last).map(Vec::as_slice).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agreement_handles_word_order_and_negative_examples() {
        let personal = BTreeSet::new();
        let correct = |text: &str| {
            correction(&Draft {
                text,
                options: Options::default(),
                personal: &personal,
                names: &[],
                spaces: &[],
            })
            .filter(|o| o.kind == Kind::Grammar)
            .map(|o| format!("{}{}", &text[..o.start], o.choices[0]))
        };
        for (raw, expected) in [
            ("Já jsem jsem", "Já jsem"),
            ("Bez mikrofon", "Bez mikrofonu"),
            ("Mám problém se zvuk", "Mám problém se zvukem"),
            ("Přijdu do místnost", "Přijdu do místnosti"),
            ("Holky se domluvili", "Holky se domluvily"),
            ("Děti si včera hráli", "Děti si včera hrály"),
            ("Děti včera venku běželi", "Děti včera venku běžely"),
            ("Včera se děti vrátili", "Včera se děti vrátily"),
            ("Včera si děti hráli", "Včera si děti hrály"),
            (
                "🙂 Kluci se dnes nepřipojily",
                "🙂 Kluci se dnes nepřipojili",
            ),
            ("Kamaradky uz rano odesli", "Kamarádky už ráno odešly"),
            ("Hráči včera večer vyhrály", "Hráči včera večer vyhráli"),
            ("Auta tam stály", "Auta tam stála"),
            ("Holky už se včera vrátili ", "Holky už se včera vrátily "),
        ] {
            assert_eq!(correct(raw).as_deref(), Some(expected), "{raw}");
            assert!(correct(expected).is_none(), "{expected}");
        }
        for raw in [
            "Seká se zvuk",
            "Ztrácí se zvuk",
            "Zpožďuje se zvuk",
            "Rodiče děti viděli",
            "Rodiče včera děti viděli",
            "Kluci holky potkali",
            "Všichni děti slyšeli",
            "Děti a rodiče hráli",
            "Rodiče a děti si včera hráli",
            "Kluci i holky přišli",
            "Na děti čekali",
            "Děti, které jsme viděli",
            "Děti včera učitelé viděli",
            "Děti si hrály",
            "Kluci se včera připojili",
            "Ženy čekaly",
            "Kluci tam byla",
            "Děti\nhráli",
            "@Děti si včera hráli",
            "git děti si včera hráli",
            "\u{60}Děti si hráli",
        ] {
            assert!(correct(raw).is_none(), "{raw}");
        }
    }
}
