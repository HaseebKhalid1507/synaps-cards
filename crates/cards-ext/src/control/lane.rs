//! The control lane (`docs/control.md` §1.3, §1.4, §5.3): the socket the
//! relay serves beside the pages lane, on its own threads, with its own
//! bounds, so a stalled control client stalls neither pages nor the stdin
//! loop. [`super::route`] decides; this carries out.
//!
//! **Where:** `<run>/synaps-desk-control.sock`, or `-<profile>` before
//! `.sock`, bound under [`crate::sock`]'s rules (the pages lane's). Each
//! peer's uid is read on accept, and another user's is closed before a byte
//! is read.
//!
//! **Threads:** one accepting; per connection one reading and one writing.
//! Replies are written as they come, in any order (§1.4). A connection's
//! output past its bound (1 MiB for a CLI, 4 MiB for a desk) or a peer that
//! doesn't read for 30 s closes it; past 16 MiB relay-wide, a new call is
//! `overloaded`.
//!
//! **Readings:**
//! - the first frame is `hello` within 2 s; any other first frame is
//!   `unknown_method`, then close, as is anything a role may not send;
//! - a CLI connection idle 60 s closes; a desk's never idles out;
//! - a desk connection that closes answers each of its calls in flight
//!   `unknown_outcome: desk_gone` (it may have committed; a resend of the
//!   same id reaches it again if it comes back);
//! - a CLI connection that closes withdraws each of its calls in flight
//!   (`desk.cancel`), and the desk's answer, when it comes, is dropped;
//! - the duplicate ping (§2.1) is a `desk.seen` of a fresh id: any answer
//!   within 1 s keeps the old connection;
//! - a `desk.seen` fan-out answers after every desk asked has answered, or
//!   after 1 s, whichever is first; the time it took comes off the call's
//!   deadline.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cards_spec::control::code::{Code, Fault, Why};
use cards_spec::control::frame::{
    self, Call, Daemon, DeskCall, DeskCancel, DeskHello, DeskSeen, Failure, Frame, Held, Hello, Method, Refused, Role, Routed, Seen,
    Summary, Welcome,
};
use cards_spec::control::rid::{Clock, RequestId};
use cards_spec::control::{self as spec, RelayBoot};
use serde_json::{Value, json};

use super::route::{Conn, Go, Route, Router};
use crate::page::sys;
use crate::sock::{self, Dormant, Placed};

/// The lane's bounds and times (§5.3); a test sets smaller ones.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub hello: Duration,
    pub idle: Duration,
    pub not_reading: Duration,
    pub seen: Duration,
    pub ping: Duration,
    // Stub: the red commit.
    #[allow(dead_code)]
    pub grace: Duration,
    pub cli_conns: usize,
    pub desk_conns: usize,
    pub in_flight: usize,
    #[allow(dead_code)]
    pub waiters: usize,
    pub pending_cli: usize,
    pub pending_desk: usize,
    pub pending_relay: usize,
}

pub const LIMITS: Limits = Limits {
    hello: Duration::from_millis(spec::HELLO_MS),
    idle: Duration::from_millis(spec::IDLE_MS),
    not_reading: Duration::from_millis(spec::NOT_READING_MS),
    seen: Duration::from_millis(spec::SEEN_MS),
    ping: Duration::from_millis(spec::DUPLICATE_PING_MS),
    grace: Duration::from_millis(spec::GRACE_MS),
    cli_conns: spec::CLI_CONNS_MAX,
    desk_conns: spec::DESK_CONNS_MAX,
    in_flight: spec::IN_FLIGHT_MAX,
    waiters: spec::CLI_CONNS_MAX * spec::IN_FLIGHT_MAX,
    pending_cli: spec::PENDING_CLI_MAX,
    pending_desk: spec::PENDING_DESK_MAX,
    pending_relay: spec::PENDING_RELAY_MAX,
};

/// The socket's path for a profile's daemon.
pub fn path(run: &Path, profile: Option<&str>) -> PathBuf {
    run.join(match profile {
        None => format!("{}.sock", spec::SOCKET),
        Some(p) => format!("{}-{p}.sock", spec::SOCKET),
    })
}

/// What the lane serves with.
pub struct Cfg {
    pub limits: Limits,
    pub me: u32,
    pub daemon: Daemon,
    pub clock: Arc<dyn Fn() -> Clock + Send + Sync>,
    /// A test's "this user" for the accept check alone.
    #[cfg(test)]
    pub peers_as: Option<u32>,
}

impl Cfg {
    fn peer_uid(&self) -> u32 {
        #[cfg(test)]
        if let Some(u) = self.peers_as {
            return u;
        }
        self.me
    }
}

/// One peer: its role once it said `hello`, its output, and its pid.
struct Peer {
    role: Option<Role>,
    out: Sender<String>,
    pending: Arc<AtomicUsize>,
    stream: UnixStream,
    pid: Option<u32>,
}

/// A `desk.call` in flight: whose, and for which request.
struct Waiter {
    desk: Conn,
    cli: Option<(Conn, u64)>,
    request_id: RequestId,
}

/// A `desk.seen` fan-out in flight.
struct Fanout {
    cli: Conn,
    cli_id: u64,
    call: Call,
    asked: Vec<Conn>,
    answers: Vec<(Conn, Option<Held>)>,
    started: Instant,
}

struct State {
    router: Router,
    peers: HashMap<Conn, Peer>,
    next_conn: Conn,
    next_id: u64,
    calls: HashMap<u64, Waiter>,
    fanouts: HashMap<u64, Fanout>,
    /// A `desk.seen` frame's id → its fan-out, or the ping it is.
    asks: HashMap<u64, Ask>,
}

#[derive(Clone, Copy)]
enum Ask {
    Seen(u64),
    Ping { old: Conn },
}

struct Shared {
    cfg: Cfg,
    boot: RelayBoot,
    state: Mutex<State>,
    pending: AtomicUsize,
    stop: AtomicBool,
}

#[cfg(test)]
impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("state")
    }
}

/// A lane being served.
pub struct Lane {
    #[cfg_attr(not(test), allow(dead_code))]
    pub path: PathBuf,
    placed: Placed,
    shared: Arc<Shared>,
    accept: Option<std::thread::JoinHandle<()>>,
    waker: UnixStream,
}

/// Bind the lane and serve it on its own threads.
pub fn bind(run: &Path, profile: Option<&str>, cfg: Cfg) -> Result<Lane, Dormant> {
    let sock_path = path(run, profile);
    let (listener, placed) = sock::bind(run, &sock_path, cfg.me, spec::SOCKET, |p| std::fs::symlink_metadata(p))?.split();
    let mut b = [0u8; 16];
    sys::random(&mut b);
    let boot = RelayBoot::mint(b);
    let life = cfg.daemon.life();
    let now = (cfg.clock)();
    let shared = Arc::new(Shared {
        cfg,
        boot,
        state: Mutex::new(State {
            router: Router::new(life, now),
            peers: HashMap::new(),
            next_conn: 1,
            next_id: 1,
            calls: HashMap::new(),
            fanouts: HashMap::new(),
            asks: HashMap::new(),
        }),
        pending: AtomicUsize::new(0),
        stop: AtomicBool::new(false),
    });
    let (waker, far) = UnixStream::pair().map_err(|e| Dormant(format!("{e}: no waker")))?;
    let s = shared.clone();
    let accept = std::thread::Builder::new()
        .name("control-lane".into())
        .spawn(move || accept_loop(&s, listener, far))
        .map_err(|e| Dormant(format!("{e}: no thread")))?;
    Ok(Lane { path: sock_path, placed, shared, accept: Some(accept), waker })
}

impl Lane {
    /// Stop: every connection closed, the path removed if still ours.
    pub fn stop(mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        let _ = (&self.waker).write_all(&[1]);
        if let Some(t) = self.accept.take() {
            let _ = t.join();
        }
        self.placed.remove();
    }

    /// The relay's boot, for a test.
    #[cfg(test)]
    pub fn boot(&self) -> RelayBoot {
        self.shared.boot
    }

    /// Stub: the red commit.
    #[cfg(test)]
    pub fn poke(&self) {
        todo!()
    }

    /// Stub: the red commit.
    #[cfg(test)]
    pub fn retained(&self) -> [usize; 7] {
        todo!()
    }

    /// Stub: the red commit.
    #[cfg(test)]
    pub fn wakes(&self) -> usize {
        todo!()
    }
}

fn poll2(a: i32, b: i32) -> (bool, bool) {
    let mut p = [libc::pollfd { fd: a, events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: b, events: libc::POLLIN, revents: 0 }];
    // SAFETY: two pollfds.
    let n = unsafe { libc::poll(p.as_mut_ptr(), 2, -1) };
    if n <= 0 {
        return (false, false);
    }
    (p[0].revents != 0, p[1].revents != 0)
}

fn accept_loop(s: &Arc<Shared>, listener: UnixListener, far: UnixStream) {
    use std::os::fd::AsRawFd;
    let _ = listener.set_nonblocking(true);
    loop {
        let (ready, _) = poll2(listener.as_raw_fd(), far.as_raw_fd());
        if s.stop.load(Ordering::SeqCst) {
            break;
        }
        if !ready {
            continue;
        }
        let Ok((stream, _)) = listener.accept() else { continue };
        let _ = stream.set_nonblocking(false);
        let peer = match sys::peer(&stream) {
            Ok(p) if p.uid == s.cfg.peer_uid() => p,
            _ => continue,
        };
        let conns = s.state.lock().expect("state").peers.len();
        if conns >= s.cfg.limits.cli_conns + s.cfg.limits.desk_conns {
            let f = Failure::new(Fault::plain(Code::Overloaded), "too many connections; closed");
            let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
            let _ = (&stream).write_all(frame::refusal(&Refused { id: None, fault: f.fault, message: f.message }).as_bytes());
            continue;
        }
        open(s, stream, peer.pid);
    }
    let peers: Vec<UnixStream> = s.state.lock().expect("state").peers.values().filter_map(|p| p.stream.try_clone().ok()).collect();
    for p in peers {
        let _ = p.shutdown(std::net::Shutdown::Both);
    }
}

/// A connection: its peer entry, its writer and its reader.
fn open(s: &Arc<Shared>, stream: UnixStream, pid: Option<u32>) {
    let (tx, rx) = mpsc::channel::<String>();
    let pending = Arc::new(AtomicUsize::new(0));
    let (Ok(w), Ok(keep)) = (stream.try_clone(), stream.try_clone()) else { return };
    let conn = {
        let mut st = s.state.lock().expect("state");
        let conn = st.next_conn;
        st.next_conn += 1;
        st.peers.insert(conn, Peer { role: None, out: tx, pending: pending.clone(), stream: keep, pid });
        conn
    };
    let s2 = s.clone();
    let _ = std::thread::Builder::new().name("control-write".into()).spawn(move || write_loop(&s2, w, rx, &pending));
    let s3 = s.clone();
    let _ = std::thread::Builder::new().name("control-read".into()).spawn(move || {
        read_loop(&s3, conn, stream);
        closed(&s3, conn);
    });
}

fn write_loop(s: &Shared, mut w: UnixStream, rx: Receiver<String>, pending: &AtomicUsize) {
    let _ = w.set_write_timeout(Some(s.cfg.limits.not_reading));
    let mut ok = true;
    for line in rx {
        ok = ok && w.write_all(line.as_bytes()).is_ok();
        pending.fetch_sub(line.len(), Ordering::SeqCst);
        s.pending.fetch_sub(line.len(), Ordering::SeqCst);
        if !ok {
            let _ = w.shutdown(std::net::Shutdown::Both);
        }
    }
    // The peer is gone from the table: what was queued is written, then
    // the connection ends.
    let _ = w.shutdown(std::net::Shutdown::Both);
}

/// Stub: the red commit.
#[cfg(test)]
fn fake_peer(role: Role) -> (Peer, Receiver<String>, UnixStream) {
    let (tx, rx) = mpsc::channel::<String>();
    let (a, b) = UnixStream::pair().expect("a pair");
    (Peer { role: Some(role), out: tx, pending: Arc::new(AtomicUsize::new(0)), stream: a, pid: None }, rx, b)
}

/// Stub: the red commit.
#[cfg(test)]
fn queued(p: &Peer) -> usize {
    p.pending.load(Ordering::SeqCst)
}

/// Queue a line for `conn`; past its bound, the connection is closed.
fn send(s: &Shared, st: &State, conn: Conn, line: String) -> bool {
    let Some(p) = st.peers.get(&conn) else { return false };
    let bound = if p.role == Some(Role::Desk) { s.cfg.limits.pending_desk } else { s.cfg.limits.pending_cli };
    if p.pending.load(Ordering::SeqCst) + line.len() > bound {
        let _ = p.stream.shutdown(std::net::Shutdown::Both);
        return false;
    }
    let n = line.len();
    p.pending.fetch_add(n, Ordering::SeqCst);
    s.pending.fetch_add(n, Ordering::SeqCst);
    if p.out.send(line).is_err() {
        p.pending.fetch_sub(n, Ordering::SeqCst);
        s.pending.fetch_sub(n, Ordering::SeqCst);
        return false;
    }
    true
}

fn fail(s: &Shared, st: &State, conn: Conn, id: Option<u64>, f: &Failure) {
    let line = match id {
        Some(id) => frame::reply(id, Err::<&Value, _>(f)),
        None => frame::refusal(&Refused { id: None, fault: f.fault, message: f.message.clone() }),
    };
    send(s, st, conn, line);
}

/// Lines of at most [`spec::FRAME_MAX`] with the newline; a longer one is
/// `Err(true)`, a read that ends or fails `Err(false)`.
fn next_line(r: &mut BufReader<UnixStream>, buf: &mut Vec<u8>) -> Result<(), bool> {
    buf.clear();
    loop {
        let avail = match r.fill_buf() {
            Ok([]) => return Err(false),
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(false),
        };
        let (take, done) = match avail.iter().position(|b| *b == b'\n') {
            Some(i) => (i + 1, true),
            None => (avail.len(), false),
        };
        buf.extend_from_slice(&avail[..take]);
        r.consume(take);
        if buf.len() > spec::FRAME_MAX || (!done && buf.len() >= spec::FRAME_MAX) {
            return Err(true);
        }
        if done {
            buf.pop();
            return Ok(());
        }
    }
}

fn read_loop(s: &Arc<Shared>, conn: Conn, stream: UnixStream) {
    let limits = s.cfg.limits;
    let _ = stream.set_read_timeout(Some(limits.hello));
    let mut r = BufReader::with_capacity(64 * 1024, stream);
    let mut buf = Vec::new();
    let mut role: Option<Role> = None;
    loop {
        if s.stop.load(Ordering::SeqCst) {
            return;
        }
        match next_line(&mut r, &mut buf) {
            Ok(()) => {}
            Err(true) => {
                let st = s.state.lock().expect("state");
                fail(
                    s,
                    &st,
                    conn,
                    None,
                    &Failure::new(Fault::plain(Code::TooLarge), format!("a frame is at most {} bytes", spec::FRAME_MAX)),
                );
                return;
            }
            Err(false) => return,
        }
        let f = match Frame::parse(&buf) {
            Ok(f) => f,
            Err(refused) => {
                let st = s.state.lock().expect("state");
                send(s, &st, conn, frame::refusal(&refused));
                if refused.fault.code() == Code::UnknownMethod {
                    return;
                }
                continue;
            }
        };
        let Some(me) = role else {
            match hello(s, conn, f) {
                Some(r2) => {
                    role = Some(r2);
                    let idle = if r2 == Role::Cli { Some(limits.idle) } else { None };
                    let _ = r.get_ref().set_read_timeout(idle);
                    continue;
                }
                None => return,
            }
        };
        let keep = match me {
            Role::Cli => cli_frame(s, conn, f),
            Role::Desk => desk_frame(s, conn, f),
        };
        if !keep {
            return;
        }
    }
}

fn unknown(s: &Shared, conn: Conn, id: Option<u64>, m: Method) {
    let st = s.state.lock().expect("state");
    fail(s, &st, conn, id, &Failure::new(Fault::plain(Code::UnknownMethod), format!("{m} isn't for this connection")));
}

/// The first frame: `hello`, or close. Its answer names the relay and the
/// proven daemon.
fn hello(s: &Shared, conn: Conn, f: Frame) -> Option<Role> {
    let first = match &f {
        Frame::Request { id, .. } | Frame::Reply { id, .. } => Some(*id),
        Frame::Notification { .. } => None,
    };
    let Frame::Request { id, method: Method::Hello, params } = f else {
        let st = s.state.lock().expect("state");
        fail(s, &st, conn, first, &Failure::new(Fault::plain(Code::UnknownMethod), "the first frame is hello"));
        return None;
    };
    let mut st = s.state.lock().expect("state");
    let h: Hello = match frame::params(&params) {
        Ok(h) => h,
        Err(e) => {
            fail(s, &st, conn, Some(id), &Failure::new(Fault::plain(Code::BadParams), e.to_string()));
            return None;
        }
    };
    if h.protocol != spec::PROTOCOL {
        fail(s, &st, conn, Some(id), &Failure::new(Fault::plain(Code::Protocol), format!("this relay speaks protocol {}", spec::PROTOCOL)));
        return None;
    }
    let (count, cap) = match h.role {
        Role::Cli => (st.peers.values().filter(|p| p.role == Some(Role::Cli)).count(), s.cfg.limits.cli_conns),
        Role::Desk => (st.peers.values().filter(|p| p.role == Some(Role::Desk)).count(), s.cfg.limits.desk_conns),
    };
    if count >= cap {
        fail(s, &st, conn, Some(id), &Failure::new(Fault::plain(Code::Overloaded), format!("at most {cap} {} connections", h.role)));
        return None;
    }
    if let Some(p) = st.peers.get_mut(&conn) {
        p.role = Some(h.role);
    }
    if h.role == Role::Desk {
        st.router.desk_open(conn);
    }
    let w = Welcome { relay_boot: s.boot, features: vec![], daemon: s.cfg.daemon.clone() };
    send(s, &st, conn, frame::reply(id, Ok(&w)));
    Some(h.role)
}

fn cli_frame(s: &Arc<Shared>, conn: Conn, f: Frame) -> bool {
    let (id, method, params) = match f {
        Frame::Request { id, method, params } => (id, method, params),
        Frame::Notification { method, .. } => {
            unknown(s, conn, None, method);
            return false;
        }
        Frame::Reply { id, .. } => {
            let st = s.state.lock().expect("state");
            fail(s, &st, conn, Some(id), &Failure::new(Fault::plain(Code::UnknownMethod), "a CLI sends no replies"));
            return false;
        }
    };
    if !Role::Cli.may_send(method) {
        unknown(s, conn, Some(id), method);
        return false;
    }
    let mut st = s.state.lock().expect("state");
    match method {
        Method::Info => match frame::params::<frame::Info>(&params) {
            Ok(_) => {
                let d = st.router.info();
                send(s, &st, conn, frame::reply(id, Ok(&d)));
            }
            Err(e) => fail(s, &st, conn, Some(id), &Failure::new(Fault::plain(Code::BadParams), e.to_string())),
        },
        Method::Watch => fail(s, &st, conn, Some(id), &frame::not_yet(Method::Watch)),
        _ => {
            let call: Call = match frame::params(&params) {
                Ok(c) => c,
                Err(e) => {
                    fail(s, &st, conn, Some(id), &Failure::new(Fault::plain(Code::BadParams), e.to_string()));
                    return true;
                }
            };
            let busy = st.calls.values().filter(|w| w.cli.is_some_and(|(c, _)| c == conn)).count()
                + st.fanouts.values().filter(|f| f.cli == conn).count();
            if busy >= s.cfg.limits.in_flight || s.pending.load(Ordering::SeqCst) >= s.cfg.limits.pending_relay {
                fail(s, &st, conn, Some(id), &Failure::new(Fault::plain(Code::Overloaded), "too many calls in flight; try again"));
                return true;
            }
            let now = (s.cfg.clock)();
            let go = st.router.call(&call, now);
            dispatch(s, &mut st, conn, id, call, go);
        }
    }
    true
}

/// Carry out what the router said for one call.
fn dispatch(s: &Arc<Shared>, st: &mut State, cli: Conn, cli_id: u64, call: Call, go: Go) {
    match go {
        Go::Refuse(f) => fail(s, st, cli, Some(cli_id), &f),
        Go::Desk { conn, route } => forward(s, st, cli, cli_id, &call, conn, route, call.deadline_ms),
        Go::Seen(asked) => {
            let fid = st.next_id;
            st.next_id += 1;
            let fan = Fanout { cli, cli_id, call: call.clone(), asked: asked.clone(), answers: Vec::new(), started: Instant::now() };
            for d in &asked {
                let id = st.next_id;
                st.next_id += 1;
                st.asks.insert(id, Ask::Seen(fid));
                send(s, st, *d, frame::request(id, Method::DeskSeen, &DeskSeen { request_id: call.request_id.clone() }));
            }
            st.fanouts.insert(fid, fan);
            if asked.is_empty() {
                settle(s, st, fid);
                return;
            }
            let s2 = s.clone();
            let wait = s.cfg.limits.seen;
            let _ = std::thread::Builder::new().name("control-seen".into()).spawn(move || {
                std::thread::sleep(wait);
                let mut st = s2.state.lock().expect("state");
                settle(&s2, &mut st, fid);
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn forward(s: &Shared, st: &mut State, cli: Conn, cli_id: u64, call: &Call, desk: Conn, route: Route, deadline_ms: u64) {
    send(s, st, cli, frame::notification(Method::Routed, &Routed { request_id: call.request_id.clone(), desk: route.desk }));
    let id = st.next_id;
    st.next_id += 1;
    st.calls.insert(id, Waiter { desk, cli: Some((cli, cli_id)), request_id: call.request_id.clone() });
    let pid = st.peers.get(&cli).and_then(|p| p.pid);
    let dc = DeskCall::of(call, route.window, route.grant, deadline_ms.max(1), pid);
    send(s, st, desk, frame::request(id, Method::DeskCall, &dc));
}

/// A fan-out's answers are in, or its time is up: the router decides.
fn settle(s: &Shared, st: &mut State, fid: u64) {
    st.asks.retain(|_, a| !matches!(a, Ask::Seen(f) if *f == fid));
    let Some(fan) = st.fanouts.remove(&fid) else { return };
    let now = (s.cfg.clock)();
    let go = st.router.seen(&fan.call, &fan.answers, now);
    let spent = fan.started.elapsed().as_millis() as u64;
    match go {
        Go::Desk { conn, route } => {
            let left = fan.call.deadline_ms.saturating_sub(spent);
            forward(s, st, fan.cli, fan.cli_id, &fan.call, conn, route, left);
        }
        Go::Refuse(f) => fail(s, st, fan.cli, Some(fan.cli_id), &f),
        Go::Seen(_) => fail(s, st, fan.cli, Some(fan.cli_id), &Failure::new(Fault::plain(Code::Internal), "asked twice")),
    }
}

fn desk_frame(s: &Arc<Shared>, conn: Conn, f: Frame) -> bool {
    let mut st = s.state.lock().expect("state");
    match f {
        Frame::Request { id, method: Method::DeskHello, params } => {
            let h: DeskHello = match frame::params(&params) {
                Ok(h) => h,
                Err(e) => {
                    fail(s, &st, conn, Some(id), &Failure::new(Fault::plain(Code::BadParams), e.to_string()));
                    return false;
                }
            };
            match st.router.desk_hello(conn, h) {
                Ok(()) => {
                    send(s, &st, conn, frame::reply(id, Ok(&json!({}))));
                    true
                }
                Err((f, old)) => {
                    fail(s, &st, conn, Some(id), &f);
                    if let Some(old) = old {
                        ping(s, &mut st, old);
                    }
                    f.fault.code() != Code::WrongDaemon && f.fault.code() != Code::Duplicate && f.fault.code() != Code::Protocol
                }
            }
        }
        Frame::Notification { method: Method::DeskSummary, params } => {
            let ok = frame::params::<Summary>(&params).map_err(|e| e.to_string()).and_then(|sum| {
                let now = (s.cfg.clock)();
                st.router.desk_summary(conn, sum, now).map_err(|f| f.message)
            });
            ok.is_ok()
        }
        Frame::Request { id, method, .. } => {
            drop(st);
            unknown(s, conn, Some(id), method);
            false
        }
        Frame::Notification { method, .. } => {
            drop(st);
            unknown(s, conn, None, method);
            false
        }
        Frame::Reply { id, outcome } => {
            if let Some(w) = st.calls.remove(&id) {
                if w.desk != conn {
                    st.calls.insert(id, w);
                    return true;
                }
                if let Some((cli, cli_id)) = w.cli {
                    let line = match &outcome {
                        Ok(r) => frame::reply(cli_id, Ok(r)),
                        Err(f) => frame::reply(cli_id, Err::<&Value, _>(f)),
                    };
                    send(s, &st, cli, line);
                }
                return true;
            }
            match st.asks.remove(&id) {
                Some(Ask::Seen(fid)) => {
                    let held = outcome.ok().and_then(|v| frame::params::<Seen>(v.as_object()?).ok()).and_then(|seen| seen.state);
                    let done = match st.fanouts.get_mut(&fid) {
                        Some(fan) => {
                            fan.answers.push((conn, held));
                            fan.answers.len() == fan.asked.len()
                        }
                        None => false,
                    };
                    if done {
                        settle(s, &mut st, fid);
                    }
                }
                Some(Ask::Ping { .. }) | None => {}
            }
            true
        }
    }
}

/// §2.1's ping of a desk whose instance a new hello reused.
fn ping(s: &Arc<Shared>, st: &mut State, old: Conn) {
    if st.asks.values().any(|a| matches!(a, Ask::Ping { old: o } if *o == old)) {
        return;
    }
    let id = st.next_id;
    st.next_id += 1;
    st.asks.insert(id, Ask::Ping { old });
    let mut r = [0u8; 16];
    sys::random(&mut r);
    let probe = RequestId::mint((s.cfg.clock)(), r);
    send(s, st, old, frame::request(id, Method::DeskSeen, &DeskSeen { request_id: probe }));
    let s2 = s.clone();
    let wait = s.cfg.limits.ping;
    let _ = std::thread::Builder::new().name("control-ping".into()).spawn(move || {
        std::thread::sleep(wait);
        let mut st = s2.state.lock().expect("state");
        if st.asks.remove(&id).is_some()
            && let Some(p) = st.peers.get(&old)
        {
            let _ = p.stream.shutdown(std::net::Shutdown::Both);
        }
    });
}

/// A connection ended: its calls withdrawn or answered, its desk gone.
fn closed(s: &Shared, conn: Conn) {
    let mut st = s.state.lock().expect("state");
    // Its sender dropped with it: the writer ends once its queue is out.
    let Some(p) = st.peers.remove(&conn) else { return };
    let _ = p.stream.shutdown(std::net::Shutdown::Read);
    if p.role == Some(Role::Desk) {
        st.router.desk_closed(conn);
        let gone: Vec<u64> = st.calls.iter().filter(|(_, w)| w.desk == conn).map(|(id, _)| *id).collect();
        for id in gone {
            let w = st.calls.remove(&id).expect("listed");
            if let Some((cli, cli_id)) = w.cli {
                let f = Failure::new(
                    Fault::with(Code::UnknownOutcome, Why::DeskGone),
                    "the desk left with this call in flight; read state and log there, or resend the same id",
                );
                fail(s, &st, cli, Some(cli_id), &f);
            }
        }
        // A desk that leaves before it answers a fan-out is "not here".
        let fans: Vec<u64> = st
            .fanouts
            .iter()
            .filter(|(_, f)| f.asked.contains(&conn) && !f.answers.iter().any(|(c, _)| *c == conn))
            .map(|(id, _)| *id)
            .collect();
        for fid in fans {
            let done = st.fanouts.get_mut(&fid).map(|f| {
                f.answers.push((conn, None));
                f.answers.len() == f.asked.len()
            });
            if done == Some(true) {
                settle(s, &mut st, fid);
            }
        }
    } else {
        let mine: Vec<u64> = st.calls.iter().filter(|(_, w)| w.cli.is_some_and(|(c, _)| c == conn)).map(|(id, _)| *id).collect();
        for id in mine {
            let (desk, rid) = {
                let w = st.calls.get_mut(&id).expect("listed");
                w.cli = None;
                (w.desk, w.request_id.clone())
            };
            send(s, &st, desk, frame::notification(Method::DeskCancel, &DeskCancel { request_id: rid, call: id }));
        }
        st.fanouts.retain(|_, f| f.cli != conn);
    }
}

#[cfg(test)]
mod tests;
