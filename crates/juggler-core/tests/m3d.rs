//! Milestone 3d fixtures (SPEC section 22): who may enter which area.

use juggler_core::share::{Area, Kind, Refusal, Seat, check};

fn seat(user: &str, kind: Kind, name: &str) -> Seat {
    Seat {
        session: 1,
        user: user.into(),
        area: Some(Area::new(kind, name)),
        editing: None,
    }
}

fn refused(want: Kind, others: &[&Seat]) -> Option<Refusal> {
    check(want, others.iter().copied()).err().map(|(r, _)| r)
}

#[test]
fn areas_keep_scheduling_apart_from_editing() {
    let library = seat("Ann", Kind::Edit, "Library");
    let day = seat("Bob", Kind::Schedule, "Day scheduler");
    let import = seat("Cy", Kind::Exclusive, "Import");
    let idle = Seat {
        area: None,
        ..seat("Di", Kind::Read, "")
    };
    assert_eq!(refused(Kind::Schedule, &[&library]), Some(Refusal::Deny));
    assert_eq!(refused(Kind::Edit, &[&day]), Some(Refusal::Shared));
    assert_eq!(refused(Kind::Read, &[&day]), None);
    assert_eq!(refused(Kind::Read, &[&import]), Some(Refusal::Read));
    assert_eq!(
        refused(Kind::Exclusive, &[&library]),
        Some(Refusal::Exclusive)
    );
    // Two schedulers would move the same stacks (Q-113).
    assert_eq!(refused(Kind::Schedule, &[&day]), Some(Refusal::Deny));
    // Editing beside editing: last saved wins.
    assert_eq!(refused(Kind::Edit, &[&library]), None);
    // Alone, or with others at the menus, nothing is refused.
    assert_eq!(refused(Kind::Exclusive, &[]), None);
    assert_eq!(refused(Kind::Exclusive, &[&idle]), None);
    let others = [library];
    let (r, who) = check(Kind::Schedule, &others).unwrap_err();
    assert_eq!(
        r.message(who),
        "Deny: This needs the use of some data, which is in use by Ann (Library). Ask them to \
         finish up, or try again later."
    );
}
