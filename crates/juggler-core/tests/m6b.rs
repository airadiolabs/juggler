//! Milestone 6b fixtures (SPEC section 34): which right each change needs.

use juggler_core::clock::Clock;
use juggler_core::library::Song;
use juggler_core::log::GeneratedHour;
use juggler_core::users::*;
use juggler_core::*;

fn song() -> Change {
    Change::PutSong(Box::new(Song::new(
        SongId::new("1").unwrap(),
        "T",
        "A",
        CatCode::new('A').unwrap(),
        1,
        Runtime(200),
    )))
}

fn clock() -> Change {
    let c = ClockCode::parse("AA").unwrap();
    Change::PutClock(Clock::new(c, "C", vec![]))
}

fn hour() -> Change {
    Change::PutHour {
        at: DateHour::new(Date::from_ymd(2026, 10, 12).unwrap(), 9),
        hour: GeneratedHour::plain(ClockCode::parse("AA").unwrap(), &[]),
    }
}

fn user() -> Change {
    Change::PutUser {
        name: "ann".into(),
        user: Some(User {
            name: "Ann".into(),
            hash: "$argon2id$secret".into(),
            rights: Rights::ALL,
        }),
    }
}

fn set(cs: Vec<Change>) -> ChangeSet {
    ChangeSet { changes: cs }
}

#[test]
fn each_change_needs_its_right() {
    let none = Rights::default();
    let library = Rights {
        library: true,
        ..none
    };
    let scheduler = Rights {
        schedule: true,
        library: true,
        ..none
    };
    assert!(allowed(library, &set(vec![song()])).is_ok());
    assert_eq!(
        allowed(library, &set(vec![clock()])),
        Err("You need the policy right".into())
    );
    assert!(allowed(scheduler, &set(vec![hour()])).is_ok());
    assert!(allowed(library, &set(vec![hour()])).is_err());
    assert!(allowed(scheduler, &set(vec![user()])).is_err());
    assert!(allowed(Rights::ALL, &set(vec![user()])).is_ok());
    let setting = Change::PutSetting {
        key: "x".into(),
        value: "y".into(),
    };
    assert!(allowed(none, &set(vec![setting])).is_ok());
    // A set mixing two needs both.
    assert!(allowed(library, &set(vec![song(), hour()])).is_err());
    assert!(allowed(scheduler, &set(vec![song(), hour()])).is_ok());
    // Stacks move from the reorder screen or a scheduler: either right will do.
    let stack = Change::SetStack {
        key: LevelKey::new(CatCode::new('A').unwrap(), 1),
        songs: vec![],
    };
    let only_schedule = Rights {
        schedule: true,
        ..none
    };
    assert!(allowed(only_schedule, &set(vec![stack.clone()])).is_ok());
    assert!(allowed(none, &set(vec![stack])).is_err());
}

#[test]
fn users_and_hashes() {
    let mut st = StationState::default();
    assert_eq!(rights_of(&st, "anyone"), Rights::ALL, "no users: everyone");
    st.apply(&set(vec![user()]));
    assert_eq!(rights_of(&st, "ANN"), Rights::ALL, "names ignore case");
    assert_eq!(rights_of(&st, "bob"), Rights::default());
    assert!(
        without_hashes(&st.users)
            .values()
            .all(|u| u.hash.is_empty())
    );
    let stripped = strip_hashes(&set(vec![user()]));
    assert!(
        matches!(&stripped.changes[0], Change::PutUser { user: Some(u), .. } if u.hash.is_empty())
    );
    assert!(has_supervisor(&st.users));
    assert_eq!(Rights::parse(&Rights::ALL.encode()), Rights::ALL);
    assert_eq!(Rights::default().encode(), "....");
}
