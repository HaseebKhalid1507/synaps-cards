//! The lane's frames (§1.3, §1.4). Framing is synaps-telemetry's, as the
//! pages lane uses it: one JSON object a line. A request is `{"id",
//! "method", "params"}`, a reply `{"id", "result"}` or `{"id", "error"}`, a
//! notification a request without an `id`. Replies may come in any order on
//! every connection.
//!
//! **Readings** (the design names these frames' fields, not their types):
//! an `id` is a number in `0..=2^53` (one every JSON reader takes whole);
//! `params` is an object and may be left out (then `{}`); `wait_ms` and
//! `deadline_ms` are durations from the frame's arrival, since the desk's
//! clock isn't the CLI's; `desk.cancel` names the `desk.call` it withdraws
//! by that frame's `id`; `desk.seen`'s `state` is the entry's state, window
//! and grant, which is what the routing log keeps again (§3.6).

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::code::{Code, Fault, Why};
use super::ids::{DeskId, GrantId, PaneId, RelayBoot, TabId, WindowId};
use super::rid::RequestId;
use super::target::{Chat, Target};
use super::{DEADLINE_MAX_MS, FRAME_MAX, HOST_MAX, WAIT_MAX_MS};
use crate::{Error, decode_json};

/// The largest `id`: 2^53, the last integer every JSON reader holds whole.
pub const ID_MAX: u64 = 1 << 53;
/// Windows in one `desk.summary`, and chats one window shows (one current
/// tab in each of at most 9 panes, F2). **Reading:** one window a process
/// today (F1); 8 leaves room.
pub const WINDOWS_MAX: usize = 8;
pub const SHOWING_MAX: usize = 9;
/// A desk's version, a daemon's boot id and profile, at most.
pub const VERSION_MAX: usize = 64;
pub const BOOT_ID_MAX: usize = 128;
pub const PROFILE_MAX: usize = 64;
/// A command's name: dot-separated words of `[a-z][a-z0-9_]*`, at most 64
/// bytes and 4 words (`state`, `pane.split`).
pub const CMD_MAX: usize = 64;
/// `features` in `hello`, at most, each at most 32 bytes.
pub const FEATURES_MAX: usize = 16;

names!(
    /// Who a connection is, from its `hello` (§1.3).
    Role { Cli = "cli", Desk = "desk" }
);

names!(
    /// Every method of the lane (§1.4).
    Method {
        Hello = "hello",
        Info = "info",
        Call = "call",
        Watch = "watch",
        Routed = "routed",
        DeskCall = "desk.call",
        DeskCancel = "desk.cancel",
        DeskSeen = "desk.seen",
        DeskHello = "desk.hello",
        DeskSummary = "desk.summary",
    }
);

impl Method {
    /// Sent without an `id`, and never answered.
    pub fn is_notification(self) -> bool {
        matches!(self, Method::Routed | Method::DeskCancel | Method::DeskSummary)
    }
}

impl Role {
    /// What a connection of this role may send once its `hello` is
    /// answered (§1.3): a CLI `info`, `call` and `watch`; a desk its own
    /// `desk.*` frames, and replies to the relay's. Anything else is
    /// `unknown_method`, then close. `hello` is only ever the first frame.
    pub fn may_send(self, m: Method) -> bool {
        match self {
            Role::Cli => matches!(m, Method::Info | Method::Call | Method::Watch),
            Role::Desk => matches!(m, Method::DeskHello | Method::DeskSummary),
        }
    }
}

/// One line, read.
#[derive(Clone, Debug, PartialEq)]
pub enum Frame {
    Request { id: u64, method: Method, params: Map<String, Value> },
    Notification { method: Method, params: Map<String, Value> },
    Reply { id: u64, outcome: Result<Value, Failure> },
}

/// A line that isn't a frame: what to answer, and to which `id` if one was
/// read.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub id: Option<u64>,
    pub fault: Fault,
    pub message: String,
}

impl Frame {
    /// One line, without its newline. Past [`FRAME_MAX`] with the newline:
    /// `too_large`, unread. Not UTF-8, not one JSON object (a key twice at
    /// any depth included), or keys a frame doesn't have: `bad_request`. A
    /// `method` the lane doesn't know: `unknown_method`, with its `id`.
    pub fn parse(line: &[u8]) -> Result<Frame, Refused> {
        let refuse = |id, code, message: String| Refused { id, fault: Fault::plain(code), message };
        if line.len() >= FRAME_MAX {
            return Err(refuse(None, Code::TooLarge, format!("a frame is at most {FRAME_MAX} bytes with its newline")));
        }
        let text = std::str::from_utf8(line).map_err(|_| refuse(None, Code::BadRequest, "a frame is UTF-8".into()))?;
        let v = decode_json(text).map_err(|e| refuse(None, Code::BadRequest, format!("not one JSON object ({e})")))?;
        let Value::Object(mut o) = v else {
            return Err(refuse(None, Code::BadRequest, "a frame is one JSON object".into()));
        };
        let id = match o.remove("id") {
            None => None,
            Some(v) => Some(
                v.as_u64()
                    .filter(|n| *n <= ID_MAX)
                    .ok_or_else(|| refuse(None, Code::BadRequest, format!("id is a number from 0 to {ID_MAX}")))?,
            ),
        };
        let bad = |message: &str| refuse(id, Code::BadRequest, message.to_string());
        if let Some(m) = o.remove("method") {
            let Value::String(name) = m else { return Err(bad("method is a string")) };
            let params = match o.remove("params") {
                None => Map::new(),
                Some(Value::Object(p)) => p,
                Some(_) => return Err(bad("params is an object")),
            };
            if let Some(k) = crate::first_key(&o, |_, _| true) {
                return Err(bad(&format!("a request has no {k:?}; it has id, method and params")));
            }
            let method = Method::parse(&name).ok_or_else(|| refuse(id, Code::UnknownMethod, format!("no method {name:?}")))?;
            return Ok(match id {
                Some(id) if !method.is_notification() => Frame::Request { id, method, params },
                None if method.is_notification() => Frame::Notification { method, params },
                Some(_) => return Err(bad(&format!("{method} is a notification: it has no id"))),
                None => return Err(bad(&format!("{method} is a request: it needs an id"))),
            });
        }
        let Some(id) = id else { return Err(bad("a frame has a method, or is a reply with an id")) };
        let outcome = match (o.remove("result"), o.remove("error")) {
            (Some(r), None) => Ok(r),
            (None, Some(e)) => Err(Failure::read(&e).map_err(|m| bad(&format!("error: {m}")))?),
            _ => return Err(bad("a reply has a result or an error, not both")),
        };
        if let Some(k) = crate::first_key(&o, |_, _| true) {
            return Err(bad(&format!("a reply has no {k:?}; it has id, and result or error")));
        }
        Ok(Frame::Reply { id, outcome })
    }
}

/// A request's line. Every line this module writes has its keys in one
/// order in both of serde_json's map orders: a frame's own keys as written
/// here, every object inside it sorted (see the crate docs).
pub fn request(id: u64, method: Method, params: &impl Serialize) -> String {
    #[derive(Serialize)]
    struct Line {
        id: u64,
        method: Method,
        params: Value,
    }
    line(&Line { id, method, params: sorted_value(params) })
}

/// A notification's line.
pub fn notification(method: Method, params: &impl Serialize) -> String {
    #[derive(Serialize)]
    struct Line {
        method: Method,
        params: Value,
    }
    line(&Line { method, params: sorted_value(params) })
}

/// A reply's line: its result, or its error.
pub fn reply(id: u64, outcome: Result<&impl Serialize, &Failure>) -> String {
    #[derive(Serialize)]
    struct Done {
        id: u64,
        result: Value,
    }
    match outcome {
        Ok(r) => line(&Done { id, result: sorted_value(r) }),
        Err(f) => line(&Failed { id: Some(id), error: f }),
    }
}

/// A refused line's error, with its `id` if one was read, else `null`.
pub fn refusal(r: &Refused) -> String {
    let f = Failure { fault: r.fault, message: r.message.clone(), extra: Map::new() };
    line(&Failed { id: r.id, error: &f })
}

#[derive(Serialize)]
struct Failed<'a> {
    id: Option<u64>,
    error: &'a Failure,
}

fn line(v: &impl Serialize) -> String {
    let mut s = serde_json::to_string(v).expect("a frame always serializes");
    s.push('\n');
    s
}

/// `v` as a JSON value with every object's keys inserted in sorted order.
fn sorted_value(v: &impl Serialize) -> Value {
    fn sorted(v: Value) -> Value {
        match v {
            Value::Object(o) => {
                let mut kv: Vec<(String, Value)> = o.into_iter().collect();
                kv.sort_by(|a, b| a.0.cmp(&b.0));
                Value::Object(kv.into_iter().map(|(k, v)| (k, sorted(v))).collect())
            }
            Value::Array(a) => Value::Array(a.into_iter().map(sorted).collect()),
            other => other,
        }
    }
    sorted(serde_json::to_value(v).expect("a frame's part always serializes"))
}

/// An error on the wire (§1.4): `code`, `message`, the reason under its
/// key (`why`, or `detail` for `unknown_outcome`), and any other fields a
/// code adds (`retry_ms`, `rev`, a seen id's `detail.outcome`, the
/// candidates of `ambiguous`).
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub fault: Fault,
    pub message: String,
    pub extra: Map<String, Value>,
}

impl Failure {
    pub fn new(fault: Fault, message: impl Into<String>) -> Self {
        Failure { fault, message: message.into(), extra: Map::new() }
    }

    /// As the wire has it: `code`, `message`, the reason, then the other
    /// fields in sorted order.
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("code".into(), Value::String(self.fault.code().as_str().into()));
        o.insert("message".into(), Value::String(self.message.clone()));
        if let Some(w) = self.fault.why() {
            o.insert(self.fault.code().reason_key().into(), Value::String(w.as_str().into()));
        }
        let mut extra: Vec<(&String, &Value)> = self.extra.iter().filter(|(k, _)| !o.contains_key(k.as_str())).collect();
        extra.sort_by(|a, b| a.0.cmp(b.0));
        for (k, v) in extra {
            o.insert(k.clone(), sorted_value(v));
        }
        Value::Object(o)
    }

    /// From the wire: a known `code`, a string `message`, and a reason from
    /// the code's set under its key, where the code takes one.
    pub fn read(v: &Value) -> Result<Failure, String> {
        let o = v.as_object().ok_or("an object")?;
        let code = o.get("code").and_then(Value::as_str).and_then(Code::parse).ok_or("a known code")?;
        let message = o.get("message").and_then(Value::as_str).ok_or("a message")?.to_string();
        let key = code.reason_key();
        let why = match o.get(key) {
            None => None,
            Some(w) => Some(w.as_str().and_then(Why::parse).ok_or_else(|| format!("{key} isn't a reason {code} takes"))?),
        };
        let fault = Fault::new(code, why).ok_or_else(|| format!("{code} with {key} {why:?}"))?;
        let extra =
            o.iter().filter(|(k, _)| !matches!(k.as_str(), "code" | "message") && *k != key).map(|(k, v)| (k.clone(), v.clone())).collect();
        Ok(Failure { fault, message, extra })
    }
}

impl Serialize for Failure {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let Value::Object(o) = self.to_json() else { unreachable!() };
        let mut m = s.serialize_map(Some(o.len()))?;
        let reason = self.fault.code().reason_key();
        let first = ["code", "message", reason];
        for k in first.iter().filter(|k| o.contains_key(**k)) {
            m.serialize_entry(k, &o[*k])?;
        }
        let mut rest: Vec<(&String, &Value)> = o.iter().filter(|(k, _)| !first.contains(&k.as_str())).collect();
        rest.sort_by(|a, b| a.0.cmp(b.0));
        for (k, v) in rest {
            m.serialize_entry(k, v)?;
        }
        m.end()
    }
}

/// A method's params, read and checked: unknown keys are refused, and so is
/// anything past a bound. The relay answers `bad_params` with it.
pub fn params<T: DeserializeOwned + Check>(p: &Map<String, Value>) -> Result<T, Error> {
    let t: T = serde_json::from_value(Value::Object(p.clone())).map_err(|e| Error::new("params", e.to_string()))?;
    t.check()?;
    Ok(t)
}

/// The bounds serde doesn't hold.
pub trait Check {
    fn check(&self) -> Result<(), Error> {
        Ok(())
    }
}

fn text_ok(path: &str, s: &str, max: usize, empty: bool) -> Result<(), Error> {
    if (s.is_empty() && !empty) || s.len() > max || !s.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
        return Err(Error::new(path, format!("1 to {max} bytes of printable ASCII")));
    }
    Ok(())
}

/// A desk's host label (§4.6): 1 to [`HOST_MAX`] bytes of ASCII letters,
/// digits, `.`, `_` and `-`, from a letter or digit, as `--desk` takes it.
pub fn host_ok(s: &str) -> bool {
    super::target::host_label(s)
}

/// `hello` (any → relay).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hello {
    pub role: Role,
    pub protocol: u32,
}

impl Check for Hello {}

/// A daemon lifetime, as its `Welcome` says (F18).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DaemonLife {
    pub boot_id: String,
    pub generation: u64,
    pub pid: u32,
}

impl Check for DaemonLife {
    fn check(&self) -> Result<(), Error> {
        text_ok("daemon.boot_id", &self.boot_id, BOOT_ID_MAX, true)
    }
}

/// The proven daemon, in `hello`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Daemon {
    pub pid: u32,
    pub generation: u64,
    pub boot_id: String,
    pub profile: Option<String>,
}

impl Daemon {
    pub fn life(&self) -> DaemonLife {
        DaemonLife { boot_id: self.boot_id.clone(), generation: self.generation, pid: self.pid }
    }
}

/// `hello`'s answer. `features` is empty in v1 (Own adds `own`, §8).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Welcome {
    pub relay_boot: RelayBoot,
    pub features: Vec<String>,
    pub daemon: Daemon,
}

impl Check for Welcome {
    fn check(&self) -> Result<(), Error> {
        if self.features.len() > FEATURES_MAX {
            return Err(Error::new("features", format!("at most {FEATURES_MAX}")));
        }
        self.features.iter().try_for_each(|f| text_ok("features", f, 32, false))?;
        self.daemon.life().check()?;
        self.daemon.profile.as_deref().map_or(Ok(()), |p| text_ok("daemon.profile", p, PROFILE_MAX, false))
    }
}

/// `info` (CLI → relay): no params.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Info {}

impl Check for Info {}

/// `info`'s answer: the connected desks. No chat names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Desks {
    pub desks: Vec<DeskInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeskInfo {
    pub id: DeskId,
    pub host: String,
    pub version: String,
    pub windows: Vec<WindowInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowInfo {
    pub id: WindowId,
    pub any: bool,
}

/// A command's name (`pane.split`, `state`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct Cmd(String);

impl Cmd {
    pub fn parse(s: &str) -> Option<Self> {
        let words = || s.split('.');
        let word = |w: &str| {
            w.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
                && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        };
        let ok = s.len() <= CMD_MAX && words().count() <= 4 && words().all(word);
        ok.then(|| Cmd(s.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The reads (§3.4): never reserved, cached or logged for routing
    /// (§3.6). `watch` and `visible` join in D4.
    pub fn is_read(&self) -> bool {
        READS.contains(&self.0.as_str())
    }
}

/// D2's reads, which go as `call`s.
pub const READS: &[&str] = &["state", "commands", "log"];

impl<'de> Deserialize<'de> for Cmd {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = <std::borrow::Cow<'de, str>>::deserialize(d)?;
        Cmd::parse(&s).ok_or_else(|| serde::de::Error::custom(format_args!("not a command: {s:?}")))
    }
}

/// `call` (CLI → relay): one command, or a read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub request_id: RequestId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
    pub cmd: Cmd,
    #[serde(default)]
    pub args: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub if_rev: Option<u64>,
    pub wait_ms: u64,
    pub deadline_ms: u64,
}

/// §2.3's rule across a target's selectors, the one `Target::from_flags`
/// keeps: wherever a target comes in, it means the same.
impl Check for Target {
    fn check(&self) -> Result<(), Error> {
        if self.showing.is_some() && (self.desk.is_some() || self.window.is_some()) {
            return Err(Error::new("target.showing", "it picks the desk and the window; a target with it names neither"));
        }
        Ok(())
    }
}

impl Check for Call {
    fn check(&self) -> Result<(), Error> {
        if let Some(t) = &self.target {
            t.check()?;
        }
        if self.wait_ms > WAIT_MAX_MS {
            return Err(Error::new("wait_ms", format!("at most {WAIT_MAX_MS}")));
        }
        if self.deadline_ms == 0 || self.deadline_ms > DEADLINE_MAX_MS {
            return Err(Error::new("deadline_ms", format!("1 to {DEADLINE_MAX_MS}")));
        }
        Ok(())
    }
}

impl Call {
    /// Its `op` (§3.6), with its target as given (none is the empty one).
    pub fn op(&self) -> super::Op {
        super::Op::of(self.cmd.as_str(), &self.args, self.if_rev, &self.target.clone().unwrap_or_default())
    }
}

/// What a call reached, every id full (§3.5's `target`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reached {
    pub desk: DeskId,
    pub window: WindowId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<PaneId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<TabId>,
}

/// Every reply's lifetimes (§2.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Life {
    pub daemon: DaemonLife,
    pub relay_boot: RelayBoot,
    pub desk_epoch: u64,
}

names!(
    /// Who a call ran as. v1 knows one subject (§2.4).
    Subject { Any = "any" }
);

/// `call`'s answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Called {
    pub request_id: RequestId,
    pub target: Reached,
    pub rev: u64,
    pub result: Value,
    pub subject: Subject,
    pub grant: GrantId,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub replayed: bool,
    pub life: Life,
}

/// `routed` (relay → CLI), once the relay hands the call to a desk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Routed {
    pub request_id: RequestId,
    pub desk: DeskId,
}

impl Check for Routed {}

/// `desk.call` (relay → desk): the call, with the window and grant the
/// relay pinned for its id, and the caller's pid (audit only, never
/// identity, §1.5). `deadline_ms` is what is left of the CLI's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeskCall {
    pub request_id: RequestId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
    pub cmd: Cmd,
    #[serde(default)]
    pub args: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub if_rev: Option<u64>,
    pub wait_ms: u64,
    pub deadline_ms: u64,
    pub window: WindowId,
    pub grant: GrantId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer_pid: Option<u32>,
}

impl Check for DeskCall {
    fn check(&self) -> Result<(), Error> {
        self.call().check()
    }
}

impl DeskCall {
    pub fn of(call: &Call, window: WindowId, grant: GrantId, deadline_ms: u64, peer_pid: Option<u32>) -> Self {
        DeskCall {
            request_id: call.request_id.clone(),
            target: call.target.clone(),
            cmd: call.cmd.clone(),
            args: call.args.clone(),
            if_rev: call.if_rev,
            wait_ms: call.wait_ms,
            deadline_ms,
            window,
            grant,
            peer_pid,
        }
    }

    /// The call it carries (its `op` is the same).
    pub fn call(&self) -> Call {
        Call {
            request_id: self.request_id.clone(),
            target: self.target.clone(),
            cmd: self.cmd.clone(),
            args: self.args.clone(),
            if_rev: self.if_rev,
            wait_ms: self.wait_ms,
            deadline_ms: self.deadline_ms,
        }
    }
}

/// `desk.cancel` (relay → desk): withdraw the waiter of one `desk.call`,
/// whose CLI connection closed. The desk still answers that `desk.call`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeskCancel {
    pub request_id: RequestId,
    pub call: u64,
}

impl Check for DeskCancel {}

/// `desk.seen` (relay → desk): does it hold this id?
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeskSeen {
    pub request_id: RequestId,
}

impl Check for DeskSeen {}

names!(
    /// A desk entry's state (§3.6).
    EntryState {
        Waiting = "waiting",
        Refused = "refused",
        Committed = "committed",
        Cancelled = "cancelled",
        Dead = "dead",
    }
);

/// `desk.seen`'s answer: the entry, if the desk holds one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seen {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<Held>,
}

impl Check for Seen {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Held {
    pub is: EntryState,
    pub window: WindowId,
    pub grant: GrantId,
}

/// `desk.hello` (desk → relay), after `hello`: answered `{}`, or
/// `wrong_daemon` or `duplicate`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeskHello {
    pub instance: DeskId,
    pub host: String,
    pub version: String,
    pub daemon: DaemonLife,
}

impl Check for DeskHello {
    fn check(&self) -> Result<(), Error> {
        if !host_ok(&self.host) {
            return Err(Error::new("host", format!("1 to {HOST_MAX} bytes of letters, digits, '.', '_' and '-'")));
        }
        text_ok("version", &self.version, VERSION_MAX, false)?;
        self.daemon.check()
    }
}

/// `desk.summary` (desk → relay): each window's Any, grant and the chats it
/// shows. On change, at most 4 a second (§1.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Summary {
    pub windows: Vec<WindowSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowSummary {
    pub id: WindowId,
    pub any: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant: Option<GrantId>,
    #[serde(default)]
    pub showing: Vec<Chat>,
}

impl Check for Summary {
    fn check(&self) -> Result<(), Error> {
        if self.windows.len() > WINDOWS_MAX {
            return Err(Error::new("windows", format!("at most {WINDOWS_MAX}")));
        }
        for (i, w) in self.windows.iter().enumerate() {
            if w.any != w.grant.is_some() {
                return Err(Error::new(format!("windows.{i}"), "a window has a grant exactly while it has Any"));
            }
            if w.showing.len() > SHOWING_MAX {
                return Err(Error::new(format!("windows.{i}.showing"), format!("at most {SHOWING_MAX}")));
            }
            if self.windows[..i].iter().any(|o| o.id == w.id) {
                return Err(Error::new(format!("windows.{i}.id"), format!("{} twice", w.id)));
            }
            if w.grant.is_some() && self.windows[..i].iter().any(|o| o.grant == w.grant) {
                return Err(Error::new(format!("windows.{i}.grant"), "a grant is one window's: each enabling mints its own"));
            }
        }
        Ok(())
    }
}

/// `unsupported: phase`: `watch` waits for D4.
pub fn not_yet(m: Method) -> Failure {
    Failure::new(Fault::with(Code::Unsupported, Why::Phase), format!("{m} comes in a later phase"))
}
