//! Packet management (SPEC section 14): every packeted song in stack order,
//! with its packet, diggability, target plays and current plays.

use juggler_core::library::Song;
use juggler_core::report::{get_setting, setting};
use juggler_core::stack::{self, Item};
use juggler_core::{Change, ChangeSet, LevelKey, SongId, StationState};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, Nav, Screen};
use crate::screens::centered;
use crate::widgets::{BODY, CURSOR, Field, Form, Kind, ListState, dialog, draw_list, fit};

pub fn open(cx: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Packets {
        rows: rows(cx.st()),
        list: ListState::default(),
        carrying: false,
    }))
}

#[derive(Clone, Copy, Debug)]
struct Row {
    id: SongId,
    key: LevelKey,
    packet: u16,
    front: bool,
}

/// Every packeted song: by category and level, packets in stack order, songs in packet order.
fn rows(st: &StationState) -> Vec<Row> {
    let mut out = Vec::new();
    for (key, s) in &st.stacks {
        if !stack::has_packets(s, &st.library) {
            continue;
        }
        for it in stack::items(s, &st.library) {
            if let Item::Packet(packet, songs) = it {
                for (i, id) in songs.iter().enumerate() {
                    out.push(Row {
                        id: *id,
                        key: *key,
                        packet,
                        front: i == 0,
                    });
                }
            }
        }
    }
    out
}

fn diggable_limit(st: &StationState) -> u16 {
    get_setting(st, setting::DIGGABLE_LIMIT)
        .parse()
        .unwrap_or(stack::DIGGABLE_LIMIT)
}

/// Move `id` within its packet: to the back, or one place up or down.
fn reorder_in_packet(st: &StationState, id: SongId, to: Move) -> Option<ChangeSet> {
    let song = st.library.get(&id)?;
    let key = song.key();
    let mut items = stack::items(st.stacks.get(&key)?, &st.library);
    let Some(Item::Packet(_, songs)) = items.iter_mut().find(|it| it.contains(id)) else {
        return None;
    };
    let i = songs.iter().position(|x| *x == id)?;
    let j = match to {
        Move::Back => songs.len() - 1,
        Move::Up => i.checked_sub(1)?,
        Move::Down => (i + 1 < songs.len()).then_some(i + 1)?,
    };
    if i == j {
        return None;
    }
    stack::move_item(songs, i, j);
    let mut cs = ChangeSet::one(Change::SetStack {
        key,
        songs: stack::flatten(&items),
    });
    // A song that leaves the front starts its count again.
    if st.packet_plays.contains_key(&id) {
        cs.push(Change::SetPacketPlays { song: id, plays: 0 });
    }
    Some(cs)
}

#[derive(Clone, Copy)]
enum Move {
    Back,
    Up,
    Down,
}

#[derive(Debug)]
pub struct Packets {
    rows: Vec<Row>,
    list: ListState,
    carrying: bool,
}

const INSERT: u32 = 1;
const UNPACKET: u32 = 2;

impl Packets {
    fn refresh(&mut self, st: &StationState, follow: Option<SongId>) {
        self.rows = rows(st);
        if let Some(id) = follow
            && let Some(i) = self.rows.iter().position(|r| r.id == id)
        {
            self.list.cursor = i;
        }
        self.list.clamp(self.rows.len());
    }
}

impl Screen for Packets {
    fn section(&self) -> Section {
        Section::Packets
    }
    fn title(&self) -> String {
        "Packet management".into()
    }
    fn status(&self, _: &StationState) -> String {
        if self.carrying {
            "Carrying: Up/Down move the song within its packet; Alt-M drops".into()
        } else {
            "Enter edits packet and plays; Insert packets a song; F3 sends a song to the back"
                .into()
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        // Another screen (the packet form, the song card) may have changed the packets.
        let here = self.rows.get(self.list.cursor).map(|r| r.id);
        self.refresh(cx.st(), here);
        let row = self.rows.get(self.list.cursor).copied();
        match a {
            Some(Action::Back) | Some(Action::Commit) => Nav::Pop,
            Some(Action::Insert) => Nav::Prompt {
                label: "Song ID to put in a packet".into(),
                value: String::new(),
                max: 7,
                id: INSERT,
            },
            Some(Action::Open) => match row {
                Some(r) => Nav::Push(Box::new(PacketForm::new(cx.st(), r.id))),
                None => Nav::Stay,
            },
            Some(Action::Delete) => match row {
                Some(r) => Nav::Confirm {
                    text: format!("Take song {} out of packet {}?", r.id, r.packet),
                    id: UNPACKET,
                },
                None => Nav::Stay,
            },
            Some(Action::Kick) => {
                if let Some(r) = row
                    && let Some(cs) = reorder_in_packet(cx.st(), r.id, Move::Back)
                {
                    cx.commit(cs);
                    self.refresh(cx.st(), Some(r.id));
                }
                Nav::Stay
            }
            Some(Action::Carry) => {
                self.carrying = !self.carrying && row.is_some();
                Nav::Stay
            }
            Some(a @ (Action::Up | Action::Down)) if self.carrying => {
                if let Some(r) = row {
                    let to = if a == Action::Up {
                        Move::Up
                    } else {
                        Move::Down
                    };
                    if let Some(cs) = reorder_in_packet(cx.st(), r.id, to) {
                        cx.commit(cs);
                        self.refresh(cx.st(), Some(r.id));
                    }
                }
                Nav::Stay
            }
            Some(a) => {
                self.carrying = false;
                self.list.act(a, self.rows.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        match (id, a) {
            (INSERT, Answer::Text(t)) => match SongId::new(t.trim()) {
                Ok(song) if cx.st().library.contains_key(&song) => {
                    Nav::Push(Box::new(PacketForm::new(cx.st(), song)))
                }
                Ok(song) => {
                    cx.say(format!("No song {song}"));
                    Nav::Stay
                }
                Err(e) => {
                    cx.say(e);
                    Nav::Stay
                }
            },
            (UNPACKET, Answer::Yes) => {
                if let Some(r) = self.rows.get(self.list.cursor).copied()
                    && let Some(s) = cx.st().library.get(&r.id)
                {
                    let mut s = s.clone();
                    s.packet = None;
                    s.percent_back = 100;
                    let mut cs = ChangeSet::one(Change::PutSong(Box::new(s)));
                    if cx.st().packet_plays.contains_key(&r.id) {
                        cs.push(Change::SetPacketPlays {
                            song: r.id,
                            plays: 0,
                        });
                    }
                    cx.commit(cs);
                    self.refresh(cx.st(), None);
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        // Three lines over ruled columns.
        let st = d.st;
        let limit = diggable_limit(st);
        let a = d.area;
        let label = crate::widgets::LABEL;
        // The headings take the rows' own widths, so the rules line up.
        #[allow(clippy::too_many_arguments)]
        fn cols(
            id: &str,
            cl: &str,
            pack: &str,
            mark: char,
            art: &str,
            grid: &str,
            dig: &str,
            target: &str,
            plays: &str,
        ) -> String {
            format!(
                "{id:<7} {cl:<2}  {pack:>4}{mark} {art:<33} {grid:>4}|{dig:<3}|{target:>6}|{plays:>6}"
            )
        }
        d.cv.text(
            a.x,
            a.y,
            &cols("", "C/", "", ' ', "", "Day-", "", "Target", "Curr."),
            label,
        );
        d.cv.text(
            a.x,
            a.y + 1,
            &cols(
                "",
                "L",
                "Pack",
                ' ',
                "Artist/Title",
                "part",
                "Dig",
                "# of",
                "# of",
            ),
            label,
        );
        let header = cols("ID", "", "", ' ', "", "Grid", "", "plays", "plays");
        draw_list(
            &mut d.cv,
            crate::screen::Rect {
                y: a.y + 2,
                h: a.h - 2,
                ..a
            },
            &header,
            &self.list,
            self.rows.len(),
            &|i| {
                let r = &self.rows[i];
                let Some(s) = st.library.get(&r.id) else {
                    return (String::new(), BODY);
                };
                let plays = st.packet_plays.get(&r.id).copied().unwrap_or(0);
                let mark = if self.carrying && i == self.list.cursor {
                    '»'
                } else if r.front {
                    '•'
                } else {
                    ' '
                };
                (
                    cols(
                        r.id.as_str(),
                        &format!("{}{}", r.key.cat, r.key.level),
                        &r.packet.to_string(),
                        mark,
                        &fit(&format!("{}/{}", s.artist1, s.title), 33),
                        &s.daypart_grid.map(|g| g.to_string()).unwrap_or_default(),
                        if stack::diggable(r.packet, limit) {
                            "Yes"
                        } else {
                            "No"
                        },
                        &s.packet_target.to_string(),
                        &if r.front && s.packet_target > 1 {
                            plays.to_string()
                        } else {
                            String::new()
                        },
                    ),
                    BODY,
                )
            },
        );
        if self.rows.is_empty() {
            d.cv.text(
                d.area.x + 2,
                d.area.y + 4,
                "No packets yet. Insert puts a song in one.",
                CURSOR,
            );
        }
    }
}

/// One song's packet, target plays and current plays.
#[derive(Debug)]
pub struct PacketForm {
    id: SongId,
    form: Form,
}

impl PacketForm {
    fn new(st: &StationState, id: SongId) -> PacketForm {
        let s = &st.library[&id];
        let plays = st.packet_plays.get(&id).copied().unwrap_or(0);
        PacketForm {
            id,
            form: Form::new(vec![
                Field::new(
                    "Song",
                    Kind::Fixed,
                    &format!("{} {}", id, fit(&s.title, 30)),
                ),
                Field::new("Category/level", Kind::Fixed, &s.key().to_string()),
                Field::new(
                    "Packet (blank: none)",
                    Kind::Digits(4),
                    &s.packet.map(|p| p.to_string()).unwrap_or_default(),
                ),
                Field::new(
                    "Target plays",
                    Kind::Digits(2),
                    &s.packet_target.to_string(),
                ),
                Field::new("Current plays", Kind::Digits(2), &plays.to_string()),
            ]),
        }
    }

    fn read(&self, st: &StationState) -> Result<(Song, u8), (usize, String)> {
        let mut s = st.library[&self.id].clone();
        let packet = match self.form.get(2).trim() {
            "" | "0" => None,
            v => Some(
                v.parse::<u16>()
                    .ok()
                    .filter(|n| (1..=9999).contains(n))
                    .ok_or((2, "A packet is 1–9999".to_string()))?,
            ),
        };
        if let Some(p) = packet
            && let Some(other) = st
                .library
                .values()
                .find(|o| o.id != s.id && o.packet == Some(p) && o.key() != s.key())
        {
            return Err((
                2,
                format!(
                    "Packet {p} is used in {}; use a new number or one already in {}",
                    other.key(),
                    s.key()
                ),
            ));
        }
        let target = self
            .form
            .get(3)
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|n| (1..=99).contains(n))
            .ok_or((3, "Target plays is 1–99".to_string()))?;
        let plays = match self.form.get(4).trim() {
            "" => 0,
            v => v
                .parse::<u8>()
                .ok()
                .filter(|n| *n < target)
                .ok_or((4, format!("Current plays is 0–{}", target - 1)))?,
        };
        if packet != s.packet {
            s.percent_back = 100;
        }
        s.packet = packet;
        s.packet_target = target;
        Ok((s, if packet.is_some() { plays } else { 0 }))
    }
}

impl Screen for PacketForm {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        format!("Packet of song {}", self.id)
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => match self.read(cx.st()) {
                Ok((s, plays)) => {
                    let mut cs = ChangeSet::default();
                    if s != cx.st().library[&self.id] {
                        cs.push(Change::PutSong(Box::new(s)));
                    }
                    if cx.st().packet_plays.get(&self.id).copied().unwrap_or(0) != plays {
                        cs.push(Change::SetPacketPlays {
                            song: self.id,
                            plays,
                        });
                    }
                    cx.commit(cs);
                    Nav::Pop
                }
                Err((i, e)) => {
                    self.form.focus_on(i);
                    cx.say(e);
                    Nav::Stay
                }
            },
            Some(Action::PickList) => Nav::Stay,
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 60, 11);
        dialog(&mut d.cv, r, Some(&self.title()));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 22);
        d.cv.text(
            r.x + 2,
            r.y + 8,
            "A packet holds songs of one category/level.",
            BODY,
        );
    }
}
