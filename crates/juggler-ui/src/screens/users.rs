//! Utilities → Users, and the Join screen (SPEC section 34): the users of a shared station,
//! their passwords and rights.

use std::sync::Arc;

use juggler_core::users::{Rights, User, has_supervisor, key};
use juggler_core::{Change, ChangeSet, StationState};

use crate::input::KeyInput;
use crate::keymap::{Action, Section};
use crate::screen::{Answer, Ctx, Draw, JobId, JobUpdate, Nav, Opened, Screen};
use crate::screens::centered;
use crate::widgets::{BODY, Field, Form, Kind, ListState, dialog, draw_list, fit};

pub fn open(_: &mut Ctx) -> Nav {
    Nav::Push(Box::new(Users {
        list: ListState::default(),
    }))
}

const DELETE: u32 = 1;

/// The station's users.
#[derive(Debug)]
pub struct Users {
    list: ListState,
}

impl Users {
    fn keys(st: &StationState) -> Vec<String> {
        st.users.keys().cloned().collect()
    }
}

impl Screen for Users {
    fn section(&self) -> Section {
        Section::EditList
    }
    fn title(&self) -> String {
        "Users".into()
    }
    fn status(&self, st: &StationState) -> String {
        if st.users.is_empty() {
            "No users: anyone with the share token may join. Insert adds the first user".into()
        } else {
            "Insert adds a user, Enter changes one, Delete removes one".into()
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, _: KeyInput) -> Nav {
        let keys = Users::keys(cx.st());
        match a {
            Some(Action::Back) | Some(Action::Commit) => Nav::Pop,
            Some(Action::Insert) => Nav::Push(Box::new(UserForm::new(None, cx.st()))),
            Some(Action::Open) if !keys.is_empty() => {
                let u = cx.st().users[&keys[self.list.cursor]].clone();
                Nav::Push(Box::new(UserForm::new(Some(u), cx.st())))
            }
            Some(Action::Delete) if !keys.is_empty() => Nav::Confirm {
                text: format!("Remove {}?", cx.st().users[&keys[self.list.cursor]].name),
                id: DELETE,
            },
            Some(a) => {
                self.list.act(a, keys.len());
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn answer(&mut self, cx: &mut Ctx, id: u32, a: Answer) -> Nav {
        if (id, a) == (DELETE, Answer::Yes) {
            let keys = Users::keys(cx.st());
            if let Some(k) = keys.get(self.list.cursor) {
                let mut after = cx.st().users.clone();
                after.remove(k);
                if !has_supervisor(&after) {
                    cx.say("The last supervisor cannot be removed");
                    return Nav::Stay;
                }
                cx.commit(ChangeSet::one(Change::PutUser {
                    name: k.clone(),
                    user: None,
                }));
                self.list.clamp(after.len());
            }
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let st = d.st;
        let keys = Users::keys(st);
        draw_list(
            &mut d.cv,
            d.area,
            "User                            Library Policy Schedule Supervisor",
            &self.list,
            keys.len(),
            &|i| {
                let u = &st.users[&keys[i]];
                let yn = |b: bool| if b { "yes" } else { "no" };
                (
                    format!(
                        "{} {:<7} {:<6} {:<8} {}",
                        fit(&u.name, 31),
                        yn(u.rights.library),
                        yn(u.rights.policy),
                        yn(u.rights.schedule),
                        yn(u.rights.supervisor)
                    ),
                    BODY,
                )
            },
        );
    }
}

/// Add a user, or change one's password and rights.
#[derive(Debug)]
pub struct UserForm {
    /// The user being changed; none when adding.
    old: Option<User>,
    form: Form,
    job: Option<JobId>,
}

#[derive(Debug)]
struct Hashed(Result<String, String>);

impl UserForm {
    fn new(old: Option<User>, st: &StationState) -> UserForm {
        // The first user is a supervisor (there must be one).
        let r = old
            .as_ref()
            .map(|u| u.rights)
            .unwrap_or(if st.users.is_empty() {
                Rights::ALL
            } else {
                Rights {
                    library: true,
                    policy: false,
                    schedule: true,
                    supervisor: false,
                }
            });
        let yn = |b: bool| if b { "yes" } else { "no" };
        let name_kind = if old.is_some() {
            Kind::Fixed
        } else {
            Kind::Text(40)
        };
        UserForm {
            form: Form::new(vec![
                Field::new(
                    "Name",
                    name_kind,
                    old.as_ref().map(|u| u.name.as_str()).unwrap_or(""),
                ),
                Field::new(
                    if old.is_some() {
                        "New password (blank: keep)"
                    } else {
                        "Password"
                    },
                    Kind::Secret(64),
                    "",
                ),
                Field::new("Password again", Kind::Secret(64), ""),
                Field::new("Library", Kind::Toggle(vec!["no", "yes"]), yn(r.library)),
                Field::new(
                    "Policy and clocks",
                    Kind::Toggle(vec!["no", "yes"]),
                    yn(r.policy),
                ),
                Field::new("Schedule", Kind::Toggle(vec!["no", "yes"]), yn(r.schedule)),
                Field::new(
                    "Supervisor",
                    Kind::Toggle(vec!["no", "yes"]),
                    yn(r.supervisor),
                ),
            ]),
            old,
            job: None,
        }
    }

    fn rights(&self) -> Rights {
        let y = |i: usize| self.form.get(i) == "yes";
        Rights {
            library: y(3),
            policy: y(4),
            schedule: y(5),
            supervisor: y(6),
        }
    }

    fn name(&self) -> String {
        self.form.get(0).trim().to_string()
    }

    fn put(&self, cx: &mut Ctx, hash: String) {
        let name = self.name();
        cx.commit(ChangeSet::one(Change::PutUser {
            name: key(&name),
            user: Some(User {
                name,
                hash,
                rights: self.rights(),
            }),
        }));
    }
}

impl Screen for UserForm {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        match &self.old {
            Some(u) => format!("User {}", u.name),
            None => "New user".into(),
        }
    }
    fn status(&self, _: &StationState) -> String {
        if self.job.is_some() {
            "Hashing the password…".into()
        } else {
            "Space changes a right. F2 saves".into()
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        if self.job.is_some() {
            return Nav::Stay;
        }
        match a {
            Some(Action::Back) => Nav::Pop,
            Some(Action::Commit) => {
                let name = self.name();
                let (pw, again) = (self.form.get(1), self.form.get(2));
                if name.is_empty() {
                    cx.say("A user needs a name");
                    return Nav::Stay;
                }
                if self.old.is_none() && cx.st().users.contains_key(&key(&name)) {
                    cx.say(format!("There is already a user {name}"));
                    return Nav::Stay;
                }
                if pw != again {
                    cx.say("The two passwords differ");
                    return Nav::Stay;
                }
                if self.old.is_none() && pw.is_empty() {
                    cx.say("A new user needs a password");
                    return Nav::Stay;
                }
                let mut after = cx.st().users.clone();
                after.insert(
                    key(&name),
                    User {
                        name: name.clone(),
                        hash: String::new(),
                        rights: self.rights(),
                    },
                );
                if !has_supervisor(&after) {
                    cx.say("There must be a supervisor");
                    return Nav::Stay;
                }
                if pw.is_empty() {
                    let hash = self
                        .old
                        .as_ref()
                        .map(|u| u.hash.clone())
                        .unwrap_or_default();
                    self.put(cx, hash);
                    return Nav::Pop;
                }
                // Hashing is slow on purpose: a job (rule 2).
                self.job = Some(cx.spawn(Box::new(move |post| {
                    let r = juggler_store::security::hash_password(&pw);
                    post(JobUpdate::Done(Arc::new(Hashed(r))));
                })));
                Nav::Stay
            }
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        if self.job != Some(id) {
            return Nav::Stay;
        }
        if let JobUpdate::Done(any) = u
            && let Some(Hashed(r)) = any.downcast_ref::<Hashed>()
        {
            self.job = None;
            match r {
                Ok(hash) => {
                    self.put(cx, hash.clone());
                    cx.say(format!("Saved {}", self.name()));
                    return Nav::Pop;
                }
                Err(e) => cx.say(e.clone()),
            }
        }
        Nav::Stay
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 70, 11);
        dialog(&mut d.cv, r, Some(&self.title()));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 28);
    }
}

// ------------------------------------------------------------------ joining

pub fn join(addr: &str, user: &str) -> Box<dyn Screen> {
    Box::new(new_join(addr, user, false))
}

/// The Join screen over the station list: Esc goes back to the list.
pub fn join_from_list(addr: &str, user: &str) -> Box<dyn Screen> {
    Box::new(new_join(addr, user, true))
}

fn new_join(addr: &str, user: &str, from_list: bool) -> Join {
    let mut j = Join {
        form: Form::new(vec![
            Field::new("Station", Kind::Fixed, addr),
            Field::new("Name", Kind::Text(40), user),
            Field::new("Password", Kind::Secret(64), ""),
        ]),
        addr: addr.into(),
        job: None,
        from_list,
    };
    // The name is known: start on the password.
    if !user.trim().is_empty() {
        j.form.focus_on(2);
    }
    j
}

/// Joining a shared station that wants a name and password (SPEC section 34).
#[derive(Debug)]
pub struct Join {
    form: Form,
    addr: String,
    job: Option<JobId>,
    /// Opened from the station list: Esc returns to it rather than ending the program.
    from_list: bool,
}

/// The join's result, taken once: an opened station is not shareable between threads.
struct Joined(std::sync::Mutex<Option<Result<Box<Opened>, String>>>);

impl Screen for Join {
    fn modal(&self) -> bool {
        true
    }
    fn section(&self) -> Section {
        Section::Form
    }
    fn title(&self) -> String {
        "Join a shared station".into()
    }
    fn status(&self, _: &StationState) -> String {
        if self.job.is_some() {
            "Joining…".into()
        } else {
            "The station wants a name and password. F2 joins, Esc leaves".into()
        }
    }
    fn key(&mut self, cx: &mut Ctx, a: Option<Action>, k: KeyInput) -> Nav {
        if self.job.is_some() {
            return Nav::Stay;
        }
        match a {
            Some(Action::Back) if self.from_list => Nav::Pop,
            Some(Action::Back) => Nav::Quit,
            Some(Action::Commit) | Some(Action::Open)
                if self.form.focus == 2 || a == Some(Action::Commit) =>
            {
                let Some(opener) = cx.env.opener.clone() else {
                    cx.say("Joining is not available here");
                    return Nav::Stay;
                };
                let (addr, user, pw) = (self.addr.clone(), self.form.get(1), self.form.get(2));
                self.job = Some(cx.spawn(Box::new(move |post| {
                    let r = opener.join(&addr, user.trim(), &pw).map(Box::new);
                    post(JobUpdate::Done(Arc::new(Joined(std::sync::Mutex::new(
                        Some(r),
                    )))));
                })));
                Nav::Stay
            }
            _ => {
                self.form.act(a, k);
                Nav::Stay
            }
        }
    }
    fn job(&mut self, cx: &mut Ctx, id: JobId, u: &JobUpdate) -> Nav {
        if self.job != Some(id) {
            return Nav::Stay;
        }
        let JobUpdate::Done(any) = u else {
            return Nav::Stay;
        };
        self.job = None;
        let taken = any
            .downcast_ref::<Joined>()
            .and_then(|j| j.0.lock().ok().and_then(|mut g| g.take()));
        match taken {
            Some(Ok(o)) => Nav::Open(o),
            Some(Err(e)) => {
                self.form.set(2, "");
                cx.say(e);
                Nav::Stay
            }
            None => Nav::Stay,
        }
    }
    fn draw(&self, d: &mut Draw) {
        let r = centered(d.area, 70, 8);
        dialog(&mut d.cv, r, Some("Join a shared station"));
        self.form.draw(&mut d.cv, r.x + 2, r.y + 2, 12);
    }
}
