//! Stack items (SPEC section 14, packets). A stored stack is an order of songs; a packet stands
//! where its first song stands and its songs keep their own order, front first. Operations here
//! work on items and write the stack back with each packet's songs together.

use std::collections::BTreeMap;

use crate::ids::SongId;
use crate::library::Song;

/// Default diggable limit: packets numbered below it are diggable (Q-65).
pub const DIGGABLE_LIMIT: u16 = 2000;

/// One stack position.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Item {
    Song(SongId),
    /// A packet number and its songs, front first.
    Packet(u16, Vec<SongId>),
}

impl Item {
    /// The song that leads the item: the song itself, or the packet's front song.
    pub fn front(&self) -> SongId {
        match self {
            Item::Song(id) => *id,
            Item::Packet(_, songs) => songs[0],
        }
    }
    pub fn contains(&self, id: SongId) -> bool {
        match self {
            Item::Song(s) => *s == id,
            Item::Packet(_, songs) => songs.contains(&id),
        }
    }
}

/// Does any song of this stack sit in a packet?
pub fn has_packets(stack: &[SongId], library: &BTreeMap<SongId, Song>) -> bool {
    stack
        .iter()
        .any(|id| library.get(id).is_some_and(|s| s.packet.is_some()))
}

/// Group a stack into items.
pub fn items(stack: &[SongId], library: &BTreeMap<SongId, Song>) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::with_capacity(stack.len());
    let mut at: BTreeMap<u16, usize> = BTreeMap::new();
    for &id in stack {
        match library.get(&id).and_then(|s| s.packet) {
            Some(p) => match at.get(&p) {
                Some(&i) => {
                    if let Item::Packet(_, songs) = &mut out[i] {
                        songs.push(id);
                    }
                }
                None => {
                    at.insert(p, out.len());
                    out.push(Item::Packet(p, vec![id]));
                }
            },
            None => out.push(Item::Song(id)),
        }
    }
    out
}

/// Write items back as a stack.
pub fn flatten(items: &[Item]) -> Vec<SongId> {
    let mut out = Vec::new();
    for it in items {
        match it {
            Item::Song(id) => out.push(*id),
            Item::Packet(_, songs) => out.extend_from_slice(songs),
        }
    }
    out
}

/// Number of items: songs, less packeted songs, plus packets (Q-57).
pub fn item_count(stack: &[SongId], library: &BTreeMap<SongId, Song>) -> usize {
    let mut packets = std::collections::BTreeSet::new();
    let mut n = 0;
    for id in stack {
        match library.get(id).and_then(|s| s.packet) {
            Some(p) => {
                if packets.insert(p) {
                    n += 1;
                }
            }
            None => n += 1,
        }
    }
    n
}

/// Where an item lands when it goes `percent` of the way back among `others` other items
/// (Q-59): round(others × percent ÷ 100), half up, from 0 at the top.
pub fn back_position(others: usize, percent: u8) -> usize {
    let p = percent.clamp(1, 100) as usize;
    ((others * p * 2 + 100) / 200).min(others)
}

/// Move item `i` to `to`, counted among the other items.
pub fn move_item<T>(v: &mut Vec<T>, i: usize, to: usize) {
    let it = v.remove(i);
    let to = to.min(v.len());
    v.insert(to, it);
}

/// Move a song back as a play would, without counting packet plays: its item goes back by the
/// song's percentage back, and a packeted song whose target is 1 first goes to the back of its
/// packet. The manual scheduler uses this for a hand-placed song (Q-12, Q-66).
pub fn played(stack: &mut Vec<SongId>, library: &BTreeMap<SongId, Song>, id: SongId) {
    let Some(song) = library.get(&id) else {
        return;
    };
    let mut items = items(stack, library);
    let Some(i) = items.iter().position(|it| it.contains(id)) else {
        return;
    };
    if let Item::Packet(_, songs) = &mut items[i]
        && song.packet_target <= 1
        && let Some(j) = songs.iter().position(|x| *x == id)
    {
        let n = songs.len() - 1;
        move_item(songs, j, n);
    }
    let to = back_position(items.len() - 1, song.percent_back);
    move_item(&mut items, i, to);
    *stack = flatten(&items);
}

/// Is packet `n` diggable under the station's limit?
pub fn diggable(n: u16, limit: u16) -> bool {
    n < limit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::CatCode;
    use crate::time::Runtime;

    fn lib(packets: &[(u32, Option<u16>)]) -> BTreeMap<SongId, Song> {
        packets
            .iter()
            .map(|&(n, p)| {
                let id = SongId::new(&n.to_string()).unwrap();
                let mut s = Song::new(id, "t", "a", CatCode::new('A').unwrap(), 1, Runtime(200));
                s.packet = p;
                (id, s)
            })
            .collect()
    }

    fn ids(v: &[u32]) -> Vec<SongId> {
        v.iter()
            .map(|n| SongId::new(&n.to_string()).unwrap())
            .collect()
    }

    #[test]
    fn packets_stand_at_their_first_song() {
        let l = lib(&[(1, None), (2, Some(10)), (3, Some(10)), (4, None)]);
        let it = items(&ids(&[2, 1, 3, 4]), &l);
        assert_eq!(it.len(), 3);
        assert_eq!(flatten(&it), ids(&[2, 3, 1, 4]));
        assert_eq!(item_count(&ids(&[2, 1, 3, 4]), &l), 3);
    }

    #[test]
    fn percentage_back_fixture() {
        // Ten songs, the top one at 50%: nine others, round(4.5) = 5, the sixth position.
        assert_eq!(back_position(9, 50), 5);
        assert_eq!(back_position(9, 100), 9);
        assert_eq!(back_position(0, 50), 0);
    }
}
