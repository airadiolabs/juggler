//! The owner's side: accept joiners on their own threads, and keep the table of who is on in
//! the owner's loop ([`Hub`]).

use std::collections::BTreeMap;
use std::io::{BufReader, BufWriter};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use juggler_core::share::{Area, Seat, check};
use juggler_core::{ChangeSet, Date, StationState};

use crate::{Down, PROTOCOL, Up, read_frame, write_frame};

/// What the owner's loop hears from the connection threads, in arrival order.
#[derive(Clone, Debug)]
pub enum ToOwner {
    Join {
        session: u32,
        user: String,
        out: Sender<Out>,
    },
    Commit {
        session: u32,
        seq: u64,
        set: ChangeSet,
    },
    Claim {
        session: u32,
        area: Option<Area>,
        editing: Option<Date>,
    },
    Left {
        session: u32,
    },
    /// A joiner's user, so its connection thread can check the password (SPEC section 34).
    Lookup {
        name: String,
        reply: Sender<Lookup>,
    },
}

/// The owner's answer to a [`ToOwner::Lookup`].
#[derive(Clone, Debug)]
pub enum Lookup {
    /// The station has no users: the token decides (Q-111).
    Open,
    /// The user of that name, if there is one.
    User(Option<juggler_core::users::User>),
}

/// What goes down one connection; shared data is sent without copying it per joiner.
pub type Out = Down<Arc<StationState>, Arc<ChangeSet>>;

fn borrowed(o: &Out) -> Down<&StationState, &ChangeSet> {
    match o {
        Down::Welcome {
            session,
            station,
            seats,
        } => Down::Welcome {
            session: *session,
            station,
            seats: seats.clone(),
        },
        Down::Refused(s) => Down::Refused(s.clone()),
        Down::Applied(n) => Down::Applied(*n),
        Down::Saved(n) => Down::Saved(*n),
        Down::Failed(n, e) => Down::Failed(*n, e.clone()),
        Down::Remote(c) => Down::Remote(c),
        Down::Seats(s) => Down::Seats(s.clone()),
        Down::ClaimRefused(s) => Down::ClaimRefused(s.clone()),
    }
}

/// How connection threads reach the owner's loop.
pub type Post = Arc<dyn Fn(ToOwner) + Send + Sync>;

/// A listening socket; dropping it stops accepting (joined programs stay connected until the
/// owner exits).
pub struct Listener {
    pub addr: SocketAddr,
    stop: Arc<AtomicBool>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept call.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(200));
    }
}

/// Share on `addr`. Without a token or users only a loopback address is allowed (Q-111);
/// `guarded` says the station has users, whose passwords protect it (SPEC section 34).
pub fn listen(
    addr: &str,
    token: Option<String>,
    guarded: bool,
    post: Post,
) -> Result<Listener, String> {
    let sock: SocketAddr = addr
        .parse()
        .map_err(|_| format!("`{addr}` is not an address like 0.0.0.0:8641"))?;
    if token.is_none() && !guarded && !sock.ip().is_loopback() {
        return Err(format!(
            "{addr} is not a loopback address: set a token (--share-token or JUGGLER_SHARE_TOKEN)"
        ));
    }
    let l = TcpListener::bind(sock).map_err(|e| format!("{addr}: {e}"))?;
    let mut local = l.local_addr().map_err(|e| e.to_string())?;
    if local.ip().is_unspecified() {
        local.set_ip(std::net::Ipv4Addr::LOCALHOST.into());
    }
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    let next = Arc::new(AtomicU32::new(1));
    std::thread::Builder::new()
        .name("juggler-share".into())
        .spawn(move || {
            for s in l.incoming() {
                if stopped.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(s) = s else { continue };
                let session = next.fetch_add(1, Ordering::SeqCst);
                let (post, token) = (post.clone(), token.clone());
                let _ = std::thread::Builder::new()
                    .name(format!("juggler-share-{session}"))
                    .spawn(move || connection(s, session, token, post));
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Listener { addr: local, stop })
}

fn connection(s: TcpStream, session: u32, token: Option<String>, post: Post) {
    let _ = s.set_nodelay(true);
    let Ok(rs) = s.try_clone() else { return };
    let mut r = BufReader::new(rs);
    let mut w = BufWriter::new(s);
    let _ = w.get_ref().set_read_timeout(Some(Duration::from_secs(10)));
    let refuse = |w: &mut BufWriter<TcpStream>, why: String| {
        let _ = write_frame(w, &Down::<(), ()>::Refused(why));
    };
    let user = match read_frame::<Up>(&mut r) {
        Ok(Up::Hello {
            protocol,
            schema,
            user,
            token: given,
            password,
        }) => {
            if protocol != crate::PROTOCOL || schema != juggler_store::SCHEMA_VERSION {
                return refuse(
                    &mut w,
                    format!(
                        "this JUGGLER speaks protocol {PROTOCOL}, schema {}; yours {protocol}, {schema}",
                        juggler_store::SCHEMA_VERSION
                    ),
                );
            }
            let (tx, rx) = channel();
            post(ToOwner::Lookup {
                name: user.clone(),
                reply: tx,
            });
            match rx.recv_timeout(Duration::from_secs(10)) {
                Ok(Lookup::Open) => {
                    if token.is_some() && given != token {
                        return refuse(&mut w, "a valid token is needed to join".into());
                    }
                }
                Ok(Lookup::User(found)) => {
                    // The slow check runs here, on this connection's own thread (rule 2).
                    let ok = matches!((&found, &password), (Some(u), Some(p))
                        if juggler_store::security::verify_password(p, &u.hash));
                    if !ok {
                        // The same pause whether the name or the password was wrong.
                        std::thread::sleep(Duration::from_secs(1));
                        return refuse(
                            &mut w,
                            if password.is_none() {
                                "this station wants a name and password".into()
                            } else {
                                "wrong name or password".into()
                            },
                        );
                    }
                }
                Err(_) => return,
            }
            user
        }
        _ => return,
    };
    let _ = w.get_ref().set_read_timeout(None);
    let (tx, rx) = channel::<Out>();
    let writer = std::thread::spawn(move || {
        for o in rx {
            if write_frame(&mut w, &borrowed(&o)).is_err() {
                break;
            }
        }
        let _ = w.get_ref().shutdown(std::net::Shutdown::Both);
    });
    post(ToOwner::Join {
        session,
        user,
        out: tx,
    });
    loop {
        match read_frame::<Up>(&mut r) {
            Ok(Up::Commit { seq, set }) => post(ToOwner::Commit { session, seq, set }),
            Ok(Up::Claim { area, editing }) => post(ToOwner::Claim {
                session,
                area,
                editing,
            }),
            Ok(Up::Hello { .. }) => {}
            Err(_) => break,
        }
    }
    post(ToOwner::Left { session });
    let _ = writer.join();
}

/// Who is on, kept in the owner's loop. Session 0 is the owner itself.
pub struct Hub {
    me: Seat,
    joined: BTreeMap<u32, (Seat, Sender<Out>)>,
    /// Sets waiting for the store: (store sequence, session, their sequence).
    waiting: Vec<(u64, u32, u64)>,
}

impl Hub {
    pub fn new(user: &str) -> Hub {
        Hub {
            me: Seat {
                session: 0,
                user: user.into(),
                area: None,
                editing: None,
            },
            joined: BTreeMap::new(),
            waiting: Vec::new(),
        }
    }

    /// Everyone, the owner first.
    pub fn seats(&self) -> Vec<Seat> {
        std::iter::once(self.me.clone())
            .chain(self.joined.values().map(|(s, _)| s.clone()))
            .collect()
    }

    /// Everyone but `session`.
    pub fn others(&self, session: u32) -> Vec<Seat> {
        self.seats()
            .into_iter()
            .filter(|s| s.session != session)
            .collect()
    }

    /// A day open with unsaved edits anywhere (Q-97).
    pub fn busy(&self) -> Option<Date> {
        self.seats().into_iter().find_map(|s| s.editing)
    }

    fn broadcast_seats(&self) {
        let all = self.seats();
        for (_, out) in self.joined.values() {
            let _ = out.send(Down::Seats(all.clone()));
        }
    }

    /// Handle an event from a connection. A commit comes back for the loop to apply and save,
    /// then hand to [`Hub::taken`].
    pub fn handle(
        &mut self,
        ev: ToOwner,
        station: &Arc<StationState>,
    ) -> Option<(u32, u64, ChangeSet)> {
        match ev {
            ToOwner::Lookup { name, reply } => {
                let _ = reply.send(if station.users.is_empty() {
                    Lookup::Open
                } else {
                    Lookup::User(station.users.get(&juggler_core::users::key(&name)).cloned())
                });
                None
            }
            ToOwner::Join { session, user, out } => {
                let seat = Seat {
                    session,
                    user,
                    area: None,
                    editing: None,
                };
                let mut seats = self.seats();
                seats.push(seat.clone());
                // Password hashes stay with the owner (Q-154).
                let station = if station.users.is_empty() {
                    station.clone()
                } else {
                    let mut st = (**station).clone();
                    st.users = juggler_core::users::without_hashes(&st.users);
                    Arc::new(st)
                };
                let _ = out.send(Down::Welcome {
                    session,
                    station,
                    seats,
                });
                self.joined.insert(session, (seat, out));
                self.broadcast_seats();
                None
            }
            ToOwner::Commit { session, seq, set } => {
                let (seat, _) = self.joined.get(&session)?;
                // The owner checks rights again; a set that breaks them ends the session
                // (Q-154).
                let rights = juggler_core::users::rights_of(station, &seat.user);
                if let Err(why) = juggler_core::users::allowed(rights, &set) {
                    if let Some((_, out)) = self.joined.remove(&session) {
                        let _ = out.send(Down::Refused(why));
                    }
                    self.waiting.retain(|w| w.1 != session);
                    self.broadcast_seats();
                    return None;
                }
                Some((session, seq, set))
            }
            ToOwner::Claim {
                session,
                area,
                editing,
            } => {
                let others = self.others(session);
                // Q-113: the owner checks again; a conflicting claim made at the same moment
                // as another loses.
                if let Some(a) = &area
                    && let Err((r, who)) = check(a.kind, &others)
                    && let Some((_, out)) = self.joined.get(&session)
                {
                    let _ = out.send(Down::ClaimRefused(r.message(who)));
                    return None;
                }
                if let Some((seat, _)) = self.joined.get_mut(&session) {
                    seat.area = area;
                    seat.editing = editing;
                }
                self.broadcast_seats();
                None
            }
            ToOwner::Left { session } => {
                self.joined.remove(&session);
                self.waiting.retain(|w| w.1 != session);
                self.broadcast_seats();
                None
            }
        }
    }

    /// A joined program's set was applied and submitted to the store as `store_seq`: tell it
    /// its set is taken and pass the set to everyone else.
    pub fn taken(&mut self, session: u32, seq: u64, set: ChangeSet, store_seq: u64) {
        let set = Arc::new(juggler_core::users::strip_hashes(&set));
        for (s, (_, out)) in &self.joined {
            let _ = out.send(if *s == session {
                Down::Applied(seq)
            } else {
                Down::Remote(set.clone())
            });
        }
        self.waiting.push((store_seq, session, seq));
    }

    /// The owner's own commit: everyone else gets it.
    pub fn local(&mut self, set: &ChangeSet) {
        if self.joined.is_empty() {
            return;
        }
        let set = Arc::new(juggler_core::users::strip_hashes(set));
        for (_, out) in self.joined.values() {
            let _ = out.send(Down::Remote(set.clone()));
        }
    }

    /// The store has everything up to `n` on disk, or failed at `n`.
    pub fn saved(&mut self, n: u64, failed: Option<&str>) {
        let (done, wait): (Vec<_>, Vec<_>) = self.waiting.drain(..).partition(|w| w.0 <= n);
        self.waiting = wait;
        let mut last: BTreeMap<u32, u64> = BTreeMap::new();
        for (_, session, seq) in done {
            let e = last.entry(session).or_default();
            *e = (*e).max(seq);
        }
        for (session, seq) in last {
            if let Some((_, out)) = self.joined.get(&session) {
                let _ = out.send(match failed {
                    None => Down::Saved(seq),
                    Some(why) => Down::Failed(seq, why.into()),
                });
            }
        }
    }

    /// Where the owner's own user is; refused if someone is in the way.
    pub fn claim_mine(&mut self, area: Option<Area>, editing: Option<Date>) -> Result<(), String> {
        if let Some(a) = &area
            && self.me.area.as_ref() != Some(a)
            && let Err((r, who)) = check(a.kind, &self.others(0))
        {
            return Err(r.message(who));
        }
        if self.me.area != area || self.me.editing != editing {
            self.me.area = area;
            self.me.editing = editing;
            self.broadcast_seats();
        }
        Ok(())
    }
}
