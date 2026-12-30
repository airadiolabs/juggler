//! The joined side: get the station from its owner, send change sets to it and hear everyone
//! else's. When the owner goes away, change sets go to a journal on this computer instead, and
//! the next join sends them first (Q-114).

use std::io::{BufReader, BufWriter};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use juggler_core::share::{Area, Seat};
use juggler_core::{ChangeSet, Date, StationState};
use juggler_store::ChangeSink;

use crate::{Down, DownOwned, PROTOCOL, Up, read_frame, write_frame};

/// What a joined program's loop hears, in arrival order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToClient {
    /// The owner took our set `n`, in its order.
    Applied(u64),
    /// Our sets up to `n` are saved: on the owner's disk, or in the journal once it is gone.
    Saved(u64),
    Failed(u64, String),
    /// Someone else's change set.
    Remote(ChangeSet),
    Seats(Vec<Seat>),
    /// The area just entered conflicts with someone who entered at the same moment.
    Refused(String),
    /// The owner is gone; later edits go to the journal.
    Lost(String),
}

pub type Post = Arc<dyn Fn(ToClient) + Send + Sync>;

/// A joined station.
pub struct Joined {
    pub session: u32,
    pub station: StationState,
    pub seats: Vec<Seat>,
    pub link: Link,
    /// Change sets sent from the journal before the program started.
    pub replayed: usize,
}

/// How long the owner has to send the station and to take the journal.
const WAIT: Duration = Duration::from_secs(60);
/// How long an exit waits for the owner to save what is in flight.
const EXIT_WAIT: Duration = Duration::from_secs(10);

fn read_journal(path: &Path) -> Vec<ChangeSet> {
    let Ok(f) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let mut r = BufReader::new(f);
    let mut out = Vec::new();
    // A torn last frame (power cut while appending) was never reported saved; stop there.
    while let Ok(cs) = read_frame::<ChangeSet>(&mut r) {
        out.push(cs);
    }
    out
}

fn append_journal(path: &Path, sets: &[&ChangeSet]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    for cs in sets {
        write_frame(&mut f, cs)?;
    }
    f.sync_all()
}

/// Join the station shared on `addr`. Blocks until the station has arrived and the journal, if
/// any, is saved by the owner; after that nothing waits on the network.
pub fn join(
    addr: &str,
    user: &str,
    token: Option<&str>,
    password: Option<&str>,
    journal: &Path,
    post: Post,
) -> Result<Joined, String> {
    let sock = addr
        .to_socket_addrs()
        .map_err(|e| format!("{addr}: {e}"))?
        .next()
        .ok_or_else(|| format!("{addr}: no address"))?;
    let s = TcpStream::connect_timeout(&sock, Duration::from_secs(10))
        .map_err(|e| format!("{addr}: {e}"))?;
    let _ = s.set_nodelay(true);
    let _ = s.set_read_timeout(Some(WAIT));
    let mut r = BufReader::new(s.try_clone().map_err(|e| e.to_string())?);
    let mut w = BufWriter::new(s);
    let io = |e: std::io::Error| format!("{addr}: {e}");
    write_frame(
        &mut w,
        &Up::Hello {
            protocol: PROTOCOL,
            schema: juggler_store::SCHEMA_VERSION,
            user: user.into(),
            token: token.map(str::to_string),
            password: password.map(str::to_string),
        },
    )
    .map_err(io)?;
    let (session, mut station, mut seats) = match read_frame::<DownOwned>(&mut r).map_err(io)? {
        Down::Welcome {
            session,
            station,
            seats,
        } => (session, station, seats),
        Down::Refused(why) => return Err(why),
        _ => return Err(format!("{addr}: an unexpected first answer")),
    };
    // The journal goes first, applied in the owner's order among whatever else arrives.
    let pending = read_journal(journal);
    for (i, set) in pending.iter().enumerate() {
        write_frame(
            &mut w,
            &Up::Commit {
                seq: i as u64 + 1,
                set: set.clone(),
            },
        )
        .map_err(io)?;
    }
    let last = pending.len() as u64;
    let start = Instant::now();
    let mut saved = 0;
    while saved < last {
        if start.elapsed() > WAIT {
            return Err(format!("{addr}: the owner did not take the journal"));
        }
        match read_frame::<DownOwned>(&mut r).map_err(io)? {
            Down::Remote(cs) => station.apply(&cs),
            Down::Applied(n) => {
                if let Some(cs) = pending.get(n as usize - 1) {
                    station.apply(cs);
                }
            }
            Down::Saved(n) => saved = n,
            Down::Failed(_, why) => return Err(format!("the owner could not save: {why}")),
            Down::Seats(s) => seats = s,
            _ => {}
        }
    }
    if last > 0 {
        let _ = std::fs::remove_file(journal);
    }
    let _ = w.get_ref().set_read_timeout(None);
    let (tx, rx) = channel::<Msg>();
    let reader_tx = tx.clone();
    let reader_post = post.clone();
    std::thread::Builder::new()
        .name("juggler-join-read".into())
        .spawn(move || reader(r, reader_tx, reader_post))
        .map_err(|e| e.to_string())?;
    let jpath = journal.to_path_buf();
    let writer = std::thread::Builder::new()
        .name("juggler-join-write".into())
        .spawn(move || writer(w, rx, jpath, post))
        .map_err(|e| e.to_string())?;
    Ok(Joined {
        session,
        station,
        seats,
        link: Link {
            tx,
            next_seq: last,
            writer: Some(writer),
        },
        replayed: pending.len(),
    })
}

enum Msg {
    Commit(u64, ChangeSet),
    Claim(Option<Area>, Option<Date>),
    SavedUpTo(u64),
    Lost,
    Close,
}

fn reader(mut r: BufReader<TcpStream>, tx: Sender<Msg>, post: Post) {
    loop {
        match read_frame::<DownOwned>(&mut r) {
            Ok(Down::Applied(n)) => post(ToClient::Applied(n)),
            Ok(Down::Saved(n)) => {
                let _ = tx.send(Msg::SavedUpTo(n));
                post(ToClient::Saved(n));
            }
            Ok(Down::Failed(n, why)) => post(ToClient::Failed(n, why)),
            Ok(Down::Remote(cs)) => post(ToClient::Remote(cs)),
            Ok(Down::Seats(s)) => post(ToClient::Seats(s)),
            Ok(Down::ClaimRefused(why)) => post(ToClient::Refused(why)),
            // The owner ends the session: a change set broke this user's rights (Q-154).
            Ok(Down::Refused(why)) => {
                let _ = tx.send(Msg::Lost);
                post(ToClient::Lost(why));
                return;
            }
            Ok(Down::Welcome { .. }) => {}
            Err(e) => {
                let _ = tx.send(Msg::Lost);
                post(ToClient::Lost(e.to_string()));
                return;
            }
        }
    }
}

fn writer(mut w: BufWriter<TcpStream>, rx: Receiver<Msg>, journal: PathBuf, post: Post) {
    let mut unsaved: Vec<(u64, ChangeSet)> = Vec::new();
    let mut online = true;
    // Journal what the owner has not saved; it is saved now, on this disk.
    let go_offline = |unsaved: &mut Vec<(u64, ChangeSet)>, online: &mut bool| {
        *online = false;
        if let Some(last) = unsaved.last().map(|u| u.0) {
            let sets: Vec<&ChangeSet> = unsaved.iter().map(|u| &u.1).collect();
            match append_journal(&journal, &sets) {
                Ok(()) => post(ToClient::Saved(last)),
                Err(e) => post(ToClient::Failed(last, format!("journal: {e}"))),
            }
            unsaved.clear();
        }
    };
    let mut closing: Option<Instant> = None;
    loop {
        let msg = match closing {
            None => match rx.recv() {
                Ok(m) => m,
                Err(_) => Msg::Close,
            },
            Some(t) => {
                if unsaved.is_empty() || !online {
                    break;
                }
                match rx.recv_timeout(EXIT_WAIT.saturating_sub(t.elapsed())) {
                    Ok(m) => m,
                    Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => {
                        go_offline(&mut unsaved, &mut online);
                        break;
                    }
                }
            }
        };
        match msg {
            Msg::Commit(seq, set) => {
                unsaved.push((seq, set));
                if online {
                    let up = Up::Commit {
                        seq,
                        set: unsaved.last().unwrap().1.clone(),
                    };
                    if write_frame(&mut w, &up).is_err() {
                        go_offline(&mut unsaved, &mut online);
                    }
                } else {
                    go_offline(&mut unsaved, &mut online);
                }
            }
            Msg::Claim(area, editing) => {
                if online {
                    let _ = write_frame(&mut w, &Up::Claim { area, editing });
                }
            }
            Msg::SavedUpTo(n) => unsaved.retain(|u| u.0 > n),
            Msg::Lost => {
                if online {
                    go_offline(&mut unsaved, &mut online);
                }
            }
            Msg::Close => {
                if closing.is_none() {
                    closing = Some(Instant::now());
                }
            }
        }
    }
    if !unsaved.is_empty() {
        go_offline(&mut unsaved, &mut online);
    }
    let _ = w.get_ref().shutdown(std::net::Shutdown::Both);
}

/// The joined program's change sink: sets go to the owner (or the journal) on the writer
/// thread; acknowledgements come back as [`ToClient::Saved`].
pub struct Link {
    tx: Sender<Msg>,
    next_seq: u64,
    writer: Option<JoinHandle<()>>,
}

impl Link {
    /// A handle that says where the user is now.
    pub fn claimer(&self) -> impl Fn(Option<Area>, Option<Date>) + Send + 'static {
        let tx = self.tx.clone();
        move |area, editing| {
            let _ = tx.send(Msg::Claim(area, editing));
        }
    }
}

impl ChangeSink for Link {
    fn submit(&mut self, set: ChangeSet) -> u64 {
        self.next_seq += 1;
        let _ = self.tx.send(Msg::Commit(self.next_seq, set));
        self.next_seq
    }

    fn flush(&mut self) {
        let _ = self.tx.send(Msg::Close);
        if let Some(t) = self.writer.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.flush();
    }
}

/// Where a joined program keeps its journal for one owner address.
pub fn journal_path(dir: &Path, addr: &str) -> PathBuf {
    let name: String = addr
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    dir.join("unsent").join(format!("{name}.journal"))
}
