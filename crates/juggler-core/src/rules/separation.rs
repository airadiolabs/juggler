use std::collections::BTreeMap;

use super::{Cx, Rule, RuleId, RuleRef, Slot, Verdict};
use crate::ids::CatCode;
use crate::library::Song;

/// Separation gaps run from the end of the earlier song to the start of the later one; back to
/// back is 0:00, and a gap equal to the setting passes (Q-22, Q-23). `limit_with` gives the
/// limit against another song, which may be lower than `own` (cross-category rule). Plays are
/// walked outward until the gap reaches `own`, the largest possible limit.
fn separated(
    cx: &Cx,
    song: &Song,
    plays: &[Slot],
    own: u32,
    limit_with: &dyn Fn(&Song, Slot) -> u32,
) -> bool {
    let tl = cx.tl;
    let (start, end) = (cx.start(), cx.end_with(song));
    let i = plays.partition_point(|p| *p < cx.slot);
    for p in plays[..i].iter().rev() {
        let gap = start - tl.time(*p).1;
        if gap >= own as i64 {
            break;
        }
        if let Some(other) = cx.song_at(*p)
            && gap < limit_with(other, *p) as i64
        {
            return false;
        }
    }
    for p in &plays[i..] {
        let gap = tl.time(*p).0 - end;
        if gap >= own as i64 {
            break;
        }
        if let Some(other) = cx.song_at(*p)
            && gap < limit_with(other, *p) as i64
        {
            return false;
        }
    }
    true
}

/// Lower of the two categories' settings. Q-47 default: a category with no setting
/// counts as 0, the lowest, so a pair with such a song is not separated. That keeps the rule
/// symmetric: the other song skips the rule anyway (a blank setting is ignored). The
/// other song's category is the one it was assigned to where it plays (SPEC section 26).
fn cross<'m>(
    cx: &'m Cx,
    map: &'m BTreeMap<CatCode, u32>,
    own: u32,
) -> impl Fn(&Song, Slot) -> u32 + 'm {
    move |other: &Song, at: Slot| {
        map.get(&other.key_at(cx.st(), at.0).cat)
            .copied()
            .unwrap_or(0)
            .min(own)
    }
}

/// A song sharing an artist is closer than the setting. A two-artist song is protected
/// against any song by either artist.
pub struct Artist;

impl Rule for Artist {
    fn test(&self, cx: &Cx, r: RuleRef, song: &Song) -> Verdict {
        let map = &cx.rules().artist[r.slot()];
        let Some(&own) = map.get(&song.category).filter(|v| **v > 0) else {
            return Verdict::Skip;
        };
        let f = cross(cx, map, own);
        // Q-72: while Special Artist is on the list, it alone separates a special artist.
        let special = &cx.rules().special_artist;
        let special_on = !special.is_empty()
            && cx
                .policy
                .priorities
                .get(&cx.cat)
                .is_some_and(|l| l.has_rule(RuleId::SpecialArtist));
        let artists = std::iter::once(song.artist1.as_str()).chain(song.artist2.as_deref());
        for a in artists {
            if special_on && special.get(a).is_some_and(|v| *v > 0) {
                continue;
            }
            if !separated(cx, song, cx.tl.plays_of_artist(a), own, &f) {
                return Verdict::Fail;
            }
        }
        Verdict::Pass
    }
}

/// A song from the same album is closer than the setting; across categories the lower setting
/// applies, as for artists.
pub struct Album;

impl Rule for Album {
    fn test(&self, cx: &Cx, r: RuleRef, song: &Song) -> Verdict {
        let map = &cx.rules().album[r.slot()];
        let Some(album) = song.album.as_deref().filter(|a| !a.is_empty()) else {
            return Verdict::Skip;
        };
        let Some(&own) = map.get(&song.category).filter(|v| **v > 0) else {
            return Verdict::Skip;
        };
        let f = cross(cx, map, own);
        if separated(cx, song, cx.tl.plays_of_album(album), own, &f) {
            Verdict::Pass
        } else {
            Verdict::Fail
        }
    }
}

/// A special artist's songs are separated by the artist's own setting, in every category.
pub struct Special;

impl Rule for Special {
    fn test(&self, cx: &Cx, _: RuleRef, song: &Song) -> Verdict {
        let map = &cx.rules().special_artist;
        let mut any = false;
        let artists = std::iter::once(song.artist1.as_str()).chain(song.artist2.as_deref());
        for a in artists {
            let Some(&limit) = map.get(a).filter(|v| **v > 0) else {
                continue;
            };
            any = true;
            if !separated(cx, song, cx.tl.plays_of_artist(a), limit, &|_, _| limit) {
                return Verdict::Fail;
            }
        }
        if any { Verdict::Pass } else { Verdict::Skip }
    }
}

/// A song with the same title is closer than the setting. Q-26 default: across categories the
/// lower setting applies, as for artists.
pub struct Title;

impl Rule for Title {
    fn test(&self, cx: &Cx, r: RuleRef, song: &Song) -> Verdict {
        let map = &cx.rules().title[r.slot()];
        let Some(&own) = map.get(&song.category).filter(|v| **v > 0) else {
            return Verdict::Skip;
        };
        let f = cross(cx, map, own);
        if separated(cx, song, cx.tl.plays_of_title(&song.title), own, &f) {
            Verdict::Pass
        } else {
            Verdict::Fail
        }
    }
}

/// A song sharing an artist group code is closer than that code's setting.
pub struct ArtistGroup;

impl Rule for ArtistGroup {
    fn test(&self, cx: &Cx, r: RuleRef, song: &Song) -> Verdict {
        let map = &cx.rules().artist_group[r.slot()];
        let mut any = false;
        for g in song.artist_groups.chars() {
            let Some(&limit) = map.get(&g).filter(|v| **v > 0) else {
                continue;
            };
            any = true;
            if !separated(cx, song, cx.tl.plays_of_group(g), limit, &|_, _| limit) {
                return Verdict::Fail;
            }
        }
        if any { Verdict::Pass } else { Verdict::Skip }
    }
}
