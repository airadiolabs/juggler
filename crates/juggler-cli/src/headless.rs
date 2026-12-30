//! Headless subcommands: open the station file, compute a change set in memory, commit it
//! through the writer thread and flush.

use std::process::ExitCode;

use juggler_core::engine::{Range, RunOptions, Which};
use juggler_core::histmap::{Display, Selection, cell, history_map};
use juggler_core::station::RunRecord;
use juggler_core::*;
use juggler_store::{ChangeSink, Writer, import};

use crate::Args;
use crate::wallclock;

/// Default history map window: the station's log window around today (SPEC section 3).
const DAYS_BACK: i32 = 28;
const DAYS_AHEAD: i32 = 27;

fn open(args: &Args) -> Result<(StationState, Writer), String> {
    let path = args.station_path();
    juggler_store::open(&path, |e| {
        if let juggler_store::StoreEvent::Failed(_, e) = e {
            eprintln!("juggler: save failed: {e}");
        }
    })
    .map_err(|e| format!("{}: {e}", path.display()))
}

/// The mapping for a file in another layout: the kept or guessed one, with the options on top.
fn mapping(
    args: &Args,
    st: &juggler_core::StationState,
    header: &[String],
) -> Result<juggler_store::mapping::Mapping, String> {
    let mut m = juggler_store::mapping::Mapping::for_header(st, header);
    if let Some(map) = args.opt("--map") {
        for pair in map.split(',').filter(|p| !p.is_empty()) {
            let (col, field) = pair
                .split_once('=')
                .ok_or_else(|| format!("--map `{pair}`: COLUMN=field"))?;
            let i = header
                .iter()
                .position(|h| h.eq_ignore_ascii_case(col.trim()))
                .ok_or_else(|| format!("--map: the file has no column `{col}`"))?;
            let f = field.trim().to_ascii_lowercase();
            m.columns[i] = (!f.is_empty()).then_some(f);
        }
    }
    if let Some(c) = args.opt("--category") {
        m.category = Some(juggler_core::CatCode::parse(c)?);
    }
    if let Some(l) = args.opt("--level") {
        m.level = l.parse().map_err(|_| "--level is 1–3")?;
    }
    if let Some(r) = args.opt("--runtime") {
        m.runtime = Some(juggler_core::Runtime::parse(r).ok_or("--runtime is M:SS")?);
    }
    if let Some(n) = args.opt("--first-id") {
        m.first_id = Some(n.parse().map_err(|_| "--first-id is a number")?);
    }
    if args.flag("--featured") {
        m.featured = true;
    }
    m.check(st)?;
    Ok(m)
}

fn commit(mut w: Writer, cs: ChangeSet) -> Result<(), String> {
    if !cs.is_empty() {
        w.submit(cs);
    }
    w.close().map_err(|e| e.to_string())
}

fn date_opt(args: &Args, name: &str) -> Result<Option<Date>, String> {
    args.opt(name)
        .map(|v| Date::parse(v).ok_or_else(|| format!("{name} `{v}` is not YYYY-MM-DD")))
        .transpose()
}

pub fn import(args: &Args) -> Result<ExitCode, String> {
    let (Some(kind), Some(file)) = (args.words.get(1), args.words.get(2)) else {
        return Err("usage: juggler import setup FILE.toml | juggler import songs FILE.csv".into());
    };
    let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let (st, w) = open(args)?;
    match kind.as_str() {
        "setup" => {
            let cs = import::setup_toml(&st, &text)
                .map_err(|e| format!("{file}:\n  {}", e.join("\n  ")))?;
            let n = cs.changes.len();
            commit(w, cs)?;
            println!("setup applied: {n} changes");
            Ok(ExitCode::SUCCESS)
        }
        "songs" => {
            let header =
                juggler_store::mapping::header(&text).map_err(|e| format!("{file}: {e}"))?;
            let mapped = ["--map", "--category", "--level", "--runtime", "--first-id"]
                .iter()
                .any(|o| args.opt(o).is_some())
                || args.flag("--featured")
                || !juggler_store::mapping::is_plain(&header);
            let r = if mapped {
                let m = mapping(args, &st, &header)?;
                juggler_store::mapping::songs_mapped(&st, &text, &m, wallclock::today())
            } else {
                import::songs_csv(&st, &text, wallclock::today())
            }
            .map_err(|e| format!("{file}: {e}"))?;
            for (line, why) in &r.rejects {
                println!("{file}:{line}: rejected: {why}");
            }
            println!(
                "songs: {} added, {} updated, {} unchanged, {} rejected",
                r.added,
                r.updated,
                r.unchanged,
                r.rejects.len()
            );
            commit(
                w,
                juggler_core::report::track_moves(&st, r.changes, wallclock::today()),
            )?;
            Ok(if r.rejects.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(3)
            })
        }
        other => Err(format!(
            "usage: juggler import setup|songs FILE (not `{other}`)"
        )),
    }
}

pub fn schedule_cmd_range(args: &Args) -> Result<Range, String> {
    let from = args
        .opt("--from")
        .ok_or("usage: juggler schedule --from DATE[:HH] --to DATE[:HH]")?;
    let to = args
        .opt("--to")
        .ok_or("usage: juggler schedule --from DATE[:HH] --to DATE[:HH]")?;
    let from = DateHour::parse(from, 0)
        .ok_or_else(|| format!("--from `{from}` is not DATE or DATE:HH"))?;
    let to =
        DateHour::parse(to, 23).ok_or_else(|| format!("--to `{to}` is not DATE or DATE:HH"))?;
    Range::new(from, to)
}

pub fn schedule(args: &Args) -> Result<ExitCode, String> {
    let range = schedule_cmd_range(args)?;
    let seed = match args.opt("--seed") {
        Some(s) => s
            .parse()
            .map_err(|_| format!("--seed `{s}` is not a number"))?,
        None => wallclock::fresh_seed(),
    };
    let options = RunOptions {
        kick: !args.flag("--no-kick"),
        shuffle: !args.flag("--no-shuffle"),
    };
    let (st, w) = open(args)?;
    let started = wallclock::now();
    let r = juggler_core::engine::schedule(&st, range, &options, &mut SeededRng::new(seed));
    let c = r.counters;
    let mut cs = r.changes;
    cs.push(Change::PutRun(RunRecord {
        from: range.from,
        to: range.to,
        kick: options.kick,
        shuffle: options.shuffle,
        seed,
        scheduled: c.scheduled,
        unscheduled: c.unscheduled,
        started,
        ended: wallclock::now(),
    }));
    commit(w, cs)?;
    println!(
        "scheduled {} to {}: {} placed, {} left empty, {} hours generated, {} kicks, {} shuffles; seed {seed}",
        range.from, range.to, c.scheduled, c.unscheduled, c.hours_generated, c.kicks, c.shuffles
    );
    Ok(ExitCode::SUCCESS)
}

pub fn unschedule_cmd(args: &Args) -> Result<(Date, Date, Which), String> {
    let usage = "usage: juggler unschedule --from DATE --to DATE [--from-pass N | --category C]";
    let from = date_opt(args, "--from")?.ok_or(usage)?;
    let to = date_opt(args, "--to")?.ok_or(usage)?;
    let which = match (args.opt("--from-pass"), args.opt("--category")) {
        (Some(_), Some(_)) => return Err(usage.into()),
        (Some(n), None) => Which::FromPass(
            n.parse()
                .map_err(|_| format!("--from-pass `{n}` is not a number"))?,
        ),
        (None, Some(c)) => Which::Category(CatCode::parse(c)?),
        (None, None) => Which::FromPass(1),
    };
    Ok((from, to, which))
}

pub fn unschedule(args: &Args) -> Result<ExitCode, String> {
    let (from, to, which) = unschedule_cmd(args)?;
    let (st, w) = open(args)?;
    let cs = juggler_core::engine::unschedule(&st, from, to, which)?;
    let removed_hours = cs
        .changes
        .iter()
        .filter(|c| matches!(c, Change::RemoveHour(_)))
        .count();
    commit(w, cs)?;
    println!(
        "unscheduled {from} to {to} ({which:?}); {removed_hours} hours returned to ungenerated"
    );
    Ok(ExitCode::SUCCESS)
}

pub fn histmap(args: &Args) -> Result<ExitCode, String> {
    let ids = |s: &str| -> Result<Vec<SongId>, String> { s.split(',').map(SongId::new).collect() };
    let sel = if let Some(id) = args.opt("--id") {
        Selection::Song(SongId::new(id)?)
    } else if let Some(list) = args.opt("--ids") {
        Selection::Ids(ids(list)?)
    } else if let Some(a) = args.opt("--artist") {
        Selection::Artist(a.to_string())
    } else if let Some(t) = args.opt("--title") {
        Selection::Title(t.to_string())
    } else if let Some(c) = args.opt("--category") {
        let level = args
            .opt("--level")
            .map(|l| l.parse::<u8>().map_err(|_| format!("--level `{l}` is 1–3")))
            .transpose()?;
        Selection::Category {
            cat: CatCode::parse(c)?,
            level,
        }
    } else {
        return Err(
            "usage: juggler histmap needs --id, --ids, --artist, --title or --category".into(),
        );
    };
    let today = wallclock::today();
    let from = date_opt(args, "--from")?.unwrap_or(today.add_days(-DAYS_BACK));
    let to = date_opt(args, "--to")?.unwrap_or(today.add_days(DAYS_AHEAD));
    let display = if args.flag("--individual") {
        Display::Individual
    } else {
        Display::Combined
    };
    let (st, w) = open(args)?;
    w.close().map_err(|e| e.to_string())?;
    let map = history_map(&st, &sel, from, to, display);
    if args.flag("--json") {
        println!("{}", map.to_json());
        return Ok(ExitCode::SUCCESS);
    }
    for m in &map.maps {
        let names: Vec<String> = m.songs.iter().map(|s| s.to_string()).collect();
        println!(
            "songs: {}",
            if names.is_empty() {
                "(none)".into()
            } else {
                names.join(" ")
            }
        );
        println!("                0         1         2");
        println!("                012345678901234567890123");
        for (d, row) in &m.rows {
            let cells: String = row.iter().map(|&n| cell(n)).collect();
            println!("{d} {}  {cells}|", &d.weekday().short()[..2]);
        }
        println!();
    }
    Ok(ExitCode::SUCCESS)
}

pub fn verify(args: &Args) -> Result<ExitCode, String> {
    let (st, w) = open(args)?;
    w.close().map_err(|e| e.to_string())?;
    let problems = st.verify();
    if problems.is_empty() {
        println!(
            "ok: {} songs, {} categories, {} clocks, {} generated hours, {} stacks",
            st.library.len(),
            st.policy.categories.len(),
            st.clocks.len(),
            st.log.len(),
            st.stacks.len()
        );
        Ok(ExitCode::SUCCESS)
    } else {
        for p in &problems {
            println!("{p}");
        }
        Ok(ExitCode::FAILURE)
    }
}

pub fn audit(args: &Args) -> Result<ExitCode, String> {
    let usage = "usage: juggler audit --date DATE [--position HH:N]";
    let date = date_opt(args, "--date")?.ok_or(usage)?;
    let only = match args.opt("--position") {
        Some(p) => {
            let (h, n) = p.split_once(':').ok_or(usage)?;
            let h: u8 = h.parse().map_err(|_| usage)?;
            let n: u8 = n.parse().map_err(|_| usage)?;
            Some((h, n.checked_sub(1).ok_or("positions are numbered from 1")?))
        }
        None => None,
    };
    let (st, w) = open(args)?;
    w.close().map_err(|e| e.to_string())?;
    let empty = juggler_core::rules::PriorityList::default();
    let mut shown = 0;
    for ((at, pos), a) in st
        .audits
        .range((DateHour::new(date, 0), 0)..=(DateHour::new(date, 23), u8::MAX))
    {
        if only.is_some_and(|(h, n)| h != at.hour || n != *pos) {
            continue;
        }
        let key = a.key.map(|k| k.to_string()).unwrap_or_else(|| "?".into());
        println!(
            "{at} position {} ({key}, pass {}, depth {})",
            pos + 1,
            a.pass,
            a.depth
        );
        // The list of the policy in force at that hour.
        let list = a
            .key
            .and_then(|k| st.policy.at(*at).priorities.get(&k.cat))
            .unwrap_or(&empty);
        for line in juggler_core::engine::audit_rounds(a, list) {
            println!("{line}");
        }
        shown += 1;
    }
    if shown == 0 {
        println!(
            "no audit records for {date}{}",
            if only.is_some() {
                " at that position"
            } else {
                ""
            }
        );
    }
    Ok(ExitCode::SUCCESS)
}

pub fn export(args: &Args) -> Result<ExitCode, String> {
    let usage = "usage: juggler export log --date DATE [--format csv|json] [--out DIR]\n       juggler export plays --from DATE --to DATE [--out DIR]";
    if args.words.get(1).map(String::as_str) == Some("plays") {
        // Every song played, for rights returns (SPEC section 32).
        let from = date_opt(args, "--from")?.ok_or(usage)?;
        let to = date_opt(args, "--to")?.ok_or(usage)?;
        if to < from {
            return Err("--to comes before --from".into());
        }
        let (st, w) = open(args)?;
        w.close().map_err(|e| e.to_string())?;
        let text = juggler_store::export::plays(&st, from, to);
        match args.opt("--out") {
            Some(dir) => {
                let path = std::path::Path::new(dir)
                    .join(juggler_store::export::plays_file_name(&st, from, to));
                std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
                println!("wrote {}", path.display());
            }
            None => print!("{text}"),
        }
        return Ok(ExitCode::SUCCESS);
    }
    if args.words.get(1).map(String::as_str) != Some("log") {
        return Err(usage.into());
    }
    let date = date_opt(args, "--date")?.ok_or(usage)?;
    let format = match args.opt("--format").unwrap_or("csv") {
        "csv" => juggler_store::export::Format::Csv,
        "json" => juggler_store::export::Format::Json,
        other => return Err(format!("--format `{other}`: csv or json")),
    };
    let (st, w) = open(args)?;
    w.close().map_err(|e| e.to_string())?;
    let text = juggler_store::export::day(&st, date, format);
    match args.opt("--out") {
        Some(dir) => {
            let path =
                std::path::Path::new(dir).join(juggler_store::export::file_name(&st, date, format));
            std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
            println!("wrote {}", path.display());
        }
        None => print!("{text}"),
    }
    Ok(ExitCode::SUCCESS)
}

/// `juggler serve`: the HTTP API, and with `--share` the station itself, without a window. One
/// loop on this thread owns the state, as the app's event loop does: API requests, the store's
/// reports and joined programs' change sets are handled in arrival order; an as-run is answered
/// once its change set is on disk (SPEC sections 18 and 22, rule 10).
pub fn serve(args: &Args) -> Result<ExitCode, String> {
    use std::sync::{Arc, Mutex};
    enum Ev {
        Api(juggler_api::Call),
        Store(juggler_store::StoreEvent),
        Owner(juggler_share::ToOwner),
    }
    let path = args.station_path();
    let (tx, rx) = std::sync::mpsc::channel::<Ev>();
    let send = Arc::new(Mutex::new(tx));
    let store_tx = send.clone();
    let (st, mut w) = juggler_store::open(&path, move |e| {
        if let Ok(t) = store_tx.lock() {
            let _ = t.send(Ev::Store(e));
        }
    })
    .map_err(|e| format!("{}: {e}", path.display()))?;
    let addr = args.opt("--api").unwrap_or(juggler_api::DEFAULT_ADDR);
    let api_tx = send.clone();
    let post: juggler_api::Post = Arc::new(move |c| {
        if let Ok(t) = api_tx.lock() {
            let _ = t.send(Ev::Api(c));
        }
    });
    let server = juggler_api::serve(addr, crate::api_token(args), post)?;
    eprintln!("juggler: API on http://{} (Ctrl-C stops)", server.addr);
    let mut hub = None;
    let _listener = match args.opt("--share") {
        Some(addr) => {
            let share_tx = send.clone();
            let token = crate::share_token(args);
            let l = juggler_share::listen(
                addr,
                token.clone(),
                !st.users.is_empty(),
                Arc::new(move |e| {
                    if let Ok(t) = share_tx.lock() {
                        let _ = t.send(Ev::Owner(e));
                    }
                }),
            )?;
            eprintln!("juggler: sharing on {}", l.addr);
            w.advertise(Some(&juggler_store::Shared {
                addr: l.addr.to_string(),
                token,
            }))
            .map_err(|e| e.to_string())?;
            hub = Some(juggler_share::Hub::new(&crate::user(args)));
            Some(l)
        }
        None => None,
    };
    let mut st = Arc::new(st);
    let mut pending: Vec<(u64, juggler_api::Pending)> = Vec::new();
    for ev in rx {
        match ev {
            Ev::Api(call) => {
                let busy = hub.as_ref().and_then(|h: &juggler_share::Hub| h.busy());
                let Some((cs, p)) = juggler_api::answer(call, &st, busy) else {
                    continue;
                };
                Arc::make_mut(&mut st).apply(&cs);
                if let Some(h) = hub.as_mut() {
                    h.local(&cs);
                }
                pending.push((w.submit(cs), p));
            }
            Ev::Owner(ev) => {
                let Some(h) = hub.as_mut() else { continue };
                if let Some((session, seq, set)) = h.handle(ev, &st) {
                    Arc::make_mut(&mut st).apply(&set);
                    let n = w.submit(set.clone());
                    h.taken(session, seq, set, n);
                }
            }
            Ev::Store(e) => {
                let (n, failed) = match &e {
                    juggler_store::StoreEvent::Committed(n) => (*n, None),
                    juggler_store::StoreEvent::Failed(n, why) => (*n, Some(why.as_str())),
                    _ => continue,
                };
                if let Some(h) = hub.as_mut() {
                    h.saved(n, failed);
                }
                let (done, wait): (Vec<_>, Vec<_>) =
                    pending.drain(..).partition(|(seq, _)| *seq <= n);
                pending = wait;
                for (_, p) in done {
                    match failed {
                        None => p.saved(),
                        Some(why) => p.failed(why),
                    }
                }
            }
        }
    }
    w.close().map_err(|e| e.to_string())?;
    Ok(ExitCode::SUCCESS)
}

/// Open the station with its store events on a channel.
fn open_with_events(
    args: &Args,
) -> Result<
    (
        StationState,
        Writer,
        std::sync::mpsc::Receiver<juggler_store::StoreEvent>,
    ),
    String,
> {
    let path = args.station_path();
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let (st, w) = juggler_store::open(&path, move |e| {
        if let Ok(t) = tx.lock() {
            let _ = t.send(e);
        }
    })
    .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((st, w, rx))
}

/// `juggler backup [--to DIR]` (SPEC section 24).
pub fn backup(args: &Args) -> Result<ExitCode, String> {
    let (st, mut w, rx) = open_with_events(args)?;
    let dir = args
        .opt("--to")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            st.settings
                .get("backup_dir")
                .filter(|d| !d.is_empty())
                .map(Into::into)
        })
        .unwrap_or_else(|| crate::data_dir().join("backups"));
    let keep = st
        .settings
        .get("backup_keep")
        .and_then(|k| k.parse().ok())
        .unwrap_or(5);
    let now = wallclock::now();
    let stamp = format!("{}-{}", &now[..10], now[11..16].replace(':', ""));
    w.backup(juggler_store::files::BackupPlan {
        dir,
        calls: st.info.call_letters.clone(),
        stamp,
        keep,
    });
    let result = loop {
        match rx.recv() {
            Ok(juggler_store::StoreEvent::BackedUp(r)) => break r,
            Ok(_) => {}
            Err(_) => break Err("the store stopped".into()),
        }
    };
    let path = result?;
    w.submit(ChangeSet::one(Change::PutSetting {
        key: "last_backup".into(),
        value: now.replace('T', " ").chars().take(16).collect(),
    }));
    w.close().map_err(|e| e.to_string())?;
    println!("{}", path.display());
    Ok(ExitCode::SUCCESS)
}

/// `juggler restore FILE` (SPEC section 24).
pub fn restore(args: &Args) -> Result<ExitCode, String> {
    let file = args
        .words
        .get(1)
        .ok_or("usage: juggler restore FILE")?
        .clone();
    let (_, mut w, rx) = open_with_events(args)?;
    let u = juggler_store::files::unpack(std::path::Path::new(&file), &args.station_path())?;
    w.restore(u.path);
    let result = loop {
        match rx.recv() {
            Ok(juggler_store::StoreEvent::Restored(r)) => break r,
            Ok(_) => {}
            Err(_) => break Err("the store stopped".into()),
        }
    };
    let st = result?;
    w.close().map_err(|e| e.to_string())?;
    println!(
        "restored {} from {file}",
        if st.info.call_letters.is_empty() {
            "the station"
        } else {
            &st.info.call_letters
        }
    );
    Ok(ExitCode::SUCCESS)
}
