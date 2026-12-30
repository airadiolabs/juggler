# Classic key inventory

Every modifier and function-key binding of the classic layout, by context, for building the
`classic` keymap profile and its alternates. Rows marked ⚠ are
keys a stock GNOME desktop takes before the app sees them; each needs an alternate binding
(see Q-30). JUGGLER runs in its own window, so terminal-only problems (F1, F10, Ctrl-M,
Ctrl-J, Ctrl-S) do not apply.

## System-wide

| Key | Context | Action |
|---|---|---|
| F1 | All screens except menus | Help; repeat for the next help page |
| F2 | All screens | Save, start, confirm |
| F1–F9, 1–9, first letter | Menus | Choose option N |
| Esc | All screens | Back without saving; stops a scheduling run |
| Shift-Tab | Fields | Previous field |
| Ctrl-Home / Ctrl-End | Lists; manual scheduler | First / last; start of midnight hour / end of 11 PM hour |
| Ctrl-PgUp / Ctrl-PgDn | Lists | Two screens back / forward |
| Ctrl-M | Lists | Middle of list |
| Ctrl-Left / Ctrl-Right | Fields | Start / end of field |
| Alt-F10 ⚠ | Any field | Clear field |
| Shift-PrtSc ⚠ | Anywhere | Print screen |
| Ctrl-T | Anywhere | Cancel background printing |
| Ctrl-J | Song list, browse list | Jump to item |

## Library and policy

| Key | Context | Action |
|---|---|---|
| F3, F4, F6, F7, F8, F9 | Song card | Song notes, artist notes, additional info, history, themes, print |
| F5 | Field-sensitive | Options and pick lists |
| Alt-F2 ⚠ | Song card | Toggle auto-save |
| Alt-F7 ⚠ | Song card; special artists | Delete song history; special artist play history |
| Alt-A | Song card; special artists | Alternate category; alphabetize |
| Alt-C | Song card; rule, priority, policy, grid, format screens | Chart info; copy |
| Alt-F | Song card | Future moves |
| F6 | Song card | Additional information |
| Alt-C / Alt-R | Song card | Chart information / research |
| Insert, F4, Enter, F5, F6 | Field orders | New, edit, use this session, make standard, delete |
| F6 / Alt-G | Delete songs | Add a category's songs / a browse list's songs |
| Enter, F5 / Delete | Column mapping (import) | Choose a song field / ignore the column |
| Alt-O | Song card; clock power screen | Custom field order; use-policy field |
| Alt-R | Song card; categories | Research; reorder categories |
| Alt-M | Lists everywhere | Move (pick up, carry, Enter drops) |
| Alt-B | BPM field; browse list | Tap-tempo calculator; mark block |
| Ctrl-B | Browse list | Clear block |
| Alt-S / Alt-G | Lists | Save / get a browse list |
| Ctrl-S / Ctrl-G | Browse request | Save / get request |
| Alt-D | Categories | Dayparted song handling |
| Alt-F8 ⚠ | Rule screens; priorities | Copy normal ↔ preferred; copy a priority list |
| Alt-H | Rotation screen | History cut-off |
| Alt-N | Clock assignment grid | Grid name |
| F3 / F4 / F5 | Reorder screen | Kick / shuffle / spread |
| F3 / F4 / F8 | Grids | Copy from above / from left / whole previous row |
| F3 / F4 | Rule screens, categories, priorities | Previous / next policy |
| F5 | Policy assignment | Policy names |
| F5 | Prior day rule screens | Define prior day |
| F5 | Daypart regions | Which rotation rules look across regions |
| F3 | Packets | Kick a song to the back of its packet |
| F6 | Rule screens | Analysis |
| F8 | Rule screens; clock editor | Preferred ↔ normal; EZ ↔ power screen |
| F10 | Browse list | Conditional changer |

## Schedulers

| Key | Context | Action |
|---|---|---|
| F3 / F4 / F5 / F8 / F9 / F10 | Day scheduler | Pass order / segue across stopsets / daylight saving / rolling themes / report options / start |
| F3 / Alt-F3 / F4 | Manual scheduler | Top of previous / current / next hour |
| Alt-F4 ⚠ | Manual scheduler | Next position above the editing threshold |
| F5 / F6 / F7 | Manual scheduler | Find menu / cycle content / history map |
| F8 / Alt-F8 ⚠ | Manual scheduler | Cycle formats / formats ↔ flow graphs |
| Alt-1…Alt-6 | Manual scheduler | Pick a format or graph |
| F9 | Manual scheduler | Emergency log print |
| F10 | Manual scheduler | Change date or hour |
| Ins / Del | Manual scheduler | Insert / delete position |
| O / Alt-O / Ctrl-O | Manual scheduler | Restore position / hour / day |
| Alt-U / Alt-D / Alt-I / Alt-M | Reconciliation | Unschedule / delete / insert / move |
| F3 / F4 / F5 / F6 / F7 / F9 | Audit trail | Previous / next match / find / schedule summary / history / print |

Letter keys in the manual scheduler, no modifier: U, J, ?, K, N, 2, T, C, S, Q, D, B, O, X, 4,
R, L, A, P. V is unused. F11 and F12 never appear.

## Reports

| Key | Context | Action |
|---|---|---|
| Category, `!`, `*` | Report list, Input | Category input; the format's categories/levels; all songs |
| F3 / Alt-G / F5 | Report list | Type song IDs / a saved browse list / choose an input |
| F9 | Report list | Make every report with an input: view or file |
| F4 / Alt-C / F6 | Report list | Edit / copy / delete a format |
| F6 / F7 | Report format | Clear the format / punctuation |
| Ctrl-G | Report filter | Get a saved browse request |

## Manual scheduler tools

| Key | Context | Action |
|---|---|---|
| C | Manual scheduler | Criteria form (F5 in the artist field lists artists) |
| Q / Alt-G | Manual scheduler | Q filter / a saved browse list as candidates |
| F5 | Manual scheduler | Find options for the line |
| G, Alt-F8 ⚠ | Manual scheduler | Flow graphs on and off; F8 and Alt-1…6 choose one |
| D / P / F9 | Manual scheduler | Whole non-diggable packets / parameters / emergency log |

## Analyses

| Key | Context | Action |
|---|---|---|
| F6 | Rule screens, priorities, regions | The analysis that fits the rule |
| F9 | Energy, mood | Triplet sequences and optimum |
| F9 | Daypart grids | Directory by Dayparting |
| F6 / Alt-F7 ⚠ (Ctrl-Y) | Special artists | Distribution / play history |
| F4 | Clock editor | Clock analysis |
| F9 | Day scheduler | Report options |
| F6 | Audit trail | Schedule summary |

## Alternates for the ⚠ keys (Q-30, decided)

| Classic | Alternate |
|---|---|
| Alt-F4 next violation | V |
| Alt-F2 auto-save | Ctrl-A |
| Alt-F7 delete history | Ctrl-D, with confirm |
| Alt-F8 | Ctrl-F |
| Alt-F10 clear field | Ctrl-U |
| Shift-PrtSc | none needed; the desktop screenshot works |

Every alternate must be checked against the per-screen map before it ships. With the optional
"use classic keys" setting on, the originals work too.
