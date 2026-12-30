//! The API end to end against an owner thread, as the app runs it (SPEC section 18).

use std::io::{Read, Write};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use juggler_api::{Call, Post, Request, answer, handle, serve};
use juggler_core::clock::{ClockPos, PosRules};
use juggler_core::library::Song;
use juggler_core::log::{Entry, GeneratedHour, Placed};
use juggler_core::policy::Category;
use juggler_core::*;

fn monday() -> Date {
    Date::from_ymd(2026, 10, 5).unwrap()
}

fn id(n: u32) -> SongId {
    SongId::new(&n.to_string()).unwrap()
}

fn station() -> StationState {
    let mut st = StationState::default();
    st.info.call_letters = "WSPL-FM".into();
    let a = CatCode::new('A').unwrap();
    st.policy.categories.insert(
        a,
        Category {
            code: a,
            name: "A".into(),
            display_order: 0,
            pass: Some(1),
        },
    );
    for n in 1..=5 {
        let s = Song::new(id(n), &format!("Title {n}"), "Artist", a, 1, Runtime(180));
        st.stacks.entry(s.key()).or_default().push(s.id);
        st.library.insert(s.id, s);
    }
    let mut h = GeneratedHour::plain(ClockCode::parse("AA").unwrap(), &[]);
    for n in [1, 2] {
        h.entries.push(Entry {
            pos: ClockPos::Music {
                cat: a,
                level: Some(1),
            },
            rules: PosRules::default(),
            song: Some((id(n), Placed::Automatic)),
            dropped: None,
        });
    }
    st.log.insert(DateHour::new(monday(), 9), h);
    st
}

/// An owner thread holding the state; returns the post function and a view of the state.
fn owner(busy: Option<Date>) -> (Post, Arc<Mutex<Arc<StationState>>>) {
    let state = Arc::new(Mutex::new(Arc::new(station())));
    let (tx, rx) = channel::<Call>();
    let s2 = state.clone();
    std::thread::spawn(move || {
        for call in rx {
            let mut st = s2.lock().unwrap();
            let snap = st.clone();
            if let Some((cs, pending)) = answer(call, &snap, busy) {
                let mut n = (*snap).clone();
                n.apply(&cs);
                *st = Arc::new(n);
                pending.saved();
            }
        }
    });
    let tx = Mutex::new(tx);
    (
        Arc::new(move |c| tx.lock().unwrap().send(c).unwrap()),
        state,
    )
}

fn body(r: &juggler_api::Response) -> String {
    String::from_utf8(r.body.clone()).unwrap()
}

#[test]
fn reads() {
    let (post, _) = owner(None);
    let r = handle(&post, None, &Request::new("GET", "/v1/health"));
    assert_eq!((r.status, body(&r).trim()), (200, r#"{"ok":true}"#));
    let r = handle(&post, None, &Request::new("GET", "/v1/station"));
    assert!(
        body(&r).contains("\"call_letters\":\"WSPL-FM\""),
        "{}",
        body(&r)
    );
    assert!(body(&r).contains("\"last_generated\":\"2026-10-05\""));
    let r = handle(&post, None, &Request::new("GET", "/v1/log/2026-10-05"));
    assert_eq!(r.content_type, "application/json");
    assert!(body(&r).contains("\"title\":\"Title 2\""));
    let r = handle(
        &post,
        None,
        &Request::new("GET", "/v1/log/2026-10-05?format=csv"),
    );
    assert!(body(&r).starts_with("date,hour,clock"));
    let r = handle(
        &post,
        None,
        &Request::new("GET", "/v1/log/2026-10-05/text?format=2"),
    );
    assert!(body(&r).contains("Title 1"), "{}", body(&r));
    let r = handle(
        &post,
        None,
        &Request::new("GET", "/v1/automation/2026-10-05"),
    );
    assert_eq!(r.filename.as_deref(), Some("20261005.txt"));
    assert!(body(&r).contains("Title 1"));
    for (url, status) in [
        ("/v1/log/2026-13-05", 400),
        ("/v1/log/2026-10-05/text?format=7", 400),
        ("/v1/nothing", 404),
        ("/", 404),
    ] {
        let r = handle(&post, None, &Request::new("GET", url));
        assert_eq!(r.status, status, "{url}: {}", body(&r));
        assert!(body(&r).contains("\"error\""));
    }
}

fn post_asrun(post: &Post, json: &str) -> juggler_api::Response {
    let mut req = Request::new("POST", "/v1/asrun");
    req.content_type = Some("application/json".into());
    req.body = json.as_bytes().to_vec();
    handle(post, None, &req)
}

#[test]
fn as_run_reconciles_or_refuses_everything() {
    let (post, state) = owner(None);
    let r = post_asrun(
        &post,
        r#"{"plays":[{"date":"2026-10-05","time":"09:00","id":"1"},{"date":"2026-10-05","time":"09:04:10","id":3}]}"#,
    );
    assert_eq!(r.status, 200, "{}", body(&r));
    assert!(body(&r).contains("\"placed\":1"), "{}", body(&r));
    let st = state.lock().unwrap().clone();
    let songs: Vec<_> = st.log[&DateHour::new(monday(), 9)]
        .entries
        .iter()
        .map(|e| e.song)
        .collect();
    assert_eq!(
        songs,
        vec![
            Some((id(1), Placed::Automatic)),
            Some((id(3), Placed::Reconciled))
        ]
    );
    // An unknown song refuses the batch; nothing changes.
    let r = post_asrun(
        &post,
        r#"{"plays":[{"date":"2026-10-05","time":"09:00","id":"4"},{"date":"2026-10-05","time":"09:03","id":"77"}]}"#,
    );
    assert_eq!(r.status, 422, "{}", body(&r));
    assert!(body(&r).contains("77"));
    assert_eq!(*state.lock().unwrap(), st);
    // Bad input.
    assert_eq!(post_asrun(&post, "{").status, 400);
    assert_eq!(post_asrun(&post, r#"{"plays":[]}"#).status, 400);
    // CSV.
    let mut req = Request::new("POST", "/v1/asrun");
    req.content_type = Some("text/csv".into());
    req.body = b"date,time,id\n2026-10-05,09:00,5\n".to_vec();
    let r = handle(&post, None, &req);
    assert_eq!(r.status, 200, "{}", body(&r));
}

#[test]
fn a_date_being_edited_refuses_and_tokens_are_checked() {
    let (post, _) = owner(Some(monday()));
    let r = post_asrun(
        &post,
        r#"{"plays":[{"date":"2026-10-05","time":"09:00","id":"1"}]}"#,
    );
    assert_eq!(r.status, 409, "{}", body(&r));
    let mut req = Request::new("GET", "/v1/health");
    assert_eq!(handle(&post, Some("s3cret"), &req).status, 401);
    req.authorization = Some("Bearer nope".into());
    assert_eq!(handle(&post, Some("s3cret"), &req).status, 401);
    req.authorization = Some("Bearer s3cret".into());
    assert_eq!(handle(&post, Some("s3cret"), &req).status, 200);
}

#[test]
fn over_a_socket() {
    let (post, _) = owner(None);
    assert!(
        serve("0.0.0.0:0", None, post.clone()).is_err(),
        "no token: loopback only"
    );
    let server = serve("127.0.0.1:0", None, post).unwrap();
    let mut s = std::net::TcpStream::connect(server.addr).unwrap();
    s.write_all(b"GET /v1/automation/2026-10-05 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    assert!(out.starts_with("HTTP/1.1 200"), "{out}");
    assert!(out.contains("filename=\"20261005.txt\""), "{out}");
    assert!(out.contains("Title 2"), "{out}");
    drop(server);
}
