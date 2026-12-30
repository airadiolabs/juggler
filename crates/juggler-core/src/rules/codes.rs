//! Code-table and quota rules: texture, beats per minute, type and era, content quota and
//! media protection (SPEC section 15).

use super::context::{Dir, Neighbour};
use super::{CodeTable, Cx, MediaProtect, Rule, RuleRef, Verdict};
use crate::library::Song;

/// The song next to the position in `dir`, if that position holds one.
fn adjacent<'a>(cx: &Cx<'_, 'a>, dir: Dir, across: bool) -> Option<&'a Song> {
    match cx.neighbours(dir, 1, across).first() {
        Some(Neighbour::Song(s, _)) => Some(*s),
        _ => None,
    }
}

// ------------------------------------------------------------------ texture

/// A song's texture: start and end, each 1–5.
pub fn texture(s: &Song) -> Option<(u8, u8)> {
    let t = s.texture.as_deref()?.as_bytes();
    let d = |b: u8| (b'1'..=b'5').contains(&b).then(|| b - b'0');
    (t.len() == 2).then(|| Some((d(t[0])?, d(t[1])?)))?
}

/// The previous song's ending texture may not meet this song's start.
pub struct Texture;

impl Rule for Texture {
    fn test(&self, cx: &Cx, r: RuleRef, song: &Song) -> Verdict {
        let table = &cx.rules().texture[r.slot()];
        let Some((start, end)) = texture(song).filter(|_| !table.is_empty()) else {
            return Verdict::Skip;
        };
        let across = cx.across().texture;
        if adjacent(cx, Dir::Back, across)
            .and_then(texture)
            .is_some_and(|(_, pe)| table.contains(&(pe, start)))
            || adjacent(cx, Dir::Forward, across)
                .and_then(texture)
                .is_some_and(|(ns, _)| table.contains(&(end, ns)))
        {
            Verdict::Fail
        } else {
            Verdict::Pass
        }
    }
}

// ------------------------------------------------------------------ beats per minute

/// The maximum percent difference for a BPM, from ascending (lowest BPM, percent) ranges.
fn bpm_limit(ranges: &[(u8, u8)], bpm: u8) -> Option<u8> {
    ranges
        .iter()
        .rev()
        .find(|(from, _)| *from <= bpm)
        .map(|r| r.1)
}

/// Q-70: a segue passes within either song's limit, so it is judged the same from both sides.
pub fn bpm_ok(ranges: &[(u8, u8)], a: u8, b: u8) -> bool {
    let diff = (a as u32).abs_diff(b as u32) * 100;
    [(a, b), (b, a)]
        .iter()
        .any(|&(s, _)| bpm_limit(ranges, s).is_some_and(|p| diff <= s as u32 * p as u32))
}

/// The previous and next songs' BPM must be within the allowed difference.
pub struct Bpm;

impl Rule for Bpm {
    fn test(&self, cx: &Cx, r: RuleRef, song: &Song) -> Verdict {
        let ranges = &cx.rules().bpm[r.slot()];
        let Some(b) = song.bpm.filter(|_| !ranges.is_empty()) else {
            return Verdict::Skip;
        };
        let across = cx.across().bpm;
        for dir in [Dir::Back, Dir::Forward] {
            if let Some(n) = adjacent(cx, dir, across).and_then(|s| s.bpm)
                && !bpm_ok(ranges, b, n)
            {
                return Verdict::Fail;
            }
        }
        Verdict::Pass
    }
}

// ------------------------------------------------------------------ type and era

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum Seq {
    Type,
    Era,
}

/// A song's type or era code, 1–9: the first character of the field (Q-75).
pub fn seq_code(s: &Song, which: Seq) -> Option<u8> {
    let f = match which {
        Seq::Type => s.kind.as_deref(),
        Seq::Era => s.era.as_deref(),
    }?;
    let c = *f.as_bytes().first()?;
    (b'1'..=b'9').contains(&c).then(|| c - b'0')
}

/// Type and Era: forbidden adjacencies and the most of one code in a row.
pub struct Sequence(pub Seq);

impl Rule for Sequence {
    fn test(&self, cx: &Cx, r: RuleRef, song: &Song) -> Verdict {
        let rules = cx.rules();
        let (table, across): (&CodeTable, bool) = match self.0 {
            Seq::Type => (&rules.kind[r.slot()], cx.across().kind),
            Seq::Era => (&rules.era[r.slot()], cx.across().era),
        };
        let Some(c) = seq_code(song, self.0).filter(|_| !table.is_empty()) else {
            return Verdict::Skip;
        };
        let code = |s: &Song| seq_code(s, self.0);
        if adjacent(cx, Dir::Back, across)
            .and_then(code)
            .is_some_and(|p| table.forbidden.contains(&(p, c)))
            || adjacent(cx, Dir::Forward, across)
                .and_then(code)
                .is_some_and(|n| table.forbidden.contains(&(c, n)))
        {
            return Verdict::Fail;
        }
        if let Some(max) = table.max_in_row[(c - 1) as usize] {
            let run = |dir| {
                cx.neighbours(dir, max as usize + 1, across)
                    .iter()
                    .take_while(|n| matches!(n, Neighbour::Song(s, _) if code(s) == Some(c)))
                    .count()
            };
            if run(Dir::Back) + 1 + run(Dir::Forward) > max as usize {
                return Verdict::Fail;
            }
        }
        Verdict::Pass
    }
}

// ------------------------------------------------------------------ content quota

/// Content quota (Q-73): a content song fails if it would pass the maximum; a song
/// without content fails if the minimum could no longer be reached.
pub struct ContentQuota;

impl Rule for ContentQuota {
    fn test(&self, cx: &Cx, _: RuleRef, song: &Song) -> Verdict {
        let Some(q) = cx.rules().content else {
            return Verdict::Skip;
        };
        if let super::QuotaFrame::Hours(a, b) = q.frame
            && !(a..=b).contains(&cx.at().hour)
        {
            return Verdict::Skip;
        }
        let (n, c, e) = cx.quota_counts(q.frame);
        let fails = if song.content {
            (c + 1) * 100 > n * q.max as u32
        } else {
            // Minimum rounded up: content placed plus positions left must reach it.
            (c + e) * 100 < n * q.min as u32
        };
        if fails { Verdict::Fail } else { Verdict::Pass }
    }
}

// ------------------------------------------------------------------ media

/// Media protection (Q-74), a station setting.
pub struct Media;

impl Rule for Media {
    fn test(&self, cx: &Cx, _: RuleRef, song: &Song) -> Verdict {
        let Some(m) = cx.media() else {
            return Verdict::Skip;
        };
        let Some(code) = song.media.as_deref().filter(|c| !c.is_empty()) else {
            return Verdict::Skip;
        };
        let first = code.chars().next();
        let exception = m.exceptions.iter().find(|(c, _)| Some(*c) == first);
        let len = m.length.clamp(1, 4) as usize;
        let prefix = |s: &str| s.chars().take(len).collect::<String>();
        let mine = prefix(code);
        let same = |s: &Song| {
            let Some(o) = s.media.as_deref().filter(|c| !c.is_empty()) else {
                return false;
            };
            match exception {
                Some((c, _)) => o.starts_with(*c),
                None => prefix(o) == mine,
            }
        };
        let how = exception.map(|e| e.1).unwrap_or(m.same);
        match how {
            MediaProtect::BackToBack => {
                let across = cx.across().media;
                if [Dir::Back, Dir::Forward]
                    .into_iter()
                    .any(|d| adjacent(cx, d, across).is_some_and(same))
                {
                    return Verdict::Fail;
                }
            }
            MediaProtect::Seconds(limit) => {
                let (start, end) = (cx.start(), cx.end_with(song));
                for dir in [Dir::Back, Dir::Forward] {
                    for &(s, slot) in cx.songs(dir, 99, true).iter() {
                        let (a, b) = cx.tl.time(slot);
                        let gap = if dir == Dir::Back { start - b } else { a - end };
                        if gap >= limit as i64 {
                            break;
                        }
                        if same(s) {
                            return Verdict::Fail;
                        }
                    }
                }
            }
        }
        Verdict::Pass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bpm_fixture() {
        // Ranges 1, 50, 100, 150, 200 at 5, 10, 15, 20, 25%.
        let r = [(1, 5), (50, 10), (100, 15), (150, 20), (200, 25)];
        assert!(bpm_ok(&r, 150, 120));
        assert!(bpm_ok(&r, 150, 180));
        assert!(!bpm_ok(&r, 150, 119));
        // Q-70: 181–187 are within their own 20%, so the segue passes from either side.
        assert!(bpm_ok(&r, 150, 187));
        assert!(!bpm_ok(&r, 150, 188));
        assert_eq!(bpm_ok(&r, 120, 150), bpm_ok(&r, 150, 120));
    }
}
