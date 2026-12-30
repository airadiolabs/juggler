//! `juggler`: opens the JUGGLER window on a station file, plus headless subcommands.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use juggler_ui::{App, Keymap, Mode, Theme};

mod desktop;
mod headless;
mod wallclock;

const USAGE: &str = "\
JUGGLER

usage:
  juggler [options]                     open the app: the station, or the station list when
                                      there are several
  juggler stations                      open the app on the station list
  juggler backup [--to DIR]             back up the station (default $XDG_DATA_HOME/juggler/backups)
  juggler restore FILE                  replace the station with a backup
  juggler doctor [options]              report which classic keys reach the app on this desktop
  juggler check                         validate the keymap and theme, then exit
  juggler import setup FILE.toml        categories, clocks, breaknotes, assignment (Q-43)
  juggler import songs FILE.csv         import or update songs; rejects are listed by line
        [--map COLUMN=field,COLUMN=,…] [--category C] [--level L] [--runtime M:SS]
        [--first-id N] [--featured]     a file in another layout (SPEC section 28)
  juggler schedule --from DATE[:HH] --to DATE[:HH] [--seed N] [--no-kick] [--no-shuffle]
  juggler unschedule --from DATE --to DATE [--from-pass N | --category C]
  juggler histmap (--id ID | --ids ID,ID | --artist NAME | --title TITLE | --category C [--level L])
                [--from DATE --to DATE] [--individual] [--json]
  juggler audit --date DATE [--position HH:N]   why each position got its song
  juggler export log --date DATE [--format csv|json] [--out DIR]   one day's log
  juggler export plays --from DATE --to DATE [--out DIR]   every song played, as CSV
  juggler verify                        check the station file's invariants
  juggler install-desktop               add JUGGLER and its icon to the desktop's app grid
  juggler serve [--api ADDR] [--share [ADDR]]   serve the HTTP API, and share the station, without
                                      a window

DATE is YYYY-MM-DD.

options:
  --station PATH     station file (default: $XDG_DATA_HOME/juggler/station.juggler)
  --keymap PATH      user keymap overrides on top of the classic profile
  --theme PATH       theme file (default: the built-in classic theme)
  --columns N        text screen width: 80 (default), 100, 120, 160 or 200 columns;
                     the rows follow and the text fills the screen
  --windowed         start in a window instead of full screen
  --kiosk            running as its own session under a kiosk compositor
  --classic-keys     ask the desktop to pass Alt-F4 and similar keys through
                     (GNOME withholds keyboard focus for about two seconds at start)
  --latency-log PATH write per-key latency to PATH on exit
  --api [ADDR]       serve the HTTP API beside the window (default 127.0.0.1:8640)
  --api-token TOKEN  require this bearer token (or set JUGGLER_API_TOKEN); without
                     one the API listens on loopback addresses only
  --share [ADDR]     share the station so others can join (default 0.0.0.0:8641)
  --share-token T    the token joiners must give (or set JUGGLER_SHARE_TOKEN); without
                     one the station is shared on loopback addresses only
  --join HOST:PORT   work on a station another JUGGLER shares
  --user NAME        the name others see (default: the login name)
";

/// Flags that take no value.
const SWITCHES: &[&str] = &[
    "--no-kick",
    "--no-shuffle",
    "--individual",
    "--json",
    "--featured",
];

pub struct Args {
    pub words: Vec<String>,
    pub station: Option<PathBuf>,
    keymap: Option<PathBuf>,
    theme: Option<PathBuf>,
    window: juggler_window::Options,
    /// Subcommand options: `--name value`, or `--name` for switches.
    pub opts: BTreeMap<String, String>,
}

impl Args {
    pub fn opt(&self, name: &str) -> Option<&str> {
        self.opts.get(name).map(String::as_str)
    }
    pub fn flag(&self, name: &str) -> bool {
        self.opts.contains_key(name)
    }
    pub fn station_path(&self) -> PathBuf {
        self.station.clone().unwrap_or_else(default_station)
    }
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        words: Vec::new(),
        station: None,
        keymap: None,
        theme: None,
        window: Default::default(),
        opts: BTreeMap::new(),
    };
    let mut it = std::env::args().skip(1).peekable();
    while let Some(arg) = it.next() {
        // `--api` and `--share` take an optional address.
        if arg == "--api" || arg == "--share" {
            let addr = match it.peek() {
                Some(v) if !v.starts_with("--") && v.contains(':') => it.next().unwrap(),
                _ if arg == "--share" => juggler_share::DEFAULT_ADDR.to_string(),
                _ => juggler_api::DEFAULT_ADDR.to_string(),
            };
            a.opts.insert(arg, addr);
            continue;
        }
        let mut val = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--station" => a.station = Some(val("--station")?.into()),
            "--keymap" => a.keymap = Some(val("--keymap")?.into()),
            "--theme" => a.theme = Some(val("--theme")?.into()),
            "--columns" => {
                a.window.columns = val("--columns")?
                    .parse()
                    .ok()
                    .filter(|n| juggler_window::COLUMNS.contains(n))
                    .ok_or("--columns is 80, 100, 120, 160 or 200")?
            }
            "--latency-log" => a.window.latency_log = Some(val("--latency-log")?.into()),
            "--windowed" => a.window.windowed = true,
            "--kiosk" => a.window.kiosk = true,
            "--classic-keys" => a.window.classic_keys = true,
            "-h" | "--help" => return Err(String::new()),
            s if SWITCHES.contains(&s) => {
                a.opts.insert(s.to_string(), String::new());
            }
            s if s.starts_with("--") => {
                let v = val(s)?;
                a.opts.insert(s.to_string(), v);
            }
            w => a.words.push(w.to_string()),
        }
    }
    Ok(a)
}

/// `$XDG_DATA_HOME`, else the system's place for program data: `%APPDATA%` on Windows,
/// `~/Library/Application Support` on macOS, `~/.local/share` elsewhere.
pub fn data_home() -> PathBuf {
    let home = |rest: &str| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(rest));
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            if cfg!(windows) {
                std::env::var_os("APPDATA").map(PathBuf::from)
            } else if cfg!(target_os = "macos") {
                home("Library/Application Support")
            } else {
                home(".local/share")
            }
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

/// `$XDG_DATA_HOME/juggler`.
pub fn data_dir() -> PathBuf {
    data_home().join("juggler")
}

fn default_station() -> PathBuf {
    // Q-41 default: one default station file in the user's data directory.
    data_dir().join("station.juggler")
}

/// Load the keymap and theme, reporting every problem before any window opens (SPEC 4).
fn load_config(a: &Args) -> Result<(Keymap, Theme), String> {
    let read =
        |p: &PathBuf| std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()));
    let user = a.keymap.as_ref().map(read).transpose()?;
    let keymap = Keymap::load(juggler_ui::keymap::CLASSIC, user.as_deref());
    let theme = match &a.theme {
        Some(p) => Theme::load(&read(p)?),
        None => Ok(Theme::classic()),
    };
    match (keymap, theme) {
        (Ok(k), Ok(t)) => Ok((k, t)),
        (k, t) => {
            let mut errs = Vec::new();
            if let Err(e) = k {
                errs.extend(e);
            }
            if let Err(e) = t {
                errs.extend(e);
            }
            Err(errs.join("\n"))
        }
    }
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("juggler: {e}\n");
            }
            eprint!("{USAGE}");
            return if e.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(2)
            };
        }
    };
    // Q-163: the first start after the rename moves the earlier data folder.
    match juggler_store::earlier::adopt(&data_home()) {
        Ok(Some(dir)) => eprintln!("juggler: moved your stations to {}", dir.display()),
        Ok(None) => {}
        Err(e) => {
            eprintln!("juggler: {e}");
            return ExitCode::FAILURE;
        }
    }
    let cmd = args.words.first().cloned();
    let headless = match cmd.as_deref() {
        Some("import") => Some(headless::import(&args)),
        Some("schedule") => Some(headless::schedule(&args)),
        Some("unschedule") => Some(headless::unschedule(&args)),
        Some("histmap") => Some(headless::histmap(&args)),
        Some("verify") => Some(headless::verify(&args)),
        Some("audit") => Some(headless::audit(&args)),
        Some("export") => Some(headless::export(&args)),
        Some("serve") => Some(headless::serve(&args)),
        Some("backup") => Some(headless::backup(&args)),
        Some("restore") => Some(headless::restore(&args)),
        Some("install-desktop") => Some(desktop::install()),
        _ => None,
    };
    if let Some(result) = headless {
        return match result {
            Ok(code) => code,
            Err(e) => {
                eprintln!("juggler: {e}");
                ExitCode::from(if e.starts_with("usage") { 2 } else { 1 })
            }
        };
    }
    let (keymap, theme) = match load_config(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("juggler: configuration errors:\n{e}");
            return ExitCode::from(2);
        }
    };
    match cmd.as_deref() {
        None | Some("stations") => run_app(&args, keymap, theme),
        Some("doctor") => run_doctor(&args, keymap, theme),
        Some("check") => {
            println!("keymap and theme are valid");
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("juggler: unknown command `{other}`\n");
            eprint!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn env(station: &std::path::Path) -> juggler_ui::Env {
    juggler_ui::Env {
        dir: station
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| ".".into()),
        today: wallclock::today(),
        now: std::sync::Arc::new(wallclock::now),
        seed: wallclock::fresh_seed(),
        data: data_dir(),
        station_path: Some(station.to_path_buf()),
        opener: None,
        policy: 1,
        field_order: None,
    }
}

/// The API token from `--api-token` or `JUGGLER_API_TOKEN`.
pub fn api_token(args: &Args) -> Option<String> {
    args.opt("--api-token")
        .map(str::to_string)
        .or_else(|| std::env::var("JUGGLER_API_TOKEN").ok())
        .filter(|t| !t.is_empty())
}

/// The share token from `--share-token` or `JUGGLER_SHARE_TOKEN`.
pub fn share_token(args: &Args) -> Option<String> {
    args.opt("--share-token")
        .map(str::to_string)
        .or_else(|| std::env::var("JUGGLER_SHARE_TOKEN").ok())
        .filter(|t| !t.is_empty())
}

pub fn user(args: &Args) -> String {
    args.opt("--user")
        .map(str::to_string)
        .unwrap_or_else(juggler_share::default_user)
}

/// Opens stations for the window: the store with its events posted to the loop, joining when
/// the owner shares the file, and the station list's bookkeeping (SPEC sections 22 and 24).
struct Opener {
    post: juggler_ui::Post,
    user: String,
    /// The share token, for joining (Q-111).
    token: Option<String>,
}

impl Opener {
    fn store_events(&self) -> impl FnMut(juggler_store::StoreEvent) + Send + 'static {
        let p = self.post.clone();
        move |ev| {
            p(match ev {
                juggler_store::StoreEvent::Committed(n) => juggler_ui::Event::Saved(n),
                juggler_store::StoreEvent::Failed(n, e) => juggler_ui::Event::SaveFailed(n, e),
                other => juggler_ui::Event::Store(other),
            })
        }
    }

    fn join(
        &self,
        addr: &str,
        user: &str,
        token: Option<&str>,
        password: Option<&str>,
    ) -> Result<juggler_ui::screen::Opened, String> {
        let p = self.post.clone();
        let journal = juggler_share::client::journal_path(&data_dir(), addr);
        let j = juggler_share::join(
            addr,
            user,
            token,
            password,
            &journal,
            std::sync::Arc::new(move |e| p(juggler_ui::Event::Joined(e))),
        )
        .map_err(|e| format!("joining {addr}: {e}"))?;
        if j.replayed > 0 {
            eprintln!("juggler: sent {} change sets from the journal", j.replayed);
        }
        let claim = j.link.claimer();
        Ok(juggler_ui::screen::Opened {
            path: std::path::PathBuf::from(addr),
            station: j.station,
            sink: Box::new(j.link),
            share: juggler_ui::app::Share::Joined {
                session: j.session,
                seats: j.seats,
                claim: Box::new(claim),
                unacked: Vec::new(),
            },
        })
    }

    /// Open a station file, or join it if its owner shares it; note it on the station list.
    fn open_file(
        &self,
        path: &std::path::Path,
    ) -> Result<(juggler_ui::screen::Opened, Option<juggler_store::Writer>), String> {
        match juggler_store::open(path, self.store_events()) {
            Ok((st, w)) => {
                remember(path, &st);
                Ok((
                    juggler_ui::screen::Opened {
                        path: path.to_path_buf(),
                        station: st,
                        sink: Box::new(NullSink),
                        share: juggler_ui::app::Share::Alone,
                    },
                    Some(w),
                ))
            }
            Err(juggler_store::StoreError::InUse(Some(s))) => self
                .join(&s.addr, &self.user, s.token.as_deref(), None)
                .map(|o| (o, None)),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }
}

/// Note on the station list that a station was opened now.
fn remember(path: &std::path::Path, st: &juggler_core::StationState) {
    let file = juggler_store::stations::registry_path(&data_dir());
    if let Ok(mut reg) = juggler_store::stations::Registry::load(&file) {
        let now: String = wallclock::now()
            .replace('T', " ")
            .chars()
            .take(16)
            .collect();
        reg.used(path, &st.info.call_letters, &st.info.slogan, &now);
        let _ = reg.save(&file);
    }
}

impl juggler_ui::screen::Opener for Opener {
    fn open(&self, path: &std::path::Path) -> Result<juggler_ui::screen::Opened, String> {
        let (mut o, w) = self.open_file(path)?;
        if let Some(w) = w {
            o.sink = Box::new(w);
        }
        Ok(o)
    }
    fn join(
        &self,
        addr: &str,
        user: &str,
        password: &str,
    ) -> Result<juggler_ui::screen::Opened, String> {
        Opener::join(self, addr, user, self.token.as_deref(), Some(password))
    }
}

/// What the window starts on (SPEC section 24, Q-115).
enum Start {
    Join(String, Option<String>),
    File(PathBuf),
    List,
}

fn start(args: &Args) -> Start {
    if let Some(a) = args.opt("--join") {
        return Start::Join(a.to_string(), share_token(args));
    }
    if let Some(p) = &args.station {
        return Start::File(p.clone());
    }
    if args.words.first().map(String::as_str) == Some("stations") {
        return Start::List;
    }
    let reg = juggler_store::stations::Registry::load(&juggler_store::stations::registry_path(
        &data_dir(),
    ))
    .unwrap_or_default();
    match reg.entries.as_slice() {
        // Q-41: the default station, created on first start.
        [] => Start::File(default_station()),
        // With one station the program opens straight in.
        [one] if !one.archived => Start::File(one.path.clone()),
        _ => Start::List,
    }
}

fn run_app(args: &Args, keymap: Keymap, theme: Theme) -> ExitCode {
    let start = start(args);
    let mut open_error = None;
    let mut api = None;
    let mut api_error = None;
    let mut listener = None;
    let result = juggler_window::run(args.window.clone(), |post| {
        let user = user(args);
        let opener = std::sync::Arc::new(Opener {
            post: post.clone(),
            user: user.clone(),
            token: share_token(args),
        });
        let jobs = Box::new(juggler_ui::ThreadJobs { post: post.clone() });
        let blank = |path: &std::path::Path| {
            let mut e = env(path);
            e.opener = Some(opener.clone());
            e
        };
        let (opened, writer, path) = match &start {
            Start::List => (None, None, default_station()),
            Start::Join(addr, token) => match opener.join(addr, &user, token.as_deref(), None) {
                Ok(o) => (Some(o), None, default_station()),
                Err(e) => {
                    open_error = Some(e);
                    (None, None, default_station())
                }
            },
            Start::File(p) => match opener.open_file(p) {
                Ok((o, w)) => (Some(o), w, p.clone()),
                Err(e) => {
                    open_error = Some(e);
                    (None, None, p.clone())
                }
            },
        };
        let mut env = blank(&path);
        let Some(mut o) = opened else {
            let mut app = App::new(
                keymap,
                theme,
                Default::default(),
                Box::new(NullSink),
                jobs,
                env,
                Mode::Normal,
            );
            if matches!(start, Start::List) {
                app.start_on_list();
            }
            // The shared station wants a name and password: ask for them (SPEC section 34).
            if let Start::Join(addr, _) = &start
                && open_error
                    .as_deref()
                    .is_some_and(|e| e.contains("name and password"))
            {
                open_error = None;
                app.start_on_join(addr, &user);
            }
            return app;
        };
        let joined = matches!(o.share, juggler_ui::app::Share::Joined { .. });
        if joined {
            env.station_path = None;
        }
        // Share: listen, and say in the lock file how to join (Q-111).
        let mut hub = None;
        if let Some(mut w) = writer {
            if let Some(addr) = args.opt("--share") {
                let p = post.clone();
                let token = share_token(args);
                match juggler_share::listen(
                    addr,
                    token.clone(),
                    !o.station.users.is_empty(),
                    std::sync::Arc::new(move |e| p(juggler_ui::Event::Owner(e))),
                ) {
                    Ok(l) => {
                        eprintln!("juggler: sharing on {}", l.addr);
                        let _ = w.advertise(Some(&juggler_store::Shared {
                            addr: l.addr.to_string(),
                            token,
                        }));
                        hub = Some(juggler_share::Hub::new(&user));
                        listener = Some(l);
                    }
                    Err(e) => api_error = Some(format!("share: {e}")),
                }
            }
            o.sink = Box::new(w);
        }
        // The API posts its requests into the event loop like any other event (SPEC 18).
        if let Some(addr) = args.opt("--api") {
            let p = post.clone();
            let api_post: juggler_api::Post =
                std::sync::Arc::new(move |call| p(juggler_ui::Event::Api(call)));
            match juggler_api::serve(addr, api_token(args), api_post) {
                Ok(s) => {
                    eprintln!("juggler: API on http://{}", s.addr);
                    api = Some(s);
                }
                Err(e) => api_error = Some(e),
            }
        }
        let mut app = App::new(keymap, theme, o.station, o.sink, jobs, env, Mode::Normal);
        match hub {
            Some(h) => app.set_share(juggler_ui::app::Share::Owner(h)),
            None => app.set_share(o.share),
        }
        app.startup();
        app
    });
    drop(listener);
    drop(api);
    if let Some(e) = api_error {
        eprintln!("juggler: API: {e}");
    }
    if let Some(e) = open_error {
        eprintln!("juggler: {e}");
        return ExitCode::FAILURE;
    }
    match result {
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("juggler: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run_doctor(args: &Args, keymap: Keymap, theme: Theme) -> ExitCode {
    let result = juggler_window::run(args.window.clone(), |post| {
        let jobs = Box::new(juggler_ui::ThreadJobs { post });
        App::new(
            keymap,
            theme,
            Default::default(),
            Box::new(NullSink),
            jobs,
            env(std::path::Path::new(".")),
            Mode::Doctor,
        )
    });
    match result {
        Ok(app) => {
            let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
            let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
            println!(
                "session: {session} {desktop}; classic keys requested: {}",
                args.window.classic_keys
            );
            print!("{}", app.doctor_report().unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("juggler: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Used when there is nothing to save (the doctor) or the station file could not be opened.
struct NullSink;

impl juggler_store::ChangeSink for NullSink {
    fn submit(&mut self, _: juggler_core::ChangeSet) -> u64 {
        0
    }
    fn flush(&mut self) {}
}
