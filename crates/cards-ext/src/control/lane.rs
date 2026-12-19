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
#![allow(unused, clippy::all)]
// Red: every body is `todo!()` until the next commit.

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
    pub cli_conns: usize,
    pub desk_conns: usize,
    pub in_flight: usize,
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
    cli_conns: spec::CLI_CONNS_MAX,
    desk_conns: spec::DESK_CONNS_MAX,
    in_flight: spec::IN_FLIGHT_MAX,
    pending_cli: spec::PENDING_CLI_MAX,
    pending_desk: spec::PENDING_DESK_MAX,
    pending_relay: spec::PENDING_RELAY_MAX,
};

/// The socket's path for a profile's daemon.
pub fn path(run: &Path, profile: Option<&str>) -> PathBuf {
    todo!()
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
        todo!()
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
    todo!()
}

impl Lane {
    /// Stop: every connection closed, the path removed if still ours.
    pub fn stop(mut self) {
        todo!()
    }

    /// The relay's boot, for a test.
    #[cfg(test)]
    pub fn boot(&self) -> RelayBoot {
        todo!()
    }
}

fn poll2(a: i32, b: i32) -> (bool, bool) {
    todo!()
}

fn accept_loop(s: &Arc<Shared>, listener: UnixListener, far: UnixStream) {
    todo!()
}

/// A connection: its peer entry, its writer and its reader.
fn open(s: &Arc<Shared>, stream: UnixStream, pid: Option<u32>) {
    todo!()
}

fn write_loop(s: &Shared, mut w: UnixStream, rx: Receiver<String>, pending: &AtomicUsize) {
    todo!()
}

/// Queue a line for `conn`; past its bound, the connection is closed.
fn send(s: &Shared, st: &State, conn: Conn, line: String) {
    todo!()
}

fn fail(s: &Shared, st: &State, conn: Conn, id: Option<u64>, f: &Failure) {
    todo!()
}

/// Lines of at most [`spec::FRAME_MAX`] with the newline; a longer one is
/// `Err(true)`, a read that ends or fails `Err(false)`.
fn next_line(r: &mut BufReader<UnixStream>, buf: &mut Vec<u8>) -> Result<(), bool> {
    todo!()
}

fn read_loop(s: &Arc<Shared>, conn: Conn, stream: UnixStream) {
    todo!()
}

fn unknown(s: &Shared, conn: Conn, id: Option<u64>, m: Method) {
    todo!()
}

/// The first frame: `hello`, or close. Its answer names the relay and the
/// proven daemon.
fn hello(s: &Shared, conn: Conn, f: Frame) -> Option<Role> {
    todo!()
}

fn cli_frame(s: &Arc<Shared>, conn: Conn, f: Frame) -> bool {
    todo!()
}

/// Carry out what the router said for one call.
fn dispatch(s: &Arc<Shared>, st: &mut State, cli: Conn, cli_id: u64, call: Call, go: Go) {
    todo!()
}

#[allow(clippy::too_many_arguments)]
fn forward(s: &Shared, st: &mut State, cli: Conn, cli_id: u64, call: &Call, desk: Conn, route: Route, deadline_ms: u64) {
    todo!()
}

/// A fan-out's answers are in, or its time is up: the router decides.
fn settle(s: &Shared, st: &mut State, fid: u64) {
    todo!()
}

fn desk_frame(s: &Arc<Shared>, conn: Conn, f: Frame) -> bool {
    todo!()
}

/// §2.1's ping of a desk whose instance a new hello reused.
fn ping(s: &Arc<Shared>, st: &mut State, old: Conn) {
    todo!()
}

/// A connection ended: its calls withdrawn or answered, its desk gone.
fn closed(s: &Shared, conn: Conn) {
    todo!()
}

#[cfg(test)]
mod tests;
