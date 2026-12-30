use super::{Cx, Rule, RuleRef, Verdict};
use crate::library::Song;

/// Fails when the song's daypart grid restricts the position's weekday and hour.
pub struct DaypartRestriction;

impl Rule for DaypartRestriction {
    fn test(&self, cx: &Cx, _: RuleRef, song: &Song) -> Verdict {
        let Some(grid) = song
            .daypart_grid
            .and_then(|g| cx.st().daypart_grids.get(&g))
        else {
            return Verdict::Skip;
        };
        if grid.restricts(cx.date().weekday(), cx.at().hour) {
            Verdict::Fail
        } else {
            Verdict::Pass
        }
    }
}

/// True if `song` may not play at `at` because of its grid (window building skips it).
pub fn restricted(
    st: &crate::station::StationState,
    song: &Song,
    at: crate::time::DateHour,
) -> bool {
    song.daypart_grid
        .and_then(|g| st.daypart_grids.get(&g))
        .is_some_and(|g| g.restricts(at.date.weekday(), at.hour))
}
