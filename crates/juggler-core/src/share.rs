//! Who may enter which area while others work on the same station (SPEC section 22).

use crate::time::Date;

/// What an area does to the station's data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    /// Changes library, policy, clocks or settings record by record.
    Edit,
    /// Moves stacks and the log as a whole: the schedulers.
    Schedule,
    /// Only reads.
    Read,
    /// Needs the station to itself.
    Exclusive,
}

/// An area of the program: its kind and the name others see.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Area {
    pub kind: Kind,
    pub name: String,
}

impl Area {
    pub fn new(kind: Kind, name: &str) -> Area {
        Area {
            kind,
            name: name.into(),
        }
    }
}

/// One user working on the station, as everyone sees them.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Seat {
    pub session: u32,
    pub user: String,
    pub area: Option<Area>,
    /// A day open with unsaved edits in the manual scheduler (Q-97).
    pub editing: Option<Date>,
}

/// The four multi-user messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Refusal {
    /// Entering an area that needs the station to itself while others work.
    Exclusive,
    /// Reading while someone has the station to themselves.
    Read,
    /// Entering a scheduler while others edit or schedule.
    Deny,
    /// Editing while someone schedules.
    Shared,
}

impl Refusal {
    pub fn title(self) -> &'static str {
        match self {
            Refusal::Exclusive => "Exclusive",
            Refusal::Read => "Read",
            Refusal::Deny => "Deny",
            Refusal::Shared => "Shared",
        }
    }

    /// The message, naming who is in the way and where.
    pub fn message(self, other: &Seat) -> String {
        let at = other
            .area
            .as_ref()
            .map(|a| a.name.as_str())
            .unwrap_or("the station");
        let why = match self {
            Refusal::Exclusive => "This needs the use of all data, which",
            Refusal::Read => "The data cannot be read while it",
            Refusal::Deny | Refusal::Shared => "This needs the use of some data, which",
        };
        format!(
            "{}: {why} is in use by {} ({at}). Ask them to finish up, or try again later.",
            self.title(),
            other.user
        )
    }
}

/// May someone enter an area of kind `want` while `others` are where they are (Q-113)? On a
/// refusal, the seat in the way.
pub fn check<'a>(
    want: Kind,
    others: impl IntoIterator<Item = &'a Seat>,
) -> Result<(), (Refusal, &'a Seat)> {
    for o in others {
        let Some(their) = o.area.as_ref().map(|a| a.kind) else {
            continue;
        };
        let refusal = match (want, their) {
            (Kind::Exclusive, _) => Some(Refusal::Exclusive),
            (Kind::Read, Kind::Exclusive) => Some(Refusal::Read),
            (Kind::Schedule, Kind::Edit | Kind::Schedule | Kind::Exclusive) => Some(Refusal::Deny),
            (Kind::Edit, Kind::Schedule | Kind::Exclusive) => Some(Refusal::Shared),
            _ => None,
        };
        if let Some(r) = refusal {
            return Err((r, o));
        }
    }
    Ok(())
}
