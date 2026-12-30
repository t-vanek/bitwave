//! Reverse lookup for the bundled Czech Hunspell data, not a general .aff parser.
//! Index only stems, not millions of expanded forms. Always recheck the full
//! folded spelling, flags and original (accent-sensitive) rule condition.
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    sync::OnceLock,
};

// These large tables are also read by the dictionary exporter.
pub(super) static WORDS: &str = include_str!("../../../vendor/cs_CZ/cs_CZ.dic");
pub(super) static RULES: &str = include_str!("../../../vendor/cs_CZ/cs_CZ.aff");
pub(super) const LICENSE: &str = include_str!("../../../vendor/cs_CZ/README_cs.txt");

pub(super) static COUNTS: &str = include_str!("../../../vendor/cs_CZ/cs_50k.txt");
pub(super) const ATTRIBUTION: &str = include_str!("../../../vendor/cs_CZ/FREQUENCY.md");

pub(super) fn fold(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'á' => 'a',
            'č' => 'c',
            'ď' => 'd',
            'é' | 'ě' => 'e',
            'í' => 'i',
            'ň' => 'n',
            'ó' => 'o',
            'ř' => 'r',
            'š' => 's',
            'ť' => 't',
            'ú' | 'ů' => 'u',
            'ý' => 'y',
            'ž' => 'z',
            _ => c,
        })
        .collect()
}
fn key(s: &str) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

struct Rule {
    folded_strip: String,
    flag: char,
    strip: &'static str,
    add: &'static str,
    next: &'static str,
    condition: Vec<&'static str>,
}
impl Rule {
    fn apply(&self, stem: &str) -> Option<String> {
        let mut chars = stem.chars().rev();
        for part in self.condition.iter().rev() {
            let c = chars.next()?;
            let ok = if let Some(excluded) = part.strip_prefix('^') {
                !excluded.contains(c)
            } else {
                *part == "." || part.contains(c)
            };
            if !ok {
                return None;
            }
        }
        let root = stem.strip_suffix(self.strip)?;
        (!root.is_empty()).then(|| format!("{root}{}", self.add))
    }
}
pub(super) struct Dictionary {
    index: Vec<(u64, u32)>,
    prefixes: Vec<(char, &'static str, String)>,
    suffixes: HashMap<String, Vec<Rule>>,
    max_suffix: usize,
    replacements: Vec<(&'static str, &'static str)>,
    frequency: HashMap<&'static str, u32>,
}
#[derive(Default)]
struct Matches {
    words: Vec<String>,
    hidden: HashSet<String>,
    forbidden: HashSet<String>,
}

pub(super) fn dictionary() -> &'static Dictionary {
    static DATA: OnceLock<Dictionary> = OnceLock::new();
    DATA.get_or_init(Dictionary::new)
}
impl Dictionary {
    fn new() -> Self {
        let mut index = Vec::with_capacity(262144);
        for line in WORDS.lines().skip(1) {
            let base = line.split('/').next().unwrap();
            let offset = (line.as_ptr() as usize - WORDS.as_ptr() as usize) as u32;
            index.push((key(&fold(&base.to_lowercase())), offset));
        }
        index.sort_unstable();
        let mut d = Self {
            index,
            prefixes: Vec::new(),
            suffixes: HashMap::new(),
            max_suffix: 0,
            replacements: Vec::new(),
            frequency: COUNTS
                .lines()
                .filter_map(|line| {
                    let (word, n) = line.rsplit_once(' ')?;
                    Some((word, n.parse().ok()?))
                })
                .collect(),
        };
        for line in RULES.lines() {
            if let Some(pair) = line.strip_prefix("REP ")
                && let Some((from, to)) = pair.split_once(' ')
            {
                d.replacements.push((from, to));
            }
            let mut fields = line.split('#').next().unwrap().split_whitespace();
            let (Some(kind @ ("SFX" | "PFX")), Some(flag), Some(strip), Some(add), Some(mut cond)) = (
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
            ) else {
                continue;
            };
            let flag = flag.chars().next().unwrap();
            let (add, next) = add.split_once('/').unwrap_or((add, ""));
            let add = if add == "0" { "" } else { add };
            if kind == "PFX" {
                debug_assert!(strip == "0" && cond == ".");
                d.prefixes.push((flag, add, fold(add)));
                continue;
            }
            let mut condition = Vec::new();
            while !cond.is_empty() {
                if let Some(group) = cond.strip_prefix('[') {
                    let (set, rest) = group.split_once(']').unwrap();
                    condition.push(set);
                    cond = rest;
                } else {
                    let (letter, rest) = cond.split_at(cond.chars().next().unwrap().len_utf8());
                    condition.push(letter);
                    cond = rest;
                }
            }
            let folded = fold(add);
            d.max_suffix = d.max_suffix.max(folded.len());
            d.suffixes.entry(folded).or_default().push(Rule {
                folded_strip: if strip == "0" {
                    String::new()
                } else {
                    fold(strip)
                },
                flag,
                strip: if strip == "0" { "" } else { strip },
                add,
                next,
                condition,
            });
        }
        d
    }
    fn stems(
        &self,
        base: &str,
        prefix: Option<(char, &str)>,
        inner: Option<&Rule>,
        outer: Option<&Rule>,
        hits: &mut Matches,
    ) {
        let hash = key(base);
        let start = self.index.partition_point(|(h, _)| *h < hash);
        for &(h, i) in &self.index[start..] {
            if h != hash {
                break;
            }
            let entry = WORDS[i as usize..].lines().next().unwrap();
            let (stem, flags) = entry.split_once('/').unwrap_or((entry, ""));
            if prefix.is_some_and(|(p, _)| {
                !flags.contains(p) && !inner.is_some_and(|r| r.next.contains(p))
            }) || inner.is_some_and(|r| !flags.contains(r.flag))
            {
                continue;
            }
            let mut form = stem.to_owned();
            if fold(&form.to_lowercase()) != base {
                continue;
            }
            if let Some(rule) = inner {
                let Some(next) = rule.apply(&form) else {
                    continue;
                };
                form = next;
            }
            if let Some(rule) = outer {
                let Some(next) = rule.apply(&form) else {
                    continue;
                };
                form = next;
            }
            if let Some((_, p)) = prefix {
                form.insert_str(0, p)
            }
            if flags.contains('q') {
                hits.forbidden.insert(form.to_lowercase());
                continue;
            }
            if flags.contains('w') {
                hits.hidden.insert(form.to_lowercase());
            }
            hits.words.push(form);
        }
    }
    fn suffixes(
        &self,
        word: &str,
        prefix: Option<(char, &str)>,
        outer: Option<&Rule>,
        hits: &mut Matches,
    ) {
        let mut base = String::with_capacity(word.len() + 10);
        for n in 0..=self.max_suffix.min(word.len()) {
            let Some((rest, tail)) = word.split_at_checked(word.len() - n) else {
                continue;
            };
            let Some(rules) = self.suffixes.get(tail) else {
                continue;
            };
            base.clear();
            base.push_str(rest);
            for rule in rules {
                if outer.is_some_and(|r| !rule.next.contains(r.flag)) {
                    continue;
                }
                base.truncate(rest.len());
                base.push_str(&rule.folded_strip);
                self.stems(&base, prefix, Some(rule), outer, hits);
                // Only Y can be a second suffix in this revision of cs_CZ.
                if outer.is_none() && rule.flag == 'Y' {
                    self.suffixes(&base, prefix, Some(rule), hits);
                }
            }
        }
    }
    fn lookup(&self, word: &str) -> Matches {
        let mut hits = Matches::default();
        self.stems(word, None, None, None, &mut hits);
        self.suffixes(word, None, None, &mut hits);
        for (flag, p, folded) in &self.prefixes {
            if let Some(rest) = word.strip_prefix(folded) {
                let prefix = Some((*flag, *p));
                self.stems(rest, prefix, None, None, &mut hits);
                self.suffixes(rest, prefix, None, &mut hits);
            }
        }
        hits.words
            .retain(|w| !hits.forbidden.contains(&w.to_lowercase()));
        hits.words.sort_unstable();
        hits.words.dedup();
        hits
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Finding {
    Correct,
    Accents(Vec<String>),
    Typo,
}
impl Dictionary {
    pub(super) fn suggestible(&self, word: &str) -> bool {
        let hits = self.lookup(&fold(word));
        !hits.hidden.contains(word) && hits.words.iter().any(|w| w == word)
    }
    pub(super) fn frequency(&self, word: &str) -> u32 {
        self.frequency
            .get(word)
            .or_else(|| self.frequency.get(word.to_lowercase().as_str()))
            .copied()
            .unwrap_or(0)
    }

    pub(super) fn check(&self, raw: &str) -> Finding {
        let lower = raw.to_lowercase();
        let hits = self.lookup(&fold(&lower));
        let caps = raw.chars().all(char::is_uppercase);
        // Keep the original orthography. DIK and Prace are not common Czech
        // words "dik" and "prace". Capitalization at sentence start is fine.
        if hits
            .words
            .iter()
            .any(|w| w == raw || *w == lower || caps && w.to_lowercase() == lower)
        {
            return Finding::Correct;
        }
        let mut choices = hits
            .words
            .into_iter()
            .filter(|w| !hits.hidden.contains(&w.to_lowercase()))
            .collect::<Vec<_>>();
        let common = choices.iter().any(|w| w.starts_with(char::is_lowercase));
        if common && raw.starts_with(char::is_lowercase) {
            choices.retain(|w| w.starts_with(char::is_lowercase));
        }
        choices.sort_by_cached_key(|w| (std::cmp::Reverse(self.frequency(w)), w.clone()));
        let mut seen = HashSet::new();
        choices.retain(|w| seen.insert(w.to_lowercase()));
        if choices.is_empty() {
            Finding::Typo
        } else {
            Finding::Accents(choices)
        }
    }

    // The live strip has a smaller latency budget than the manual menu.
    // First check repeated letters and swaps (linear candidate count).
    // Only frequent, unblocked dictionary forms qualify for the short path.
    pub(super) fn live_typos(&self, raw: &str, cancel: &dyn Fn() -> bool) -> Vec<String> {
        let quick = self.quick_typos(raw, cancel);
        if quick.is_empty() && !cancel() {
            return self.typos_while(raw, false, cancel);
        }
        quick
    }
    pub(super) fn quick_typos(&self, raw: &str, cancel: &dyn Fn() -> bool) -> Vec<String> {
        let lower = raw.to_lowercase();
        let mut chars: Vec<_> = lower.chars().collect();
        let mut found = Vec::new();
        for i in 1..chars.len() {
            if cancel() {
                return vec![];
            }
            let duplicate = chars[i - 1] == chars[i];
            let candidate: String = if duplicate {
                let c = chars.remove(i);
                let word = chars.iter().collect();
                chars.insert(i, c);
                word
            } else {
                chars.swap(i - 1, i);
                let word = chars.iter().collect();
                chars.swap(i - 1, i);
                word
            };
            let hits = self.lookup(&fold(&candidate));
            for word in hits.words {
                let weight = self.frequency(&word);
                if weight == 0
                    || word == lower
                    || hits.hidden.contains(&word.to_lowercase())
                    || !word.chars().all(char::is_lowercase)
                {
                    continue;
                }
                if word != candidate && !candidate.is_ascii() {
                    continue;
                }
                found.push((
                    !duplicate,
                    word != candidate,
                    std::cmp::Reverse(weight),
                    word,
                ))
            }
        }
        found.sort_unstable();
        let mut seen = HashSet::new();
        found
            .into_iter()
            .map(|(_, _, _, s)| s)
            .filter(|s| seen.insert(s.clone()))
            .take(3)
            .collect()
    }
    // Only repeated letters and transposed neighbors are candidates for
    // automatic replacement. Other edits and REP rules need confirmation.
    pub(super) fn typos(&self, raw: &str, auto: bool) -> Vec<String> {
        self.typos_while(raw, auto, &|| false)
    }
    pub(super) fn typos_while(
        &self,
        raw: &str,
        auto: bool,
        cancel: &dyn Fn() -> bool,
    ) -> Vec<String> {
        let lowered = raw.to_lowercase();
        let lower = lowered.as_str();
        let word = fold(lower);
        if !word.is_ascii() || !(2..=28).contains(&word.len()) {
            return vec![];
        }
        let mut candidates = HashMap::<String, u8>::new();
        let mut insert = |candidate: String, priority: u8| {
            if candidate != lower {
                let v = candidates.entry(candidate).or_insert(priority);
                *v = (*v).min(priority);
            }
        };
        let mut letters: Vec<char> = lower.chars().collect();
        for i in 0..letters.len() {
            let duplicate = i > 0 && letters[i] == letters[i - 1];
            if !auto || duplicate {
                let c = letters.remove(i);
                insert(letters.iter().collect(), if duplicate { 1 } else { 3 });
                letters.insert(i, c);
            }
            if i > 0 {
                letters.swap(i - 1, i);
                insert(letters.iter().collect(), 2);
                letters.swap(i - 1, i);
            }
        }
        let mut results = Vec::new();
        if !auto {
            for &(from, to) in &self.replacements {
                if to.contains('_') {
                    if fold(from) == word {
                        results.push((0, 0, false, to.replace('_', " ")));
                    }
                } else {
                    let source = if from.chars().any(char::is_uppercase) {
                        raw
                    } else {
                        lower
                    };
                    for (at, _) in source.match_indices(from) {
                        let mut v = source.to_owned();
                        v.replace_range(at..at + from.len(), to);
                        insert(v.to_lowercase(), 2);
                    }
                }
            }
            for i in 0..=letters.len() {
                if cancel() {
                    return vec![];
                }
                for c in 'a'..='z' {
                    letters.insert(i, c);
                    insert(letters.iter().collect(), 3);
                    letters.remove(i);
                    if i < letters.len() {
                        let old = std::mem::replace(&mut letters[i], c);
                        insert(letters.iter().collect(), 4);
                        letters[i] = old;
                    }
                }
            }
        }
        let mut looked_up = HashMap::new();
        for (candidate, priority) in candidates {
            if cancel() {
                return vec![];
            }
            let hits = looked_up
                .entry(fold(&candidate))
                .or_insert_with_key(|k| self.lookup(k));
            for w in &hits.words {
                if hits.hidden.contains(&w.to_lowercase()) || w == lower {
                    continue;
                }
                let differs = *w != candidate;
                if auto && differs {
                    continue;
                }
                let freq = self.frequency(w);
                let rank = priority + u8::from(differs) + if freq == 0 { 3 } else { 0 };
                results.push((rank, u32::MAX - freq, differs, w.clone()));
            }
        }
        results.sort_unstable();
        let mut seen = HashSet::new();
        results
            .into_iter()
            .map(|(_, _, _, w)| w)
            .filter(|w| seen.insert(w.to_lowercase()))
            .take(5)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn czech_inflection_and_ambiguous_correct_words() {
        let d = dictionary();
        assert_eq!(d.index.len(), 261167);
        for w in [
            "rada",
            "ráda",
            "řada",
            "ahoj",
            "dneska",
            "nepřijdu",
            "nejlepší",
            "kamarádům",
            "zavolat",
            "později",
            "můžeme",
            "potřebuji",
            "děkuji",
        ] {
            assert_eq!(d.check(w), Finding::Correct, "{w}")
        }
    }
    #[test]
    fn case_frequency_and_replacements() {
        let d = dictionary();
        for (raw, expected) in [
            ("prace", "práce"),
            ("kocka", "kočka"),
            ("streda", "středa"),
            ("dik", "dík"),
            ("pariz", "Paříž"),
            ("paříž", "Paříž"),
            ("dekuji", "děkuji"),
        ] {
            assert!(
                matches!(d.check(raw),Finding::Accents(ref a) if a[0]==expected),
                "{raw} {:?}",
                d.check(raw)
            );
        }
        for word in ["Prace", "Kocka", "DIK", "Paříž", "AHOJ", "Děkuji"] {
            assert_eq!(d.check(word), Finding::Correct, "{word}");
        }
        for (word, fixed) in [
            ("díiky", "díky"),
            ("dobrýy", "dobrý"),
            ("narozdíl", "na rozdíl"),
            ("nashledanou", "na shledanou"),
            ("mimojiné", "mimo jiné"),
            ("třičtvrtě", "tři čtvrtě"),
        ] {
            let choices = d.typos(word, false);
            assert_eq!(choices[0], fixed, "{word} {choices:?}");
            assert_eq!(choices.iter().collect::<HashSet<_>>().len(), choices.len());
        }
        assert_eq!(d.replacements.len(), 15);
        assert!(d.frequency("děkuji") > d.frequency("děkují"));
    }
    #[test]
    fn accents_and_neighbors() {
        let d = dictionary();
        for w in ["přijdu", "později", "děkuji", "potřebuji", "můžeme"] {
            let result = d.check(&fold(w));
            assert!(
                matches!(&result,Finding::Accents(a) if a.iter().any(|s|s==w)),
                "{w} {result:?}"
            );
        }
        for (w, fixed) in [
            ("dnesak", "dneska"),
            ("ahojj", "ahoj"),
            ("přijduu", "přijdu"),
            ("ahj", "ahoj"),
        ] {
            assert_eq!(d.check(w), Finding::Typo);
            let suggestions = d.typos(w, false);
            assert!(
                suggestions.iter().any(|s| s == fixed),
                "{w} {suggestions:?}"
            );
            if w.len() > 3 {
                assert_eq!(d.typos(w, true), [fixed])
            }
        }
        assert!(d.typos(&"x".repeat(1000), false).is_empty());
    }
}
