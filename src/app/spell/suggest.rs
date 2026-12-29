//! The spelling worker queries bundled words, phrases and explicit shortcuts.
//! No chat history or drafts are used as training data.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Word,
    Sentence,
    Fix,
    Accent,
    Grammar,
    Shortcut,
}

#[derive(Clone, Debug)]
pub(super) struct Offer {
    pub kind: Kind,
    pub(super) kinds: Vec<Kind>,
    pub start: usize,
    pub choices: Vec<String>,
}

// The text used for ranking, forgetting a preference and the button
// must agree, even when only a suffix is being inserted.
fn label_for<'a>(kind: Kind, part: &str, replacement: &'a str) -> &'a str {
    if kind == Kind::Sentence
        && let Some(s) = replacement.strip_prefix(part)
        && s.starts_with(char::is_whitespace)
    {
        return s.trim();
    }
    replacement.trim()
}
impl Offer {
    pub(super) fn label(&self, value: &str, i: usize) -> String {
        let s = &self.choices[i];
        let kind = self.at(i);
        if kind == Kind::Sentence
            && self.start == value.len()
            && !s.starts_with(char::is_whitespace)
        {
            let at = value
                .trim_end_matches(|c: char| c.is_alphabetic() || is_combining_mark(c))
                .len();
            return format!("{}{}", &value[at..], s.trim_end());
        }
        label_for(kind, value.get(self.start..).unwrap_or_default(), s).to_owned()
    }

    pub(super) fn at(&self, index: usize) -> Kind {
        self.kinds.get(index).copied().unwrap_or(self.kind)
    }
}
// Rank common chat collocations ahead of general subtitle frequencies.
// Punctuation and whitespace in the existing message are never rewritten.
const AFTER: &[(&str, &[&str])] = &[
    (
        "pošlu ti",
        &[
            "pozvánku",
            "pozvánky",
            "poznámky",
            "podklady",
            "odkaz",
            "soubor",
            "obrázek",
            "zprávu",
        ],
    ),
    (
        "pošli mi",
        &[
            "pozvánku",
            "pozvánky",
            "poznámky",
            "odkaz",
            "soubor",
            "fotku",
        ],
    ),
    ("pošlu vám", &["pozvánku", "podklady", "odkaz", "zprávu"]),
    (
        "můžeme",
        &["začít", "pokračovat", "zavolat", "spustit", "zkusit"],
    ),
    (
        "díky za",
        &["pomoc", "pozvánku", "zprávu", "upozornění", "odpověď"],
    ),
    ("děkuji za", &["zprávu", "pomoc", "odpověď", "pozvání"]),
    ("přeji", &["hezký", "příjemný", "krásný"]),
    ("dobrý", &["den", "večer", "nápad"]),
    ("zítra", &["ráno", "večer", "odpoledne", "dopoledne"]),
    ("za chvíli", &["přijdu", "zavolám", "dorazím", "začneme"]),
    ("hned po", &["práci", "obědě", "večeři", "škole"]),
    ("mám", &["čas", "chvilku", "dotaz", "problém"]),
    ("máš", &["čas", "chvilku", "minutku"]),
    ("můžu se", &["připojit", "zeptat", "přidat"]),
    ("připojím se", &["později", "hned", "večer", "zítra"]),
    ("za deset", &["minut", "vteřin"]),
    ("sdílení", &["obrazovky", "souborů", "videa"]),
    ("zapni", &["mikrofon", "sdílení", "zvuk"]),
    ("přijdu", &["později", "hned", "zítra", "večer"]),
];

// Context suffix + possible continuations. A single phrase also handles partial
// continuations ("připojím se za d…"). Prefer the longest matching context.
const TIME: &[&str] = &[" hned po práci.", " ještě dnes večer.", " za pár minut."];
const CALL: &[&str] = &[" za deset minut.", " hned, jak dorazím.", " večer v osm."];
const THANKS: &[&str] = &[" za pomoc!", " za zprávu.", " za pozvánku!"];
pub(super) const PHRASES: &[(&str, &[&str])] = &[
    ("pošlu ti pozvánku", TIME),
    // Open-ended, common Czech clauses also work in the middle of a sentence.
    ("vypadá to", &[" dobře", " na déšť", " docela dobře"]),
    ("je to", &[" v pořádku", " moc pěkné", " trochu jiné"]),
    ("to je", &[" v pohodě", " moc hezké", " dobrý nápad"]),
    ("jsem si", &[" jistý", " jistá", " to rozmyslel"]),
    (
        "si to",
        &[" ještě rozmyslím", " musím promyslet", " spolu projdeme"],
    ),
    ("se mi", &[" to líbí", " to podařilo", " to nezdá"]),
    (
        "mám to",
        &[" na starosti", " už hotové", " poslat ještě jednou?"],
    ),
    ("na tom", &[" nezáleží", " pracuju", " ještě dělám"]),
    ("jsem v", &[" práci", " pohodě", " pořádku"]),
    (
        "jsem se",
        &[" chtěl zeptat", " chtěla zeptat", " na to díval"],
    ),
    (
        "jsem to",
        &[" ještě neviděl", " ještě neviděla", " nečekal"],
    ),
    (
        "měli bychom",
        &[" to zkusit", " se domluvit", " si zavolat"],
    ),
    ("bude to", &[" v pořádku", " chvíli trvat", " mnohem lepší"]),
    ("může být", &[" ještě lepší", " trochu jinak", " i horší"]),
    ("by to", &[" bylo lepší", " mohlo fungovat", " šlo zařídit"]),
    ("by se", &[" to dalo", " to mohlo", " to mělo"]),
    ("šlo by", &[" to udělat", " se domluvit", " to i jinak?"]),
    ("mám rád", &[" tuhle hru", " dobré jídlo"]),
    ("mám ráda", &[" tuhle hru", " dobré jídlo"]),
    ("na druhou", &[" stranu"]),
    ("na poslední", &[" chvíli"]),
    ("v poslední", &[" době", " minutě"]),
    ("v každém", &[" případě"]),
    ("v žádném", &[" případě"]),
    ("v současné", &[" době", " verzi"]),
    ("ve volném", &[" čase"]),
    ("co nejdřív", &[" se ozvu", " ti napíšu"]),
    (
        "podle mě",
        &[" je to dobře", " to dává smysl", " to bude fungovat"],
    ),
    ("k tomu", &[" ještě něco", " nemám co dodat"]),
    ("dá se", &[" to udělat", " to vyřešit", " to opravit"]),
    (
        "těším se na",
        &[" další hru.", " příště", " naši spolupráci"],
    ),
    ("o víkendu", &[" budu doma", " mám čas", " se ozvu"]),
    ("uvidíme se v", &[" pátek", " pondělí", " sobotu"]),
    ("dobré ráno", &[", jak se máš?", ", přeji hezký den!"]),
    ("jak se", &[" máš?", " ti daří?", " to dělá?"]),
    ("jak to", &[" vypadá?", " dopadlo?", " myslíš?"]),
    ("co takhle", &[" dnes večer?", " zítra ráno?", " v osm?"]),
    ("kdy máš", &[" čas?", " volno?", " pauzu?"]),
    ("dnes večer", &[" budu doma.", " můžeme hrát.", " mám čas."]),
    ("zítra ráno", &[" ti zavolám.", " se ozvu.", " mám čas."]),
    ("máš chvíli", &[" na hovor?", " na krátkou schůzku?"]),
    ("díky moc", &[" za pomoc!", " za zprávu!", " za všechno!"]),
    ("díky za pomoc", &[" a hezký den!", ", moc si toho vážím."]),
    ("děkuji za", &[" zprávu.", " pomoc.", " odpověď."]),
    ("není", &[" zač!", " problém.", " to potřeba."]),
    (
        "můžeme se",
        &[" domluvit na zítra?", " sejít večer?", " připojit?"],
    ),
    ("domluvíme se", &[" zítra.", " později.", " večer."]),
    ("potkáme se", &[" v osm?", " zítra?", " večer?"]),
    ("uvidíme se", &[" zítra.", " večer.", " za chvíli."]),
    ("jsem na", &[" cestě.", " telefonu.", " serveru."]),
    ("budu mít", &[" čas večer.", " zpoždění.", " chvíli čas."]),
    ("už jdu", &[", za chvíli jsem tam.", ", počkej na mě."]),
    ("počkej", &[" prosím chvíli.", " na mě.", " ještě minutku."]),
    ("teď nemůžu", &[", ozvu se později.", ", jsem v práci."]),
    ("ozvi se", &[", až budeš mít čas.", ", až dorazíš."]),
    ("zavolám ti", TIME),
    ("napíšu ti", TIME),
    ("pošlu vám odkaz", TIME),
    ("pošlu ti fotku", TIME),
    ("pošlu ti zprávu", TIME),
    (
        "mám problém",
        &[" s připojením.", " se zvukem.", " s mikrofonem."],
    ),
    ("nejde mi", &[" mikrofon.", " zvuk.", " sdílení obrazovky."]),
    ("nefunguje mi", &[" zvuk.", " mikrofon.", " připojení."]),
    (
        "můžeš prosím",
        &[
            " zapnout mikrofon?",
            " poslat odkaz?",
            " zopakovat poslední větu?",
        ],
    ),
    ("slyšíš mě", &[" dobře?", " teď?"]),
    ("vidíš", &[" moji obrazovku?", " to taky?"]),
    ("pošli odkaz", &[" do chatu.", " na server."]),
    (
        "zapni prosím",
        &[" mikrofon.", " sdílení obrazovky.", " kameru."],
    ),
    ("vypnu", &[" mikrofon.", " sdílení obrazovky."]),
    ("restartuju", &[" počítač.", " aplikaci.", " hru."]),
    ("za jak dlouho", &[" přijdeš?", " se připojíš?", " začneš?"]),
    ("kdo se", &[" přidá?", " připojí?", " chce přidat?"]),
    ("kdo má", &[" čas?", " chuť si zahrát?", " odkaz?"]),
    ("zahrajeme si", &[" večer?", " ještě jednou?", " spolu?"]),
    (
        "dáme si",
        &[" ještě jednu hru?", " pauzu?", " krátký hovor?"],
    ),
    ("půjdu", &[" spát.", " za chvíli.", " na chvíli pryč."]),
    ("musím", &[" jít.", " už končit.", " na chvíli pryč."]),
    ("zatím ahoj", &[", měj se hezky!", ", ozvu se zítra."]),
    ("pošlu vám pozvánku", TIME),
    ("pošlu ti odkaz", TIME),
    ("pošlu ti to", TIME),
    ("dám ti vědět", TIME),
    ("dám vám vědět", TIME),
    ("ozvu se", TIME),
    ("připojím se", &[" za chvíli.", " večer.", " později."]),
    ("můžeme si", &[" zavolat?", " zahrát večer?", " promluvit?"]),
    ("dneska bohužel", &[" nestíhám.", " nemůžu.", " nepřijdu."]),
    ("díky za", &[" pomoc!", " zprávu.", " pozvání!"]),
    (
        "pošlu ti soubor",
        &[" do chatu.", " za chvíli.", " zítra ráno."],
    ),
    ("zapnu sdílení", &[" obrazovky.", " za chvíli."]),
    ("můžeme hrát", &[" spolu.", " dnes večer?", " zítra?"]),
    (
        "můžu ti",
        &[" zavolat?", " poslat pozvánku?", " nějak pomoct?"],
    ),
    (
        "připoj se",
        &[" na server.", " do hovoru.", " až budeš mít čas."],
    ),
    ("už jsem", &[" na cestě.", " doma.", " ve hře."]),
    (
        "nemám",
        &[" teď čas.", " zapnutý mikrofon.", " dneska čas."],
    ),
    (
        "za chvíli",
        &[" jsem zpátky.", " se připojím.", " ti zavolám."],
    ),
    ("po práci", &[" se připojím.", " ti zavolám."]),
    ("budu tam", CALL),
    ("jsem zpátky", &[", můžeme pokračovat.", ", jste tu ještě?"]),
    (
        "přijdu",
        &[" o pár minut později.", " kolem osmé.", " hned po práci."],
    ),
    (
        "dorazím",
        &[" za chvíli.", " o deset minut později.", " večer."],
    ),
    (
        "pošlu ti",
        &[
            " pozvánku na večer.",
            " odkaz do chatu.",
            " soubor do chatu.",
        ],
    ),
    (
        "pošli mi",
        &[" prosím pozvánku.", " odkaz do chatu.", " prosím zprávu."],
    ),
    (
        "můžeš mi",
        &[" poslat pozvánku?", " zavolat?", " prosím pomoct?"],
    ),
    (
        "můžu se",
        &[" připojit?", " na něco zeptat?", " přidat později?"],
    ),
    (
        "můžeš",
        &[
            " mi poslat odkaz?",
            " se teď připojit?",
            " zapnout mikrofon?",
        ],
    ),
    (
        "můžeme",
        &[" začít v osm.", " si zavolat večer?", " to probrat zítra."],
    ),
    ("kdy se", &[" připojíš?", " ti to hodí?", " potkáme?"]),
    ("kdy budeš", &[" mít čas?", " doma?", " online?"]),
    (
        "máš čas",
        &[" dnes večer?", " na krátký hovor?", " zítra ráno?"],
    ),
    ("mám čas", &[" dnes večer.", " až zítra.", " po práci."]),
    (
        "dneska",
        &[
            " se připojím později.",
            " můžeme začít v osm.",
            " mám čas večer.",
        ],
    ),
    ("zítra", &[" se ozvu.", " to pošlu.", " to probereme."]),
    ("těším se", &[" na večer!", " na tebe.", " na další hru."]),
    ("dobrý den", &[", mám dotaz.", ", děkuji za zprávu."]),
    ("dobrý", &[" den, mám dotaz.", " večer."]),
    ("dobrou", &[" noc!", " chuť!"]),
    ("hezký", &[" zbytek dne!", " večer!", " víkend!"]),
    ("děkuji", THANKS),
    ("děkuju", THANKS),
    ("díky", THANKS),
    ("moc díky", THANKS),
    ("ahoj", &[", jak se máš?", ", máš chvíli?", ", jsem tu."]),
    ("čau", &[", jak se vede?", ", připojíš se?"]),
    (
        "jasně",
        &[", pošlu ti pozvánku.", ", platí.", ", budu tam."],
    ),
    ("super", &[", díky!", ", tak platí.", ", těším se!"]),
    (
        "omlouvám se",
        &[", dorazím později.", ", dnes to nestihnu."],
    ),
    ("promiň", &[", nestíhám.", ", ozvu se později."]),
    ("nevadí", &[", zkusíme to zítra.", ", počkám."]),
    (
        "dej mi vědět",
        &[
            ", až budeš mít čas.",
            ", až budeš doma.",
            ", jak to dopadlo.",
        ],
    ),
    ("jsem tady", &[", můžeme začít.", ", slyšíte mě?"]),
    ("ještě chvilku", &[", hned jsem tam.", ", prosím."]),
    ("slyšíte mě", &[" dobře?", " teď?"]),
    ("vidíte", &[" to taky?"]),
    ("zapnu", &[" sdílení obrazovky.", " mikrofon."]),
    (
        "zkus",
        &[
            " se znovu připojit.",
            " zapnout mikrofon.",
            " to prosím znovu.",
        ],
    ),
    ("zatím", &[" se měj!", " ahoj!"]),
    ("měj se", &[" hezky!", " krásně!"]),
];

pub(super) fn boundary(s: &str) -> bool {
    s.is_empty() || s.ends_with(|c: char| c.is_whitespace() || ",;!?….".contains(c))
}

fn sentences(line: &str) -> Vec<String> {
    let mut best = 0;
    let mut matches = Vec::new();
    for &(stem, ends) in PHRASES {
        let Some((before, tail)) = line.rsplit_once(stem) else {
            continue;
        };
        if !boundary(before) || stem.len() <= best {
            continue;
        }
        let mut it = ends
            .iter()
            .filter_map(|s| s.strip_prefix(tail))
            .filter(|s| !s.trim().is_empty())
            .peekable();
        if it.peek().is_some() {
            best = stem.len();
            matches.clear();
            matches.extend(it.take(3).map(str::to_owned));
        }
    }
    matches
}

fn ranked(prefix: &str, before: &str, options: Options, cancel: &impl Fn() -> bool) -> Vec<String> {
    let mut found = Vec::with_capacity(3);
    for &(stem, words) in AFTER {
        if before.strip_suffix(stem).is_some_and(boundary) {
            found.extend(
                words
                    .iter()
                    .filter(|w| w.starts_with(prefix) && **w != prefix)
                    .take(3)
                    .map(|w| w.to_string()),
            );
            if found.len() == 3 {
                return found;
            }
            break;
        }
    }
    if options.smart {
        let terms = [
            "bitwave",
            "mikrofon",
            "reproduktor",
            "sluchátka",
            "aktualizace",
            "připojení",
            "server",
            "restart",
            "ovladače",
            "snímek",
            "rozlišení",
            "klávesnice",
            "sdílení",
            "multiplayer",
            "gamepad",
            "hráči",
            "herní",
            "stream",
            "streamování",
            "programování",
            "instalátor",
            "repozitář",
            "kompilace",
            "přihlášení",
            "nastavení",
            "soubor",
            "soubory",
            "záloha",
            "kvalita",
            "pozvánka",
            "prohlížeč",
            "konfigurace",
            "screenshot",
            "synchronizace",
            "přenos",
            "hrajeme",
            "zahrát",
            "klávesová",
            "zkratka",
        ];
        for w in czech::next(before)
            .unwrap_or_default()
            .iter()
            .copied()
            .chain(czech::grams(before).iter().map(String::as_str))
            .chain(terms.into_iter().filter(|_| prefix.chars().count() >= 4))
        {
            if w != prefix
                && (w.starts_with(prefix)
                    || options.accents && prefix.is_ascii() && lexicon::fold(w).starts_with(prefix))
                && !found.iter().any(|s| s == w)
            {
                found.push(w.to_owned());
                if found.len() == 3 {
                    return found;
                }
            }
        }
    }
    usage::extend(&mut found, prefix, before, options, cancel);
    found
}

pub(super) fn offer(
    text: &str,
    start: usize,
    kind: Kind,
    mut choices: Vec<String>,
) -> Option<Offer> {
    let left = CHAT_LIMIT.checked_sub(text[..start].chars().count())?;
    choices.retain(|s| !s.trim().is_empty() && s.chars().count() <= left && s != &text[start..]);
    choices.truncate(8);
    (!choices.is_empty()).then_some(Offer {
        kind,
        kinds: vec![],
        start,
        choices,
    })
}

pub(super) fn eligible_tail(text: &str, mask: &[bool]) -> Option<usize> {
    let start = text
        .trim_end_matches(|c: char| c.is_alphabetic() || is_combining_mark(c))
        .len();
    let last = text.trim_end().len().checked_sub(1)?;
    (!mask[start.min(last)..].contains(&true)).then_some(start)
}

#[cfg(test)]
fn predict(
    draft: &Draft<'_>,
    marks: &[Mark],
    start: usize,
    cancel: &impl Fn() -> bool,
) -> Option<Offer> {
    predict_ranked(draft, marks, start, &personal::Ranking::default(), cancel)
}
pub(super) fn predict_ranked(
    draft: &Draft<'_>,
    marks: &[Mark],
    start: usize,
    ranking: &personal::Ranking,
    cancel: &impl Fn() -> bool,
) -> Option<Offer> {
    let mut result = compute(draft, marks, start, ranking, cancel)?;
    if cancel() {
        return None;
    }
    result
        .choices
        .truncate(draft.options.limit.clamp(1, 3) as usize);
    Some(result)
}
fn compute(
    draft: &Draft<'_>,
    marks: &[Mark],
    start: usize,
    ranking: &personal::Ranking,
    cancel: &impl Fn() -> bool,
) -> Option<Offer> {
    let text = draft.text;
    let opt = draft.options;
    if !opt.enabled
        || !opt.suggestions
        || text.is_empty()
        || cancel()
        || text.chars().count() >= CHAT_LIMIT
    {
        return None;
    }
    let line = text.rsplit('\n').next()?;
    // The room mention picker owns all words of a name in progress.
    if let Some((before, partial)) = line.rsplit_once('@')
        && mentions::starts_here(before)
        && partial.len() < 256
    {
        let prefix = normalized(partial);
        if draft
            .names
            .iter()
            .any(|n| normalized(n).starts_with(&prefix))
        {
            return None;
        }
    }
    let token = line.rsplit(char::is_whitespace).next()?;
    if line.trim().is_empty()
        || token.contains(['@', '/', '\\', '#', '_', '.', ':', '`'])
        || line.ends_with('\t')
    {
        return None;
    }
    let part = text.get(start..)?;
    if !boundary(&text[..start])
        || part.chars().count() > 40
        || part.chars().skip(1).any(char::is_uppercase)
    {
        return None;
    }
    // Bounded suffix is sufficient even with a long, single-line message.
    let tail = &line[line.ceil_char_boundary(line.len().saturating_sub(180))..];
    let context = normalized(tail);
    let lower = normalized(part);
    if !part.is_empty()
        && (draft.personal.contains(&lower)
            || lower == "bitwave"
            || cache::name_words(draft.names).any(|word| word == lower))
    {
        return None;
    }
    if opt.smart
        && !lower.is_empty()
        && let Some(expanded) = ranking.shortcut(&lower)
    {
        return offer(text, start, Kind::Shortcut, vec![expanded.clone()]);
    }
    if let Some(item) = czech::correction(draft) {
        return Some(item);
    }
    let use_context = opt.smart && opt.context;
    let before = if use_context {
        context.strip_suffix(&lower)?.trim_end()
    } else {
        ""
    };
    let count = part.chars().count();
    let mark = marks.last().filter(|m| m.bytes == (start..text.len()));
    let contextual = opt.words
        && count >= 2
        && AFTER.iter().any(|(stem, words)| {
            before.strip_suffix(stem).is_some_and(boundary)
                && words
                    .iter()
                    .any(|word| word.starts_with(&lower) && *word != lower)
        });
    let mut list = Vec::<(i32, Kind, String)>::new();
    let left = CHAT_LIMIT.checked_sub(text[..start].chars().count())?;
    // One edit range, one stable ranking for all sources. No rule rewrites
    // an already typed prefix unless explicitly confirmed as an edit.
    let mut add = |score: i32, kind: Kind, s: String| {
        if s.trim().is_empty() || s == part || s.chars().count() > left {
            return;
        }
        let weight = score
            + ranking.bonus(label_for(kind, part, &s))
            + if matches!(kind, Kind::Word | Kind::Sentence) {
                (s.chars().count().saturating_sub(count).min(10) / 3) as i32
            } else {
                0
            };
        if let Some(e) = list.iter_mut().find(|e| e.2 == s) {
            if weight > e.0 {
                *e = (weight, kind, s)
            }
        } else {
            list.push((weight, kind, s));
        }
    };
    if opt.smart && opt.sentences {
        if context.chars().count() >= 3 && line == tail {
            for phrase in ranking.favorites() {
                if let Some(rest) = normalized(phrase).strip_prefix(&context)
                    && !rest.is_empty()
                {
                    let end: String = phrase.chars().skip(context.chars().count()).collect();
                    add(590, Kind::Sentence, format!("{part}{end}"));
                }
            }
        }
        if use_context
            && opt.use_activity
            && let Some(s) = ranking.activity.continuation(&context)
        {
            add(550, Kind::Sentence, format!("{part}{s}"));
        }
        for (i, s) in sentences(&context).into_iter().enumerate() {
            add(405 - i as i32 * 8, Kind::Sentence, format!("{part}{s}"));
        }
        for (i, s) in phrases::templates(&context, cancel).into_iter().enumerate() {
            add(365 - i as i32 * 7, Kind::Sentence, format!("{part}{s}"));
        }
    }
    if use_context && opt.words && part.is_empty() && line.ends_with(' ') {
        for (i, s) in czech::next(before).unwrap_or_default().iter().enumerate() {
            add(455 - i as i32 * 12, Kind::Word, s.to_string());
        }
        for (i, s) in czech::grams(before).iter().enumerate() {
            add(257 - i as i32 * 8, Kind::Word, s.clone());
        }
        for (i, s) in usage::next(before).into_iter().enumerate() {
            add(258 - i as i32 * 9, Kind::Word, s);
        }
        if opt.sentences {
            for (i, s) in usage::phrases(before).into_iter().enumerate() {
                add(268 - i as i32 * 5, Kind::Sentence, s);
            }
        }
    }
    if let Some(m) = mark
        && opt.accents
    {
        for (i, s) in m.accents.iter().take(6).enumerate() {
            let bonus = usage::association(before, s);
            add(
                345 + bonus - i as i32 * 6,
                Kind::Accent,
                case_like(part, s.clone()),
            );
        }
    }
    if opt.words
        && count >= 2
        && (contextual
            || mark.is_some()
            || count < 4
            || !opt.typos
            || opt.smart && (count >= 5 || dictionary().frequency(&lower) < 5000))
    {
        for (i, w) in ranked(&lower, before, opt, cancel).into_iter().enumerate() {
            let base = if contextual {
                475
            } else if count <= 3 {
                329
            } else {
                265
            };
            let bonus = if contextual {
                0
            } else {
                usage::association(before, &w).min(30)
            };
            add(base + bonus - i as i32 * 9, Kind::Word, case_like(part, w));
        }
    }
    if mark.is_some_and(|m| m.accents.is_empty())
        && opt.typos
        && (3..=22).contains(&count)
        && !cancel()
    {
        let fixes = if opt.smart {
            repair::candidates(&lower, before, opt, cancel)
        } else {
            vec![]
        };
        let fallback = fixes.is_empty();
        for (w, score) in fixes {
            add(score, Kind::Fix, case_like(part, w));
        }
        if fallback && list.is_empty() && !cancel() {
            return offer(
                text,
                start,
                Kind::Fix,
                dictionary()
                    .live_typos(&canonical(part), cancel)
                    .into_iter()
                    .map(|w| case_like(part, w))
                    .collect(),
            );
        }
    }
    if cancel() {
        return None;
    }
    list.sort_by_key(|e| std::cmp::Reverse(e.0));
    list.truncate(opt.limit.clamp(1, 3) as usize);
    let kind = list.first()?.1;
    let suffix = kind == Kind::Sentence
        && list
            .iter()
            .all(|e| e.1 == Kind::Sentence && e.2.starts_with(part));
    let mut kinds = Vec::new();
    let mut choices = Vec::new();
    for (_, k, s) in list {
        kinds.push(k);
        choices.push(if suffix {
            s[part.len()..].to_owned()
        } else {
            s
        });
    }
    Some(Offer {
        kind,
        kinds,
        choices,
        start: if suffix { text.len() } else { start },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn get(text: &str, opt: Options) -> Option<Offer> {
        let personal = BTreeSet::from(["volitelne".into()]);
        let names = ["Novák".into()];
        let report = analyze(text, opt, &personal, &names, None, || false);
        let draft = Draft {
            text,
            options: opt,
            personal: &personal,
            names: &names,
            spaces: &[],
        };
        predict(&draft, &report.marks, report.tail?, &|| false)
    }
    #[test]
    fn word_sentence_fix_and_progressive_tail() {
        for (text, kind, after) in [
            (
                "Jasně, pošlu ti poz",
                Kind::Word,
                "Jasně, pošlu ti pozvánku",
            ),
            (
                "Pošlu ti pozvánku",
                Kind::Sentence,
                "Pošlu ti pozvánku hned po práci.",
            ),
            (
                "Pošlu ti pozvánku hn",
                Kind::Sentence,
                "Pošlu ti pozvánku hned po práci.",
            ),
            ("Můžeme začít v ", Kind::Sentence, "Můžeme začít v osm."),
            ("Máš čas", Kind::Sentence, "Máš čas dnes večer?"),
            ("🙂 Prosím prijdu", Kind::Accent, "🙂 Prosím přijdu"),
            (
                "Jasně, pošlu ti pozvnaku",
                Kind::Fix,
                "Jasně, pošlu ti pozvánku",
            ),
            ("Díky za pom", Kind::Word, "Díky za pomoc"),
            (
                "Dnes\nPřipojím se",
                Kind::Sentence,
                "Dnes\nPřipojím se za chvíli.",
            ),
        ] {
            let item = get(text, Options::default()).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(item.kind, kind, "{text} {item:?}");
            assert_eq!(
                format!("{}{}", &text[..item.start], item.choices[0]),
                after,
                "{item:?}"
            );
            assert!(item.choices.len() <= 3);
        }
        let item = get("Jasně, pošlu ti poz", Options::default()).unwrap();
        assert_eq!(item.choices, ["pozvánku", "pozvánky", "poznámky"]);
        let short = get("ahj", Options::default()).unwrap();
        assert!(short.choices.iter().any(|w| w == "ahoj"), "{short:?}");
        assert!(
            dictionary()
                .typos_while("pozvnaku", false, &|| true)
                .is_empty()
        );
        let dict = get("neskutečn", Options::default()).unwrap();
        assert!(dict.choices.iter().all(|w| w.starts_with("neskutečn")));
    }
    #[test]
    fn completion_and_spelling_can_coexist() {
        let choices = get("jakko", Options::default()).unwrap().choices;
        assert!(
            choices.iter().any(|s| s.starts_with("jakko")) && choices.iter().any(|s| s == "jako"),
            "{choices:?}"
        );
        let opt = Options {
            typos: false,
            ..Default::default()
        };
        assert!(
            !get("jakko", opt)
                .unwrap()
                .choices
                .iter()
                .any(|s| s == "jako")
        );
    }
    #[test]
    fn names_stay_safe_even_with_manual_name_checking() {
        let names = [
            "Petr Novák".into(),
            "Anna-Poz".into(),
            "Prijdu".into(),
            "Darja-De\u{30c}kuji".into(),
        ];
        let opt = Options {
            auto_accents: true,
            skip_names: false,
            ..Default::default()
        };
        let personal = BTreeSet::new();
        let checked = analyze("Prijdu ", opt, &personal, &names, Some(7), || false);
        assert!(checked.corrections.is_empty());
        assert!(!checked.marks.is_empty());
        for text in ["Pošlu ti poz", "@Petr no", "Děkuji"] {
            let draft = Draft {
                text,
                options: opt,
                personal: &personal,
                names: &names,
                spaces: &[],
            };
            assert!(
                predict(
                    &draft,
                    &[],
                    eligible_tail(text, &protected(text, Options::default())).unwrap(),
                    &|| false
                )
                .is_none()
            );
        }
        let text = "@Petr Novák, pošlu ti poz";
        let draft = Draft {
            text,
            options: opt,
            personal: &personal,
            names: &names[..1],
            spaces: &[],
        };
        assert_eq!(
            predict(
                &draft,
                &[],
                eligible_tail(text, &protected(text, Options::default())).unwrap(),
                &|| false
            )
            .unwrap()
            .choices[0],
            "pozvánku"
        );
    }
    #[test]
    fn discarded_utf8_offsets_never_reach_the_worker() {
        let text = "děkují ";
        let personal = BTreeSet::new();
        let draft = Draft {
            text,
            options: Options::default(),
            personal: &personal,
            names: &[],
            spaces: &[],
        };
        for stale in ["dekuji ".len(), text.len() + 1] {
            assert!(predict(&draft, &[], stale, &|| false).is_none());
        }
    }
    #[test]
    fn live_typos_cancel_and_fall_back() {
        let d = dictionary();
        assert!(d.live_typos("pozvnaku", &|| true).is_empty());
        for (raw, expected) in [
            ("pozvnaku", "pozvánku"),
            ("ahojj", "ahoj"),
            ("dnesak", "dneska"),
            ("ahj", "ahoj"),
        ] {
            let words = d.live_typos(raw, &|| false);
            assert!(words.iter().any(|w| w == expected), "{raw} {words:?}");
        }
    }
    #[test]
    fn warm_prediction_cost_on_long_czech_drafts() {
        let mut cache = Cache::default();
        let personal = BTreeSet::new();
        let opts = Options::default();
        let prefix = "Zítra se potkáme v osm hodin.\n".repeat(500);
        for tail in ["neskutečn", "Pošlu ti pozvánku hn", "pozvnaku"] {
            let text = format!("{prefix}{tail}");
            let draft = || Draft {
                text: &text,
                options: opts,
                personal: &personal,
                names: &[],
                spaces: &[],
            };
            let mut timings = Vec::new();
            for _ in 0..21 {
                let started = Instant::now();
                let report = cache.review(draft(), || false);
                let options = predict(&draft(), &report.marks, report.tail.unwrap(), &|| false);
                timings.push(started.elapsed());
                let offer = options.expect("completion for long draft");
                assert!(offer.choices.len() <= 3);
            }
            timings.remove(0);
            timings.sort();
            println!(
                "SUGGEST890 {} chars, '{tail}', warm median {:?}",
                text.chars().count(),
                timings[10]
            );
        }
    }

    #[test]
    fn czech_context_next_words_and_controls() {
        let opt = Options::default();
        for (s, expected) in [
            ("Mam te rada", "Mám tě ráda"),
            ("Dobra rada", "Dobrá rada"),
            ("Dalsi rada sedadel", "Další řada sedadel"),
            ("Deti si hrali", "Děti si hrály"),
            ("By jsme mohli", "Bychom mohli"),
            ("Děti si hráli ", "Děti si hrály "),
            ("🙂 myslím že", "🙂 myslím, že"),
            ("Můžeme si ", "Můžeme si zavolat"),
            ("Připojím se", "Připojím se za chvíli."),
            ("Pošlu ti ", "Pošlu ti pozvánku"),
            ("Dneska bohužel ", "Dneska bohužel nestíhám"),
            ("Díky za ", "Díky za pomoc"),
        ] {
            let result = get(s, opt).unwrap_or_else(|| panic!("{s}"));
            assert_eq!(
                format!("{}{}", &s[..result.start], result.choices[0]),
                expected,
                "{s} {result:?}"
            );
        }
        for s in [
            "Dobrá rada",
            "Děti si hrály",
            "git Dalsi rada sedadel",
            "@Dalsi rada sedadel",
            "\u{60}Dobra rada",
            "Dobra\nrada",
            "https://test.cz/rada",
        ] {
            assert!(
                !get(s, opt).is_some_and(|o| matches!(o.kind, Kind::Grammar | Kind::Accent)
                    && o.start < s.rfind(' ').unwrap_or_default()),
                "{s}"
            );
        }
        assert!(
            !get(
                "By jsme mohli",
                Options {
                    grammar: false,
                    ..opt
                }
            )
            .is_some_and(|o| o.kind == Kind::Grammar)
        );
        assert!(
            get(
                "Pošlu ti ",
                Options {
                    smart: false,
                    ..opt
                }
            )
            .is_none()
        );
        assert_eq!(
            get("Pošlu ti ", Options { limit: 1, ..opt })
                .unwrap()
                .choices
                .len(),
            1
        );
    }
    #[test]
    fn mandatory_exclusions_settings_and_limits() {
        let opt = Options {
            skip_links: false,
            skip_code: false,
            skip_names: false,
            ..Default::default()
        };
        for s in [
            "https://test.cz/poz",
            "src/poz",
            "a@prijdu",
            "@poz",
            "git checkout poz",
            "Novák",
            "volitelne",
            "BitWave",
            "POZ",
            "`poz",
            "[popis](https://site.test/a",
            "let foo = prijdu",
            "12poz",
            "ahoj\n",
            "slovo_poz",
            "C:\\Data\\poz",
            "pošlu ti pozvánku\n",
        ] {
            assert!(get(s, opt).is_none(), "{s}");
        }
        for (s, opt) in [
            (
                "pošlu ti poz",
                Options {
                    suggestions: false,
                    ..opt
                },
            ),
            (
                "Díky",
                Options {
                    sentences: false,
                    ..opt
                },
            ),
            (
                "neskutečn",
                Options {
                    words: false,
                    typos: false,
                    ..opt
                },
            ),
            (
                "pozvnaku",
                Options {
                    words: false,
                    typos: false,
                    ..opt
                },
            ),
            (
                "prijdu",
                Options {
                    words: false,
                    accents: false,
                    ..opt
                },
            ),
        ] {
            assert!(get(s, opt).is_none(), "{s}")
        }
        let text = format!("{} pošlu ti poz", "🙂".repeat(CHAT_LIMIT - 13));
        assert!(get(&text, opt).is_none());
    }
}
