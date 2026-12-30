//! Milestone 5a fixtures (SPEC section 28): importing other layouts, additional information,
//! deleting songs, available IDs.

use juggler_core::policy::Category;
use juggler_core::report::{available_ids, delete_songs};
use juggler_core::*;
use juggler_store::import::songs_csv;
use juggler_store::mapping::{Mapping, header, songs_mapped, split_featured};

/// A chart playlist's layout: no IDs, categories or runtimes.
const CHART: &str = "ARTIST,TITLE,LABEL,YEAR,PLAYS
NOVA REED,MIDNIGHT TRAIN,HARBOR,2026,109
JUNO PARK F/ODE,GOLDEN HOUR,RIVERSIDE/EPIC,2025,52
SAM VALE,SIDE TO SIDE F/MIKA ROSS,REPUBLIC,2016,2
NOVA REED,\"STILL, HERE\",HARBOR,2026,40
";

fn today() -> Date {
    Date::from_ymd(2026, 10, 12).unwrap()
}

fn station() -> StationState {
    let mut st = StationState::default();
    for c in ['B', 'C'] {
        let code = CatCode::new(c).unwrap();
        st.policy.categories.insert(
            code,
            Category {
                code,
                name: c.into(),
                display_order: 0,
                pass: Some(1),
            },
        );
    }
    st
}

fn id(n: u32) -> SongId {
    SongId::new(&n.to_string()).unwrap()
}

fn mapping(st: &StationState) -> Mapping {
    let mut m = Mapping::for_header(st, &header(CHART).unwrap());
    m.category = Some(CatCode::new('B').unwrap());
    m.runtime = Runtime::parse("3:30");
    m.first_id = Some(1001);
    m.featured = true;
    m
}

#[test]
fn a_chart_playlist_maps_by_alias() {
    let st = station();
    let m = Mapping::for_header(&st, &header(CHART).unwrap());
    let f: Vec<Option<&str>> = m.columns.iter().map(|c| c.as_deref()).collect();
    assert_eq!(
        f,
        [
            Some("artist1"),
            Some("title"),
            Some("label"),
            Some("era"),
            None
        ]
    );
    // Without a category or first ID the mapping is not ready.
    assert!(m.check(&st).is_err());

    let mut st = station();
    let m = mapping(&st);
    let r = songs_mapped(&st, CHART, &m, today()).unwrap();
    assert!(r.rejects.is_empty(), "{:?}", r.rejects);
    assert_eq!(r.added, 4);
    st.apply(&r.changes);
    assert!(st.verify().is_empty(), "{:?}", st.verify());
    let s = &st.library[&id(1003)];
    assert_eq!(s.title, "SIDE TO SIDE");
    assert_eq!(s.artist2.as_deref(), Some("MIKA ROSS"));
    assert_eq!(s.era.as_deref(), Some("2016"));
    assert_eq!(s.extra.get(5), "REPUBLIC", "label");
    let s = &st.library[&id(1002)];
    assert_eq!(
        (s.artist1.as_str(), s.artist2.as_deref()),
        ("JUNO PARK", Some("ODE"))
    );
    assert_eq!(st.library[&id(1004)].title, "STILL, HERE");
    assert_eq!(st.library[&id(1001)].runtime, Runtime(210));
}

#[test]
fn importing_again_changes_only_what_changed() {
    let mut st = station();
    let m = mapping(&st);
    st.apply(&songs_mapped(&st, CHART, &m, today()).unwrap().changes);
    // The user moves a song to C and reorders B; the same file again changes nothing.
    let mut s = st.library[&id(1001)].clone();
    s.category = CatCode::new('C').unwrap();
    st.library.insert(s.id, s);
    let b = LevelKey::new(CatCode::new('B').unwrap(), 1);
    st.stacks.get_mut(&b).unwrap().retain(|x| *x != id(1001));
    st.stacks
        .entry(LevelKey::new(CatCode::new('C').unwrap(), 1))
        .or_default()
        .push(id(1001));
    st.stacks.get_mut(&b).unwrap().reverse();
    let order = st.stacks[&b].clone();
    let r = songs_mapped(&st, CHART, &m, today()).unwrap();
    assert_eq!(
        (r.added, r.updated, r.unchanged),
        (0, 0, 4),
        "{:?}",
        r.rejects
    );
    // A new label: only labels change; category, IDs and stack places stay.
    let relabelled = CHART.replace("HARBOR", "HARBOR UK");
    let r = songs_mapped(&st, &relabelled, &m, today()).unwrap();
    assert_eq!(r.updated, 2);
    st.apply(&r.changes);
    assert_eq!(st.library[&id(1001)].extra.get(5), "HARBOR UK");
    assert_eq!(st.library[&id(1001)].category, CatCode::new('C').unwrap());
    assert_eq!(st.stacks[&b], order);
    assert!(st.verify().is_empty(), "{:?}", st.verify());
    // The mapping is kept by the file's column names.
    let (k, v) = m.setting(&header(CHART).unwrap());
    st.settings.insert(k, v);
    assert_eq!(Mapping::for_header(&st, &header(CHART).unwrap()), m);
}

#[test]
fn a_plain_import_keeps_what_the_file_lacks() {
    let mut st = station();
    let full =
        "id,title,artist1,category,level,runtime,mood,composers\n7,One,Ann,B,1,3:00,4,Ann Lee\n";
    st.apply(&songs_csv(&st, full, today()).unwrap().changes);
    assert_eq!(st.library[&id(7)].mood, Some(4));
    assert_eq!(st.library[&id(7)].extra.get(1), "Ann Lee");
    let less = "id,title,artist1,category,level,runtime\n7,One (edit),Ann,B,1,3:00\n";
    st.apply(&songs_csv(&st, less, today()).unwrap().changes);
    let s = &st.library[&id(7)];
    assert_eq!(s.title, "One (edit)");
    assert_eq!(s.mood, Some(4), "Q-132");
    assert_eq!(s.extra.get(1), "Ann Lee");
    // An empty cell in a present column clears it.
    let cleared = "id,title,artist1,category,level,runtime,mood\n7,One,Ann,B,1,3:00,\n";
    st.apply(&songs_csv(&st, cleared, today()).unwrap().changes);
    assert_eq!(st.library[&id(7)].mood, None);
    // Too long for its field: rejected.
    let long = format!(
        "id,title,artist1,category,level,runtime,country\n8,T,A,B,1,3:00,{}\n",
        "x".repeat(21)
    );
    assert_eq!(songs_csv(&st, &long, today()).unwrap().rejects.len(), 1);
}

#[test]
fn featured_artists_split() {
    assert_eq!(
        split_featured("YEAH F/LUDACRIS & LIL JON"),
        ("YEAH".into(), Some("LUDACRIS & LIL JON".into()))
    );
    assert_eq!(
        split_featured("Song (feat. Someone)"),
        ("Song".into(), Some("Someone".into()))
    );
    assert_eq!(split_featured("Left Feat"), ("Left Feat".into(), None));
}

#[test]
fn deleting_a_category_or_a_list() {
    let mut st = station();
    let csv =
        "id,title,artist1,category,level,runtime\n1,A,X,B,1,3:00\n2,B,Y,C,1,3:00\n3,C,Z,C,1,3:00\n";
    st.apply(&songs_csv(&st, csv, today()).unwrap().changes);
    let c = CatCode::new('C').unwrap();
    let ids: std::collections::BTreeSet<SongId> = st
        .library
        .values()
        .filter(|s| s.category == c)
        .map(|s| s.id)
        .collect();
    st.apply(&delete_songs(&st, &ids));
    assert_eq!(st.library.len(), 1);
    assert!(st.policy.categories.contains_key(&c), "the category stays");
    assert!(
        st.stacks
            .get(&LevelKey::new(c, 1))
            .is_none_or(|v| v.is_empty())
    );
    assert!(st.verify().is_empty(), "{:?}", st.verify());
}

#[test]
fn available_id_numbers() {
    let mut st = station();
    let mut csv = String::from("id,title,artist1,category,level,runtime\n");
    for n in [1, 2, 3, 7, 10] {
        csv.push_str(&format!("{n},T{n},A,B,1,3:00\n"));
    }
    st.apply(&songs_csv(&st, &csv, today()).unwrap().changes);
    assert_eq!(available_ids(&st), ["4–6", "8–9", "above 10"]);
}

/// The play export: one row per song played, in air order, with the rights fields.
#[test]
fn play_export_lists_each_play() {
    use juggler_core::clock::{ClockPos, PosRules};
    use juggler_core::log::{Entry, GeneratedHour, Placed};
    let mut st = station();
    let csv = "id,title,artist1,category,level,runtime,composers,publishers,label\n\
               1,One,Ann,B,1,3:00,Ann Lee,Big Music,Harbor\n2,\"Two, Too\",Bo,B,1,4:00,,,\n";
    st.apply(&songs_csv(&st, csv, today()).unwrap().changes);
    let music = ClockPos::Music {
        cat: CatCode::new('B').unwrap(),
        level: Some(1),
    };
    let mut gh = GeneratedHour::plain(ClockCode::parse("AA").unwrap(), &[]);
    for (pos, n) in [
        (music, Some(1)),
        (ClockPos::Breaknote(1), None),
        (music, Some(2)),
    ] {
        gh.entries.push(Entry {
            pos,
            rules: PosRules::default(),
            song: n.map(|n| (id(n), Placed::Automatic)),
            dropped: None,
        });
    }
    st.log.insert(DateHour::new(today(), 9), gh);
    let text = juggler_store::export::plays(&st, today(), today());
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3, "{text}");
    assert!(lines[0].starts_with("date,air_time,song_id,title"));
    assert!(
        lines[1].starts_with("2026-10-12,09:00:00,1,One,Ann,,,Ann Lee,Big Music,,,Harbor"),
        "{text}"
    );
    assert!(
        lines[2].starts_with("2026-10-12,09:03:00,2,\"Two, Too\",Bo"),
        "{text}"
    );
}
