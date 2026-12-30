# Song CSV import format

How to prepare a song file for `juggler import songs FILE.csv` and for Utilities → Import. This
describes what the importer accepts today; the code is `crates/juggler-store/src/import.rs`. An
example that imports cleanly is in `docs/examples/songs.csv`.

## The file

- **Encoding: UTF-8.** A byte-order mark at the start is fine (Excel's "CSV UTF-8" adds one).
  A file in another encoding, such as Windows-1252, is refused whole. Re-save it as UTF-8.
- **Separator: comma.** Quote a value that contains a comma or a quote, doubling the quote
  inside: `"YOU, ME AND THE RADIO"`, `"THE ""BEST"" OF"`.
- **Line endings:** either `\n` or `\r\n`.
- **First row: the column names.** Case does not matter (`Title` = `title`); spaces around
  names and values are trimmed. Column order does not matter.
- **Every row has as many fields as the header.** An empty value is an empty field (`,,`).
- **One song per row.** An ID may appear once per file.

## Columns

Six columns are required: `id`, `title`, `artist1`, `category`, `level`, `runtime`. All the
others are optional; leave out any you do not have.

A file that uses exactly these names imports directly. A column with any other name makes it a
file in another layout (see the end): the command line skips columns it cannot place, and
Utilities → Import asks what each one is. These names are understood as well: `artist`,
`artist 1` (artist1), `artist 2` (artist2), `song` (title), `year` (era), `length`, `duration`,
`time` (runtime), `composer`, `publisher`, `arranger`, `license`, `record #`, `record number`.

### Required

| Column | What it holds | Rule |
|---|---|---|
| `id` | Song ID | 1–7 letters or digits, stored upper case. Digits only unless the station's song ID type is alphanumeric (Utilities → Library utilities → Library parameters). |
| `title` | Title | 1–48 characters |
| `artist1` | Artist | 1–64 characters |
| `category` | Category code | One letter or digit; must already exist on the station. Lower case is accepted. |
| `level` | Level | 1, 2 or 3 |
| `runtime` | Length | `m:ss` (`3:30`, `12:05`) or whole seconds (`210`); not zero |

### Song card fields

| Column | Rule |
|---|---|
| `artist2` | Second artist, up to 64 characters |
| `album` | Up to 37 characters |
| `packet` | Packet number 0–9999 (0 = none). A packet holds songs of one category/level only. |
| `intro1`, `intro2`, `intro3` | Seconds, 0–999 |
| `ending` | Up to 4 characters (e.g. `C` cold, `F` fade) |
| `energy` | 1–5 |
| `mood` | 1–5 |
| `tempo` | Two letters from S, M, F (start and end: `MF`) |
| `texture` | Two digits 1–5 (`23`) |
| `bpm` | 1–250 |
| `sound_codes` | Up to 5 letters, none repeated (`RS`) |
| `roles` | Up to 2 upper-case letters, none repeated |
| `artist_groups` | Up to 2 letters, none repeated |
| `opener`, `era`, `type`, `pattern`, `media` | Up to 4 characters each (`era` is often a year: `1999`) |
| `daypart_grid` | 1–250; the grid must exist on the station |
| `percent_back` | 1–100; blank is 100 |
| `address` | Up to 24 characters (the station may label this field differently) |
| `packet_target` | 1–99; blank is 1 |
| `content` | `yes`/`y`/`1`/`x`, or `no`/`n`/`0`/blank |
| `key_chord` | Opening and closing chord, space between: `G# C#m`; one chord means both. Roots C, C#, D, D#, E, F, F#, G, G#, A, A#, B; `m` for minor, `M` or nothing for major. |

### Additional information (F6 on the card)

| Column | Rule |
|---|---|
| `artists` | Additional artists, up to 60 characters |
| `composers`, `publishers`, `arrangers` | Up to 60 characters each |
| `licence`, `record`, `country` | Up to 20 characters each |
| `label`, `promoter` | Up to 30 characters each |

### Chart (Alt-C on the card)

| Column | Rule |
|---|---|
| `this_week`, `last_week`, `weeks_on`, `weeks_at_peak`, `peak_position` | 1–99 |
| `peak_month` | 1–12 |
| `peak_year` | 1900–2999 |
| `year_end_rank` | 1–250 |
| `chart_note` | Up to 5 characters, no `\|` |
| `rotation` | Up to 6 characters, no `\|` |
| `chart_debut` | Date, `YYYY-MM-DD` |

### Research (Alt-R on the card)

| Column | Rule |
|---|---|
| `test_again` | Date, `YYYY-MM-DD` |
| `research_note` | Up to 60 characters |

The research scores themselves are entered on the card; they have no CSV column.

## What an import does

- **A new ID adds a song.** It is dated today and goes to the top of its category/level stack;
  several new songs keep their file order there.
- **An existing ID updates that song.** Only the columns in the file change; anything the file
  has no column for stays as it was. Notes, themes, future moves, the alternate category,
  research scores and play history are never touched by an import. A song whose category or
  level changes moves to the bottom of its new stack.
- **A blank value in a column the file does have clears that field** (for a required column,
  it rejects the row).
- **A row that breaks a rule is skipped and reported with its line number**; the other rows
  still import. The command line exits with status 3 when any row was rejected, 0 when none
  was.
- A song with an alternate category cannot be put in a packet.

The result reads: `songs: 3 added, 0 updated, 0 unchanged, 0 rejected`.

## Before importing

The categories (and any daypart grids) the songs use must exist first. Set them up on the
Music policy screens, or import a setup file: `juggler import setup FILE.toml` (Q-43).

## A file in another layout

A file with other column names (an export from another system, for example) does not need
editing. Utilities → Import shows each column with its first value and lets you say which
field it fills, or to skip it; the mapping is kept for the next file with the same header. On
the command line:

    juggler import songs FILE.csv --map "Song Title=title,Performer=artist1,Year=era,Notes="
        [--category C] [--level L] [--runtime M:SS] [--first-id N] [--featured]

- `--map` names the field for each column; an empty field (`Notes=`) skips that column.
- `--category`, `--level`, `--runtime` fill those fields for songs the file does not give.
- `--first-id N` numbers songs that have no ID, from N.
- `--featured` splits `TITLE F/ARTIST`, `feat.` and `ft.` into the second artist.
