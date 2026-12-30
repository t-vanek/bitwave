//! Read-only prefix trie, deletion buckets and 2–5 word contexts. See tools/build-compose-089.py.
//! No startup deserialization. All offsets are from the built-in versioned datasets.
use super::*;
// Share one backing allocation between autocomplete and dictionary export.
// A const slice can embed the entire index in multiple codegen units.
pub(super) static COUNTS: &str = include_str!("../../../vendor/cs_CZ/cs_usage.tsv");
pub(super) const CREDIT: &str = include_str!("../../../vendor/cs_CZ/USAGE.md");
pub(super) static IDX: &[u8] = include_bytes!("../../../vendor/cs_CZ/cs89.idx");
pub(super) static CTX: &[u8] = include_bytes!("../../../vendor/cs_CZ/cs89.ctx");
pub(super) const REP: &str = include_str!("../../../vendor/cs_CZ/cs89.rep");
fn read(b: &[u8], i: usize) -> usize {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize
}
fn section(b: &[u8], i: usize) -> &[u8] {
    let start = 16 + (0..i).map(|p| read(b, p * 4)).sum::<usize>();
    &b[start..start + read(b, i * 4)]
}
pub(super) fn word(id: usize) -> (&'static str, i32) {
    let table = section(IDX, 0);
    let at = read(table, id * 4);
    let end = read(table, id * 4 + 4) & 0xffffff;
    (
        std::str::from_utf8(&section(IDX, 1)[at & 0xffffff..end]).unwrap(),
        (at >> 24) as i32,
    )
}
fn ids(chunk: &[u8], lo: usize, hi: usize, count: usize) -> impl Iterator<Item = usize> + '_ {
    let start = (count + 1) * 4;
    chunk[start + read(chunk, lo * 4)..start + read(chunk, hi * 4)]
        .as_chunks::<3>()
        .0
        .iter()
        .map(|r| r[0] as usize | ((r[1] as usize) << 8) | ((r[2] as usize) << 16))
}
fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(14695981039346656037u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(1099511628211)
    })
}
pub(super) fn bucket(sig: &[u8]) -> impl Iterator<Item = usize> {
    let bin = hash(sig) as usize & ((1 << 18) - 1);
    ids(section(IDX, 3), bin, bin + 1, 1 << 18)
}
fn context(before: &str, mut visit: impl FnMut(usize, u32, usize)) {
    let mut left = before;
    let mut at = before.len();
    for depth in 1..=4 {
        let w = left.trim_end_matches(char::is_alphabetic);
        if w.len() == left.len() {
            break;
        }
        at -= left.len() - w.len();
        let h = hash(&before.as_bytes()[at..]);
        let records = section(CTX, depth - 1);
        let key = |i: usize| u64::from_le_bytes(records[i * 12..i * 12 + 8].try_into().unwrap());
        let (mut lo, mut hi) = (0, records.len() / 12);
        while lo < hi {
            let m = (lo + hi) / 2;
            if key(m) < h { lo = m + 1 } else { hi = m }
        }
        for i in lo..(lo + 64).min(records.len() / 12) {
            if key(i) != h {
                break;
            }
            let v = read(records, 12 * i + 8);
            visit(v & 0xfffff, (v >> 20) as u32, depth);
        }
        let Some(more) = w.strip_suffix(' ') else {
            break;
        };
        left = more;
        at = left.len();
    }
}
pub(super) fn association(before: &str, w: &str) -> i32 {
    let mut bonus = 0;
    context(before, |id, n, depth| {
        if word(id).0 == w {
            bonus = bonus.max((depth as i32) * 8 + (n.min(25) as i32))
        }
    });
    bonus
}
pub(super) fn next(before: &str) -> Vec<String> {
    let mut found = Vec::new();
    context(before, |id, n, d| {
        if n >= if d == 1 { 4 } else { 2 } {
            let (w, f) = word(id);
            if w.chars().count() >= 3 {
                found.push((
                    std::cmp::Reverse(40 * d as i32 + 12 * n.ilog2() as i32 + f / 10),
                    w,
                ));
            }
        }
    });
    found.sort_unstable();
    let mut out = vec![];
    for (_, w) in found {
        if out.len() == 7 {
            break;
        }
        if !out.iter().any(|s| s == w) && dictionary().suggestible(w) {
            out.push(w.to_owned());
        }
    }
    out
}
// Complete only repeated, directly attested multiword continuations.
pub(super) fn phrases(before: &str) -> Vec<String> {
    let mut best = Vec::new();
    context(before, |id, n, d| {
        let prep = word(id).0;
        if d != 1
            || n < 3
            || !matches!(
                prep,
                "na" | "za"
                    | "v"
                    | "ve"
                    | "k"
                    | "do"
                    | "od"
                    | "po"
                    | "pro"
                    | "při"
                    | "o"
                    | "bez"
                    | "před"
                    | "z"
                    | "s"
            )
        {
            return;
        }
        context(&format!("{before} {prep}"), |tail, count, depth| {
            if depth != 2 || count < 3 || count * 4 < n {
                return;
            }
            let w = word(tail).0;
            if w.chars().count() >= 4 && dictionary().suggestible(w) {
                best.push((std::cmp::Reverse(count), format!("{prep} {w}")));
            }
        });
    });
    best.sort_unstable();
    best.into_iter().take(2).map(|p| p.1).collect()
}
fn written(w: &str) -> i32 {
    static PRIOR: OnceLock<HashMap<&str, i32>> = OnceLock::new();
    PRIOR
        .get_or_init(|| {
            COUNTS
                .lines()
                .filter_map(|line| {
                    let (w, f) = line.split_once('\t')?;
                    let n = f.parse::<u32>().ok()?;
                    (n >= 3 && !w.contains(' ')).then(|| (w, (n.ilog2() as i32 * 7).min(60)))
                })
                .collect()
        })
        .get(w)
        .copied()
        .unwrap_or(0)
}
pub(super) fn extend(
    found: &mut Vec<String>,
    prefix: &str,
    before: &str,
    opt: Options,
    cancel: &impl Fn() -> bool,
) {
    let f = lexicon::fold(prefix);
    if f.len() < 2 || !f.bytes().all(|b| b.is_ascii_lowercase()) || cancel() {
        return;
    }
    let node = f
        .bytes()
        .take(3)
        .zip([729, 27, 1])
        .map(|(b, m)| (b - 96) as usize * m)
        .sum::<usize>();
    let span = if f.len() == 2 { 27 } else { 1 };
    let mut related = HashMap::<usize, i32>::new();
    context(before, |id, n, d| {
        let boost = 24 * (d as i32) + 10 * (n.ilog2() as i32);
        related
            .entry(id)
            .and_modify(|b| *b = (*b).max(boost))
            .or_insert(boost);
    });
    let mut ranked = Vec::new();
    for group in node..node + span {
        let mut matched = 0;
        for (i, id) in ids(section(IDX, 2), group, group + 1, 19683).enumerate() {
            if i % 64 == 0 && cancel() {
                return;
            }
            let (w, freq) = word(id);
            if w.chars().count() <= f.len() {
                continue;
            }
            let exact = w.starts_with(prefix);
            if !exact
                && (!opt.smart
                    || !opt.accents
                    || !prefix.is_ascii()
                    || !lexicon::fold(w).starts_with(&f))
            {
                continue;
            }
            let score = freq + written(w) + related.get(&id).copied().unwrap_or_default()
                - if exact { 0 } else { 30 }
                - if f.len() == 3 && w.chars().count() == 4 {
                    48
                } else {
                    0
                };
            ranked.push((std::cmp::Reverse(score), w));
            matched += 1;
            if matched >= 36 {
                break;
            }
        }
    }
    // A highly specific previous phrase can point past the frequency shortlist.
    for (&id, &bonus) in &related {
        let (w, freq) = word(id);
        if w.starts_with(prefix) && w != prefix {
            ranked.push((std::cmp::Reverse(freq + bonus), w))
        }
    }
    ranked.sort_unstable();
    for (_, w) in ranked.into_iter().take(48) {
        if cancel() || found.len() >= 8 {
            break;
        }
        if !found.iter().any(|s| s == w) && dictionary().suggestible(w) {
            found.push(w.to_owned());
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_counts_and_adjacent_words() {
        assert_eq!(section(IDX, 0).len() / 4 - 1, 520000);
        assert!(IDX.len() + CTX.len() < 26 * 1024 * 1024);
        for k in 0..4 {
            let data = section(CTX, k);
            assert!(data.len().is_multiple_of(12) && data.len() / 12 > 25000);
            assert!((0..data.len() / 12).all(|i| read(data, i * 12 + 8) & 0xfffff < 520000));
        }
        assert!(
            next("v tomto")
                .iter()
                .any(|s| s == "roce" || s == "případě")
        );
        let mut v = vec![];
        extend(&mut v, "pra", "", Options::default(), &|| false);
        assert!(!v.is_empty() && v.iter().all(|w| lexicon::fold(w).starts_with("pra")));
        let mut none = vec![];
        extend(&mut none, "pra", "", Options::default(), &|| true);
        assert!(none.is_empty());
    }
}
