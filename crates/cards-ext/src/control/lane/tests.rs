//! The control lane over real sockets (`docs/control.md` §1.3, §1.4, §5.3;
//! family 1's relay side): a fake CLI and a fake desk on a fake clock, each
//! line read as it arrives.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use cards_spec::control::frame::Daemon;
use cards_spec::control::rid::{BootTag, Clock, RequestId};
use cards_spec::control::{DeskId, GrantId, HORIZON_MS};
use serde_json::{Value, json};

use super::*;
use crate::page::store::tests::Tmp;

const BOOT: &str = "9c41d2e0";

fn daemon() -> Daemon {
    Daemon { pid: 41, generation: 2, boot_id: "b-1".into(), profile: None }
}

struct T {
    _tmp: Tmp,
    lane: Option<Lane>,
    path: PathBuf,
    ms: Arc<AtomicU64>,
}

fn at(ms: u64) -> Clock {
    Clock { boot: BootTag::parse(BOOT).unwrap(), ms }
}

fn lane_with(limits: Limits, start_ms: u64) -> T {
    let tmp = Tmp::new("control");
    let run = tmp.0.join("run");
    std::fs::create_dir_all(&run).unwrap();
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o700)).unwrap();
    let ms = Arc::new(AtomicU64::new(start_ms));
    let m2 = ms.clone();
    let cfg = Cfg { limits, me: sys::uid(), daemon: daemon(), clock: Arc::new(move || at(m2.load(Ordering::SeqCst))), peers_as: None };
    let lane = bind(&run, None, cfg).unwrap();
    let path = lane.path.clone();
    assert_eq!(path, run.join("synaps-desk-control.sock"));
    T { _tmp: tmp, lane: Some(lane), path, ms }
}

const T0: u64 = 1_000_000;

fn lane() -> T {
    lane_with(LIMITS, T0)
}

impl Drop for T {
    fn drop(&mut self) {
        if let Some(l) = self.lane.take() {
            l.stop();
        }
    }
}

/// One end of a connection, read a line at a time.
struct End {
    w: UnixStream,
    r: BufReader<UnixStream>,
}

impl End {
    fn to(t: &T) -> End {
        let s = UnixStream::connect(&t.path).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        End { w: s.try_clone().unwrap(), r: BufReader::new(s) }
    }

    fn line(&mut self, v: &Value) {
        let mut s = v.to_string();
        s.push('\n');
        self.w.write_all(s.as_bytes()).unwrap();
    }

    fn raw(&mut self, b: &[u8]) {
        self.w.write_all(b).unwrap();
    }

    fn read(&mut self) -> Value {
        let mut s = String::new();
        let n = self.r.read_line(&mut s).unwrap();
        assert!(n > 0, "closed");
        serde_json::from_str(&s).unwrap()
    }

    /// Whether the far end closed (no more lines).
    fn closed(&mut self) -> bool {
        let mut s = String::new();
        matches!(self.r.read_line(&mut s), Ok(0))
    }

    fn hello(t: &T, role: &str) -> End {
        let mut e = End::to(t);
        e.line(&json!({"id": 0, "method": "hello", "params": {"role": role, "protocol": 1}}));
        let w = e.read();
        assert_eq!(w["result"]["daemon"], json!({"pid": 41, "generation": 2, "boot_id": "b-1", "profile": null}), "{w}");
        assert_eq!(w["result"]["relay_boot"], json!(t.lane.as_ref().unwrap().boot().to_string()));
        assert_eq!(w["result"]["features"], json!([]));
        e
    }
}

fn desk_id(n: u8) -> DeskId {
    DeskId::mint([n; 16])
}

fn grant(n: u8) -> GrantId {
    GrantId::mint([n; 8])
}

/// A desk through its handshake, w1 with Any under grant `g`, stamped now.
fn desk(t: &T, n: u8, g: u8) -> End {
    let mut d = End::hello(t, "desk");
    d.line(&json!({"id": 1, "method": "desk.hello", "params": {"instance": desk_id(n), "host": "bella", "version": "0.9", "daemon": {"boot_id": "b-1", "generation": 2, "pid": 41}}}));
    assert_eq!(d.read(), json!({"id": 1, "result": {}}));
    d.line(&json!({"method": "desk.summary", "params": {"windows": [{"id": "w1", "any": true, "grant": grant(g), "showing": []}]}}));
    // The summary has no answer: wait until the relay holds it.
    let mut c = End::hello(t, "cli");
    for _ in 0..200 {
        c.line(&json!({"id": 9, "method": "info"}));
        let r = c.read();
        if r["result"]["desks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["id"] == json!(desk_id(n)) && x["windows"] == json!([{"id": "w1", "any": true}]))
        {
            return d;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the summary never landed");
}

fn rid(t: &T, n: u8) -> RequestId {
    RequestId::mint(at(t.ms.load(Ordering::SeqCst)), [n; 16])
}

fn call(id: u64, rid: &RequestId, cmd: &str) -> Value {
    json!({"id": id, "method": "call", "params": {"request_id": rid, "cmd": cmd, "args": {}, "wait_ms": 5000, "deadline_ms": 15000}})
}

fn tick(t: &T, ms: u64) {
    t.ms.fetch_add(ms, Ordering::SeqCst);
}

#[test]
fn a_call_is_routed_forwarded_and_answered() {
    let t = lane();
    let mut d = desk(&t, 1, 1);
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    let r = rid(&t, 1);
    c.line(&call(5, &r, "pane.split"));
    assert_eq!(c.read(), json!({"method": "routed", "params": {"request_id": r, "desk": desk_id(1)}}));
    let dc = d.read();
    assert_eq!(dc["method"], json!("desk.call"));
    let p = &dc["params"];
    assert_eq!((p["request_id"].clone(), p["window"].clone(), p["grant"].clone()), (json!(r), json!("w1"), json!(grant(1))));
    assert_eq!(p["peer_pid"], json!(std::process::id()), "audit only");
    assert_eq!(p["deadline_ms"], json!(15000));
    d.line(&json!({"id": dc["id"], "result": {"pane": "p3"}}));
    assert_eq!(c.read(), json!({"id": 5, "result": {"pane": "p3"}}));
}

#[test]
fn replies_come_back_in_the_order_the_desk_answers() {
    let t = lane();
    let mut d = desk(&t, 1, 1);
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    let (a, b) = (rid(&t, 1), rid(&t, 2));
    c.line(&call(1, &a, "pane.split"));
    c.line(&call(2, &b, "state"));
    let first = d.read();
    let second = d.read();
    d.line(&json!({"id": second["id"], "result": {"second": true}}));
    d.line(&json!({"id": first["id"], "error": {"code": "busy", "message": "a gesture", "why": "gesture"}}));
    let mut got = Vec::new();
    while got.len() < 2 {
        let v = c.read();
        if v.get("id").is_some() {
            got.push(v);
        }
    }
    assert_eq!(got[0], json!({"id": 2, "result": {"second": true}}));
    assert_eq!(got[1], json!({"id": 1, "error": {"code": "busy", "message": "a gesture", "why": "gesture"}}));
}

#[test]
fn a_refused_call_never_reaches_a_desk() {
    let t = lane();
    let mut c = End::hello(&t, "cli");
    c.line(&call(1, &rid(&t, 1), "pane.split"));
    assert_eq!(c.read()["error"]["code"], json!("no_desk"));
    let mut d = desk(&t, 1, 1);
    // Minted before the grant's stamp: refused at the relay.
    let early = RequestId::mint(at(T0), [7; 16]);
    c.line(&call(2, &early, "pane.split"));
    let e = c.read();
    assert_eq!(
        (e["id"].clone(), e["error"]["code"].clone(), e["error"]["why"].clone()),
        (json!(2), json!("not_allowed"), json!("id_predates_grant"))
    );
    tick(&t, HORIZON_MS + 10);
    c.line(&call(3, &rid(&t, 3), "pane.split"));
    assert_eq!(c.read()["method"], json!("routed"), "a fresh id goes");
    assert_eq!(d.read()["method"], json!("desk.call"));
}

#[test]
fn a_desk_gone_with_a_call_in_flight_is_desk_gone() {
    let t = lane();
    let mut d = desk(&t, 1, 1);
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    let r = rid(&t, 1);
    c.line(&call(1, &r, "pane.split"));
    assert_eq!(c.read()["method"], json!("routed"));
    assert_eq!(d.read()["method"], json!("desk.call"));
    drop(d);
    let e = c.read();
    assert_eq!(
        (e["id"].clone(), e["error"]["code"].clone(), e["error"]["detail"].clone()),
        (json!(1), json!("unknown_outcome"), json!("desk_gone"))
    );
    // A resend of the same id: still pinned there, and it is gone.
    c.line(&call(2, &r, "pane.split"));
    assert_eq!(c.read()["error"]["detail"], json!("desk_gone"));
    // Back on a new connection: the resend reaches it.
    let mut d = desk(&t, 1, 1);
    c.line(&call(3, &r, "pane.split"));
    assert_eq!(c.read()["method"], json!("routed"));
    assert_eq!(d.read()["params"]["request_id"], json!(r));
}

#[test]
fn a_cli_gone_withdraws_its_call() {
    let t = lane();
    let mut d = desk(&t, 1, 1);
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    let r = rid(&t, 1);
    c.line(&call(1, &r, "pane.split"));
    assert_eq!(c.read()["method"], json!("routed"));
    let dc = d.read();
    drop(c);
    let cancel = d.read();
    assert_eq!(cancel, json!({"method": "desk.cancel", "params": {"request_id": r, "call": dc["id"]}}));
    // Its answer, when it comes, goes nowhere, and the lane carries on.
    d.line(&json!({"id": dc["id"], "error": {"code": "cancelled", "message": "m", "why": "disconnected"}}));
    let mut c = End::hello(&t, "cli");
    c.line(&json!({"id": 4, "method": "info"}));
    assert_eq!(c.read()["id"], json!(4));
}

#[test]
fn each_role_sends_only_its_own() {
    let t = lane();
    let mut c = End::hello(&t, "cli");
    c.line(&json!({"id": 1, "method": "desk.hello", "params": {}}));
    assert_eq!(c.read()["error"]["code"], json!("unknown_method"));
    assert!(c.closed());
    let mut d = End::hello(&t, "desk");
    d.line(&call(1, &rid(&t, 1), "state"));
    assert_eq!(d.read()["error"]["code"], json!("unknown_method"));
    assert!(d.closed());
    let mut c = End::hello(&t, "cli");
    c.line(&json!({"id": 1, "method": "hello", "params": {"role": "cli", "protocol": 1}}));
    assert_eq!(c.read()["error"]["code"], json!("unknown_method"), "hello is the first frame only");
    assert!(c.closed());
    let mut c = End::hello(&t, "cli");
    c.line(&json!({"id": 1, "method": "watch", "params": {}}));
    let e = c.read();
    assert_eq!((e["error"]["code"].clone(), e["error"]["why"].clone()), (json!("unsupported"), json!("phase")));
}

#[test]
fn the_first_frame_is_hello_within_its_time() {
    let t = lane_with(Limits { hello: Duration::from_millis(100), ..LIMITS }, T0);
    let mut c = End::to(&t);
    c.line(&json!({"id": 1, "method": "info"}));
    assert_eq!(c.read()["error"]["code"], json!("unknown_method"));
    assert!(c.closed());
    let mut c = End::to(&t);
    c.line(&json!({"id": 1, "method": "hello", "params": {"role": "cli", "protocol": 2}}));
    assert_eq!(c.read()["error"]["code"], json!("protocol"));
    assert!(c.closed());
    let mut c = End::to(&t);
    c.line(&json!({"id": 1, "method": "hello", "params": {"role": "relay", "protocol": 1}}));
    assert_eq!(c.read()["error"]["code"], json!("bad_params"));
    assert!(c.closed());
    let mut c = End::to(&t);
    std::thread::sleep(Duration::from_millis(300));
    assert!(c.closed(), "no hello in time");
}

#[test]
fn a_frame_past_64_kib_is_too_large_and_closes() {
    let t = lane();
    let mut c = End::hello(&t, "cli");
    // 64 KiB with no newline yet is past it (the newline counts).
    c.raw(&vec![b'x'; spec::FRAME_MAX]);
    assert_eq!(c.read()["error"]["code"], json!("too_large"));
    assert!(c.closed());
    // 64 KiB with its newline is a frame: not JSON, so bad_request, and
    // the connection stays.
    let mut c = End::hello(&t, "cli");
    let mut edge = vec![b'x'; spec::FRAME_MAX - 1];
    edge.push(b'\n');
    c.raw(&edge);
    assert_eq!(c.read()["error"]["code"], json!("bad_request"));
    c.line(&json!({"id": 3, "method": "info"}));
    assert_eq!(c.read()["id"], json!(3));
    // A bad line short of it is answered, and the connection stays.
    let mut c = End::hello(&t, "cli");
    c.raw(b"nope\n");
    assert_eq!(c.read()["error"]["code"], json!("bad_request"));
    c.line(&json!({"id": 2, "method": "info"}));
    assert_eq!(c.read()["id"], json!(2));
}

#[test]
fn a_desk_of_another_daemon_or_twice_is_refused() {
    let t = lane();
    let mut d = End::hello(&t, "desk");
    d.line(&json!({"id": 1, "method": "desk.hello", "params": {"instance": desk_id(1), "host": "bella", "version": "0.9", "daemon": {"boot_id": "b-1", "generation": 3, "pid": 41}}}));
    assert_eq!(d.read()["error"]["code"], json!("wrong_daemon"));
    assert!(d.closed());
    // A second hello of a connected instance: duplicate, and the old one is
    // pinged; it answers, so it stays.
    let mut old = desk(&t, 1, 1);
    let mut new = End::hello(&t, "desk");
    new.line(&json!({"id": 1, "method": "desk.hello", "params": {"instance": desk_id(1), "host": "bella", "version": "0.9", "daemon": {"boot_id": "b-1", "generation": 2, "pid": 41}}}));
    assert_eq!(new.read()["error"]["code"], json!("duplicate"));
    let ping = old.read();
    assert_eq!(ping["method"], json!("desk.seen"));
    old.line(&json!({"id": ping["id"], "result": {}}));
    std::thread::sleep(LIMITS.ping + Duration::from_millis(300));
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    c.line(&call(1, &rid(&t, 1), "state"));
    assert_eq!(c.read()["method"], json!("routed"));
    assert_eq!(old.read()["method"], json!("desk.call"), "the old one kept its place");
}

#[test]
fn a_silent_duplicate_is_replaced() {
    let t = lane_with(Limits { ping: Duration::from_millis(100), ..LIMITS }, T0);
    let mut old = desk(&t, 1, 1);
    let mut new = End::hello(&t, "desk");
    new.line(&json!({"id": 1, "method": "desk.hello", "params": {"instance": desk_id(1), "host": "bella", "version": "0.9", "daemon": {"boot_id": "b-1", "generation": 2, "pid": 41}}}));
    assert_eq!(new.read()["error"]["code"], json!("duplicate"));
    assert_eq!(old.read()["method"], json!("desk.seen"));
    assert!(old.closed(), "unanswered: closed");
    std::thread::sleep(Duration::from_millis(200));
    let _again = desk(&t, 1, 1);
}

#[test]
fn after_a_reload_an_id_is_asked_of_the_desks() {
    let t = lane();
    let mut d = desk(&t, 1, 1);
    let mut c = End::hello(&t, "cli");
    let old = RequestId::mint(at(T0 - 5_000), [3; 16]);
    c.line(&call(1, &old, "pane.split"));
    let ask = d.read();
    assert_eq!((ask["method"].clone(), ask["params"].clone()), (json!("desk.seen"), json!({"request_id": old})));
    d.line(&json!({"id": ask["id"], "result": {"state": {"is": "committed", "window": "w1", "grant": grant(1)}}}));
    assert_eq!(c.read()["method"], json!("routed"));
    let dc = d.read();
    assert_eq!(dc["method"], json!("desk.call"));
    assert!(dc["params"]["deadline_ms"].as_u64().unwrap() <= 15000);
    // No desk holds another: relay_restarted, once the desk says so.
    let other = RequestId::mint(at(T0 - 5_000), [4; 16]);
    c.line(&call(2, &other, "pane.split"));
    let ask = d.read();
    d.line(&json!({"id": ask["id"], "result": {}}));
    let e = c.read();
    assert_eq!((e["id"].clone(), e["error"]["detail"].clone()), (json!(2), json!("relay_restarted")));
}

#[test]
fn a_desk_that_doesnt_answer_seen_counts_as_not_here() {
    let t = lane_with(Limits { seen: Duration::from_millis(100), ..LIMITS }, T0);
    let mut d = desk(&t, 1, 1);
    let mut c = End::hello(&t, "cli");
    c.line(&call(1, &RequestId::mint(at(T0 - 5_000), [3; 16]), "pane.split"));
    assert_eq!(d.read()["method"], json!("desk.seen"));
    assert_eq!(c.read()["error"]["detail"], json!("relay_restarted"));
}

#[test]
fn another_user_is_closed_before_a_byte_is_read() {
    let tmp = Tmp::new("control-user");
    let run = tmp.0.join("run");
    std::fs::create_dir_all(&run).unwrap();
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o700)).unwrap();
    let cfg = Cfg { limits: LIMITS, me: sys::uid(), daemon: daemon(), clock: Arc::new(|| at(T0)), peers_as: Some(sys::uid() + 1) };
    let lane = bind(&run, Some("work"), cfg).unwrap();
    assert_eq!(lane.path, run.join("synaps-desk-control-work.sock"));
    let mut s = UnixStream::connect(&lane.path).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    // A hello, which another user's connection never gets an answer to:
    // it is closed at once, not at hello's 2 s.
    let _ = s.write_all(b"{\"id\":0,\"method\":\"hello\",\"params\":{\"role\":\"cli\",\"protocol\":1}}\n");
    let start = std::time::Instant::now();
    let mut r = BufReader::new(s);
    let mut line = String::new();
    assert!(matches!(r.read_line(&mut line), Ok(0) | Err(_)) && line.is_empty(), "closed, nothing said: {line:?}");
    assert!(start.elapsed() < Duration::from_millis(1_500), "closed at accept, not at hello's time");
    lane.stop();
    assert!(!run.join("synaps-desk-control-work.sock").exists(), "stop removes the path");
}

#[test]
fn in_flight_calls_are_bounded_per_connection() {
    let t = lane();
    let mut d = desk(&t, 1, 1);
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    for n in 0..4 {
        c.line(&call(n, &rid(&t, n as u8), "pane.split"));
        assert_eq!(c.read()["method"], json!("routed"));
        assert_eq!(d.read()["method"], json!("desk.call"));
    }
    c.line(&call(9, &rid(&t, 9), "pane.split"));
    assert_eq!(c.read()["error"]["code"], json!("overloaded"));
}

/// §5.3's connection caps: per role at hello, and all of them at accept.
#[test]
fn connections_are_bounded_per_role_and_in_all() {
    let t = lane_with(Limits { cli_conns: 2, desk_conns: 1, ..LIMITS }, T0);
    let _d = desk(&t, 1, 1);
    // `desk()` held a CLI of its own for a moment; let it go.
    std::thread::sleep(Duration::from_millis(100));
    let _c1 = End::hello(&t, "cli");
    let _c2 = End::hello(&t, "cli");
    let mut c3 = End::to(&t);
    let refused = c3.read();
    assert_eq!(refused["error"]["code"], json!("overloaded"), "the fourth, at accept: {refused}");
    drop(c3);
    drop(_c2);
    std::thread::sleep(Duration::from_millis(100));
    let mut d2 = End::to(&t);
    d2.line(&json!({"id": 0, "method": "hello", "params": {"role": "desk", "protocol": 1}}));
    assert_eq!(d2.read()["error"]["code"], json!("overloaded"), "a second desk, at hello");
    assert!(d2.closed());
    std::thread::sleep(Duration::from_millis(100));
    let _c2 = End::hello(&t, "cli");
}

/// A CLI idles out; a desk never does.
#[test]
fn a_cli_idles_out_and_a_desk_doesnt() {
    let t = lane_with(Limits { idle: Duration::from_millis(200), ..LIMITS }, T0);
    let mut d = desk(&t, 1, 1);
    let mut c = End::hello(&t, "cli");
    std::thread::sleep(Duration::from_millis(400));
    assert!(c.closed(), "idle past its time");
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    c.line(&call(1, &rid(&t, 1), "state"));
    assert_eq!(c.read()["method"], json!("routed"));
    assert_eq!(d.read()["method"], json!("desk.call"), "the desk, idle as long, still there");
}

/// A connection's output past its bound closes it: a CLI's at its own
/// bound, a desk's at its own.
#[test]
fn output_past_a_connections_bound_closes_it() {
    let t = lane_with(Limits { pending_cli: 600, ..LIMITS }, T0);
    let mut d = desk(&t, 1, 1);
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    c.line(&call(1, &rid(&t, 1), "state"));
    assert_eq!(c.read()["method"], json!("routed"));
    let dc = d.read();
    assert_eq!(dc["method"], json!("desk.call"), "a desk's line is past the CLI's bound, not its own");
    d.line(&json!({"id": dc["id"], "result": {"big": "x".repeat(700)}}));
    assert!(c.closed(), "the reply would pass the CLI's 600 bytes");
}

/// A desk that leaves before it answers `desk.seen` is "not here" at once.
#[test]
fn a_desk_gone_during_seen_settles_it_at_once() {
    let t = lane_with(Limits { seen: Duration::from_secs(20), ..LIMITS }, T0);
    let mut d = desk(&t, 1, 1);
    let mut c = End::hello(&t, "cli");
    c.line(&call(1, &RequestId::mint(at(T0 - 5_000), [3; 16]), "pane.split"));
    assert_eq!(d.read()["method"], json!("desk.seen"));
    let start = std::time::Instant::now();
    drop(d);
    assert_eq!(c.read()["error"]["detail"], json!("relay_restarted"));
    assert!(start.elapsed() < Duration::from_secs(5), "not at the 20 s");
}

/// One CLI's going leaves another's `desk.seen` in place.
#[test]
fn a_cli_gone_leaves_anothers_seen() {
    let t = lane();
    let mut d = desk(&t, 1, 1);
    let mut c = End::hello(&t, "cli");
    let old = RequestId::mint(at(T0 - 5_000), [3; 16]);
    c.line(&call(1, &old, "pane.split"));
    let ask = d.read();
    assert_eq!(ask["method"], json!("desk.seen"));
    let other = End::hello(&t, "cli");
    drop(other);
    std::thread::sleep(Duration::from_millis(100));
    d.line(&json!({"id": ask["id"], "result": {"state": {"is": "committed", "window": "w1", "grant": grant(1)}}}));
    assert_eq!(c.read()["method"], json!("routed"));
}

fn hello_of(n: u8) -> Value {
    json!({"id": 1, "method": "desk.hello", "params": {"instance": desk_id(n), "host": "bella", "version": "0.9", "daemon": {"boot_id": "b-1", "generation": 2, "pid": 41}}})
}

/// A second `desk.hello` on one connection is `protocol`, and closes it,
/// as every refusal of `desk.hello` does.
#[test]
fn a_desk_hello_twice_closes() {
    let t = lane();
    let mut d = desk(&t, 1, 1);
    d.line(&hello_of(1));
    assert_eq!(d.read()["error"]["code"], json!("protocol"));
    assert!(d.closed());
}

/// The ping's id is its own: a call sent to the old desk while the ping
/// is out gets its own answer, not the ping's.
#[test]
fn a_pings_answer_is_never_a_calls() {
    let t = lane();
    let mut old = desk(&t, 1, 1);
    let mut new = End::hello(&t, "desk");
    new.line(&hello_of(1));
    assert_eq!(new.read()["error"]["code"], json!("duplicate"));
    assert!(new.closed(), "closed, and gone from the router");
    let ping = old.read();
    assert_eq!(ping["method"], json!("desk.seen"));
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    c.line(&call(1, &rid(&t, 1), "state"));
    assert_eq!(c.read()["method"], json!("routed"));
    let dc = old.read();
    assert_eq!(dc["method"], json!("desk.call"));
    assert_ne!(dc["id"], ping["id"]);
    old.line(&json!({"id": ping["id"], "result": {}}));
    old.line(&json!({"id": dc["id"], "result": {"the": "call's"}}));
    assert_eq!(c.read(), json!({"id": 1, "result": {"the": "call's"}}));
}

/// Two desks asked: each answer counts, and the second settles it at once.
#[test]
fn every_desk_asked_answers_seen() {
    let t = lane_with(Limits { seen: Duration::from_secs(20), ..LIMITS }, T0);
    let mut a = desk(&t, 1, 1);
    let mut b = desk(&t, 2, 2);
    let mut c = End::hello(&t, "cli");
    c.line(&call(1, &RequestId::mint(at(T0 - 5_000), [3; 16]), "pane.split"));
    let (qa, qb) = (a.read(), b.read());
    assert_eq!((qa["method"].clone(), qb["method"].clone()), (json!("desk.seen"), json!("desk.seen")));
    assert_ne!(qa["id"], qb["id"], "one id each");
    a.line(&json!({"id": qa["id"], "result": {}}));
    b.line(&json!({"id": qb["id"], "result": {}}));
    assert_eq!(c.read()["error"]["detail"], json!("relay_restarted"), "both said, before the 20 s");
}

/// Two `desk.seen` fan-outs at once: the first settling leaves the
/// second's question open.
#[test]
fn two_seen_fanouts_settle_apart() {
    let t = lane_with(Limits { seen: Duration::from_secs(20), ..LIMITS }, T0);
    let mut d = desk(&t, 1, 1);
    let mut c = End::hello(&t, "cli");
    c.line(&call(1, &RequestId::mint(at(T0 - 5_000), [3; 16]), "pane.split"));
    c.line(&call(2, &RequestId::mint(at(T0 - 5_000), [4; 16]), "pane.split"));
    let (q1, q2) = (d.read(), d.read());
    d.line(&json!({"id": q1["id"], "result": {}}));
    assert_eq!(c.read()["id"], json!(1));
    d.line(&json!({"id": q2["id"], "result": {}}));
    assert_eq!(c.read()["id"], json!(2), "answered, not left for the timer");
}

/// A connection's calls in flight count its `desk.seen` fan-outs too.
#[test]
fn seen_fanouts_count_as_calls_in_flight() {
    let t = lane_with(Limits { seen: Duration::from_secs(20), ..LIMITS }, T0);
    let mut d = desk(&t, 1, 1);
    let mut c = End::hello(&t, "cli");
    for n in 0..4u8 {
        c.line(&call(u64::from(n), &RequestId::mint(at(T0 - 5_000), [n; 16]), "pane.split"));
        assert_eq!(d.read()["method"], json!("desk.seen"));
    }
    c.line(&call(9, &rid(&t, 9), "pane.split"));
    assert_eq!(c.read()["error"]["code"], json!("overloaded"));
    // Another connection's count is its own.
    tick(&t, 10);
    let mut other = End::hello(&t, "cli");
    other.line(&call(1, &rid(&t, 10), "state"));
    assert_eq!(other.read()["method"], json!("routed"));
}

/// A desk that leaves settles only the fan-outs that asked it and it
/// hadn't answered: another desk's question stays open, and one already
/// answered by the other desk settles at once.
#[test]
fn a_desk_gone_settles_only_its_own_questions() {
    let t = lane_with(Limits { seen: Duration::from_secs(20), ..LIMITS }, T0);
    let mut a = desk(&t, 1, 1);
    let b = desk(&t, 2, 2);
    let mut c = End::hello(&t, "cli");
    // Asked of a alone; b leaves: still open, and a's answer routes it.
    c.line(&json!({"id": 1, "method": "call", "params": {"request_id": RequestId::mint(at(T0 - 5_000), [3; 16]), "target": {"desk": desk_id(1).hex()}, "cmd": "pane.split", "args": {}, "wait_ms": 5000, "deadline_ms": 15000}}));
    let q = a.read();
    assert_eq!(q["method"], json!("desk.seen"));
    drop(b);
    std::thread::sleep(Duration::from_millis(200));
    a.line(&json!({"id": q["id"], "result": {"state": {"is": "committed", "window": "w1", "grant": grant(1)}}}));
    assert_eq!(c.read()["method"], json!("routed"), "b's going didn't settle a question it wasn't asked");
    assert_eq!(a.read()["method"], json!("desk.call"));
    // Asked of both; a answers, then b leaves: settled at once.
    let mut b = desk(&t, 2, 2);
    c.line(&call(2, &RequestId::mint(at(T0 - 5_000), [4; 16]), "pane.split"));
    let (qa, qb) = (a.read(), b.read());
    assert_eq!((qa["method"].clone(), qb["method"].clone()), (json!("desk.seen"), json!("desk.seen")));
    a.line(&json!({"id": qa["id"], "result": {}}));
    std::thread::sleep(Duration::from_millis(100));
    drop(b);
    let e = c.read();
    assert_eq!((e["id"].clone(), e["error"]["detail"].clone()), (json!(2), json!("relay_restarted")), "{e}");
}

/// The ping takes an id of its own from the one counter: a call out
/// before it and one sent after it keep theirs, and each answer reaches
/// its own caller.
#[test]
fn a_ping_between_two_calls_takes_no_calls_id() {
    let t = lane();
    let mut old = desk(&t, 1, 1);
    tick(&t, 10);
    let mut c1 = End::hello(&t, "cli");
    c1.line(&call(1, &rid(&t, 1), "state"));
    assert_eq!(c1.read()["method"], json!("routed"));
    let first = old.read();
    let mut new = End::hello(&t, "desk");
    new.line(&hello_of(1));
    assert_eq!(new.read()["error"]["code"], json!("duplicate"));
    assert!(new.closed());
    let ping = old.read();
    assert_eq!(ping["method"], json!("desk.seen"));
    let mut c2 = End::hello(&t, "cli");
    c2.line(&call(2, &rid(&t, 2), "state"));
    assert_eq!(c2.read()["method"], json!("routed"));
    let second = old.read();
    let ids = [first["id"].as_u64().unwrap(), ping["id"].as_u64().unwrap(), second["id"].as_u64().unwrap()];
    assert!(ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2], "{ids:?}");
    old.line(&json!({"id": ping["id"], "result": {}}));
    old.line(&json!({"id": first["id"], "result": {"n": 1}}));
    old.line(&json!({"id": second["id"], "result": {"n": 2}}));
    assert_eq!(c1.read(), json!({"id": 1, "result": {"n": 1}}));
    assert_eq!(c2.read(), json!({"id": 2, "result": {"n": 2}}));
}
