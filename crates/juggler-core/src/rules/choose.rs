//! Choosing among the songs of a search window (SPEC section 6, step 5).
//!
//! [`choose`] is the closed form; [`choose_iterative`] is the literal "drop the least important
//! breakable rule among the failures, and everything below it, then retest". They must
//! agree (property 4).

/// One tested song: whether it failed an unbreakable rule, and which breakable rules it failed,
/// as indices into the breakable list (0 = most important).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Candidate {
    pub unbreakable: bool,
    pub failed: Vec<usize>,
    /// For a song overdue for maximum separation: the override marker's index. Failures at or
    /// after it are dropped for this song alone.
    pub overdue_below: Option<usize>,
}

impl Candidate {
    /// Passes in the first round: fails nothing, or is overdue and fails only rules below the
    /// override marker (Q-69).
    pub fn clean(&self) -> bool {
        !self.unbreakable
            && (self.failed.is_empty()
                || self
                    .overdue_below
                    .is_some_and(|m| self.failed.iter().all(|f| *f >= m)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Choice {
    /// The chosen song's index in the window, if any.
    pub index: Option<usize>,
    /// The highest (most important) breakable rule dropped to place it; every rule from this
    /// index down was dropped. None if nothing was dropped.
    pub dropped: Option<usize>,
    /// Placed by the maximum separation override.
    pub overridden: bool,
}

fn first_clean(cands: &[Candidate]) -> Option<Choice> {
    let i = cands.iter().position(Candidate::clean)?;
    let c = &cands[i];
    Some(Choice {
        index: Some(i),
        dropped: c.failed.iter().min().copied(),
        overridden: !c.failed.is_empty(),
    })
}

/// Closed form: a song that fails nothing wins, first in stack order. Otherwise, among songs
/// with no unbreakable failure, the song whose most important failure ranks lowest; ties go to
/// stack order.
pub fn choose(cands: &[Candidate]) -> Choice {
    if let Some(c) = first_clean(cands) {
        return c;
    }
    let mut best: Option<(usize, usize)> = None; // (index, most important failure)
    for (i, c) in cands.iter().enumerate() {
        if c.unbreakable {
            continue;
        }
        let worst = *c.failed.iter().min().expect("a failing song has a failure");
        if best.is_none_or(|(_, b)| worst > b) {
            best = Some((i, worst));
        }
    }
    match best {
        Some((i, k)) => Choice {
            index: Some(i),
            dropped: Some(k),
            overridden: false,
        },
        None => Choice {
            index: None,
            dropped: None,
            overridden: false,
        },
    }
}

/// The literal iterative procedure. `dropped_from` is the current drop level: every breakable
/// index at or above it is dropped.
pub fn choose_iterative(cands: &[Candidate], breakable_len: usize) -> Choice {
    // First pass: every rule in force, except below the marker for an overdue song.
    for (i, c) in cands.iter().enumerate() {
        let ok = !c.unbreakable
            && c.failed
                .iter()
                .all(|&f| c.overdue_below.is_some_and(|m| f >= m));
        if ok {
            return Choice {
                index: Some(i),
                dropped: c.failed.iter().min().copied(),
                overridden: !c.failed.is_empty(),
            };
        }
    }
    let mut level = breakable_len;
    loop {
        let in_force = |c: &Candidate| c.failed.iter().copied().filter(|&f| f < level).max();
        if let Some(i) = cands
            .iter()
            .position(|c| !c.unbreakable && in_force(c).is_none())
        {
            let dropped = (level < breakable_len).then_some(level);
            return Choice {
                index: Some(i),
                dropped,
                overridden: false,
            };
        }
        // Drop the least important rule among the recorded failures, and everything below it.
        match cands
            .iter()
            .filter(|c| !c.unbreakable)
            .filter_map(in_force)
            .max()
        {
            Some(l) => level = l,
            None => {
                return Choice {
                    index: None,
                    dropped: None,
                    overridden: false,
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::SeededRng;

    fn c(unbreakable: bool, failed: &[usize]) -> Candidate {
        Candidate {
            unbreakable,
            failed: failed.to_vec(),
            overdue_below: None,
        }
    }

    /// SPEC section 6 audit fixture: ranks are 1-based on the list, so rank r is
    /// index r - 1.
    #[test]
    fn audit_fixture() {
        let w = [
            c(true, &[]),
            c(false, &[4, 1]),
            c(false, &[4, 2, 1]),
            c(false, &[1]),
        ];
        let want = Choice {
            index: Some(1),
            dropped: Some(1),
            overridden: false,
        };
        assert_eq!(
            choose(&w),
            want,
            "B is scheduled; the rule ranked 2 is dropped"
        );
        assert_eq!(choose_iterative(&w, 6), want);
    }

    #[test]
    fn property_4_closed_form_equals_iterative() {
        let mut r = SeededRng::new(4);
        for _ in 0..20_000 {
            let n = 1 + r.below(8) as usize;
            let len = 1 + r.below(10) as usize;
            let w: Vec<Candidate> = (0..n)
                .map(|_| {
                    let unbreakable = r.below(5) == 0;
                    let mut failed: Vec<usize> = (0..len).filter(|_| r.below(3) == 0).collect();
                    if unbreakable && r.below(2) == 0 {
                        failed.clear();
                    }
                    let overdue_below = (r.below(3) == 0).then(|| r.below(len as u64) as usize);
                    Candidate {
                        unbreakable,
                        failed,
                        overdue_below,
                    }
                })
                .collect();
            assert_eq!(choose(&w), choose_iterative(&w, len), "{w:?}");
        }
    }

    /// SPEC section 15: an overdue song failing only rules below the marker wins
    /// ahead of a later song that fails nothing.
    #[test]
    fn max_separation_override() {
        let mut overdue = c(false, &[3]);
        overdue.overdue_below = Some(2);
        let w = [overdue.clone(), c(false, &[])];
        let got = choose(&w);
        assert_eq!(got.index, Some(0));
        assert!(got.overridden);
        assert_eq!(got.dropped, Some(3));
        // Failing a rule above the marker: passed over.
        let mut above = c(false, &[1]);
        above.overdue_below = Some(2);
        assert_eq!(choose(&[above, c(false, &[])]).index, Some(1));
    }
}
