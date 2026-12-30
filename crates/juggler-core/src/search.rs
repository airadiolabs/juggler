//! Text matching shared by show/change, browse and the analyses (SPEC sections 8 and 17).

/// `*` stands for any run of characters; case is ignored.
pub fn glob(pat: &str, s: &str) -> bool {
    let (p, s): (Vec<char>, Vec<char>) = (
        pat.to_uppercase().chars().collect(),
        s.to_uppercase().chars().collect(),
    );
    fn m(p: &[char], s: &[char]) -> bool {
        match p.split_first() {
            None => s.is_empty(),
            Some(('*', rest)) => (0..=s.len()).any(|i| m(rest, &s[i..])),
            Some((c, rest)) => s.first() == Some(c) && m(rest, &s[1..]),
        }
    }
    m(&p, &s)
}

/// Artist search: `P C` matches each word as a prefix of consecutive name words, ignoring case
/// (Phil Collins); `=Chic` is exact only.
pub fn artist_matches(query: &str, name: &str) -> bool {
    if let Some(exact) = query.strip_prefix('=') {
        return name == exact;
    }
    let q: Vec<String> = query.split_whitespace().map(|w| w.to_lowercase()).collect();
    let words: Vec<String> = name
        .split(|c: char| c.is_whitespace() || c == '_')
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect();
    if q.is_empty() {
        return false;
    }
    (0..words.len()).any(|i| {
        q.iter()
            .enumerate()
            .all(|(j, w)| words.get(i + j).is_some_and(|x| x.starts_with(w.as_str())))
    })
}

/// Title search: `Love` titles starting with those letters; `Love *` first word is Love;
/// `*Love*` the letters anywhere; `=Rain` exactly that title.
pub fn title_matches(query: &str, title: &str) -> bool {
    let (q, t) = (query.to_lowercase(), title.to_lowercase());
    if let Some(exact) = query.strip_prefix('=') {
        return title == exact;
    }
    if q.starts_with('*') && q.ends_with('*') && q.len() > 2 {
        return t.contains(&q[1..q.len() - 1]);
    }
    if let Some(word) = q.strip_suffix(" *") {
        return t.split_whitespace().next() == Some(word.trim());
    }
    t.starts_with(&q)
}
