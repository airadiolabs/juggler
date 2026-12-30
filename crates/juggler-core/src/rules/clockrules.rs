//! Clock position rules (SPEC section 16): each tests only the position that carries it.

use std::collections::BTreeMap;

use super::{Cx, Rule, RuleRef, Verdict};
use crate::library::Song;
use crate::log::GeneratedHour;
use crate::policy::PolicySet;
use crate::station::StationState;
use crate::time::DateHour;

/// The policy in force at an hour: the clock's use-policy if its hour has one, else the grid.
pub fn policy_number(
    st: &StationState,
    log: &BTreeMap<DateHour, GeneratedHour>,
    at: DateHour,
) -> u8 {
    log.get(&at)
        .and_then(|h| h.policy)
        .unwrap_or_else(|| st.policy.number_at(at))
}

pub fn policy_at<'a>(
    st: &'a StationState,
    log: &BTreeMap<DateHour, GeneratedHour>,
    at: DateHour,
) -> &'a PolicySet {
    st.policy.set(policy_number(st, log, at))
}

fn first(code: Option<&str>) -> Option<u8> {
    code.and_then(|c| c.bytes().next())
}

fn verdict(pass: bool) -> Verdict {
    if pass { Verdict::Pass } else { Verdict::Fail }
}

/// Clock Opener: a code or `*` (any); NOT: not that code (`*`: no opener).
pub struct Opener;

impl Rule for Opener {
    fn test(&self, cx: &Cx, _: RuleRef, song: &Song) -> Verdict {
        let Some((not, code)) = cx.pos_rules().opener else {
            return Verdict::Skip;
        };
        let has = match (first(song.opener.as_deref()), code) {
            (None, _) => false,
            (Some(_), b'*') => true,
            (Some(o), c) => o.eq_ignore_ascii_case(&c),
        };
        verdict(has != not)
    }
}

/// Clock Sound Codes: has either code; NOT: neither.
pub struct SoundCodes;

impl Rule for SoundCodes {
    fn test(&self, cx: &Cx, _: RuleRef, song: &Song) -> Verdict {
        let Some((not, codes)) = cx.pos_rules().sound else {
            return Verdict::Skip;
        };
        let has = codes
            .iter()
            .filter(|c| **c != 0)
            .any(|c| song.sound_codes.as_bytes().contains(c));
        verdict(has != not)
    }
}

/// Clock Mood: the mood within the range; a song without one fails (Q-79).
pub struct Mood;

impl Rule for Mood {
    fn test(&self, cx: &Cx, _: RuleRef, song: &Song) -> Verdict {
        let Some((lo, hi)) = cx.pos_rules().mood else {
            return Verdict::Skip;
        };
        verdict(song.mood.is_some_and(|m| (lo..=hi).contains(&m)))
    }
}

/// Does a song's pattern satisfy a clock pattern? Combined method: 5 = 1 or 2,
/// 6 = 2 or 3, 7 = 3 or 4.
pub fn pattern_ok(clock: u8, song: u8, combined: bool) -> bool {
    match (combined, clock) {
        (true, 5) => song == 1 || song == 2,
        (true, 6) => song == 2 || song == 3,
        (true, 7) => song == 3 || song == 4,
        _ => song == clock,
    }
}

/// Clock Pattern: the pattern asked for; after the fallback point, its fallback too.
pub struct Pattern;

impl Rule for Pattern {
    fn test(&self, cx: &Cx, _: RuleRef, song: &Song) -> Verdict {
        let Some((p, fb)) = cx.pos_rules().pattern else {
            return Verdict::Skip;
        };
        let combined = crate::report::get_setting(cx.st(), crate::report::setting::PATTERN_METHOD)
            == "combined";
        let Some(code) = first(song.pattern.as_deref())
            .filter(u8::is_ascii_digit)
            .map(|c| c - b'0')
        else {
            return Verdict::Fail;
        };
        let ok = pattern_ok(p, code, combined)
            || (cx.pattern_fallback && fb.is_some_and(|f| pattern_ok(f, code, combined)));
        verdict(ok)
    }
}

/// Clock Artist: either of the song's artists is the clock's artist.
pub struct Artist;

impl Rule for Artist {
    fn test(&self, cx: &Cx, _: RuleRef, song: &Song) -> Verdict {
        let Some(name) = cx.clock_artist() else {
            return Verdict::Skip;
        };
        verdict(song.has_artist(name))
    }
}

/// A marker on the priority list; never fails a song.
pub struct Marker;

impl Rule for Marker {
    fn test(&self, _: &Cx, _: RuleRef, _: &Song) -> Verdict {
        Verdict::Skip
    }
}

/// No-repeat (Q-84): has the song another play in a no-repeat period that this
/// position belongs to?
pub fn repeats(cx: &Cx, song: &Song) -> bool {
    let nr = &cx.st().no_repeat;
    let at = cx.at();
    let mine = nr.letters(at);
    if mine == 0 {
        return false;
    }
    let week = nr.week_of(at.date);
    let first = crate::time::Date(week as i32);
    let last = first.add_days(6);
    let plays = cx.tl.plays_of(song.id);
    let from = plays.partition_point(|p| p.0.date < first);
    plays[from..]
        .iter()
        .take_while(|p| p.0.date <= last)
        .any(|p| *p != cx.slot && nr.letters(p.0) & mine != 0)
}
