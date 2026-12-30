//! Rules that compare the time of day with earlier days, and the play window (SPEC section 15).

use super::context::{Abs, hour_start};
use super::{Cx, Rule, RuleId, RuleRef, Slot, Verdict};
use crate::daypart::RegionRule;
use crate::library::Song;
use crate::time::{Date, DateHour};

const DAY: i64 = 86_400;

/// What a day-back rule compares.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum Which {
    Song,
    Title,
    Artist,
}

/// Which earlier day: yesterday, or the prior day defined for the position's weekday.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum Day {
    Yesterday,
    Prior,
}

/// Yesterday title and artist; prior day song, title and artist. A play
/// on that day within ± the setting of this time of day fails; the edges are inside (Q-46).
pub struct DayBack(pub Which, pub Day);

/// Seconds after midnight of `date`.
fn time_of_day(t: Abs, date: Date) -> i64 {
    t - hour_start(DateHour::new(date, 0))
}

impl Rule for DayBack {
    fn test(&self, cx: &Cx, _: RuleRef, song: &Song) -> Verdict {
        let r = cx.rules();
        let map = match (self.1, self.0) {
            (Day::Yesterday, Which::Song) => &r.yesterday,
            (Day::Yesterday, Which::Title) => &r.yesterday_title,
            (Day::Yesterday, Which::Artist) => &r.yesterday_artist,
            (Day::Prior, w) => &r.prior_day[w as usize],
        };
        let Some(&limit) = map.get(&song.category).filter(|s| **s > 0) else {
            return Verdict::Skip;
        };
        let today = cx.date();
        // The earlier day this position is compared with, and the later day that compares
        // with it, so the rule judges a pair the same from both sides (Q-76).
        // Every later day that looks back to this one, not just the first: several weekdays
        // may name the same prior day.
        let days: Vec<crate::time::Date> = match self.1 {
            Day::Yesterday => vec![today.add_days(-1), today.add_days(1)],
            // Q-76: the most recent earlier date with that weekday, one to seven days back.
            Day::Prior => {
                let back = r.prior_days[today.weekday().index()].map(|p| {
                    (1..=7)
                        .map(|n| today.add_days(-n))
                        .find(|d| d.weekday() == p)
                        .expect("every weekday is within seven days")
                });
                let ahead = (1..=7).map(|n| today.add_days(n)).filter(|d| {
                    r.prior_days[d.weekday().index()].is_some_and(|p| {
                        (1..=7).map(|n| d.add_days(-n)).find(|x| x.weekday() == p) == Some(today)
                    })
                });
                back.into_iter().chain(ahead).collect()
            }
        };
        let tod = time_of_day(cx.start(), today);
        let near = |plays: &[Slot]| {
            days.iter().copied().any(|day| {
                let from = plays.partition_point(|p| p.0.date < day);
                plays[from..]
                    .iter()
                    .take_while(|p| p.0.date == day)
                    .any(|p| {
                        // Across categories the lower setting applies; a category with none
                        // counts as 0 (as for separation, Q-26, Q-47).
                        let lim = cx
                            .song_at(*p)
                            .map(|o| {
                                map.get(&o.key_at(cx.st(), p.0).cat)
                                    .copied()
                                    .unwrap_or(0)
                                    .min(limit)
                            })
                            .unwrap_or(limit);
                        lim > 0 && (time_of_day(cx.tl.time(*p).0, day) - tod).abs() <= lim as i64
                    })
            })
        };
        let fails = match self.0 {
            Which::Song => near(cx.tl.plays_of(song.id)),
            Which::Title => near(cx.tl.plays_of_title(&song.title)),
            Which::Artist => std::iter::once(song.artist1.as_str())
                .chain(song.artist2.as_deref())
                .any(|a| near(cx.tl.plays_of_artist(a))),
        };
        if fails { Verdict::Fail } else { Verdict::Pass }
    }
}

/// The window (before, after) protecting each play back, 1 to `n` (Q-68): when
/// the full window times `n` exceeds 16 hours, the k-th play back gets it halved k − 1 times,
/// truncating seconds, never below 15 minutes a side.
pub fn play_windows(before: u32, after: u32, n: u8) -> Vec<(u32, u32)> {
    let n = n.max(1) as usize;
    if (before as u64 + after as u64) * n as u64 <= 16 * 3600 {
        return vec![(before, after); n];
    }
    let halve = |w: u32| ((w / 2) / 60 * 60).max(15 * 60).min(w);
    let mut out = Vec::with_capacity(n);
    let (mut b, mut a) = (before, after);
    for _ in 0..n {
        out.push((b, a));
        b = halve(b);
        a = halve(a);
    }
    out
}

/// Play window, N back: the candidate's time of day must not fall within the window
/// around the time of day of any of its N most recent plays before the position.
pub struct PlayWindow;

impl Rule for PlayWindow {
    fn test(&self, cx: &Cx, r: RuleRef, song: &Song) -> Verdict {
        let Some(&(before, after)) = cx.rules().play_window.get(&song.category) else {
            return Verdict::Skip;
        };
        if (before == 0 && after == 0) || cx.region_blank() {
            return Verdict::Skip;
        }
        // Collapse follows the highest N back on the category's list.
        let highest = cx
            .policy
            .priorities
            .get(&cx.cat)
            .map(|l| {
                l.unbreakable
                    .iter()
                    .chain(&l.breakable)
                    .filter(|x| x.rule == RuleId::PlayWindow)
                    .map(|x| x.n)
                    .max()
                    .unwrap_or(r.n)
            })
            .unwrap_or(r.n)
            .max(r.n);
        let windows = play_windows(before, after, highest);
        let plays = cx.tl.plays_of(song.id);
        let i = plays.partition_point(|p| *p < cx.slot);
        let here = cx.start().rem_euclid(DAY);
        let back = plays[..i]
            .iter()
            .rev()
            .filter(|p| cx.sees(RegionRule::PlayWindow, **p))
            .map(|p| cx.tl.time(*p).0)
            .take_while(|t| !cx.beyond_cutoff(*t))
            .take(r.n as usize);
        // Inside the window after the earlier play (`a`) or before it (`b`).
        let inside = |earlier: i64, later: i64, (b, a): (u32, u32)| {
            let diff = (later - earlier).rem_euclid(DAY);
            diff <= a as i64 || DAY - diff <= b as i64
        };
        for (k, t) in back.enumerate() {
            if inside(t.rem_euclid(DAY), here, windows[k.min(windows.len() - 1)]) {
                return Verdict::Fail;
            }
        }
        // Forward too (Q-68): a later play that would have this position among its N back
        // must not fall in its window, since a fallback can place a song out of time order.
        // "Among its N back" as the later play sees it: through its own region view.
        let later: Vec<crate::rules::Slot> = plays[i..]
            .iter()
            .copied()
            .filter(|p| *p != cx.slot)
            .collect();
        for (j, &q) in later.iter().enumerate() {
            let t = cx.tl.time(q).0;
            if cx.beyond_cutoff(t) {
                break;
            }
            if !cx.sees_from(RegionRule::PlayWindow, q, cx.slot) {
                continue;
            }
            // The plays between this position and q that q sees: this position's place in
            // q's list of plays back.
            let k = later[..j]
                .iter()
                .filter(|p| cx.sees_from(RegionRule::PlayWindow, q, **p))
                .count();
            if k >= r.n as usize {
                // Later plays only have more plays in between, as far as this one goes.
                if j >= later.len().min(4 * r.n as usize + 8) {
                    break;
                }
                continue;
            }
            if inside(here, t.rem_euclid(DAY), windows[k.min(windows.len() - 1)]) {
                return Verdict::Fail;
            }
        }
        Verdict::Pass
    }
}

/// AM/PM drive protection (Q-71): hours sharing a letter in the today row protect each
/// other within a date; a yesterday-row letter protects the matching today-hours of the next
/// date. Tested both ways in time.
pub struct AmPmDrive;

impl Rule for AmPmDrive {
    fn test(&self, cx: &Cx, _: RuleRef, song: &Song) -> Verdict {
        let am = &cx.rules().am_pm;
        if am.is_empty() {
            return Verdict::Skip;
        }
        let (date, h) = (cx.date(), cx.at().hour as usize);
        let (today, yesterday) = (am.today[h], am.yesterday[h]);
        if today == 0 && yesterday == 0 {
            return Verdict::Pass;
        }
        let plays = cx.tl.plays_of(song.id);
        let from = plays.partition_point(|p| p.0.date < date.add_days(-1));
        for p in plays[from..]
            .iter()
            .take_while(|p| p.0.date <= date.add_days(1))
        {
            if *p == cx.slot {
                continue;
            }
            let ph = p.0.hour as usize;
            let hit = if p.0.date == date {
                ph != h && am.today[ph] & today != 0
            } else if p.0.date < date {
                am.yesterday[ph] & today != 0
            } else {
                am.today[ph] & yesterday != 0
            };
            if hit {
                return Verdict::Fail;
            }
        }
        Verdict::Pass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hm(h: u32, m: u32) -> u32 {
        h * 3600 + m * 60
    }

    #[test]
    fn collapse_fixture() {
        let w = play_windows(hm(4, 45), hm(4, 45), 3);
        assert_eq!(
            w,
            vec![
                (hm(4, 45), hm(4, 45)),
                (hm(2, 22), hm(2, 22)),
                (hm(1, 11), hm(1, 11))
            ]
        );
        // Within 16 hours nothing collapses.
        assert_eq!(
            play_windows(hm(2, 0), hm(2, 0), 3),
            vec![(hm(2, 0), hm(2, 0)); 3]
        );
    }
}
