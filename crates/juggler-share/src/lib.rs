//! Several people on one station (SPEC section 22). One program owns the station file and
//! shares it ([`host`]); others join it over TCP ([`client`]). Every committed change set goes to
//! the owner, which applies it in arrival order, saves it and passes it on; that order is
//! everyone's order (Q-112).
//!
//! Nothing here runs on the input path: sockets are read and written on their own threads, and
//! the program's loop only sends on channels and receives posted events (rules 1–3).

use std::io::{Read, Write};

use juggler_core::share::{Area, Seat};
use juggler_core::{ChangeSet, Date};
use serde::{Deserialize, Serialize};

pub mod client;
pub mod host;

pub use client::{Joined, Link, ToClient, join};
pub use host::{Hub, Listener, Lookup, ToOwner, listen};

/// Bumped when the frames change; both ends must agree.
pub const PROTOCOL: u32 = 2;
pub const DEFAULT_ADDR: &str = "0.0.0.0:8641";
/// The largest frame accepted: a station with years of history fits easily.
const FRAME_MAX: usize = 1 << 30;

/// From a joined program to the owner.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Up {
    Hello {
        protocol: u32,
        schema: i32,
        user: String,
        token: Option<String>,
        /// For a station with users (SPEC section 34).
        password: Option<String>,
    },
    /// A change set committed there, numbered by the joined program.
    Commit { seq: u64, set: ChangeSet },
    /// Where the user is now.
    Claim {
        area: Option<Area>,
        editing: Option<Date>,
    },
}

/// From the owner to a joined program. Generic so the owner can send borrowed data that the
/// joined side reads back owned: the encoding is the same.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Down<S, C> {
    Welcome {
        session: u32,
        station: S,
        seats: Vec<Seat>,
    },
    /// Joining refused: wrong token, version or schema.
    Refused(String),
    /// The owner has taken the joined program's set `seq`, in order among the others.
    Applied(u64),
    /// Every set up to `seq` is on the owner's disk.
    Saved(u64),
    Failed(u64, String),
    /// Someone else's change set, in the owner's order.
    Remote(C),
    Seats(Vec<Seat>),
    /// An area entered at the same moment as a conflicting one: go back (Q-113).
    ClaimRefused(String),
}

pub type DownOwned = Down<juggler_core::StationState, ChangeSet>;

fn to_io(e: bincode::Error) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, e)
}

/// Write one frame: a big-endian length, then the encoded value.
pub fn write_frame<T: Serialize>(w: &mut impl Write, v: &T) -> std::io::Result<()> {
    let bytes = bincode::serialize(v).map_err(to_io)?;
    w.write_all(&(bytes.len() as u32).to_be_bytes())?;
    w.write_all(&bytes)?;
    w.flush()
}

/// Read one frame.
pub fn read_frame<T: for<'de> Deserialize<'de>>(r: &mut impl Read) -> std::io::Result<T> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let n = u32::from_be_bytes(len) as usize;
    if n > FRAME_MAX {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "frame too large",
        ));
    }
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf)?;
    bincode::deserialize(&buf).map_err(to_io)
}

/// The login name, for a user who gives none (Q-111).
pub fn default_user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .or_else(|_| std::env::var("USERNAME"))
        .ok()
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| "user".into())
}
