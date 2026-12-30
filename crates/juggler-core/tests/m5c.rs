//! Milestone 5c fixtures (SPEC section 30): criteria, the Q filter, non-diggable packets and
//! flow graphs.

use std::collections::BTreeSet;

use juggler_core::find::*;
use juggler_core::library::Song;
use juggler_core::*;

fn cat(c: char) -> CatCode {
    CatCode::new(c).unwrap()
}

fn id(n: u32) -> SongId {
    SongId::new(&n.to_string()).unwrap()
}

/// Songs 1–8: (title, artist, category, level, mood, runtime seconds).
fn station() -> StationState {
    let mut st = StationState::default();
    let songs = [
        ("Rain On Me", "Ann", 'A', 1, 4, 150),
        ("Purple Rain", "Bob", 'G', 1, 2, 225),
        ("Sunny", "Cy", 'G', 2, 4, 226),
        ("Kentucky Rain", "Ann", 'G', 1, 5, 149),
        ("Day", "Dee", 'A', 1, 4, 300),
        ("Night", "Ann", 'A', 1, 1, 200),
        ("Noon", "Eve", 'A', 1, 3, 200),
        ("Dusk", "Fay", 'A', 1, 4, 200),
    ];
    for (i, (t, a, c, l, m, r)) in songs.into_iter().enumerate() {
        let mut s = Song::new(id(i as u32 + 1), t, a, cat(c), l, Runtime(r));
        s.mood = Some(m);
        st.library.insert(s.id, s);
    }
    st
}

fn sorted(mut v: Vec<SongId>) -> Vec<SongId> {
    v.sort();
    v
}

#[test]
fn criteria_searches() {
    let mut st = station();
    let none = BTreeSet::new();
    assert_eq!(
        sorted(criteria(&st, &Criteria::Title("*RAIN*".into()), &none)),
        vec![id(1), id(2), id(4)]
    );
    assert_eq!(
        sorted(criteria(&st, &Criteria::Category(cat('G'), Some(1)), &none)),
        vec![id(2), id(4)]
    );
    st.library.get_mut(&id(3)).unwrap().packet = Some(7);
    assert_eq!(criteria(&st, &Criteria::Packet(None), &none), vec![id(3)]);
    assert_eq!(criteria(&st, &Criteria::Id("*".into()), &none).len(), 8);
    // Specific levels: only A1 for an artist search.
    let a1: BTreeSet<LevelKey> = [LevelKey::new(cat('A'), 1)].into_iter().collect();
    assert_eq!(
        sorted(criteria(&st, &Criteria::Artist("Ann".into()), &a1)),
        vec![id(1), id(6)]
    );
    assert_eq!(
        criteria(&st, &Criteria::Artist("Ann".into()), &none).len(),
        3
    );
}

#[test]
fn q_filter_values_and_ranges() {
    let st = station();
    let a1 = LevelKey::new(cat('A'), 1);
    let none = BTreeSet::new();
    let level = q_source(&st, a1, QSource::Level, &none);
    assert_eq!(q_values(&st, &level, QChar::Mood), ["1", "3", "4"]);
    let fours = q_filter(&st, &level, QChar::Mood, &QValue::Code("4".into()));
    assert_eq!(sorted(fours), vec![id(1), id(5), id(8)]);
    // 2:30–3:45 includes both ends.
    let all = q_source(&st, a1, QSource::All, &none);
    let (_, lo, hi) = RUNTIME_RANGES[1];
    let mid = q_filter(&st, &all, QChar::Runtime, &QValue::Runtime(lo, hi));
    assert_eq!(sorted(mid), vec![id(1), id(2), id(6), id(7), id(8)]);
    // All songs: other levels come too.
    let fours = q_filter(&st, &all, QChar::Mood, &QValue::Code("4".into()));
    assert_eq!(fours.len(), 4);
}

#[test]
fn non_diggable_packets_show_one_song() {
    let mut st = station();
    for n in [5, 7, 8] {
        st.library.get_mut(&id(n)).unwrap().packet = Some(2001);
    }
    let order = vec![id(7), id(1), id(5), id(8), id(6)];
    assert_eq!(trim_packets(&st, &order, 2000), vec![id(7), id(1), id(6)]);
    // Below the limit the packet is diggable: everything shows.
    assert_eq!(trim_packets(&st, &order, 3000), order);
}

#[test]
fn flow_graph_bars() {
    let mut st = station();
    let sc = scale(&st, Graph::Mood);
    let low = bar(&st.library[&id(6)], Graph::Mood, &sc, 20);
    let high = bar(&st.library[&id(4)], Graph::Mood, &sc, 20);
    assert!(low.ends_with(" 1") && high.ends_with(" 5"));
    assert!(low.len() < high.len(), "{low} / {high}");
    st.library.get_mut(&id(1)).unwrap().tempo = Some("SS".into());
    st.library.get_mut(&id(2)).unwrap().tempo = Some("FF".into());
    let sc = scale(&st, Graph::Tempo);
    assert!(
        bar(&st.library[&id(1)], Graph::Tempo, &sc, 20).len()
            < bar(&st.library[&id(2)], Graph::Tempo, &sc, 20).len()
    );
    st.library.get_mut(&id(1)).unwrap().era = Some("1980".into());
    st.library.get_mut(&id(2)).unwrap().era = Some("1960".into());
    let sc = scale(&st, Graph::Era);
    let e80 = bar(&st.library[&id(1)], Graph::Era, &sc, 20);
    let e60 = bar(&st.library[&id(2)], Graph::Era, &sc, 20);
    assert!(e60.len() < e80.len(), "{e60} / {e80}");
    assert_eq!(bar(&st.library[&id(3)], Graph::Era, &sc, 20), "");
}
