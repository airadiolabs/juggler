//! The HTTP API (SPEC section 18): a day's log out, as-run in.
//!
//! The server thread never touches the station state. Each request that needs it becomes a
//! [`Call`] sent to whoever owns the state (the app's event loop, or `juggler serve`), queued
//! behind keys in arrival order (rule 1). A read gets a snapshot back and is formatted here; an
//! as-run is applied by the owner as one change set (rules 3 and 10).

use std::io::Read as _;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use juggler_core::asrun::{self, Play, Summary};
use juggler_core::logformat::{self, Which};
use juggler_core::{ChangeSet, Date, StationState};

pub const DEFAULT_ADDR: &str = "127.0.0.1:8640";
/// Station settings the API reads.
pub const AUTOMATION_FILE: (&str, &str) = ("automation_file", "@YYYY@M@D.txt");
pub const AUTOMATION_FORMAT: (&str, &str) = ("automation_format", "grid");

/// A refusal: HTTP status and the problems.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiError {
    pub status: u16,
    pub problems: Vec<String>,
}

impl ApiError {
    pub fn new(status: u16, msg: impl Into<String>) -> ApiError {
        ApiError {
            status,
            problems: vec![msg.into()],
        }
    }
}

/// What the server asks of the state's owner.
#[derive(Clone, Debug)]
pub enum Call {
    Snapshot(Sender<Arc<StationState>>),
    AsRun(Vec<Play>, Sender<Result<Summary, ApiError>>),
}

/// An as-run applied in memory whose reply waits until its change set is on disk (rule 10):
/// the owner commits the change set, then calls [`Pending::saved`] once the store reports it.
#[derive(Debug)]
pub struct Pending {
    reply: Sender<Result<Summary, ApiError>>,
    summary: Summary,
}

impl Pending {
    pub fn saved(self) {
        let _ = self.reply.send(Ok(self.summary));
    }
    pub fn failed(self, why: &str) {
        let _ = self.reply.send(Err(ApiError::new(
            500,
            format!("the change was not saved: {why}"),
        )));
    }
}

/// Answer a call against the owner's state. `busy`: a date open with unsaved edits in the
/// manual scheduler (Q-97). An as-run that changes the log comes back as a change set to commit
/// and a reply to send once it is saved; everything else is answered here.
pub fn answer(
    call: Call,
    st: &Arc<StationState>,
    busy: Option<Date>,
) -> Option<(ChangeSet, Pending)> {
    match call {
        Call::Snapshot(reply) => {
            let _ = reply.send(st.clone());
            None
        }
        Call::AsRun(plays, reply) => {
            if let Some(d) = busy
                && plays.iter().any(|p| p.date == d)
            {
                let _ = reply.send(Err(ApiError::new(
                    409,
                    format!("{d} is open with unsaved edits in the manual scheduler"),
                )));
                return None;
            }
            match asrun::reconcile(st, &plays) {
                Err(problems) => {
                    let _ = reply.send(Err(ApiError {
                        status: 422,
                        problems,
                    }));
                    None
                }
                Ok((cs, summary)) if cs.is_empty() => {
                    let _ = reply.send(Ok(summary));
                    None
                }
                Ok((cs, summary)) => Some((cs, Pending { reply, summary })),
            }
        }
    }
}

/// How the server reaches the owner of the state.
pub type Post = Arc<dyn Fn(Call) + Send + Sync>;

const WAIT: Duration = Duration::from_secs(10);

fn snapshot(post: &Post) -> Result<Arc<StationState>, ApiError> {
    let (tx, rx) = channel();
    post(Call::Snapshot(tx));
    rx.recv_timeout(WAIT)
        .map_err(|_| ApiError::new(503, "the station did not answer"))
}

fn as_run(post: &Post, plays: Vec<Play>) -> Result<Summary, ApiError> {
    let (tx, rx) = channel();
    post(Call::AsRun(plays, tx));
    rx.recv_timeout(WAIT)
        .map_err(|_| ApiError::new(503, "the station did not answer"))?
}

// ---------------------------------------------------------------- requests and replies

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    /// The path without the query.
    pub path: String,
    pub query: Vec<(String, String)>,
    pub authorization: Option<String>,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn new(method: &str, url: &str) -> Request {
        let (path, q) = url.split_once('?').unwrap_or((url, ""));
        Request {
            method: method.into(),
            path: path.into(),
            query: q
                .split('&')
                .filter(|kv| !kv.is_empty())
                .map(|kv| {
                    let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
                    (k.into(), v.into())
                })
                .collect(),
            authorization: None,
            content_type: None,
            body: Vec::new(),
        }
    }

    fn param(&self, k: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(a, _)| a == k)
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
    /// For `Content-Disposition`.
    pub filename: Option<String>,
}

impl Response {
    fn json(status: u16, v: serde_json::Value) -> Response {
        let mut body = serde_json::to_vec(&v).unwrap_or_default();
        body.push(b'\n');
        Response {
            status,
            content_type: "application/json",
            body,
            filename: None,
        }
    }
    fn text(body: String, content_type: &'static str) -> Response {
        Response {
            status: 200,
            content_type,
            body: body.into_bytes(),
            filename: None,
        }
    }
    fn error(e: ApiError) -> Response {
        let v = if e.problems.len() == 1 {
            serde_json::json!({ "error": e.problems[0] })
        } else {
            serde_json::json!({ "error": "the request was refused", "problems": e.problems })
        };
        Response::json(e.status, v)
    }
}

fn date(s: &str) -> Result<Date, ApiError> {
    Date::parse(s).ok_or_else(|| ApiError::new(400, format!("`{s}` is not a date (YYYY-MM-DD)")))
}

fn which(s: &str) -> Result<Which, ApiError> {
    Ok(match s {
        "grid" => Which::Grid,
        "worksheet" => Which::Worksheet,
        "1" => Which::Format(1),
        "2" => Which::Format(2),
        "3" => Which::Format(3),
        _ => {
            return Err(ApiError::new(
                400,
                "format is 1, 2, 3, worksheet or grid".to_string(),
            ));
        }
    })
}

fn setting<'a>(st: &'a StationState, (k, d): (&str, &'a str)) -> &'a str {
    st.settings.get(k).map(String::as_str).unwrap_or(d)
}

/// Plays from a JSON body `{"plays":[{"date","time","id" | "address"}]}`.
pub fn parse_json(body: &[u8]) -> Result<Vec<Play>, Vec<String>> {
    let v: serde_json::Value =
        serde_json::from_slice(body).map_err(|e| vec![format!("not JSON: {e}")])?;
    let Some(list) = v.get("plays").and_then(|p| p.as_array()) else {
        return Err(vec!["expected {\"plays\": [...]}".into()]);
    };
    let mut out = Vec::new();
    let mut errs = Vec::new();
    for (i, p) in list.iter().enumerate() {
        let f = |k: &str| match p.get(k) {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(serde_json::Value::Number(n)) => n.to_string(),
            _ => String::new(),
        };
        match asrun::play(&f("date"), &f("time"), &f("id"), &f("address")) {
            Ok(p) => out.push(p),
            Err(e) => errs.push(format!("play {}: {e}", i + 1)),
        }
    }
    if errs.is_empty() { Ok(out) } else { Err(errs) }
}

/// Answer one request. `token`: the bearer token required, if any.
pub fn handle(post: &Post, token: Option<&str>, req: &Request) -> Response {
    match route(post, token, req) {
        Ok(r) => r,
        Err(e) => Response::error(e),
    }
}

fn route(post: &Post, token: Option<&str>, req: &Request) -> Result<Response, ApiError> {
    if let Some(t) = token {
        let ok = req
            .authorization
            .as_deref()
            .and_then(|a| a.strip_prefix("Bearer "))
            .is_some_and(|given| given.trim() == t);
        if !ok {
            return Err(ApiError::new(401, "a valid bearer token is needed"));
        }
    }
    let parts: Vec<&str> = req.path.trim_matches('/').split('/').collect();
    match (req.method.as_str(), parts.as_slice()) {
        ("GET", ["v1", "health"]) => Ok(Response::json(200, serde_json::json!({ "ok": true }))),
        ("GET", ["v1", "station"]) => {
            let st = snapshot(post)?;
            let first = st.log.keys().next().map(|a| a.date.to_string());
            let last = st.log.keys().next_back().map(|a| a.date.to_string());
            Ok(Response::json(
                200,
                serde_json::json!({
                    "call_letters": st.info.call_letters,
                    "name": st.info.slogan,
                    "schema": juggler_store::SCHEMA_VERSION,
                    "songs": st.library.len(),
                    "first_generated": first,
                    "last_generated": last,
                }),
            ))
        }
        ("GET", ["v1", "log", d]) => {
            let d = date(d)?;
            let st = snapshot(post)?;
            Ok(match req.param("format").unwrap_or("json") {
                "csv" => Response::text(
                    juggler_store::export::day(&st, d, juggler_store::export::Format::Csv),
                    "text/csv; charset=utf-8",
                ),
                "json" => Response::text(
                    juggler_store::export::day(&st, d, juggler_store::export::Format::Json),
                    "application/json",
                ),
                _ => return Err(ApiError::new(400, "format is json or csv")),
            })
        }
        ("GET", ["v1", "log", d, "text"]) => {
            let d = date(d)?;
            let w = which(req.param("format").unwrap_or("grid"))?;
            let st = snapshot(post)?;
            let text = logformat::render(
                &st,
                &st.log_formats,
                &juggler_core::analysis::Range::days(d, d),
                w,
                true,
            );
            Ok(Response::text(text, "text/plain; charset=utf-8"))
        }
        ("GET", ["v1", "automation", d]) => {
            let d = date(d)?;
            let st = snapshot(post)?;
            let w = which(setting(&st, AUTOMATION_FORMAT))?;
            let name = logformat::file_name(&st, setting(&st, AUTOMATION_FILE), d);
            let mut r = Response::text(
                logformat::automation(&st, &st.log_formats, d, w),
                "text/plain; charset=utf-8",
            );
            r.filename = Some(name.rsplit('/').next().unwrap_or(&name).to_string());
            Ok(r)
        }
        ("POST", ["v1", "asrun"]) => {
            let ct = req.content_type.as_deref().unwrap_or("application/json");
            let plays = if ct.starts_with("text/csv") {
                let text = String::from_utf8_lossy(&req.body);
                asrun::parse_csv(&text)
            } else {
                parse_json(&req.body)
            }
            .map_err(|problems| ApiError {
                status: 400,
                problems,
            })?;
            if plays.is_empty() {
                return Err(ApiError::new(400, "no plays"));
            }
            let s = as_run(post, plays)?;
            Ok(Response::json(
                200,
                serde_json::json!({
                    "hours": s.hours,
                    "placed": s.placed,
                    "added": s.added,
                    "removed": s.removed,
                    "unchanged": s.unchanged,
                }),
            ))
        }
        (_, ["v1", ..]) => Err(ApiError::new(
            404,
            format!("no route {} {}", req.method, req.path),
        )),
        _ => Err(ApiError::new(404, "the API lives under /v1")),
    }
}

// ---------------------------------------------------------------- the server

/// A running server; dropping it stops it.
pub struct Server {
    http: Arc<tiny_http::Server>,
    thread: Option<JoinHandle<()>>,
    pub addr: SocketAddr,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.http.unblock();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The biggest body accepted (an as-run for many days is far smaller).
const BODY_MAX: usize = 16 << 20;

/// Serve on `addr`. Without a token only a loopback address is allowed (Q-97).
pub fn serve(addr: &str, token: Option<String>, post: Post) -> Result<Server, String> {
    let sock: SocketAddr = addr
        .parse()
        .map_err(|_| format!("`{addr}` is not an address like 127.0.0.1:8640"))?;
    if token.is_none() && !sock.ip().is_loopback() {
        return Err(format!(
            "{addr} is not a loopback address: set a token (--api-token or JUGGLER_API_TOKEN)"
        ));
    }
    let http = Arc::new(tiny_http::Server::http(sock).map_err(|e| format!("{addr}: {e}"))?);
    let addr = http
        .server_addr()
        .to_ip()
        .ok_or_else(|| "not an IP address".to_string())?;
    let h = http.clone();
    let thread = std::thread::Builder::new()
        .name("juggler-api".into())
        .spawn(move || {
            for mut rq in h.incoming_requests() {
                let header = |name: &'static str| {
                    rq.headers()
                        .iter()
                        .find(|x| x.field.equiv(name))
                        .map(|x| x.value.as_str().to_string())
                };
                let mut req = Request::new(rq.method().as_str(), rq.url());
                req.authorization = header("Authorization");
                req.content_type = header("Content-Type");
                let mut body = Vec::new();
                let too_big = rq
                    .as_reader()
                    .take(BODY_MAX as u64 + 1)
                    .read_to_end(&mut body)
                    .map_or(true, |n| n > BODY_MAX);
                req.body = body;
                let resp = if too_big {
                    Response::error(ApiError::new(413, "the body is too large"))
                } else {
                    handle(&post, token.as_deref(), &req)
                };
                let mut out = tiny_http::Response::from_data(resp.body)
                    .with_status_code(resp.status)
                    .with_header(
                        tiny_http::Header::from_bytes("Content-Type", resp.content_type)
                            .expect("valid header"),
                    );
                if let Some(f) = resp.filename
                    && let Ok(hd) = tiny_http::Header::from_bytes(
                        "Content-Disposition",
                        format!("attachment; filename=\"{}\"", f.replace('"', "")),
                    )
                {
                    out = out.with_header(hd);
                }
                let _ = rq.respond(out);
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Server {
        http,
        thread: Some(thread),
        addr,
    })
}
