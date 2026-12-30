//! Generated hours and log entries (SPEC section 5, log and history).

use crate::clock::ClockPos;
use crate::ids::{ClockCode, SongId};
use crate::rules::RuleRef;

/// How a song came to be in a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Placed {
    Automatic,
    Manual,
    Moved,
    Swapped,
    /// Placed from the as-run (SPEC section 18).
    Reconciled,
}

impl Placed {
    pub fn code(self) -> &'static str {
        match self {
            Placed::Automatic => "auto",
            Placed::Manual => "manual",
            Placed::Moved => "moved",
            Placed::Swapped => "swapped",
            Placed::Reconciled => "reconciled",
        }
    }
    pub fn parse(s: &str) -> Option<Placed> {
        [
            Placed::Automatic,
            Placed::Manual,
            Placed::Moved,
            Placed::Swapped,
            Placed::Reconciled,
        ]
        .into_iter()
        .find(|p| p.code() == s)
    }
}

/// One position of a generated hour: what the frozen clock asked for and what holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub pos: ClockPos,
    /// The position's rules, frozen with it.
    pub rules: crate::clock::PosRules,
    /// For music positions: the placed song, if any.
    pub song: Option<(SongId, Placed)>,
    /// For an automatic placement: the highest rule dropped to place it.
    pub dropped: Option<RuleRef>,
}

/// An hour that has been generated: the clock it used, frozen, and its entries.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct GeneratedHour {
    pub clock: ClockCode,
    pub entries: Vec<Entry>,
    /// The clock's artists, frozen with it.
    pub artists: Vec<String>,
    /// The clock's use-policy, frozen with it.
    pub policy: Option<u8>,
}

impl GeneratedHour {
    pub fn from_clock(clock: &crate::clock::Clock) -> GeneratedHour {
        GeneratedHour {
            clock: clock.code,
            entries: clock
                .positions
                .iter()
                .enumerate()
                .map(|(i, &pos)| Entry {
                    pos,
                    rules: clock.rules_at(i),
                    song: None,
                    dropped: None,
                })
                .collect(),
            artists: clock.artists.clone(),
            policy: clock.policy,
        }
    }

    /// An hour of plain positions, no rules (tests and setup).
    pub fn plain(code: ClockCode, positions: &[ClockPos]) -> GeneratedHour {
        GeneratedHour {
            clock: code,
            entries: positions
                .iter()
                .map(|&pos| Entry {
                    pos,
                    rules: Default::default(),
                    song: None,
                    dropped: None,
                })
                .collect(),
            artists: Vec::new(),
            policy: None,
        }
    }

    pub fn has_songs(&self) -> bool {
        self.entries.iter().any(|e| e.song.is_some())
    }
}
