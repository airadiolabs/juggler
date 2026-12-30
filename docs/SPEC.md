# JUGGLER build spec

Version 0.3, 2026-10-08. Covers milestones 0 and 1 in detail, milestone 2a in section 14, 2b in section 15 and 2c in section 16; later work is a roadmap.

`[Q-xx]` marks a behavior
that depends on an entry in `DECISIONS.md`; each has a default so work never stops.

## 1. What we are building

A music scheduler that a programme director operates entirely from the keyboard, at the speed of
thought: category stacks, clocks, a ranked list of rules, and a log editor that never makes you
wait.

- **User:** a music scheduler who already knows category/clock/priority-list scheduling.
- **Platform:** a native desktop app on Ubuntu with its own window, drawing a fixed character grid
  in the DOS style: every screen is cells of one bundled monospace font, with exact colors.
  Not a terminal app and not a web app. It should build on macOS too; Windows is not a target.
- **Shape:** standalone product with its own database. Integrations come later through an API.
- **Milestone 1 goal:** schedule one real station for a week from a CSV library, edit the log by
  keyboard, and prove the rotation on a history map.

Out of scope for milestone 1: playout integration, multi-user, reports and printing, special
schedulers, importing other schedulers' databases.

## 2. Performance contract

The ten rules in `CLAUDE.md` are binding. This section makes them testable.

| Property | Target | How it is tested |
|---|---|---|
| Key to repaint | ≤ 16 ms at p99, measured from event read to frame flushed | Benchmark every screen with a 2,000-song library on a synthetic key stream |
| Type-ahead | 1,000 queued keys produce exactly the state of the same keys typed slowly | Replay test against the in-memory grid backend |
| Candidate list for a position | ≤ 5 ms for a 2,000-song category | Criterion benchmark |
| Schedule one day | ≤ 100 ms, 24 hours × 14 songs, 2,000 songs, 11 rules | Criterion benchmark |
| Startup to first screen | ≤ 200 ms with a one-year log | Benchmark |

These are targets to measure against, not measurements. If one proves unreachable, record the
real number and the reason in this table rather than quietly relaxing it.

Consequences for design:

- The event loop is single-threaded and synchronous: read one event, mutate state, draw, repeat.
- A key typed while a screen is opening belongs to the new screen, because the screen is open by
  the time the next event is read. There is no "opening" state.
- Long work (a multi-day scheduling run, an import) runs on a worker thread against a snapshot and
  posts its result back as an event. The UI stays live and Esc interrupts cleanly.
- Drawing writes only changed cells.

## 3. Architecture

Cargo workspace, five crates in milestone 1:

| Crate | Contains | May depend on |
|---|---|---|
| `juggler-core` | Domain types, scheduling engine, rules, analysis. Pure functions over in-memory state. | Nothing with I/O |
| `juggler-store` | SQLite persistence, snapshots, CSV import and export | `juggler-core` |
| `juggler-ui` | Screens, keymap, event loop. Draws into an abstract cell grid (character, foreground, background per cell); knows nothing about windows | `juggler-core`, `juggler-store` |
| `juggler-window` | The desktop window: opens it, receives raw key events, renders the cell grid on the GPU with the bundled font | `juggler-ui` |
| `juggler-cli` | The `juggler` binary: opens the app window, plus headless subcommands | all |

A sixth crate, `juggler-api` (HTTP, milestone 2e), depends on `juggler-core` and `juggler-store`;
`juggler-ui` and `juggler-cli` depend on it. It never touches the station state itself (section 18).

### Why a cell grid in our own window

- **Exact look.** We ship the font and the colors, so every machine looks identical. No user
  terminal theme can remap them.
- **Every key arrives.** No terminal sits in between, so F1, F10, Ctrl-M, Ctrl-J and Ctrl-S
  reach the app as themselves.
- **Fixed geometry.** Screens are laid out in cells, so nothing reflows and nothing moves. That is
  rule 5 enforced by construction.
- **Speed.** A full-screen grid is a few thousand glyphs from a texture atlas, one draw call; far
  inside the 16 ms budget.
- **One UI, two backends.** Because `juggler-ui` only writes cells, a terminal backend could be
  added later for remote use over SSH at almost no cost. Not planned for milestone 1.

Suggested building blocks, to be confirmed in milestone 0: `winit` for the window and keyboard,
`wgpu` for rendering, a glyph atlas built at startup from the bundled font. Existing crates that
render a ratatui buffer on the GPU may save time; check their maturity and latency before
adopting one, and keep `juggler-ui` independent of whichever is chosen.

### Rendering

- Font: IBM Plex Mono, bundled in the binary (SIL Open Font License, so shipping it is allowed).
  A theme may name a different bundled font; an optional VGA-bitmap look is a candidate theme
  later. The font is part of the product, not a user setting the app depends on.
- Text mode [Q-38]. The screen is a fixed grid of 80 × 25 cells whose cells grow to fill the
  window, as a DOS text screen fills the monitor: a bigger screen gets bigger text, never more
  cells. Glyphs are drawn to the cell (sized by its height, stretched or narrowed to its width,
  thickened toward VGA weight). Ctrl-minus steps to a larger text screen (100, 120, 160 or 200
  columns, rows at the same proportion) and Ctrl-plus back, down to 80 × 25; a size whose cells
  would be under 12 pixels tall is refused. No mouse pointer is shown.
- The screen frame [Q-155]. Row 0 is the hint line: the last message, else what the screen says
  about the cursor (on a menu, the highlighted option and its description), with `saving` /
  `saved` at the right. A double line runs round the rest of the screen. Its top carries the
  name badge `J U G G L E R` (with `M` on a shared station) at the left, the call letters
  and slogan in the middle, and the screen's own name as a badge at the right. The key legend is
  set into its bottom. Screens draw inside it: 78 × 22 on the text screen.
- Menus list their options in one column, or two when there are more than five ("1. Library"),
  with the back key after the last; the main menu fills the frame in the body colour, the
  others are black. Descriptions are on the hint line, not beside the options.
- Lists: a red header row with the counter at its right, never covered; a grey cursor bar.
- Dialogs (confirm, prompt, pick) are black boxes with a single-line border and a red title bar.
- Forms: labels in yellow, input fields as olive bands. A panel as wide as the screen is the
  screen: no inner frame or repeated title.
- Every screen is laid out for 80 × 25: no menu text is clipped, and no screen a menu opens
  draws over the frame (tested by walking every menu path).
- Box-drawing and block characters (frames, bars, shading) are drawn by the renderer as exact
  geometry, not taken from the font, so lines always join cleanly between cells.
- Colors come from a theme file (roles to RGB), loaded like the keymap. Screen code uses roles,
  never RGB values.
- The cursor bar and the field cursor never blink unless the theme asks for it.
- Redraw happens only after an input event or a worker result; an idle app draws nothing.

### State and persistence

- One station is one SQLite file. Several stations are several files.
- On open, the whole working set is loaded into memory: library, policy, clocks, and the log
  window (default 28 days back, 27 days forward).
- The UI and the engine work on that in-memory state only.
- Every committed change is sent as a change set over a channel to a writer thread, which applies
  it in one SQLite transaction (WAL mode).
- The hint line shows `saving` at its right until the writer acknowledges, then `saved`. Keys
  keep flowing throughout.
- On exit the queue is flushed before the process ends. This is the only place the UI may block.

### Engine purity

The engine entry point has this shape:

```
schedule(state: &StationState, range: Range, options: &RunOptions, rng: &mut SeededRng)
    -> RunResult { log_changes, stack_changes, audit, counters }
```

It reads a state snapshot and returns changes. It never reads the clock, the disk or a global.
The seed is stored with each run so any run can be reproduced.

### Time model

- All times are station-local civil time. Milestone 1 has no time zones and no DST handling.
- A schedule day is a calendar date with 24 hours, starting at midnight. A "broadcast day starts
  at" parameter exists in the schema and is fixed at 0 in milestone 1.
- A week runs Monday to Sunday. Hours are 0 to 23. Grids are 7 × 24.
- A position's air time is the hour start plus the runtimes of everything before it in that hour:
  the real runtime for filled positions, the category/level average runtime for empty ones, and
  the stated runtime for breaknotes.
- If the station parameter "adjust timing to exact time" is on, the running air time snaps to
  each clock exact-time marker, earlier or later, and every time-based rule uses the snapped time.
  Whether hard markers also add or drop songs is `[Q-07]`.
- Averages are computed live from the library.
- Display style is a station setting: 12-hour (M/A/N/P suffix) or 24-hour, and month/day/year or
  day/month/year.

## 4. Keyboard

### Key model

Global conventions, the same on every screen:

| Key | Action |
|---|---|
| Esc | Back one screen, or cancel |
| F1 | Help for the current screen or field |
| F2 | Do or save: commits the screen, starts the process, confirms a prompt |
| Tab / Shift-Tab | Next / previous field. Tab after typing an ID looks the record up |
| Up / Down | Previous / next field or row |
| Left / Right | Previous / next character; crosses to the neighbouring field at the edge |
| PgUp / PgDn | One page in a list |
| Home / End | First / last field, or top / bottom visible row |
| Ctrl-Home / Ctrl-End | First / last row of the list |
| Enter | Open or select the item under the cursor |
| Space | Cycle a toggle field |
| Insert / Delete | In a list: insert / delete a row. In a field: insert mode / delete character |
| F5 | Context pick list for the current field |
| F9 | Print, file or view (milestone 1: export to file only) |

Field types: text field, toggle field (Space cycles a fixed set of values), grid (cursor moves by
cell), scrolling list (full-width row cursor with an "n of N" counter).

Menus are numbered. An option can be chosen four ways: its digit, the function key with the same
number, arrows plus Enter, or its first letter. In a two-column menu Left and Right cross between
the columns, to the same row or the nearest option.

Destructive actions prompt: F2 confirms, Esc cancels.

Every screen shows its active keys on the bottom line, set into the frame as `F1-Help F2-Save`.
When they do not all fit, Move goes first, then whole entries from the end, Help kept; F1 lists
them all.

### Keymap profiles

- Bindings live in a TOML file: `screen.action = ["key", "alternate key"]`.
- The shipped default profile is named `classic` and follows the conventions above and the
  per-screen maps in section 8.
- A user profile overrides individual bindings. Screen code refers to actions, never to keys.
- At startup the app validates the profile: unknown actions and duplicate bindings on one screen
  are errors, reported before the first screen.

### Keys the desktop takes

Our own window receives raw key events, so the terminal problems disappear. The desktop still
takes a few classic keys before any app sees them. `KEYS.md` has the full classic inventory with
these marked and proposed alternates. `[Q-30]`

| Key | Taken by |
|---|---|
| Alt-F4 | GNOME: close window |
| Alt-F2, Alt-F6, Alt-F7, Alt-F8, Alt-F10 | GNOME window and run shortcuts |
| Shift-PrtSc | Desktop screenshot |

Milestone 1 handling:

- Every binding in the table gets a second binding in the `classic` profile.
- On Wayland, GNOME lets an app ask to receive the desktop's shortcuts while it has focus (the
  keyboard-shortcuts-inhibit protocol), with a one-time permission prompt. If the windowing crate
  exposes it, offer a "use classic keys" setting that requests it, so Alt-F4 means "next
  violation" again inside JUGGLER. Confirm support in milestone 0.
- `juggler doctor` opens the window and reports, key by key, which classic bindings actually arrive.

## 5. Domain model

Limits follow the conventions schedulers already know; `[Q-33]` lists them.

### Station

One station is one database file holding library, policy, clocks, schedules and history. The app opens on a station picker listing call letters, slogan, last used and file
location, in an order the user sets with Alt-M; with one station it opens straight in. Insert adds
a station (blank, or a copy of an existing one); Delete removes one after confirmation.

**Station parameters**:

| Parameter | Values | Default | Affects |
|---|---|---|---|
| Call letters | text | none | Headers, export file names |
| Slogan | text ≤ 24 | none | Headers |
| Broadcast day starts at | hour | 0 | Suggested from/to times only; schedules stay calendar days |
| Adjust timing to exact time | yes / no | no | Air times and time-based rules |
| Seconds under / over scheduled | seconds | 30 / 30 | Runtime testing and timing scheduler (milestone 2+) |
| Days kept in the past | 1–999 | 28 | Log window; older schedules are removed at startup |
| Days schedulable ahead | 1–99 | 27 | Log window |
| Song ID type | numbers only / alphanumeric | numbers only | Set before songs exist |
| Time style, date style | 12h / 24h; M/D/Y / D/M/Y | 12h; M/D/Y | Display |

Warn when days kept in the past is shorter than the longest minimum separation, because history
older than the window is gone.

**Startup**, once per calendar day of use: warn if more than 8 days have passed since
last use (rolling the window will delete logs); remove days that fell out of the log window;
create empty days entering it.

### Library

**Song**

| Field | Type | Notes |
|---|---|---|
| id | text, ≤ 7 chars, unique | Station parameter: numeric-only or alphanumeric; case-insensitive by default |
| title | text ≤ 48 | Identical title strings share a title number, used by Title Separation |
| artist1, artist2 | artist ref | artist2 optional. Identity is the exact name string |
| album | text ≤ 37 | Reserved for milestone 2 |
| category, level | char, 1–3 | Required |
| packet | 0–9999 | Stored; packets behave as plain songs until milestone 2 |
| runtime | mm:ss | Required for timing |
| intro1–3, ending | seconds, short code | Display only |
| energy, mood | 1–5 or blank | |
| tempo | two letters from S, M, F, or blank | Start then end tempo |
| texture | two digits 1–5 | Reserved |
| bpm | 1–250 | Reserved |
| sound_codes | up to 5 of A–Z, a–z | Case-sensitive |
| roles | up to 2 of A–Z | Reserved |
| artist_groups | up to 2 of A–Z, a–z | |
| opener, era, type, pattern | codes | Reserved |
| media | text ≤ 4 | Reserved |
| daypart_grid | ref or none | Shared restriction grid |
| percent_back | 1–100, default 100 | Stored; treated as 100 until milestone 2 |
| address | text ≤ 24 | Automation system ID when it differs from the song ID |
| date_added, last_edited | dates | System-maintained |

Deleting a song turns its positions in every stored schedule into unscheduled positions and
removes its history. The delete screen says so and offers to move the song to a
hold category (one with no pass order) instead.

"Reserved" fields exist in the schema, are editable and importable, and are not read by any
milestone 1 rule.

**Artist:** id, name. Renaming an artist changes it on every song. List sort key is the last word
of the name; an underscore binds words into one for sorting and is not shown in logs.

**Daypart restriction grid:** id 1–250, name, 7 × 24 cells of restricted / allowed. Shared: editing
a grid changes every song that uses it, and the editor says so.

### Policy

**Category:** one-character code (A–Z, 0–9), at most 20 categories, name, display
order, pass order number (1–99 or none). A category with no pass order is never scheduled. Several categories may share a pass number.

**Level settings**, per policy, per category, per level: search depth as a count or a percentage
of the level's song count. Blank or 0 means the level sees no songs, so its positions stay
unscheduled. Typical depth is 20–35%; kicked categories use depth 1.

**Segue across stopsets**, per station: a yes/no per segue rule. Yes enforces the rule across a
stopset breaknote; No ignores it for the two songs either side. For sound code it affects only
the in-a-row part.

**Policy:** number 1–9, name. Holds every rule's settings and one priority list per category.
The schema carries all nine; milestone 1 edits and assigns policy 1 only.

**Policy assignment:** 7 × 24 grid of policy numbers. Milestone 1: every cell is 1.

**Priority list**, per policy, per category: an unordered set of unbreakable rules, then an ordered
list of breakable rules, most important first. A rule appears at most once. A rule takes effect
only if it is on the list and has settings.

**Station dayparts:** 7 × 24 grid of daypart numbers 1–9.

### Clocks

**Clock:** two-character code (case-sensitive), name ≤ 24, up to 99 positions.

**Position**, one of:

- Music: category, level. Level may be blank only when the category has one populated level in
  milestone 1. A blank level means level 1. `[Q-06]`
- Breaknote: a link to a shared breaknote.

**Breaknote:** id, text ≤ 76, runtime (may be zero), stopset flag. Shared across clocks; editing
one changes it everywhere.

**Clock assignment:** 7 × 24 grid of clock codes. One grid in milestone 1.

### Log and history

**Generated hour:** date, hour, the clock code used, and a frozen copy of that clock's positions.
An hour is generated the first time it is scheduled or opened for editing, and keeps that copy
even if the clock changes later. Only unscheduling resets it.

**Log entry:** date, hour, position number, kind (song, breaknote, empty music position), song id,
requested category/level, projected air time, how it was placed (automatic, manual, moved,
swapped), highest rule dropped.

**Stack:** for each category/level, the ordered list of its songs. Top is most rested.

**Play history:** every scheduled play of every song (date, time, daypart, category/level), held
in an index derived from the log window. Rotation rules read it, including plays already
scheduled after the position being filled. Plays are kept at their exact times, with no cap per
song. `juggler rebuild-history` regenerates the index from the logs.

**Stack snapshot:** the stack order of every category/level as it stood before each schedule day
was first scheduled. Used by the unscheduler. `[Q-13]`

**Run record:** range, options, seed, counters, start and end time.

**Audit record:** per position, the songs tested in order, the rule that rejected each, rules
dropped, and the outcome.

## 6. Scheduling engine

### Vocabulary

- **Stack:** the scheduling order of one category/level. Songs are taken from near the top and
  return to the bottom.
- **Search depth:** how many songs from the top the scheduler may consider for one position.
- **Pass:** the scheduler fills every position for the categories carrying one pass number across
  the whole run before it starts the next pass number. Typical setup: kicked categories
  first, then tight high-rotation categories, large deep categories last.
- **Unbreakable rule:** never violated by the automatic scheduler.
- **Breakable rule:** dropped, least important first, when no song can satisfy everything.
- **Unscheduled position:** a position left empty because every candidate failed an unbreakable
  rule or the level has no search depth.

### Run

Inputs: from date/hour, to date/hour (at most 7 days), kick on/off, shuffle on/off, seed.

1. Generate every hour in the range that is not yet generated, from the clock assignment grid.
2. Take a stack snapshot for each date in the range that has none.
3. For each pass number in ascending order:
   1. Collect the categories with that pass number.
   2. Walk the range once in time order: date, hour, position. Categories sharing the pass are
      filled together in this one walk, each position from whichever category the clock asks for
      there, so their stacks move in step and artist rules spread artists across them.
   3. On reaching an hour where a kick or shuffle is due for one of these categories, apply it
      before filling any of that category's positions in the hour. A kick in an
      hour with no request for its category does not fire. `[Q-15]`
   4. Fill each empty music position that requests one of these categories.
4. Return log changes, stack changes, audit records and counters.

Positions that already hold a song are never touched by a run, and hours already generated keep
the clock they were generated with.

Interrupt: the worker checks for a stop request between positions. Everything placed so far is
kept, and stacks are consistent with the partial log.

### Filling one position

1. Find the policy for the position's weekday and hour.
2. Resolve the level and its search depth D. A percentage is of the level's song count and rounds
   to the nearest whole song, half up (25% of 45 songs is 11; 20% of 20 is 4). Blank or
   0: leave the position unscheduled.
3. Build the window: the first D songs in stack order. A song whose daypart grid restricts this
   hour is skipped and does not count toward D, while Daypart Restriction is active for this
   category. They stay out even when the rule is dropped. `[Q-04]`
4. Evaluate every active rule against every song in the window. For each song record the most
   important rule it fails, if any.
5. Choose:
   - If any song fails nothing, take the first such song in stack order. No scoring.
   - Otherwise discard songs that fail an unbreakable rule. Among the rest, take the song whose
     most important failure ranks lowest on the priority list; ties go to the first in stack
     order, the most rested. Record that rule as the highest rule dropped.
   - If no song is left, the position stays unscheduled.
6. On placement: write the log entry, move the song to the bottom of its stack at once, and write
   the audit record. Songs that were examined and passed over keep their stack positions.

Step 5 is the closed form of "drop the least important breakable rule and search again, one rule
at a time". The two must give identical results; a test asserts it against a
literal implementation of the iterative version.

The audit record stores every failure for every song tested. The audit trail screen presents them
as rounds: each song's least important failure first, then a "search depth
reached" line, then the retests after each drop, then the result. A song whose recorded failure
is still in force is not retested, and a song that failed an unbreakable rule never is.

Audit fixture. Four songs in the window, in stack order:

| Song | Fails |
|---|---|
| A | An unbreakable rule |
| B | Breakable rules ranked 5 and 2 |
| C | Breakable rules ranked 5, 3 and 2 |
| D | Breakable rule ranked 2 |

Expected: B is scheduled; highest rule dropped is the rule ranked 2; A is never retested.

### Rule evaluation context

A rule receives the candidate song, the position (date, hour, projected air time, policy,
daypart), and read access to the log and play history. It returns pass or fail.

- A rule that reads a code is skipped for a candidate without that code. A rule on the
  list with blank settings is ignored.
- Tests look both backward and forward in time, because earlier passes have already placed songs
  after this position.
- "Previous" and "next" song mean the nearest music positions, looking past breaknotes, across
  hour boundaries and midnight. Across a stopset breaknote, only the segue
  rules set to Yes in "segue across stopsets" apply.
- An empty neighbour is not tested by adjacency rules; it is checked when it gets filled. Energy
  is the exception (see section 7).
- Artist, title and artist group separation gaps run from the end of the earlier song to the
  start of the later one; back-to-back songs have a gap of 0:00. Minimum
  separation, yesterday and rotation rules compare play times. A gap exactly equal to the setting
  passes.

### Kick

Purpose: stop a small, precisely rotating category from landing the same songs in the same hours
every day.

- Setting: per category, per weekday, a count 1–99 and an hour. At most one per category per day.
- Effect: at that weekday and hour, move that many songs from the top of the stack to the bottom,
  in order, as though they had played.
- It applies only to the level requested by the first position in the kick hour's clock that asks
  for the category; other levels are never kicked. Kicking single-level categories is the
  normal use.
- A kick is recorded per category and date so it is applied exactly once; unscheduling clears the
  record.
- Kick counts are the user's design, worked out on a seven-day cycle against a fixed category
  size and fixed clock requests. The app does not second-guess them.

### Shuffle

- Setting: per category, one once-only time (no date) and one weekday-and-hour each week.
- Effect: randomly reorder the top 75% of the stack; the bottom 25% stays put so a song that just
  played cannot surface. A shuffle is set per category and level and shuffles only that
  level. `[Q-18]`
- A once-only shuffle waits until a run reaches its time, then is cleared.
- Uses the run's seeded generator.
- The reorder screen's shuffle takes any percentage, default 75.

### Unscheduler

Inputs: date range, and either "from pass N onward" or one category.

- Removes automatically and manually placed songs for the chosen categories in the range.
- Restores those categories' stacks from the snapshot of the first date in the range.
- Clears kick records for those categories and dates so a re-run applies them again.
- When every category is unscheduled for a whole date, the date's hours return to ungenerated.

Unscheduling must be a true inverse: schedule, unschedule, schedule again with the same seed and
the same clocks gives the same log. A re-run of un-generated hours uses the clocks
assigned now.

**Re-sort stacks** is a separate command: rebuild every stack in most-rested order from play
history. It wipes kicks, shuffles and manual reordering, and says so before running.

### Manual edits and the stack

A hand-placed song goes to the bottom of its stack as if scheduled. A removed song stays where it
is. Moves and swaps do not touch the stack.

## 7. Rules in milestone 1

Each rule is one implementation of a single trait and one entry in a rule registry. The priority
list, the settings screens, the audit trail and the test bar all read from the registry.

Rules marked ★ also have a Preferred variant: a second, independent copy of the settings with its
own place on the priority list, meant to be stricter and lower. The registry treats it as
the same rule code with a second settings slot.

| Rule | Reads | Settings (per policy) | Fails when |
|---|---|---|---|
| Daypart Restriction | Song's grid | none | The grid restricts the position's weekday and hour |
| Minimum Separation | Play history of the song | Days:hours:minutes per category and level, up to 45 days | Another play of the same song, before or after, is closer than the setting |
| Yesterday Song | Yesterday's plays of the song | Hours:minutes per category, up to 7:59 | The song played on the previous calendar date within ± the setting of this time of day |
| Daypart Rotation (N other), N 1–5 | Play history, station dayparts | Presence on the list | See below |
| Hour Rotation (N other), N 1–5 | Play history, station dayparts | Presence on the list | See below |
| Artist Separation ★ | Artists | Hours:minutes per category, up to 24:00 | A song sharing an artist is closer than the setting |
| Title Separation ★ | Title number | Hours:minutes per category, up to 24:00 | A song with the same title is closer than the setting |
| Artist Group Separation ★ | Artist group codes | Hours:minutes per group, up to 24:00 | A song sharing a group code is closer than the setting |
| Energy ★ | Energy 1–5 | See below | See below |
| Tempo ★ | Tempo code | 9 × 9 table of forbidden transitions | The transition from the previous song, or to the next, is forbidden |
| Sound Code ★ | Sound codes | See below | See below |

**Cross-category separation.** When two songs are in different categories, Artist Separation uses
the lower of the two categories' settings. Title Separation does the same for now.
`[Q-26]`

**Two artists.** A two-artist song is protected against any song by either artist or both.

**Daypart Rotation (N other).** After a play in daypart D, the song must play in N different other
dayparts before it may play in D again. Each N is a separate entry on the priority list,
so a list can hold "3 other" high and "1 other" as a floor. For a song restricted from some
dayparts, N is capped at the number of dayparts it can play in, minus one; entries above the cap
are ignored for that song. Count back from the song's last play in D; plays already
scheduled after the position count too, because the rule reads play history.

**Hour Rotation (N other).** The same idea inside one daypart: after a play in hour H of a
daypart, the song must play in N other hours of that daypart before returning to H. An
hour is its number within that day's daypart, starting at 1 and restarting each day; only plays
in the same daypart count.

**Energy.** Settings: maximum in a row for each value (blank, 1 or 2); minimum and maximum total
for any three consecutive songs; maximum step up and maximum step down (0–4). The test looks at
the candidate with up to two songs either side, which gives up to three overlapping triples.
Every triple must have a total within the limits, no run may exceed its maximum, and each
adjacent step must be within the step limits.

Empty positions in the window are looked ahead: the candidate passes only if some energy values
1–5 for those empty positions would make every triple valid, so an early pass never strands a
later one. A candidate without an energy code skips the rule. An uncoded neighbour is
`[Q-28]`; working default: it ends the window on its side.

**Sound Code.** Per code: a maximum number per clock hour; a same-code separation given as one of
"in a row", minutes, or positions (songs that must come between); and protection from up to four
other codes, by minutes or positions. Each of a song's codes counts toward its own
limits. Protection is one-way: a row on H listing R protects H from R, not R from H;
symmetry needs the mirror row. Which side of the protected song it covers in time is
`[Q-29]`; working default: both sides.

## 8. Screens in milestone 1

Each screen is designed from the data it shows, with the key legend on the bottom line.

### Menu tree

1. Library (Q-155): add songs, show/change, mass changer,
   browse/conditional changer, delete songs, packet management, theme management, reorder a
   category/level, library management utilities (library parameters, custom field ordering,
   available ID numbers, note reports, edit artist name/notes). Edit artist name/notes
   is the artists window; Enter shows the artist's information: the name,
   typed over and saved with F2 to rename it on every song (its notes and special artist
   separations go with it), whether it is a special artist with its separation in the policy
   shown (F3 / F4), and whether it has notes (F10). The daypart grids are
   Music policy → Rotation rules → Standard dayparting.
2. Music policy (Q-155): categories, priorities, rotation
   rules, segue rules, artist/title/album rules, characteristic rules, twofer/theme/timing,
   policy assignments, print rules/policies. The four rule menus open the rule screens; daypart regions open with F5 from the station dayparts.
3. Clocks: edit/delete clocks, add clocks, clock
   assignments, print clocks, breaknotes, clock parameters (grid rotation and dates). The talent
   planner is left out; clocks are copied between stations under Utilities (M2c). The clock
   list shows each clock's code, name, positions, total, hours assigned and the day it was last
   saved in the clock editor (schema version 19 keeps it)
4. Schedulers: day scheduler, manual scheduler, not-scheduled report, unscheduler, audit trail
5. Utilities (Q-159): station
   parameters (a window over the menu), import/export (a submenu: import, export), print
   setup, repeat hours (M2c), other stations, stations, users
6. Analysis: history map
7. Print the log: logs, work sheet, formats, assignment, automation files (M2e)

### Library

**Song card.** All fields of one song. Tab validates and moves on. F2 saves. F5 opens a pick list
for the current field. F7 shows play history. PgUp/PgDn step through the current result list;
Ctrl-Home/Ctrl-End jump to its ends. A duplicate ID keeps the cursor in the ID field.

**Show/change search.** One criterion at a time, except category with level:

| Entry | Finds |
|---|---|
| ID with `*` | Wildcard match |
| Artist `P C` | Word-prefix match, case-insensitive: Phil Collins |
| Artist `=Chic` | Exact match only |
| Title `Love` | Titles starting with those letters |
| Title `Love *` | Titles whose first word is Love |
| Title `*Love*` | The letters anywhere |
| Title `=Rain` | Exactly that title |
| Category, optional level | Stack order within level |

**Reorder a category/level.** The stack as a list, top first. F3 kicks the song under the cursor
to the bottom. F4 shuffles the top N% (prompt pre-filled with 75). F5 spreads: the only
milestone 1 option is "no last play", which spaces never-played songs evenly through the stack
and keeps everything else in relative order, so new songs do not travel together.
Alt-M picks a song up, arrows carry it, Enter drops it. F2 saves the new order.
New songs enter at the top of their stack. `[Q-11]`

### Music policy

**Categories.** Edited in place, one row per category, twenty rows: code, name, and per
level a proportion (`60%` or `2#`; level 1's mark sets the kind) and a search depth (`3#` or
`25%`), with the song counts per level and per category beside them. A code typed on a blank row
adds a category; Space over the code of an empty category deletes it; a code with songs cannot
change. F2 saves, F5 opens Pass order. Alt-D opens the dayparted song handling
window over levels 1 and 2: a field beside each category, Space or Left/Right changes
it, F2 saves it for the policy (and offers it to policies set the same), Esc leaves it.

**Priorities.** A category list on the left; the selected category's list on the right in two
regions, unbreakable then breakable. Insert adds a rule from the registry, Delete removes one,
Alt-M moves one (including across the line). Categories whose list is identical to the current
one are marked.

**Rule settings.** Each rule menu opens the rule screens. Rules kept
per category are typed into one table with a row a category: minimum and maximum separation
per level in days, hours and minutes; the last play window and the days of history; yesterday
song, title and artist; prior day song, title and artist; artist, title and album separation.
F2 saves the table, F3/F4 step through the policies once it is saved, and F8 switches the
separation table to its Preferred settings. Rules that take effect only by being on a priority
list have no screen.

**Station dayparts.** 7 × 24 grid; type a digit in a cell. F8 copies the previous day's row.

### Clocks

**Clock editor.** Rows: position number, music number, category, level, item, runtime, text.
Footer: total time. Insert and Delete on the number column add and remove positions; Alt-M moves
one. F5 in the category field lists position types; F5 in the item field lists breaknotes. F6
cycles all / music only / breaknotes only. F7 shows where the clock is assigned. F2 saves.

Runtime shown for a music position is the average runtime of that category/level.

**Clock assignments.** 7 × 24 grid; type a clock code in a cell. F5 picks from the list. Enter
opens the clock under the cursor. F8 copies the previous day.

### Schedulers

**Day scheduler.** Shows first unscheduled day, last eligible day and days available. Fields: from
and to date/hour, kick yes/no, shuffle yes/no. Enter on kick or shuffle opens its settings. F3
opens pass order, F4 opens segue across stopsets. F10 starts. While running, a
status block shows pass, date, hour, positions scheduled and not scheduled; Esc interrupts.

**Manual scheduler.** See below.

**Not-scheduled report.** Dates × 24 hours. Cell: blank fully scheduled, 1–9 that many empty
positions, `#` ten or more, `*` generated and entirely empty, `N` never generated.

**Unscheduler.** Range, then "from pass" or one category. F2 runs.

**Audit trail.** The run's records as a scrolling list. F5 opens a find form (category, hour,
position, song, rule, unscheduled only); F4 / F3 find next / previous. Enter opens the song card.

### Manual scheduler

One date at a time, all 24 hours in one scrolling list.

Per line: position number, music number, song ID, category/level, title, artist, plus one
switchable data column set. Each hour starts with a marker line carrying the hour, clock code,
policy and daypart. The status line shows the air time of the line under the cursor and the total
runtime of its hour, recomputed on every move and edit.

Data column sets, cycled with F8 or chosen with Alt-1 to Alt-4:

1. Tempo, mood, sound codes, artist groups
2. Energy, daypart grid
3. Intro times, ending, runtime
4. Highest rule dropped, or how the line was edited

Key map:

| Key | Action |
|---|---|
| Arrows, PgUp, PgDn | Move through the day |
| F3 / F4 | Top of previous / next hour |
| Alt-F3 | Top of current hour |
| Alt-F4 | Next position that broke a rule or is empty |
| Ctrl-Home / Ctrl-End | Start / end of the day |
| F10 | Go to another date or hour |
| F6 | Cycle music / music and breaknotes / breaknotes |
| F7 | History map for the song under the cursor |
| F8, Alt-1…4 | Data column sets |
| Enter | Song card, read-only |
| ? | Test the song under the cursor; opens the test bar |
| K | Candidates from the position's category/level, most rested first |
| N | Candidates in stack order |
| S | Candidates from another category and level |
| C | Criteria: ID, category/level, packet, title or artist (section 30) |
| U | Unschedule the position, keeping the slot |
| Delete | Remove the position (F2 confirms) |
| Insert | Insert an empty position above the cursor |
| J, then J | Swap two items |
| Alt-M | Pick up, carry, Enter to drop |
| B | Insert a breaknote; on a breaknote line, replace it (section 30) |
| O / Alt-O / Ctrl-O | Restore this position / hour / day to how it was when loaded |
| Q / Alt-G / F5 | Q filter / a browse list / find options (section 30) |
| G or Alt-F8, D, P, F9 | Flow graphs, whole packets, parameters, emergency log (section 30) |
| F2 | Save the day |
| Esc | Leave; with unsaved edits, F2 saves, F3 discards, Esc stays |

**Candidate window.** A list beside the schedule. As the cursor moves through it, the schedule
line previews the highlighted song among its neighbours and the test bar recomputes. Enter places
it; Esc restores the line. Delete hides a candidate until the window closes. Nothing is filtered
out: songs that break rules are listed and can be placed.

"Most rested" means the largest gap to the song's nearest play, looking backward and forward from
the position; the song played nearest the position comes last. The N list is the
exception: it shows the stack itself. Never-played songs and ties are `[Q-31]`; working
default: never-played first, ties by stack order.

**Test bar.** For the song under the cursor or the highlighted candidate:

| Section | Shows | Flagged when |
|---|---|---|
| Dayparting | Grid name | Restricted in this hour |
| Closest play | Nearest other play and the gap | Minimum Separation fails |
| Yesterday | Yesterday's nearest play and the offset | Yesterday Song fails |
| Daypart rotation | This daypart and the last five | Daypart Rotation fails |
| Hour rotation | This hour and the last five in this daypart | Hour Rotation fails |
| Artist | Previous and next play of the artist and the gaps | An artist rule fails |
| Segue | Energy and tempo against both neighbours | Energy, Tempo or Sound Code fails |
| Hour total | Projected hour length with this song placed | never |

A rule is only flagged if it is on the priority list for this hour's policy and the song's
category.

**Editing model.** Loading a day keeps a copy as the original. Restore commands return a position,
an hour or the day to that copy. F2 commits and replaces the copy, so each save starts a new
restore point; leaving with F3 restores the original. No step-by-step undo.

Manual edits change the log and play history at once in memory, and change stacks as described
in "Manual edits and the stack" (section 6). Moving an item shifts the items in between; swapping
is J, J. An edited line's highest-rule-dropped record is replaced by how it was
edited: manual edit, moved, swapped.

## 9. History map

Purpose: show when a song or group of songs was scheduled, and serve as the visual and automated
test of rotation.

- **Selection:** one song ID; or artist; or title; or category with optional level; or a typed
  list of IDs.
- **Display:** individual (one map per song, F3 / F4 step through them) or combined (one map for
  the group).
- **Grid:** one row per date in the log window, newest first; 24 hour columns from midnight.
- **Cell:** blank for no play; `*` for one; a digit for 2–9; `#` for more than nine.
- **Shading:** hours the song's daypart grid restricts, for a single song.

The same data is available headless as JSON (`juggler histmap`), which is what the golden tests
compare.

## 10. Command line

| Command | Does |
|---|---|
| `juggler` | Open the TUI on the default station file |
| `juggler import songs <file.csv>` | Import or update songs; report rejects with line numbers |
| `juggler schedule --from <date> --to <date> [--seed n]` | Run the day scheduler headless |
| `juggler unschedule --from <date> --to <date> [--from-pass n \| --category c]` | Run the unscheduler |
| `juggler histmap --category H [--level 1] [--id …] --json` | History map data |
| `juggler export log --date <date> --format csv\|json` | One day's log |
| `juggler audit --date <date> [--position h:n]` | Audit records |
| `juggler rebuild-history` | Rebuild the play history index from the logs in the log window |
| `juggler resort-stacks [--category c]` | Rebuild stacks in most-rested order; wipes kicks and shuffles |
| `juggler verify` | Check database invariants |
| `juggler doctor` | Report which classic key bindings reach the app on this desktop |

**Log export fields**, per position: date, hour, clock code, overall position,
music position, air time, exact-adjusted air time, kind (song, breaknote, empty), song ID,
address (automation ID), requested category/level, placed song's category/level, title, artists,
runtime, intros, ending, highest rule dropped or edit note. Breaknotes add text, runtime, stopset
flag, exact time, gap time (± against the exact time or end of hour) and sweep time (song
runtime since the previous stopset or top of hour). One file per day. A milestone 2 log-format
designer and automation file-name template replace this fixed layout.

**Song CSV.** Header row required. Columns: `id, title, artist1, artist2, album, category, level,
packet, runtime, intro1, intro2, intro3, ending, energy, mood, tempo, texture, bpm, sound_codes,
roles, artist_groups, opener, era, type, pattern, media, daypart_grid, percent_back`. Only `id`,
`title`, `artist1`, `category`, `level` and `runtime` are required. Unknown categories are
rejected, not created. `address` is optional. New songs enter at the top of their stack. `[Q-11]`

## 11. Tests

### Golden rotation fixtures

One category of nine songs, numbered 1–9 in stack order; a clock with two positions for that
category; search depth 1; an empty priority list; pass order 1. A week from Sunday to Saturday.

The expected log follows a pointer model: a pointer starts at 0; each filled position plays song
`(pointer mod 9) + 1` and advances the pointer; an hour with no clock does not advance it; a kick
of k advances it by k before the first position of its hour.

| Fixture | Setup | First song of each day, Sun–Sat |
|---|---|---|
| A | All 168 hours scheduled, no kicks | 1, 4, 7, 1, 4, 7, 1 |
| B | No clock Sunday 05–11 and Mon–Fri 18–23; no kicks | 1, 8, 8, 8, 8, 8, 8 |
| C | As B, with kicks at hour 0: Tue 4, Wed 4, Thu 4, Fri 4, Sat 2 | 1, 8, 3, 7, 2, 6, 8 |

Each test asserts every position of the week against the pointer model, and that the history map
JSON matches. Fixture A also asserts that the pair in Sunday's hour 0 returns in Monday's hour 3.

### Rule fixtures

| Rule | Case | Expected |
|---|---|---|
| Search depth | 25% of 45 songs | 11 |
| Search depth | Depth 2, 9 songs, one request an hour | Earliest possible repeat is 7 hours |
| Yesterday Song | Setting 1:15, played yesterday 15:00 | Fails today 13:45–16:15 |
| Daypart Rotation (1 other) | Daypart 2 is hours 6–9, daypart 3 is hours 10–15; played yesterday 09:55; candidate today 10:05 | Passes |
| Daypart Rotation cap | List holds up to "4 other"; song can play in 3 dayparts | "4 other" and "3 other" ignored for that song |
| Artist Separation | Settings: Current 0:45, Recurrent 2:00, Gold 4:00 | Gold–Gold 4:00; Gold–Recurrent 2:00; anything with Current 0:45 |
| Title Separation | Setting 6:00; one version at 10:00 | Another version fails before 16:00 |
| Energy | Max in a row 1,1,2,2,1; total 7–13; step down 2; step up 3; neighbours 2, 1, ?, 4, 5 | Only energy 4 passes |
| Energy | Same settings; neighbours 1, 2, ?, 1, 4 | No value passes |
| Energy | Same settings; count the legal triples | 57; value counts 16, 29, 51, 49, 26 |
| Sound Code | "7 positions" on a code | At least 7 other songs between two with that code |

### Properties

Checked with generated libraries, clocks and policies:

1. No automatically placed song fails an unbreakable rule.
2. The same state, options and seed give the same log.
3. Every stack is always a permutation of its category/level's songs.
4. The closed-form choice equals the iterative rule-dropping choice.
5. Schedule, unschedule, schedule with the same seed gives the same log and stacks.
6. Every placed song was inside the search window at the moment it was chosen.
7. A position is unscheduled only if every window song failed an unbreakable rule, or the level
   has no depth.

### UI tests

- Type-ahead replay: a recorded key stream fed at full speed ends in the same state as the same
  stream fed one key per frame.
- Every screen's key legend lists exactly the actions bound on that screen.
- The latency benchmarks from section 2.

## 12. Milestones

### M0: skeleton

Workspace, app window with the grid renderer and bundled font, event loop, keymap and theme
loaders, in-memory grid test backend, latency benchmark harness, SQLite store with writer thread,
main menu, `juggler doctor`.

Exit: the window opens at 80 × 25 cells with frames that join cleanly at any font size; Alt-F4
behavior on GNOME Wayland is known (inhibit works or not); type-ahead replay test passes; key-to-repaint benchmark runs in CI; a station file can be
created, written from the UI thread without blocking, and survives a kill -9.

### M1a: rotation, headless

Data model, CSV import, clocks, assignment, generation, stacks, pass order, search depth, kick,
shuffle, unscheduler, history map data, `juggler schedule`, `juggler histmap`.

Exit: fixtures A, B and C pass; properties 2, 3, 5 pass.

### M1b: rules

Rule trait and registry, priority lists, the eleven rules, rule dropping, audit records.

Exit: all rule fixtures pass; all seven properties pass; the one-day benchmark meets its target
or the table in section 2 is updated with the real number.

### M1c: the application

Every screen in section 8, the history map screen, export.

Exit: starting from an empty station file and a CSV, one person schedules a week and edits a day
using the keyboard alone; every latency target is met or recorded.

### M2a: policies, proportions, packets

Policies 2–9 and the policy assignment grid; level proportions; packets; percentage back;
dayparted song handling; the screens for them. Section 14 has the detail.

Exit: the section 14 fixtures pass; all seven properties pass with generated policy grids,
proportions, packets and percentage back; a version 4 station file opens as version 5 with
everything in policy 1; starting from a CSV with packets, one person sets up a second policy,
assigns it to some hours and schedules a week using the keyboard alone.

### M2b: rules, second wave

Maximum separation, play window, rotation history cut-off, yesterday and prior day title and
artist, prior day song, AM/PM drive protection, daypart regions; album, special artist, mood,
texture, BPM, role, type, era, content quota and media rules. Section 15 has the detail.

Exit: the section 15 fixtures pass; all seven properties pass with every new rule in the
generated policies; the one-day benchmark stays within its target on CI; a version 5 station
file opens as version 6; one person sets up the play window and a special artist and schedules a
week using the keyboard alone.

### M2c: clocks and assignment

Clock position rules, search through levels and the fallback point, fallback category, exact-time
markers that add or drop songs (Q-07), nine assignment grids with rotation and dated overrides,
recycle, no-repeat, repeat hours. Section 16 has the detail.

Exit: the section 16 fixtures pass; all seven properties pass with generated position rules,
fallbacks, grids, no-repeat and recycle; a version 6 station file opens as version 7; one person
sets a position rule and a fallback on a clock, assigns a second grid to a date, and schedules a
week with no-repeat on using the keyboard alone.

### M2d: editing and analysis

Four-hour and split views, browse requests and lists with the match operators, conditional
changer, projected turnovers and the other analyses, reconciliation mode. Section 17 has the
detail.

Exit: the section 17 fixtures pass; all seven properties pass; a version 7 station file opens as
version 8; one person browses for songs, changes them with the conditional changer, reconciles
an hour, looks at it in four-hour and split views and reads projected turnovers using the
keyboard alone; every new screen meets the latency target on the benchmark station.

### M2e: integration

HTTP API with log out and as-run in, log-format designer and automation file names. Section 18
has the detail; its exit criteria close milestone 2.

### M3a: notes and the mass changer

Song notes and artist notes with start and kill dates, kill counts, anniversary notes and print
status; notes on the log formats, in browse and the conditional changer; note reports; the mass
changer. Section 19 has the detail.

### M3b: themes and twofers

Song themes and theme management, rolling themes on clocks, the theme scheduler and the twofer
scheduler. Section 20 has the detail.

### M3c: floating, timing, runtime testing, daylight saving

Floating positions with per-clock floating rules and priorities, the timing scheduler, the
runtime testing rule, and daylight saving in hour generation. Section 21 has the detail.

### M3d: multi-user

Several people working on one station at once: one owner of the station file shares it, others
join over the network, changes reach everyone, and the scheduling areas keep apart from the
editing areas. Section 22 has the detail.

## 13. Roadmap

**Milestone 2: a station can live in it.**
Clock exact-time markers that add or drop songs to hit the time (Q-07); policies 2–9 and policy assignment; level proportions; packets; percentage back; dayparted song
handling; maximum separation; play window; rotation history cut-off; prior day rules; AM/PM drive
protection; daypart regions; album, special artist, mood, texture, BPM, role, type, era, content
quota and media rules; clock position rules and fallback category; nine assignment grids with
rotation and dated overrides; recycle; no-repeat; reconciliation mode; four-hour and split views;
HTTP API with log out and as-run in (JUGGLER defines the
format); projected turnovers and the other analyses; log-format designer and automation file
names; browse requests and lists with the match operators (`*` any, `\` not, `;` or, `+`
and, `~` range, `>` `<`, `^` top N); conditional changer; simulcast / repeat hours
(copy by song ID into the first empty position of the same hour, no rules).

**Milestone 3: specials.**
Floating, theme, twofer and timing schedulers; runtime testing; rolling clocks; DST; song and
artist notes; mass changer; multi-user.

**Not planned.** Cart labels, talent planner, print file manager, links to defunct companion
products.

Fixtures already in hand for milestone 2:

- Play window, 1 back, ± 2:15, last play 15:15: fails 13:00–17:30.
- Play window collapse, ± 4:45, 3 back: windows become 4:45, 2:22, 1:11.
- Maximum separation override, 20 hours.
- Projected turnover: effective songs = (songs − songs in packets + packets) × (1 − share
  dayparted); turnover = effective songs ÷ requests per hour.

## 14. Milestone 2a in detail

### Policies

A policy is a numbered set (1–9) with a name of up to 20 characters. Each policy holds, per
category and level, the search depth and the level proportion; per category, the dayparted song
handling and the priority list; and every rule's settings. Categories
themselves (code, name, pass order), kicks, shuffles and "segue across stopsets" are per station
and the same under every policy. `[Q-62]`

**Policy assignment:** a 7 × 24 grid of policy numbers, every cell 1 until changed. A
position uses the policy of its own weekday and hour, for every decision: depth, level, window,
rules, priorities, stack handling. Neighbouring songs are judged under the position's policy, not
their own.

**Policy screens.** Categories, priorities and every rule screen show the policy being edited in
the bottom border with the policies whose settings for that screen are identical, as
`Policy 1 (1 2 6)`; assigned policies are bright and unassigned ones dim. Next policy and
previous policy switch the screen to another policy (F4 / F3 in the `classic` profile). The
policy assignment screen edits the grid, names the policies, shows where one policy is
assigned, and copies one policy to any number of others. Saving a screen whose settings were
identical in other policies asks whether to copy the change to them too.

### Level proportions

Per policy, per category: one kind, percentage (`%`) or turnover ratio (`#`), and a number for
each level.

- A clock position with a level schedules that level; proportions do not apply.
- A clock position with a blank level picks a level by proportion. With no proportions set, a
  category counts as 100% level 1, so a blank level means level 1. `[Q-06]`
- Percentages are shares as entered; when they do not sum to 100 they are scaled to it, and the
  screen says so when saving.
- Turnover ratios become shares by multiplying each level's ratio by its effective song count, so
  the songs of a level with ratio 2 play about twice as often as those of a level with ratio 1.
- Levels with no songs, a zero share or no search depth are left out.
- The level is picked by running count, not chance: among the category's earlier blank-level
  positions (the latest 100 before this one in air order), count the placed songs per level; pick
  the level whose share most exceeds its count, the lower level on a tie. `[Q-56]`

Fixture: shares 60/30/10, ten blank-level positions in a row with no history pick levels
1, 2, 1, 1, 2, 1, 3, 1, 2, 1.

### Packets

A packet is a group of songs in one category and level that occupies a single position in its
stack. Packet numbers are 1–9999 and unique to one category/level.

- **Stack items.** A stack is an order of items: songs not in a packet, and packets. A packet
  stands where its first song stands; its songs keep their own order, front first. Stored stacks
  remain a permutation of the level's songs, with each packet's songs together.
- **Search depth** counts items. A percentage depth is of the level's item count: songs, less
  songs in packets, plus packets. `[Q-57]`
- **Diggable** packets are those numbered below the station's diggable limit (default 2000; 0
  makes every packet non-diggable). When the window reaches a diggable packet, all of its
  songs are tested in packet order; a non-diggable packet offers only its front song.
- **Daypart restriction** with a packet: a diggable packet is in the window if any of its songs
  may play here, and offers only those; a non-diggable packet is in the window if its front song
  may play here. `[Q-58]`
- **Target plays**, per packeted song, 1–99, default 1. When a packeted song is scheduled its
  current plays go up by one; on reaching its target it moves to the back of its packet and its
  count goes back to zero. Either way the whole packet then moves back in the stack as one item.
  Current plays are shown and editable on the packet screen for a front song whose
  target is above 1.
- Kick and shuffle move items, so a packet moves as one and its order is kept. `[Q-64]`
- Stack snapshots include current plays, so unscheduling restores them. `[Q-63]`

**Packet screen** (Library): pick a packet, a category, or a category and level; list the
packeted songs in stack order with packet, diggable, target and current plays. Insert puts a song
in a packet, Delete takes it out after confirmation, Enter moves it to another packet of its
category/level, Alt-M moves a song within its packet, and kick sends one to the back of its
packet. The song card's packet field takes a number that is new or already
used in the song's category/level, and refuses one used elsewhere.

Fixture: songs 1–4; stack 10(2, 3), 1, 4 with packet 10 diggable; depth 1; song 2 fails an
unbreakable rule. Song 3 is scheduled and the stack becomes 1, 4, 10(2, 3). With packet 10 at or
above the diggable limit, the position stays unscheduled and the stack is unchanged.

Fixture: as above with no failing rule and song 2's target at 2. The first run places 2, stack
1, 4, 10(2, 3), 2 has 1 current play. When the packet next comes up 2 plays again and the packet
becomes 10(3, 2).

### Percentage back

Per song, 1–100, default 100. After a song is scheduled, it goes back that share of the
way down its stack instead of to the bottom: with n other items in the stack it lands at position
round(n × percentage ÷ 100), half up, counting from 0 at the top; 100% is the bottom. A packet
moves by the percentage of the song just played. `[Q-59]`

Minimum separation for the song is scaled by the same percentage. Changing a song's
category, level or packet resets its percentage back to 100.

Fixture: ten songs, the top one at 50% is scheduled and lands at position 5 (the sixth).

### Dayparted song handling

Per policy, per category: stay at the top (default), go to the bottom, or random back.
It acts on the songs (items) the window skipped because Daypart Restriction is active and
restricts them here; songs in diggable packets are never moved.

- Go to the bottom: the skipped item moves back as if it had played, by its percentage back.
- Random back: the skipped item moves to a random position from 20% to 100% of the way down,
  drawn from the run's seeded generator. `[Q-61]`
- The skipped items move first, top down, and then the scheduled song moves. They move even when
  the position stays unscheduled. `[Q-60]`

Fixture: stack 1, 2, 3 where song 1 is restricted this hour; depth 1; go to the bottom. Song 2 is
scheduled and the stack becomes 3, 1, 2.

### Storage

Schema version 5. Depth, proportions, dayparted handling, rule settings and priority lists gain a
policy number; everything already stored becomes policy 1. New tables hold policy names, the
policy grid and packet play counts; songs gain a target plays column; the station gains the
diggable limit.

## 15. Milestone 2b in detail

Every new rule follows section 7: it takes effect only if it is on the priority list and has
settings; a rule that reads a code skips a song without it; settings are per policy unless stated.
Rules marked ★ have a Preferred variant. Durations are end-to-start gaps for separation rules and
play-start times for rotation rules, as in section 6.

### Rotation rules

**Maximum separation**. Per level, up to 45 days. A song whose most recent play
before the position is at least that long ago, or that has never played, is overdue. The priority
list may hold a *maximum separation override* marker among the breakable rules (never among the
unbreakable ones). An overdue song is tested with every rule below the marker dropped. Choosing:
the first song in stack order that fails nothing, or is overdue and fails only rules below the
marker, is scheduled; otherwise rule dropping goes on as in section 6. The audit records the
override and the highest rule it dropped. `[Q-69]`

Fixture: setting 20:00; marker above Yesterday Song. A song last played 21 hours ago that
fails only Yesterday Song is scheduled ahead of a later song that fails nothing; the same song
last played 19 hours ago is passed over.

**Play window (N back)**, N = 1–8. Per category: a time before and a time after,
H:MM each. The candidate's time of day must not fall inside [play − before, play + after] of the
time of day of any of its N most recent plays before the position, wrapping midnight; the edges
are inside. If the full window times the highest N on the category's list exceeds 16 hours, the
window for the k-th play back is halved k − 1 times, truncating seconds, never below 15 minutes
a side. `[Q-68]`

Fixtures: 1 back, ± 2:15, last play 15:15: fails 13:00–17:30, passes 12:59 and 17:31.
± 4:45 with 3 back on the list: windows 4:45, 2:22, 1:11.

**Rotation history cut-off**. Per category, 1–250 days. Daypart rotation, hour
rotation and play window ignore plays that started more than that many days before or after
the position. `[Q-78]`

**Yesterday title, yesterday artist** work as Yesterday Song on the title and on either
artist. **Prior day song, title, artist** work the same against a defined prior day:
per weekday, the prior day is a weekday or none; it means the most recent earlier date with that
weekday, one to seven days back. `[Q-76]`

**AM/PM drive protection**. Two rows of 24 hours, *yesterday* and *today*; each cell
holds up to two letters A–H. A song may not play in a today-hour that shares a letter with
another today-hour it played in on the same date, nor in a today-hour that shares a letter with a
yesterday-hour it played in on the previous date. Both directions in time are tested. `[Q-71]`

**Daypart regions**. Per station, a 7 × 24 grid of regions A–D, `*` (every region)
or blank. Plays in blank hours are ignored by the rotation rules everywhere, and a position in a
blank hour skips them. Per station, for daypart rotation, hour rotation, play window and
minimum/maximum separation: whether the rule looks across regions (default no). When it does
not, it sees only plays that share a region with the position. `[Q-77]`

### Artist, title and album rules

**Album separation** ★: as title separation, on the album title, lower of the two
categories' settings across categories.

**Special artist**. Per policy, a separation of up to 45 days for named artists;
the list of names is the same in every policy, and a blank setting means "not special here". For
an artist with a setting, the rule separates that artist's songs by it, end to start, in every
category; while Special Artist is on the category's list, Artist Separation leaves that artist
to it. `[Q-72]`

### Segue and characteristic rules

**Mood** ★ is Energy on the mood code, with the same look-ahead (section 7, Q-28).

**Texture** ★. A song's texture is two digits: start, end. A 5 × 5 table forbids
a previous song's end followed by a song's start.

**Beats per minute** ★. Up to five ranges, each with a maximum percentage
difference. A segue passes when the two BPMs differ by no more than the larger of the two songs'
allowed differences (each song's percentage applied to its own BPM), so a segue is judged the
same from either side. `[Q-70]`

Fixture: ranges 1, 50, 100, 150, 200 at 5, 10, 15, 20, 25%; a 150 BPM song accepts
neighbours from 120 to 180 by its own limit, and up to 187 by theirs; 119 and 188 fail.

**Role** ★ is Sound Code on the role codes (A–Z, up to two per song).

**Type** ★ and **Era** ★. Codes 1–9, one per song (the first character of the
field). A 9 × 9 table: N forbids a previous code followed by a next code; a number 2–9 where a
code meets itself is the most in a row, and N there means one in a row. `[Q-75]`

**Content quota**. Songs carry a content flag. Per policy: a minimum and maximum
percentage and a time frame: the clock hour, the hours of the date under this policy, the whole
date, or an hour range of the date. Over the music positions in the frame: a content song fails
if it would put the content count above the maximum; a song without content fails if the content
songs placed plus the positions still empty could no longer reach the minimum. `[Q-73]`

Fixture: ten positions an hour, minimum 20%: with eight non-content songs placed, the ninth
position accepts only a content song.

**Media protection**. Per station. Compare the first 1–4 characters of the media
code. Same media: no back-to-back, or a time separation in minutes and seconds. Up to five
exception characters: media starting with one is protected from media starting with the same
character by that exception's own setting. `[Q-74]`

**Segue across stopsets** grows to every segue rule: energy, mood, tempo, texture, BPM, type,
era, the in-a-row part of sound code and role, and the back-to-back part of media.

### Storage

Schema version 6: songs gain a content flag (CSV column `content`, yes or blank); station
dayparts gain the region grid and the four region switches. Every other setting is part of the
rule settings text.

## 16. Milestone 2c in detail

### Clock position rules

Every music position of a clock may carry rules, set on the clock's position screen and frozen
into a generated hour with the position. Each is tested only at its own position.
A rule demanding a code fails a song without it; a NOT rule passes one. `[Q-79]`

| Rule | Setting | A song passes when |
|---|---|---|
| Clock Opener | NOT or not; a code or `*` | it has that opener code (`*`: any); NOT: it has not (`*`: none) |
| Clock Sound Codes | NOT or not; one or two codes | it has either code; NOT: neither |
| Clock Mood | `5`, `3+` or `13` | its mood is 5; 3 or more; 1 to 3 |
| Clock Pattern | a pattern 1–9 and a fallback 1–9 | its pattern is the one asked for (with Combined method, 5 = 1 or 2, 6 = 2 or 3, 7 = 3 or 4) |
| Clock Artist | an artist | either of its artists is that artist |

The rules go on priority lists like any other. A position's **status**: Drop or Add with an order
1–9, Unscheduled, or Fixed. Passes never fill Add or Unscheduled positions; Fixed is
shown and changes nothing here. A clock may name a **policy** that overrides the policy grid for
its hours.

### The fallback point

The priority list may hold a *fallback point* marker among the breakable rules. Three
features use it, at most one per position: search through levels (level `*`), category/level
fallback, and pattern fallback. A position using one is scheduled in phases:

1. Schedule as usual. Keep the result if a song is placed without dropping a rule above the marker.
2. Otherwise move on: the next level (search through levels, then the three levels' windows
   combined in level order with every rule in play), the fallback category/level (scheduled as if
   it were the position's own), or the fallback pattern accepted alongside the pattern.

The last phase keeps whatever it finds, unscheduled included. Without a marker on the list,
search through levels combines the three levels at once and the fallbacks never happen. The
audit keeps every phase's songs and names the phase that placed the song. `[Q-80]`

Fixture: levels with depths 16, 22, 31; level 1's window fails a rule above the marker
for every song; a level 2 song passes and is placed from level 2.

### Exact times and Add/Drop

A position (usually a breaknote) may have an exact time in the hour. When a run
generates an hour, before any pass fills it, the hour is planned to its markers, earliest first
(JUGGLER adds and drops songs itself, Q-07): while a marker would start later than its time
plus the station's seconds over, the Drop position before it with the lowest order (ties: the
later one) is deleted; while it would start earlier than its time less the seconds under, the Add
position before it with the lowest order is switched on, and the passes fill it. Empty positions
count at their level's average runtime, as the time model says. No placed song ever moves after
it was tested, so every rule holds as tested. `[Q-82]`

### Clock assignment grids

Nine grids, each named. The grid a date uses: a dated override if one
is set; otherwise the rotation, a list of 1–99 grid numbers repeating from an anchor date (day 1).
Default: one day, grid 1, which is milestone 1's single grid. An hour, once generated, keeps its
clock. `[Q-83]`

### No-repeat

A per-station 7 × 24 grid of up to two letters A–H per hour and the weekday the week starts on. Hours sharing a letter within one week form a period; with no-repeat on, a song
already scheduled in the period, before or after the position, fails an automatic unbreakable
rule. `[Q-84]`

### Recycle

Per station: which categories recycle; a *from* hour range and an *into* hour range of one date
each; the from range is on the previous date when it starts later in the day than the into range. With recycle on, when a recycled category's pass reaches the into range, its stack
is set aside and the songs it played in the from range move to the top in the order they played.
Options: dig past recycled songs, or use only them; afterwards restore the stack as it was, or
keep it most-rested; outside recycled hours, ignore or protect recycled plays for minimum and
maximum separation; during recycling, ignore or respect minimum and maximum separation. `[Q-85]`

### Repeat hours

Utilities → Repeat: up to eight periods, each a date and hour range copied to a start date and
hour. For each hour, the source hour's songs are copied, in order and by song ID, into
the target hour's first empty music positions, with no rules; the target hour is generated from
its clock if needed. Optionally the copied songs move back in their stacks as if scheduled.
Simulcast and repeat across station files came in milestone 6a (section 33). `[Q-86]`

### Screens and keys

- Clock editor: F8 on a music position opens its position rules, one field per rule; a rule
  that names a code the station does not define is refused on F2. Alt-O sets the clock's
  use-policy.
- Clock assignments: PgUp/PgDn step through the nine grids; Alt-N names the grid shown, Alt-C
  copies another grid into it.
- Clocks → Grid rotation and dates: the rotation list and anchor date, then dated overrides
  (Ins adds `YYYY-MM-DD n`, Del removes).
- Day scheduler: the Recycle and No-repeat fields toggle with Space; Enter on either opens its
  settings. The no-repeat grid takes up to two letters per hour; F5 sets the week's first day.
- Priorities: the fallback point and the maximum separation override sit among the breakable
  rules; F2 refuses a list that puts a marker above the line or holds a rule twice.
- Utilities → Repeat hours: the eight periods as a form; F2 runs it.

### Storage

Schema version 7: clock positions and log entries carry their position rules in their text form
(`G1{op=O;mood=3+;st=drop1}`); clocks carry a use-policy and their artists; assignments carry a
grid number; new tables hold grid names, the rotation, dated overrides, the no-repeat grid and
recycle settings.

## 17. Milestone 2d in detail

### Browse

Library → Browse. The browse request is a list with one row per song field and two
columns, Match and Sort. F2 runs it over the whole library; the result opens as a browse list.
F6 clears both columns, F7 toggles ascending and descending, Ctrl-S saves the request under a
name (saving under a name in use overwrites it), Ctrl-G loads a saved request,
Alt-G opens a saved list. The last request run is kept as "Last browse request" and its result
as "Last browse". `[Q-87]`

Items: ID, Category (`G` or `G1`), Level, Packet, Packet target, Title, Artist (either slot),
Artist 1, Artist 2, Album, Runtime, Intro 1–3, Ending, Energy, Mood, Tempo, Texture, BPM, Sound
codes, Roles, Artist groups, Opener, Era, Type, Pattern, Media, Daypart grid, Percent back,
Content (Y/N), Address, Date added, Last edited.

Match operators, in binding order:

| Form | Matches |
|---|---|
| `a;b` | either side |
| `a+b` | both sides |
| `\x` | not `x`; `\*` is an empty field |
| `*` | any non-empty value |
| `a~b` | `a` through `b`, inclusive |
| `>a`, `<a` | greater, less than `a` |
| `^n` | a number from 1 through `n` (the "top n") |
| literal | see below |

A literal on a text field (title, artists, album, address, ending, media) follows the
show/change rules: word prefixes for artists, `=` for exact, `*` as a wildcard inside, case
ignored. On a field holding several codes (sound codes, roles, artist groups) a literal matches
when the song carries every listed code; sound codes keep their case. On a single-code field it
is equality, case ignored. Numbers, runtimes (`m:ss`) and dates (`YYYY-MM-DD`) compare as values;
tempo compares on its scale SS, SM, SF, MS, MM, MF, FS, FM, FF (1–9). Comparisons and
ranges never match an empty field. A row with no match takes no part. `[Q-88]`

Sort: numbers 1–9 in the Sort column give the keys in order; ties fall back to song ID.

Fixtures: mood `2~4` and runtime `<3:30`, sort mood 1 and runtime 2, ascending: songs
with mood 2, 3 or 4 shorter than 3:30, by mood, then shortest first. Runtime `3:00~4:00` matches
3:00 and 4:00. Sound codes `A;B` matches `AC` and `B`; `A+B` matches `BAX` but not `A`. Daypart
grid `\*` matches only songs with no grid. Level `^2` matches levels 1 and 2.

**Browse list.** ID, category, level, packet, title, artist, daypart grid name, with "n of m" in
the corner. Enter opens the song card on that song; PgUp/PgDn on the card walk the list. F5
re-browses: the request screen again, run over this list only. Delete removes a song from the
list (not the library). Alt-M carries a song; Alt-B marks the first and last song of a block,
then Alt-B elsewhere moves the block there; Delete with a block removes it; Ctrl-B clears the
block. Alt-G appends a saved list, Alt-S saves this list under a name with the cursor as its
bookmark. F9 files the list as text. F10 opens the conditional changer. A saved list keeps song
IDs; a song deleted since shows "This song has been deleted". Show/change gains Alt-G (open a
saved list on the song card) and the song card gains Alt-S (save the current result list).

### Conditional changer

From a browse list, F10. The changer screen shows the list being changed and four
options: 1 Add, 2 Delete, 3 Replace, 4 Get a saved list (which then becomes the list changed).
Each option opens a form of the song's changeable fields; F2 shows "Change N songs?" and F2
again applies every change as one atomic change set. The changer then shows how many songs
changed. Not changeable: ID, title, artist 1, and, for Delete, category, level and percent back.
`[Q-89]`

- **Add.** A single-value field is set to the value given. A field of several codes gains each
  code it lacks; when full, the right-most code is dropped to make room. Artist 2 and album
  must name an artist or album already in the library, case ignored.
- **Delete.** `*` clears the field; a value clears it only when it holds that value; on a field
  of several codes the listed codes are removed. "Delete play history" unschedules the song
  from every generated hour, past ones included, leaving the positions empty.
- **Replace.** Two forms, *what* then *with*, field by field. A field replaces only where *what*
  matches (`*` matches any value); on a field of several codes, *what* `X` becomes *with* `Y`
  where the song carries `X`, and `*` replaces all its codes with *with*. A field filled on one
  form and not the other is refused.

A change of category or level moves the song as an edit on the song card does.

Fixtures: Add sound code `L` to runtime `>5:00`: a 5:12 song with `AB` becomes `ABL`,
one with `ABCDE` becomes `ABCDL`, one with `L` is unchanged, a 4:59 song is not on the list.
Delete mood `1`: a song with mood 1 loses it, one with mood 2 keeps it. Replace ending `F` with
`FA`: `F` becomes `FA`, `C` stays. Replace sound codes `*` with `X`: `AB` becomes `X`.

### Manual scheduler views

**Four-hour mode** (4). Four columns ruled apart, one hour each, the cursor's hour
in the second column, the format named in the title; never across midnight (from 12 AM the first column is 12 AM; from 10 PM or 11 PM
the last is 11 PM). Each column has a date and hour header and a clock, policy and daypart
header. F8 cycles eight formats, Alt-1…Alt-8 pick one: artist; category-level and title; then
category-level, one code and title for mood, energy, tempo, type, era and pattern. F6 cycles
music, music and breaknotes, breaknotes; a stopset breaknote is marked `=`. Up/Down move within
the hour; Left/F3 and Right/F4 move to the same position number in the previous or next hour,
shifting the columns at the edges; Alt-F3 goes to the hour header. U unschedules, J … J swaps,
Enter opens the song card, F7 the history map, O/Alt-O/Ctrl-O restore, F2 saves. Esc returns
to the normal list on the same position.

**Split screen** (X). The schedule takes the left half under its date, a rule
divides it from the right half, and the split screen's keys sit on two lines at the foot. The
date and hour are typed in place in the upper right, where the same hour 24 hours earlier is
suggested; F2 or Enter loads that day read-only (Esc before loading returns). Keys then
act on the right half: Up/Down/PgUp/PgDn and the hour keys move, Left/Right pan its columns, F6
content, F8 and Alt-1…4 data columns, Enter song card, F7 history map, F10 types another date.
Esc closes the right half.

**Reconciliation** (R). The day's list with a New ID column at the left, where the
cursor always is. Typing a song ID and Tab places that song in the position, replacing what was
there; an ID that is not a song, `0`, or Alt-U leaves the position empty. On a breaknote line,
`#n` and Tab replaces it with breaknote n. Alt-I inserts an empty position, Alt-D deletes one
(F2 confirms), Alt-M moves an item. F3/F4, F10, F6, F7, Enter, Alt-O, Ctrl-O and F2 work as in
the manual scheduler. Esc returns to it. No rules are tested; the edits are manual edits for the
stack and history. Needle time is not offered. `[Q-90]`

Fixture: from 12 AM, four-hour columns are 12–3 AM; from 11 PM, 8–11 PM. Split screen from
Tuesday 9 AM suggests Monday 9 AM. Reconciliation: typing a song's ID on a filled position
replaces the song, the old one leaves the history and the new one enters it.

### Analysis menu

1 Historical analysis (history map, frequency graph, daypart distribution, most frequently
played, rotation history, artist/title analyses, schedule composition), 2 Projected turnovers,
3 Library statistics, 4 Category play analysis, 5 Category exposure.

**Songs to analyze.** A selection form like the history map's: Display individual or
combined; ID, artist, title, album, category and level, which combine when several are filled;
a list of IDs; Alt-G takes a saved browse list instead.

**Date/hour range.** From date and hour, to date and hour, Wrap or Block: Wrap is every
hour from the first to the last; Block is the from–to hours on each date in the range.

**Reports.** Analyses open as a scrolling text report; Left/Right pan
wide ones; F9 files it as a text file named by the report and date, written in the background.

**Frequency graph**. Plays per date over the log window, limited to an hour range, as a
bar with a count. Scales 8, 15, 30, 60, 120, 240, 480 plays (F5 smaller, F6 larger); one tick per
play up to 60, then 2, 4, 8 plays a tick; a bar past the scale ends in `*`. F3/F4 step through
songs when individual.

**Daypart distribution**. Weekday rows × station dayparts 1–9, plays in each over the
range, with totals. Default range: the last scheduled week, wrapped.

**Most frequently played**. Rank of IDs, artist 1, artists (both slots), albums or
titles; over all songs or a selection (artist, album, category, level together, `!` in category
picks categories/levels; a list; a browse list). Ranked by plays in the range, then by name or
ID; items with no plays rank last with 0. ID rows show plays, ID, category-level-packet, title,
artist; others show plays, name and songs in the library. Enter opens the history map for the
item, F3/F4 stepping through the ranking.

**Rotation history**. For a category or `*`: per song, sorted by plays in the range
(then ID): ID, title, category-level-packet, packet target, percent back if not 100, daypart grid
name, the dayparts of its last five plays newest first with how many differ (`21432 4`), plays
per daypart 1–9 and the total. With hour rotation, a second row per song: for each daypart, the
hours of the last five plays in that daypart, numbered within the daypart's hours on that day
(1–9, then A…O), with how many differ. Missing plays show `0`.

**Artist/title analyses**. Title analysis (alphabetical, by frequency, or both), artist
analysis (likewise) and titles by artist, for separate days or combined. Each play shows its air
time (date too when the range spans days); a play starting more than 59:59 into its hour shows
`:59` and `>`. Min sep is the shortest gap between two plays, `D:HH:MM`; with three plays or more,
`*` marks the pair. For artists, both slots count, and plays within ten minutes of each other do
not count toward min sep. Titles group by song; frequency ties sort alphabetically. Default range:
the last scheduled day. `[Q-91]`

**Schedule composition**. Per date in the range: the combined report, hour by hour, of
average mood, energy, type, era, pattern, BPM, tempo, content share and runtime, and the hour's
total time; and per-code reports: for mood, energy, type, era, pattern, BPM ranges, content and
tempo, counts per code per hour with none, songs and average; for sound codes, artist groups,
opener, roles and texture, codes down and hours across, only codes used. Averages count only
coded songs; codes that are not digits are left out of averages. Tempo averages on its 1–9 scale
and rounds to the nearest code.

**Projected turnovers**. One row per category/level with songs: `R` if recycled into
hours in the range, songs, songs in packets, packets, percent dayparted, effective songs,
requests per hour and per day, average turnover in days, hours and minutes. F7 freshens over a
date/hour range (default one week from tomorrow, wrapped; at most 45 days), kept as a station
setting. Requests come from the clocks the assignment grids give each hour (Q-83); a position
with no level, or `*`, splits by the level shares the scheduler uses there (the policy's level
proportions; without them, all to level 1, Q-06). Requests of a recycled category in its into hours are ignored. Percent
dayparted: restricted position-hours over positions × hours, where a song outside packets is one
position, a diggable packet is restricted in an hour when all its songs are and a non-diggable
packet when its first song is. Effective = (songs − songs in packets + packets) × (1 − percent
dayparted). Turnover = effective ÷ requests per hour; none when there are no requests. `[Q-92]`

The rotation calculator (Enter on a row; F5 for a blank one) edits recycle, songs, songs in
packets, packets, percent dayparted and requests per hour; F2 recalculates. Nothing it holds is
saved. Categories and the rotation rule screens open this screen with F6.

Fixtures: 94 songs, 7 in 2 packets, 9.8% dayparted: 89 positions, effective 80.3.
Two songs over one day, one restricted for 12 hours: 25%. 48 effective songs at 2 requests per
hour: 1 day 0 hours 0 minutes.

**Category exposure**. Per category, the share of all clock requests in the projected
turnovers range for each level and the category total, to two decimals.

**Library statistics**. A menu: 1 Segue coding (energy, mood, tempo,
texture, BPM), 2 Artist distribution (an artist, or the artist groups),
3 Characteristic coding (sound code, role, type, era, content, opener, runtime, and media), 4 Freshen computations (the date range the weighted figures and the projected
turnovers use). Each analysis is a box in the middle of the screen: code and its
station name, count, percentage of the library, weighted percentage, "no code" last, and the
songs in the library under them. Tempo shows its nine codes, then start and end tempo; texture
shows start and end; BPM ranges are policy 1's. Weighted percentages weigh each category/level
by its exposure. F3/F4 or PgUp/PgDn step to the next analysis. Enter opens the category/level
distribution of that code as a screen: the categories and their names, a
rule, then per category the songs with it in levels 1–3 (blank for none), in the category, songs
in the category and the share; at the right what is counted and the library's totals. Runtime is screen-wide: average runtime per
category and level, with the overall and weighted averages beside it. The artist option lists
the library's artists in a window; Enter gives one artist's distribution. Rule screens open the
matching characteristic with F6.

Fixture: category A requested 100% of the time, 10 songs, 5 with energy 1; category B never
requested, 10 songs all energy 1: energy 1 is 75% of the library and 50% weighted.

**Category play analysis**. For a category or `*`: composition (per characteristic, per
level and the category, counts and shares; average runtimes) and/or supply and request: per
date, per level, clock requests and songs available each hour (`R` in recycled hours), the day's
requests, then a summary per level computed as projected turnovers over those dates. Default
dates: seven days from today.

### Screens and keys

- Library → 7 Browse (B). Analysis is now a menu; 1 1 is the history map.
- Manual scheduler: 4 four-hour mode, X split screen, R reconciliation.
- Browse list: Enter, F5, Delete, Alt-M, Alt-B, Ctrl-B, Alt-G, Alt-S, F9, F10.
- Report screens: arrows and paging, Left/Right pan, F9 file.

### Storage

Schema version 8: tables for saved browse lists (name, bookmark, IDs in order) and saved browse
requests (name, request in text form, one `item=match;sort` line per used row). Window settings
and the analysis ranges are station settings. Nothing else changes.

## 18. Milestone 2e in detail

### Log rows

Every log output draws on one row per position (section 10's export fields), computed in the
core. Air time adds runtimes from the top of the hour. Exact air time does the same, except that a
position with an exact time (section 16) starts at that time and the positions after it follow
from there. Gap time, for a breaknote: its air time less its exact time, or, without one, the end
of its hour less 60:00 at the end of the breaknote; positive is late. Air sweep: the
runtime of the songs since the previous stopset or the top of the hour; exact sweep: this
stopset's exact start less the previous stopset's exact end (or the top of the hour). `[Q-93]`

### Log formats

Four designs: the work sheet and formats 1, 2 and 3. Each has:

- **Song design:** items placed by line (1–5), column and length. Song items: ID, automation ID
  (the address, else the ID), address, title, artist 1, artist 2, album, category, level, packet,
  runtime, intros 1–3, ending, energy, mood, tempo, texture, BPM, sound codes, roles, artist
  groups, opener, era, type, pattern, media, content. Log items: date, air time hour, air time
  min/sec, exact time min/sec, overall position, music position, requested category/level,
  highest rule dropped or edit note.
- **Breaknote design:** text, runtime, stopset (Yes/No), air time hour, air time min/sec, clock
  exact time, exact time min/sec, gap time, air sweep, exact sweep, overall position.
- **Punctuation** for songs and for breaknotes: up to 50 entries of a character, line, column and
  repeat count.
- **Header** (8 lines) and **footer** (1 line): text and variables. `@H` hour (time style),
  `@A` MM/AM/NM/PM, `@M` month, `@D` day, `@Y` year, `@O` clock code, `@K…` call letters,
  `@W…` weekday, `@C…` clock name, `@S…` station name, and in the footer `@I…` the hour's total
  time and `@U…` its music time. A variable is `@` and a run of its letter; the run's length is
  the width printed (`@YYYY` prints a four-digit year).
- **Parameters:** blank lines after songs, after breaknotes and after the header (0–9); lines per
  page (0: no paging; else 20–200); print unscheduled positions (yes/no); line endings (LF or
  CRLF).

Lines are up to 250 columns (80 would not fit many automation layouts). Text
items are left-aligned and cut to their length; numbers and times are right-aligned. An empty
item prints nothing, and a design line whose items are all empty is left out. With
"print unscheduled" on, an empty music position prints `* Unscheduled Song * (Category G, Level
1)`. Each hour starts a page: header, a blank line per the setting, the positions, the footer.
An hour longer than a page continues on a new one with the header repeated; pages end with a
form feed. Hours are drawn in the format the assignment grid gives them, or the format chosen.
`[Q-94]`

Shipped designs: format 1 is a talent log; format 2 one line per item; the work
sheet lists each hour's positions for planning; format 3 is blank. **Log format assignment:** a 7 × 24 grid of 1–3, blank
for no log in that hour.

**Print the log** (main menu 7): the log window on top (the
first and last days with a log), then from and to date and hour, wrap or block, which format
(assignment grid, work sheet, 1, 2, 3) on the left and the keys on the right, the automation
file name under them. F9 files the log as text, written by a job. F3 opens the assignment grid,
ruled under the hours. F4 opens the Log formats menu (Format 1, 2, 3, Work
sheet); each format's window lists its song design, breaknote design, header/footer and
parameters (in a design F6 clears it, F7 opens its punctuation, and
the mockup pans with Left/Right), Alt-C copies one format onto another. The format and file name
are kept as station settings; the API's automation route uses them.

### Automation files

With an automation file name set and a format other than the work sheet, F9 on Print the log
writes one file per date in the range instead, in the chosen format, without page breaks. The name is a template:
`@M`, `@D`, `@Y` (or `@YYYY`), `@K…` (call letters, padded with `_` to the run's length), `@W…`
(weekday in capitals, cut to the run's length). A relative name is under the station file's
directory; `/` makes directories. Example: `@Y@M@D.MUS` for 2026-10-05 is `261005.MUS`.
`[Q-95]`

### As-run

JUGGLER accepts what actually aired and reconciles the log with it.
A record is a date, an air time (`HH:MM` or `HH:MM:SS`) and a song by ID or
by address. For each hour that has records, in air-time order: the n-th music position gets the
n-th aired song. A position already holding that song is untouched; otherwise the song is placed
as reconciled (an edit note like "manual"). Aired songs beyond the hour's music positions are
added as new positions after its last music position; music positions beyond the aired songs are
deleted. Breaknotes are not touched. Stacks move as for manual edits: an aired song placed here
moves as played; a removed song stays where it is (Q-12). Audit records of changed positions
go. The whole batch is one change set: an unknown song, an hour that was never generated, or a
date open with unsaved edits in the manual scheduler refuses all of it with every problem
listed. `[Q-96]`

Fixtures: as-run equal to the log changes nothing. One song missing: its position is deleted and
the song stays in its stack. One extra song: a position is added after the last music position
and the song moves in its stack. Two songs swapped in order: both positions change to reconciled.
An address finds its song. An unknown ID refuses the batch and nothing changes.

### HTTP API

A sixth crate, `juggler-api`. `juggler --api [ADDR]` serves beside the window; `juggler serve [--api
ADDR]` serves without one. Default address `127.0.0.1:8640`. The server thread never touches the
station state: each request becomes an event in the app's loop, queued in arrival order with
keys (rule 1). A read takes a snapshot of the state, and the server thread formats the reply; an
as-run is applied in the loop as one change set, so it is written like any edit (rules 3, 10),
and its reply waits until the store reports that change set on disk: a 200 means it survives a
crash.
With a token (`--api-token` or `JUGGLER_API_TOKEN`) every request needs `Authorization: Bearer
<token>`; without one the server listens only on a loopback address. `[Q-97]`

| Method and path | Returns |
|---|---|
| `GET /v1/health` | `{"ok":true}` |
| `GET /v1/station` | call letters, name, schema version, first and last generated dates |
| `GET /v1/log/{date}` | the day's log rows as JSON; `?format=csv` for CSV |
| `GET /v1/log/{date}/text?format=1\|2\|3\|worksheet\|grid` | the day drawn in a log format |
| `GET /v1/automation/{date}` | the day's automation file; its name in `Content-Disposition` |
| `POST /v1/asrun` | reconcile; JSON `{"plays":[{"date","time","id" or "address"}]}` or CSV with a `date,time,id,address` header; replies with a summary, or 422 and the problems |

Errors are JSON `{"error": "…"}` with 400, 401, 404, 409 or 422.

### Storage

Schema version 9: a table of the four log formats (one text body each), the format assignment
grid, and the automation file name as a station setting. Placed gains `reconciled`.

### Exit

The section 18 fixtures pass; all seven properties pass; a version 8 station file opens as
version 9; one person designs an automation format and writes a week of automation files using
the keyboard alone; through the API a client reads a day's log and posts its as-run, and the
log shows the reconciliation while keys typed at the same time are handled in order.

## 19. Milestone 3a in detail

### Notes

A note is a numbered text (up to 60 characters) with a start date, a kill date and hour, a kill
count (1–9999), an anniversary date and a print status: rotate, always, anniversary or hold. Numbers run 1–9999 and are never reused while the note exists. A song carries up
to five song notes; an artist (by exact name) up to five artist notes. One note may be on many
songs and artists; editing it changes it everywhere. `[Q-98]`

**On the log.** The song design gains a `Notes` item. Each note that prints takes its own line,
at the item's line and column, below the lines before it; song notes first, then artist 1's,
then artist 2's as the format's artist-notes parameter allows (none, artist 1, artist 1 and 2).
For the hour being drawn a note prints when it is not on hold, its start date is not after the
date, and it has not been killed; then:

- **always** prints;
- **anniversary** prints when the date is within the format's days before and after the
  anniversary's month and day (both 0: never), followed by ` M/D/YY (years)`;
- **rotate**: of a song's (or an artist's) rotating notes, the most rested prints: never printed
  first, then the one printed longest ago, ties by number.

**Killing.** Filing a log in formats 1–3 from Print the log counts as printing: each note
printed is stamped with the hour and its kill count drops by one; a note whose count reaches 0,
or whose kill date and hour is not after an hour being printed (the kill hour is the first hour
it no longer prints), is killed: removed from every song
and artist and deleted. These changes are one change set, committed when the log is filed. The
work sheet, automation files and the API draw notes but never change them. The notes audit kills
every note with a kill date before today or a kill count of 0. `[Q-99]`

Fixtures: a song with notes R1, R2 (rotate) and A (always): the first log prints R1 and A, the
next prints R2 and A, then R1. A note with kill count 2 prints twice and is gone. A note killed
at 2026-10-06 10:00 prints at 9 AM and not at 10 AM, and filing that log deletes it from every
song. An anniversary of 1968-09-14 with 3 days before and 2 after prints from September 11 to
16 with ` 9/14/68 (58)` in 2026. A note starting on Friday does not print on Thursday.

**Screens.** Song card: F3 song notes, F4 artist notes (a pick when the song has two artists).
Library → Artists: F10 artist notes. Manual scheduler: L song notes, A artist notes of the song
under the cursor. The notes window lists the five slots with number and text; Enter edits the
note (every field), Insert writes a new note into a free slot, F5 assigns an existing note from
the alphabetical list, Delete takes the note off this song or artist (it stays in the system).
Library → Library management utilities → Note reports is a window over the menu: the
four reports (alphabetical, by number, songs for each note, artists for each note), Enter tags
one and Delete untags it, a Yes/No adds the second line with the dates, kill count and status,
and F9 views or files the tagged reports. F5 there opens every note, alphabetical [Q-161]:
Enter edits, Delete kills (F2 confirms), F7 runs the notes audit.

**Log format parameters** gain: artist notes (none, artist 1, artist 1 and 2), anniversary days
before and after (0–9).

**Browse and changer.** Browse gains `Song notes`: a number matches songs carrying that note,
`*` any note, `\*` none. The conditional changer adds, deletes (`*` all) and replaces (`*` all)
song notes by number; a number must be an existing note.

### Mass changer

Library → Mass changer: a table of up to 100 songs. Type an ID in the first
column; Tab shows its category, level, packet, roles, artist groups, mood, energy, tempo,
texture, sound codes, opener, era, type, pattern, daypart grid, percent back and title, and every
field but the title can be typed over. Enter goes to the next row's ID. F6 adds every song of a
category (and level), Alt-G those of a saved browse list, F5 in the grid column picks a grid.
F2 checks every row as the song card would and saves them all as one change set, or saves
nothing and goes to the first bad field. A category or level change moves the song to the bottom
of its new stack, as on the song card. Esc with changes asks: F2 saves, F3 discards, Esc stays.
`[Q-100]`

### Storage

Schema version 10: a note table, artist notes, and song notes in the song row. Log formats keep
the new parameters in their text form.

### Exit

The section 19 fixtures pass; all seven properties pass; a version 9 station file opens as
version 10; one person adds rotating, always and anniversary notes to songs and artists, puts
notes on a log format, files three days of logs and sees the rotation and a kill, and changes
twenty songs in the mass changer, using the keyboard alone.

## 20. Milestone 3b in detail

### Themes

Up to 999 themes, numbered 1–999 by the program, each with a name; a song carries up to 32. Library → Theme management lists them alphabetically with
number and song count: Insert adds, Enter renames, Delete removes the theme from every song and
deletes it (F2 confirms), F3 finds by name, F4 by number, F9 files the reports: songs for each
theme, themes for each song, the directory of themes. On the song card F8 opens the song's themes:
Insert picks a theme to add, Delete takes one off. Browse gains `Themes` (a number, `*`, `\*`)
and the conditional changer adds, deletes and replaces themes by number, as for notes.

### Special positions

A clock position may be `@n` (a theme position: a song with theme n), `@?` (a rolling theme
position) or `!` (a twofer position: another song by the artist of the song in the preceding
position). They are music positions for every rule, the log and the analyses;
only the passes below fill them.

### Special scheduling settings

Music policy → Twofer/theme, per policy: for each category and level, per scheduler, a
group 1–9 or N (not used); and per scheduler the category whose priority list it uses and the
category whose rule settings it uses (`*`: each song's own). With no priority-list category
the list is empty: only automatic rules apply. `[Q-101]`

**Pass order.** The day scheduler's pass order (F3) gives the theme and twofer schedulers a
pass number each, like a category; with none they do not run. On a shared pass number,
categories go first, then themes, then twofers. `[Q-101]`

**Rolling themes.** The day scheduler's F8 holds up to 18 themes. A run fills its rolling theme
positions in time order with the list's themes in turn, from the first, again and again. `[Q-102]`

### The theme and twofer passes

At its pass a special scheduler fills each of its empty positions in time order:

1. The songs that qualify (theme n, or by artist 1 or 2 of the preceding song) in the
   categories and levels given a group, packets ignored, each group sorted most rested.
2. With a fallback point on the priority list: group 1 is tested as usual; if no song is placed
   without dropping a rule above the fallback point, group 2, and so on; then all groups
   combined, most rested, keeping whatever it finds. Without a fallback point, all groups
   combined at once.
3. Search depth is the whole group. A placed song moves back in its own stack by its percentage
   back. The audit names the group that placed it.

The twofer scheduler takes the nearest preceding position that is not a breaknote, even in the
previous hour; if it holds no song the twofer position stays empty. The previous song itself is
not a candidate. It drops these rules from its list: artist, artist group, special artist,
yesterday artist and prior day artist separation, role and sound code. `[Q-103]`

Fixtures:
- **Groups:** `@5` with theme-5 songs in groups 1 and 2; group 1's songs all fail minimum
  separation above the fallback point: a group 2 song is placed and the audit says "group 2".
  Without the fallback point: the most rested song of both groups.
- **Rolling:** rolling themes 5, 5, 6 over six rolling positions: 5, 5, 6, 5, 5, 6.
- **Twofer:** after a song by X (with Y as artist 2), the twofer position gets the most rested
  other song by X or Y, though artist separation is unbreakable on the list. After an empty
  position it stays empty.
- **Pass order:** themes on pass 1, twofers on pass 2, categories on pass 3: theme positions are
  filled before the twofers that follow them.

### Manual scheduler

`T` opens a theme list, then the songs with that theme, most rested; `2` lists the songs by the
artists of the song in the preceding position, most rested, without that song.
They are candidate windows like K and N.

### Unscheduling

Unscheduling from pass n clears theme and twofer positions whose scheduler's pass is n or
later. Stacks moved by special placements are not restored: their songs come from any category.
`[Q-104]`

### Storage

Schema version 11: a theme table and song themes in the song row; special scheduling settings
per policy. The special pass numbers and rolling themes are station settings.

### Exit

The section 20 fixtures pass; all seven properties pass with theme and twofer positions in the
generated clocks; a version 10 station file opens as version 11; one person defines themes,
gives them to songs with the conditional changer, builds a clock of theme and twofer positions,
sets the pass order and schedules a twofer week, using the keyboard alone.

## 21. Milestone 3c in detail

### Floating positions

A clock position may be `*`, a floating position. It has no category and no
level, and ignores a fallback category; its pattern and pattern fallback rules apply. It is a
music position for every rule, the log and the analyses; an empty one counts at the library's
average runtime, as theme positions do.

**Floating rules**, per clock: for each category a quota per hour (0–99), a
maximum per sweep (blank: none), minimum songs apart (blank: none), up to four "not next to"
categories, and random order Yes/No. A clock with floating positions is saved only when its
total quota is at least its number of floating positions. **Floating priorities**,
per clock: each of the three rules is Unbreakable or First, Second or Third drop
(default: sweep First, apart Second, not next Third); minimum apart and not next to each have
"across stopsets" Yes/No (default Yes). In the clock editor F3 opens the floating rules; there
F5 opens the priorities.

**Sweep:** the music positions between the stopset breaknotes either side of the position,
looking back through the current and previous hour and forward through the current and next
hour; without a stopset, the start of the previous hour or the end of the next.

A floating position is **valid** for a category when, with the category placed there:
- **Maximum per sweep:** the category's songs in the sweep, this one included, are at most the
  maximum.
- **Minimum songs apart:** at least that many music positions lie between this position and
  the nearest song of the same category each side, across hours. With across stopsets No, a
  song beyond a stopset breaknote is not looked at. `[Q-105]`
- **Not next to:** neither nearest music position (across hours, past breaknotes) holds a song
  of a listed category; one way only. With across stopsets No, a neighbour beyond a
  stopset is not looked at.

### The floating scheduler

Floating has no pass of its own. At a category's pass, in each hour, its fixed
positions are filled first; then, if the hour's clock gives the category a quota, its floating
positions, until the quota is met counting the category's songs already in this hour's floating
positions. Categories sharing a pass float in code order. Each placement:

1. **Validate** the empty floating positions of the hour (not Add or Unscheduled) under the
   floating rules. If none is valid, drop the First drop rules and validate again, then the
   Second, then the Third; Unbreakable floating rules are never dropped. Still none: the
   category's floating is done for the hour.
2. **Order** the valid positions: in time order, or with random order on, in an order drawn from
   the run's seeded generator.
3. **Test** the window of the level the category's proportions give (the level's search depth,
   as for a fixed position): the first song at each valid position in turn, then the next song,
   and so on. The first clean song–position pair is placed. If none is clean, the lowest-priority
   rule is dropped and the pairs tested again, as at a fixed position; with every pair failing an
   unbreakable rule, the category's floating is done for the hour.

The audit at the placed position lists the songs tested there, and its phase names the floating
rules dropped, if any (`floating, sweep dropped`). `[Q-105]`

Fixtures:
- **Validation:** H has minimum apart 3, the previous hour ends with an H song: floating
  positions 1–3 are not valid for H, 4 onwards are.
- **Across stopsets:** I not next to H with across stopsets No; H at the position before a
  stopset: the position after the stopset is valid for I.
- **Drop:** P has maximum per sweep 1 (First drop) and a P song in the sweep; the only floating
  position left is validated for P after the sweep rule is dropped. With Unbreakable it stays
  empty.
- **Testing:** with depth 2, the first song fails at every valid position and the second passes
  at the first: the second song is placed there.
- **Quota:** quota 3 with 5 floating positions and nothing failing: three positions get the
  category, two stay for later passes.

### The timing scheduler

A clock position may be `#`, a timing position: a music position, empty ones counting at
the library's average runtime until filled. Music policy → Twofer/theme/timing gains timing
groups and an F5 window, as for the other special schedulers, and the pass order gains
the timing scheduler; on a shared pass it goes after twofers. The last pass is the usual advice;
we advise it and do not enforce it. `[Q-106]`

At its pass, the timing scheduler fills each hour's empty timing positions in time order:

1. **Target:** the next position after this one with an exact time, or the end of the
   hour. **Projected:** when the target would start with this hour's other empty timing positions
   before it left empty. **Open** time is target less projected.
2. If open is no more than the seconds under scheduled, the hour is timed to that target: the
   position stays empty (audit: timed).
3. Otherwise, with k empty timing positions from this one to the target, a runtime r is
   acceptable when for some j from 1 to k, j × r is within open − under to open + over.
4. The songs of the timing groups with an acceptable runtime are tested as at a theme position:
   group by group with the fallback point, most rested, under the timing window's priority list
   and rule settings. No song: the position stays empty.

Fixture: 16:00 open, four timing positions, 10 seconds each way: acceptable runtimes
are 15:50–16:10, 7:55–8:05, 5:17–5:23 and 3:58–4:02 (whole seconds inward).

### Runtime testing

A rule for priority lists, with no settings of its own: it uses the seconds under
and over scheduled. Categories with it on their list are the **timing categories**.

At a position of a timing category: the target and projected time are as for the timing
scheduler, leaving empty every empty position before the target whose category has runtime
testing on its list (k of them, this one included).

- If open is no more than the seconds under, the hour is timed: the position stays empty (audit:
  timed), whatever the rule's priority.
- A song with runtime r passes when open − under ≤ r ≤ open + over (it times the hour), or when
  k > 1 and for some m from 1 to k − 1 the runtime m songs would each need,
  (open − r − under) ÷ m to (open − r + over) ÷ m, comes within 10% of A, the average runtime of
  the songs in the window (the "average search depth duration"). `[Q-107]`

Fixture: 9:00 open, two positions, 30 seconds each way, A = 4:00: a 6:00 song fails
(3:00 left for one song), an 8:45 song passes, a 4:45 song passes (4:15 left), a 4:00 song fails
(5:00 left).

### Daylight saving

Day scheduler F5: the spring forward date and hour (default 2) and the fall back date
and hour (default 1). A date must be a Sunday ("This is not a Sunday"). When an hour is
generated, by a run or the manual scheduler: the spring hour on its date gets no positions; the
fall hour on its date gets its clock's positions twice, the second copy's exact times an hour
later, and twice its floating quotas. The doubled hour runs two hours on the time model; hours after it keep their civil times.
`[Q-108]`

### Unscheduling

Unscheduling from pass n clears floating positions holding a song of a category with pass n or
later, and their stacks are restored like the category's own; one category clears its floating
positions too. Timing positions clear when the timing pass is n or later, as theme positions do.
`[Q-109]`

### Screens and keys

Clock editor: `*` and `#` in the category column; F3 floating rules (a grid: quota, max per
sweep, min apart, not next to, random; the lower border shows clock requests and total quota);
F5 there floating priorities. Twofer/theme/timing grows to nine columns with F5 per scheduler.
Pass order: a timing scheduler row. Day scheduler F5: daylight saving. Runtime testing appears
on the priority lists.

### Storage

Schema version 12: floating rules and priorities in the clock row. Timing settings per policy
in the special table; the timing pass and daylight saving dates are station settings.

### Exit

The section 21 fixtures pass; all seven properties pass with floating and timing positions in
the generated clocks and runtime testing in the generated lists; a version 11 station file opens
as version 12; one person builds a floating clock with its floating rules, adds timing positions
and the timing scheduler, sets daylight saving dates and schedules a week, using the keyboard
alone.

## 22. Milestone 3d in detail

A SQLite file must not be shared by letting every workstation open it on a network file server:
its locks do not hold over network file systems. JUGGLER keeps one program as the file's owner
and lets the others join it. `[Q-110]`

### One owner

Opening a station file takes an exclusive lock on `<file>-lock` beside it, held until the program
ends. A second program that opens the same file, window or headless, is refused ("open in another
JUGGLER"), unless the owner shares it: then the window joins the owner instead. This also
stops two programs from overwriting each other's edits, which nothing prevented before.

### Sharing and joining

`juggler --share [ADDR]` opens the window and shares the station; `juggler serve --share [ADDR]`
shares without a window. Default address `0.0.0.0:8641`; a token (`--share-token` or
`JUGGLER_SHARE_TOKEN`) is required on any address that is not loopback, as for the API. The lock
file names the address and token, so a program opening the same file joins by itself.
`juggler --join HOST:PORT [--user NAME]` joins from elsewhere. The user name defaults to the login
name; it is shown to the others. `[Q-111]`

A joined program gets the station as the owner holds it, then works on it in memory like any
other: keys never wait on the network (rules 1–3).

- **Changes.** Each committed change set goes to the owner, which applies it in arrival order,
  saves it, and passes it on to everyone else. The status line says `saving` until the owner has
  it on disk, then `saved` (rule 10). Two people changing the same record: the last one saved
  wins.
- **Order.** The owner's order is everyone's order. A joined program applies the others' change
  sets as they arrive, then its own not yet taken by the owner on top, so every program ends
  with the owner's state. `[Q-112]`
- **Who is on.** The title shows `M` after the program's name, and the main menu lists
  each other user and the area they are in.

### Areas

Each top-level part of the program is one area kind:

| Kind | Areas |
|---|---|
| Edit | Library, Music policy, Clocks, Print the log, Station parameters |
| Schedule | Day scheduler, Manual scheduler, Unscheduler, Repeat hours |
| Read | Analysis, Not-scheduled report, Audit trail, Export |
| Exclusive | Import |

Entering an area is refused, with a message, when another user is in a conflicting
one:

- **Exclusive**: entering Import while anyone else is in any area.
- **Read**: entering a Read area while someone is in Import.
- **Deny**: entering a Schedule area while someone is in an Edit or Schedule area, or in
  Import.
- **Shared**: entering an Edit area while someone is in a Schedule area, or in Import.

Two Schedule areas also exclude each other: two scheduling sessions would move the same stacks.
A program decides at once from the latest list of who is where; the owner checks again, and if
two people entered conflicting areas at the same moment, the later one is sent back to the menu
with the message. `[Q-113]` Alone on a station, nothing is refused.

The manual scheduler's open day counts for the API's as-run refusal (Q-97) whoever holds it.

### Losing the owner

If the owner goes away, a joined program says so; change sets the owner had not saved, and every
later one, are written to a journal file on the joined computer, and `saved` then means on that
disk. The next `--join` to the same address sends the journal first and deletes it once the owner
has saved it all. On exit a joined program waits up to ten seconds for the owner, then journals
what is left. `[Q-114]`

### Fixtures

- **Areas:** with someone in the Library, entering the Day scheduler gives Deny; with someone in
  the Day scheduler, entering Music policy gives Shared and entering Analysis is allowed; with
  someone in Import, entering Analysis gives Read; entering Import with anyone in an area gives
  Exclusive; alone, everything is allowed.
- **Order:** A and B join; A changes a song's title, B the same song's tempo just after; every
  program ends with B's song (last saved wins), and a third change by A seen by B in the middle is
  applied in the owner's order.
- **Lock:** a second open of a station file is refused with the owner's address when shared.
- **Journal:** a joined program whose owner is gone saves an edit to its journal; joining again
  sends it and the owner has it.
- **Wire:** a station and every kind of change survive the trip unchanged.

### Exit

The section 22 fixtures pass; two people work on one station at once by keyboard: one adds a
song while the other sees it arrive, the second is refused the day scheduler while the first is
in the Library, and runs it once the first leaves; the keys of each are handled in order while
the other's changes arrive.

## 23. Gap audit after milestone 3

The remaining feature list, walked section by section against what milestones 0–3 built. Already out of scope and not listed again: cart labels, talent planner, print file
manager, printer fonts, installing and licensing, companion products.
Sizes are rough: S a few days, M a week, L two weeks or more.

### A. Scheduling behaviour (changes the logs)

| Gap | Size |
|---|---|
| Key/chord song field and the Perfect and Reasonable Harmony rules | M |
| Alternate category: a song scheduled from a second category in set dayparts, with its own pass order, packeting and dayparting | L |
| Clock category artists and artist tributes: a position asks the twofer scheduler for a named artist | S |
| Future moves: a song moves to another category or level on a set date | S |
| Custom recycle: a recycle policy and daypart regions while recycling | S |
| The daily roll of the log window and hour generation on startup (deferred in Q-55) | S |

### B. Library data and tools

| Gap | Size |
|---|---|
| Additional song information: additional artists, composers, publishers, arrangers, licence, label, record number, promoter, country | M |
| Chart information; research scores and browsing by them | M |
| Delete all songs of a category or a browse list | S |
| Edit an artist's name everywhere | S |
| Library parameters (ID and packet numbering, address and research labels); available ID numbers report | S |
| Custom field ordering on the song card | S |

### C. Manual scheduler

| Gap | Size |
|---|---|
| Q filter (mood, time, opener) on candidate windows | M |
| Flow graphs (mood, energy, tempo, type, era, pattern) | M |
| Criteria command (several fields at once) and a browse list as a candidate window | S |
| Post breaknotes, find a breaknote, view event information | S |
| Emergency log print; manual scheduler parameters | S |

### D. Analyses and policy tools

| Gap | Size |
|---|---|
| Rules analysis from the policy screens and the priority list | M |
| Energy and mood triplet and optimum analyses; standard dayparting analysis | M |
| Special artist analysis and play history; clock analysis | S |
| Day scheduler report options after a run (summary, title and artist analyses, composition, status) | S |

### E. Reports and printing

| Gap | Size |
|---|---|
| The reports subsystem: report format designer (items, mockup, punctuation, header, filter, sort and grouping) and the sixteen standard directories | L |
| Printing rules and policies, clocks, breaknotes and assignment grids to files | S |
| Performing-rights play reports (two US society formats) | S |

### F. Stations and data

| Gap | Size |
|---|---|
| Station picker: list, add (blank or copy), delete, archive and unarchive stations (deferred in Q-55) | M |
| Backup and restore | S |
| Housekeeping audits beyond `juggler verify`: category, special artist, theme index, artist and title clean-up, packet | M |
| Copy songs, clocks and repeat hours between stations | M |
| Security: user names, passwords and rights (deferred in Q-111) | M |

### Milestone 4: a station can run on it day to day (approved 2026-10-10)

What a real station hits first, in the order to build:

- **M4a, stations and safety:** station picker with add, copy, delete, archive; backup and
  restore; the daily roll and hour generation (F, A6).
- **M4b, scheduling gaps:** harmony and key/chord, clock category artists, future moves, custom
  recycle (A1, A3–A5).
- **M4c, alternate category** (A2), alone: it touches stacks, passes and the unscheduler.
- **M4d, reports:** the report designer and standard directories, then printing policies and
  clocks (E).

B, C and D follow as milestone 5, ordered by what the field test turns up.

## 24. Milestone 4a in detail: stations and safety

### The station list

Every station file this computer knows is listed in `$XDG_DATA_HOME/juggler/stations.toml`, in the
order the user sets. Each entry caches the call letters, slogan, when it was last used
and whether it is archived, so the list draws without opening any file. A station opened with
`--station PATH` is added to the list. `[Q-115]`

**When the list shows**: `juggler` with no `--station` opens straight into the only
station; with several, it starts on the list, its cursor on the top one. `juggler stations`
always starts on it, and Utilities → Stations returns to it from inside the program, closing the
station in use (its unsaved changes are saved first, off the input path).

**The list screen**: columns A (`*` archived), call letters, slogan, last used,
location. Enter opens; Alt-M moves an entry (Enter drops it); Insert adds: a blank station, a
copy of a listed one, or an existing file by path; Delete removes a station and its file after F2,
and asks once more if it has no backup from today; a file that is not a station file is deleted
without asking. F5 archives: the station is compacted into one compressed file and marked
`*`; opening an archived station asks to unarchive it first. A station open in
another JUGGLER cannot be deleted or archived; opening it joins it if it is shared.

New stations go in `$XDG_DATA_HOME/juggler/stations/`, named after the call letters typed.

Opening, copying, archiving and deleting run as jobs: the list stays usable and keys are never
held (rules 1–2).

### Startup

The first time a station is opened by its owner on a calendar day:

1. If it was last used more than eight days ago, or after today, a window says so. F2
   goes on and rolls; Esc goes on without rolling, so nothing is removed until the computer's
   date is right, and the window comes back at the next open. `[Q-118]`
2. **The roll**: hours dated before today less the days kept in the past are removed,
   with their audits, snapshots and kick and shuffle records. It is one change set, saved like any
   edit. Nothing is created ahead: hours are generated when first scheduled or opened.
   `[Q-118]`
3. The station records today as its last use.

A joined program does none of this: the owner has.

### Backup and restore

Main menu 9, Backup/restore; 8 is kept for Reports (milestone 4d) and says so until
then. `[Q-117]`

- **Back up now:** the station as saved, everything committed before the key included, compacted
  and compressed into `CALLS-YYYY-MM-DD-HHMM.juggler-backup` in the backup directory. The writer
  makes it in order with the edits, so no edit is half in. The newest five per station are kept.
- **Backup options:** the directory (default `$XDG_DATA_HOME/juggler/backups`) and how many to keep
  (1–99).
- **Restore:** lists the backups in the directory, newest first, with call letters and when each
  was taken. A backup from a newer program is refused ("Incompatible data"); one from an
  older schema says it will be converted and asks F2. Restoring replaces the station
  with the backup, and needs the station to itself: no one else may be joined. The
  replacement is made by the writer, and the program carries on with the restored station.

Station parameters show when the last backup was taken. `juggler backup [--to DIR]` and
`juggler restore FILE` do the same without a window.

### Fixtures

- **Roll:** days kept 28, today 2026-10-30: hours on 2026-10-01 are removed with their audits and
  snapshots; hours on 2026-10-02 stay; a second startup the same day removes nothing.
- **Gap:** last used 2026-10-20, today 2026-10-30: the startup warns; last used 2026-10-25 does not.
- **Backup and restore:** a station backed up, then changed, then restored equals the station as
  backed up; a backup taken right after an edit contains the edit.
- **Keep:** with keep 2, a third backup removes the oldest.
- **List:** add blank, copy, reorder, archive and unarchive, delete; the list file and the files
  on disk agree after each.

### Exit

The section 24 fixtures pass; one person adds a second station by keyboard, switches to it,
backs it up, changes it, restores it and finds it as it was, and archives the first; the
startup roll removes what fell out of the log window.

## 25. Milestone 4b in detail: scheduling gaps

### Key/chord and Harmony

A song may carry an opening and a closing key/chord: a root `C`, `C#`, `D`, `D#`, `E`,
`F`, `F#`, `G`, `G#`, `A`, `A#`, `B` (flats written as the sharp below) and `M` major or `m`
minor, as in `FM FM` or `C#m E M`. The song card, the CSV import (`key_chord`) and browse carry
it.

Two segue rules for priority lists, with no settings of their own: **Perfect
Harmony** and **Reasonable Harmony**. Each compares the previous song's closing key/chord with
the candidate's opening one, and the candidate's closing with the next song's opening, when
those songs are placed. A song without a key/chord skips the rule; an uncoded neighbour is not
tested. `[Q-119]`

- **Perfect:** the same key/chord, or its relative (a major and the minor three semitones below
  its root: C major and A minor).
- **Reasonable:** perfect, or a fifth apart in the same mode (C major and G or F major), or the
  same root in the other mode (C major and C minor).

Segue across stopsets gains Harmony, a switch like the others (default No: not applied across a
stopset).

### Future moves

Up to five future moves per song, on the song card (Alt-F): each a date and/or a number
of plays, and the category, level and packet to move to. Dates are not before today and are kept
in date order. Whichever comes first triggers a move. `[Q-120]`

- **Plays** count the song's plays in the log from the day the move was entered, so unscheduling
  takes plays back. The card shows the plays left.
- **When:** at startup, after the roll: a move is made when its date is on or before
  the first date not yet fully scheduled, or when its plays are used up. The song goes to the
  bottom of its new stack, as an edit on the song card does, and the move is removed; several
  due moves are made in turn. The startup message lists how many songs moved.

### Clock category artists

A clock position may be `&`, a category artist position: a song by the clock artist the position
names (its position rules' artist, F8). It is a music position, filled by the
twofer scheduler at the twofer pass from the twofer groups, with the twofer's rule handling: the
artist rules are dropped. Twofer positions after it repeat its artist, which makes an
artist tribute. A clock with a `&` position and no artist is not saved. `[Q-121]`

### Recycle: separation in and out of recycled hours

The two recycle settings that exist on the recycle screen now act: `[Q-122]`

- **During recycling, ignore minimum and maximum separation:** at a position in the recycle-into
  hours, for a recycled category's song, neither minimum separation nor the maximum separation
  override applies.
- **In non-recycle hours, ignore recycled music:** outside the into hours, a recycled category's
  plays in the into hours are not looked at by minimum or maximum separation.

A recycle policy is the policy grid's policy for the into hours, and daypart regions already shape the rotation rules there; neither needs more.

### Storage

Schema version 13: the song's key/chord and future moves.

### Fixtures

- **Harmony:** after a song closing in C major, an opening in C major or A minor passes Perfect;
  G major, F major and C minor fail Perfect and pass Reasonable; D major fails both; a song
  with no key/chord skips both.
- **Future moves:** a move dated before the first unscheduled date moves the song to the bottom
  of its new stack at startup; a move of 2 plays happens after two plays are in the log and not
  after one; unscheduling one play puts it back to waiting.
- **Category artist:** a `&` position naming X gets a song by X from the twofer groups though
  artist separation is unbreakable; a twofer after it repeats X.
- **Recycle:** a song played at 03:00 in recycled hours with minimum separation 1 day: at 16:00
  with "ignore recycled music" it passes, with "protect" it fails; at 04:00 inside the into hours
  with "ignore separation" it passes.

### Exit

The section 25 fixtures pass; all seven properties pass with key/chords, harmony rules, `&`
positions, future moves and both recycle settings in the generated stations; a version 12 station
file opens as version 13; one person codes key/chords and puts Perfect Harmony on a list, sets a
future move, builds an artist tribute clock and schedules a week, using the keyboard alone.

## 26. Milestone 4c in detail: alternate category

A song may have an **alternate assignment**: another category and level, and a daypart grid. Where the grid is marked, the song keeps its regular assignment; where it is blank,
it takes the alternate one. On the song card Alt-A sets it: the category, the level and the grid
number (F5 picks a grid); blank category removes it. The alternate may not be the song's own
category and level. `[Q-123]`

### Two stacks

The song stands in both stacks, its regular level's and its alternate level's. Each stack
holds the songs of its level and the songs whose alternate is that level. Giving a song an
alternate puts it at the bottom of the alternate stack; taking it away removes it; deleting the
song removes it from both.

- **Windows:** at a position, a level's window takes only the songs assigned to that level in that
  hour: its own songs whose alternate is not in force, and other levels' songs whose alternate
  (this level) is. A song not assigned here is passed over as if it were not in the stack: it does
  not count toward the search depth and it does not move. `[Q-124]`
- **Rules** judge the song as it is assigned in the position's hour: in its alternate hours with the
  alternate category and level, so that category's settings, list and search depth apply.
  Daypart restriction still follows the song's own grid in either assignment.
- **Placing** the song moves it back in both stacks, by its percentage back.
- **Packets:** a song with an alternate may not be in a packet, and a packeted song may not take an
  alternate. `[Q-125]`

The test bar, the candidate windows and the audit judge a song as it is assigned at the position.
Imports and the changers keep a song's alternate; a category change that would make the alternate
the song's own level removes it.

### Storage

Schema version 14: the alternate assignment in the song row.

### Fixtures

- **Windows:** song 5 of B1 has alternate A1 with a grid marking Monday 06–19: at Monday 10:00 an
  A1 position's window does not hold it and a B1 position's does; at Monday 21:00 the reverse.
- **Rules:** at 21:00 its minimum separation is A1's.
- **Both stacks:** placed at 21:00 from A1, song 5 is at the bottom of both A1 and B1.
- **Membership:** `verify` accepts a stack holding its alternate songs, and refuses a song missing
  from its alternate stack.

### Exit

The section 26 fixtures pass; all seven properties pass with alternate assignments in the generated
libraries; a version 13 station file opens as version 14; one person gives songs alternate
categories on the song card by keyboard, schedules a week, and finds each song scheduled only in
the assignment its grid gives for the hour.

## 27. Milestone 4d in detail: reports

### Report formats

A station holds up to 100 report formats, numbered 1–100. Each has:

- **Name**, up to 60 characters.
- **Items**: song data placed on up to five lines of 80 columns, each with a line, a column, a
  length (blank: the item's full length) and an optional sort number 1–9, each sort number used
  once. Items, by group: ID, title, artist (both artists, `A/B`), artist 1, artist 2, album,
  category, category name, level, packet, `CLP` (category, level, packet), runtime, intros 1–3,
  ending, energy, mood, tempo, texture, BPM, sound codes, roles, artist groups, opener, era,
  type, pattern, media, key/chord, content, address, percentage back, daypart grid and its name,
  date added, last edited; ALTERNATE: category, level, grid, grid name; THEMES: the song's themes;
  NOTES: how many song notes, and note 1–5 numbers; FUTURE MOVES: how many, and move 1–5 date,
  plays and C/L/P; PACKET: target and current plays; HISTORY: total plays, and the date and time
  of the last five plays. `[Q-127]`
- **Punctuation**: characters at fixed places (F7), as in log formats.
- **Header**: nine lines of text with variables `@M` `@D` `@Y` (the date the report is made),
  `@PP` (page), `@KKKKKKK` (call letters), `@SSS…` (slogan); a shorter variable prints fewer
  characters.
- **Filter**: a browse request (match operators as in browse); Ctrl-G takes a saved one.
- **Categories/levels**: a saved Y/N per category and level, used by the `!` input.
- **Parameters**: lines per page (default 62), lines between songs, lines after the header, page
  on sort order, suppress song if sort item blank, group under sort order, lines between groups,
  ascending or descending.

Fonts are not kept: every item prints one character per column. `[Q-126]`

### Making a report

Main menu 8, Reports, lists the 100 formats. On a row's Input: a category code,
`!` (the format's categories/levels), `*` (all songs), F3 a typed list of song IDs, Alt-G a saved
browse list; F5 offers these. `#` marks a format with a filter. F9 makes every report with an
input, then View (on screen) or File (a text file in `reports/` beside the station). F4 edits a
format (format, header, filter, categories/levels, parameters/name); Alt-C copies a format onto
another row; F6 deletes one after F2.

The songs: the input's (a category input includes songs whose alternate is that category), then the filter; a category input or `!` overrides the filter's category and level
rows. Each song is one row, except that an item with several values that is sort 1 gives one row
per value: artist (each artist first in turn), sound codes, artist groups, themes.
Rows whose suppress item is blank are dropped. Rows sort by the sort items in order, numbers
as numbers and text without case, ascending or descending.

Layout: the header at the top of each page, then the rows. A line all of whose
items are empty is not printed. With page on sort order k, a change of item k starts a new page
and ends the group with `Sub Total: n`. With group under sort order k, line 1 prints only when
item k changes, and lines 2–5 print for every song; lines between groups separate them. The
report ends with `Grand Total: n`.

### The standard formats

New stations and stations opened from schema 14 get the standard formats:
Directory by Category; by Category Packeting; by Category/Alternate Category; by Artists (brief);
by Artists (detailed); by Artist Group; by Title; by Album Title; by ID; by Sound Code; by Mood;
by Dayparting; by Run Time; by Total Plays. The Category Change Report and the Playlist need
category history and chart information, which the library does not keep yet (section 23, B).
`[Q-128]`

### Printing setup

Utilities → Print setup writes text files, like reports: the rules
and priority lists of the assigned, chosen or all policies; the assigned, chosen or all clocks
with their positions and position rules; the breaknotes; the clock assignment grids and their
rotation. `[Q-129]`

### Storage

Schema version 15: a report format table, one text body per number.

### Fixtures

- **Sort and totals:** Directory by Category over three levels: each level on a new page, in
  category, level, packet, artist and title order, with `Sub Total` per level and `Grand Total`.
- **Grouping:** Directory by Artists (brief): a duet's song appears under both artists; each
  artist's name prints once.
- **Suppress:** Directory by Sound Code leaves out songs with no sound code and lists a two-code
  song under both codes.
- **Empty lines:** a format whose line 2 holds only future-move items prints line 2 only for songs
  with a future move.
- **Inputs:** a category input lists a song whose alternate is that category; `!` uses the saved
  levels; a browse list input lists exactly its songs.
- **Header:** `@M/@D/@Y` and `@PP` fill in; `@KKK` prints three characters.
- **Text form:** every standard format survives encode and parse unchanged.

### Exit

The section 27 fixtures pass; a version 14 station file opens as version 15 with the standard
formats; one person makes a Directory by Title for one category and a Directory by Artists for
all songs, edits a copy of a format (a new item, a filter, a new name), files the reports, and
prints the station's clocks and rules to files, using the keyboard alone.

## 28. Milestone 5: library, manual scheduler and analyses

Groups B, C and D of section 23, ordered by what the field test turned up. The first field
test (an example chart playlist, 2026-10-11) could not be imported: real song lists do not use
our column names, and lack IDs, categories and runtimes. So import comes first.

- **M5a, library import and data:** import with a column mapping; additional song information;
  delete songs by list, category or browse list; library parameters and the available ID
  numbers report (B1, B3, B5; B4, artist rename, was built in milestone 2).
- **M5b, chart and research:** chart information, research scores and labels, category history,
  then the Category Change Report and the Playlist (Q-128); custom field ordering (B2, B6).
- **M5c, manual scheduler:** the group C items.
- **M5d, analyses:** the group D items.

### M5a: import with a column mapping

Utilities → Import/export → Import, songs, F2 reads the file's header. When every column is a song column and
the required ones are there, the import runs as before. Otherwise the **column mapping** screen
opens. It has one row per file column: the column's name, the value in the first row, and **Use
as**: a song field (F5 lists them) or blank to ignore the column. A column whose name is a song
column, or a known alias, starts mapped: `artist` → artist 1, `year` → era, `label` → label,
`length`/`duration`/`time` → runtime, `composer` → composers, `publisher` → publishers.
`[Q-131]`

Below the rows, the **defaults** fill what no column gives:

- **Category** and **level** (default 1) for new songs.
- **Runtime** for new songs (blank: none given, and a row without a runtime is rejected).
- **First ID**: new songs get the next unused number from here, in file order. Numbers-only
  IDs only; with alphanumeric IDs an `id` column is required.
- **Featured artists**: yes splits `F/`, `feat.`, `ft.` from artist 1 or the title into
  artist 2 (`TITLE F/ARTIST` keeps `TITLE`).

A row with no ID matches an existing song by title and artist 1, ignoring case. A matched song
changes only in the mapped fields; a new song gets the defaults. F2 imports; the mapping is
kept, by column names, for the next file with the same header. `[Q-131]`

The plain import keeps what a file has no column for: updating songs from a file without a
`mood` column leaves their moods as they were. `[Q-132]`

Headless: `juggler import songs FILE --map "ARTIST=artist1,YEAR=era,PLAYS=" --category B
--level 1 --runtime 3:30 --first-id 1001 --featured`.

### M5a: additional song information

Songs gain nine fields: additional artists, composers, publishers, arrangers
(60 characters each), licence (20), label (30), record number (20), promoter (30), country (20).
`[Q-133]` F6 on the song card opens them in an Additional information window (content
and address stay on the card itself). They are CSV columns, browse items, report items and log format song items;
the conditional changer changes them. No rule reads them. They join the end of each item list, so items already
there keep their places (rule 5).

### M5a: deleting songs

Library → Delete songs: a list of up to 50 song IDs, each
shown with category, level, packet, title, artist and last play. F6 adds every song of a
category or a category/level; Alt-G adds a browse list's songs and deletes the list too. F2,
then F2 to confirm, deletes them all: each song is unscheduled from every log, leaves its
stacks and packets, and is gone. Songs scheduled after today are named in the confirmation.

### M5a: library parameters

Library → Library management utilities → Library parameters: song ID type and the
diggable packet limit (the same settings station parameters shows), and the address field's label,
shown on the card, in browse and in reports. IDs stay upper case; ID punctuation is not kept.
`[Q-134]` Library management utilities → Available ID numbers: with numbers-only IDs, a report of
the unused ranges between the lowest and the highest ID, then "above N".

The library utilities are Library 9, **Library management utilities**, and Delete songs is
Library 5. `[Q-135]`

### Storage

Schema version 16: the nine additional fields as song columns; import mappings as settings.

### Fixtures

- **Mapping:** the example playlist's header (`ARTIST,TITLE,LABEL,YEAR,PLAYS`) maps artist,
  title, label and era by alias and leaves PLAYS blank; with category B, runtime 3:30, first ID
  1001 and featured artists on, `SIDE TO SIDE F/NICKI MINAJ` imports as title `SIDE TO SIDE`,
  artist 2 `NICKI MINAJ`, ID 1001 upwards in file order.
- **Re-import:** the same file again changes nothing; with a changed label column, only labels
  change and the songs keep their category, IDs and stack places.
- **Keeps the rest:** a plain CSV without a `mood` column leaves existing moods.
- **Additional fields:** survive the card, CSV round trip, browse and a report item.
- **Delete:** deleting category C's songs unschedules them, empties C's stacks and leaves the
  category; a browse list's songs go with the list.
- **Available IDs:** IDs 1–3, 7, 10 report `4–6`, `8–9`, `above 10`.

### Exit

The fixtures pass; a version 15 file opens as version 16; one person imports the example
playlist through the mapping screen into a station with categories, gives a song a label and
composer on the card, deletes a category's songs, and reads the available ID numbers, using the
keyboard alone.

## 29. Milestone 5b in detail: chart, research and category history

### Chart information

Alt-C on the song card opens Chart information: this week and last week (chart
positions 1–99), weeks on, weeks at peak, peak position (1–99), peak month (1–12), peak year
(four digits), year-end rank (1–250), chart note (5 characters, such as `Add` or `Drop`),
rotation (6 characters, such as `Power`) and chart debut date. All are optional. They are CSV
columns, browse items and report items. `[Q-136]`

### Research

Alt-R on the song card opens Research: four rows, each a date and four scores, a test
again date and a note (60 characters). A score is a number from .5 to 100, kept to the nearest
half point: `89.3` is kept as `89.5`, anything above 100 as 100. The four row labels and four
column labels are library parameters, default `Research 1`–`4` and `Score 1`–`4`.
Browse has an item per cell, `Research score RC` with R the row and C the column,
plus the test again date and the note; reports have the test again date and the note.
`[Q-137]`

### Category history

Each song keeps the date it entered its current category, level and packet, and up to four
earlier assignments, each with its entry date and the plays it had there. Any
change that moves a song (the card, an import, either changer, a future move, a deletion of
its stack place) records the move on the day it is made. A new song enters on its date added.
Plays are counted from the log the station keeps: the plays of the song from its entry date
on, frozen when it moves. `[Q-138]` Report items: entered date, the current assignment's plays,
and for previous assignments 1–4 their C/L/P, entry date and plays. The song card's History
window (F7) shows the assignments above the play map.

### Two more standard formats

- **Category Change Report**: by category, level, artist and title, a page per
  category with sub totals; the song on line 1 with its current C/L/P, entry date and plays;
  lines 2–5 the previous assignments.
- **Playlist**: songs with a This Week position, by This Week: this week, last week,
  title, artists, label. The header names the call letters, `Playlist` and the date.

New stations get sixteen standard formats. A station opened from schema 16 gets the two new
ones on the first free rows from 15 up. `[Q-128]`

### Custom field order

Library → Library management utilities → Custom field ordering: up to nine named orders of song card fields.
In an order, Insert adds the field under the cursor and Delete removes it; the order is the
order fields were added. F5 makes an order the standard one; Enter uses it until the program
closes. On the card, Tab and Shift-Tab visit only the order's fields, in its order; the arrow
keys still reach every field. The built-in order `All fields` cannot be changed or deleted.
`[Q-139]`

### Storage

Schema version 17: song columns for chart information, research, the entry date and the
category history; research labels and field orders as settings.

### Fixtures

- **Chart:** a song's chart fields survive the card, CSV, browse (`this week <11`) and a report
  item.
- **Research:** `89.3` reads back as `89.5`, `7478` as `100`, `0.2` as `.5`; browse
  `Research score 21 >70` finds the songs whose row 2, column 1 score is above 70.
- **History:** a song in A1 since day 1, played three times, moved to B1 on day 5 by the card:
  entered day 5, previous `A1` entered day 1 with 3 plays; moves by import and by the
  changer record the same way; a sixth assignment pushes out the oldest.
- **Category Change Report:** the song above prints `B1` with its entry date, then `A1` and
  its 3 plays on the line below.
- **Playlist:** three songs with This Week 2, 1 and blank print 1 then 2, and the blank one is
  left out.
- **Field order:** an order of title, artist 1, category: Tab from title visits artist 1, then
  category, then title again.

### Exit

The fixtures pass; a version 16 file opens as version 17 with sixteen standard formats; one
person enters chart positions and a research score on the card, moves a song to another
category, prints the Playlist and the Category Change Report, and works through the card with
a custom field order, using the keyboard alone.

## 30. Milestone 5c in detail: manual scheduler tools

All of these work on the position under the cursor and open the usual candidate window: most
rested first, the test bar live, Enter places, Esc restores.

### Criteria (C)

C opens the Criteria form: ID, category, level, packet, title, artist. Fill one
field, or a category and a level, and press Enter or F2; the first filled field decides. ID and
title take `*` wildcards (`*RAIN*`); the packet field takes a number or `*` for every packeted
song; F5 in the artist field lists the artists. A title or artist search looks only at the
categories and levels the parameters name, when they name any. The old C (one text matched
against ID, title and artist) becomes the title and artist fields. `[Q-140]`

### Browse lists and the Q filter

Alt-G takes a saved browse list as the candidate window.

Q filters songs by one characteristic: mood, tempo, sound code, runtime, type,
role, opener, artist group. Q opens the list of characteristics, unless the parameters name one;
then the values found in the songs being filtered. Runtime offers 2:45 or less, 2:30–3:45,
3:30–4:45, 4:30 or more, and specific times (from and to, m:ss). Opener takes every song with
an opener code. The songs filtered are the position's category and level (default), its
category, its level, or all songs (those the parameters name, when they name any).

### Non-diggable packets

In the K, S and category criteria windows, a non-diggable packet shows only its most rested song. D shows every song of such packets until the day is left; a parameter makes that the
default.

### F5 find options and breaknotes

F5 lists the find commands for the line: on a music position K, N, S, C, Q,
Alt-G, T and 2, each chosen by Enter or its letter; on a breaknote, the breaknote list. B lists
the breaknotes by text; on a breaknote line the chosen one replaces it, elsewhere it is
inserted above. Enter on a breaknote shows it, read only. `[Q-141]`

### Flow graphs

G (also Alt-F8) switches the data column between the column sets and the flow graphs.
In graph mode F8 cycles and Alt-1…Alt-6 choose: mood, energy, tempo, type, era,
pattern. A bar's length grows with the value and the value follows it: mood and energy 1–5, tempo
by the nine-step scale (SS shortest, FF longest), type, era and pattern by the code's place
among the codes the library uses, in sorted order. `[Q-142]`

### Emergency log (F9)

F9 makes the day's emergency log: every hour, songs and breaknotes, each hour
headed by the call letters, slogan, weekday, date and hour, each line as the screen shows it in
the current column set or graph. View shows it; File writes it as text.

### Parameters (P)

P opens the manual scheduler parameters: content at start (music, music and
breaknotes, breaknotes), column sets or graphs at start, the column set and graph at start, the
four-hour format at start, what F7 shows (song, title, artist, album, artist group, a browse
list), what Q does (the list or one characteristic), where Q looks, whether K windows show
whole non-diggable packets, the categories and levels criteria searches look at (none: all),
and whether T and 2 leave out levels the policy's twofer/theme settings exclude. F2 saves them;
Esc uses them until the screen closes. `[Q-143]`

### Fixtures

- **Criteria:** `*RAIN*` in title finds the songs with RAIN in the title; category G with
  level 1 finds G1 only; packet `*` finds packeted songs; with specific levels set to A1 only, an
  artist search leaves out songs elsewhere.
- **Q:** mood 4 lists only mood 4 songs of the position's level; runtime 2:30–3:45 includes 2:30
  and 3:45; with the source set to all songs, songs from other levels come too.
- **Packets:** a level with a non-diggable packet of three songs shows one of them in K; after D,
  all three.
- **Graphs:** mood 1 draws a shorter bar than mood 5; tempo SS shorter than FF; the era graph
  orders `1960` before `1980`.
- **Emergency log:** a day with two hours prints two headed hours with every song and breaknote.
- **Breaknotes:** B on a breaknote line replaces it; elsewhere it inserts.

### Exit

The fixtures pass; one person schedules a position with the criteria command, another with a Q
filter, swaps a breaknote, switches to the mood graph, saves parameters that start the scheduler
in the graph, and files the emergency log, using the keyboard alone.

## 31. Milestone 5d in detail: analyses and policy tools

### Rules analysis (F6)

F6 on every rule screen opens the analysis that fits the rule: the library statistics
for the characteristic the rule reads (type, era, media and the code tables included), the
projected turnovers for rotation rules, the priority list and the region screens.

### Triplets and optimum (F9 on Energy and Mood)

F9 on the energy or mood screen (normal or preferred) makes two analyses for the policy's
settings. **Triplet sequences:** every run of three values 1–5 whose sum lies
from the minimum to the maximum, whose steps up and down stay within the limits, and that holds
no value more times in a row than its limit allows; numbered, with each sum. **Optimum:** how
often each value appears in those triplets, and as a percentage of all values (whole percent,
rounded down), with a bar chart.
View or File. `[Q-144]`

### Standard dayparting directory (F9)

F9 on the daypart grids screen makes the Directory by Dayparting for all songs, as
the standard report format does.

### Special artists

On a special artist row, F6 shows the artist's category/level distribution and Alt-F7 the last
five plays: date, time, the turnover to the next play in days, hours and minutes,
the daypart and region, and the average turnover. Plays come from the log the station keeps.

### Clock analysis (F4)

F4 in the clock editor shows the clock's analysis: music, breaknote and stopset
positions and the total; artist, floating, theme, timing and twofer positions; and each
category's positions by level.

### Day scheduler report options (F9)

F9 on the day scheduler sets what a run makes when it ends, each kept as a station
setting: open the manual scheduler after the run, on the first position that broke an
unbreakable rule or is empty; and file the schedule summary, the work sheet, the log, the title
analysis, the artist analysis, the titles by artist analysis and the schedule composition, each
as text in `reports/` beside the station. `[Q-145]` The audit trail's F6 makes the schedule
summary for the dates it shows.

**Schedule summary**: for each date, each pass and each category scheduled on it, the
songs rejected by each rule, the total, the unscheduled positions, the positions placed without
dropping a rule, and the songs scheduled by level. A tested song counts once, under the highest
rule on its list that rejected it. `[Q-146]`

### Fixtures

- **Energy triplets:** minimum 7, maximum 13, step down 2, step up 3, at most 1, 1, 2, 2, 1 in a
  row for values 1–5: 57
  triplets, value counts 16 29 51 49 26, optimum 9% 16% 29% 28% 15%.
- **Mood triplets:** minimum 9, maximum 12, step down 2, step up 4, in a row 1, 1, 1, 2, 2: 37
  triplets, counts 8 18 27
  33 25, optimum 7% 16% 24% 29% 22%.
- **In a row:** with value 4 limited to one in a row, no triplet holds 4 4.
- **Schedule summary:** a pass where two tested songs fail artist separation first and one
  fails mood first reports 2 and 1, total 3.
- **Clock analysis:** a clock of A1, A2, A1, a breaknote, a floating position and a twofer reports
  music 5, events 1, total 6, floating 1, twofers 1, and A with 2 at level 1 and 1 at level 2.
- **Special artist history:** three plays a day apart show turnovers of 1 day and an average
  of 1 day.

### Exit

The fixtures pass; one person views the energy triplets and optimum, opens the clock analysis,
sets the day scheduler to file the schedule summary and title analysis, runs it and finds both
files, and views a special artist's play history, using the keyboard alone.

## 32. The play export, and what is left of section 23

### Play export

Utilities → Import/export → Export, Export set to `plays (CSV)`, writes one CSV file for the date range:
`plays-CALL-FROM-TO.csv`, one row per song played, in air order. Columns: date, air time, song
ID, title, artist 1, artist 2, additional artists, composers, publishers, arrangers, licence,
label, record number, country, runtime, category, level. Headless: `juggler export plays --from
DATE --to DATE [--out DIR]`. This replaces printed performing-rights reports: the society's own upload or spreadsheet takes the CSV. `[Q-147]`

Fixture: a day of two songs and a breaknote exports two rows with the songs' rights fields;
a title with a comma is quoted.

### Left out

Database housekeeping audits that repair damaged files are not built: a station is one
transactional file and `juggler verify` checks its invariants. `[Q-148]`

Still open from section 23: copying songs, clocks and repeat hours between stations, and user
names, passwords and rights (Q-111).

## 33. Milestone 6a in detail: working across stations

Utilities 7, **Other stations**, works with another station on the station list:
copy songs, copy clocks, and simulcast or repeat schedules. Each one copies **to** the other
station or **from** it. The other station's file is opened in a job, changed or read, and
closed; if someone has it open, the copy is refused with their name (section 24). `[Q-149]`

### Copy songs

The songs are listed as on Delete songs: typed IDs, F6 a category or category/level, Alt-G a
browse list. Each row shows the song (ID, category/level/packet, title, artist) and, at the right,
a Copy into column: the ID, category, level and packet the song takes in the target,
filled from the song and changed by typing over them; Tab and the arrows reach them, Enter goes to
the next row's ID. When the ID is
already taken in the target: don't copy (default), overwrite, or take the next free number
(numbers-only IDs). A copied song keeps its data, additional information and chart and research
fields; notes, themes, future moves and its alternate are left behind, and a daypart grid the
target lacks is dropped. A new song enters the top of its stack in the target, as an import
does. A category the target lacks refuses that song. The report lists each song copied or why
not. `[Q-150]`

### Copy clocks

Pick clocks from a list (Enter tags, Delete untags). A clock whose categories the target lacks
is refused; breaknotes it names that the target lacks are copied with it. A clock code already
in the target is skipped unless overwrite is chosen.

### Simulcast and repeat

**Simulcast** copies the same dates and hours: a date range and a 7×24 grid of the hours to
copy. **Repeat** copies up to eight periods, each a source range and a target start, as
Utilities → Repeat hours does within one station. Options: copy breaknotes, update stacks,
and levels to leave out. In each hour, the source songs, in order, go into the target hour's
first empty music positions when the target has a song with the same ID; with breaknotes on,
the source hour's n-th breaknote replaces the target hour's n-th breaknote when the target has
that number. Target hours are generated from their clocks when needed. Songs the target lacks
are listed as unmatched. No rules are tested. `[Q-151]`

Repeat hours within one station keeps working as before, now on the same code.

### Fixtures

- **Copy songs:** to a target with categories A and B: a song in A copies; one in C is refused;
  an ID taken in the target is skipped, overwritten or renumbered as chosen; notes and the
  alternate stay behind.
- **Copy clocks:** a clock naming breaknote 4 copies it too; one naming a missing category is
  refused.
- **Simulcast:** source hour 9 holds songs 1, 2, 3; the target has 1 and 3 and three empty
  music positions: 1 and 3 fill the first two, 2 is unmatched; hour 10, not in the grid, stays
  empty.
- **Repeat across:** a period 9–10 to 21 fills target hours 21 and 22.

### Exit

The fixtures pass; with two stations on the list, one person copies a category's songs to the
other, copies a clock, and simulcasts a morning into it, then opens it and finds the songs,
the clock and the schedule, using the keyboard alone.

## 34. Milestone 6b in detail: users and rights on a shared station

Security protects a shared station (section 22) from the people who join it over the network.
Opening a station file on this computer is protected by the file's permissions, as any document
is; the program does not ask for a password to open its own file. `[Q-152]`

### Users

Utilities 8, **Users**: a list of user names, each with a password and rights. Insert
adds a user (name, then the password twice); Enter changes the rights; F5 sets a new password;
Delete removes a user (F2 confirms). Names are matched without regard to case. A password is
kept only as a salted hash (Argon2id) in the station file; the hash is computed in a job.

Rights, each yes or no: **library** (songs, imports, notes, themes, browse lists), **policy**
(categories, rules, priorities, policies, clocks, breaknotes, grids, dayparts), **schedule**
(the schedulers, the manual scheduler, repeat and simulcast into this station), and
**supervisor** (users, station identity). Everyone may view, analyse, make reports and change
their own report formats and settings. There must be at least one supervisor. `[Q-153]`

### Joining

With no users, joining works as before (the share token, Q-111). With users, a program joining
gives a name and a password instead: `--join HOST:PORT --user NAME`, then a Join screen asks for
the password when the owner wants one. A wrong name or password is refused after the same
pause either way. The owner itself has every right.

A joined program checks its rights before it commits a change and says which right is missing
(the change is not made). The owner checks every change set again against the user's current
rights; a set that breaks them disconnects that program. Password hashes are never sent to
joined programs. `[Q-154]`

### Storage

Schema version 18: a user table (name, hash, rights).

### Fixtures

- **Rights:** a song change needs library; a clock change policy; an hour schedule; a user change
  supervisor; a setting none. A set mixing two needs both.
- **Passwords:** a hash verifies its password and no other; the same password hashes differently
  twice.
- **Joining:** with users, a wrong password is refused; the right one joins with the user's
  rights; a joined user without policy gets "You need the policy right" on saving a clock, and
  nothing changes on either side.
- **No hashes out:** the station a joined program receives has no password hashes.

### Exit

The fixtures pass; one person adds two users (a supervisor and a scheduler without policy),
shares the station, and the scheduler joins with a password, schedules a day, and is refused a
clock change, using the keyboard alone (the join itself scripted).
