use crate::clock::{Breaknote, Clock};
use crate::daypart::{DaypartGrid, StationDayparts};
use crate::engine::Audit;
use crate::ids::{CatCode, ClockCode, LevelKey, SongId};
use crate::library::Song;
use crate::log::GeneratedHour;
use crate::policy::{Category, Dayparted, Depth, PolicyGrid, Proportion};
use crate::rotation::{Kick, ShuffleSetting};
use crate::rules::{PriorityList, RuleSettings, Slot};
use crate::station::{RunRecord, StationInfo};
use crate::time::{Date, DateHour, Weekday};

/// One committed edit. The UI and the engine apply it to memory at once and send it to the
/// store, which applies the whole set in one transaction.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Change {
    SetStationInfo(StationInfo),
    PutSetting {
        key: String,
        value: String,
    },
    PutSong(Box<Song>),
    PutCategory(Category),
    SetDepth {
        policy: u8,
        key: LevelKey,
        depth: Option<Depth>,
    },
    SetProportion {
        policy: u8,
        cat: CatCode,
        prop: Option<Proportion>,
    },
    SetDayparted {
        policy: u8,
        cat: CatCode,
        handling: Dayparted,
    },
    SetPolicyName {
        policy: u8,
        name: String,
    },
    SetPolicyGrid(PolicyGrid),
    /// Current plays of a packeted song; 0 clears it.
    SetPacketPlays {
        song: SongId,
        plays: u8,
    },
    PutBreaknote(Breaknote),
    PutClock(Clock),
    SetAssignment {
        /// Grid 1–9.
        grid: u8,
        day: Weekday,
        hour: u8,
        clock: Option<ClockCode>,
    },
    SetGridName {
        grid: u8,
        name: String,
    },
    SetRotation {
        days: Vec<u8>,
        anchor: Date,
    },
    SetGridDate {
        date: Date,
        grid: Option<u8>,
    },
    SetNoRepeat(crate::rotation::NoRepeat),
    /// Save (Some) or delete (None) a browse list.
    PutBrowseList {
        name: String,
        list: Option<crate::browse::List>,
    },
    /// A log format: 0 the work sheet, 1–3 formats 1–3.
    SetLogFormat {
        n: u8,
        format: Box<crate::logformat::LogFormat>,
    },
    PutNote(Box<crate::notes::Note>),
    PutTheme(crate::themes::Theme),
    /// Remove a theme. [`crate::themes::delete`] also takes it off songs.
    DeleteTheme(u16),
    /// One special scheduler's settings in one policy.
    SetSpecial {
        policy: u8,
        which: crate::themes::Scheduler,
        set: Box<crate::themes::SpecialSet>,
    },
    /// Remove a note. [`crate::notes::kill`] also takes it off songs and artists.
    DeleteNote(u32),
    /// An artist's notes, in slot order; empty removes them.
    SetArtistNotes {
        artist: String,
        notes: Vec<u32>,
    },
    /// The format assignment grid: weekday × hour, 1–3 or 0 for no log.
    SetLogGrid([[u8; 24]; 7]),
    /// Save (Some) or delete (None) a browse request.
    PutBrowseRequest {
        name: String,
        request: Option<crate::browse::Request>,
    },
    SetRecycle(Box<crate::rotation::Recycle>),
    /// Add or change (Some) or remove (None) a user, by the name's key (SPEC section 34).
    PutUser {
        name: String,
        user: Option<crate::users::User>,
    },
    /// Save (Some) or delete (None) report format 1–100.
    PutReportFormat {
        n: u8,
        format: Option<Box<crate::directory::ReportFormat>>,
    },
    SetKick {
        cat: CatCode,
        day: Weekday,
        kick: Option<Kick>,
    },
    SetShuffle {
        key: LevelKey,
        setting: ShuffleSetting,
    },
    PutHour {
        at: DateHour,
        hour: GeneratedHour,
    },
    RemoveHour(DateHour),
    SetStack {
        key: LevelKey,
        songs: Vec<SongId>,
    },
    PutSnapshot {
        date: Date,
        key: LevelKey,
        songs: Vec<SongId>,
        /// Current plays of the level's packeted songs (Q-63).
        plays: Vec<(SongId, u8)>,
    },
    RemoveSnapshot {
        date: Date,
        key: LevelKey,
    },
    RecordKick {
        cat: CatCode,
        date: Date,
    },
    ClearKickRecord {
        cat: CatCode,
        date: Date,
    },
    RecordShuffle {
        key: LevelKey,
        date: Date,
    },
    ClearShuffleRecord {
        key: LevelKey,
        date: Date,
    },
    PutRun(RunRecord),
    PutDaypartGrid(DaypartGrid),
    SetDayparts(StationDayparts),
    SetRuleSettings {
        policy: u8,
        rules: Box<RuleSettings>,
    },
    SetPriority {
        policy: u8,
        cat: CatCode,
        list: PriorityList,
    },
    PutAudit {
        slot: Slot,
        audit: Box<Audit>,
    },
    RemoveAudit(Slot),
    /// Remove a song from the library. [`crate::report::delete_song`] makes the other changes
    /// a deletion needs.
    DeleteSong(SongId),
    RemoveCategory(CatCode),
    RemoveClock(ClockCode),
    RemoveBreaknote(u32),
    RemoveDaypartGrid(u8),
}

/// Changes that must land together or not at all.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChangeSet {
    pub changes: Vec<Change>,
}

impl ChangeSet {
    pub fn one(change: Change) -> Self {
        Self {
            changes: vec![change],
        }
    }

    pub fn push(&mut self, change: Change) {
        self.changes.push(change);
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
}
