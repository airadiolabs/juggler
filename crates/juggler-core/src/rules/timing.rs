use super::{Cx, Rule, RuleRef, Verdict};
use crate::daypart::RegionRule;
use crate::library::Song;

/// Another play of the same song, before or after, starts closer than the setting.
/// A gap exactly equal to the setting passes (Q-23).
pub struct MinSeparation;

impl Rule for MinSeparation {
    fn test(&self, cx: &Cx, _: RuleRef, song: &Song) -> Verdict {
        let Some(&limit) = cx
            .rules()
            .min_separation
            .get(&song.key())
            .filter(|s| **s > 0)
        else {
            return Verdict::Skip;
        };
        if cx.region_blank() {
            return Verdict::Skip;
        }
        let Some(counts) = recycled(cx, song) else {
            return Verdict::Skip;
        };
        // Scaled by the song's percentage back.
        let limit = limit as u64 * song.percent_back.clamp(1, 100) as u64 / 100;
        let plays = cx.tl.plays_of(song.id);
        let i = plays.partition_point(|p| *p < cx.slot);
        let start = cx.start();
        // The nearest play each side that the position's region sees (Q-77).
        let sees = |p: &&crate::rules::Slot| cx.sees(RegionRule::Separation, **p) && counts(**p);
        let near = [
            plays[..i].iter().rev().find(sees).copied(),
            plays[i..].iter().find(sees).copied(),
        ];
        for p in near.into_iter().flatten() {
            if (cx.tl.time(p).0 - start).abs() < limit as i64 {
                return Verdict::Fail;
            }
        }
        Verdict::Pass
    }
}

/// The maximum separation override marker. It never fails a song; the scheduler
/// reads its place on the list.
pub struct MaxSeparationMarker;

impl Rule for MaxSeparationMarker {
    fn test(&self, _: &Cx, _: RuleRef, _: &Song) -> Verdict {
        Verdict::Skip
    }
}

/// Is a song overdue for maximum separation at the position (Q-69)? Its most recent
/// play before the position, among those the position's region sees, is at least the setting
/// ago, or it has never played.
pub fn overdue(cx: &Cx, song: &Song) -> bool {
    let Some(&limit) = cx
        .rules()
        .max_separation
        .get(&song.key())
        .filter(|s| **s > 0)
    else {
        return false;
    };
    if cx.region_blank() {
        return false;
    }
    let Some(counts) = recycled(cx, song) else {
        return false;
    };
    let plays = cx.tl.plays_of(song.id);
    let i = plays.partition_point(|p| *p < cx.slot);
    match plays[..i]
        .iter()
        .rev()
        .find(|p| cx.sees(RegionRule::Separation, **p) && counts(**p))
    {
        Some(p) => cx.start() - cx.tl.time(*p).0 >= limit as i64,
        None => true,
    }
}

/// Recycle and separation (Q-122). None: separation does not apply here, inside the
/// recycle-into hours with "ignore minimum/maximum separation". Otherwise which plays count:
/// outside those hours with "ignore recycled music", not the plays inside them.
fn recycled<'c>(cx: &'c Cx, song: &Song) -> Option<impl Fn(crate::rules::Slot) -> bool + 'c> {
    let r = &cx.st().recycle;
    let cat = song.category;
    let here = r.into_hour(cat, cx.at().hour);
    if here && !r.respect_during {
        return None;
    }
    let ignore_recycled = r.on && r.cats.contains(&cat) && !here && !r.protect_outside;
    Some(move |p: crate::rules::Slot| !(ignore_recycled && r.into_hour(cat, p.0.hour)))
}
