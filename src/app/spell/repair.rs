//! Suggestion-only spell search. Never used to silently rewrite a draft.
use super::*;
type Edits = HashMap<&'static str, Vec<(&'static str, i32)>>;
fn common(raw: &str) -> &'static [(&'static str, i32)] {
    static MAP: OnceLock<Edits> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut map = Edits::new();
        for row in usage::REP.lines() {
            let mut f = row.split('\t');
            let key = f.next().unwrap();
            map.entry(key)
                .or_default()
                .push((f.next().unwrap(), f.next().unwrap().parse().unwrap()));
        }
        map
    })
    .get(raw)
    .map_or(&[], Vec::as_slice)
}
fn neighbors(a: u8, b: u8, qwerty: bool) -> bool {
    let key = |v| {
        let rows = if qwerty {
            ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
        } else {
            ["qwertzuiop", "asdfghjkl", "yxcvbnm"]
        };
        rows.iter()
            .enumerate()
            .find_map(|(i, r)| r.bytes().position(|k| k == v).map(|p| (i, 2 * p + i)))
    };
    matches!((key(a),key(b)),(Some((r,x)),Some((s,y))) if r.abs_diff(s)<=1 && x.abs_diff(y)<=2)
}
fn cost(a: u8, b: u8, qwerty: bool) -> i32 {
    if a == b {
        0
    } else if matches!(
        (a.min(b), a.max(b)),
        (b'i', b'y') | (b's', b'z') | (b'd', b't') | (b'b', b'p') | (b'v', b'w')
    ) {
        48
    } else if neighbors(a, b, qwerty) {
        68
    } else {
        100
    }
}
// Banded restricted Damerau distance. Compare (edit count, cost) so that
// two cheap substitutions never displace a one-operation path.
fn distance(a: &[u8], b: &[u8], limit: usize, qwerty: bool) -> Option<(u8, i32)> {
    if a.len().abs_diff(b.len()) > limit || a.len() > 24 || b.len() > 24 {
        return None;
    }
    let mut row = [[(50u8, 10000i32); 25]; 3];
    for (j, cell) in row[0][..=b.len().min(limit)].iter_mut().enumerate() {
        *cell = (j as u8, 95 * j as i32);
    }
    for i in 1..=a.len() {
        let r = i % 3;
        let p = (i + 2) % 3;
        row[r].fill((50, 10000));
        row[r][0] = (i as u8, i as i32 * 95);
        let mut live = i <= limit;
        for j in i.saturating_sub(limit).max(1)..=b.len().min(i + limit) {
            let mut best = row[p][j - 1];
            if a[i - 1] != b[j - 1] {
                best = (best.0 + 1, best.1 + 100);
                if i > 1 && j > 1 && a[i - 2] == b[j - 1] && a[i - 1] == b[j - 2] {
                    let t = row[(i + 1) % 3][j - 2];
                    best = best.min((t.0 + 1, t.1 + 47))
                }
            }
            let del = row[p][j];
            let add = row[r][j - 1];
            best = best
                .min((
                    del.0 + 1,
                    del.1
                        + if i > 1 && a[i - 1] == a[i - 2] {
                            32
                        } else {
                            95
                        },
                ))
                .min((add.0 + 1, add.1 + 90));
            row[r][j] = best;
            live |= best.0 <= limit as u8;
        }
        if !live {
            return None;
        }
    }
    let (edits, mut weight) = row[a.len() % 3][b.len()];
    if edits > limit as u8 {
        return None;
    }
    if a.len() == b.len() && edits > 0 {
        let mut mismatches = 0;
        let mut total = 0;
        for (&x, &y) in a.iter().zip(b) {
            if x != y {
                mismatches += 1;
                total += cost(x, y, qwerty)
            }
        }
        if mismatches == edits {
            weight = weight.min(total)
        }
    }
    Some((edits, weight))
}
fn signatures(p: &[u8], depth: usize, mut visit: impl FnMut(&[u8])) {
    if depth == 1 {
        visit(p)
    }
    let mut key = [0u8; 7];
    for i in 0..p.len() {
        key[..i].copy_from_slice(&p[..i]);
        if depth == 1 {
            key[i..p.len() - 1].copy_from_slice(&p[i + 1..]);
            visit(&key[..p.len() - 1]);
        } else {
            for j in i + 1..p.len() {
                key[i..j - 1].copy_from_slice(&p[i + 1..j]);
                key[j - 1..p.len() - 2].copy_from_slice(&p[j + 1..]);
                visit(&key[..p.len() - 2]);
            }
        }
    }
}
pub(super) fn candidates(
    raw: &str,
    before: &str,
    opt: Options,
    cancel: &impl Fn() -> bool,
) -> Vec<(String, i32)> {
    let folded = lexicon::fold(raw);
    let s = folded.as_bytes();
    if !s.is_ascii() || !(3..=22).contains(&s.len()) || cancel() {
        return vec![];
    }
    let mut pool = HashMap::<&'static str, i32>::new();
    let mut add = |w: &'static str, n: i32| {
        if w != raw {
            pool.entry(w)
                .and_modify(|score| *score = (*score).max(n))
                .or_insert(n);
        }
    };
    for &(w, n) in common(raw) {
        add(w, 345 + n.min(50))
    }
    let reduced = raw.chars().fold(String::new(), |mut v, c| {
        if !v.ends_with(c) {
            v.push(c)
        }
        v
    });
    if raw.chars().count() > reduced.chars().count() + 1 && dictionary().suggestible(&reduced) {
        return vec![(reduced, 340)];
    }
    let mut visited = std::collections::HashSet::with_capacity(256);
    let mut close = 0;
    for depth in 1..=2 {
        if depth == 2 && (s.len() < 5 || close >= 4) {
            break;
        }
        visited.clear();
        let mut scan = |signature: &[u8]| {
            if cancel() {
                return;
            }
            for id in usage::bucket(signature).take(if depth == 1 { 384 } else { 128 }) {
                if !visited.insert(id) {
                    continue;
                }
                let (w, freq) = usage::word(id);
                if w == raw || w.chars().count().abs_diff(s.len()) > depth {
                    continue;
                }
                let f = lexicon::fold(w);
                let Some((e, penalty)) = distance(s, f.as_bytes(), depth, opt.qwerty) else {
                    continue;
                };
                if e == 0 || e > 1 && s.len() < 5 {
                    continue;
                }
                if e == 1 {
                    close += 1;
                }
                let marks = w
                    .chars()
                    .zip(raw.chars())
                    .filter(|(x, y)| x != y && (!x.is_ascii() || !y.is_ascii()))
                    .count();
                add(
                    w,
                    225 + freq / 2 - penalty / 2 - 35 * (e as i32 - 1) - 10 * marks as i32,
                );
            }
        };
        for level in 1..=depth {
            signatures(&s[..s.len().min(7)], level, &mut scan);
        }
    }
    if cancel() {
        return vec![];
    }
    let mut ranked = pool.into_iter().collect::<Vec<_>>();
    ranked.sort_unstable_by_key(|&(w, n)| (std::cmp::Reverse(n), w));
    let mut result = vec![];
    for (w, x) in ranked.into_iter().take(24) {
        if cancel() {
            return vec![];
        }
        if dictionary().suggestible(w) {
            result.push((w.to_owned(), x + usage::association(before, w)));
            if result.len() == 7 {
                break;
            }
        }
    }
    result.sort_by_key(|p| std::cmp::Reverse(p.1));
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distances_and_layouts() {
        assert_eq!(distance(b"typo", b"tyop", 1, false), Some((1, 47)));
        assert_eq!(distance(b"vydim", b"vidim", 1, false), Some((1, 48)));
        assert!(distance(b"pisem", b"piseme", 1, false).is_some());
        assert!(distance(b"pripjm", b"pripojim", 1, false).is_none());
        assert!(distance(b"pripjm", b"pripojim", 2, false).is_some());
        assert!(neighbors(b'z', b't', false) && !neighbors(b'z', b't', true));
        assert!(candidates("pripojym", "", Options::default(), &|| true).is_empty());
    }
}
