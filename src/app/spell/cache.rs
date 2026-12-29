//! One cache per live editor and scope. No raw draft or word is stored here.
//! Recheck Markdown boundaries before reusing relative ranges: a closing
//! fence in a different paragraph can change what counts as code.
use super::*;

#[derive(Default)]
pub(super) struct Cache {
    lines: HashMap<Id, Arc<[Mark]>>,
    words: HashMap<Id, Finding>,
    #[cfg(test)]
    pub(super) checks: usize,
    #[cfg(test)]
    pub(super) paragraphs: usize,
}

pub(super) struct Draft<'a> {
    pub text: &'a str,
    pub options: Options,
    pub personal: &'a BTreeSet<String>,
    pub names: &'a [String],
    pub spaces: &'a [usize],
}

impl Cache {
    pub(super) fn review(&mut self, draft: Draft<'_>, cancel: impl Fn() -> bool) -> Report {
        let Draft {
            text,
            options: opt,
            personal,
            names,
            spaces,
        } = draft;
        let mut report = Report::default();
        if !opt.enabled || text.is_empty() || cancel() {
            return report;
        }
        let skip = protected(text, opt);
        let mut ignored = BTreeSet::from(["bitwave".to_owned()]);
        if opt.skip_names {
            ignored.extend(name_words(names));
        }
        let mut lines = HashMap::new();
        let (mut byte, mut index) = (0, 0);
        for line in text.split_inclusive('\n') {
            if cancel() {
                return Report::default();
            }
            let mask = &skip[byte..byte + line.len()];
            let id = Id::new((line, mask));
            let marks = if let Some(cached) = self.lines.get(&id).or_else(|| lines.get(&id)) {
                cached.clone()
            } else {
                let Some(fresh) = self.paragraph(line, mask, personal, &ignored, opt, &cancel)
                else {
                    return Report::default();
                };
                Arc::<[Mark]>::from(fresh)
            };
            for m in marks.iter() {
                report.marks.push(Mark {
                    bytes: byte + m.bytes.start..byte + m.bytes.end,
                    chars: index + m.chars.start..index + m.chars.end,
                    accents: m.accents.clone(),
                });
            }
            if lines.len() < 1024 {
                lines.insert(id, marks);
            }
            byte += line.len();
            index += line.chars().count();
        }
        self.lines = lines;
        // Reuse the spelling mask unless the user relaxed a manual exclusion.
        // Automatic edits and live suggestions always respect literal spans.
        let auto = !spaces.is_empty() && (opt.auto_typos || opt.auto_accents);
        let mandatory = ((auto || opt.suggestions)
            && !(opt.skip_code && opt.skip_links && opt.skip_names))
            .then(|| protected(text, Options::default()));
        if opt.suggestions {
            report.tail = suggest::eligible_tail(text, mandatory.as_deref().unwrap_or(&skip));
        }
        if auto {
            for (i, m) in report.marks.iter().enumerate() {
                if spaces.contains(&(m.chars.end + 1))
                    && text.as_bytes().get(m.bytes.end) == Some(&b' ')
                    && !mandatory
                        .as_ref()
                        .is_some_and(|mask| mask[m.bytes.clone()].contains(&true))
                    && (opt.skip_names
                        || !name_words(names)
                            .any(|word| word == normalized(&text[m.bytes.clone()])))
                    && let Some(fixed) =
                        automatic(&canonical(&text[m.bytes.clone()]), &m.accents, opt)
                {
                    report.corrections.push((i, fixed));
                }
            }
        }
        report
    }

    fn paragraph(
        &mut self,
        line: &str,
        mask: &[bool],
        personal: &BTreeSet<String>,
        ignored: &BTreeSet<String>,
        opt: Options,
        cancel: &impl Fn() -> bool,
    ) -> Option<Vec<Mark>> {
        #[cfg(test)]
        {
            self.paragraphs += 1
        }
        let mut marks = Vec::new();
        let (mut byte, mut index) = (0, 0);
        let mut previous = ' ';
        // Keep d' together for the Czech REP rule, even inside d'ábel.
        // Leave single quotation marks around ordinary words untouched.
        for (i, (at, c)) in line
            .char_indices()
            .chain(std::iter::once((line.len(), '\0')))
            .enumerate()
        {
            let apostrophe =
                c == '\'' && matches!(previous, 'd' | 'D') && !line[..byte].ends_with('\'');
            previous = c;
            if letter(c) || c.is_numeric() || c == '_' || apostrophe {
                continue;
            }
            let bytes = byte..at;
            let chars = index..i;
            byte = at + c.len_utf8();
            index = i + 1;
            if !(2..=128).contains(&chars.len()) || mask[bytes.clone()].contains(&true) {
                continue;
            }
            if cancel() {
                return None;
            }
            let raw = canonical(&line[bytes.clone()]);
            if raw.chars().count() > 64 || !raw.chars().all(|c| c.is_alphabetic() || c == '\'') {
                continue;
            }
            let lower = raw.to_lowercase();
            if personal.contains(&lower) || ignored.contains(&lower) {
                continue;
            }
            if self.words.len() >= 4096 {
                self.words.clear()
            }
            let finding = self.words.entry(Id::new(&raw)).or_insert_with(|| {
                #[cfg(test)]
                {
                    self.checks += 1;
                }
                dictionary().check(&raw)
            });
            let accents = match finding {
                Finding::Correct => continue,
                Finding::Accents(v) if opt.accents => v.clone(),
                Finding::Accents(_) => continue,
                Finding::Typo => Vec::new(),
            };
            marks.push(Mark {
                bytes,
                chars,
                accents,
            });
        }
        Some(marks)
    }
}
pub(super) fn name_words(names: &[String]) -> impl Iterator<Item = String> + '_ {
    names
        .iter()
        .flat_map(|name| name.split(|c| !letter(c)))
        .filter(|word| !word.is_empty())
        .map(normalized)
}
fn letter(c: char) -> bool {
    c.is_alphabetic() || is_combining_mark(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rechecks_only_changed_paragraph_and_new_words() {
        let mut c = Cache::default();
        let p = BTreeSet::new();
        let draft = |text| Draft {
            text,
            personal: &p,
            names: &[],
            spaces: &[],
            options: Options::default(),
        };
        let r = c.review(draft("prijdu\nahoj pozdeji"), || false);
        assert_eq!(r.marks.len(), 2);
        assert_eq!((c.paragraphs, c.checks), (2, 3));
        let r = c.review(draft("prijdu\nahoj pozdeji zitra"), || false);
        assert_eq!((c.paragraphs, c.checks), (3, 4));
        assert_eq!(r.marks.len(), 3);
        let r = c.review(draft("```\nprijdu\nahoj pozdeji zitra"), || false);
        assert!(r.marks.is_empty());
    }
    #[test]
    fn workload_changes_only_a_short_tail() {
        let mut c = Cache::default();
        let body = lexicon::WORDS
            .lines()
            .skip(31042)
            .take(1500)
            .map(|w| w.split('/').next().unwrap())
            .collect::<Vec<_>>()
            .chunks(15)
            .map(|line| line.join(" "))
            .collect::<Vec<_>>()
            .join("\n");
        let p = BTreeSet::new();
        let mut times = Vec::new();
        for n in 0..16 {
            let s = format!("{body}\nprijdu {}", "x".repeat(n));
            let started = Instant::now();
            let r = c.review(
                Draft {
                    text: &s,
                    personal: &p,
                    names: &[],
                    spaces: &[],
                    options: Options::default(),
                },
                || false,
            );
            times.push(started.elapsed());
            assert!(r.marks.iter().any(|m| &s[m.bytes.clone()] == "prijdu"));
        }
        let cold = times.remove(0);
        times.sort();
        println!(
            "SPELL861 {} chars / 1500 entries: first {:?}, median tail edit {:?}, {} paragraphs",
            body.chars().count(),
            cold,
            times[times.len() / 2],
            c.paragraphs
        );
        assert!(c.paragraphs <= 116);
    }
    #[test]
    fn rapid_words_remain_independent() {
        let mut c = Cache::default();
        let opt = Options {
            auto_accents: true,
            auto_typos: true,
            ..Default::default()
        };
        let r = c.review(
            Draft {
                text: "prijdu ahojj dá",
                personal: &BTreeSet::new(),
                names: &[],
                spaces: &[7, 13],
                options: opt,
            },
            || false,
        );
        assert_eq!(r.corrections, [(0, "přijdu".into()), (1, "ahoj".into())]);
    }
}
