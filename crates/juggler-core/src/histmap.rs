//! History map data (SPEC section 9): when a song or a group of songs was scheduled. The same
//! data feeds the screen and `juggler histmap --json`, which the golden tests compare.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::ids::{CatCode, LevelKey, SongId};
use crate::station::StationState;
use crate::time::{Date, DateHour};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Selection {
    Song(SongId),
    /// Exact artist name, either artist slot.
    Artist(String),
    /// Exact title.
    Title(String),
    Category {
        cat: CatCode,
        level: Option<u8>,
    },
    Ids(Vec<SongId>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Display {
    /// One map per song.
    Individual,
    /// One map for the whole group.
    Combined,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Map {
    pub songs: Vec<SongId>,
    /// One row per date, newest first; plays per clock hour from midnight.
    pub rows: Vec<(Date, [u16; 24])>,
    /// For a single song: the hours its daypart grid restricts, shaded on the map.
    pub restricted: Option<[[bool; 24]; 7]>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HistoryMap {
    pub from: Date,
    pub to: Date,
    pub display: Display,
    pub maps: Vec<Map>,
}

/// Blank for no play, `*` for one, a digit for 2–9, `#` for more.
pub fn cell(plays: u16) -> char {
    match plays {
        0 => ' ',
        1 => '*',
        2..=9 => (b'0' + plays as u8) as char,
        _ => '#',
    }
}

/// The songs a selection names, in display order: stack order for a category, ID order
/// otherwise.
pub fn select(st: &StationState, sel: &Selection) -> Vec<SongId> {
    match sel {
        Selection::Song(id) => st
            .library
            .contains_key(id)
            .then_some(*id)
            .into_iter()
            .collect(),
        Selection::Ids(ids) => ids
            .iter()
            .copied()
            .filter(|i| st.library.contains_key(i))
            .collect(),
        Selection::Artist(a) => st
            .library
            .values()
            .filter(|s| s.has_artist(a))
            .map(|s| s.id)
            .collect(),
        Selection::Title(t) => st
            .library
            .values()
            .filter(|s| &s.title == t)
            .map(|s| s.id)
            .collect(),
        Selection::Category { cat, level } => {
            let levels: Vec<u8> = match level {
                Some(l) => vec![*l],
                None => (1..=crate::ids::LEVELS).collect(),
            };
            levels
                .into_iter()
                .flat_map(|l| {
                    st.stacks
                        .get(&LevelKey::new(*cat, l))
                        .cloned()
                        .unwrap_or_default()
                })
                .collect()
        }
    }
}

pub fn history_map(
    st: &StationState,
    sel: &Selection,
    from: Date,
    to: Date,
    display: Display,
) -> HistoryMap {
    let songs = select(st, sel);
    let mut plays: BTreeMap<SongId, BTreeMap<Date, [u16; 24]>> = BTreeMap::new();
    for (at, h) in st.log.range(DateHour::new(from, 0)..=DateHour::new(to, 23)) {
        for e in &h.entries {
            if let Some((id, _)) = e.song {
                plays
                    .entry(id)
                    .or_default()
                    .entry(at.date)
                    .or_insert([0; 24])[at.hour as usize] += 1;
            }
        }
    }
    let rows_for = |group: &[SongId]| -> Vec<(Date, [u16; 24])> {
        let mut rows = Vec::new();
        let mut d = to;
        while d >= from {
            let mut row = [0u16; 24];
            for id in group {
                if let Some(r) = plays.get(id).and_then(|m| m.get(&d)) {
                    for h in 0..24 {
                        row[h] += r[h];
                    }
                }
            }
            rows.push((d, row));
            d = d.add_days(-1);
        }
        rows
    };
    // Shading for a single song: the hours its daypart grid restricts (SPEC section 9).
    let shade = |group: &[SongId]| -> Option<[[bool; 24]; 7]> {
        let [id] = group else { return None };
        let g = st.library.get(id)?.daypart_grid?;
        st.daypart_grids.get(&g).map(|g| g.restricted)
    };
    let maps = match display {
        Display::Combined => vec![Map {
            rows: rows_for(&songs),
            restricted: shade(&songs),
            songs,
        }],
        Display::Individual => songs
            .iter()
            .map(|id| Map {
                songs: vec![*id],
                rows: rows_for(&[*id]),
                restricted: shade(&[*id]),
            })
            .collect(),
    };
    HistoryMap {
        from,
        to,
        display,
        maps,
    }
}

impl HistoryMap {
    /// Stable JSON for golden tests: song IDs, dates and 24-character cell strings only.
    pub fn to_json(&self) -> String {
        let mut s = String::new();
        let _ = write!(
            s,
            "{{\"from\":\"{}\",\"to\":\"{}\",\"display\":\"{}\",\"maps\":[",
            self.from,
            self.to,
            match self.display {
                Display::Individual => "individual",
                Display::Combined => "combined",
            }
        );
        for (i, m) in self.maps.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str("{\"songs\":[");
            for (j, id) in m.songs.iter().enumerate() {
                let _ = write!(s, "{}\"{id}\"", if j > 0 { "," } else { "" });
            }
            s.push_str("],\"rows\":[");
            for (j, (d, row)) in m.rows.iter().enumerate() {
                let cells: String = row.iter().map(|&n| cell(n)).collect();
                let _ = write!(
                    s,
                    "{}{{\"date\":\"{d}\",\"cells\":\"{cells}\"",
                    if j > 0 { "," } else { "" }
                );
                if let Some(r) = &m.restricted {
                    let shade: String = r[d.weekday().index()]
                        .iter()
                        .map(|&x| if x { '#' } else { ' ' })
                        .collect();
                    let _ = write!(s, ",\"restricted\":\"{shade}\"");
                }
                s.push('}');
            }
            s.push_str("]}");
        }
        s.push_str("]}");
        s
    }
}
