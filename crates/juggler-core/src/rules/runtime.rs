use super::{Cx, Rule, RuleRef, Verdict};
use crate::library::Song;

/// Runtime testing (Q-107): the song times the hour to its next target, or leaves
/// time that songs near the window's average can fill.
pub struct RuntimeTesting;

impl Rule for RuntimeTesting {
    fn test(&self, cx: &Cx, _: RuleRef, song: &Song) -> Verdict {
        let Some(e) = cx
            .tl
            .log
            .get(&cx.slot.0)
            .and_then(|h| h.entries.get(cx.slot.1 as usize))
        else {
            return Verdict::Skip;
        };
        let plan = cx.runtime_plan();
        let (under, over) = crate::timed::tolerance(cx.st);
        let avg = cx
            .window_avg
            .unwrap_or_else(|| cx.tl.entry_runtime(cx.st, e.pos, None));
        if crate::timed::runtime_ok(
            plan.open(),
            plan.k.max(1),
            song.runtime.0 as i64,
            under,
            over,
            avg as i64,
        ) {
            Verdict::Pass
        } else {
            Verdict::Fail
        }
    }
}
