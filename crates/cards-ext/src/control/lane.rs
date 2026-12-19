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
//! **Threads:** one accepting; one timer; per connection one reading and one
//! writing. Replies are written as they come, in any order (§1.4). Every
//! wait the relay keeps (a handshake's deadline, a `desk.seen` fan-out, a
//! duplicate's ping, a `desk.call`'s waiter) is an entry in one timer table,
//! removed when its work settles, and the timer thread sleeps until the
//! first of them or the log's next expiry; with neither, it sleeps until
//! woken. Arming a timer wakes it, and so does letting go of the state
//! with the log's next expiry moved, by whatever path ([`Locked`]).
//!
//! **Output** (§5.3) is counted at enqueue, the bytes a writer holds
//! included: a line is queued only if it fits its connection's bound (1 MiB
//! to a CLI, 4 MiB to a desk) and the relay's 16 MiB. A line that doesn't
//! fit is not queued: a `desk.call` is then refused `overloaded` (and no
//! `routed` is sent), a `desk.seen` counts that desk as not here, and any
//! other line closes its connection, which can't be told. A CLI's reader
//! stops reading while its connection holds more than half its bound
//! (backpressure); a peer that doesn't read for 30 s is closed.
//!
//! **Readings:**
//! - the handshake has one deadline, 2 s from accept: a CLI's `hello`, and
//!   for a desk `hello`, `desk.hello` and its first `desk.summary`. A peer
//!   not through by then is closed, and so is one whose first frame is not a
//!   well-formed `hello`. A role may send only its own methods (else
//!   `unknown_method`, then close);
//! - a CLI connection idle 60 s closes; a desk's never idles out;
//! - a desk connection that closes answers each of its calls in flight
//!   `unknown_outcome: desk_gone` (it may have committed; a resend of the
//!   same id reaches it again if it comes back);
//! - a CLI connection that closes withdraws each of its calls in flight
//!   (`desk.cancel`); the desk's answer, when it comes, is dropped, and a
//!   waiter the desk never answers is dropped at its deadline plus 2 s. A
//!   fan-out whose CLI closed is dropped at once, with its questions;
//! - at most 4 calls in flight per CLI connection and 256 relay-wide
//!   (64 × 4), withdrawn waiters and fan-outs included: past either,
//!   `overloaded`;
//! - each `desk.seen` is owned by the desk it was sent to: only that
//!   connection's answer counts, once. The duplicate ping (§2.1) is a
//!   `desk.seen` of a fresh id to the old connection: only that
//!   connection's well-formed answer within 1 s keeps it; otherwise it is
//!   closed, and the newcomer, refused `duplicate`, redials on its backoff;
//! - a `desk.seen` fan-out answers after every desk asked has answered, or
//!   after 1 s, whichever is first; the time it took comes off the call's
//!   deadline, and a lookup that used it all forwards nothing: `timeout`,
//!   resend the same id.

use std::collections::{BTreeMap, HashMap};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use cards_spec::control::code::{Code, Fault, Why};
use cards_spec::control::frame::{
    self, Call, Daemon, DeskCall, DeskCancel, DeskHello, DeskSeen, Failure, Frame, Held, Hello, Method, Refused, Role, Routed, Seen,
    Summary, Welcome,
};
use cards_spec::control::rid::{Clock, RequestId};
use cards_spec::control::{self as spec, GrantId, RelayBoot, WindowId};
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
    pub grace: Duration,
    pub cli_conns: usize,
    pub desk_conns: usize,
    pub in_flight: usize,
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

/// A connection's output: the bytes queued and held by its writer, and a
/// signal its reader waits on while that is over half the bound.
struct Out {
    pending: AtomicUsize,
    lock: Mutex<()>,
    drained: Condvar,
}

/// One peer: its role once it said `hello`, whether its handshake is done,
/// its output, and its pid.
struct Peer {
    role: Option<Role>,
    ready: bool,
    handshake: Option<Key>,
    out: Sender<String>,
    q: Arc<Out>,
    stream: UnixStream,
    pid: Option<u32>,
}

/// A timer entry's key: when, then what for (each is one connection's, or
/// one id's from the one counter, so no two live entries share a key).
type Key = (Instant, Timer);

/// What a timer entry is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Timer {
    Handshake(Conn),
    Fanout(u64),
    Ping(u64),
    Call(u64),
}

/// A `desk.call` in flight: whose, for which request, and its timer.
struct Waiter {
    desk: Conn,
    cli: Option<(Conn, u64)>,
    request_id: RequestId,
    timer: Key,
}

/// A `desk.seen` fan-out in flight.
struct Fanout {
    cli: Conn,
    cli_id: u64,
    call: Call,
    asked: Vec<Conn>,
    answers: Vec<(Conn, Option<Held>)>,
    /// On the relay's clock (§3.6's), whose ms the deadline is spent in.
    started: u64,
    timer: Option<Key>,
}

struct State {
    router: Router,
    peers: HashMap<Conn, Peer>,
    next_conn: Conn,
    next_id: u64,
    calls: HashMap<u64, Waiter>,
    fanouts: HashMap<u64, Fanout>,
    /// A `desk.seen` frame's id → whose answer it waits for, and for what.
    asks: HashMap<u64, Ask>,
    timers: BTreeMap<Key, Timer>,
    /// The log's next expiry as the timer last saw it, which it waits for.
    alarm: Option<u64>,
}

#[derive(Clone, Copy)]
enum Ask {
    Seen { fid: u64, desk: Conn },
    Ping { old: Conn, timer: Key },
}

struct Shared {
    cfg: Cfg,
    boot: RelayBoot,
    state: Mutex<State>,
    wake: Condvar,
    pending: AtomicUsize,
    stop: AtomicBool,
    #[cfg(test)]
    wakes: AtomicUsize,
}

impl Shared {
    fn lock(&self) -> Locked<'_> {
        Locked { s: self, st: self.state.lock().expect("state") }
    }
}

/// The state, held. Letting it go keeps the timer on the log: whatever
/// moved the log's next expiry (a route pinned, recovered, refused at its
/// desk or never forwarded), the timer is woken to wait for the new one.
/// Only the timer itself holds the state without this.
struct Locked<'a> {
    s: &'a Shared,
    st: MutexGuard<'a, State>,
}

impl std::ops::Deref for Locked<'_> {
    type Target = State;
    fn deref(&self) -> &State {
        &self.st
    }
}

impl std::ops::DerefMut for Locked<'_> {
    fn deref_mut(&mut self) -> &mut State {
        &mut self.st
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        if self.st.router.next_expiry() != self.st.alarm {
            self.s.wake.notify_all();
        }
    }
}

/// A lane being served.
pub struct Lane {
    #[cfg_attr(not(test), allow(dead_code))]
    pub path: PathBuf,
    placed: Placed,
    shared: Arc<Shared>,
    accept: Option<std::thread::JoinHandle<()>>,
    timer: Option<std::thread::JoinHandle<()>>,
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
            timers: BTreeMap::new(),
            alarm: None,
        }),
        wake: Condvar::new(),
        pending: AtomicUsize::new(0),
        stop: AtomicBool::new(false),
        #[cfg(test)]
        wakes: AtomicUsize::new(0),
    });
    let (waker, far) = UnixStream::pair().map_err(|e| Dormant(format!("{e}: no waker")))?;
    let s = shared.clone();
    let timer = std::thread::Builder::new()
        .name("control-timer".into())
        .spawn(move || timer_loop(&s))
        .map_err(|e| Dormant(format!("{e}: no thread")))?;
    let s = shared.clone();
    let accept = match std::thread::Builder::new().name("control-lane".into()).spawn(move || accept_loop(&s, listener, far)) {
        Ok(t) => t,
        Err(e) => {
            shared.stop.store(true, Ordering::SeqCst);
            shared.wake.notify_all();
            let _ = timer.join();
            return Err(Dormant(format!("{e}: no thread")));
        }
    };
    Ok(Lane { path: sock_path, placed, shared, accept: Some(accept), timer: Some(timer), waker })
}

impl Lane {
    /// Stop: every connection closed, the path removed if still ours.
    pub fn stop(mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        let _ = (&self.waker).write_all(&[1]);
        if let Some(t) = self.accept.take() {
            let _ = t.join();
        }
        {
            let _st = self.shared.lock();
            self.shared.wake.notify_all();
        }
        if let Some(t) = self.timer.take() {
            let _ = t.join();
        }
        self.placed.remove();
    }

    /// The relay's boot, for a test.
    #[cfg(test)]
    pub fn boot(&self) -> RelayBoot {
        self.shared.boot
    }

    /// Wake the timer, as a test's clock moved.
    #[cfg(test)]
    pub fn poke(&self) {
        let _st = self.shared.lock();
        self.shared.wake.notify_all();
    }

    /// What the relay retains now, for a test: routes, waiters, fan-outs,
    /// asks, timer entries, peers, and the bytes queued relay-wide. Read
    /// as the timer would never know: nothing is woken.
    #[cfg(test)]
    pub fn retained(&self) -> [usize; 7] {
        let st = self.shared.state.lock().expect("state");
        [
            st.router.routes(),
            st.calls.len(),
            st.fanouts.len(),
            st.asks.len(),
            st.timers.len(),
            st.peers.len(),
            self.shared.pending.load(Ordering::SeqCst),
        ]
    }

    /// How often the timer thread has woken, for a test.
    #[cfg(test)]
    pub fn wakes(&self) -> usize {
        self.shared.wakes.load(Ordering::SeqCst)
    }
}

/// A number no call, question, ping or fan-out has had.
fn fresh(st: &mut State) -> u64 {
    let id = st.next_id;
    st.next_id += 1;
    id
}

/// Add a timer entry; the timer thread is woken to see it.
fn arm(s: &Shared, st: &mut State, after: Duration, t: Timer) -> Key {
    let key = (Instant::now() + after, t);
    st.timers.insert(key, t);
    s.wake.notify_all();
    key
}

fn disarm(st: &mut State, key: Option<Key>) {
    if let Some(k) = key {
        st.timers.remove(&k);
    }
}

/// The one timer thread: it fires what is due, expires the log, and sleeps
/// until the next of either, or until woken: by a timer armed, or by the
/// log's next expiry moving (see [`Locked`]). An empty one sleeps.
fn timer_loop(s: &Arc<Shared>) {
    let mut st = s.state.lock().expect("state");
    loop {
        if s.stop.load(Ordering::SeqCst) {
            return;
        }
        #[cfg(test)]
        s.wakes.fetch_add(1, Ordering::SeqCst);
        let now = Instant::now();
        while let Some((&key, &t)) = st.timers.first_key_value() {
            if key.0 > now {
                break;
            }
            st.timers.remove(&key);
            fire(s, &mut st, t);
        }
        let clock = (s.cfg.clock)();
        st.router.expire(clock);
        st.alarm = st.router.next_expiry();
        let route = st.alarm.map(|ms| Duration::from_millis(ms.saturating_sub(clock.ms)));
        let timer = st.timers.first_key_value().map(|(k, _)| k.0.saturating_duration_since(Instant::now()));
        st = match route.into_iter().chain(timer).min() {
            None => s.wake.wait(st).expect("state"),
            Some(d) => s.wake.wait_timeout(st, d).expect("state").0,
        };
    }
}

fn fire(s: &Arc<Shared>, st: &mut State, t: Timer) {
    match t {
        Timer::Handshake(conn) => {
            if let Some(p) = st.peers.get_mut(&conn) {
                p.handshake = None;
                if !p.ready {
                    let _ = p.stream.shutdown(std::net::Shutdown::Both);
                }
            }
        }
        Timer::Fanout(fid) => {
            if let Some(f) = st.fanouts.get_mut(&fid) {
                f.timer = None;
            }
            settle(s, st, fid);
        }
        Timer::Ping(id) => {
            if let Some(Ask::Ping { old, .. }) = st.asks.remove(&id)
                && let Some(p) = st.peers.get(&old)
            {
                let _ = p.stream.shutdown(std::net::Shutdown::Both);
            }
        }
        Timer::Call(id) => {
            let Some(w) = st.calls.remove(&id) else { return };
            if let Some((cli, cli_id)) = w.cli {
                let _ = send(
                    s,
                    st,
                    w.desk,
                    frame::notification(Method::DeskCancel, &DeskCancel { request_id: w.request_id.clone(), call: id }),
                );
                let f = Failure::new(
                    Fault::plain(Code::Timeout),
                    "the desk didn't answer within this call's deadline; read state and log there, then resend the same id",
                );
                fail(s, st, cli, Some(cli_id), &f);
            }
        }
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
        let conns = s.lock().peers.len();
        if conns >= s.cfg.limits.cli_conns + s.cfg.limits.desk_conns {
            let f = Failure::new(Fault::plain(Code::Overloaded), "too many connections; closed");
            let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
            let _ = (&stream).write_all(frame::refusal(&Refused { id: None, fault: f.fault, message: f.message }).as_bytes());
            continue;
        }
        open(s, stream, peer.pid);
    }
    let peers: Vec<UnixStream> = s.lock().peers.values().filter_map(|p| p.stream.try_clone().ok()).collect();
    for p in peers {
        let _ = p.shutdown(std::net::Shutdown::Both);
    }
}

/// A connection: its peer entry, its handshake's deadline, its writer and
/// its reader. A thread that can't be had closes it.
fn open(s: &Arc<Shared>, stream: UnixStream, pid: Option<u32>) {
    let (tx, rx) = mpsc::channel::<String>();
    let q = Arc::new(Out { pending: AtomicUsize::new(0), lock: Mutex::new(()), drained: Condvar::new() });
    let (Ok(w), Ok(keep)) = (stream.try_clone(), stream.try_clone()) else { return };
    let conn = {
        let mut st = s.lock();
        let conn = st.next_conn;
        st.next_conn += 1;
        let hs = arm(s, &mut st, s.cfg.limits.hello, Timer::Handshake(conn));
        st.peers.insert(conn, Peer { role: None, ready: false, handshake: Some(hs), out: tx, q: q.clone(), stream: keep, pid });
        conn
    };
    let s2 = s.clone();
    let q2 = q.clone();
    let writer = std::thread::Builder::new().name("control-write".into()).spawn(move || write_loop(&s2, w, rx, &q2));
    if writer.is_err() {
        let _ = stream.shutdown(std::net::Shutdown::Both);
        closed(s, conn);
        return;
    }
    let s3 = s.clone();
    let reader = std::thread::Builder::new().name("control-read".into()).spawn(move || {
        read_loop(&s3, conn, stream, &q);
        closed(&s3, conn);
    });
    if reader.is_err() {
        closed(s, conn);
    }
}

fn write_loop(s: &Shared, mut w: UnixStream, rx: Receiver<String>, q: &Out) {
    let _ = w.set_write_timeout(Some(s.cfg.limits.not_reading));
    let mut ok = true;
    for line in rx {
        ok = ok && w.write_all(line.as_bytes()).is_ok();
        q.pending.fetch_sub(line.len(), Ordering::SeqCst);
        s.pending.fetch_sub(line.len(), Ordering::SeqCst);
        {
            let _g = q.lock.lock().expect("out");
            q.drained.notify_all();
        }
        if !ok {
            let _ = w.shutdown(std::net::Shutdown::Both);
        }
    }
    // The peer is gone from the table: what was queued is written, then
    // the connection ends.
    let _ = w.shutdown(std::net::Shutdown::Both);
}

/// A peer no thread serves, its writer's end and its far end, for a test.
#[cfg(test)]
fn fake_peer(role: Role) -> (Peer, Receiver<String>, UnixStream) {
    let (tx, rx) = mpsc::channel::<String>();
    let (a, b) = UnixStream::pair().expect("a pair");
    let q = Arc::new(Out { pending: AtomicUsize::new(0), lock: Mutex::new(()), drained: Condvar::new() });
    (Peer { role: Some(role), ready: true, handshake: None, out: tx, q, stream: a, pid: None }, rx, b)
}

/// The bytes queued for a peer, for a test.
#[cfg(test)]
fn queued(p: &Peer) -> usize {
    p.q.pending.load(Ordering::SeqCst)
}

/// Queue a line for `conn` if it fits its connection's bound and the
/// relay's: whether it was queued. Every line the relay sends comes here.
fn send(s: &Shared, st: &State, conn: Conn, line: String) -> bool {
    let Some(p) = st.peers.get(&conn) else { return false };
    let bound = if p.role == Some(Role::Desk) { s.cfg.limits.pending_desk } else { s.cfg.limits.pending_cli };
    let n = line.len();
    // Only writers take bytes off, and only under the state lock are they
    // put on: what is read here can only fall before the add.
    if p.q.pending.load(Ordering::SeqCst) + n > bound || s.pending.load(Ordering::SeqCst) + n > s.cfg.limits.pending_relay {
        return false;
    }
    p.q.pending.fetch_add(n, Ordering::SeqCst);
    s.pending.fetch_add(n, Ordering::SeqCst);
    if p.out.send(line).is_err() {
        p.q.pending.fetch_sub(n, Ordering::SeqCst);
        s.pending.fetch_sub(n, Ordering::SeqCst);
        return false;
    }
    true
}

/// Queue a line `conn` must have, or close it: a peer that can't be told
/// can't be left believing otherwise.
fn tell(s: &Shared, st: &State, conn: Conn, line: String) {
    if !send(s, st, conn, line)
        && let Some(p) = st.peers.get(&conn)
    {
        let _ = p.stream.shutdown(std::net::Shutdown::Both);
    }
}

fn fail(s: &Shared, st: &State, conn: Conn, id: Option<u64>, f: &Failure) {
    let line = match id {
        Some(id) => frame::reply(id, Err::<&Value, _>(f)),
        None => frame::refusal(&Refused { id: None, fault: f.fault, message: f.message.clone() }),
    };
    tell(s, st, conn, line);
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

/// A CLI with more than half its bound unread isn't read (§5.3).
fn backs_off(pending: usize, limits: &Limits) -> bool {
    pending > limits.pending_cli / 2
}

fn read_loop(s: &Arc<Shared>, conn: Conn, stream: UnixStream, q: &Out) {
    let limits = s.cfg.limits;
    let mut r = BufReader::with_capacity(64 * 1024, stream);
    let mut buf = Vec::new();
    let mut role: Option<Role> = None;
    loop {
        if s.stop.load(Ordering::SeqCst) {
            return;
        }
        if role == Some(Role::Cli) {
            // Backpressure: a CLI that isn't reading its answers isn't read.
            let g = q.lock.lock().expect("out");
            let _g = q
                .drained
                .wait_timeout_while(g, limits.not_reading, |_| {
                    backs_off(q.pending.load(Ordering::SeqCst), &limits) && !s.stop.load(Ordering::SeqCst)
                })
                .expect("out");
        }
        match next_line(&mut r, &mut buf) {
            Ok(()) => {}
            Err(true) => {
                let st = s.lock();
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
                let st = s.lock();
                tell(s, &st, conn, frame::refusal(&refused));
                if role.is_none() || refused.fault.code() == Code::UnknownMethod {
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
    let st = s.lock();
    fail(s, &st, conn, id, &Failure::new(Fault::plain(Code::UnknownMethod), format!("{m} isn't for this connection")));
}

/// The handshake is through: its deadline goes.
fn through(st: &mut State, conn: Conn) {
    if let Some(p) = st.peers.get_mut(&conn) {
        p.ready = true;
        let k = p.handshake.take();
        disarm(st, k);
    }
}

/// The first frame: `hello`, or close. Its answer names the relay and the
/// proven daemon.
fn hello(s: &Shared, conn: Conn, f: Frame) -> Option<Role> {
    let first = match &f {
        Frame::Request { id, .. } | Frame::Reply { id, .. } => Some(*id),
        Frame::Notification { .. } => None,
    };
    let Frame::Request { id, method: Method::Hello, params } = f else {
        let st = s.lock();
        fail(s, &st, conn, first, &Failure::new(Fault::plain(Code::UnknownMethod), "the first frame is hello"));
        return None;
    };
    let mut st = s.lock();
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
    match h.role {
        Role::Desk => st.router.desk_open(conn),
        Role::Cli => through(&mut st, conn),
    }
    let w = Welcome { relay_boot: s.boot, features: vec![], daemon: s.cfg.daemon.clone() };
    tell(s, &st, conn, frame::reply(id, Ok(&w)));
    Some(h.role)
}

/// The request id first (§3.6), before anything else in the params: one
/// that isn't an id, or is from the future, is `bad_request`; one expired
/// or from another boot is `unknown_outcome: expired`.
fn id_of(params: &serde_json::Map<String, Value>, now: Clock) -> Result<(), Failure> {
    let bad = |m: &str| Failure::new(Fault::plain(Code::BadRequest), m);
    let id = match params.get("request_id") {
        Some(Value::String(t)) => RequestId::parse(t).map_err(|_| bad("not a request id; mint one with synaps-desk request-id"))?,
        Some(_) => return Err(bad("a request id is a string; mint one with synaps-desk request-id")),
        None => return Err(bad("a call needs its request_id; mint one with synaps-desk request-id")),
    };
    id.check(now).map_err(|f| {
        let m = if f.code() == Code::BadRequest {
            "not a request id from this host's clock; mint one with synaps-desk request-id"
        } else {
            "this id is past its 15 minutes, or from another boot; read state and log, and mint a new one"
        };
        Failure::new(f, m)
    })
}

/// Whether the call's `desk.call`, at its largest (any window, grant, id
/// and pid), fits a frame: checked before it is routed.
fn fits(call: &Call) -> bool {
    let window = WindowId::new(u64::MAX).expect("nonzero");
    let dc = DeskCall::of(call, window, GrantId::mint([0xff; 8]), call.deadline_ms, Some(u32::MAX));
    frame::request(u64::MAX, Method::DeskCall, &dc).len() <= spec::FRAME_MAX
}

fn cli_frame(s: &Arc<Shared>, conn: Conn, f: Frame) -> bool {
    let (id, method, params) = match f {
        Frame::Request { id, method, params } => (id, method, params),
        Frame::Notification { method, .. } => {
            unknown(s, conn, None, method);
            return false;
        }
        Frame::Reply { id, .. } => {
            let st = s.lock();
            fail(s, &st, conn, Some(id), &Failure::new(Fault::plain(Code::UnknownMethod), "a CLI sends no replies"));
            return false;
        }
    };
    if !Role::Cli.may_send(method) {
        unknown(s, conn, Some(id), method);
        return false;
    }
    let mut st = s.lock();
    match method {
        Method::Info => match frame::params::<frame::Info>(&params) {
            Ok(_) => {
                let d = st.router.info();
                tell(s, &st, conn, frame::reply(id, Ok(&d)));
            }
            Err(e) => fail(s, &st, conn, Some(id), &Failure::new(Fault::plain(Code::BadParams), e.to_string())),
        },
        Method::Watch => fail(s, &st, conn, Some(id), &frame::not_yet(Method::Watch)),
        _ => {
            if let Err(f) = id_of(&params, (s.cfg.clock)()) {
                fail(s, &st, conn, Some(id), &f);
                return true;
            }
            let call: Call = match frame::params(&params) {
                Ok(c) => c,
                Err(e) => {
                    fail(s, &st, conn, Some(id), &Failure::new(Fault::plain(Code::BadParams), e.to_string()));
                    return true;
                }
            };
            if !fits(&call) {
                let f = Failure::new(
                    Fault::plain(Code::TooLarge),
                    format!("this call, forwarded to a desk, would pass {} bytes", spec::FRAME_MAX),
                );
                fail(s, &st, conn, Some(id), &f);
                return true;
            }
            let mine = st.calls.values().filter(|w| w.cli.is_some_and(|(c, _)| c == conn)).count()
                + st.fanouts.values().filter(|f| f.cli == conn).count();
            let all = st.calls.len() + st.fanouts.len();
            let limits = &s.cfg.limits;
            if mine >= limits.in_flight || all >= limits.waiters || s.pending.load(Ordering::SeqCst) >= limits.pending_relay {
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
            let fid = fresh(st);
            let mut fan = Fanout {
                cli,
                cli_id,
                call: call.clone(),
                asked: asked.clone(),
                answers: Vec::new(),
                started: (s.cfg.clock)().ms,
                timer: None,
            };
            for d in &asked {
                let id = fresh(st);
                if send(s, st, *d, frame::request(id, Method::DeskSeen, &DeskSeen { request_id: call.request_id.clone() })) {
                    st.asks.insert(id, Ask::Seen { fid, desk: *d });
                } else {
                    // It can't be asked: not here.
                    fan.answers.push((*d, None));
                }
            }
            let done = fan.answers.len() >= fan.asked.len();
            st.fanouts.insert(fid, fan);
            if done {
                settle(s, st, fid);
                return;
            }
            let timer = arm(s, st, s.cfg.limits.seen, Timer::Fanout(fid));
            if let Some(f) = st.fanouts.get_mut(&fid) {
                f.timer = Some(timer);
            }
        }
    }
}

/// Hand a routed call to its desk: the `desk.call` queued first, then
/// `routed`, then its waiter; a desk that can't take it refuses it.
#[allow(clippy::too_many_arguments)]
fn forward(s: &Shared, st: &mut State, cli: Conn, cli_id: u64, call: &Call, desk: Conn, route: Route, deadline_ms: u64) {
    let id = fresh(st);
    let pid = st.peers.get(&cli).and_then(|p| p.pid);
    let dc = DeskCall::of(call, route.window, route.grant, deadline_ms, pid);
    if !send(s, st, desk, frame::request(id, Method::DeskCall, &dc)) {
        let f = Failure::new(Fault::plain(Code::Overloaded), "the desk can't take another call now; resend the same id");
        fail(s, st, cli, Some(cli_id), &f);
        return;
    }
    tell(s, st, cli, frame::notification(Method::Routed, &Routed { request_id: call.request_id.clone(), desk: route.desk }));
    let timer = arm(s, st, Duration::from_millis(deadline_ms) + s.cfg.limits.grace, Timer::Call(id));
    st.calls.insert(id, Waiter { desk, cli: Some((cli, cli_id)), request_id: call.request_id.clone(), timer });
}

/// A fan-out's answers are in, or its time is up: the router decides. A
/// lookup that took the call's whole deadline forwards nothing.
fn settle(s: &Shared, st: &mut State, fid: u64) {
    st.asks.retain(|_, a| !matches!(a, Ask::Seen { fid: f, .. } if *f == fid));
    let Some(fan) = st.fanouts.remove(&fid) else { return };
    disarm(st, fan.timer);
    let now = (s.cfg.clock)();
    let go = st.router.seen(&fan.call, &fan.answers, now);
    let spent = now.ms.saturating_sub(fan.started);
    match go {
        Go::Desk { conn, route } => match fan.call.deadline_ms.checked_sub(spent).filter(|left| *left > 0) {
            Some(left) => forward(s, st, fan.cli, fan.cli_id, &fan.call, conn, route, left),
            None => {
                let f = Failure::new(
                    Fault::plain(Code::Timeout),
                    "finding the desk that holds this id took the call's whole deadline; resend the same id",
                );
                fail(s, st, fan.cli, Some(fan.cli_id), &f);
            }
        },
        Go::Refuse(f) => fail(s, st, fan.cli, Some(fan.cli_id), &f),
        Go::Seen(_) => fail(s, st, fan.cli, Some(fan.cli_id), &Failure::new(Fault::plain(Code::Internal), "asked twice")),
    }
}

fn desk_frame(s: &Arc<Shared>, conn: Conn, f: Frame) -> bool {
    let mut st = s.lock();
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
                    tell(s, &st, conn, frame::reply(id, Ok(&json!({}))));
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
            // A summary taken is a desk's first or later one: it's ready.
            if ok.is_ok() {
                through(&mut st, conn);
            }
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
            // A call's answer, from the desk it was sent to.
            if st.calls.get(&id).is_some_and(|w| w.desk == conn) {
                let w = st.calls.remove(&id).expect("there");
                disarm(&mut st, Some(w.timer));
                if let Some((cli, cli_id)) = w.cli {
                    let line = match &outcome {
                        Ok(r) => frame::reply(cli_id, Ok(r)),
                        Err(f) => frame::reply(cli_id, Err::<&Value, _>(f)),
                    };
                    tell(s, &st, cli, line);
                }
                return true;
            }
            // A question's answer, from the desk it was put to; anyone
            // else's is dropped, and the question stays.
            let held = |o: &Result<Value, Failure>| -> Option<Seen> { frame::params::<Seen>(o.as_ref().ok()?.as_object()?).ok() };
            match st.asks.get(&id).copied() {
                Some(Ask::Seen { fid, desk }) if desk == conn => {
                    st.asks.remove(&id);
                    let state = held(&outcome).and_then(|seen| seen.state);
                    let done = match st.fanouts.get_mut(&fid) {
                        Some(fan) => {
                            if !fan.answers.iter().any(|(c, _)| *c == conn) {
                                fan.answers.push((conn, state));
                            }
                            fan.answers.len() >= fan.asked.len()
                        }
                        None => false,
                    };
                    if done {
                        settle(s, &mut st, fid);
                    }
                }
                Some(Ask::Ping { old, timer }) if old == conn && held(&outcome).is_some() => {
                    st.asks.remove(&id);
                    disarm(&mut st, Some(timer));
                }
                _ => {}
            }
            true
        }
    }
}

/// §2.1's ping of a desk whose instance a new hello reused.
fn ping(s: &Arc<Shared>, st: &mut State, old: Conn) {
    if st.asks.values().any(|a| matches!(a, Ask::Ping { old: o, .. } if *o == old)) {
        return;
    }
    let id = fresh(st);
    let mut r = [0u8; 16];
    sys::random(&mut r);
    let probe = RequestId::mint((s.cfg.clock)(), r);
    // Not queued (its queue is full): unanswered, like silence.
    let _ = send(s, st, old, frame::request(id, Method::DeskSeen, &DeskSeen { request_id: probe }));
    let timer = arm(s, st, s.cfg.limits.ping, Timer::Ping(id));
    st.asks.insert(id, Ask::Ping { old, timer });
}

/// A connection ended: its calls withdrawn or answered, its questions and
/// timers gone, its desk gone.
fn closed(s: &Shared, conn: Conn) {
    let mut st = s.lock();
    // Its sender dropped with it: the writer ends once its queue is out.
    let Some(p) = st.peers.remove(&conn) else { return };
    let _ = p.stream.shutdown(std::net::Shutdown::Read);
    disarm(&mut st, p.handshake);
    if p.role == Some(Role::Desk) {
        st.router.desk_closed(conn);
        let gone: Vec<u64> = st.calls.iter().filter(|(_, w)| w.desk == conn).map(|(id, _)| *id).collect();
        for id in gone {
            let w = st.calls.remove(&id).expect("listed");
            disarm(&mut st, Some(w.timer));
            if let Some((cli, cli_id)) = w.cli {
                let f = Failure::new(
                    Fault::with(Code::UnknownOutcome, Why::DeskGone),
                    "the desk left with this call in flight; read state and log there, or resend the same id",
                );
                fail(s, &st, cli, Some(cli_id), &f);
            }
        }
        // Its pings, and the questions put to it: a desk that leaves
        // before it answers a fan-out is "not here".
        let pings: Vec<(u64, Key)> = st
            .asks
            .iter()
            .filter_map(|(id, a)| match a {
                Ask::Ping { old, timer } if *old == conn => Some((*id, *timer)),
                _ => None,
            })
            .collect();
        for (id, timer) in pings {
            st.asks.remove(&id);
            disarm(&mut st, Some(timer));
        }
        st.asks.retain(|_, a| !matches!(a, Ask::Seen { desk, .. } if *desk == conn));
        let fans: Vec<u64> = st
            .fanouts
            .iter()
            .filter(|(_, f)| f.asked.contains(&conn) && !f.answers.iter().any(|(c, _)| *c == conn))
            .map(|(id, _)| *id)
            .collect();
        for fid in fans {
            let done = st.fanouts.get_mut(&fid).map(|f| {
                f.answers.push((conn, None));
                f.answers.len() >= f.asked.len()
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
            // Best effort: the waiter goes at its deadline either way.
            let _ = send(s, &st, desk, frame::notification(Method::DeskCancel, &DeskCancel { request_id: rid, call: id }));
        }
        let fans: Vec<u64> = st.fanouts.iter().filter(|(_, f)| f.cli == conn).map(|(id, _)| *id).collect();
        for fid in fans {
            let fan = st.fanouts.remove(&fid).expect("listed");
            disarm(&mut st, fan.timer);
            st.asks.retain(|_, a| !matches!(a, Ask::Seen { fid: f, .. } if *f == fid));
        }
    }
}

#[cfg(test)]
mod tests;
