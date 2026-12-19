//! The control lane over real sockets (`docs/control.md` §1.3, §1.4, §5.3;
//! family 1's relay side): a fake CLI and a fake desk on a fake clock, each
//! line read as it arrives.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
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
    clock: Arc<dyn Fn() -> Clock + Send + Sync>,
}

fn at(ms: u64) -> Clock {
    Clock { boot: BootTag::parse(BOOT).unwrap(), ms }
}

fn lane_with(limits: Limits, start_ms: u64) -> T {
    lane_on(limits, start_ms, false)
}

/// A lane whose clock runs, as a real one does, from `start_ms`; `tick`
/// still moves it on.
fn lane_live(limits: Limits) -> T {
    lane_on(limits, T0, true)
}

fn lane_on(limits: Limits, start_ms: u64, live: bool) -> T {
    let tmp = Tmp::new("control");
    let run = tmp.0.join("run");
    std::fs::create_dir_all(&run).unwrap();
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o700)).unwrap();
    let ms = Arc::new(AtomicU64::new(start_ms));
    let m2 = ms.clone();
    let since = Instant::now();
    let clock: Arc<dyn Fn() -> Clock + Send + Sync> =
        Arc::new(move || at(m2.load(Ordering::SeqCst) + if live { since.elapsed().as_millis() as u64 } else { 0 }));
    let cfg = Cfg { limits, me: sys::uid(), daemon: daemon(), clock: clock.clone(), peers_as: None };
    let lane = bind(&run, None, cfg).unwrap();
    let path = lane.path.clone();
    assert_eq!(path, run.join("synaps-desk-control.sock"));
    T { _tmp: tmp, lane: Some(lane), path, ms, clock }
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
    RequestId::mint((t.clock)(), [n; 16])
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

/// A desk past `hello` and `desk.hello`, its summary not sent.
fn named_desk(t: &T, n: u8) -> End {
    let mut d = End::hello(t, "desk");
    d.line(&hello_of(n));
    assert_eq!(d.read(), json!({"id": 1, "result": {}}));
    d
}

fn settle_for(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// Shady's B2: a `desk.seen` is owned by the desk it was put to. Another
/// connection's answer, with that id, neither consumes it nor settles the
/// fan-out; the owner's still counts, once.
#[test]
fn a_seen_answer_counts_only_from_its_own_desk() {
    let t = lane_with(Limits { seen: Duration::from_secs(20), ..LIMITS }, T0);
    let mut a = desk(&t, 1, 1);
    let mut b = desk(&t, 2, 2);
    let mut c = End::hello(&t, "cli");
    let old = RequestId::mint(at(T0 - 5_000), [3; 16]);
    c.line(&call(1, &old, "pane.split"));
    let (qa, qb) = (a.read(), b.read());
    // b answers a's question, as its holder, then again: dropped, twice.
    let holder = json!({"state": {"is": "committed", "window": "w1", "grant": grant(2)}});
    b.line(&json!({"id": qa["id"], "result": holder}));
    b.line(&json!({"id": qa["id"], "result": holder}));
    // a answers a malformed thing to b's question: not a's to answer.
    a.line(&json!({"id": qb["id"], "result": {"state": "yes"}}));
    settle_for(100);
    assert_eq!(t.lane.as_ref().unwrap().retained()[3], 2, "both questions still open");
    // The owners answer: a holds it, b doesn't.
    a.line(&json!({"id": qa["id"], "result": {"state": {"is": "committed", "window": "w1", "grant": grant(1)}}}));
    b.line(&json!({"id": qb["id"], "result": {}}));
    assert_eq!(c.read()["method"], json!("routed"));
    let dc = a.read();
    assert_eq!((dc["method"].clone(), dc["params"]["grant"].clone()), (json!("desk.call"), json!(grant(1))), "a's binding, not b's claim");
}

/// Shady's B2 and §2.1: only the old connection's own well-formed answer
/// keeps it. Another desk's answer, or a malformed one, doesn't.
#[test]
fn a_ping_is_kept_only_by_its_own_desks_answer() {
    let t = lane_with(Limits { ping: Duration::from_millis(300), ..LIMITS }, T0);
    let mut old = desk(&t, 1, 1);
    let mut other = desk(&t, 2, 2);
    let mut new = End::hello(&t, "desk");
    new.line(&hello_of(1));
    assert_eq!(new.read()["error"]["code"], json!("duplicate"));
    let ping = old.read();
    assert_eq!(ping["method"], json!("desk.seen"));
    other.line(&json!({"id": ping["id"], "result": {}}));
    old.line(&json!({"id": ping["id"], "result": {"state": 7}}));
    assert!(old.closed(), "neither answer was the old desk's own good one");
    // The newcomer redials and takes its place.
    settle_for(100);
    let mut again = desk(&t, 1, 1);
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    c.line(&json!({"id": 1, "method": "call", "params": {"request_id": rid(&t, 1), "target": {"desk": desk_id(1)}, "cmd": "state", "args": {}, "wait_ms": 0, "deadline_ms": 1000}}));
    assert_eq!(c.read()["method"], json!("routed"));
    assert_eq!(again.read()["method"], json!("desk.call"));
}

/// Shady's B3: a waiter whose desk never answers goes at its deadline plus
/// the grace, CLI or no CLI: an attached CLI is told `timeout` and the desk
/// `desk.cancel`; a withdrawn one is just dropped. Resources come back to
/// where they were, and another CLI's live waiter is untouched.
#[test]
fn a_stalled_desk_holds_no_waiter_past_its_deadline() {
    let t = lane_with(Limits { grace: Duration::from_millis(100), ..LIMITS }, T0);
    let lane = t.lane.as_ref().unwrap();
    let mut d = desk(&t, 1, 1);
    tick(&t, 10);
    let short = |id: u64, n: u8| json!({"id": id, "method": "call", "params": {"request_id": rid(&t, n), "cmd": "state", "args": {}, "wait_ms": 0, "deadline_ms": 200}});
    let mut keeper = End::hello(&t, "cli");
    keeper.line(&call(1, &rid(&t, 50), "state"));
    assert_eq!(keeper.read()["method"], json!("routed"));
    let kept = d.read();
    let base = lane.retained();
    assert_eq!(base[1..5], [1, 0, 0, 1], "one waiter, its timer");
    // Attached: told timeout at 200 + 100 ms.
    let mut c = End::hello(&t, "cli");
    c.line(&short(1, 1));
    assert_eq!(c.read()["method"], json!("routed"));
    let dc = d.read();
    let e = c.read();
    assert_eq!((e["id"].clone(), e["error"]["code"].clone()), (json!(1), json!("timeout")));
    assert_eq!(d.read(), json!({"method": "desk.cancel", "params": {"request_id": dc["params"]["request_id"], "call": dc["id"]}}));
    // Withdrawn: dropped at the same time, no word.
    c.line(&short(2, 2));
    assert_eq!(c.read()["method"], json!("routed"));
    let dc2 = d.read();
    drop(c);
    assert_eq!(d.read()["method"], json!("desk.cancel"));
    settle_for(400);
    assert_eq!(lane.retained()[1..5], base[1..5], "back to the keeper's alone");
    // A late answer completes nothing, and the keeper's still does.
    d.line(&json!({"id": dc2["id"], "result": {"late": true}}));
    d.line(&json!({"id": kept["id"], "result": {"kept": true}}));
    assert_eq!(keeper.read(), json!({"id": 1, "result": {"kept": true}}));
}

/// Shady's B3: withdrawn waiters count against the relay-wide cap until
/// they go; a new connection can't sidestep it.
#[test]
fn withdrawn_waiters_count_relay_wide_until_they_go() {
    let t = lane_with(Limits { waiters: 2, grace: Duration::from_millis(100), ..LIMITS }, T0);
    let mut d = desk(&t, 1, 1);
    tick(&t, 10);
    let slow = |id: u64, n: u8| json!({"id": id, "method": "call", "params": {"request_id": rid(&t, n), "cmd": "state", "args": {}, "wait_ms": 0, "deadline_ms": 400}});
    for n in 1..=2 {
        let mut c = End::hello(&t, "cli");
        c.line(&slow(1, n));
        assert_eq!(c.read()["method"], json!("routed"));
        assert_eq!(d.read()["method"], json!("desk.call"));
        drop(c);
        assert_eq!(d.read()["method"], json!("desk.cancel"));
    }
    let mut c = End::hello(&t, "cli");
    c.line(&slow(1, 3));
    assert_eq!(c.read()["error"]["code"], json!("overloaded"), "two withdrawn, still held");
    settle_for(700);
    c.line(&slow(2, 4));
    assert_eq!(c.read()["method"], json!("routed"), "gone at 400 + 100 ms");
}

/// Shady's B3: lookups answered at once leave no timer behind, and the
/// timer thread sleeps with nothing to do.
#[test]
fn settled_lookups_leave_no_timers() {
    let t = lane_with(Limits { seen: Duration::from_secs(20), ..LIMITS }, T0);
    let lane = t.lane.as_ref().unwrap();
    let mut d = desk(&t, 1, 1);
    let mut c = End::hello(&t, "cli");
    for n in 0..20u8 {
        c.line(&call(u64::from(n), &RequestId::mint(at(T0 - 5_000), [n; 16]), "pane.split"));
        let ask = d.read();
        d.line(&json!({"id": ask["id"], "result": {}}));
        assert_eq!(c.read()["error"]["detail"], json!("relay_restarted"));
    }
    assert_eq!(lane.retained()[1..5], [0, 0, 0, 0], "no waiter, fan-out, question or timer");
    let w = lane.wakes();
    settle_for(300);
    assert_eq!(lane.wakes(), w, "nothing to wait for: no wake");
}

/// Shady's B5: routes leave the log at mint + H with no call to prompt
/// it, and an empty log keeps no wake.
#[test]
fn routes_expire_with_no_traffic() {
    let t = lane();
    let lane = t.lane.as_ref().unwrap();
    let mut d = desk(&t, 1, 1);
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    c.line(&call(1, &rid(&t, 1), "pane.split"));
    assert_eq!(c.read()["method"], json!("routed"));
    let dc = d.read();
    d.line(&json!({"id": dc["id"], "result": {}}));
    assert_eq!(c.read()["id"], json!(1));
    assert_eq!(lane.retained()[0], 1);
    tick(&t, HORIZON_MS);
    lane.poke();
    settle_for(100);
    assert_eq!(lane.retained()[0], 0, "expired, unprompted");
    let w = lane.wakes();
    settle_for(300);
    assert_eq!(lane.wakes(), w);
}

/// Shady's B4: every line is counted at enqueue against its connection's
/// bound and the relay's, at the exact edge, across destinations.
#[test]
fn output_is_bounded_at_enqueue_relay_wide() {
    let t = lane_with(Limits { pending_relay: 1_000, pending_cli: 700, pending_desk: 800, ..LIMITS }, T0);
    let s = &t.lane.as_ref().unwrap().shared;
    // Two peers whose writers never drain: their receivers held here.
    let (cli, _rc, bc) = fake_peer(Role::Cli);
    let (desk, _rd, _bd) = fake_peer(Role::Desk);
    let mut st = s.lock();
    st.peers.insert(900, cli);
    st.peers.insert(901, desk);
    let line = |n: usize| "x".repeat(n);
    let base = s.pending.load(Ordering::SeqCst);
    assert!(send(s, &st, 900, line(500)));
    assert!(!send(s, &st, 900, line(201)), "the CLI's 700");
    assert!(send(s, &st, 900, line(200)), "exactly at it");
    assert!(send(s, &st, 901, line(300 - base)), "the relay's 1,000, exactly");
    assert!(!send(s, &st, 901, line(1)), "past the relay's, though the desk's has room");
    assert_eq!(s.pending.load(Ordering::SeqCst), 1_000);
    assert_eq!(queued(&st.peers[&900]), 700);
    // A refusal to a CLI that can't take it isn't queued: the CLI is
    // closed instead, and nothing grows.
    fail(s, &st, 900, Some(1), &Failure::new(Fault::plain(Code::Overloaded), "x"));
    assert_eq!(s.pending.load(Ordering::SeqCst), 1_000);
    let mut buf = [0u8; 1];
    bc.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    assert_eq!(std::io::Read::read(&mut &bc, &mut buf).unwrap(), 0, "closed");
    st.peers.remove(&900);
    st.peers.remove(&901);
    s.pending.fetch_sub(1_000 - base, Ordering::SeqCst);
}

/// Shady's B4: a desk that can't take a call refuses it: `overloaded`, no
/// `routed`, no waiter; the desk stays.
#[test]
fn a_call_its_desk_cant_take_is_overloaded_not_routed() {
    let t = lane_with(Limits { pending_desk: 600, ..LIMITS }, T0);
    let mut d = desk(&t, 1, 1);
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    let big = json!({"id": 1, "method": "call", "params": {"request_id": rid(&t, 1), "cmd": "pane.split", "args": {"x": "y".repeat(700)}, "wait_ms": 0, "deadline_ms": 1000}});
    c.line(&big);
    let e = c.read();
    assert_eq!((e["id"].clone(), e["error"]["code"].clone()), (json!(1), json!("overloaded")), "{e}");
    assert_eq!(t.lane.as_ref().unwrap().retained()[1], 0);
    c.line(&call(2, &rid(&t, 2), "state"));
    assert_eq!(c.read()["method"], json!("routed"));
    assert_eq!(d.read()["params"]["request_id"], json!(rid(&t, 2)), "the big one never reached it");
}

/// Shady's B6: the handshake is one deadline from accept. Bytes trickling
/// in don't extend it; a bad first frame closes at once; a desk that never
/// sends `desk.hello`, or never its first summary, is closed; a ready desk
/// stays.
#[test]
fn the_handshake_is_one_deadline() {
    let t = lane_with(Limits { hello: Duration::from_millis(300), ..LIMITS }, T0);
    let ready = desk(&t, 1, 1);
    // Trickling.
    let mut c = End::to(&t);
    let start = std::time::Instant::now();
    let mut cut = false;
    for b in br#"{"id":1,"method":"hello","params":{"role":"cli""# {
        if c.w.write_all(&[*b]).is_err() {
            cut = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
        if start.elapsed() > Duration::from_millis(1_500) {
            break;
        }
    }
    assert!(cut || c.closed(), "closed while bytes still came");
    assert!(start.elapsed() < Duration::from_millis(1_500));
    // A bad first frame: told, and closed.
    let mut c = End::to(&t);
    c.raw(b"nope\n");
    let start = Instant::now();
    assert_eq!(c.read()["error"]["code"], json!("bad_request"));
    assert!(c.closed());
    assert!(start.elapsed() < Duration::from_millis(1_000), "at once, not at the deadline");
    // A desk by role alone, then one named but never described.
    let mut role_only = End::hello(&t, "desk");
    let mut named = named_desk(&t, 3);
    let start = std::time::Instant::now();
    assert!(role_only.closed());
    assert!(named.closed());
    assert!(start.elapsed() < Duration::from_millis(1_000));
    // The ready desk is still there, idle past the deadline.
    settle_for(200);
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    c.line(&call(1, &rid(&t, 1), "state"));
    assert_eq!(c.read()["method"], json!("routed"));
    drop(ready);
}

/// Shady's B8: a lookup that used the call's whole deadline forwards
/// nothing (`timeout`: resend the same id); one that didn't forwards what
/// is left, never more.
#[test]
fn a_lookup_never_extends_the_deadline() {
    let t = lane_with(Limits { seen: Duration::from_secs(20), ..LIMITS }, T0);
    let mut d = desk(&t, 1, 1);
    let mut c = End::hello(&t, "cli");
    let old = |n: u8| RequestId::mint(at(T0 - 5_000), [n; 16]);
    let holder = json!({"state": {"is": "committed", "window": "w1", "grant": grant(1)}});
    let with = |id: u64, r: &RequestId, ms: u64| json!({"id": id, "method": "call", "params": {"request_id": r, "cmd": "pane.split", "args": {}, "wait_ms": 0, "deadline_ms": ms}});
    // The lookup took the whole deadline, to the millisecond: nothing left.
    c.line(&with(1, &old(1), 150));
    let ask = d.read();
    tick(&t, 150);
    d.line(&json!({"id": ask["id"], "result": holder}));
    let e = c.read();
    assert_eq!((e["id"].clone(), e["error"]["code"].clone()), (json!(1), json!("timeout")), "{e}");
    // A millisecond short of it: forwarded with that millisecond.
    c.line(&with(2, &old(2), 150));
    let ask = d.read();
    tick(&t, 149);
    d.line(&json!({"id": ask["id"], "result": holder}));
    assert_eq!(c.read()["method"], json!("routed"));
    let dc = d.read();
    assert_eq!(dc["method"], json!("desk.call"), "the first never reached the desk");
    assert_eq!(dc["params"]["deadline_ms"], json!(1));
    d.line(&json!({"id": dc["id"], "result": {}}));
    assert_eq!(c.read()["id"], json!(2));
    // In time: forwarded with what's left, on the relay's clock.
    c.line(&with(3, &old(3), 5_000));
    let ask = d.read();
    tick(&t, 100);
    d.line(&json!({"id": ask["id"], "result": holder}));
    assert_eq!(c.read()["method"], json!("routed"));
    assert_eq!(d.read()["params"]["deadline_ms"], json!(4_900));
}

/// Shady's B10: an id is checked first, as an id: whatever isn't one is
/// `bad_request`, never `bad_params`; and nothing reaches a desk.
#[test]
fn raw_request_ids_are_classified_first() {
    let t = lane();
    let mut d = desk(&t, 1, 1);
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    let now = t.ms.load(Ordering::SeqCst);
    let cases = [
        (json!("nope"), "bad_request"),
        (json!(format!("r1-{BOOT}-{now}-0123456789abcde")), "bad_request"),
        (json!(format!("r1-{BOOT}-{}-0123456789abcdef", now + 1)), "bad_request"),
        (json!(format!("r1-{BOOT}-{}-0123456789abcdef", now - HORIZON_MS)), "unknown_outcome"),
        (json!(format!("r1-0badb007-{now}-0123456789abcdef")), "unknown_outcome"),
        (json!(7), "bad_request"),
        (Value::Null, "bad_request"),
    ];
    for (n, (id, want)) in cases.iter().enumerate() {
        let mut p = json!({"cmd": "pane.split", "args": {}, "wait_ms": 0, "deadline_ms": 1000, "bogus": true});
        if !id.is_null() {
            p["request_id"] = id.clone();
        }
        c.line(&json!({"id": n, "method": "call", "params": p}));
        let e = c.read();
        assert_eq!(e["error"]["code"], json!(want), "{id}: {e}");
    }
    // A good id and bad params: bad_params.
    c.line(&json!({"id": 9, "method": "call", "params": {"request_id": rid(&t, 1), "cmd": "pane.split", "wait_ms": 0, "deadline_ms": 0}}));
    assert_eq!(c.read()["error"]["code"], json!("bad_params"));
    c.line(&call(10, &rid(&t, 2), "state"));
    assert_eq!(c.read()["method"], json!("routed"));
    assert_eq!(d.read()["params"]["request_id"], json!(rid(&t, 2)), "the first the desk hears of");
}

/// Shady's B7 (relay side): a call whose own frame fits but whose
/// `desk.call` wouldn't is `too_large` before it is routed.
#[test]
fn a_call_too_large_to_forward_is_refused_before_routing() {
    let t = lane();
    let mut d = desk(&t, 1, 1);
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    let r = rid(&t, 1);
    let mut p = json!({"id": 1, "method": "call", "params": {"request_id": r, "cmd": "pane.split", "args": {"x": ""}, "wait_ms": 0, "deadline_ms": 1000}});
    let room = spec::FRAME_MAX - 1 - p.to_string().len();
    p["params"]["args"]["x"] = json!("y".repeat(room - 20));
    assert!(p.to_string().len() < spec::FRAME_MAX);
    c.line(&p);
    assert_eq!(c.read()["error"]["code"], json!("too_large"));
    assert_eq!(t.lane.as_ref().unwrap().retained()[0], 0, "nothing pinned");
    c.line(&call(2, &rid(&t, 2), "state"));
    assert_eq!(c.read()["method"], json!("routed"));
    assert_eq!(d.read()["params"]["request_id"], json!(rid(&t, 2)));
}

/// Shady's A1 at the relay: a target naming `showing` and a desk or window
/// is `bad_params`, before routing, stamping or pinning.
#[test]
fn a_contradictory_target_is_refused_before_routing() {
    let t = lane();
    let mut d = desk(&t, 1, 1);
    tick(&t, 10);
    let mut c = End::hello(&t, "cli");
    for (n, target) in [json!({"desk": desk_id(1), "showing": "zero-1"}), json!({"window": "w1", "showing": "zero-1"})].iter().enumerate() {
        c.line(&json!({"id": n, "method": "call", "params": {"request_id": rid(&t, n as u8), "target": target, "cmd": "pane.split", "args": {}, "wait_ms": 0, "deadline_ms": 1000}}));
        assert_eq!(c.read()["error"]["code"], json!("bad_params"), "{target}");
    }
    assert_eq!(t.lane.as_ref().unwrap().retained()[0], 0);
    c.line(&call(9, &rid(&t, 9), "state"));
    assert_eq!(c.read()["method"], json!("routed"));
    assert_eq!(d.read()["params"]["request_id"], json!(rid(&t, 9)));
}

/// Shady's G2, hosted (Linux and macOS): the relay restarts on its path,
/// under a new relay boot; an id minted before is asked of the desk that
/// redials, and goes back there under its binding.
#[test]
fn a_relay_restart_rebinds_and_recovers_by_asking() {
    let mut t = lane();
    let mut d = desk(&t, 1, 1);
    tick(&t, 10);
    let r = rid(&t, 1);
    let mut c = End::hello(&t, "cli");
    c.line(&call(1, &r, "pane.split"));
    assert_eq!(c.read()["method"], json!("routed"));
    let dc = d.read();
    d.line(&json!({"id": dc["id"], "result": {}}));
    assert_eq!(c.read()["id"], json!(1));
    let old_boot = t.lane.as_ref().unwrap().boot();
    t.lane.take().unwrap().stop();
    assert!(d.closed(), "stopped: its desk closed");
    assert!(c.closed());
    tick(&t, 10);
    let run = t.path.parent().unwrap().to_path_buf();
    let m2 = t.ms.clone();
    let cfg =
        Cfg { limits: LIMITS, me: sys::uid(), daemon: daemon(), clock: Arc::new(move || at(m2.load(Ordering::SeqCst))), peers_as: None };
    t.lane = Some(bind(&run, None, cfg).unwrap());
    assert_ne!(t.lane.as_ref().unwrap().boot(), old_boot, "a new relay");
    let mut d = desk(&t, 1, 1);
    let mut c = End::hello(&t, "cli");
    c.line(&call(2, &r, "pane.split"));
    let ask = d.read();
    assert_eq!((ask["method"].clone(), ask["params"]["request_id"].clone()), (json!("desk.seen"), json!(r)));
    d.line(&json!({"id": ask["id"], "result": {"state": {"is": "committed", "window": "w1", "grant": grant(1)}}}));
    assert_eq!(c.read()["method"], json!("routed"));
    assert_eq!(d.read()["params"]["request_id"], json!(r));
}

/// §5.3's stop reading: a CLI that isn't reading its answers isn't read
/// once it holds more than half its bound; when it reads again, it's read
/// again, and nothing was dropped or closed.
#[test]
fn a_cli_not_reading_is_not_read() {
    let t = lane();
    let mut d = desk(&t, 1, 1);
    let got = Arc::new(AtomicUsize::new(0));
    let seen = got.clone();
    let blob = "x".repeat(50_000);
    std::thread::spawn(move || {
        loop {
            let mut line = String::new();
            if !matches!(d.r.read_line(&mut line), Ok(n) if n > 0) {
                return;
            }
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["method"] == json!("desk.call") {
                seen.fetch_add(1, Ordering::SeqCst);
                d.line(&json!({"id": v["id"], "result": {"blob": blob}}));
            }
        }
    });
    let mut c = End::hello(&t, "cli");
    let mut stalled = None;
    for n in 0..30u8 {
        tick(&t, 300);
        c.line(&call(u64::from(n) + 1, &rid(&t, n + 1), "state"));
        let until = Instant::now() + Duration::from_millis(500);
        while got.load(Ordering::SeqCst) <= usize::from(n) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        if got.load(Ordering::SeqCst) <= usize::from(n) {
            stalled = Some(n);
            break;
        }
    }
    let n = stalled.expect("a CLI that isn't reading stops being read");
    // Ten answers of 50,000 bytes are under half of 1 MiB: still read.
    assert!(n >= 10, "stopped at {n}, before half its bound");
    let mut answered = 0;
    while answered <= n {
        let v = c.read();
        if v.get("result").is_some() {
            assert_eq!(v["result"]["blob"].as_str().map(str::len), Some(50_000), "whole");
            answered += 1;
        }
    }
    assert_eq!(got.load(Ordering::SeqCst), usize::from(n) + 1, "the held call went on once it read");
    c.line(&json!({"id": 99, "method": "info"}));
    assert_eq!(c.read()["id"], json!(99), "and it's still connected");
}

/// §5.3's limits, as the relay holds them: 256 waiters, 4 per CLI of 64.
#[test]
fn the_waiters_bound_is_every_clis_in_flight() {
    assert_eq!((LIMITS.waiters, LIMITS.in_flight, LIMITS.cli_conns), (256, 4, 64));
}

/// An id refused at the door says which way it's wrong: not this host's
/// clock's (mint one), or past its life (read state and log first).
#[test]
fn a_refused_id_says_why() {
    let t = lane();
    let _d = desk(&t, 1, 1);
    let mut c = End::hello(&t, "cli");
    let future = RequestId::mint(at(T0 + 60_000), [1; 16]);
    c.line(&call(1, &future, "state"));
    let e = c.read();
    assert_eq!(e["error"]["code"], json!("bad_request"));
    assert!(e["error"]["message"].as_str().unwrap().contains("this host's clock"), "{e}");
    let old = RequestId::mint(at(T0 - HORIZON_MS - 1), [2; 16]);
    c.line(&call(2, &old, "state"));
    let e = c.read();
    assert_eq!(e["error"]["detail"], json!("expired"));
    assert!(e["error"]["message"].as_str().unwrap().contains("past its 15 minutes"), "{e}");
}

/// A desk that leaves while its duplicate ping is out takes the ping with
/// it at once: no question or timer is left to the ping's second.
#[test]
fn a_pinged_desk_gone_leaves_no_ping() {
    let t = lane_with(Limits { ping: Duration::from_secs(20), ..LIMITS }, T0);
    let lane = t.lane.as_ref().unwrap();
    let old = desk(&t, 1, 1);
    settle_for(100);
    let base = lane.retained();
    let mut new = End::hello(&t, "desk");
    new.line(&json!({"id": 1, "method": "desk.hello", "params": {"instance": desk_id(1), "host": "bella", "version": "0.9", "daemon": {"boot_id": "b-1", "generation": 2, "pid": 41}}}));
    assert_eq!(new.read()["error"]["code"], json!("duplicate"));
    assert!(new.closed());
    settle_for(100);
    assert_eq!(lane.retained()[3..5], [base[3] + 1, base[4] + 1], "the ping out: one question, one timer");
    drop(old);
    settle_for(200);
    assert_eq!(lane.retained()[1..6], [0, 0, 0, 0, 0], "{:?}", lane.retained());
}

/// A CLI that leaves mid-lookup takes only its own questions: another
/// CLI's lookup of the same desk is still answered by the desk.
#[test]
fn a_cli_gone_mid_lookup_takes_only_its_own_questions() {
    let t = lane_with(Limits { seen: Duration::from_secs(20), ..LIMITS }, T0);
    let lane = t.lane.as_ref().unwrap();
    let mut d = desk(&t, 1, 1);
    let old = |n: u8| RequestId::mint(at(T0 - 5_000), [n; 16]);
    let mut a = End::hello(&t, "cli");
    let mut b = End::hello(&t, "cli");
    a.line(&call(1, &old(1), "pane.split"));
    let ask_a = d.read();
    b.line(&call(1, &old(2), "pane.split"));
    let ask_b = d.read();
    assert_eq!(lane.retained()[2..4], [2, 2], "two fan-outs, a question each");
    drop(a);
    settle_for(200);
    assert_eq!(lane.retained()[2..4], [1, 1], "a's went with it, b's stayed");
    d.line(&json!({"id": ask_a["id"], "result": {}}));
    d.line(&json!({"id": ask_b["id"], "result": {"state": {"is": "committed", "window": "w1", "grant": grant(1)}}}));
    assert_eq!(b.read()["method"], json!("routed"), "answered by the desk, not left to the timer");
    assert_eq!(d.read()["method"], json!("desk.call"));
}

/// A first frame that isn't one closes at once, well inside hello's 2 s:
/// it's never read past.
#[test]
fn a_bad_first_frame_closes_at_once() {
    let t = lane();
    let mut c = End::to(&t);
    c.raw(b"nope\n");
    let start = Instant::now();
    assert_eq!(c.read()["error"]["code"], json!("bad_request"));
    assert!(c.closed());
    assert!(start.elapsed() < Duration::from_millis(1_000), "at once, not at hello's 2 s");
}

/// Limits under which nothing else wakes the timer within a test: a
/// handshake's or a lookup's deadline is a minute off.
const QUIET: Limits = Limits { hello: Duration::from_secs(60), seen: Duration::from_secs(60), ..LIMITS };

/// The log watched, never touched (no lock that could wake the timer, no
/// poke, no traffic): `id`'s route goes at its mint + H on the relay's
/// running clock, not before and not long after; `left` routes stay.
fn expires_on_its_own(t: &T, id: &RequestId, left: usize) {
    let lane = t.lane.as_ref().unwrap();
    let due = id.ms() + HORIZON_MS;
    assert!((t.clock)().ms < due, "the case is late: the id has expired already");
    assert_eq!(lane.retained()[0], left + 1, "pinned");
    while lane.retained()[0] > left {
        let now = (t.clock)().ms;
        assert!(now < due + 1_500, "still held {} ms past its expiry", now - due);
        settle_for(5);
    }
    assert!((t.clock)().ms >= due, "expired early");
    assert_eq!(lane.retained()[0], left);
}

/// Shady's B5-R2: a route pinned and never handed off (its desk couldn't
/// take the call) leaves the log at mint + H on its own, first with the
/// timer idle, then with it waiting for a later route; an emptied log
/// gives its room back and keeps no wake.
#[test]
fn a_route_its_desk_refused_expires_on_its_own() {
    let t = lane_live(Limits { pending_desk: 600, ..QUIET });
    let lane = t.lane.as_ref().unwrap();
    let mut d = desk(&t, 1, 1);
    let mut c = End::hello(&t, "cli");
    let big = |id: u64, r: &RequestId| json!({"id": id, "method": "call", "params": {"request_id": r, "cmd": "pane.split", "args": {"x": "y".repeat(700)}, "wait_ms": 0, "deadline_ms": 1000}});
    // The timer idle: an id with half a second left, refused at its desk.
    tick(&t, 10);
    let early = rid(&t, 1);
    tick(&t, HORIZON_MS - 500);
    c.line(&big(1, &early));
    assert_eq!(c.read()["error"]["code"], json!("overloaded"));
    expires_on_its_own(&t, &early, 0);
    let w = lane.wakes();
    settle_for(300);
    assert_eq!(lane.wakes(), w, "an empty log: no wake");
    // The timer waiting for a later route, one handed off and answered.
    tick(&t, 10);
    let early = rid(&t, 2);
    tick(&t, HORIZON_MS - 500);
    c.line(&call(2, &rid(&t, 3), "pane.split"));
    assert_eq!(c.read()["method"], json!("routed"));
    let dc = d.read();
    d.line(&json!({"id": dc["id"], "result": {}}));
    assert_eq!(c.read()["id"], json!(2));
    c.line(&big(3, &early));
    assert_eq!(c.read()["error"]["code"], json!("overloaded"));
    expires_on_its_own(&t, &early, 1);
}

/// Shady's B5-R2: a route recovered and kept without being forwarded (a
/// selector it contradicts; a lookup that spent the whole deadline)
/// leaves the log at mint + H on its own, with the timer idle and with it
/// waiting for a later route; the log's room goes back toward empty.
#[test]
fn a_recovered_route_kept_unforwarded_expires_on_its_own() {
    let t = lane_live(QUIET);
    let lane = t.lane.as_ref().unwrap();
    let mut d = desk(&t, 1, 1);
    let mut c = End::hello(&t, "cli");
    let held = json!({"state": {"is": "committed", "window": "w1", "grant": grant(1)}});
    // Minted before this bind, with `left` ms to live: asked of the desk.
    let old = |n: u8, left: u64| RequestId::mint(at((t.clock)().ms + left - HORIZON_MS), [n; 16]);
    // The timer idle: recovered to w1, the call named w2.
    let id = old(1, 600);
    c.line(&json!({"id": 1, "method": "call", "params": {"request_id": id, "target": {"window": "w2"}, "cmd": "pane.split", "args": {}, "wait_ms": 0, "deadline_ms": 1000}}));
    let ask = d.read();
    assert_eq!(ask["method"], json!("desk.seen"));
    d.line(&json!({"id": ask["id"], "result": held}));
    assert_eq!(c.read()["error"]["code"], json!("conflict"));
    expires_on_its_own(&t, &id, 0);
    // The timer waiting for a later route; the lookup takes the deadline.
    tick(&t, 10);
    c.line(&call(2, &rid(&t, 2), "pane.split"));
    assert_eq!(c.read()["method"], json!("routed"));
    let dc = d.read();
    d.line(&json!({"id": dc["id"], "result": {}}));
    assert_eq!(c.read()["id"], json!(2));
    let id = old(3, 800);
    c.line(&json!({"id": 3, "method": "call", "params": {"request_id": id, "cmd": "pane.split", "args": {}, "wait_ms": 0, "deadline_ms": 150}}));
    let ask = d.read();
    tick(&t, 150);
    d.line(&json!({"id": ask["id"], "result": held}));
    assert_eq!(c.read()["error"]["code"], json!("timeout"));
    expires_on_its_own(&t, &id, 1);
    let room = lane.shared.state.lock().unwrap().router.log_capacity();
    assert!(room <= 8, "{room}");
}

/// Backpressure's edge (§5.3): a CLI with half its bound unread is read
/// still; one byte more, and it isn't.
#[test]
fn a_cli_is_read_until_past_half_its_bound() {
    let l = Limits { pending_cli: 1_000, ..LIMITS };
    assert!(!backs_off(500, &l));
    assert!(backs_off(501, &l));
}
