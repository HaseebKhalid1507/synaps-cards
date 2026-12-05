//! The pages lane against a proven store (§7.2, §9.8's lane cases on the
//! server's side): the socket's rules, the peer check, the framing and its
//! limits, each method, and the two lanes' writes one after the other.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use std::collections::BTreeMap;

use cards_spec::digest::Digest;
use cards_spec::page::call::{Call, Offer, parse_call};
use cards_spec::page::ids::Conv;
use cards_spec::page::model::{Actor, Owner, Page};
use cards_spec::page::record::{Created, Ident, Kept as KeptForm, Saved};

use super::*;
use crate::page::clock::Hand;
use crate::page::roots::Roots;
use crate::page::store::tests::Tmp;
use crate::page::store::{Hook, Step};
use crate::page::{Env, Pages};

const WALL0: u64 = 1_796_396_534_218;

struct L {
    tmp: Tmp,
    pages: Option<Pages>,
    lane: Option<Lane>,
    clock: Hand,
    /// The parent's pid as `getppid()` reads it: 7, the proven one, until a
    /// test says it is gone.
    parent: Arc<AtomicU32>,
    cwd: String,
    at: Instant,
    n: u32,
}

fn env(clock: &Hand, parent: &Arc<AtomicU32>) -> Env {
    let parent = parent.clone();
    Env {
        clock: Arc::new(clock.clone()),
        ppid: Arc::new(move || parent.load(Ordering::SeqCst)),
        version: "test",
        exit_when_orphaned: false,
        lane: false,
    }
}

fn cfg(limits: Limits) -> Cfg {
    Cfg {
        limits,
        me: sys::uid(),
        host: "test-host".into(),
        pid: 4242,
        profile: None,
        peers_as: None,
        look_fails: None,
        reads: Arc::default(),
    }
}

fn run_of(tmp: &Tmp) -> PathBuf {
    tmp.0.join(".synaps-cli/run")
}

/// A proven store and its run folder (0700), the lane not bound yet.
fn unbound(hook: Option<Hook>) -> L {
    let tmp = Tmp::new("lane");
    let cwd = tmp.0.join("Projects/x");
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(run_of(&tmp)).unwrap();
    let clock = Hand::new(50_000, WALL0);
    let parent = Arc::new(AtomicU32::new(7));
    let roots = Roots::from_home(Some(tmp.0.clone().into_os_string())).unwrap();
    let pages = Pages::proven(roots, None, env(&clock, &parent), hook).unwrap();
    L { cwd: cwd.to_string_lossy().into_owned(), tmp, pages: Some(pages), lane: None, clock, parent, at: Instant::now(), n: 0 }
}

use std::os::unix::fs::DirBuilderExt;

fn served_with(limits: Limits, hook: Option<Hook>) -> L {
    let mut l = unbound(hook);
    l.lane = Some(l.bind(cfg(limits)).unwrap());
    l
}

fn served() -> L {
    served_with(LIMITS, None)
}

impl L {
    fn shared(&self) -> Arc<Shared> {
        self.pages.as_ref().unwrap().shared.clone()
    }

    fn bind(&self, cfg: Cfg) -> Result<Lane, Dormant> {
        bind(&self.shared(), &run_of(&self.tmp), cfg)
    }

    fn sock(&self) -> PathBuf {
        path(&run_of(&self.tmp), None)
    }

    fn conn(&self) -> Client {
        Client::to(&self.sock())
    }

    fn call(&mut self, input: Value) -> Result<String, String> {
        self.n += 1;
        self.clock.pass(1000);
        let now = self.at + Duration::from_secs(7 * u64::from(self.n));
        let params = json!({ "name": "page", "input": input, "session_id": "s1", "cwd": self.cwd });
        self.pages.as_mut().unwrap().call(&params, now).map_err(|r| r.message)
    }

    fn make(&mut self, id: &str) -> String {
        let r = self.call(make(id, id)).unwrap();
        base(&r)
    }

    fn inc(&self, id: &str) -> String {
        let inc = self.pages.as_ref().unwrap().with_store(|s| json!(s.entry(&PageId::parse(id).unwrap()).unwrap().inc)).unwrap();
        inc.as_str().unwrap_or_else(|| panic!("{id} has no incarnation")).to_string()
    }
}

impl Drop for L {
    fn drop(&mut self) {
        if let Some(l) = self.lane.take() {
            l.stop();
        }
    }
}

fn make(id: &str, title: &str) -> Value {
    json!({ "page": id, "title": title, "ops": [{ "op": "put", "id": "m", "kind": "markdown", "body": { "text": "hi" } }] })
}

fn base(result: &str) -> String {
    let line = result.lines().next().unwrap();
    line.split(" base=").nth(1).unwrap().split(' ').next().unwrap().to_string()
}

struct Client {
    w: UnixStream,
    r: BufReader<UnixStream>,
    id: u64,
}

impl Client {
    fn to(p: &Path) -> Client {
        let w = UnixStream::connect(p).unwrap();
        w.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let r = BufReader::new(w.try_clone().unwrap());
        Client { w, r, id: 0 }
    }

    fn send(&mut self, line: &str) {
        self.w.write_all(line.as_bytes()).unwrap();
    }

    /// A send to a lane that may have closed already: only the errors an
    /// early close gives (a broken pipe, a reset) are taken, and only by
    /// the tests of a close (Shady, #21 Round 2, R2-P3-2). No other send
    /// ignores an error.
    fn send_closing(&mut self, line: &str) {
        match self.w.write_all(line.as_bytes()) {
            Ok(()) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset) => {}
            Err(e) => panic!("a send to a closing lane: {e}"),
        }
    }

    /// The next reply line, or `None` at the end.
    fn line(&mut self) -> Option<Value> {
        let mut s = String::new();
        match self.r.read_line(&mut s) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(serde_json::from_str(&s).unwrap_or_else(|e| panic!("{e}: {s}"))),
        }
    }

    fn reply(&mut self) -> Value {
        self.line().expect("a reply")
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let mut req = json!({ "id": self.id, "method": method });
        if !params.is_null() {
            req["params"] = params;
        }
        self.send(&format!("{req}\n"));
        let r = self.reply();
        assert_eq!(r["id"], json!(self.id), "{r}");
        r
    }

    fn ok(&mut self, method: &str, params: Value) -> Value {
        let r = self.ask(method, params);
        r.get("result").cloned().unwrap_or_else(|| panic!("{method}: {r}"))
    }

    fn err(&mut self, method: &str, params: Value) -> Value {
        let r = self.ask(method, params);
        r.get("error").cloned().unwrap_or_else(|| panic!("{method}: not an error: {r}"))
    }

    /// The far end closed: nothing more comes. (Closed with bytes it never
    /// read, a Unix socket's far end is reset.)
    fn closed(&mut self) -> bool {
        let mut b = [0u8; 1];
        match self.r.read(&mut b) {
            Ok(0) => true,
            Err(e) => e.kind() == std::io::ErrorKind::ConnectionReset,
            Ok(_) => false,
        }
    }
}

fn code(e: &Value) -> &str {
    e["code"].as_str().unwrap()
}

/// A fault that lasts (§1.10's F): while armed, every step of its kind on a
/// path that ends so fails with EIO, and is counted; `unless` a path is
/// there (so a removal's step 3 can fail once its step 2 is done). Armed
/// `once`, it fails one step and disarms.
#[derive(Clone, Default)]
struct Stuck {
    armed: Arc<Mutex<Option<Arm>>>,
    hits: Arc<std::sync::atomic::AtomicUsize>,
    /// Every step the store has taken since the last [`Stuck::steps`], and
    /// its path: what a read opened, and what a list did.
    log: Arc<Mutex<Vec<(Step, PathBuf)>>>,
}

struct Arm {
    step: Step,
    end: String,
    unless: Option<PathBuf>,
    once: bool,
}

impl Stuck {
    fn hook(&self) -> Hook {
        let (armed, hits, log) = (self.armed.clone(), self.hits.clone(), self.log.clone());
        Box::new(move |step, p| {
            log.lock().unwrap().push((step, p.to_path_buf()));
            let mut a = armed.lock().unwrap();
            let hit = a.as_ref().is_some_and(|a| {
                a.step == step && p.to_string_lossy().ends_with(a.end.as_str()) && a.unless.as_ref().is_none_or(|u| !u.exists())
            });
            if !hit {
                return None;
            }
            hits.fetch_add(1, Ordering::SeqCst);
            if a.as_ref().is_some_and(|a| a.once) {
                *a = None;
            }
            Some(crate::page::store::Fault::Errno(libc::EIO))
        })
    }

    fn arm(&self, step: Step, end: &str, unless: Option<PathBuf>) {
        *self.armed.lock().unwrap() = Some(Arm { step, end: end.to_string(), unless, once: false });
    }

    fn once(&self, step: Step, end: &str) {
        *self.armed.lock().unwrap() = Some(Arm { step, end: end.to_string(), unless: None, once: true });
    }

    fn disarm(&self) {
        *self.armed.lock().unwrap() = None;
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }

    /// The steps taken since the last call.
    fn steps(&self) -> Vec<(Step, PathBuf)> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }
}

/// The files a set of steps opened (each record read), and the folders it
/// listed.
fn opened(steps: &[(Step, PathBuf)]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let of = |k: Step| steps.iter().filter(|(s, _)| *s == k).map(|(_, p)| p.clone()).collect();
    (of(Step::Read), of(Step::List))
}

impl L {
    /// The check's runs on the store this process owns.
    fn checks(&self) -> u64 {
        self.pages.as_ref().unwrap().with_store(|s| s.checks()).unwrap()
    }
}

// ── The socket's rules ────────────────────────────────────────────────────

/// Bound at the profile's name, a socket of mode 0600 in a private run
/// folder, while its lock is held; stopped, the path goes and the lock
/// file stays.
#[test]
fn the_socket_is_private_and_named_for_its_profile() {
    assert_eq!(path(Path::new("/r"), None), Path::new("/r/synaps-pages.sock"));
    assert_eq!(path(Path::new("/r"), Some("work")), Path::new("/r/synaps-pages-work.sock"));
    let mut l = served();
    let m = std::fs::symlink_metadata(l.sock()).unwrap();
    assert!(m.file_type().is_socket());
    assert_eq!(m.mode() & 0o777, 0o600);
    assert_eq!(m.uid(), sys::uid());
    // Nothing left of the private name it was bound at.
    let names: Vec<String> =
        std::fs::read_dir(run_of(&l.tmp)).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    // A second instance finds the lock held, and binds nothing.
    let other = l.bind(cfg(LIMITS));
    assert!(matches!(&other, Err(Dormant(w)) if w.contains("another instance holds")), "{:?}", other.err());
    assert_eq!(std::fs::symlink_metadata(l.sock()).unwrap().ino(), m.ino());
    l.lane.take().unwrap().stop();
    assert!(!l.sock().exists());
    assert!(run_of(&l.tmp).join("synaps-pages.sock.lock").exists());
}

/// A run folder that isn't this user's alone binds nothing.
#[test]
fn a_run_folder_that_isnt_private_binds_nothing() {
    let l = unbound(None);
    std::fs::set_permissions(run_of(&l.tmp), std::fs::Permissions::from_mode(0o755)).unwrap();
    let r = l.bind(cfg(LIMITS));
    assert!(matches!(&r, Err(Dormant(w)) if w.contains("isn't a private folder")), "{:?}", r.err());
    assert!(!l.sock().exists());
    let mut c = cfg(LIMITS);
    std::fs::set_permissions(run_of(&l.tmp), std::fs::Permissions::from_mode(0o700)).unwrap();
    c.me = sys::uid() + 1;
    assert!(matches!(l.bind(c), Err(Dormant(w)) if w.contains("isn't a private folder")));
}

/// A stale socket (its listener died) is replaced; a live listener, a
/// file, a link and a dangling link are left exactly as they are.
#[test]
fn a_stale_socket_is_replaced_and_anything_else_left_alone() {
    // Stale: bound, and its listener gone.
    let mut l = unbound(None);
    drop(UnixListener::bind(l.sock()).unwrap());
    let stale = std::fs::symlink_metadata(l.sock()).unwrap().ino();
    l.lane = Some(l.bind(cfg(LIMITS)).unwrap());
    assert_ne!(std::fs::symlink_metadata(l.sock()).unwrap().ino(), stale);
    assert_eq!(l.conn().ok("info", Value::Null)["service"], "synaps-pages");
    drop(l);
    // A live listener, not ours: left alone.
    let l = unbound(None);
    let live = UnixListener::bind(l.sock()).unwrap();
    let ino = std::fs::symlink_metadata(l.sock()).unwrap().ino();
    let r = l.bind(cfg(LIMITS));
    assert!(matches!(&r, Err(Dormant(w)) if w.contains("another live process answers")), "{:?}", r.err());
    assert_eq!(std::fs::symlink_metadata(l.sock()).unwrap().ino(), ino);
    drop(live);
    // A file, a link to a socket elsewhere, a dangling link.
    for what in ["file", "link", "dangling"] {
        let l = unbound(None);
        let elsewhere = l.tmp.0.join("elsewhere.sock");
        let _keep = UnixListener::bind(&elsewhere).unwrap();
        match what {
            "file" => std::fs::write(l.sock(), "x").unwrap(),
            "link" => std::os::unix::fs::symlink(&elsewhere, l.sock()).unwrap(),
            _ => std::os::unix::fs::symlink(l.tmp.0.join("nothing"), l.sock()).unwrap(),
        }
        let before = std::fs::symlink_metadata(l.sock()).unwrap();
        let r = l.bind(cfg(LIMITS));
        assert!(matches!(&r, Err(Dormant(w)) if w.contains("isn't a socket; left alone")), "{what}: {:?}", r.err());
        let after = std::fs::symlink_metadata(l.sock()).unwrap();
        assert_eq!((after.ino(), after.file_type().is_symlink()), (before.ino(), before.file_type().is_symlink()), "{what}");
    }
}

/// Stopped, the path is removed only if it still names this instance's
/// socket: a listener that took the path since is left alone.
#[test]
fn stop_removes_only_its_own_socket() {
    let mut l = served();
    std::fs::remove_file(l.sock()).unwrap();
    let theirs = UnixListener::bind(l.sock()).unwrap();
    let ino = std::fs::symlink_metadata(l.sock()).unwrap().ino();
    l.lane.take().unwrap().stop();
    assert_eq!(std::fs::symlink_metadata(l.sock()).unwrap().ino(), ino);
    drop(theirs);
}

// ── The peer, and connections ─────────────────────────────────────────────

/// §9.8: a peer that isn't this user is closed on accept, before a byte is
/// read from it, and told nothing. (The lane is told "this user" is
/// another uid: every real peer is then not it.)
#[test]
fn a_peer_that_isnt_this_user_is_refused_before_a_byte() {
    let mut l = unbound(None);
    let mut c = cfg(LIMITS);
    c.peers_as = Some(sys::uid() + 1);
    l.lane = Some(l.bind(c).unwrap());
    let mut cl = l.conn();
    // Closed at once, the write may find the far end gone.
    let _ = cl.w.write_all(b"{\"id\":1,\"method\":\"info\"}\n");
    assert!(cl.closed(), "a reply to a peer that isn't this user");
    let counts = &l.lane.as_ref().unwrap().counts;
    assert_eq!(counts.refused.load(Ordering::SeqCst), 1);
    assert_eq!(counts.read.load(Ordering::SeqCst), 0, "a byte was read from it");
}

/// At most 8 connections: the ninth is told `overloaded` (id null) and
/// closed; once one closes, another is served. No connection's limits
/// touch another's.
#[test]
fn the_ninth_connection_is_overloaded_and_closed() {
    let l = served();
    let mut eight: Vec<Client> = (0..8).map(|_| l.conn()).collect();
    for c in &mut eight {
        assert_eq!(c.ok("info", Value::Null)["protocol"], 1);
    }
    let mut ninth = l.conn();
    let r = ninth.reply();
    assert_eq!(r["id"], Value::Null);
    assert_eq!(code(&r["error"]), "overloaded");
    assert!(ninth.closed());
    drop(eight.pop());
    let t = Instant::now();
    // Once the server has seen it close (a connection refused meanwhile
    // is closed before it is read).
    loop {
        let mut c = l.conn();
        let served = c.w.write_all(b"{\"id\":1,\"method\":\"info\"}\n").is_ok() && c.line().is_some_and(|r| r.get("result").is_some());
        if served {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(5), "never served again");
        std::thread::sleep(Duration::from_millis(20));
    }
}

// ── Framing ───────────────────────────────────────────────────────────────

/// The dash's order of checks, and its codes: the line, the envelope, the
/// method, its params. `id` is null only when there is no usable one.
/// Blank lines get no reply; a trailing `\r` is ignored; replies come in
/// order.
#[test]
fn the_envelope_is_checked_in_the_dash_order() {
    let l = served();
    let mut c = l.conn();
    let cases: &[(&[u8], Value, &str)] = &[
        (b"\xff\xfe\n", Value::Null, "bad_request"),
        (b"not json\n", Value::Null, "bad_request"),
        (b"[1]\n", Value::Null, "bad_request"),
        (b"{\"method\":\"info\"}\n", Value::Null, "bad_request"),
        (b"{\"id\":\"\",\"method\":\"info\"}\n", Value::Null, "bad_request"),
        (b"{\"id\":1.5,\"method\":\"info\"}\n", Value::Null, "bad_request"),
        (b"{\"id\":7,\"method\":\"info\",\"extra\":1}\n", json!(7), "bad_request"),
        (b"{\"id\":\"a\",\"method\":3}\n", json!("a"), "bad_request"),
        (b"{\"id\":8,\"method\":\"info\",\"params\":[]}\n", json!(8), "bad_request"),
        (b"{\"id\":9,\"method\":\"nope\",\"params\":{\"x\":1}}\n", json!(9), "unknown_method"),
        (b"{\"id\":10,\"method\":\"info\",\"params\":{\"x\":1}}\n", json!(10), "bad_params"),
        (b"{\"id\":11,\"method\":\"pages.get\",\"params\":{\"inc\":\"pg-nope\"}}\n", json!(11), "bad_params"),
        (b"{\"id\":12,\"method\":\"pages.get\",\"params\":{}}\n", json!(12), "bad_params"),
        (b"{\"id\":13,\"method\":\"pages.gone\",\"params\":{\"limit\":65}}\n", json!(13), "bad_params"),
        (
            b"{\"id\":14,\"method\":\"pages.wait\",\"params\":{\"since\":{\"boot\":\"x\",\"seq\":0},\"timeout_ms\":30001}}\n",
            json!(14),
            "bad_params",
        ),
        (b"{\"id\":15,\"method\":\"pages.get\",\"params\":{\"inc\":\"pg-000000000000000000000000\"}}\n", json!(15), "not_found"),
    ];
    for (line, id, want) in cases {
        c.w.write_all(line).unwrap();
        let r = c.reply();
        assert_eq!(&r["id"], id, "{}: {r}", String::from_utf8_lossy(line));
        assert_eq!(code(&r["error"]), *want, "{}: {r}", String::from_utf8_lossy(line));
    }
    // 128 characters is an id; 129 isn't.
    let long = "é".repeat(128);
    c.send(&format!("{{\"id\":\"{long}\",\"method\":\"info\"}}\r\n\n   \n{{\"id\":\"{long}x\",\"method\":\"info\"}}\n"));
    assert_eq!(c.reply()["id"], json!(long));
    assert_eq!(c.reply()["id"], Value::Null);
    // Params sent as null are none; pipelined requests answered in order.
    c.send("{\"id\":1,\"method\":\"info\",\"params\":null}\n{\"id\":2,\"method\":\"pages.index\"}\n{\"id\":3,\"method\":\"info\"}\n");
    for id in 1..=3 {
        let r = c.reply();
        assert_eq!(r["id"], id);
        assert!(r.get("result").is_some(), "{r}");
    }
}

/// A request line over 64 KiB: the requests before it are answered, then
/// `too_large` (id null), then the connection is closed.
#[test]
fn a_request_line_over_its_limit_is_too_large_and_closes() {
    let l = served();
    for n in [LIMITS.request, LIMITS.request + 1] {
        let mut c = l.conn();
        let pad = n - "{\"id\":2,\"method\":\"info\",\"params\":{\"x\":\"\"}}".len();
        let big = format!("{{\"id\":2,\"method\":\"info\",\"params\":{{\"x\":\"{}\"}}}}", "a".repeat(pad));
        assert_eq!(big.len(), n);
        c.send(&format!("{{\"id\":1,\"method\":\"info\"}}\n{big}\n{{\"id\":3,\"method\":\"info\"}}\n"));
        assert_eq!(c.reply()["id"], 1);
        let r = c.reply();
        if n == LIMITS.request {
            // At the limit it is read: refused for its param, and the
            // connection goes on.
            assert_eq!((r["id"].clone(), code(&r["error"]).to_string()), (json!(2), "bad_params".to_string()));
            assert_eq!(c.reply()["id"], 3);
        } else {
            assert_eq!((r["id"].clone(), code(&r["error"]).to_string()), (Value::Null, "too_large".to_string()));
            assert!(c.closed());
        }
    }
}

/// §9.8: a client that pipelines and never reads. Reading pauses once 16
/// requests (or 256 KiB) are read and not answered, so the client's own
/// writes stop; with nothing taken for the stall, the connection is closed.
/// Another connection is served all the while. (Small limits, a short
/// stall.)
#[test]
fn a_client_that_pipelines_and_never_reads() {
    let limits = Limits { stall: Duration::from_millis(400), chunk: 4096, ..LIMITS };
    let l = served_with(limits, None);
    let mut c = l.conn();
    c.w.set_nonblocking(true).unwrap();
    let req = "{\"id\":1,\"method\":\"pages.index\"}\n".repeat(1000);
    let mut sent = 0;
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(3) {
        match c.w.write(&req.as_bytes()[sent % req.len()..]) {
            Ok(n) => sent += n,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => break,
        }
    }
    let read = l.lane.as_ref().unwrap().counts.read.load(Ordering::SeqCst);
    assert!(sent > read, "the server read all it was sent: {sent}");
    assert!(read < 4 * 1024 * 1024, "reading didn't pause: {read} bytes read");
    // Another connection, all the while.
    assert_eq!(l.conn().ok("info", Value::Null)["service"], "synaps-pages");
    // Closed for its stall: what the client reads ends.
    c.w.set_nonblocking(false).unwrap();
    let mut n = 0;
    let t = Instant::now();
    while c.line().is_some() {
        n += 1;
        assert!(t.elapsed() < Duration::from_secs(20), "never closed");
    }
    assert!(n > 0);
}

/// Past the bytes a connection may hold: the whole requests that fit are
/// answered, then `overloaded` (id null), and it is closed; exactly at the
/// cap, all are answered. (A chunk larger than the cap: with the real
/// limits, reading pauses well before.)
#[test]
fn bytes_past_the_cap_are_overloaded() {
    let one = "{\"id\":1,\"method\":\"info\"}\n";
    // At the cap: 8 whole requests, all answered, and the connection goes on.
    let l = served_with(Limits { pending: 8 * one.len(), pause_bytes: 8 * one.len(), chunk: 8192, ..LIMITS }, None);
    let mut c = l.conn();
    c.send(&one.repeat(8));
    for _ in 0..8 {
        assert!(c.reply().get("result").is_some());
    }
    assert_eq!(c.ok("info", Value::Null)["protocol"], 1);
    drop(l);
    // Past it, by 20 requests in one write: those that fit, then overloaded.
    for (pending, kept) in [(8 * one.len(), 8), (8 * one.len() - 1, 7)] {
        let l = served_with(Limits { pending, pause_bytes: pending, chunk: 8192, ..LIMITS }, None);
        let mut c = l.conn();
        c.send(&one.repeat(20));
        let mut ids = 0;
        loop {
            let r = c.reply();
            if r.get("result").is_some() {
                ids += 1;
                continue;
            }
            assert_eq!((r["id"].clone(), code(&r["error"]).to_string()), (Value::Null, "overloaded".to_string()), "{r}");
            break;
        }
        assert_eq!(ids, kept, "a cap of {pending} bytes");
        assert!(c.closed());
    }
}

/// A partial line held with no progress for the stall is closed with no
/// reply; an idle connection is kept as long as its client likes.
#[test]
fn a_stalled_line_is_closed_and_an_idle_connection_kept() {
    let limits = Limits { stall: Duration::from_millis(300), ..LIMITS };
    let l = served_with(limits, None);
    let mut idle = l.conn();
    let mut part = l.conn();
    part.send("{\"id\":1,\"meth");
    let t = Instant::now();
    assert!(part.closed());
    assert!(t.elapsed() >= Duration::from_millis(250));
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(idle.ok("info", Value::Null)["service"], "synaps-pages");
}

// ── The methods ───────────────────────────────────────────────────────────

/// `info` names the service, this store and boot, the proven daemon and
/// profile, this host, what it serves (no sources, no acts), the limits
/// and the methods.
#[test]
fn info_names_the_daemon_the_store_and_what_it_serves() {
    let l = served();
    let i = l.conn().ok("info", Value::Null);
    let (store, boot) = l
        .pages
        .as_ref()
        .unwrap()
        .shared
        .own
        .lock()
        .map(|o| (o.store.as_ref().unwrap().id().to_string(), o.feed.as_ref().unwrap().boot.to_string()))
        .unwrap();
    assert_eq!(i["service"], "synaps-pages");
    assert_eq!(i["protocol"], 1);
    assert_eq!(i["version"], "test");
    assert_eq!(i["store"], json!(store));
    assert_eq!(i["boot"], json!(boot));
    assert_eq!(i["profile"], Value::Null);
    assert_eq!(i["daemon"], json!({ "pid": 4242 }));
    assert_eq!(i["host"], "test-host");
    assert_eq!(i["catalogs"], json!(["pages/1"]));
    assert_eq!(i["formats"], json!([1]));
    assert_eq!(i["kinds"], json!(["markdown", "stats", "status"]));
    assert_eq!((i["sources"].clone(), i["acts"].clone()), (json!([]), json!([])));
    assert_eq!(i["limits"]["max_request_bytes"], 65536);
    assert_eq!(i["limits"]["max_response_bytes"], 1 << 20);
    assert_eq!(i["limits"]["max_connections"], 8);
    assert_eq!(i["limits"]["stall_ms"], 30_000);
    assert_eq!(i["methods"].as_array().unwrap().len(), 9);
    assert!(i.get("unsynced").is_none());
}

/// The index: the live pages' rows, `gone_n`, and `seq`; `get` by `inc`
/// gives the records, and an incarnation that isn't live is `not_found`.
#[test]
fn the_index_and_get_name_incarnations() {
    let mut l = served();
    l.make("a");
    let vb = l.make("b");
    let inc_a = l.inc("a");
    l.call(json!({ "page": "b", "base": vb, "delete": true })).unwrap();
    let mut c = l.conn();
    let ix = c.ok("pages.index", Value::Null);
    let rows = ix["pages"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], "a");
    assert_eq!(rows[0]["inc"], json!(inc_a));
    assert_eq!(rows[0]["rev"], 1);
    assert_eq!(rows[0]["state"], "live");
    assert_eq!(rows[0]["cwd"], json!(l.cwd));
    assert_eq!(rows[0]["chat"], Value::Null);
    assert_eq!(ix["gone_n"], 1);
    assert!(ix["seq"].as_u64().unwrap() >= 3, "{ix}");
    let g = c.ok("pages.get", json!({ "inc": inc_a }));
    assert_eq!(g["page"]["title"], "a");
    assert_eq!(g["ident"]["inc"], json!(inc_a));
    assert_eq!(g["saved"], Value::Null);
    let gone_inc = c.ok("pages.gone", json!({ "limit": 64 }))["gone"][0]["inc"].clone();
    assert_eq!(code(&c.err("pages.get", json!({ "inc": gone_inc }))), "not_found");
}

/// `pages.gone` is paged, newest first, 64 at most a page; `next` names
/// the next page, and markers aren't listed.
#[test]
fn deleted_rows_are_paged_newest_first() {
    let mut l = served();
    for i in 0..70 {
        let id = format!("p{i}");
        let v = l.make(&id);
        l.call(json!({ "page": id, "base": v, "delete": true })).unwrap();
    }
    let mut c = l.conn();
    let one = c.ok("pages.gone", json!({ "limit": 64 }));
    assert_eq!(one["gone"].as_array().unwrap().len(), 64);
    assert_eq!(one["gone"][0]["id"], "p69");
    let two = c.ok("pages.gone", json!({ "limit": 64, "after": one["next"] }));
    assert_eq!(two["gone"].as_array().unwrap().len(), 6);
    assert_eq!(two["gone"][5]["id"], "p0");
    assert!(two.get("next").is_none());
    // A purge inside the horizon leaves a marker: not a row.
    let inc = two["gone"][5]["inc"].clone();
    assert_eq!(c.ok("pages.purge", json!({ "inc": inc })), json!({ "removed": true }));
    let i = Inc::parse(inc.as_str().unwrap()).unwrap();
    let st = l.pages.as_ref().unwrap().with_store(|s| s.gone_of(&i).map(|g| g.state)).unwrap();
    assert_eq!(st, Some(cards_spec::page::record::GoneState::Purged));
    let two = c.ok("pages.gone", json!({ "limit": 64, "after": one["next"] }));
    assert_eq!(two["gone"].as_array().unwrap().len(), 5);
}

/// Trash, restore and purge are each safe to send twice: a page already in
/// the state asked for answers with its row. A purge of a live page, and a
/// restore while a newer page has the id, are `not_allowed`.
#[test]
fn trash_restore_and_purge_are_safe_to_send_twice() {
    let mut l = served();
    l.make("a");
    let inc = l.inc("a");
    let mut c = l.conn();
    assert_eq!(code(&c.err("pages.purge", json!({ "inc": inc }))), "not_allowed");
    let t1 = c.ok("pages.trash", json!({ "inc": inc }));
    assert_eq!((t1["by"].clone(), t1["hold"].clone(), t1["title"].clone()), (json!("user"), json!(true), json!("a")));
    assert_eq!(c.ok("pages.trash", json!({ "inc": inc })), t1);
    let r1 = c.ok("pages.restore", json!({ "inc": inc }));
    assert_eq!((r1["inc"].clone(), r1["rev"].clone(), r1["state"].clone()), (json!(inc), json!(2), json!("live")));
    assert_eq!(c.ok("pages.restore", json!({ "inc": inc })), r1);
    // The id in use by a newer page: the older can't come back. (An
    // agent's delete: its id is free at once.)
    let v = base(&l.call(json!({ "page": "a", "read": true })).unwrap());
    l.call(json!({ "page": "a", "base": v, "delete": true })).unwrap();
    l.call(make("a", "a newer page")).unwrap();
    assert_ne!(l.inc("a"), inc);
    let e = c.err("pages.restore", json!({ "inc": inc }));
    assert_eq!(code(&e), "not_allowed", "{e}");
    assert!(e["message"].as_str().unwrap().contains("in use by a newer page"), "{e}");
    assert_eq!(c.ok("pages.purge", json!({ "inc": inc })), json!({ "removed": true }));
    assert_eq!(c.ok("pages.purge", json!({ "inc": inc })), json!({ "removed": true }));
    assert_eq!(code(&c.err("pages.restore", json!({ "inc": inc }))), "not_found");
    assert_eq!(code(&c.err("pages.trash", json!({ "inc": inc }))), "not_found");
}

/// With every place held, a purge waits: `overloaded`, with `in_ms` on the
/// owner's clock (§1.10).
#[test]
fn a_purge_at_the_cap_answers_in_ms() {
    let mut l = served();
    let mut c = l.conn();
    for i in 0..cards_spec::page::MARKERS_MAX {
        let id = format!("m{i}");
        l.make(&id);
        let inc = l.inc(&id);
        c.ok("pages.trash", json!({ "inc": inc }));
        assert_eq!(c.ok("pages.purge", json!({ "inc": inc })), json!({ "removed": true }), "{i}");
    }
    l.make("last");
    let inc = l.inc("last");
    c.ok("pages.trash", json!({ "inc": inc }));
    let e = c.err("pages.purge", json!({ "inc": inc }));
    assert_eq!(code(&e), "overloaded");
    let in_ms = e["in_ms"].as_u64().unwrap();
    assert!(in_ms > 0 && in_ms <= cards_spec::page::REPLAY_HORIZON_MS, "{e}");
    // Nothing moved: its record is still a deleted page's.
    assert_eq!(c.ok("pages.gone", json!({ "limit": 1 }))["gone"][0]["inc"], json!(inc));
}

/// `pages.wait` answers when something changes after `since`, at its
/// timeout, or when another request arrives on its connection (which is
/// answered next); another `boot`, or a `since` older than the last 256
/// changes, answers at once with `reset`.
#[test]
fn wait_answers_on_a_change_a_timeout_or_another_request() {
    let mut l = served();
    let mut c = l.conn();
    let ix = c.ok("pages.index", Value::Null);
    let since = json!({ "boot": ix["boot"], "seq": ix["seq"] });
    // A timeout: nothing changed.
    let t = Instant::now();
    let w = c.ok("pages.wait", json!({ "since": since, "timeout_ms": 300 }));
    assert!(t.elapsed() >= Duration::from_millis(280));
    assert_eq!((w["pages"].clone(), w["seq"].clone(), w.get("reset").is_none()), (json!([]), ix["seq"].clone(), true));
    assert_eq!((w["saved"].clone(), w["health"].clone()), (json!([]), json!([])));
    // A change: a tool write wakes it.
    c.send(&format!("{}\n", json!({ "id": 50, "method": "pages.wait", "params": { "since": since, "timeout_ms": 10_000 } })));
    std::thread::sleep(Duration::from_millis(100));
    let t = Instant::now();
    l.make("a");
    let w = c.reply();
    assert!(t.elapsed() < Duration::from_secs(2));
    let inc = l.inc("a");
    assert_eq!(w["result"]["pages"], json!([{ "id": "a", "inc": inc, "rev": 1 }]), "{w}");
    let seq = w["result"]["seq"].clone();
    // Another request: the wait answers first, then it.
    let since = json!({ "boot": ix["boot"], "seq": seq });
    c.send(&format!("{}\n", json!({ "id": 51, "method": "pages.wait", "params": { "since": since, "timeout_ms": 10_000 } })));
    std::thread::sleep(Duration::from_millis(100));
    let t = Instant::now();
    c.send("{\"id\":52,\"method\":\"info\"}\n");
    let w = c.reply();
    assert_eq!((w["id"].clone(), w["result"]["pages"].clone()), (json!(51), json!([])));
    assert_eq!(c.reply()["id"], 52);
    assert!(t.elapsed() < Duration::from_secs(2));
    // Another boot: reset, at once.
    let w = c.ok("pages.wait", json!({ "since": { "boot": "bt-0000000000000000", "seq": 0 }, "timeout_ms": 10_000 }));
    assert_eq!(w["reset"], true);
    assert_eq!(w["boot"], ix["boot"]);
    // Older than the last 256 changes: reset. (A trash and a restore are a
    // change each.)
    for _ in 0..(CHANGES_KEPT / 2 + 1) {
        c.ok("pages.trash", json!({ "inc": inc }));
        c.ok("pages.restore", json!({ "inc": inc }));
    }
    let w = c.ok("pages.wait", json!({ "since": { "boot": ix["boot"], "seq": 0 }, "timeout_ms": 10_000 }));
    assert_eq!(w["reset"], true, "{w}");
    let last = c.ok("pages.index", Value::Null)["seq"].clone();
    let w = c.ok("pages.wait", json!({ "since": { "boot": ix["boot"], "seq": last.as_u64().unwrap() - 256 }, "timeout_ms": 0 }));
    assert!(w.get("reset").is_none(), "{w}");
    assert_eq!(w["pages"].as_array().unwrap().len(), 256);
}

/// `pages.watch` is the connection's state, replaced whole. Each grant is
/// checked again: a page that isn't that incarnation is `gone`, a `def`
/// that isn't the source's is `changed`; this build reads no file, so none
/// is held.
#[test]
fn watch_checks_each_grant_and_holds_no_lease() {
    let mut l = served();
    l.make("a");
    let inc = l.inc("a");
    let mut c = l.conn();
    let def = cards_spec::page::ids::Def::of("x", b"{}").to_string();
    let w = c.ok(
        "pages.watch",
        json!({
            "watch": [{ "inc": inc, "sources": [] }],
            "grants": [
                { "inc": inc, "source": "x", "def": def, "tgt": "/t" },
                { "inc": "pg-000000000000000000000000", "source": "x", "def": def, "tgt": "/t" },
            ],
            "draws": { "catalog": "pages/1", "kinds": ["markdown"], "sources": [], "acts": [] },
        }),
    );
    assert_eq!(
        w["leases"],
        json!([
            { "inc": inc, "source": "x", "held": false, "why": "changed" },
            { "inc": "pg-000000000000000000000000", "source": "x", "held": false, "why": "gone" },
        ])
    );
    assert_eq!(c.ok("pages.watch", json!({})), json!({ "leases": [] }));
    assert_eq!(code(&c.err("pages.watch", json!({ "watch": [{ "inc": inc, "x": 1 }] }))), "bad_params");
    assert_eq!(code(&c.err("pages.watch", json!({ "grants": [{ "inc": inc }] }))), "bad_params");
}

/// A socket's write and a tool's write at once are applied one after the
/// other (Shady, Round 3: one owner, not one writer a lane). The tool's
/// create is held at its commit; the socket's trash of another page waits
/// for it, then applies; both are counted, the create's first.
#[test]
fn a_socket_write_and_a_tool_write_at_once_are_one_after_the_other() {
    let (go_tx, go_rx) = mpsc::channel::<()>();
    let (at_tx, at_rx) = mpsc::channel::<()>();
    let hold = Arc::new(Mutex::new(false));
    let h2 = hold.clone();
    let go_rx = Mutex::new(go_rx);
    let hook: Hook = Box::new(move |step, p| {
        if step == Step::Rename && *h2.lock().unwrap() && p.to_string_lossy().contains("/b") {
            *h2.lock().unwrap() = false;
            at_tx.send(()).unwrap();
            go_rx.lock().unwrap().recv().unwrap();
        }
        None
    });
    let mut l = served_with(LIMITS, Some(hook));
    l.make("a");
    let inc_a = l.inc("a");
    let mut c = l.conn();
    let seq0 = c.ok("pages.index", Value::Null)["seq"].as_u64().unwrap();
    *hold.lock().unwrap() = true;
    let mut pages = l.pages.take().unwrap();
    let cwd = l.cwd.clone();
    let at = l.at + Duration::from_secs(600);
    let tool = std::thread::spawn(move || {
        let params = json!({ "name": "page", "input": make("b", "B"), "session_id": "s1", "cwd": cwd });
        let r = pages.call(&params, at);
        (pages, r)
    });
    at_rx.recv_timeout(Duration::from_secs(5)).expect("the tool's write reached its commit");
    c.send(&format!("{}\n", json!({ "id": 9, "method": "pages.trash", "params": { "inc": inc_a } })));
    c.w.set_read_timeout(Some(Duration::from_millis(400))).unwrap();
    assert!(c.line().is_none(), "the socket's write went past the tool's");
    c.w.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    go_tx.send(()).unwrap();
    let (pages, r) = tool.join().unwrap();
    assert!(r.is_ok(), "{:?}", r.err().map(|r| r.message));
    l.pages = Some(pages);
    let t = c.reply();
    assert_eq!(t["result"]["inc"], json!(inc_a), "{t}");
    let ix = c.ok("pages.index", Value::Null);
    let w = c.ok("pages.wait", json!({ "since": { "boot": ix["boot"], "seq": seq0 }, "timeout_ms": 0 }));
    let ids: Vec<(&str, bool)> =
        w["pages"].as_array().unwrap().iter().map(|p| (p["id"].as_str().unwrap(), p.get("gone").is_some())).collect();
    assert_eq!(ids, [("b", false), ("a", true)]);
}

/// A `wait` of 256 entries, and `info`, at their largest, under their
/// bounds. (The index, deleted rows and a page record at the worst shape
/// the store accepts are `bounds.rs`'.)
#[test]
fn a_wait_of_256_and_info_are_under_their_bounds() {
    use cards_spec::page::PAGES_MAX;
    let mut l = served();
    for i in 0..PAGES_MAX {
        l.make(&format!("p{i:0>31}"));
    }
    let mut c = l.conn();
    let largest = |c: &mut Client, method: &str, params: Value| -> usize {
        c.id += 1;
        let req = json!({ "id": c.id, "method": method, "params": params });
        c.send(&format!("{req}\n"));
        let mut s = String::new();
        c.r.read_line(&mut s).unwrap();
        let v: Value = serde_json::from_str(&s).unwrap();
        assert!(v.get("result").is_some(), "{method}: {}", &s[..s.len().min(300)]);
        s.len()
    };
    let since = c.ok("pages.index", Value::Null);
    let seq = since["seq"].as_u64().unwrap();
    // 256 changes.
    let incs: Vec<String> = l.pages.as_ref().unwrap().with_store(|s| s.entries().map(|e| e.inc.unwrap().to_string()).collect()).unwrap();
    for _ in 0..2 {
        for inc in &incs {
            c.ok("pages.trash", json!({ "inc": inc }));
        }
        for inc in &incs {
            c.ok("pages.restore", json!({ "inc": inc }));
        }
    }
    let wait = largest(&mut c, "pages.wait", json!({ "since": { "boot": since["boot"], "seq": seq }, "timeout_ms": 0 }));
    let w = c.ok("pages.wait", json!({ "since": { "boot": since["boot"], "seq": seq }, "timeout_ms": 0 }));
    assert_eq!(w["pages"].as_array().unwrap().len(), CHANGES_KEPT, "{w}");
    assert!(wait < 256 * 128, "a wait of 256: {wait} bytes");
    let info = largest(&mut c, "info", json!({}));
    assert!(info < 4096, "info: {info} bytes");
    println!("largest replies: wait {wait}, info {info} bytes");
}

// ── Each change once, and a lane that rests ──────────────────────────────

/// Each change is counted once, with what it is (§7.2's `seq`): a page
/// made, changed, deleted by the agent and by the user, restored, and
/// removed for good (its record becoming a marker). A restore is the page
/// back, not also a record gone.
#[test]
fn each_change_is_counted_once() {
    let mut l = served();
    let mut c = l.conn();
    let ix = c.ok("pages.index", Value::Null);
    let boot = ix["boot"].clone();
    let mut seq = ix["seq"].as_u64().unwrap();
    let mut next = |c: &mut Client| -> Value {
        let w = c.ok("pages.wait", json!({ "since": { "boot": boot, "seq": seq }, "timeout_ms": 0 }));
        seq = w["seq"].as_u64().unwrap();
        w["pages"].clone()
    };
    let v1 = l.make("a");
    let a = l.inc("a");
    assert_eq!(next(&mut c), json!([{ "id": "a", "inc": a, "rev": 1 }]));
    let v2 = base(&l.call(json!({ "page": "a", "base": v1, "title": "A2" })).unwrap());
    assert_eq!(next(&mut c), json!([{ "id": "a", "inc": a, "rev": 2 }]));
    l.call(json!({ "page": "a", "base": v2, "delete": true })).unwrap();
    assert_eq!(next(&mut c), json!([{ "id": "a", "inc": a, "gone": true }]));
    // Another page's change: a deletion record that stayed isn't one.
    l.make("b");
    let b = l.inc("b");
    assert_eq!(next(&mut c), json!([{ "id": "b", "inc": b, "rev": 1 }]));
    c.ok("pages.restore", json!({ "inc": a }));
    assert_eq!(next(&mut c), json!([{ "id": "a", "inc": a, "rev": 3 }]));
    c.ok("pages.trash", json!({ "inc": a }));
    assert_eq!(next(&mut c), json!([{ "id": "a", "inc": a, "gone": true }]));
    c.ok("pages.purge", json!({ "inc": a }));
    assert_eq!(next(&mut c), json!([{ "id": "a", "inc": a, "gone": true }]));
    // Nothing else moved.
    assert_eq!(next(&mut c), json!([]));
}

/// A lane at rest wakes for nothing: after a change has woken it, an idle
/// connection and the accept loop sleep in their `poll` (not a spin, and
/// not a short timeout); a wait parked on one connection is woken by a
/// change though another connection came and went.
#[test]
fn a_lane_at_rest_wakes_for_nothing() {
    let mut l = served();
    let mut idle = l.conn();
    assert_eq!(idle.ok("info", Value::Null)["protocol"], 1);
    let mut parked = l.conn();
    let ix = parked.ok("pages.index", Value::Null);
    parked.send(&format!(
        "{}\n",
        json!({ "id": 7, "method": "pages.wait", "params": { "since": { "boot": ix["boot"], "seq": ix["seq"] }, "timeout_ms": 20_000 } })
    ));
    // Another connection comes and goes.
    {
        let mut other = l.conn();
        assert_eq!(other.ok("info", Value::Null)["protocol"], 1);
    }
    let lane = l.lane.as_ref().unwrap();
    let t = Instant::now();
    while lane.counts.conns.load(Ordering::SeqCst) != 2 {
        assert!(t.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(10));
    }
    // One waiter each: the accept loop and the two connections.
    assert_eq!(l.shared().hub.waiters(), 3);
    let t = Instant::now();
    l.make("a");
    let w = parked.reply();
    assert_eq!(w["id"], 7);
    assert_eq!(w["result"]["pages"].as_array().unwrap().len(), 1, "{w}");
    assert!(t.elapsed() < Duration::from_secs(2), "the parked wait wasn't woken");
    std::thread::sleep(Duration::from_millis(100));
    let lane = l.lane.as_ref().unwrap();
    let before = lane.counts.polls.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(400));
    let woke = lane.counts.polls.load(Ordering::SeqCst) - before;
    assert!(woke <= 2, "an idle lane woke {woke} times in 400 ms");
    drop(idle);
}

/// A connection its client resets (it closed with a reply unread) ends;
/// and when the lane stops, every connection has ended by the time `stop`
/// returns.
#[test]
fn a_reset_connection_ends_and_stop_ends_them_all() {
    let mut l = served();
    {
        let mut c = l.conn();
        c.send("{\"id\":1,\"method\":\"info\"}\n");
        std::thread::sleep(Duration::from_millis(100));
        // Dropped, its reply unread.
    }
    let lane = l.lane.as_ref().unwrap();
    let t = Instant::now();
    while lane.counts.conns.load(Ordering::SeqCst) != 0 {
        assert!(t.elapsed() < Duration::from_secs(2), "a reset connection never ended");
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut a = l.conn();
    let mut b = l.conn();
    assert_eq!(a.ok("info", Value::Null)["protocol"], 1);
    assert_eq!(b.ok("info", Value::Null)["protocol"], 1);
    let lane = l.lane.take().unwrap();
    let counts = lane.counts.clone();
    lane.stop();
    assert_eq!(counts.conns.load(Ordering::SeqCst), 0, "stop returned with connections served");
    assert!(a.closed() && b.closed());
}

/// A listener at the path that answers no one (its socket's mode refuses
/// a connect) isn't a stale socket: it is left alone.
#[test]
fn a_socket_that_refuses_a_connect_is_left_alone() {
    let l = unbound(None);
    let theirs = UnixListener::bind(l.sock()).unwrap();
    std::fs::set_permissions(l.sock(), std::fs::Permissions::from_mode(0o000)).unwrap();
    let ino = std::fs::symlink_metadata(l.sock()).unwrap().ino();
    let r = l.bind(cfg(LIMITS));
    assert!(matches!(&r, Err(Dormant(w)) if w.contains("left alone")), "{:?}", r.err());
    assert_eq!(std::fs::symlink_metadata(l.sock()).unwrap().ino(), ino);
    drop(theirs);
}

/// `stop` returns only once every connection has ended: one held inside a
/// write (the user's trash, at its move) is waited for, and the write
/// finishes.
#[test]
fn stop_waits_for_a_connection_inside_a_write() {
    let (go_tx, go_rx) = mpsc::channel::<()>();
    let (at_tx, at_rx) = mpsc::channel::<()>();
    let go_rx = Mutex::new(go_rx);
    let hook: Hook = Box::new(move |step, p| {
        if step == Step::Rename && p.to_string_lossy().contains("/.trash/") {
            at_tx.send(()).unwrap();
            go_rx.lock().unwrap().recv().unwrap();
        }
        None
    });
    let mut l = served_with(LIMITS, Some(hook));
    l.make("a");
    let inc = l.inc("a");
    let mut c = l.conn();
    c.send(&format!("{}\n", json!({ "id": 1, "method": "pages.trash", "params": { "inc": inc } })));
    at_rx.recv_timeout(Duration::from_secs(5)).expect("the trash reached its move");
    let lane = l.lane.take().unwrap();
    let counts = lane.counts.clone();
    let (done_tx, done_rx) = mpsc::channel();
    let stopper = std::thread::spawn(move || {
        lane.stop();
        done_tx.send(()).unwrap();
    });
    assert!(done_rx.recv_timeout(Duration::from_millis(400)).is_err(), "stop returned with a connection inside a write");
    go_tx.send(()).unwrap();
    done_rx.recv_timeout(Duration::from_secs(5)).expect("stop returned");
    stopper.join().unwrap();
    assert_eq!(counts.conns.load(Ordering::SeqCst), 0);
    let st = l.pages.as_ref().unwrap().with_store(|s| s.gone_of(&Inc::parse(&inc).unwrap()).map(|g| g.state)).unwrap();
    assert_eq!(st, Some(cards_spec::page::record::GoneState::Gone), "the write didn't finish");
}

// ── Reading paused at its limits, exactly ────────────────────────────────

/// `n` requests of one length, ids 100 up; the length.
fn same_length_requests(n: usize) -> (String, usize) {
    let lines: Vec<String> = (100..100 + n).map(|i| format!("{{\"id\":{i},\"method\":\"info\"}}\n")).collect();
    let len = lines[0].len();
    assert!(lines.iter().all(|l| l.len() == len) && n <= 900);
    (lines.concat(), len)
}

/// Sends `n` requests in one write, then reads: every one answered, in
/// order, or the first error and the end.
fn burst(l: &L, n: usize) -> Result<(), Value> {
    let (all, _) = same_length_requests(n);
    let mut c = l.conn();
    c.send(&all);
    for i in 100..100 + n {
        let r = c.reply();
        if r.get("error").is_some() {
            assert!(c.closed());
            return Err(r);
        }
        assert_eq!(r["id"], i);
    }
    Ok(())
}

/// Reading pauses once `pause_requests` whole requests are read and not
/// answered, not one later: with each read taking 3 requests, at most 5
/// are ever held, and a connection that may hold 6 less a byte is never
/// overloaded. (Reading at 3 held would hold 6.)
#[test]
fn reading_pauses_at_its_count_of_requests() {
    let (_, len) = same_length_requests(1);
    let limits = Limits { pause_requests: 3, pause_bytes: 1 << 20, chunk: 3 * len, pending: 6 * len - 1, ..LIMITS };
    let l = served_with(limits, None);
    assert_eq!(burst(&l, 300), Ok(()));
}

/// Reading pauses once `pause_bytes` are read and not answered, not one
/// byte later: the same, by bytes.
#[test]
fn reading_pauses_at_its_bytes() {
    let (_, len) = same_length_requests(1);
    let limits = Limits { pause_requests: 1000, pause_bytes: 3 * len, chunk: 3 * len, pending: 6 * len - 1, ..LIMITS };
    let l = served_with(limits, None);
    assert_eq!(burst(&l, 300), Ok(()));
}

/// Once a request line is over its limit, nothing more is read: the
/// requests before it are answered, then `too_large`, though the rest of
/// the line and another request came in the same write.
#[test]
fn nothing_after_too_large_is_answered() {
    let limits = Limits { request: 100, chunk: 64, ..LIMITS };
    let l = served_with(limits, None);
    let mut c = l.conn();
    c.send(&format!("{{\"id\":1,\"method\":\"info\"}}\n{}\n{{\"id\":3,\"method\":\"info\"}}\n", "x".repeat(101)));
    assert_eq!(c.reply()["id"], 1);
    let r = c.reply();
    assert_eq!((r["id"].clone(), code(&r["error"]).to_string()), (Value::Null, "too_large".to_string()), "{r}");
    assert!(c.closed());
}

/// Past the bytes a connection may hold, the error names the first request
/// not kept: `too_large` when it is over the request limit (whole, or a
/// partial line already over), else `overloaded`.
#[test]
fn past_the_cap_the_first_request_not_kept_names_the_error() {
    let one = "{\"id\":1,\"method\":\"info\"}\n";
    let limits = Limits { request: 100, pending: 160, pause_bytes: 160, chunk: 400, ..LIMITS };
    for (sent, kept, want) in [
        // A whole line of 150 after one request: 205 bytes.
        (format!("{one}{}\n{one}", "x".repeat(150)), 1, "too_large"),
        // A partial line of 150: 177 bytes.
        (format!("{one}{}", "x".repeat(150)), 1, "too_large"),
        // Three requests, and a partial line of 90: 171 bytes.
        (format!("{}{}", one.repeat(3), "x".repeat(90)), 3, "overloaded"),
        // Three requests, and a whole line of exactly the limit: 176 bytes.
        (format!("{}{}\n", one.repeat(3), "x".repeat(100)), 3, "overloaded"),
    ] {
        let l = served_with(limits, None);
        let mut c = l.conn();
        c.send(&sent);
        for _ in 0..kept {
            assert!(c.reply().get("result").is_some());
        }
        let r = c.reply();
        assert_eq!((r["id"].clone(), code(&r["error"]).to_string()), (Value::Null, want.to_string()), "{} bytes: {r}", sent.len());
        assert!(c.closed());
    }
}

/// A partial line exactly at the request limit is waited on, and answered
/// once its end comes; one byte over is `too_large` before its end.
#[test]
fn a_partial_line_at_the_limit_waits_for_its_end() {
    let limits = Limits { request: 100, chunk: 400, ..LIMITS };
    let l = served_with(limits, None);
    for n in [100, 101] {
        let mut c = l.conn();
        let pad = n - "{\"id\":1,\"method\":\"info\",\"params\":{\"x\":\"\"}}".len();
        let line = format!("{{\"id\":1,\"method\":\"info\",\"params\":{{\"x\":\"{}\"}}}}", "a".repeat(pad));
        assert_eq!(line.len(), n);
        c.send(&line);
        if n == 100 {
            std::thread::sleep(Duration::from_millis(200));
            c.send("\n");
            let r = c.reply();
            assert_eq!((r["id"].clone(), code(&r["error"]).to_string()), (json!(1), "bad_params".to_string()), "{r}");
        } else {
            let r = c.reply();
            assert_eq!((r["id"].clone(), code(&r["error"]).to_string()), (Value::Null, "too_large".to_string()), "{r}");
            assert!(c.closed());
        }
    }
}

// ── Writes its client doesn't take ───────────────────────────────────────

/// Requests whose replies fill the socket: `n` `info`s in one write.
fn infos(n: usize) -> String {
    "{\"id\":1,\"method\":\"info\"}\n".repeat(n)
}

fn conns(l: &L) -> usize {
    l.lane.as_ref().unwrap().counts.conns.load(Ordering::SeqCst)
}

fn until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(5), "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A reply its client doesn't take is waited on for the stall, not given
/// up at once, and the connection is then closed.
#[test]
fn a_reply_its_client_doesnt_take_is_closed_after_the_stall() {
    let l = served_with(Limits { stall: Duration::from_millis(600), ..LIMITS }, None);
    let mut c = l.conn();
    c.send(&infos(1000));
    until("served", || conns(&l) == 1);
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(conns(&l), 1, "closed before the stall");
    until("closed for its stall", || conns(&l) == 0);
}

/// A client that closes with replies unwritten: the connection ends at
/// once, not after the stall.
#[test]
fn a_client_gone_with_replies_unwritten_ends_at_once() {
    let l = served();
    {
        let mut c = l.conn();
        c.send(&infos(1000));
        until("served", || conns(&l) == 1);
    }
    until("ended", || conns(&l) == 0);
}

/// A reply of exactly the reply limit is sent; one byte over is
/// `too_large`, with the request's id. (Measured: an empty store's index.)
#[test]
fn a_reply_at_its_limit_is_sent_and_one_over_is_too_large() {
    let size = {
        let l = served();
        let mut c = l.conn();
        c.send("{\"id\":1,\"method\":\"pages.index\"}\n");
        let mut s = String::new();
        c.r.read_line(&mut s).unwrap();
        s.len() - 1
    };
    for (reply, ok) in [(size, true), (size - 1, false)] {
        let l = served_with(Limits { reply, ..LIMITS }, None);
        let mut c = l.conn();
        let r = c.ask("pages.index", Value::Null);
        if ok {
            assert!(r.get("result").is_some(), "{reply}: {r}");
        } else {
            assert_eq!(code(&r["error"]), "too_large", "{reply}: {r}");
        }
    }
}

// ── A parked wait, answered ──────────────────────────────────────────────

/// A wait with another request already read behind it is answered at once
/// (then the other), not at its timeout.
#[test]
fn a_wait_with_a_request_behind_it_is_answered_at_once() {
    let l = served();
    let mut c = l.conn();
    let ix = c.ok("pages.index", Value::Null);
    let wait =
        json!({ "id": 7, "method": "pages.wait", "params": { "since": { "boot": ix["boot"], "seq": ix["seq"] }, "timeout_ms": 20_000 } });
    let t = Instant::now();
    c.send(&format!("{wait}\n{{\"id\":8,\"method\":\"info\"}}\n"));
    let w = c.reply();
    assert_eq!((w["id"].clone(), w["result"]["pages"].clone()), (json!(7), json!([])), "{w}");
    assert_eq!(c.reply()["id"], 8);
    assert!(t.elapsed() < Duration::from_secs(5), "answered at its timeout");
}

/// Stopping the lane answers a parked wait at once, and `stop` doesn't
/// wait out its timeout.
#[test]
fn stop_answers_a_parked_wait() {
    let mut l = served();
    let mut c = l.conn();
    let ix = c.ok("pages.index", Value::Null);
    c.send(&format!(
        "{}\n",
        json!({ "id": 7, "method": "pages.wait", "params": { "since": { "boot": ix["boot"], "seq": ix["seq"] }, "timeout_ms": 20_000 } })
    ));
    until("parked", || l.shared().hub.waiters() == 2);
    std::thread::sleep(Duration::from_millis(100));
    let t = Instant::now();
    l.lane.take().unwrap().stop();
    assert!(t.elapsed() < Duration::from_secs(5), "stop waited out the wait");
    let w = c.reply();
    assert_eq!((w["id"].clone(), w["result"]["pages"].clone()), (json!(7), json!([])), "{w}");
}

// ── Ids, cursors and grants ──────────────────────────────────────────────

/// An integer id may be negative, or past the largest signed one.
#[test]
fn integer_ids_of_either_sign_are_ids() {
    let l = served();
    let mut c = l.conn();
    for id in ["-1", "18446744073709551615"] {
        c.send(&format!("{{\"id\":{id},\"method\":\"info\"}}\n"));
        let r = c.reply();
        assert_eq!(r["id"].to_string(), id, "{r}");
        assert!(r.get("result").is_some(), "{r}");
    }
}

/// `pages.gone`'s `after` must be a `next` it gave; one page that holds
/// every row has no `next`.
#[test]
fn a_page_of_deleted_rows_and_its_cursor() {
    let mut l = served();
    for i in 0..3 {
        let id = format!("p{i}");
        let v = l.make(&id);
        l.call(json!({ "page": id, "base": v, "delete": true })).unwrap();
    }
    let mut c = l.conn();
    let all = c.ok("pages.gone", json!({ "limit": 64 }));
    assert_eq!(all["gone"].as_array().unwrap().len(), 3);
    assert!(all.get("next").is_none(), "{all}");
    for after in ["", "x", "12", "12.pg-nope", ".pg-000000000000000000000000"] {
        assert_eq!(code(&c.err("pages.gone", json!({ "limit": 64, "after": after }))), "bad_params", "{after:?}");
    }
}

/// A grant whose page still has the source as it was granted (the same
/// `def`) passes both checks: no lease, `unsupported`, since this build
/// reads no file. The same name with another `def` is `changed`.
#[test]
fn a_grant_that_passes_both_checks_is_unsupported() {
    use cards_spec::page::model::Sourced;
    use cards_spec::page::source::FROMS;
    let mut l = served();
    l.make("a");
    let inc = l.inc("a");
    let src = cards_spec::page::Source::parse("x", &json!({ "from": "file", "path": "data/a.json" }), "sources.x", &FROMS).unwrap();
    let other = cards_spec::page::Source::parse("x", &json!({ "from": "file", "path": "data/b.json" }), "sources.x", &FROMS).unwrap();
    l.pages
        .as_ref()
        .unwrap()
        .with_store(|s| {
            let mut p = s.read_page(&PageId::parse("a").unwrap()).unwrap().unwrap();
            p.sources
                .insert("x".into(), Sourced { source: src.clone(), by: cards_spec::page::Conv::parse("20261203-212004-9f3a").unwrap() });
            s.write_page(&p).unwrap();
        })
        .unwrap();
    let mut c = l.conn();
    let grant = |def: String| json!({ "grants": [{ "inc": inc, "source": "x", "def": def, "tgt": "/t" }] });
    let why = |c: &mut Client, def: String| c.ok("pages.watch", grant(def))["leases"][0]["why"].clone();
    assert_eq!(why(&mut c, src.def("x").to_string()), "unsupported");
    assert_eq!(why(&mut c, other.def("x").to_string()), "changed");
}

// ── The user's trash at the cap ──────────────────────────────────────────

/// The user's trash at the cap of deleted pages: with a place free, the
/// oldest record is removed for good and the trash goes on; with every
/// place held, `overloaded` with `in_ms`, the span until the soonest
/// marker's horizon ends (the markers', not a deleted page's: each call
/// here is 1 s on), and nothing moves.
#[test]
fn the_users_trash_at_the_cap() {
    use cards_spec::page::{GONE_MAX, MARKERS_MAX, REPLAY_HORIZON_MS};
    let mut l = served();
    let mut c = l.conn();
    let mut n = 0;
    let mut first = 0;
    let mut trash_one = |l: &mut L, c: &mut Client| -> Result<String, Value> {
        let id = format!("t{n}");
        n += 1;
        l.make(&id);
        let inc = l.inc(&id);
        let r = c.ask("pages.trash", json!({ "inc": inc }));
        r.get("error").cloned().map_or(Ok(inc), Err)
    };
    let now = |l: &L| l.pages.as_ref().unwrap().with_store(|s| s.now().0).unwrap();
    let mut incs = Vec::new();
    for _ in 0..GONE_MAX {
        incs.push(trash_one(&mut l, &mut c).unwrap());
        if incs.len() == 1 {
            // The first page's horizon, the soonest marker's.
            first = now(&l);
        }
    }
    assert_eq!(c.ok("pages.index", Value::Null)["gone_n"], GONE_MAX);
    // A place free: the trash goes on; the oldest is removed for good.
    incs.push(trash_one(&mut l, &mut c).unwrap());
    assert_eq!(l.pages.as_ref().unwrap().with_store(|s| s.places()).unwrap(), 1);
    // Every place held: the rest of the first ones removed for good.
    for inc in &incs[1..MARKERS_MAX] {
        c.ok("pages.purge", json!({ "inc": inc }));
    }
    assert_eq!(l.pages.as_ref().unwrap().with_store(|s| s.places()).unwrap(), MARKERS_MAX);
    while c.ok("pages.index", Value::Null)["gone_n"].as_u64().unwrap() < GONE_MAX as u64 {
        trash_one(&mut l, &mut c).unwrap();
    }
    let e = trash_one(&mut l, &mut c).unwrap_err();
    assert_eq!(code(&e), "overloaded", "{e}");
    assert_eq!(e["in_ms"], first + REPLAY_HORIZON_MS - now(&l), "{e}");
    assert_eq!(c.ok("pages.index", Value::Null)["gone_n"], GONE_MAX);
}

// ── What R2a.1b's tests share ─────────────────────────────────────────────

/// A file's stat as a test holds it: size, modified and changed times to
/// the nanosecond, and inode. A file "as the test left it" has the same
/// bytes and the same stat.
type FileStat = (u64, i64, i64, i64, i64, u64);

/// Every file under `dir` (folders too, as `None`), with its bytes and its
/// stat.
fn files(dir: &Path) -> BTreeMap<PathBuf, Option<(Vec<u8>, FileStat)>> {
    let mut out = BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            let m = std::fs::symlink_metadata(&p).unwrap();
            if m.is_dir() {
                out.insert(p.clone(), None);
                todo.push(p);
            } else {
                let st = (m.size(), m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec(), m.ino());
                out.insert(p.clone(), Some((std::fs::read(&p).unwrap(), st)));
            }
        }
    }
    out
}

/// A page made as the design's pr-150 (`fixtures/pages/examples.json`'s
/// first case): a markdown block's text, buttons with their payloads,
/// three file sources and a chat, made in `cwd` by `s1`; and kept values
/// for it (`saved.json`, `sgen` 1).
fn rich_records(id: &str, cwd: &str, inc: Inc, at: u64) -> (Ident, Page, Saved) {
    let file = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/pages/examples.json")).unwrap();
    let v: Value = serde_json::from_str(&file).unwrap();
    let mut call = v["cases"][0]["calls"][0].clone();
    call["page"] = json!(id);
    let c = parse_call(&call, &Offer::ALL).unwrap();
    let d = c.digest();
    let Call::Change(ch) = c else { panic!("pr-150 is a change") };
    let conv = Conv::parse("s1").unwrap();
    let owner = Owner { conv: conv.clone(), cwd: cwd.into(), cwd_given: cwd.into() };
    let actor = Actor { conv: conv.clone(), cwd_given: cwd.into(), at_ms: at, random: [7; 8] };
    let page = Page::create(PageId::parse(id).unwrap(), inc, owner.clone(), &ch, d, &actor).unwrap();
    assert!(page.chat.is_some() && !page.sources.is_empty(), "pr-150 has a chat and sources");
    let ident =
        Ident { id: page.id.clone(), inc, created_ms: at, owner, created: Created::Kept { digest: d, conv, at_ms: at }, recovered: false };
    let kept = KeptForm {
        schema: Digest::parse("00112233aabbccdd").unwrap(),
        n: 1,
        values: BTreeMap::from([("note".to_string(), json!("first"))]),
        at_ms: at,
    };
    (ident, page, Saved { inc, sgen: 1, forms: BTreeMap::from([("f".to_string(), kept)]) })
}

impl L {
    /// A page's folder.
    fn dir(&self, id: &str) -> PathBuf {
        self.tmp.0.join(".synaps-cli/pages").join(id)
    }

    /// The keeper's round, run by the test (§1.3: every 5 s outside it).
    fn tick(&self) {
        assert!(crate::page::keep_once(&self.shared(), Some(7)));
    }

    /// The fingerprints the store has computed (§1.4), counted.
    fn hashes(&self) -> u64 {
        self.pages.as_ref().unwrap().with_store(|s| s.hashes()).unwrap()
    }

    /// `f` on the store under the owner's lock, then what changed counted,
    /// as a write's lane does before the lock goes.
    fn store<T>(&self, f: impl FnOnce(&mut Store) -> T) -> T {
        let s = self.shared();
        let mut own = s.own.lock().unwrap();
        let t = f(own.store.as_mut().unwrap());
        changed(&s, &mut own);
        t
    }

    /// [`rich_records`], made in this folder, its kept values saved: its
    /// incarnation.
    fn rich(&mut self, id: &str) -> String {
        let mut b = [0u8; 12];
        sys::random(&mut b);
        let (ident, page, saved) = rich_records(id, &self.cwd, Inc::mint(b), WALL0);
        self.store(|s| {
            s.create(&ident, &page).unwrap();
            s.save(&ident.id, &saved).unwrap();
        });
        json!(ident.inc).as_str().unwrap().to_string()
    }

    /// A new owner of the same store, as a restart: this one stops serving
    /// and lets the store go, and the next is proven, opened with `hook`,
    /// and served. A new `boot`.
    fn reopen(&mut self, hook: Option<Hook>) {
        if let Some(l) = self.lane.take() {
            l.stop();
        }
        self.pages = None;
        let roots = Roots::from_home(Some(self.tmp.0.clone().into_os_string())).unwrap();
        self.pages = Some(Pages::proven(roots, None, env(&self.clock, &self.parent), hook).unwrap());
        self.lane = Some(self.bind(cfg(LIMITS)).unwrap());
    }
}

impl Client {
    /// The index row of page `id`, as `pages.index` answers it now.
    fn row(&mut self, id: &str) -> Value {
        let ix = self.ok("pages.index", Value::Null);
        ix["pages"].as_array().unwrap().iter().find(|r| r["id"] == id).cloned().unwrap_or_else(|| panic!("no row {id}: {ix}"))
    }

    /// Whether a reply has come within `ms`: a parked `wait` that should
    /// still be parked hasn't answered.
    fn quiet_for(&mut self, ms: u64) -> bool {
        self.w.set_read_timeout(Some(Duration::from_millis(ms))).unwrap();
        // Bytes buffered, or read now, stay for the next reply; an end
        // isn't quiet either.
        let quiet = self.r.buffer().is_empty()
            && match self.r.fill_buf() {
                Ok(_) => false,
                Err(e) => matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut),
            };
        self.w.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        quiet
    }
}

mod admission;
mod bounds;
mod checked;
mod expiry;
mod identity;
mod owed;
mod paths;
mod recovery;
mod rollback;
mod room;
mod seams;
