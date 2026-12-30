
# Decisions and open questions

Every behaviour the spec marks `[Q-xx]` is settled here, either as a decided entry or as a
working default (marked "our call" or "default") until it is decided.

## Choosing a song

### Q-01 First passing song, or best song?
Walk the stack from the top, at most search-depth songs. The first song that breaks no active rule
is scheduled. No scoring. "Best song" means the winner of the rule-dropping loop.
Depth as a percentage is of the level's song count: 20% of 20 songs is 4 songs to choose from.

### Q-02 Rule dropping
When every song in the window fails, drop the least important rule among the failures and every
rule below it, then retest. A song whose recorded failure is still in force is not retested; a
song that failed an unbreakable rule is never retested. Ties go to stack order, which means the
most-rested song: the one not scheduled most recently.
The closed form in the spec (the song whose most important failure ranks lowest; ties to stack
order) gives the same winner.

### Q-03 Categories sharing a pass number
One walk through the range in clock order; each position is filled from whichever of the pass's
categories the clock asks for there. The point is that artist separation, preferred artist
separation and artist group separation then spread artists evenly across those categories.

### Q-04 Dayparted songs and the search window
A dayparted song stays protected even when Daypart Restriction is dropped: it never comes back
into the search window in a restricted hour, so in those hours the category simply has that many
fewer songs in rotation. The window is not rebuilt.

### Q-05 Search depth percentage
Depth = percentage × the level's song count, rounded to the nearest whole song (25% of 45 = 11).
0% means the level sees no songs and its positions stay unscheduled. Typical depth is about 30%;
kicked categories use depth 1. Exactly .5 rounds up (our call).

### Q-06 A clock position with a blank level
A blank level means level 1. Example of use: gold level 1 most important, level 2 less often,
level 3 spice. Milestone 2a: a blank level follows the category's level proportions, and with
none set a category counts as 100% level 1, so a blank level still means level 1 by default.
How the level is picked is Q-56.

### Q-07 Which time does a rule compare?
A position's air time is the top of the hour plus the runtimes of everything before it in the
hour, breaknotes included. Empty music positions count as the average runtime of their requested
category/level. If the station setting "Adjust timing to exact time" is on, the running air time
snaps to each clock exact-time marker, earlier or later, and time-based rules use the snapped
time. Hard markers that add or drop songs: yes, JUGGLER adds and drops the songs itself rather
than only flagging Add and Drop for the playout system. Clocks have no exact-time markers
yet, so this is planned for milestone 2 with the timing work.

### Q-08 Do rules look forward?
Yes. Energy and Mood test two songs before and two after; BPM checks both neighbours; rotation
rules read the song's play history, which includes plays already scheduled after the position;
artist checks look at both the previous and next appearance.

### Q-09 Partly filled hours
A run fills every empty position for the categories in its passes and never touches a placed
song. Already generated hours keep their clock. Typical setup: pass 1 kick categories, then
hard-to-schedule high-rotation categories, last the large categories with 10–20 songs visible.

## Stack order

### Q-10 Where a scheduled song goes
To the very bottom of its stack, at once. Passed-over songs keep their places. Milestone 2
exceptions: percentage back, packets, alternate categories, dayparted-song handling, recycle.

### Q-11 Where a new song enters
At the top of its stack, so it plays soon; the user shuffles new songs in later. Several new songs
keep their file order at the top. A song whose category or level changes still goes to the bottom
of its new stack. The reorder screen's "no last play" spread stays available.

### Q-12 Manual edits and stack order
A hand-placed song goes to the bottom of its stack as if scheduled. A removed song stays where it
is. Moves and swaps do not touch the stack.

### Q-13 Unscheduling
Restore stacks from the snapshot taken before the day was first scheduled. Hand-placed songs in
the range are removed too. The unscheduler un-generates fully unscheduled hours, so a re-run uses
the clocks assigned now; same clocks and same seed give the identical log. The "audits"
option (rebuild history, then re-sort stacks most-rested) stays available as a separate command,
because re-sorting wipes kicks and shuffles.

### Q-14 Kick drift
Kick counts are the user's design. They are planned on a seven-day cycle against a fixed
category size and fixed clock requests; that is what the kick grid is for.

## Kick and shuffle

### Q-15 When a kick fires
Inside the category's own pass, at the start of the kick hour, before its first position in that
hour. A kick does not fire in an hour with no request for its category.

### Q-16 Kick after unschedule and re-run (our call)
Unscheduling restores the pre-kick stack and clears the kick record, so a re-run applies it
again exactly once.

### Q-17 Kick and levels
The kick applies to the level requested by the first position in the kick hour's clock that asks
for the category. Other levels are never kicked.

### Q-18 Shuffle
A scheduled shuffle randomizes the top 75% of the stack; the bottom 25% stays put. It is set for
one category and level, such as A1 or A2, and shuffles only that level. The reorder
screen's manual shuffle takes any percentage, default 75. Seeded for reproducibility (our call).

### Q-19 Once-only shuffle
It has a time but no date. It fires when a run reaches that time and is cleared only after it
fires.

## Neighbours, time and boundaries

### Q-20 The previous song
Segue rules look past breaknotes to the song on the other side. Across a breaknote flagged as a
stopset, only the segue rules set to Yes in the "segue across stopsets" window apply; that window
affects only the in-a-row part of sound code and role and the back-to-back part of media.
For Energy and Mood an empty neighbour is treated as still to be filled (see Q-28). For other
segue rules an empty neighbour is not tested; it is checked when it gets filled (our call).

### Q-21 Hour and day boundaries
Segue rules, in-a-row counts and position counts carry across the top of the hour and across
midnight. Only a stopset suspends segue rules.

### Q-22 Measuring a separation gap
Artist, title, album, artist group and special artist separation: end of the earlier song to the
start of the later one. Back-to-back songs by one artist have a gap of 0:00. Yesterday, prior-day
and play window rules work on play times as windows around each play, not end-to-start.

### Q-23 Boundary case
A gap exactly equal to the setting passes. The smallest artist separation is 1 minute; blank or
0 means off.

## Individual rules

### Q-24 Daypart rotation
Count back from the song's last play in the current daypart; since then it must have played in N
different other dayparts. Plays already scheduled after the position count, because the rule
reads the song's play history.

### Q-25 Hour rotation
An hour is its number within that day's daypart: the daypart's first hour is 1, restarting each
day. Only plays within the same daypart count.

### Q-26 Title separation across categories
The rule can be hard (unbreakable) or soft (breakable); that is set by where it sits on the
priority list, which already works. Across categories the lower of the two settings applies
(our call, as for artists).

### Q-27 Two-artist songs
A two-artist song is protected against any song by either artist or both. "Additional artists"
take no part in rules.

### Q-28 Energy with empty neighbours
The rule looks ahead: with empty positions in the five-song window, a candidate passes only if
some energy values for those empty positions would keep every triple valid. A candidate without
an energy code skips the rule. An uncoded neighbour is not used either: it ends the window on its
side, since a song with no code takes no part in the rule.
Limit found by the property tests: look-ahead is checked around each fill, so a later fill can
leave an empty neighbour with no legal energy. That position then stays unscheduled; no song on
air fails the rule.

### Q-29 Sound code
Hourly maximum counts per clock hour. Each of a song's codes counts toward its own limit.
Protection from another code is one-way: a row on H listing R protects H from R, not R from H.
Protections can be hard or soft by their place on the priority list, and the scheduler tries to
give the user the protections chosen. Direction in time (our call): both sides.

## Keyboard and product

### Q-30 Keys Ubuntu takes
The full key inventory is in `KEYS.md`. Clashes: Alt-F2 (auto-save toggle), Alt-F4
(next violation), Alt-F6, Alt-F7 (delete history), Alt-F8 (formats/graphs; copy rule), Alt-F10
(clear field) are taken by GNOME. Because JUGGLER runs in its own window rather than a
terminal, F1, F10, Ctrl-M, Ctrl-J and Ctrl-S all arrive normally. `V` is unused by the classic
profile's manual scheduler, so it is free as the next-violation alternate.
Decided: alternates for the GNOME keys, plus an optional "use classic keys" setting that asks
GNOME to pass its shortcuts through while the app has focus, if the windowing crate supports it.
Decided 2026-10-14: keep the alternates in `KEYS.md` as shipped: V, Ctrl-A, Ctrl-D
(with confirm), Ctrl-F and Ctrl-U. Alt-F6 has no classic binding, so it needs none.

**Measured in milestone 0** (2026-10-08, `juggler doctor` with every key pressed through the
compositor; Ubuntu 26.04 on aarch64 in a VMware guest; GNOME Shell 50.1). The doctor probes all 91
keys of the classic profile plus the rest of the `KEYS.md` inventory.

| Mode | Arrived | Did not arrive |
|---|---|---|
| GNOME Wayland, full screen | 84 of 91 | Alt-F2, Alt-F4, Alt-F6, Alt-F7, Alt-F8, Alt-F10, Shift-PrtSc |
| GNOME, XWayland (GNOME 50 has no X11 session) | 84 of 91 | the same seven |
| GNOME Wayland, `--classic-keys` (shortcuts-inhibit) | all seven GNOME keys arrive | the first 2–3 seconds of typing after start |
| Kiosk session under cage 0.2.1 | 91 of 91 | none |

- F1, F10, Ctrl-M, Ctrl-J, Ctrl-S arrive as themselves in every mode. Ctrl-M is `m` with Ctrl,
  never Enter, so bindings must be matched on the key, not on the text it types (`"\r"`).
- Without inhibit, Alt-F4 never arrives as a key: GNOME sends a close request instead. Alt-F2 and
  Alt-Space open GNOME dialogs that take focus, so the next keys go there. Shift-PrtSc saves a
  screenshot.
- With inhibit, every key arrives. But GNOME withholds keyboard focus for about two seconds,
  and keys typed in that gap are lost. The spike saw the gap from launch; the doctor saw it start
  at the first key press after the request. That breaks rule 1, so `--classic-keys` stays opt-in
  and its help says so.
- Under cage nothing is taken, Ctrl-Alt-F1…F12 included (no `-s`). Esc on the main menu ends the
  app, and with it the session.

Shipped in milestone 0: the classic profile binds every GNOME-taken key to its classic key plus the
`KEYS.md` alternate (V, Ctrl-A, Ctrl-D, Ctrl-F, Ctrl-U); `--classic-keys` requests inhibit;
`packaging/kiosk/` holds the cage session. Checked 2026-10-14 on a real GNOME desktop:
`--classic-keys` brings up no permission dialog, and Alt-F10 reaches the app and clears the
field. Q-30 is closed; `--classic-keys` stays opt-in because of the focus gap.

### Q-31 Most-rested order
In the candidate lists of manual scheduling, "most rested" is measured from the position being
filled, looking backward and forward; the song played nearest the position comes last.
Never-played songs come first and ties keep stack order (our call). Songs that were never
scheduled are what the analysis screens should explain.

### Q-32 Undo
Loading a date takes an "original" copy. O, Alt-O, Ctrl-O restore position, hour, day. F2 saves
and replaces the original, so each save starts a new restore point. Leaving with F3 restores the
original. No step-by-step undo.

### Q-33 Limits
Limits: 20 categories (codes A–Z, 0–9), 3 levels, 7-character song IDs, 9
policies, 9 dayparts, 4 daypart regions, 99 positions per clock, 5 sound codes per song, 2 roles,
2 artist groups, 52 sound codes, 200 special artists, 20 play stamps per song, 7 days per
scheduling run, log window up to 999 days back and 99 forward.

### Q-34 Move
Shift: the item is lifted and inserted at the drop point; positions renumber. Swap is the
separate two-key command.

### Q-35 Next violation at the end of the day (our call)
It stops at the last one; no wrap.

### Q-36 One file per station
One database per station holding library, policy, clocks and schedules. A picker lists stations
with last-used time, in an order the user sets. Add (blank or copy), delete, archive.

### Q-37 Order of rule tests
Store every failure. The audit trail prints the least important failure among the rules still in
force, one per round, and does not retest songs whose recorded failure still stands.

## Added in milestone 0

### Q-38 Default font size
The spec fixes how the grid grows, not how big the text starts.
- Decided 2026-10-12, after a full screen of mostly black around a small menu: text mode.
  80 × 25 cells fill the window and the text grows with the screen. Ctrl-minus / Ctrl-plus step
  through 80, 100, 120, 160 and 200 columns (rows at 80 × 25 proportions); `--columns N` starts
  at one of them. The earlier call, 16 logical pixels with more cells for a bigger window, is
  withdrawn.

### Q-39 What a close request from the desktop does
On GNOME, Alt-F4 arrives as a close request, not a key, as do the overview's close button and
logging out.
- Our call: quit as if Esc were pressed on the main menu, after flushing the store. The doctor
  only counts close requests.

### Q-40 Call letters length
The spec gives no limit.
- Our call: 8 characters.

### Q-41 Default station file
`juggler` with no arguments opens "the default station file"; where is it?
- Our call: `$XDG_DATA_HOME/juggler/station.juggler` (usually `~/.local/share/juggler/`), created on
  first start. `--station PATH` opens another.

### Q-42 Name of the window crate
The spec calls it `juggler-window`; the milestone 0 brief says `juggler-display`.
- Our call: `juggler-window`, as in the spec.

## Added in milestone 1a

### Q-43 Setting a station up before the screens exist
Milestone 1a is headless, but the engine needs categories, depths, clocks, breaknotes, kicks,
shuffles and an assignment grid, and the spec's command line only imports songs.
- Our call: `juggler import setup FILE.toml`, one TOML file for all of these (format in
  `crates/juggler-store/src/import.rs`). It stays as a scripting route once the screens exist.

### Q-44 When a day's stack snapshot is taken
SPEC 6 step 2 takes every date's snapshot before the run starts. Then in a multi-day run, every
date's snapshot holds the stacks from before the first date, and unscheduling from day 3 onwards
would rewind to before day 1.
- Our call: each category/level's snapshot for a date is taken when that category's pass first
  reaches the date, before that date's kicks and shuffles. The unscheduler restores the earliest
  snapshot in its range. Unscheduling a whole run is unchanged; unscheduling the tail of a run
  now rewinds only the tail.

### Q-45 What a once-only shuffle's "time" is, and unscheduling it
The spec gives the once-only shuffle "one once-only time (no date)", beside a weekly
weekday-and-hour.
- Our call: an hour of the day. It fires the first time a run reaches that hour (Q-19: it waits
  until then). Instead of being deleted, it records the date it fired; unscheduling that date
  re-arms it, so schedule → unschedule → schedule repeats the run exactly (property 5).

Milestone 1a also relies on these still-open defaults: Q-11 (new songs enter at the bottom;
`// Q-11 default` in the song importer), Q-15 (a kick fires when its pass reaches the hour,
request or not), Q-17 (no request in the kick hour: level 1), and Q-18 (a scheduled shuffle
reorders each level separately, top 75% rounded down). A weekly shuffle is recorded per
category and date like a kick, so it fires once and unscheduling clears it.

## Added in milestone 1b

### Q-46 Yesterday Song: are the window's edges inside it?
Q-23 says a separation exactly equal to the setting passes, but the spec's Yesterday fixture says
1:15 around yesterday's 15:00 "fails today 13:45–16:15", edges included.
- Our call: Yesterday Song follows its fixture, so the edges fail. The separation rules follow Q-23,
  so a gap equal to the setting passes.

### Q-47 Cross-category separation when one category has no setting
"The lower of the two categories' settings" does not say what a blank counts as.
- Our call: a blank counts as 0, the lowest. A pair where one song's category has no setting is
  not separated. This is the only symmetric reading: the other song skips the rule anyway, so
  any other choice lets the second song break a limit the first one honoured (property 1 found
  that).

### Q-48 Sound code "in a row"
The same-code spacing can be "in a row", minutes or positions; "in a row" has no stated number.
- Our call: "in a row N" means at most N songs with the code back to back.

### Q-49 Neighbours across an hour that is not generated
"Previous" and "next" look across hour boundaries; an hour with no clock has no positions.
- Our call: the walk stops there, as at a log end. The two songs either side of a gap are not
  neighbours for segue rules.

### Q-50 Search depth 2 with 9 songs: 7 hours or 8?
The spec says the earliest possible repeat is 7 hours. With the stack discipline of SPEC
section 6 (take from the first D songs, return to the bottom), a song placed in hour h is back in
the window in hour h + 8, so seven hours lie between the two plays. The fixture test checks 8
apart.
- Our call: the stack discipline as specified; "7 hours" read as the hours between the plays.
  Still to be confirmed.

Notes from milestone 1b; no decision needed:
- **Title Separation fixture versus Q-22.** "Setting 6:00, one version at 10:00: another version fails
  before 16:00" measures start to start. Q-22 measures from the end of the earlier song. With a
  3:00 song the limit is therefore 16:03. The test checks 16:03.
- **Q-04 has a sharp edge.** When dropping reaches a breakable Daypart Restriction, the window is
  rebuilt from the first D songs with dayparted songs counted. A song that broke only breakable
  rules can fall outside the rebuilt window. So a position can end up empty that the first
  window could have filled. The generated-station tests see this; property 7 holds for the
  rebuilt window.
- **Property 1 and per-category priority lists.** Rules come from the category of the song being
  placed. A later song from another category is not bound by this category's unbreakable rules,
  and may sit closer than they allow. The property holds at placement time, and in the final
  log when every category shares one list.
- **Benchmarks** (aarch64 VM): one day of 24 h × 14 songs, 2,000 songs, 11 rules, after four
  weeks of history: median 52 ms, worst 56 ms, against a 100 ms target. A candidate list for a
  2,000-song category: about 2 ms, against 5 ms. The benchmarks are custom harnesses that fail
  on a miss, not Criterion as SPEC section 2 says, because Criterion cannot fail a CI build on
  a threshold.

## Added in milestone 1c

### Q-51 Hours generated by opening a day for manual scheduling
"An hour is generated the first time it is scheduled or opened for editing". If the
user opens a day and leaves without saving, is the generation kept?
- Our call: no. Generated hours are part of the working day and reach the station file only when
  the day is saved.

### Q-52 Restore and stacks
O and Alt-O restore a position and an hour; Ctrl-O restores the day. A hand
placement already moved a song to the bottom of its stack (Q-12).
- Our call: Ctrl-O also puts the stacks back as they were when the day was loaded; O and Alt-O
  restore the log only. If an hour's positions were inserted or deleted, O restores the whole
  hour, because the original position no longer lines up.

### Q-53 What Insert puts in manual scheduling
"Insert an empty position above the cursor" does not say which category it asks for.
- Our call: the music request of the line under the cursor, or else the next music position in
  that hour.

### Q-54 Deleting a song
- Our call: Ctrl-Delete on the song card offers "delete" (its positions become unscheduled and
  its history goes) or a move to each hold category (a category with no pass
  order).

### Q-55 Station picker and the startup roll
SPEC section 5 describes a station picker and a once-a-day roll of the log window. Neither is
in the milestone 1c screen list.
- Our call: not built yet. `juggler` opens one station file (`--station`, Q-41). The roll is
  deferred to milestone 2; `days_back` and `days_ahead` already shape the default ranges.

Notes from milestone 1c:
- **Dates in forms are typed as YYYY-MM-DD.** The station's date style changes only how dates are
  shown.
- **The audit trail's find (F5)** takes a typed query: `cat=A hour=10 pos=2 song=123 rule=artist
  unscheduled`. F4 and F3 step through the matches.
- **Narrow screens.** When the key legend does not fit the bottom line, the arrows, Tab and
  Home/End are left out of it first. F1 on every screen lists every key.
- **List paging** follows the grid size, never what was last drawn. Type-ahead replay found that
  it did; fixed.
- **Benchmarks.** Key to repaint, on a 192 × 51 grid with 2,000 songs and four weeks scheduled:
  worst p99 0.25 ms across 15 screens; the slowest single key is the one that opens manual
  scheduling, 2.2 ms. In the real window on this VM: key to scanout p50 4.4 ms, p99 9.0 ms.

## Added in milestone 2a

### Q-56 Picking a level by proportion
Default: a running count.
Among the category's latest 100 blank-level positions before this one in air order, count the
placed songs per level, and pick the level whose share most exceeds its count (score = share ×
(positions + 1) − count), the lower level on a tie. Deterministic, follows unscheduling with no
extra state, and smooth: 60/30/10 gives 1, 2, 1, 1, 2, 1, 3, 1, 2, 1.

### Q-57 Search depth with packets
A packet occupies one stack position, so depth counts items and a percentage depth is of the
item count (songs − songs in packets + packets), the same "effective songs" the projected
turnover uses. Default as stated.

### Q-58 Daypart restriction and packets
Default: a diggable packet is in the window if any of its songs may play in this hour and offers
only those songs; a non-diggable packet is in the window if its front song may play here.

### Q-59 Where "percentage back" lands
Default: with n other items in the stack, position round(n × percentage ÷ 100), half up, counting
from 0 at the top; 100% is the bottom. A packet moves by the percentage of the song just played.

### Q-60 Order of stack moves after a position
Default: items skipped for Daypart Restriction move first, top down, then the scheduled song.
They move even when the position stays unscheduled, because they were rejected either way.

### Q-61 "Random back" range
"A random position between 20% and 100% deep." Default: uniform over positions
ceil(0.2 × n) to n among the n other items, from the run's seeded generator.

### Q-62 What a policy holds
Default: per policy, search depth and level proportions per level, dayparted song handling and
priority list per category, and every rule's settings. Per station: category code, name and pass
order, kicks, shuffles, and segue across stopsets (a day scheduler option, not a rule).

### Q-63 Packet play counts and unscheduling (our call)
Unscheduling must be a true inverse, so each stack snapshot also holds the current plays of that
level's packeted songs and unscheduling restores them.

### Q-64 Kick and shuffle with packets
Default: both move items. A kick of k moves k items; a shuffle reorders the top 75% of items;
a packet moves as one and keeps its inner order.

### Q-65 Default diggable limit
Default 2000: packets numbered below it are diggable.

### Q-66 A hand-placed packeted song (our call, with Q-12)
A hand-placed song moves back as if scheduled: by its percentage back, its packet moving as one.
Manual scheduling edits stacks only, so it does not count target plays: a song whose target
is 1 goes to the back of its packet, one with a higher target stays at the front.

### Q-67 Which identical policies a save offers to update
Asking whenever other policies are set identically would ask on every save of a new station,
where all nine are identical. Default: offer only policies assigned somewhere in the
policy grid; unassigned ones do not schedule anything. The policy bar still shows every
identical policy, assigned ones bright.

## Added in milestone 2b

### Q-68 Play window details
The window is on time of day around each protected play, wrapping midnight, and includes its
edges (as Yesterday Song, Q-46). Plays after the position are checked too: a later play that
would have the position among its N back must not fall in the position's window (a fallback can
place a song out of time order, M2c). Collapse uses the
highest N back on the category's list; the k-th play back gets the window halved k − 1 times,
truncating seconds, floor 15 minutes a side.

### Q-69 Maximum separation override
"Last played" is the most recent play before the position; never played is overdue. In stack
order, the first song that fails nothing, or is overdue and fails only rules below the marker,
wins. If none, normal rule dropping over every window song. The audit records the override and,
as the highest rule dropped, the most important rule the song failed.

### Q-70 BPM limits
Testing only the candidate's range would make the rule depend on which song is placed first.
Default: a segue passes within the larger of the two songs' allowed differences, so it is judged
the same from either side and a song already placed never fails it after a later fill. Example:
150 accepts 120–180 (and up to 187 by that song's own limit). Default: BPM has a switch in the
segue-across-stopsets window like the others, default no.

### Q-71 AM/PM drive protection directions
Today-row letters protect in both directions within the date; yesterday-row letters protect the
next date, and are also checked forward from a yesterday position against plays already
scheduled on the next date.

### Q-72 Special artist and Artist Separation
Special Artist overrides Artist Separation. Default: while Special
Artist is on a category's list, Artist Separation does not test an artist with a special setting
in that policy; with Special Artist off the list, Artist Separation applies as usual.

### Q-73 Content quota frames
Frames: the clock hour; the hours of the position's date under the same policy; the date; an hour
range of the date. Every music position in the frame counts, whatever its category. The test is
exact: fail a content song if it exceeds the maximum
(rounded down); fail a non-content song if content placed + positions still empty < minimum
(rounded up).

### Q-74 Media protection
Station-wide, kept with policy 1 like segue across stopsets. Back-to-back means adjacent music
positions, and a stopset breaks it unless media is set to segue across. An exception character
matches media codes that start with it, and compares only that first character.

### Q-75 Type and era codes
The song fields hold up to four characters; the rules read the first, a digit 1–9. N where a
code meets itself means one in a row.

### Q-76 Prior day
"Prior day is Friday" on Monday means the most recent Friday before that Monday, three days
back; the same weekday means seven days back. Edges inside, as Yesterday. The yesterday and prior
day rules are tested both ways: a position is also compared with the day that has it as its
yesterday or prior day, because a later pass can fill an earlier day. Title and artist compare
across categories, and the lower of the two categories' settings applies, as for separation.

### Q-77 Daypart regions
A position in a blank hour skips daypart rotation, hour rotation, play window and minimum and
maximum separation. Plays in blank hours are never counted. With a rule's switch on "no", it
counts only plays whose region is the position's or `*`; a position in `*` sees every region.

### Q-78 Rotation history cut-off
Plays that started more than N × 24 hours from the position's start are ignored, before or
after it. Rotation rules look both ways (Q-24), so a one-sided cut-off would let a later play
pass a test that the earlier play then fails.

## Added in milestone 2c

### Q-79 Clock rules and songs without the code
Section 7 says a rule that reads a code skips a song without it. A clock rule that demands a
code would then pass every uncoded song and mean nothing. Default: a demanding clock rule fails
a song without the code; a NOT rule passes it. Combined pattern method: 5 = 1 or 2, 6 = 2 or 3,
7 = 3 or 4, a station setting.

### Q-80 Fallback phases
A phase "fails" when it places nothing, or places a song only by dropping a rule above the
fallback point. Search through levels: level 1, 2, 3, then the three windows combined in level
order with every rule back in play. The audit keeps every phase's tested songs. A fallback may
move another category's stack, so a run snapshots every stack at each new date, and
unscheduling also restores categories with no pass order (they move only as fallbacks).

### Q-81 Status Add and Unscheduled
Passes never fill them. Fixed changes nothing in scheduling.

### Q-82 Fitting to exact times (Q-07)
Planned when a run generates the hour, before the passes, on projected times (empty positions at
their level's average runtime). Too long: delete the Drop position before the marker with the
lowest order, the later one on a tie. Too short: switch on the Add position before the marker
with the lowest order, the earlier one on a tie; the passes fill it. Tolerances are the
station's seconds under and over. Fitting after the passes was tried and rejected: it moves
placed songs in time, which can make them, or other plays of their song, artist or title, break
unbreakable rules they passed (rule 8). The cost: the hour's real length depends on how close
the songs come to their averages.

### Q-83 Grid rotation
Default: a rotation anchor date is day 1,
and a date's day number is (date − anchor) mod N + 1, so the rotation is a pure function of the
date. Dated overrides win.

### Q-84 No-repeat
A period is one letter within one week, weeks starting on the chosen weekday. Plays after the
position in the period count, as the rotation rules count later plays (Q-24). A station setting
switches it on (the day scheduler's toggle).

### Q-85 Recycle
Each range is within one date (a range crossing midnight is not supported). The recycled songs go
to the top in the order they played. "Only use recycled songs": the window is drawn from them
alone, with the level's depth. The stack set aside is restored when the pass leaves the into
range. A station setting switches recycle on.

### Q-86 Repeat hours
Within the open station only. No rules are tested; a song not in the library is skipped and
reported. Copying events is not offered: breaknotes come from the target hour's clock.

## Added in milestone 2d

### Q-87 Browse items
Browse offers the song fields we keep; chart, research, note, theme and alternate-category items
are not stored, so they are not offered. Browse needs no indexes, progress counter or Esc to
interrupt: a browse finishes within a frame.

### Q-88 Match operators
Default: `;` binds loosest, then `+`,
then `\` on one term. `^n` means 1 through n on a number field, such as a chart peak. A literal
on a field of several codes needs every code listed. Comparisons never match an
empty field; `\x` does.

### Q-89 Conditional changer limits
Title and artist 1 are not changed: they are a song's identity in the artist and title rules,
and a mass change of them is a rename, not a coding change. Artist 2 and album are matched
exactly with case ignored, not by closest match, so a typo is refused instead of silently
picking another name. Instead of a backup reminder there is a count and a second F2, since
writes are atomic but there is no undo. The zero-history options are not offered: plays are
counted from the log, so only "delete play history" has a meaning.

### Q-90 Reconciliation
Edits made here are recorded as manual edits, like those made in manual scheduling. Needle time
is not kept: it serves a British report we do not produce. An event cannot be left unscheduled: our
breaknotes have no empty state, so a breaknote line can only be replaced (`#n`) or deleted.

### Q-91 Artist/title analyses
Alphabetical artist order is by the name as stored, case ignored.
Title rows group by song ID.

### Q-92 Projected turnovers
Clock positions with no level are split by the level shares the scheduler uses (proportions,
else level 1). Requests
come from the assigned clocks, not from generated hours, so the screen projects forward as
intended. Results are computed when the screen opens and on F7, not stored: computing
them takes well under a frame.

## Added in milestone 2e

### Q-93 Exact times on the log
Exact time restarts the clock at each position with an exact time; gap is air time less exact
time, positive late, and without an exact time it is how far the breaknote ends past 60:00. Until
now the export showed gap as end of hour less end of breaknote, positive early; from now on it
uses the sign above. Exact sweep runs from the previous stopset's exact end.

### Q-94 Log formats as text
Fonts, printer codes, notes and anniversary notes are not offered: we have no printer layer and
no notes. Talent (`@T`) is not offered: there is no talent planner. Lines run to 250 columns.
Numbers right-align in their width; text left-aligns. The footer does not add call letters by
itself; the shipped formats put `@KKKKKKK` in the footer.

### Q-95 Automation file names
`@YYYY` prints a four-digit year (a two-digit year repeats every century). A relative
name lives under the station file's directory. An automation file is the format as designed
with no page breaks.

### Q-96 As-run reconciliation
Matching aired songs to positions by order within the
hour keeps the clock's structure where it can and needs no fuzzy timing. Unaired positions are
deleted rather than left empty: an empty position reads as "not scheduled", which would be
wrong for an hour that aired. Breaknotes are not reconciled. All or nothing.

### Q-97 API access
Without a token the API is loopback only; with one, every request needs it. The token is not
stored in the station file, so copying a station does not copy access. A date open with
unsaved edits in manual scheduling refuses an as-run (409), so neither side's edits are lost.

## Added in milestone 3a

### Q-98 Notes
Print status belongs to the note, not to the slot: a note shared by many songs prints the same
way everywhere, and the note reports list one status per note. Text is up to 60 characters (the
window's width; not stated). Artist notes attach to the exact artist name, as the artist
rules do.

### Q-99 When printing changes notes
Only a log filed from Print the log in formats 1–3 counts as printing. Killing notes whenever a
log is output would let a read through the API or an automation file change the station, which
would break "reads never write", and the work sheet is a planning aid. Rotation needs to know
when a note last printed, so each printed note keeps that hour. Logs filed out of order still
kill by date.

### Q-100 Mass changer
All rows are saved together or none: a half-saved table cannot be told apart from a finished
one. Rows hold up to 100 songs.

## Added in milestone 3b

### Q-101 Special scheduler settings and passes
We have one pass order (no separate pass order screens and no daily pass orders),
so the theme and twofer schedulers get one pass number each. On a shared number categories go
first, then themes, then twofers: a twofer needs its seed song placed. With no priority-list
category set, the list is empty (only no-repeat applies), rather than borrowing some category's.

### Q-102 Rolling themes
Each run starts at the top of the list, in
time order, so the same run gives the same themes (rule 7).

### Q-103 The twofer's preceding song
The preceding position is the nearest earlier position that is not a
breaknote, crossing into the previous hour for a twofer at the top of an hour. If it is empty
there is no artist to repeat, so the twofer stays empty.

### Q-104 Unscheduling special positions
Special schedulers place songs from any category, so the per-category stack snapshots cannot
undo them; the stacks keep those moves. The positions themselves are cleared.

## Added in milestone 3c

### Q-105 Floating
Our call: minimum songs apart counts the music
positions between, filled or not, since at validation most are empty; across stopsets No stops
the look at a stopset rather than only for the two adjacent positions, which is the same thing
for "not next to" and the only sensible reading for "apart". Rules sharing a drop are dropped
together. Categories sharing a pass float in code order, after the pass's fixed positions in
each hour. The level comes from the proportions and the window is that level's search
depth. Random order uses the run's seeded generator (rule 7).

### Q-106 Timing scheduler pass
The timing scheduler belongs in the last pass, but it may have any pass, and the pass order
screen says so: refusing a pass order the user typed would be a new failure mode,
and an earlier pass is merely less useful. Projected time counts later empty positions at their
averages, as the time model does everywhere.

### Q-107 Runtime testing
Our call: a song passes if it times
the hour, or if what it leaves could be filled by 1 to k − 1 songs each within 10% of the
window's average runtime. 10% is the widest band that still rejects the six-minute song in the
runtime example. When the hour is already timed, the position stays empty whatever the rule's
priority: as a rule it would fail every song and be dropped, which would fill the very positions
that should stay empty.

### Q-108 Daylight saving
The change hours default to 2 AM and 1 AM (US) and can be set,
since other countries change at other hours. The doubled hour keeps one time line: its
second half runs into the next hour's civil times, so time-based rules measuring across the
change see plays at most an hour closer than they are, never further: stricter, never looser.
Hours generated before the dates were set keep their positions. The doubled hour's floating
quotas count twice, as its clock does.

### Q-109 Unscheduling floating and timing positions
A floating song comes from its category's stack, so the category's snapshot restores it; it is
cleared with its category. Timing songs come from many categories, as theme songs do (Q-104).

## Added in milestone 3d

### Q-110 How several people share a station
SQLite on a network file system is unsafe and our state lives in memory, so one program owns the
file and the others join it over TCP. What users see: last saved wins on the same record, and
the four refusal messages.

### Q-111 Who may join
Anyone with the address on a loopback address; elsewhere only with the token, as for the API
(Q-97). A note beside the lock file (`<station>-share`; Windows cannot read a locked file) holds the
address and token so a second program on the same file joins by
itself: whoever can read the station file can read its data anyway. User names identify, they do
not authorise; users with passwords and rights came in milestone 6b (Q-152).

### Q-112 Order of changes
The owner's arrival order is the one order. A joined program applies others' change sets on
arrival and replays its own not-yet-taken sets on top; the owner tells it when each of its sets
is taken, in the same stream as the others', so its local order matches the owner's.

### Q-113 Areas
Analysis and Reports may run alongside scheduling; two scheduling sessions at once are refused,
since both would move the same stacks. The
station parameters count as an edit area, Import as the startup function (exclusive). Areas are
checked on entry from the menus, not while inside them.

### Q-114 When the owner goes away
Nothing a user saved may be lost (rule 10), and a joined program cannot write the station file.
Its unsaved and later change sets go to a journal on its own disk and are sent on the next join.
They are applied then in the owner's order, so the last-saved-wins rule holds across the gap.

## Added in milestone 4a

### Q-115 The station list (replaces Q-55)
The station list is a small file
listing station files, which may live anywhere. It caches call letters and slogan so that drawing
the list opens no database. With one station the program opens straight in;
`juggler stations` and Utilities → Stations reach the list on purpose.

### Q-116 Archiving
Archived means compacted and compressed into one file beside where the station was, the original
removed; the list keeps the entry with its `*`. Opening asks to unarchive first.

### Q-117 Backup and restore
A backup is one compressed file in a directory, which the user may
point at another disk or a network share. Three to five sets is the usual advice; we keep the newest
five by default. Reports keep menu option 8, so Backup/restore stays 9 and
neither moves when Reports arrive (rule 5). A restore on a shared station needs everyone else to
leave first: their programs hold the station that is being replaced.

### Q-118 What startup does
Hours are made when first scheduled or opened, so the startup roll only removes. Future moves and
the maintenance flag join startup when they are built (milestone
4b and later). A roll is skipped when the station was already used today. Esc at the date warning
opens the station without rolling, which protects the
schedules just as well and does not strand the user.

## Added in milestone 4b

### Q-119 Which key/chords harmonise
Perfect and reasonable segues follow the circle of fifths that DJs use: perfect is the same
key/chord or its relative major/minor; reasonable adds a fifth either way in the same mode and
the parallel major/minor. Reasonable includes perfect, so the usual advice (reasonable higher on
the list) works.

### Q-120 Future moves
The count is the song's
plays in the log since the move was entered, so the unscheduler undoes plays it removes and the
count stays deterministic (rule 7). Moves happen only at startup, so a run
never changes a song's category halfway.

### Q-121 Category artist positions
We name the clock artist in the position's rules, as
the Clock Artist rule already does. These positions belong to the twofer scheduler, so they use
its groups, list and rule settings and drop the same artist rules: a tribute must be able to
repeat the artist.

### Q-122 Recycled plays and separation
"Recycled music" is a play of a recycled category's song inside the recycle-into hours. Only
minimum separation and the maximum separation override read these settings;
the rotation rules are shaped by daypart regions instead. "Ignore" is one-sided by
design: a play outside the recycle hours does not look at a recycled play, but the recycled play,
with separation respected during recycling, still looks at it.

## Added in milestone 4c

### Q-123 Which hours take the alternate
A daypart grid's marked cells are the song's regular hours, the blank ones its alternate hours.

### Q-124 A song in two stacks
The song keeps positions in both stacks and moves to the bottom of both when it plays. The stack
that is not in force passes over it without
counting it toward the depth, as daypart restriction does with restricted songs, so the stack's
depth is filled with songs that may actually play there. Each assignment judges with its own
settings, so the rules comparing a song with its own plays (minimum separation, play window,
yesterday and prior day song) are one-sided across a switch: a play in one category is not held
back by the other category's settings, which is why minimum separation is best set on the
category with the higher pass order.

### Q-125 Packets and alternates
A packet's songs share one
category and level, and a song that changes assignment breaks that. Packets with alternates are
not allowed at all, and the program says so when either is set.

## Added in milestone 4d

### Q-126 Fonts in reports
Reports are written as text, so fonts are left
out: every item takes one column per character, and the mockup shows exactly that.

### Q-127 History items in reports
Reports read plays from the log the station keeps (the
log window), so "total plays" is the plays in that window, and the last-plays items are the latest
plays on or before the day the report is made.

### Q-128 Standard reports
Fourteen of the sixteen standard formats were built in milestone 4d. The Category Change Report
and the Playlist followed in milestone 5b with category history and chart information.

### Q-129 Printing setup
"Printing" writes a text file, as reports do, so it can be printed or mailed from the desktop. The
rules print as the settings text the setup import reads, so a printed policy can be read back.

### Q-130 Report inputs
Proposed default: inputs are kept while the Reports screen is open and start blank each time it
opens, so a report is never made from an input the user has forgotten.

### Q-131 Importing other people's song lists (field test, 2026-10-11)
Real lists (chart exports, automation dumps) use their own
column names and lack IDs, categories and runtimes. Proposed default: a mapping screen with
aliases, defaults for what is missing, IDs numbered on from a first ID, and rows without an ID
matched by title and artist 1. The mapping is remembered by the file's column names.

### Q-132 Import and missing columns
Until milestone 5 a song file without a column blanked that field on every song it updated.
Proposed default: an absent column leaves the field as it was; an empty cell in a present
column clears it.

### Q-133 Additional information field lengths
Proposed default: 60 characters for the four name lists, 30 for
label and promoter, 20 for licence, record number and country.

### Q-134 Song ID case and punctuation
IDs have always been stored upper case, so "ALL UPPER CASE" is the only setting. The ID
punctuation echo only saves typing a fixed character; it is not built. Changing this needs a
real station that uses mixed-case IDs.

### Q-135 Library menu
The library menu has nine options already, and moving one would change keys people have learned
(rule 5). Proposed default: Utilities gains option 7, Library utilities (delete songs, library
parameters, available ID numbers). Song ID type and the diggable limit stay on station
parameters too, so no field moves there.
- Superseded (2026-10-16) by Q-155, the menus: the Library menu takes
  nine options, with Delete songs at 5 and Library management utilities at 9
  (library parameters, custom field ordering, available ID numbers, note reports, edit artist
  name/notes). Utilities loses its seventh option. Moving them before the first station
  goes on air costs less than moving them after.

### Q-136 Chart fields
Proposed default: positions 1–99, peak month 1–12, the
peak year as four digits (not two, so years after 1999 sort), year-end rank 1–250.

### Q-137 Research
Scores are kept as half points from .5 to 100. Research is not a CSV
column (the matrix does not fit one); the test again date and note are. Reports print the test
again date and note; the scores are for browse.

### Q-138 Category history
Category history counts the plays in
the log the station keeps, from the entry date, and freezes the count when the song moves. A
move is recorded once, where the change is committed, whatever screen or command made it.
Songs that existed before milestone 5b start with their date added as the entry date and no
earlier assignments.

### Q-139 Custom field order
Proposed default: orders cover
the song card's own fields; the chart and additional windows keep their natural order. The order
chosen with Enter lasts until the program closes, not until leaving the library menu.

### Q-140 Criteria and the old find
C used to take one text and match it against ID, title and artist at once. The criteria form
replaces it on the same key; one field searches at a time. The `*` wildcard
works as in browse.

### Q-141 Posting a breaknote on a breaknote line
B can put a shorter breaknote in place of a longer one. Proposed
default: on a breaknote line B replaces that breaknote; on any other line it inserts above, as
before. The list is sorted by text.

### Q-142 Flow graph scales
Codes like type, era and pattern have no numeric order. Proposed default: their
place among the distinct codes the library uses, sorted as text, so `1960` comes before `1980`
and `A` before `B`.

### Q-143 Manual scheduler parameters
The K window's own column formats are not built; the candidate window keeps its one layout. The
F7 setting has no separate menu choice: our F7 has always opened the song's map, which stays the
default.

### Q-144 Triplets and in-a-row limits
The per-value maximum in a row applies alongside the sum and step limits, as the energy rule
applies it; the worked examples (energy 1, 1, 2, 2, 1; mood 1, 1, 1, 2, 2) come out only with
all three. The percentages are each value's count over all values in the triplets, rounded down
to a whole percent.

### Q-145 Day scheduler report options
Without a printer or print file manager, "Print" and "File" both become a text file in
`reports/`. "During" (stopping the run to hand a position over to manual scheduling) is not built:
our run is a single change set, and stopping it midway would break rule 7's determinism. The
scheduler status choice is not built; a run reports progress already.

### Q-146 Counting rejections
A tested song can fail several rules. Proposed default: it counts once, under the highest rule
on the category's priority list that rejected it, so the total equals the songs rejected.

### Q-147 Performing-rights reports — answered
Decided 2026-10-12: no printed reports; a CSV export of every play with the rights fields
(composers, publishers, label, record number and the rest of the additional information).

### Q-148 Housekeeping audits — answered
Decided 2026-10-12: not built. Such audits repair separate database files; ours
is one transactional SQLite file and `juggler verify` checks the invariants. Artist and title
clean-up can come back as part of the Artists screen if field testing asks for it.

### Q-149 Working with another station's file
JUGGLER opens the other
station file through the store (its lock, atomic writes, crash safety), applies the change set
and closes it, all in a job. One other station at a time; multiple targets are a
repeat of the same step.

### Q-150 What a copied song takes along
Notes and themes are numbered per station and future moves and alternates name categories and
grids that may not exist there, so they stay behind. One category and level is chosen for all
the songs, not a per-row ID, category, level and packet; renumbering takes
the next free number.

### Q-151 Breaknotes in simulcast and repeat
Our hours have no empty event positions to fill: every breaknote position names its breaknote.
Proposed default: the source hour's n-th breaknote replaces the target hour's n-th breaknote when
the target has a breaknote with that number; otherwise the target's stays.

### Q-152 Scope of security — answered
Decided 2026-10-12: users and rights protect a shared station over the network. A login
for the station file on this computer would be bypassed by opening the file directly, so the
file's permissions protect it, as for any document.

### Q-153 Rights
Rights are per area of the program: library, policy,
schedule, supervisor; viewing, analyses and reports are open to all. The last supervisor cannot
be removed or lose the right.

### Q-154 Checking rights on a shared station
The joined program checks first, so a user never makes a change they cannot send; the owner
checks again (the joined program could be modified) and disconnects a program whose set breaks
its rights. Names and passwords travel as the token does, so sharing beyond a trusted network
belongs behind a VPN or SSH tunnel.

## Milestone 2 items, now answered

- **Recycle:** stack snapshot, then the recycle-from songs move to the top; dig past
  them or use only them; restore original order or leave most-rested; ignore or protect recycled
  plays outside the period; respect or ignore min/max separation during it. Runs may not start or
  end inside a recycle-into period. Order of the songs moved to the top is not stated.
- **No-repeat:** same song only; automatic unbreakable rule; 8 periods (A–H), two
  letters per cell, protection up to 7 days, configurable week start.
- **Maximum separation override:** applies when an overdue song is first considered;
  for that song every rule below the marker is dropped at once. Never-played songs qualify.
- **Play window:** collapse halves the window per further play back, truncating
  seconds, never below ±15 minutes; nothing further happens if the total still exceeds 16 hours.
  Inclusive edges not stated.
- **Daypart regions:** regions apply to daypart rotation, hour rotation, play window
  and min/max separation. Blank cells hide plays from rotation rules elsewhere and switch rotation
  rules off in those hours. `*` belongs to every region.
- **Packets:** diggable packets try members in order; non-diggable test
  only the first; the scheduled song goes to the back of the packet and the packet to the back of
  the stack; target plays keep a song at the front until reached; diggable/non-diggable by a
  packet-number cut-off.
- **Percentage back:** the song goes that far into the stack; minimum separation is
  reduced in the same proportion; resets to 100 when category, level or packet changes.
- **Yesterday with a non-midnight broadcast day:** the broadcast-day setting only changes
  suggested times; schedules are calendar days, so yesterday is the previous calendar date.
- **As-run:** our API defines its own format in milestone 2.
- **Analysis rounding:** one rule, round half up, and document it (our call).

### Q-155 The look of a screen
The spec fixed colours by role but left the layout of the screen's furniture open; the first
build had a red title bar, a status line and a legend bar, with menus and forms as boxes in the
middle of a black screen.
- Decided 2026-10-12: a DOS-style look. A
  hint line on top, a double frame round the screen with a spaced name badge and a screen badge,
  the key legend in the bottom of the frame as `F1-Help`, two-column numbered menus with their
  descriptions on the hint line, red list headers, black dialogs with red title bars, olive
  input fields. Our own name throughout.
- Refined 2026-10-14: form screens are black,
  not blue; blue, teal and grey are kept for bands, menus and list columns. A dialog opens over
  the screen it came from, which stays visible round it; the frame's badge stays that screen's.
- Refined again 2026-10-14: each screen gets a fixed layout of its own, settled screen by
  screen. The name and the wording stay our own. The Day scheduler is the first: four areas
  divided by single lines, each setting's value before its name, the range centred under "From"
  and "To".

### Q-156 The font
The DOS-style look (Q-155) could use a true VGA-style bitmap font. The well-known recreations carry
a third party's name, which the product may not use; drawing our own 8 × 16 font, or bundling
an open one such as Terminus, were the alternatives.
- Decided 2026-10-12: keep the bundled font, drawn to the cell and thickened toward
  VGA weight (SPEC section 3, text mode).

### Q-157 The unscheduler's hours and audits
Laid out (Q-155), the unscheduler could take two more fields: a start
and end hour, and an "Audits" toggle that rebuilds the stacks after unscheduling.
- Proposed default: whole days, as SPEC section 8 has it ("Range"), and no Audits toggle: the
  unscheduler already puts each stack back exactly as it was before the first day, which is
  what the audits were for. From pass and category are two fields; a blank
  pass with `*` or a blank category unschedules every category, and both filled is refused.

### Q-158 Names for energy, mood and texture levels
The Energy, Mood and Texture screens need a name beside each of the five codes, typed by the
station. We had none.
- Proposed default: a name of up to 16 characters per level, kept as station settings
  (`energy_name_1` … `texture_name_5`), the same in every policy, so the station file's format
  does not change. Typed in the Name column on Energy and Mood; on Texture, F5 names the level
  on the cursor's row. The names label the screens only; scheduling does not read them.
- The same holds for the names given to artist groups, sound codes
  and roles: `artist_group_name_X` (24 characters), `sound_name_X` and `role_name_X`
  (12), typed in the Name column of those screens; and for types and eras:
  `type_name_1` … `era_name_9` (16), named with F5 on the cursor's row as on Texture.

### Q-159 The Utilities menu's options
The Utilities menu has nine places. Several common utilities are things we do not have (cart
labels, housekeeping audits, enhancements, association reports, the print file manager), and we
have four of our own (export, print setup, the station list, users).
- Proposed default: 1 Station parameters, 2 Import/export (a submenu of import and export),
  3 Print setup, 4 Repeat hours, 5 Other stations, then 6 Stations and 7 Users. Cart labels stay
  out (CSV export is preferred to print features), and housekeeping, the database's
  audits and rebuilds, is left for later as low priority.

### Q-160 The main menu's order
Our main menu had 5 Analysis and 6 Utilities.
- Decided 2026-10-16: main menu 5 is Utilities, 6 is Analysis,
  with the letters U and A. Which share area an option enters is keyed by the option's name,
  not its place, so reordering a menu keeps each one's area.

### Q-161 Where the list of every note lives
A Note reports window that only tags and prints the four reports has no list of every note; its
notes audit is a housekeeping audit. Ours had a list of every note
(edit, kill, audit, F9 reports) in the menu's Note reports place.
- Proposed default: option 4 opens the Note reports window over the menu. F5 there
  opens the list of every note, which keeps Enter edits, Delete kills and F7 the notes audit;
  the reports are made only from the window. When housekeeping arrives, the audit can move there.

### Q-162 The product's name
- Decided 2026-10-17: the product is named JUGGLER, with the {j} logo
  (`logo-juggler.svg`, also the app icon). The frame's badge reads `J U G G L E R`. The
  internal names followed later (Q-163).

### Q-163 One name everywhere
- Decided 2026-11-27: everything is labelled JUGGLER. The binary is `juggler`, the
  crates are `juggler-*`, the app ID is `com.airadiolabs.juggler`, the data folder is
  `$XDG_DATA_HOME/juggler` (`%APPDATA%\juggler`, `~/Library/Application Support/juggler`),
  station files end in `.juggler`, backups in `.juggler-backup`, and the environment variables
  are `JUGGLER_API_TOKEN` and `JUGGLER_SHARE_TOKEN`. Station files carry the application ID
  "JGLR".
- Our call for data written earlier: the first start moves the earlier data folder to the new
  one, renames the station files in it and points the station list at them. It refuses, and
  moves nothing, while one of those stations is open. Station files elsewhere keep their names
  and still open; opening one for writing gives it the new application ID. Earlier backups keep
  their names and are still listed and restored.
