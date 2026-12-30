//! Key bindings as data. Screen code asks "which action is this chord on my screen?" and never
//! looks at keys itself (rule 6).
//!
//! A profile is TOML: one table per section, `action = ["key", "alternate"]`. Sections are
//! `global` (the conventions every screen shares), `app` (window-level keys that work on every
//! screen), and one per screen. A screen sees its own bindings first, then the global actions
//! it uses; a screen binding on the same key as a global one wins on that screen (menus bind
//! F1–F9 to their options, for example). A user profile replaces individual bindings; an
//! empty list unbinds an action.

use std::collections::{BTreeMap, HashMap};

use crate::input::Chord;

macro_rules! actions {
    ($($v:ident = $name:literal, $label:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Action { $($v),* }
        impl Action {
            pub const ALL: &'static [Action] = &[$(Action::$v),*];
            /// The name used in profile files.
            pub fn name(self) -> &'static str { match self { $(Action::$v => $name),* } }
            /// The word shown in a key legend.
            pub fn label(self) -> &'static str { match self { $(Action::$v => $label),* } }
        }
    };
}

actions! {
    // global conventions (SPEC section 4)
    Back = "back", "Back";
    Help = "help", "Help";
    Commit = "commit", "Save";
    NextField = "next_field", "Move";
    PrevField = "prev_field", "Move";
    Up = "up", "Move";
    Down = "down", "Move";
    Left = "left", "Move";
    Right = "right", "Move";
    PageUp = "page_up", "Move";
    PageDown = "page_down", "Move";
    Home = "home", "Move";
    End = "end", "Move";
    FirstRow = "first_row", "Move";
    LastRow = "last_row", "Move";
    Open = "open", "Select";
    Toggle = "toggle", "Toggle";
    Insert = "insert", "Insert";
    Delete = "delete", "Erase";
    PickList = "pick_list", "List";
    Export = "export", "Export";
    // window level
    FontBigger = "font_bigger", "Bigger";
    FontSmaller = "font_smaller", "Smaller";
    ToggleWindow = "toggle_window", "Window";
    // menus
    Option1 = "option_1", "Choose";
    Option2 = "option_2", "Choose";
    Option3 = "option_3", "Choose";
    Option4 = "option_4", "Choose";
    Option5 = "option_5", "Choose";
    Option6 = "option_6", "Choose";
    Option7 = "option_7", "Choose";
    Option8 = "option_8", "Choose";
    Option9 = "option_9", "Choose";
    // text fields
    Backspace = "backspace", "Erase";
    ClearField = "clear_field", "Clear";
    // doctor
    Finish = "finish", "Finish (3×)";
    // song card
    ToggleAutosave = "toggle_autosave", "Auto-save";
    DeleteHistory = "delete_history", "Delete history";
    DeleteSong = "delete_song", "Delete song";
    History = "history", "History";
    // lists
    Carry = "move", "Carry";
    Kick = "kick", "Kick";
    Shuffle = "shuffle", "Shuffle";
    Spread = "spread", "Spread";
    // grids
    CopyAbove = "copy_above", "Copy above";
    CopyLeft = "copy_left", "Copy left";
    CopyRow = "copy_row", "Copy day";
    // rule settings and priorities
    Preferred = "preferred", "Preferred";
    CopyNormalPreferred = "copy_normal_preferred", "Copy";
    CopyList = "copy_list", "Copy list";
    // policies
    PrevPolicy = "prev_policy", "Policy";
    NextPolicy = "next_policy", "Policy";
    Dayparted = "dayparted", "Dayparted";
    PolicyNames = "policy_names", "Names";
    CopyPolicy = "copy_policy", "Copy policy";
    PriorDays = "prior_days", "Prior days";
    RegionRules = "region_rules", "Rules";
    DaypartRegions = "daypart_regions", "Daypart regions";
    EditRule = "edit_rule", "Edit rule";
    PositionRules = "position_rules", "Rules";
    UsePolicy = "use_policy", "Use policy";
    GridName = "grid_name", "Name";
    CopyGrid = "copy_grid", "Copy grid";
    WeekStart = "week_start", "Week start";
    // clocks
    Cycle = "cycle", "View";
    WhereUsed = "where_used", "Where used";
    // day scheduler
    Start = "start", "Start";
    PassOrder = "pass_order", "Pass order";
    SegueAcross = "segue_across", "Stopsets";
    // manual scheduler
    NextViolation = "next_violation", "Next violation";
    PrevHour = "prev_hour", "Hour";
    NextHour = "next_hour", "Hour";
    HourTop = "hour_top", "Hour";
    GoTo = "go_to", "Go to";
    Columns = "columns", "Columns";
    Columns1 = "columns_1", "Columns";
    Columns2 = "columns_2", "Columns";
    Columns3 = "columns_3", "Columns";
    Columns4 = "columns_4", "Columns";
    TestBar = "test_bar", "Test";
    Rested = "rested", "Rested";
    StackOrder = "stack", "Stack";
    OtherLevel = "other_level", "Other";
    Find = "find", "Find";
    Unschedule = "unschedule", "Unschedule";
    Swap = "swap", "Swap";
    Breaknote = "breaknote", "Breaknote";
    Restore = "restore", "Restore";
    RestoreHour = "restore_hour", "Restore";
    RestoreDay = "restore_day", "Restore";
    Discard = "discard", "Discard";
    // audit trail and history map
    FindNext = "find_next", "Next match";
    FindPrev = "find_prev", "Prev match";
    PrevItem = "prev_item", "Song";
    NextItem = "next_item", "Song";
    // manual scheduler views (M2d)
    FourHour = "four_hour", "4 hours";
    Split = "split", "Split";
    Reconcile = "reconcile", "Reconcile";
    Columns5 = "columns_5", "Format";
    Columns6 = "columns_6", "Format";
    Columns7 = "columns_7", "Format";
    Columns8 = "columns_8", "Format";
    DeletePosition = "delete_position", "Delete";
    InsertPosition = "insert_position", "Insert";
    // browse and the conditional changer
    ReBrowse = "rebrowse", "Re-browse";
    ClearRequest = "clear_request", "Clear";
    SortOrder = "sort_order", "Order";
    SaveRequest = "save_request", "Save request";
    GetRequest = "get_request", "Get request";
    GetList = "get_list", "Get list";
    SaveList = "save_list", "Save list";
    MarkBlock = "mark_block", "Block";
    ClearBlock = "clear_block", "Clear block";
    Changer = "changer", "Changer";
    // analyses
    Analysis = "analysis", "Analysis";
    Freshen = "freshen", "Freshen";
    Hypothetical = "hypothetical", "New";
    ScaleDown = "scale_down", "Scale";
    ScaleUp = "scale_up", "Scale";
    // print the log (M2e)
    LogGrid = "log_grid", "Assignments";
    Formats = "formats", "Formats";
    CopyFormats = "copy_formats", "Copy";
    ClearDesign = "clear_design", "Clear";
    Punctuation = "punctuation", "Punctuation";
    // notes and the mass changer (M3a)
    SongNotes = "song_notes", "Song notes";
    ArtistNotes = "artist_notes", "Artist notes";
    Audit = "audit", "Audit";
    GetCategory = "get_category", "Category";
    // themes and twofers (M3b)
    FindName = "find_name", "Find name";
    FindNumber = "find_number", "Find number";
    SongThemes = "song_themes", "Themes";
    ThemeSongs = "theme_songs", "Theme";
    TwoferSongs = "twofer_songs", "Twofer";
    RollingThemes = "rolling_themes", "Rolling themes";
    // floating, timing, daylight saving (M3c)
    FloatingRules = "floating_rules", "Floating";
    Daylight = "daylight", "Daylight saving";
    // stations and backups (M4a)
    Archive = "archive", "Archive";
    // M4b
    FutureMoves = "future_moves", "Future moves";
    // M4c
    Alternate = "alternate", "Alternate category";
    // M4d
    TypeList = "type_list", "Song IDs";
    // M5a
    AdditionalInfo = "additional_info", "Additional info";
    // M5b
    ChartInfo = "chart_info", "Chart";
    Research = "research", "Research";
    // M5d
    PlayHistory = "play_history", "Play history";
    ClockAnalysis = "clock_analysis", "Analysis";
    // M5c
    QFilter = "q_filter", "Filter";
    Graphs = "graphs", "Graphs";
    Diggable = "diggable", "Packets";
    ManualParams = "manual_params", "Parameters";
}

impl Action {
    pub fn from_name(s: &str) -> Option<Action> {
        Action::ALL.iter().copied().find(|a| a.name() == s)
    }

    /// The menu option number, for `option_N` actions.
    pub fn option_number(self) -> Option<usize> {
        use Action::*;
        [
            Option1, Option2, Option3, Option4, Option5, Option6, Option7, Option8, Option9,
        ]
        .iter()
        .position(|a| *a == self)
        .map(|i| i + 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Section {
    Global,
    App,
    MainMenu,
    LibraryMenu,
    PolicyMenu,
    ClocksMenu,
    SchedulersMenu,
    RotationRulesMenu,
    SegueRulesMenu,
    ArtistRulesMenu,
    CharacteristicRulesMenu,
    UtilitiesMenu,
    BackupMenu,
    Stations,
    Placeholder,
    Form,
    Doctor,
    Help,
    Confirm,
    Prompt,
    Pick,
    SongCard,
    List,
    EditList,
    Reorder,
    ToggleGrid,
    TextGrid,
    StationDayparts,
    AssignmentGrid,
    TempoGrid,
    TextureGrid,
    CodeTable,
    Categories,
    PolicyGrid,
    RegionGrid,
    NoRepeatGrid,
    Packets,
    RuleGrid,
    PolicyGridRules,
    SpecialArtists,
    CodeRules,
    RuleForm,
    Priorities,
    ClockEditor,
    AnalysisMenu,
    HistoricalMenu,
    LibraryStatsMenu,
    SegueStatsMenu,
    ArtistStatsMenu,
    CodeStatsMenu,
    LogFormatsMenu,
    ImportExportMenu,
    ChangerMenu,
    Search,
    BrowseRequest,
    BrowseList,
    Report,
    FrequencyGraph,
    Turnovers,
    LibraryStats,
    Ranking,
    FourHour,
    SplitView,
    Reconcile,
    PrintLog,
    NotesWindow,
    NotesList,
    NoteReports,
    Themes,
    SpecialGrid,
    FloatGrid,
    MassChanger,
    Artists,
    ArtistInfo,
    LogGrid,
    LogDesign,
    LogPunct,
    LogLines,
    DayScheduler,
    ManualScheduler,
    Candidates,
    LeaveDay,
    AuditTrail,
    HistoryMap,
    Reports,
    ReportLevels,
    PrintSetup,
    ImportMap,
    LibraryUtilitiesMenu,
    OtherStationsMenu,
    DeleteSongs,
    CopySongs,
    FieldOrders,
    FieldOrderEdit,
    Criteria,
}

pub struct SectionSpec {
    pub section: Section,
    pub name: &'static str,
    /// Actions that may be bound in this section.
    pub own: &'static [Action],
    /// Global actions this screen responds to.
    pub uses_global: &'static [Action],
}

use Action as A;

const OPTIONS: &[Action] = &[
    A::Option1,
    A::Option2,
    A::Option3,
    A::Option4,
    A::Option5,
    A::Option6,
    A::Option7,
    A::Option8,
    A::Option9,
];
const GLOBAL: &[Action] = &[
    A::Back,
    A::Help,
    A::Commit,
    A::NextField,
    A::PrevField,
    A::Up,
    A::Down,
    A::Left,
    A::Right,
    A::PageUp,
    A::PageDown,
    A::Home,
    A::End,
    A::FirstRow,
    A::LastRow,
    A::Open,
    A::Toggle,
    A::Insert,
    A::Delete,
    A::PickList,
    A::Export,
];
const MENU_GLOBALS: &[Action] = &[
    A::Back,
    A::Up,
    A::Down,
    A::Left,
    A::Right,
    A::Home,
    A::End,
    A::Open,
];
const FIELD_GLOBALS: &[Action] = &[
    A::Back,
    A::Help,
    A::Commit,
    A::NextField,
    A::PrevField,
    A::Up,
    A::Down,
    A::Left,
    A::Right,
    A::Home,
    A::End,
    A::Delete,
    A::Toggle,
];
/// The rule forms also make reports (F9: triplets).
const RULE_FORM_GLOBALS: &[Action] = &[
    A::Back,
    A::Help,
    A::Commit,
    A::NextField,
    A::PrevField,
    A::Up,
    A::Down,
    A::Left,
    A::Right,
    A::Home,
    A::End,
    A::Delete,
    A::Toggle,
    A::Export,
];
const LIST_GLOBALS: &[Action] = &[
    A::Back,
    A::Help,
    A::Up,
    A::Down,
    A::PageUp,
    A::PageDown,
    A::Home,
    A::End,
    A::FirstRow,
    A::LastRow,
    A::Open,
];
const EDIT_LIST_GLOBALS: &[Action] = &[
    A::Back,
    A::Help,
    A::Up,
    A::Down,
    A::PageUp,
    A::PageDown,
    A::Home,
    A::End,
    A::FirstRow,
    A::LastRow,
    A::Open,
    A::Insert,
    A::Delete,
    A::Commit,
    A::Export,
];
const TEXT_GRID_GLOBALS: &[Action] = &[
    A::Back,
    A::Help,
    A::Commit,
    A::Up,
    A::Down,
    A::Left,
    A::Right,
    A::Home,
    A::End,
    A::FirstRow,
    A::LastRow,
    A::Delete,
];
/// The text grid's, and adding a code: artist groups, sound codes, roles.
const GROUP_GRID_GLOBALS: &[Action] = &[
    A::Back,
    A::Help,
    A::Commit,
    A::Up,
    A::Down,
    A::Left,
    A::Right,
    A::Home,
    A::End,
    A::FirstRow,
    A::LastRow,
    A::Delete,
    A::Insert,
];
/// The text grid's, and adding a special artist by name or from the list.
const SPECIAL_GRID_GLOBALS: &[Action] = &[
    A::Back,
    A::Help,
    A::Commit,
    A::Up,
    A::Down,
    A::Left,
    A::Right,
    A::Home,
    A::End,
    A::FirstRow,
    A::LastRow,
    A::Delete,
    A::Insert,
    A::PickList,
];
const ASSIGN_GLOBALS: &[Action] = &[
    A::PageUp,
    A::PageDown,
    A::Back,
    A::Help,
    A::Commit,
    A::Up,
    A::Down,
    A::Left,
    A::Right,
    A::Home,
    A::End,
    A::FirstRow,
    A::LastRow,
    A::Delete,
    A::PickList,
    A::Open,
];
const REPORT_GLOBALS: &[Action] = &[
    A::Back,
    A::Help,
    A::Up,
    A::Down,
    A::Left,
    A::Right,
    A::PageUp,
    A::PageDown,
    A::Home,
    A::End,
    A::FirstRow,
    A::LastRow,
    A::Open,
    A::Export,
];
const TOGGLE_GRID_GLOBALS: &[Action] = &[
    A::Back,
    A::Help,
    A::Commit,
    A::Up,
    A::Down,
    A::Left,
    A::Right,
    A::Home,
    A::End,
    A::FirstRow,
    A::LastRow,
    A::Toggle,
];

macro_rules! section {
    ($s:ident, $name:literal, [$($own:ident),*], $globals:expr) => {
        SectionSpec { section: Section::$s, name: $name, own: &[$(A::$own),*], uses_global: $globals }
    };
}

pub const SECTIONS: &[SectionSpec] = &[
    SectionSpec {
        section: Section::Global,
        name: "global",
        own: GLOBAL,
        uses_global: &[],
    },
    section!(App, "app", [FontBigger, FontSmaller, ToggleWindow], &[]),
    SectionSpec {
        section: Section::MainMenu,
        name: "main_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::LibraryMenu,
        name: "library_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::PolicyMenu,
        name: "policy_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::RotationRulesMenu,
        name: "rotation_rules_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::SegueRulesMenu,
        name: "segue_rules_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::ArtistRulesMenu,
        name: "artist_rules_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::CharacteristicRulesMenu,
        name: "characteristic_rules_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::ClocksMenu,
        name: "clocks_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::SchedulersMenu,
        name: "schedulers_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::UtilitiesMenu,
        name: "utilities_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::BackupMenu,
        name: "backup_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    section!(
        Stations,
        "stations",
        [Carry, Archive],
        &[
            A::Back,
            A::Help,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::Open,
            A::Insert,
            A::Delete,
        ]
    ),
    SectionSpec {
        section: Section::AnalysisMenu,
        name: "analysis_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::HistoricalMenu,
        name: "historical_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::LibraryStatsMenu,
        name: "library_stats_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::SegueStatsMenu,
        name: "segue_stats_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::ArtistStatsMenu,
        name: "artist_stats_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::CodeStatsMenu,
        name: "code_stats_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::LogFormatsMenu,
        name: "log_formats_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::ImportExportMenu,
        name: "import_export_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::ChangerMenu,
        name: "changer_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    section!(Placeholder, "placeholder", [], &[A::Back]),
    section!(
        PrintLog,
        "print_log",
        [Backspace, ClearField, LogGrid, Formats, CopyFormats],
        &[
            A::Back,
            A::Help,
            A::NextField,
            A::PrevField,
            A::Up,
            A::Down,
            A::Left,
            A::Right,
            A::Home,
            A::End,
            A::Delete,
            A::Toggle,
            A::Export,
        ]
    ),
    section!(
        LogGrid,
        "log_grid",
        [CopyAbove, CopyLeft, CopyRow, Backspace, ClearField],
        TEXT_GRID_GLOBALS
    ),
    section!(
        LogDesign,
        "log_design",
        [Backspace, ClearField, ClearDesign, Punctuation],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::NextField,
            A::PrevField,
            A::Up,
            A::Down,
            A::Left,
            A::Right,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::FirstRow,
            A::LastRow,
            A::Delete,
        ]
    ),
    section!(
        LogPunct,
        "log_punct",
        [Backspace, ClearField, ClearDesign],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::NextField,
            A::PrevField,
            A::Up,
            A::Down,
            A::Left,
            A::Right,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::Insert,
            A::Delete,
        ]
    ),
    section!(LogLines, "log_lines", [ClearField], EDIT_LIST_GLOBALS),
    section!(
        Reports,
        "reports",
        [Formats, CopyFormats, ClearDesign, GetList, TypeList],
        &[
            A::Back,
            A::Help,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::FirstRow,
            A::LastRow,
            A::Open,
            A::Delete,
            A::PickList,
            A::Export,
        ]
    ),
    section!(
        ReportLevels,
        "report_levels",
        [],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::Toggle,
        ]
    ),
    SectionSpec {
        section: Section::OtherStationsMenu,
        name: "other_stations_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    SectionSpec {
        section: Section::LibraryUtilitiesMenu,
        name: "library_utilities_menu",
        own: OPTIONS,
        uses_global: MENU_GLOBALS,
    },
    section!(
        FieldOrders,
        "field_orders",
        [Formats, ClearDesign],
        &[
            A::Back,
            A::Help,
            A::Up,
            A::Down,
            A::Home,
            A::End,
            A::Open,
            A::Insert,
            A::PickList,
        ]
    ),
    section!(
        FieldOrderEdit,
        "field_order_edit",
        [],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::Insert,
            A::Delete,
        ]
    ),
    section!(
        DeleteSongs,
        "delete_songs",
        [Backspace, ClearField, GetCategory, GetList],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::NextField,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::Open,
            A::Delete,
        ]
    ),
    section!(
        CopySongs,
        "copy_songs",
        [Backspace, ClearField, GetCategory, GetList],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::NextField,
            A::PrevField,
            A::Up,
            A::Down,
            A::Left,
            A::Right,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::Open,
            A::Delete,
        ]
    ),
    section!(
        ImportMap,
        "import_map",
        [Backspace, ClearField],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::Open,
            A::Toggle,
            A::Delete,
            A::PickList,
        ]
    ),
    section!(
        PrintSetup,
        "print_setup",
        [Backspace, ClearField],
        &[
            A::Back,
            A::Help,
            A::NextField,
            A::PrevField,
            A::Up,
            A::Down,
            A::Left,
            A::Right,
            A::Home,
            A::End,
            A::Delete,
            A::Toggle,
            A::Export,
        ]
    ),
    section!(
        Search,
        "search",
        [Backspace, ClearField, GetList],
        FIELD_GLOBALS
    ),
    section!(
        NotesWindow,
        "notes_window",
        [],
        &[
            A::Back,
            A::Help,
            A::Up,
            A::Down,
            A::Open,
            A::Insert,
            A::Delete,
            A::PickList
        ]
    ),
    section!(
        NotesList,
        "notes_list",
        [Audit],
        &[
            A::Back,
            A::Help,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::FirstRow,
            A::LastRow,
            A::Open,
            A::Delete,
        ]
    ),
    section!(
        NoteReports,
        "note_reports",
        [],
        &[
            A::Back,
            A::Help,
            A::Up,
            A::Down,
            A::Open,
            A::Toggle,
            A::Delete,
            A::Export,
            A::PickList,
        ]
    ),
    section!(
        MassChanger,
        "mass_changer",
        [Backspace, ClearField, GetCategory, GetList],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::NextField,
            A::PrevField,
            A::Up,
            A::Down,
            A::Left,
            A::Right,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::FirstRow,
            A::LastRow,
            A::Open,
            A::Delete,
            A::PickList,
        ]
    ),
    section!(Artists, "artists", [ArtistNotes], LIST_GLOBALS),
    section!(
        ArtistInfo,
        "artist_info",
        [PrevPolicy, NextPolicy, ArtistNotes, Backspace, ClearField],
        FIELD_GLOBALS
    ),
    section!(
        Themes,
        "themes",
        [FindName, FindNumber],
        &[
            A::Back,
            A::Help,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::FirstRow,
            A::LastRow,
            A::Open,
            A::Insert,
            A::Delete,
            A::Export,
        ]
    ),
    section!(
        FloatGrid,
        "float_grid",
        [Backspace, ClearField],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::Up,
            A::Down,
            A::Left,
            A::Right,
            A::Home,
            A::End,
            A::FirstRow,
            A::LastRow,
            A::Delete,
            A::PickList,
        ]
    ),
    section!(
        SpecialGrid,
        "special_grid",
        [Backspace, ClearField, PrevPolicy, NextPolicy],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::Up,
            A::Down,
            A::Left,
            A::Right,
            A::Home,
            A::End,
            A::FirstRow,
            A::LastRow,
            A::Delete,
            A::PickList,
        ]
    ),
    section!(
        BrowseRequest,
        "browse_request",
        [
            Backspace,
            ClearField,
            ClearRequest,
            SortOrder,
            SaveRequest,
            GetRequest,
            GetList
        ],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::NextField,
            A::PrevField,
            A::Up,
            A::Down,
            A::Left,
            A::Right,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::FirstRow,
            A::LastRow,
            A::Delete,
        ]
    ),
    section!(
        BrowseList,
        "browse_list",
        [
            ReBrowse, Carry, MarkBlock, ClearBlock, GetList, SaveList, Changer
        ],
        &[
            A::Back,
            A::Help,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::FirstRow,
            A::LastRow,
            A::Open,
            A::Delete,
            A::Export,
        ]
    ),
    section!(Report, "report", [], REPORT_GLOBALS),
    section!(
        FrequencyGraph,
        "frequency_graph",
        [PrevItem, NextItem, ScaleDown, ScaleUp],
        REPORT_GLOBALS
    ),
    section!(
        Turnovers,
        "turnovers",
        [Freshen, Hypothetical],
        REPORT_GLOBALS
    ),
    section!(
        LibraryStats,
        "library_stats",
        [PrevItem, NextItem],
        REPORT_GLOBALS
    ),
    section!(Ranking, "ranking", [], REPORT_GLOBALS),
    section!(
        FourHour,
        "four_hour",
        [
            PrevHour,
            NextHour,
            HourTop,
            Cycle,
            History,
            Columns,
            Columns1,
            Columns2,
            Columns3,
            Columns4,
            Columns5,
            Columns6,
            Columns7,
            Columns8,
            Unschedule,
            Swap,
            Restore,
            RestoreHour,
            RestoreDay
        ],
        &[A::Back, A::Help, A::Commit, A::Up, A::Down, A::Open]
    ),
    section!(
        SplitView,
        "split_view",
        [
            PrevHour, NextHour, HourTop, GoTo, Cycle, History, Columns, Columns1, Columns2,
            Columns3, Columns4, Backspace, ClearField
        ],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::Up,
            A::Down,
            A::Left,
            A::Right,
            A::PageUp,
            A::PageDown,
            A::FirstRow,
            A::LastRow,
            A::Open,
        ]
    ),
    section!(
        Reconcile,
        "reconcile",
        [
            Backspace,
            ClearField,
            PrevHour,
            NextHour,
            HourTop,
            GoTo,
            Cycle,
            History,
            Unschedule,
            DeletePosition,
            InsertPosition,
            Carry,
            RestoreHour,
            RestoreDay
        ],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::NextField,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::FirstRow,
            A::LastRow,
            A::Open,
        ]
    ),
    section!(Form, "form", [Backspace, ClearField], FIELD_GLOBALS),
    section!(Doctor, "doctor", [Finish], &[]),
    section!(
        Help,
        "help",
        [],
        &[A::Back, A::Up, A::Down, A::PageUp, A::PageDown]
    ),
    section!(Confirm, "confirm", [], &[A::Commit, A::Back]),
    section!(
        Prompt,
        "prompt",
        [Backspace, ClearField],
        &[
            A::Commit,
            A::Open,
            A::Back,
            A::Left,
            A::Right,
            A::Home,
            A::End,
            A::Delete
        ]
    ),
    section!(
        Pick,
        "pick",
        [],
        &[
            A::Back,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::Open
        ]
    ),
    section!(
        SongCard,
        "song_card",
        [
            Backspace,
            ClearField,
            History,
            ToggleAutosave,
            DeleteHistory,
            DeleteSong,
            SaveList,
            SongNotes,
            ArtistNotes,
            SongThemes,
            FutureMoves,
            Alternate,
            AdditionalInfo,
            ChartInfo,
            Research
        ],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::NextField,
            A::PrevField,
            A::Up,
            A::Down,
            A::Left,
            A::Right,
            A::Home,
            A::End,
            A::Delete,
            A::PickList,
            A::PageUp,
            A::PageDown,
            A::FirstRow,
            A::LastRow,
        ]
    ),
    section!(List, "list", [], LIST_GLOBALS),
    section!(EditList, "edit_list", [], EDIT_LIST_GLOBALS),
    section!(
        Reorder,
        "reorder",
        [Kick, Shuffle, Spread, Carry],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::FirstRow,
            A::LastRow,
            A::Open,
        ]
    ),
    section!(
        ToggleGrid,
        "toggle_grid",
        [CopyAbove, CopyLeft, CopyRow],
        TOGGLE_GRID_GLOBALS
    ),
    section!(
        TextGrid,
        "text_grid",
        [
            CopyAbove, CopyLeft, CopyRow, Backspace, ClearField, Analysis
        ],
        TEXT_GRID_GLOBALS
    ),
    section!(
        StationDayparts,
        "station_dayparts",
        [
            CopyAbove,
            CopyLeft,
            CopyRow,
            Backspace,
            ClearField,
            Analysis,
            DaypartRegions
        ],
        TEXT_GRID_GLOBALS
    ),
    section!(
        AssignmentGrid,
        "assignment_grid",
        [
            CopyAbove, CopyLeft, CopyRow, Backspace, ClearField, GridName, CopyGrid
        ],
        ASSIGN_GLOBALS
    ),
    section!(
        TempoGrid,
        "tempo_grid",
        [
            Preferred,
            CopyNormalPreferred,
            PrevPolicy,
            NextPolicy,
            Analysis
        ],
        TOGGLE_GRID_GLOBALS
    ),
    section!(
        TextureGrid,
        "texture_grid",
        [
            Preferred,
            CopyNormalPreferred,
            PrevPolicy,
            NextPolicy,
            Analysis,
            GridName
        ],
        TOGGLE_GRID_GLOBALS
    ),
    section!(
        CodeTable,
        "code_table",
        [
            Preferred,
            CopyNormalPreferred,
            PrevPolicy,
            NextPolicy,
            Analysis,
            GridName,
            Backspace,
            ClearField
        ],
        TEXT_GRID_GLOBALS
    ),
    section!(
        Categories,
        "categories",
        [
            PrevPolicy, NextPolicy, Dayparted, Analysis, PassOrder, Backspace, ClearField
        ],
        TEXT_GRID_GLOBALS
    ),
    section!(
        PolicyGrid,
        "policy_grid",
        [
            CopyAbove,
            CopyLeft,
            CopyRow,
            Backspace,
            ClearField,
            PolicyNames,
            CopyPolicy
        ],
        TEXT_GRID_GLOBALS
    ),
    section!(Packets, "packets", [Kick, Carry], EDIT_LIST_GLOBALS),
    section!(
        NoRepeatGrid,
        "no_repeat_grid",
        [
            CopyAbove, CopyLeft, CopyRow, Backspace, ClearField, WeekStart
        ],
        TEXT_GRID_GLOBALS
    ),
    section!(
        RegionGrid,
        "region_grid",
        [
            CopyAbove,
            CopyLeft,
            CopyRow,
            Backspace,
            ClearField,
            RegionRules,
            Analysis
        ],
        TEXT_GRID_GLOBALS
    ),
    section!(
        PolicyGridRules,
        "policy_rule_grid",
        [
            PrevPolicy, NextPolicy, PriorDays, Analysis, Backspace, ClearField
        ],
        TEXT_GRID_GLOBALS
    ),
    section!(
        RuleGrid,
        "rule_grid",
        [
            Preferred,
            CopyNormalPreferred,
            PrevPolicy,
            NextPolicy,
            Analysis,
            Backspace,
            ClearField
        ],
        TEXT_GRID_GLOBALS
    ),
    section!(
        CodeRules,
        "code_rules",
        [
            Preferred,
            CopyNormalPreferred,
            PrevPolicy,
            NextPolicy,
            Analysis,
            Backspace,
            ClearField
        ],
        GROUP_GRID_GLOBALS
    ),
    section!(
        SpecialArtists,
        "special_artists",
        [
            PrevPolicy,
            NextPolicy,
            Analysis,
            PlayHistory,
            Backspace,
            ClearField
        ],
        SPECIAL_GRID_GLOBALS
    ),
    section!(
        RuleForm,
        "rule_form",
        [
            Backspace,
            ClearField,
            Preferred,
            CopyNormalPreferred,
            PrevPolicy,
            NextPolicy,
            Analysis
        ],
        RULE_FORM_GLOBALS
    ),
    section!(
        Priorities,
        "priorities",
        [Carry, CopyList, PrevPolicy, NextPolicy, Analysis, EditRule],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::NextField,
            A::PrevField,
            A::Insert,
            A::Delete,
            A::Home,
            A::End,
            A::Open,
        ]
    ),
    section!(
        ClockEditor,
        "clock_editor",
        [
            Carry,
            Cycle,
            WhereUsed,
            PositionRules,
            UsePolicy,
            FloatingRules,
            ClockAnalysis
        ],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::Open,
            A::Insert,
            A::Delete,
            A::PickList,
        ]
    ),
    section!(
        DayScheduler,
        "day_scheduler",
        [
            Backspace,
            ClearField,
            Start,
            PassOrder,
            SegueAcross,
            RollingThemes,
            Daylight
        ],
        &[
            A::Back,
            A::Help,
            A::NextField,
            A::PrevField,
            A::Up,
            A::Down,
            A::Left,
            A::Right,
            A::Home,
            A::End,
            A::Delete,
            A::Toggle,
            A::Open,
            A::Export,
        ]
    ),
    section!(
        ManualScheduler,
        "manual_scheduler",
        [
            NextViolation,
            PrevHour,
            NextHour,
            HourTop,
            GoTo,
            Cycle,
            History,
            Columns,
            Columns1,
            Columns2,
            Columns3,
            Columns4,
            TestBar,
            Rested,
            StackOrder,
            OtherLevel,
            Find,
            Unschedule,
            Swap,
            Carry,
            Breaknote,
            Restore,
            RestoreHour,
            RestoreDay,
            FourHour,
            Split,
            Reconcile,
            SongNotes,
            ArtistNotes,
            ThemeSongs,
            TwoferSongs,
            Columns5,
            Columns6,
            QFilter,
            Graphs,
            Diggable,
            ManualParams,
            GetList
        ],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::FirstRow,
            A::LastRow,
            A::Open,
            A::Insert,
            A::Delete,
            A::PickList,
            A::Export,
        ]
    ),
    section!(
        Criteria,
        "criteria",
        [Backspace, ClearField],
        &[
            A::Back,
            A::Help,
            A::Commit,
            A::NextField,
            A::PrevField,
            A::Up,
            A::Down,
            A::Left,
            A::Right,
            A::Home,
            A::End,
            A::Delete,
            A::Open,
            A::PickList,
        ]
    ),
    section!(
        Candidates,
        "candidates",
        [TestBar],
        &[
            A::Back,
            A::Help,
            A::Up,
            A::Down,
            A::PageUp,
            A::PageDown,
            A::Home,
            A::End,
            A::Open,
            A::Delete,
        ]
    ),
    section!(LeaveDay, "leave_day", [Discard], &[A::Commit, A::Back]),
    section!(
        AuditTrail,
        "audit_trail",
        [Find, FindNext, FindPrev, Analysis],
        LIST_GLOBALS
    ),
    section!(
        HistoryMap,
        "history_map",
        [PrevItem, NextItem],
        &[A::Back, A::Help, A::Up, A::Down, A::PageUp, A::PageDown]
    ),
];

pub fn spec(section: Section) -> &'static SectionSpec {
    SECTIONS
        .iter()
        .find(|s| s.section == section)
        .expect("every section has a spec")
}

/// The shipped `classic` profile.
pub const CLASSIC: &str = include_str!("../../../assets/keymaps/classic.toml");

#[derive(Default)]
struct Table {
    by_chord: HashMap<Chord, Action>,
    /// In registry order.
    bindings: Vec<(Action, Vec<Chord>)>,
}

pub struct Keymap {
    tables: HashMap<Section, Table>,
}

/// Where a chord is bound, for the doctor: (chord, ["section.action", ...]) in profile order.
pub type ChordUse = (Chord, Vec<String>);

impl Keymap {
    /// The classic profile alone. Panics only if the shipped file is broken, which a test
    /// rules out.
    pub fn classic() -> Keymap {
        Keymap::load(CLASSIC, None).expect("classic profile is valid")
    }

    /// Load a base profile and optional user overrides. Every problem is reported, not only
    /// the first.
    pub fn load(base: &str, user: Option<&str>) -> Result<Keymap, Vec<String>> {
        let mut errors = Vec::new();
        let mut raw: BTreeMap<(Section, Action), Vec<Chord>> = BTreeMap::new();
        read_profile("profile", base, &mut raw, &mut errors);
        if let Some(u) = user {
            read_profile("user profile", u, &mut raw, &mut errors);
        }
        let mut tables: HashMap<Section, Table> = HashMap::new();
        for spec in SECTIONS {
            let mut t = Table::default();
            for &action in spec.own {
                let Some(chords) = raw.get(&(spec.section, action)) else {
                    continue;
                };
                if chords.is_empty() {
                    continue;
                }
                for &c in chords {
                    if let Some(prev) = t.by_chord.insert(c, action) {
                        if prev != action {
                            errors.push(format!(
                                "{}: {c} is bound to both {} and {}",
                                spec.name,
                                prev.name(),
                                action.name()
                            ));
                        } else {
                            errors.push(format!(
                                "{}.{}: {c} listed twice",
                                spec.name,
                                action.name()
                            ));
                        }
                    }
                }
                t.bindings.push((action, chords.clone()));
            }
            tables.insert(spec.section, t);
        }
        // App keys work on every screen, so they must not hide any screen or global binding.
        let app: Vec<(Chord, Action)> = tables[&Section::App]
            .by_chord
            .iter()
            .map(|(c, a)| (*c, *a))
            .collect();
        for spec in SECTIONS.iter().filter(|s| s.section != Section::App) {
            for (c, a) in &app {
                if let Some(other) = tables[&spec.section].by_chord.get(c) {
                    errors.push(format!(
                        "{c} is bound to app.{} and {}.{}; app keys work on every screen",
                        a.name(),
                        spec.name,
                        other.name()
                    ));
                }
            }
        }
        if errors.is_empty() {
            Ok(Keymap { tables })
        } else {
            Err(errors)
        }
    }

    /// The action a chord performs on a screen: the screen's own binding, else a global one
    /// the screen uses.
    pub fn action(&self, screen: Section, chord: Chord) -> Option<Action> {
        if let Some(a) = self.tables[&screen].by_chord.get(&chord) {
            return Some(*a);
        }
        let g = self.tables[&Section::Global].by_chord.get(&chord)?;
        spec(screen).uses_global.contains(g).then_some(*g)
    }

    /// A window-level action (font size, window toggle).
    pub fn app_action(&self, chord: Chord) -> Option<Action> {
        self.tables[&Section::App].by_chord.get(&chord).copied()
    }

    /// Everything that works on a screen, in registry order, with the keys that reach each
    /// action there (global keys shadowed by the screen are left out).
    pub fn effective(&self, screen: Section) -> Vec<(Action, Vec<Chord>)> {
        let own = &self.tables[&screen];
        let mut out: Vec<(Action, Vec<Chord>)> = own.bindings.clone();
        for (a, chords) in &self.tables[&Section::Global].bindings {
            if !spec(screen).uses_global.contains(a) {
                continue;
            }
            let reach: Vec<Chord> = chords
                .iter()
                .copied()
                .filter(|c| !own.by_chord.contains_key(c))
                .collect();
            if !reach.is_empty() {
                out.push((*a, reach));
            }
        }
        out
    }

    /// Every distinct chord in the profile and where it is bound.
    pub fn all_chords(&self) -> Vec<ChordUse> {
        let mut out: Vec<ChordUse> = Vec::new();
        for spec in SECTIONS {
            for (a, chords) in &self.tables[&spec.section].bindings {
                for c in chords {
                    let name = format!("{}.{}", spec.name, a.name());
                    match out.iter_mut().find(|(k, _)| k == c) {
                        Some((_, uses)) => uses.push(name),
                        None => out.push((*c, vec![name])),
                    }
                }
            }
        }
        out
    }
}

fn read_profile(
    what: &str,
    text: &str,
    raw: &mut BTreeMap<(Section, Action), Vec<Chord>>,
    errors: &mut Vec<String>,
) {
    let table: toml::Table = match text.parse() {
        Ok(t) => t,
        Err(e) => {
            errors.push(format!("{what}: {e}"));
            return;
        }
    };
    for (sname, value) in &table {
        let Some(spec) = SECTIONS.iter().find(|s| s.name == sname) else {
            errors.push(format!("{what}: unknown section [{sname}]"));
            continue;
        };
        let Some(entries) = value.as_table() else {
            errors.push(format!("{what}: {sname} must be a table"));
            continue;
        };
        for (aname, keys) in entries {
            let action = match Action::from_name(aname) {
                Some(a) if spec.own.contains(&a) => a,
                _ => {
                    errors.push(format!("{what}: unknown action {sname}.{aname}"));
                    continue;
                }
            };
            let Some(list) = keys.as_array() else {
                errors.push(format!("{what}: {sname}.{aname} must be a list of keys"));
                continue;
            };
            let mut chords = Vec::new();
            for k in list {
                match k.as_str().map(Chord::parse) {
                    Some(Ok(c)) => chords.push(c),
                    Some(Err(e)) => errors.push(format!("{what}: {sname}.{aname}: {e}")),
                    None => errors.push(format!("{what}: {sname}.{aname}: keys are strings")),
                }
            }
            raw.insert((spec.section, action), chords);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(s: &str) -> Chord {
        Chord::parse(s).unwrap()
    }

    #[test]
    fn classic_profile_is_valid() {
        if let Err(e) = Keymap::load(CLASSIC, None) {
            panic!("{}", e.join("\n"));
        }
    }

    #[test]
    fn classic_global_keys_follow_the_spec() {
        let k = Keymap::classic();
        let g = |s: &str| k.tables[&Section::Global].by_chord.get(&chord(s)).copied();
        assert_eq!(g("Esc"), Some(A::Back));
        assert_eq!(g("F1"), Some(A::Help));
        assert_eq!(g("F2"), Some(A::Commit));
        assert_eq!(g("Tab"), Some(A::NextField));
        assert_eq!(g("Shift-Tab"), Some(A::PrevField));
        assert_eq!(g("Ctrl-Home"), Some(A::FirstRow));
        assert_eq!(g("Ctrl-End"), Some(A::LastRow));
        assert_eq!(g("Enter"), Some(A::Open));
        assert_eq!(g("Space"), Some(A::Toggle));
        assert_eq!(g("F5"), Some(A::PickList));
        assert_eq!(g("F9"), Some(A::Export));
    }

    #[test]
    fn every_gnome_taken_key_has_an_alternate() {
        // KEYS.md: each ⚠ binding needs a second binding in the classic profile.
        let k = Keymap::classic();
        let taken = ["Alt-F2", "Alt-F4", "Alt-F6", "Alt-F7", "Alt-F8", "Alt-F10"];
        for spec in SECTIONS {
            for (a, chords) in &k.tables[&spec.section].bindings {
                if chords
                    .iter()
                    .any(|c| taken.contains(&c.to_string().as_str()))
                {
                    let others = chords
                        .iter()
                        .filter(|c| !taken.contains(&c.to_string().as_str()))
                        .count();
                    assert!(others > 0, "{}.{} has no alternate", spec.name, a.name());
                }
            }
        }
        assert_eq!(
            k.action(Section::ManualScheduler, chord("V")),
            Some(A::NextViolation)
        );
        assert_eq!(
            k.action(Section::Form, chord("Ctrl-U")),
            Some(A::ClearField)
        );
    }

    #[test]
    fn menus_take_f_keys_and_letters() {
        let k = Keymap::classic();
        for (s, n) in [
            ("1", 1),
            ("F1", 1),
            ("L", 1),
            ("l", 1),
            ("F6", 6),
            ("U", 5),
            ("A", 6),
        ] {
            assert_eq!(
                k.action(Section::MainMenu, chord(s))
                    .and_then(|a| a.option_number()),
                Some(n),
                "{s}"
            );
        }
        assert_eq!(k.action(Section::MainMenu, chord("Esc")), Some(A::Back));
        // F2 is an option on menus, not Save.
        assert_eq!(k.action(Section::MainMenu, chord("F2")), Some(A::Option2));
        assert_eq!(k.action(Section::Form, chord("F2")), Some(A::Commit));
        // A global the placeholder does not use does nothing there.
        assert_eq!(k.action(Section::Placeholder, chord("F2")), None);
    }

    #[test]
    fn validation_reports_every_problem() {
        let bad = r#"
            [global]
            back = ["Esc"]
            commit = ["Esc"]
            frobnicate = ["F3"]
            [nowhere]
            x = ["F1"]
            [app]
            font_bigger = ["F13", "Esc"]
        "#;
        let e = Keymap::load(bad, None).err().unwrap();
        let all = e.join("\n");
        assert!(
            all.contains("Esc is bound to both back and commit"),
            "{all}"
        );
        assert!(all.contains("unknown action global.frobnicate"), "{all}");
        assert!(all.contains("unknown section [nowhere]"), "{all}");
        assert!(all.contains("F13"), "{all}");
        assert!(all.contains("app.font_bigger and global"), "{all}");
    }

    #[test]
    fn user_profile_overrides_one_binding() {
        let k = Keymap::load(
            CLASSIC,
            Some("[manual_scheduler]\nnext_violation = [\"Ctrl-N\"]\n"),
        )
        .unwrap();
        assert_eq!(
            k.action(Section::ManualScheduler, chord("Ctrl-N")),
            Some(A::NextViolation)
        );
        assert_eq!(k.action(Section::ManualScheduler, chord("V")), None);
        assert_eq!(k.action(Section::MainMenu, chord("F1")), Some(A::Option1));
    }
}
