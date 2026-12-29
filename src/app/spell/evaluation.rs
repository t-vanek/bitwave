//! Optional local benchmark. Unmodified UD Czech CAC r2.15 test and dev data,
//! Hladká and Zeman, CC BY-SA 4.0, https://universaldependencies.org/treebanks/cs_cac/
//! Only the QA process reads the corpus. It is not shipped with the application.
use super::checks::matches_offer;
use super::*;
#[test]
#[ignore = "Requires local UD Czech CAC test and dev files"]
fn independent_czech_cac() {
    let mut total = 0usize;
    let mut clean = 0;
    let mut flagged = 0;
    let mut auto_changes = 0;
    let mut accents = 0;
    let mut first = 0;
    let mut top3 = 0;
    let (mut n5, mut h5) = (0, 0);
    let mut prefixes = 0;
    let mut hits = 0;
    let mut grammar_flags = 0;
    let mut sentences = 0;
    let mut warm = Vec::new();
    let opt = Options {
        auto_accents: true,
        auto_typos: true,
        ..Default::default()
    };
    let words = BTreeSet::new();
    for split in ["test", "dev"] {
        let text =
            std::fs::read_to_string(format!("target/cs_cac-ud-{split}-r2.15.conllu")).unwrap();
        for row in text.lines() {
            if let Some(line) = row.strip_prefix("# text = ") {
                sentences += 1;
                let report = analyze(line, opt, &words, &[], None, || false);
                let mut ends = line.match_indices(' ').map(|(i, _)| i).collect::<Vec<_>>();
                ends.push(line.len());
                for end in ends {
                    let draft = Draft {
                        text: &line[..end],
                        options: opt,
                        personal: &words,
                        names: &[],
                        spaces: &[],
                    };
                    grammar_flags += usize::from(
                        czech::correction(&draft).is_some_and(|o| o.kind == suggest::Kind::Grammar),
                    );
                }
                std::hint::black_box(report);
                continue;
            }
            let mut fields = row.split('\t');
            if fields
                .next()
                .and_then(|id| id.parse::<u32>().ok())
                .is_none()
            {
                continue;
            }
            let Some(word) = fields
                .next()
                .filter(|w| !w.is_empty() && w.chars().all(char::is_alphabetic))
            else {
                continue;
            };
            total += 1;
            if word.chars().count() < 2 {
                continue;
            }
            clean += 1;
            let source = format!("{word} ");
            let report = analyze(
                &source,
                opt,
                &words,
                &[],
                Some(source.chars().count()),
                || false,
            );
            flagged += usize::from(!report.marks.is_empty());
            auto_changes += usize::from(!report.corrections.is_empty());
            if let Some((_, fixed)) = report.corrections.first() {
                println!("QA-optional {word} -> {fixed}");
            }
            if !word.chars().all(char::is_lowercase) {
                continue;
            }
            let folded = lexicon::fold(word);
            if folded != word {
                accents += 1;
                if let Finding::Accents(v) = dictionary().check(&folded) {
                    first += usize::from(v.first().is_some_and(|s| s == word));
                    top3 += usize::from(v.iter().take(3).any(|s| s == word));
                }
            }
            if word.chars().count() >= 6 {
                n5 += 1;
                let prefix = word.chars().take(5).collect::<String>();
                h5 += usize::from(matches_offer(&prefix, word));
            }
            if word.chars().count() >= 5 {
                let prefix = word.chars().take(3).collect::<String>();
                let draft = Draft {
                    text: &prefix,
                    options: opt,
                    personal: &words,
                    names: &[],
                    spaces: &[],
                };
                let start = Instant::now();
                let report = analyze(&prefix, opt, &words, &[], None, || false);
                let offer = suggest::predict_ranked(
                    &draft,
                    &report.marks,
                    0,
                    &personal::Ranking::default(),
                    &|| false,
                );
                warm.push(start.elapsed());
                prefixes += 1;
                hits += usize::from(offer.is_some_and(|o| o.choices.iter().any(|s| s == word)));
            }
        }
    }
    warm.sort();
    println!(
        "CAC tokens {total}, sentences {sentences}, words>=2 {clean}, marked {flagged}, optional automatic changes {auto_changes}, grammar proposals {grammar_flags}, folded accents first {first}/{accents}, top3 {top3}/{accents}, prefix3 hits {hits}/{prefixes}, prefix p50 {:?}, p95 {:?}",
        warm[warm.len() / 2],
        warm[warm.len() * 95 / 100]
    );
    println!("CAC prefix5 {h5}/{n5}");
    assert!(total >= 10_000 && prefixes > 1000 && accents > 1000);
    assert!(
        hits * 100 >= 27 * prefixes && h5 * 100 >= 48 * n5,
        "word completion regression"
    );
    assert!(
        first * 100 >= 80 * accents && top3 * 100 >= 87 * accents,
        "accent regression"
    );
    assert!(
        flagged * 100 <= 2 * clean && auto_changes == 0 && grammar_flags <= 3,
        "unexpected repairs"
    );
}
