//! Quality gates read only explicit QA fixtures. No production build reads these files.
use super::*;
pub(super) fn matches_offer(raw: &str, expected: &str) -> bool {
    position(raw, expected).is_some()
}
fn position(raw: &str, expected: &str) -> Option<usize> {
    let options = Options::default();
    let words = BTreeSet::new();
    let d = Draft {
        text: raw,
        options,
        personal: &words,
        names: &[],
        spaces: &[],
    };
    let report = analyze(raw, options, &words, &[], None, || false);
    report
        .tail
        .and_then(|start| {
            suggest::predict_ranked(
                &d,
                &report.marks,
                start,
                &personal::Ranking::default(),
                &|| false,
            )
        })
        .and_then(|o| {
            o.choices
                .iter()
                .position(|tail| format!("{}{}", &raw[..o.start], tail) == expected)
        })
}
#[test]
fn joint_suggestions_respect_context_and_toggles() {
    let words = BTreeSet::new();
    let mut rank = personal::Ranking::default();
    rank.activity = Activity {
        call: true,
        muted: true,
        viewing: true,
        sharing: true,
        downloading: true,
    };
    let checked = |raw: &str, opt: Options, rank: &personal::Ranking| {
        let report = analyze(raw, opt, &words, &[], None, || false);
        suggest::predict_ranked(
            &Draft {
                text: raw,
                options: opt,
                personal: &words,
                names: &[],
                spaces: &[],
            },
            &report.marks,
            report.tail?,
            rank,
            &|| false,
        )
        .map(|o| {
            o.choices
                .into_iter()
                .map(|s| format!("{}{}", &raw[..o.start], s))
                .collect::<Vec<_>>()
        })
    };
    for (raw, tail) in [
        ("Mám", " vypnutý mikrofon."),
        ("Nevidím", " sdílenou obrazovku."),
        ("Vidíte", " moji obrazovku?"),
        ("Za chvíli", " se připojím k hovoru."),
        ("Ještě se", " mi stahuje soubor."),
    ] {
        let expected = format!("{raw}{tail}");
        let opt = Options {
            use_activity: true,
            ..Default::default()
        };
        assert_eq!(checked(raw, opt, &rank).unwrap()[0], expected);
        assert!(!checked(raw, Options::default(), &rank).is_some_and(|s| s[0] == expected));
        assert!(
            !checked(raw, opt, &personal::Ranking::default()).is_some_and(|s| s[0] == expected)
        );
    }
    assert!(matches_offer("Dnes bude ", "Dnes bude k dispozici"));
}
#[test]
fn practical_mistakes_in_chat() {
    let misses = [
        ("pripojym", "připojím"),
        ("mikrofln", "mikrofon"),
        ("nefungje", "nefunguje"),
        ("vydim", "vidím"),
        ("obrazovkuuu", "obrazovku"),
        ("dobryy", "dobrý"),
        ("jakko", "jako"),
    ]
    .into_iter()
    .filter(|(raw, word)| !matches_offer(raw, word))
    .collect::<Vec<_>>();
    assert!(misses.is_empty(), "Missing from suggestions: {misses:?}");
}

#[test]
fn conversation_completions() {
    // Handwritten chat scenarios, distinct from the corpus and from live chats.
    // Success requires exact completion including punctuation, not a prefix match.
    let pairs = [
        ("Ahoj, pošlu ti pozvánku hn", "ed po práci."),
        ("Za chvíli se přip", "ojím."),
        ("Prosím, můžeš mi po", "slat pozvánku?"),
        ("Jak se má", "š?"),
        ("Díky moc za p", "omoc!"),
        ("Dneska bohužel nest", "íhám."),
        ("Budu tam za des", "et minut."),
        ("Pošli mi prosím po", "zvánku."),
        ("Zítra ráno ti za", "volám."),
        ("Nejde mi mi", "krofon."),
        ("Kdo se při", "pojí?"),
        ("Čau, můžeš prosím zop", "akovat poslední větu?"),
        ("Těším se na dal", "ší hru."),
        ("Už jsem na ces", "tě."),
        ("Lidi, můžeme začít v ", "osm."),
        ("Přijdu kolem ", "osmé."),
        ("Zavolám ti za pár ", "minut."),
        ("Víš co, dáme si pau", "zu?"),
        ("Zapnu sdílení obra", "zovky."),
        ("Pošli odkaz na ser", "ver."),
        ("Můžeš mi prosím poslat ten ", "soubor?"),
        ("Budu zpátky za pět ", "minut."),
        ("Ahoj všichni, jak se dneska ", "máte?"),
        ("Zkusíme to ještě jednou ", "večer?"),
    ];
    let wins = pairs
        .iter()
        .filter(|(s, t)| matches_offer(s, &format!("{s}{t}")))
        .count();
    let multi = pairs
        .iter()
        .filter(|(s, t)| t.contains(' ') && matches_offer(s, &format!("{s}{t}")))
        .count();
    println!(
        "CHAT890 exact {wins}/{}, multiple words {multi}/{}",
        pairs.len(),
        pairs.iter().filter(|(_, t)| t.contains(' ')).count()
    );
    assert!(multi >= 3, "multiword chat regression");
    assert!(wins >= 19, "exact chat regression {wins}");
}
fn corpus(name: &str, sha: &str) -> String {
    let data =
        std::fs::read(format!("target/compose-0880/{name}")).expect("see docs/Compose-0.88.0.md");
    let hash = ring::digest::digest(&ring::digest::SHA256, &data);
    assert_eq!(
        hash.as_ref()
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<String>(),
        sha
    );
    String::from_utf8(data).unwrap()
}
fn real_errors(name: &str, hash: &str) {
    // GECCC M2, first annotator, single word R:SPELL edits. No extraction
    // of personal metadata. Check actual top-three offers and report misses.
    let data = corpus(name, hash);
    let mut source = vec![];
    let (mut sentences, mut last_hits, mut tails, mut pairs) = (0, 0, 0, 0);
    let (mut words, mut hits) = (0, 0);
    let (mut first, mut repair_missed, mut repair_found) = (0, 0, 0);
    let mut times = Vec::new();
    for line in data.lines() {
        if let Some(sentence) = line.strip_prefix("S ") {
            source = sentence.split_whitespace().collect();
            // Evaluate naturally occurring endings against the annotated source,
            // not our hand-authored phrases. Exclude punctuation and names.
            let mut end = source.as_slice();
            while end.last().is_some_and(|s| matches!(*s, "." | "!" | "?")) {
                end = &end[..end.len() - 1];
            }
            if let [.., a, b, c, d] = end
                && [a, b, c, d]
                    .iter()
                    .all(|w| w.chars().all(char::is_lowercase))
                && d.chars().count() >= 5
            {
                let left = format!("{a} {b} {c} ");
                let expected = format!("{left}{d}");
                let partial = format!("{left}{}", d.chars().take(3).collect::<String>());
                sentences += 1;
                last_hits += usize::from(matches_offer(&partial, &expected));
                tails += usize::from(matches_offer(&left, &expected));
                pairs += usize::from(matches_offer(&format!("{a} {b} "), &expected));
            }
            continue;
        }
        let Some(change) = line.strip_prefix("A ") else {
            continue;
        };
        let fields: Vec<_> = change.split("|||").collect();
        if fields.len() < 6 || fields[1] != "R:SPELL" || fields.last().copied() != Some("0") {
            continue;
        }
        let Some((a, b)) = fields[0].split_once(' ') else {
            continue;
        };
        let (Ok(start), Ok(end)) = (a.parse::<usize>(), b.parse::<usize>()) else {
            continue;
        };
        if end != start + 1 || end > source.len() {
            continue;
        }
        let from = source[start];
        let to = fields[2];
        if !(3..=22).contains(&from.chars().count())
            || !from.chars().all(char::is_alphabetic)
            || !to.chars().all(char::is_alphabetic)
            || from == to
            || to.is_empty()
        {
            continue;
        }
        words += 1;
        let t = Instant::now();
        let pos = position(from, to);
        times.push(t.elapsed());
        hits += usize::from(pos.is_some());
        first += usize::from(pos == Some(0));
        // A separate offline probe after timing. This also probes terms for
        // which the interactive path may suppress repair for safety.
        if pos.is_none() && name == "geccc-dev.m2" {
            let fixes = repair::candidates(&normalized(from), "", Options::default(), &|| false);
            if fixes.iter().any(|(s, _)| case_like(from, s.clone()) == to) {
                repair_found += 1;
            } else {
                repair_missed += 1;
            }
        }
    }
    println!(
        "GECCC890 {name} last word from 3 chars {last_hits}/{sentences}, next whole word {tails}/{sentences}, last two words {pairs}/{sentences}"
    );
    assert!(sentences >= 250 && last_hits * 100 >= 30 * sentences);
    assert!(
        tails * 100 >= 4 * sentences && pairs * 1000 >= sentences,
        "natural endings"
    );
    times.sort();
    println!(
        "TIMING890 spelling p50 {:?} p95 {:?}",
        times[words / 2],
        times[words * 95 / 100]
    );
    println!("GECCC890 {name} real single-word spelling {hits}/{words}, first {first}/{words}");
    if name == "geccc-dev.m2" {
        println!(
            "PROBE890 missed corrections checked separately, repair shortlist contained correct {repair_found}, absent {repair_missed}"
        );
    }
    assert!(
        words >= 500 && hits * 100 >= 45 * words,
        "real spelling quality"
    );
}
#[test]
#[ignore = "Public GECCC dev fixture"]
fn geccc_dev() {
    real_errors(
        "geccc-dev.m2",
        "3C306CFC51E3EE66F876184EDC015F2336CF120FBE1610B7C227D5F8DFB21821",
    );
}
#[test]
#[ignore = "Holdout GECCC test split"]
fn heldout_geccc() {
    real_errors(
        "geccc-test.m2",
        "D47A80070B4D9B4C0D41F5A5F6352351177855143C346E2C6D89361584800152",
    );
}
#[test]
#[ignore = "Holdout Czech PUD"]
fn heldout_pud() {
    let data = corpus(
        "cs_pud-ud-test.conllu",
        "AB49B9101BB00CAF1F75ECB22E83F4CE1DEFFAD4CA9E7200FC82AC5ED238A604",
    );
    let (mut n, mut hits3, mut n5, mut hits5, mut changes, mut checked) = (0, 0, 0, 0, 0, 0);
    let opt = Options {
        auto_accents: true,
        auto_typos: true,
        ..Default::default()
    };
    let words = BTreeSet::new();
    for row in data.lines() {
        let mut cols = row.split('\t');
        if cols.next().and_then(|v| v.parse::<usize>().ok()).is_none() {
            continue;
        }
        let Some(word) = cols.next().filter(|w| w.chars().all(char::is_alphabetic)) else {
            continue;
        };
        let count = word.chars().count();
        if count >= 2 {
            checked += 1;
            changes += usize::from(
                !analyze(
                    &format!("{word} "),
                    opt,
                    &words,
                    &[],
                    Some(count + 1),
                    || false,
                )
                .corrections
                .is_empty(),
            );
        }
        if count < 5 || !word.chars().all(char::is_lowercase) {
            continue;
        }
        n += 1;
        hits3 += usize::from(matches_offer(
            &word.chars().take(3).collect::<String>(),
            word,
        ));
        if count >= 6 {
            n5 += 1;
            hits5 += usize::from(matches_offer(
                &word.chars().take(5).collect::<String>(),
                word,
            ));
        }
    }
    println!("PUD890 prefix3 {hits3}/{n} prefix5 {hits5}/{n5} modified {changes}/{checked}");
    assert!(checked >= 10000 && n >= 3000 && n5 >= 2000);
    assert!(
        hits3 * 100 >= 15 * n && hits5 * 100 >= 33 * n5 && changes * 1000 <= checked,
        "independent Czech sample"
    );
}
