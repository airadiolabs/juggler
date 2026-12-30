//! Users and rights on a shared station (SPEC section 34; Q-152–Q-154). The password hash is
//! made and checked outside the core; here are the users, their rights and which right each
//! change needs.

use std::collections::BTreeMap;

use crate::{Change, ChangeSet, StationState};

/// What a user may change (Q-153). Viewing, analyses and reports need none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rights {
    pub library: bool,
    pub policy: bool,
    pub schedule: bool,
    pub supervisor: bool,
}

impl Rights {
    pub const ALL: Rights = Rights {
        library: true,
        policy: true,
        schedule: true,
        supervisor: true,
    };

    /// `LPSU`, a dot for each right not held.
    pub fn encode(self) -> String {
        [
            (self.library, 'L'),
            (self.policy, 'P'),
            (self.schedule, 'S'),
            (self.supervisor, 'U'),
        ]
        .iter()
        .map(|(on, c)| if *on { *c } else { '.' })
        .collect()
    }

    pub fn parse(s: &str) -> Rights {
        Rights {
            library: s.contains('L'),
            policy: s.contains('P'),
            schedule: s.contains('S'),
            supervisor: s.contains('U'),
        }
    }

    fn has(self, r: Right) -> bool {
        match r {
            Right::Library => self.library,
            Right::Policy => self.policy,
            Right::Schedule => self.schedule,
            Right::Supervisor => self.supervisor,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Right {
    Library,
    Policy,
    Schedule,
    Supervisor,
}

impl Right {
    pub fn name(self) -> &'static str {
        match self {
            Right::Library => "library",
            Right::Policy => "policy",
            Right::Schedule => "schedule",
            Right::Supervisor => "supervisor",
        }
    }
}

/// One user. `hash` is a PHC string; empty in the copy a joined program receives (Q-154).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct User {
    pub name: String,
    pub hash: String,
    pub rights: Rights,
}

/// The key a user is kept under: names match without regard to case.
pub fn key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// The rights a change needs: one right, or either of two; none for settings, report formats,
/// viewing and the like.
fn need(c: &Change) -> Option<(Right, Option<Right>)> {
    use Right::*;
    let one = |r| Some((r, None));
    let either = |a, b| Some((a, Some(b)));
    match c {
        Change::PutSetting { .. } | Change::PutReportFormat { .. } => None,
        Change::SetStationInfo(_) | Change::PutUser { .. } => one(Supervisor),
        Change::PutSong(_)
        | Change::DeleteSong(_)
        | Change::PutBrowseList { .. }
        | Change::PutBrowseRequest { .. }
        | Change::PutNote { .. }
        | Change::DeleteNote(_)
        | Change::SetArtistNotes { .. }
        | Change::PutTheme(_)
        | Change::DeleteTheme(_)
        | Change::PutDaypartGrid(_)
        | Change::RemoveDaypartGrid(_) => one(Library),
        Change::PutCategory(_)
        | Change::RemoveCategory(_)
        | Change::SetDepth { .. }
        | Change::SetProportion { .. }
        | Change::SetDayparted { .. }
        | Change::SetPolicyName { .. }
        | Change::SetPolicyGrid(_)
        | Change::PutBreaknote(_)
        | Change::RemoveBreaknote(_)
        | Change::PutClock(_)
        | Change::RemoveClock(_)
        | Change::SetAssignment { .. }
        | Change::SetGridName { .. }
        | Change::SetRotation { .. }
        | Change::SetGridDate { .. }
        | Change::SetSpecial { .. }
        | Change::SetLogFormat { .. }
        | Change::SetLogGrid(_)
        | Change::SetDayparts(_)
        | Change::SetRuleSettings { .. }
        | Change::SetPriority { .. } => one(Policy),
        Change::PutHour { .. }
        | Change::RemoveHour(_)
        | Change::PutRun(_)
        | Change::PutAudit { .. }
        | Change::RemoveAudit(_) => one(Schedule),
        // The reorder screen and the schedulers both move stacks and their records.
        Change::SetStack { .. }
        | Change::PutSnapshot { .. }
        | Change::RemoveSnapshot { .. }
        | Change::SetPacketPlays { .. }
        | Change::RecordKick { .. }
        | Change::ClearKickRecord { .. }
        | Change::RecordShuffle { .. }
        | Change::ClearShuffleRecord { .. } => either(Library, Schedule),
        // The day scheduler's own settings.
        Change::SetRecycle(_)
        | Change::SetNoRepeat(_)
        | Change::SetKick { .. }
        | Change::SetShuffle { .. } => either(Schedule, Policy),
    }
}

/// May a user with `r` make every change in the set? Else the first right missing (Q-154).
pub fn allowed(r: Rights, cs: &ChangeSet) -> Result<(), String> {
    for c in &cs.changes {
        if let Some((a, b)) = need(c)
            && !r.has(a)
            && !b.is_some_and(|b| r.has(b))
        {
            return Err(format!("You need the {} right", a.name()));
        }
    }
    Ok(())
}

/// A user's rights on this station: everything while it has no users (Q-111); nothing for a
/// name it does not know.
pub fn rights_of(st: &StationState, name: &str) -> Rights {
    if st.users.is_empty() {
        return Rights::ALL;
    }
    st.users
        .get(&key(name))
        .map(|u| u.rights)
        .unwrap_or_default()
}

/// The users with their hashes taken out, for a joined program (Q-154).
pub fn without_hashes(users: &BTreeMap<String, User>) -> BTreeMap<String, User> {
    users
        .iter()
        .map(|(k, u)| {
            (
                k.clone(),
                User {
                    hash: String::new(),
                    ..u.clone()
                },
            )
        })
        .collect()
}

/// The same set with password hashes blanked, to pass on to joined programs.
pub fn strip_hashes(cs: &ChangeSet) -> ChangeSet {
    ChangeSet {
        changes: cs
            .changes
            .iter()
            .map(|c| match c {
                Change::PutUser {
                    name,
                    user: Some(u),
                } => Change::PutUser {
                    name: name.clone(),
                    user: Some(User {
                        hash: String::new(),
                        ..u.clone()
                    }),
                },
                other => other.clone(),
            })
            .collect(),
    }
}

/// Would the users still have a supervisor? (There must always be one.)
pub fn has_supervisor(users: &BTreeMap<String, User>) -> bool {
    users.is_empty() || users.values().any(|u| u.rights.supervisor)
}
