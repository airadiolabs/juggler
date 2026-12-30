use super::{Cx, Rule, RuleRef, Slot, Verdict};
use crate::daypart::RegionRule;
use crate::library::Song;

/// A set of small numbers (dayparts, hours within a daypart) without allocating.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Seen([u64; 4]);

impl Seen {
    fn insert(&mut self, v: u8) {
        self.0[(v / 64) as usize] |= 1 << (v % 64);
    }
    fn len(&self) -> usize {
        self.0.iter().map(|w| w.count_ones() as usize).sum()
    }
}

/// After a play in daypart D the song must play in N different other dayparts before it plays
/// in D again. Plays already scheduled after the position count (Q-24), so the test
/// runs both ways: back to the previous play in D, and forward to the next one.
pub struct DaypartRotation;

impl Rule for DaypartRotation {
    fn test(&self, cx: &Cx, r: RuleRef, song: &Song) -> Verdict {
        let tl = cx.tl;
        let d0 = cx.daypart(cx.at());
        if d0 == 0 || cx.region_blank() {
            return Verdict::Skip;
        }

        // N is capped at the dayparts the song can play in, minus one; entries above the cap
        // are ignored for that song.
        let playable = tl.playable_dayparts(song.daypart_grid);
        if r.n as usize + 1 > playable {
            return Verdict::Skip;
        }
        let plays = tl.plays_of(song.id);
        let i = plays.partition_point(|p| *p < cx.slot);
        let views = cx.region_views(RegionRule::DaypartRotation);
        let ok = |view: Option<u8>, it: &mut dyn Iterator<Item = &Slot>| -> bool {
            let mut others = Seen::default();
            for p in it {
                if !cx.in_view(view, *p) {
                    continue;
                }
                if cx.beyond_cutoff(tl.time(*p).0) {
                    continue;
                }
                let d = cx.daypart(p.0);
                if d == d0 {
                    return others.len() >= r.n as usize;
                }
                if d != 0 {
                    others.insert(d);
                }
            }
            true
        };
        if views
            .iter()
            .all(|v| ok(*v, &mut plays[..i].iter().rev()) && ok(*v, &mut plays[i..].iter()))
        {
            Verdict::Pass
        } else {
            Verdict::Fail
        }
    }
}

/// The same idea inside one daypart: after a play in hour H of a daypart the song must play in
/// N other hours of that daypart before returning to H. An hour is its number within
/// that day's daypart (Q-25); only plays in the same daypart count.
pub struct HourRotation;

impl Rule for HourRotation {
    fn test(&self, cx: &Cx, r: RuleRef, song: &Song) -> Verdict {
        let tl = cx.tl;
        let dp = &cx.st().dayparts;
        let at = cx.at();
        let d0 = dp.get(at.date.weekday(), at.hour);
        let Some(h0) = dp.ordinal(at.date.weekday(), at.hour) else {
            return Verdict::Skip;
        };
        if cx.region_blank() {
            return Verdict::Skip;
        }

        let plays = tl.plays_of(song.id);
        let i = plays.partition_point(|p| *p < cx.slot);
        let views = cx.region_views(RegionRule::HourRotation);
        let ok = |view: Option<u8>, it: &mut dyn Iterator<Item = &Slot>| -> bool {
            let mut others = Seen::default();
            for p in it {
                if !cx.in_view(view, *p) || cx.beyond_cutoff(tl.time(*p).0) {
                    continue;
                }
                let (day, hour) = (p.0.date.weekday(), p.0.hour);
                if dp.get(day, hour) != d0 {
                    continue;
                }
                let h = dp.ordinal(day, hour).unwrap_or(0);
                if h == h0 {
                    return others.len() >= r.n as usize;
                }
                others.insert(h);
            }
            true
        };
        if views
            .iter()
            .all(|v| ok(*v, &mut plays[..i].iter().rev()) && ok(*v, &mut plays[i..].iter()))
        {
            Verdict::Pass
        } else {
            Verdict::Fail
        }
    }
}
