//! Check 3 (§1.3): **the parent proves it is the daemon of one
//! `daemon*.json` in `<base>/run/`.** A record that names the parent's pid
//! is a candidate, and nothing more, until the parent answers for it: on
//! the socket beside the record, a peer that is this user (and, where the
//! platform says, the parent's pid), and a `welcome` that says the parent's
//! pid, the candidate's profile, and the generation the record says when it
//! is read again after the welcome.
//!
//! One attempt takes at most [`ATTEMPT`] from connect to close. It sends one
//! `hello`, the handshake every client opens with, reads one frame, decoding
//! it as it arrives and keeping only `type`, `pid`, `profile`,
//! `generation` and `boot_id` (the session list is skipped, never held),
//! and closes: an open connection would keep an idle daemon up. Nothing
//! here opens a store: that is the caller's, once an attempt holds.

use std::fmt;
use std::io::{self, BufReader, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, Instant};

use serde::de::{self, Deserializer, IgnoredAny, MapAccess, Visitor};
use serde_json::Value;

use super::roots::NEED_DAEMON;
use super::sys;

/// The one daemon protocol this cards knows (`CLI:ae/session/wire.rs:58`).
pub const PROTOCOL: u32 = 3;
/// The daemon wire's own frame limit (`wire.rs:133`): a `welcome` past it
/// fails the attempt.
pub const FRAME_MAX: usize = 64 * 1024 * 1024;
/// One attempt, from connect to close: also how long the daemon waits for a
/// `hello` (`CLI:ae/daemon/conn.rs:23`).
pub const ATTEMPT: Duration = Duration::from_secs(2);
/// Candidates tried in one pass.
pub const CANDIDATES_MAX: usize = 8;
/// A registration record is small: a pid, a version, a profile, two paths.
const RECORD_MAX: usize = 64 * 1024;

/// What an attempt that held found: the parent, its profile and generation,
/// the boot id its welcome gave, and the record it answered for. With the
/// pid and the generation, the boot id is the daemon's lifetime, which the
/// control lane's `hello` gives and a desk's `desk.hello` must match
/// (`docs/control.md` §2.1). Empty from a daemon that gives none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proven {
    pub pid: u32,
    pub profile: Option<String>,
    pub generation: u64,
    pub boot_id: String,
    pub record: String,
}

/// Why an attempt didn't hold: the refusal a call is told (§1.3's table).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// No record names the parent's pid.
    NoCandidate { run: String },
    /// The run folder isn't this user's, or isn't private.
    RunNotPrivate { run: String, why: String },
    /// More than [`CANDIDATES_MAX`] records name the parent.
    TooMany { run: String, n: usize },
    /// A candidate at a protocol this cards doesn't know: not tried.
    Protocol(u32),
    /// Nothing answers on the candidate's socket.
    Dead { record: String, sock: String },
    /// It took the attempt's 2 s without a `welcome`.
    Slow { sock: String },
    /// A call waited its 2 s and no attempt has finished yet.
    Pending,
    /// Another process answers there.
    Other { sock: String, pid: u32, parent: u32 },
    /// It answers as another user.
    NotUser { sock: String, uid: u32 },
    /// It answers for another profile.
    WrongProfile { sock: String, answered: Option<String>, record: Option<String> },
    /// The record and the `welcome` disagree on the generation.
    Restarting { record: u64, answered: u64 },
    /// It answered with something that isn't a `welcome`.
    NotWelcome { sock: String, what: String },
    /// The record, or the parent, changed during the attempt.
    Moved { record: String },
    /// Two candidates held: a daemon serves one profile.
    Two { records: Vec<String> },
}

impl fmt::Display for Found {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{NEED_DAEMON}, and ")?;
        match self {
            Found::NoCandidate { run } => write!(f, "no record in {run} names this one"),
            Found::RunNotPrivate { run, why } => write!(f, "{run} isn't private ({why})"),
            Found::TooMany { run, n } => write!(f, "{n} records in {run} name this one, over {CANDIDATES_MAX}"),
            Found::Protocol(n) => write!(f, "this cards doesn't know daemon protocol {n}"),
            Found::Dead { record, sock } => {
                write!(f, "{record} names this process, but nothing answers on {sock}. That record is a dead daemon's")
            }
            Found::Slow { sock } => write!(f, "{sock} didn't answer with a welcome in {} s. Try again in a moment", ATTEMPT.as_secs()),
            Found::Pending => write!(f, "this one hasn't answered yet. Try again in a moment"),
            Found::Other { sock, pid, parent } => {
                write!(f, "{sock} answers as pid {pid}, which isn't this chat's daemon (pid {parent})")
            }
            Found::NotUser { sock, uid } => write!(f, "{sock} answers as another user (uid {uid})"),
            Found::WrongProfile { sock, answered, record } => {
                let p = |p: &Option<String>| p.as_deref().map_or_else(|| "the default profile".to_string(), |p| format!("profile {p}"));
                write!(f, "{sock} answers for {}, and its record says {}", p(answered), p(record))
            }
            Found::Restarting { record, answered } => {
                write!(f, "this one is restarting (its record says generation {record}, and it answers {answered}). Try again in a moment")
            }
            Found::NotWelcome { sock, what } => write!(f, "{sock} answered {what}, not a welcome"),
            Found::Moved { record } => write!(f, "{record} changed while it was checked. Try again in a moment"),
            Found::Two { records } => {
                write!(f, "{} all answer for this one, and a daemon serves one profile", records.join(", "))
            }
        }?;
        f.write_str(". Nothing was made")
    }
}

/// A registration record (`CLI:ae/daemon/registry.rs:16-31`), the fields
/// read of it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Record {
    pid: u32,
    protocol: u32,
    profile: Option<String>,
    generation: u64,
}

fn record(path: &Path) -> Option<Record> {
    let bytes = sys::read_max(path, RECORD_MAX).ok()?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    let pid = u32::try_from(v.get("pid")?.as_u64()?).ok()?;
    let protocol = u32::try_from(v.get("protocol_version")?.as_u64()?).ok()?;
    let profile = match v.get("profile") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => return None,
    };
    let generation = match v.get("generation") {
        None => 1,
        Some(g) => g.as_u64()?,
    };
    Some(Record { pid, protocol, profile, generation })
}

/// The registration's file stem for a profile (`CLI:ae/events/registry.rs:
/// 1226-1238`): `daemon`, or `daemon-<profile>` with every character that
/// isn't alphanumeric, `-` or `_` made `_`.
pub fn stem(profile: Option<&str>) -> String {
    match profile.map(|p| p.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect::<String>()) {
        Some(p) if !p.is_empty() => format!("daemon-{p}"),
        _ => "daemon".to_string(),
    }
}

/// The `hello` (§1.3): no name, no environment, nothing asked for. Its
/// bytes are pinned, keys in the daemon's order
/// (`fixtures/pages/daemon/hello.json`), whatever order a map keeps.
pub fn hello(instance: &str, version: &str) -> String {
    let q = |s: &str| serde_json::to_string(s).expect("a string");
    format!(
        "{{\"type\":\"hello\",\"protocol_version\":{PROTOCOL},\"client\":{{\"kind\":\"rpc\",\"instance\":{}}},\"cwd\":\"/\",\"client_version\":{}}}",
        q(instance),
        q(&format!("cards {version}"))
    )
}

/// A random v4 uuid, for `hello`'s `instance`.
pub fn uuid() -> String {
    let mut b = [0u8; 16];
    sys::random(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// One attempt: each candidate in `run` tried, and exactly one must hold.
/// `ppid` is read at the start and again at the end of each candidate.
pub fn attempt(run: &Path, shown_run: &str, ppid: &dyn Fn() -> u32, version: &str) -> Result<Proven, Found> {
    let parent = ppid();
    match std::fs::symlink_metadata(run) {
        Err(_) => return Err(Found::NoCandidate { run: shown_run.to_string() }),
        Ok(m) if !m.is_dir() => return Err(Found::RunNotPrivate { run: shown_run.to_string(), why: "not a folder".into() }),
        Ok(m) if m.uid() != sys::uid() => {
            return Err(Found::RunNotPrivate { run: shown_run.to_string(), why: format!("it is uid {}'s", m.uid()) });
        }
        Ok(m) if m.mode() & 0o077 != 0 => {
            return Err(Found::RunNotPrivate { run: shown_run.to_string(), why: format!("mode {:o}", m.mode() & 0o777) });
        }
        Ok(_) => {}
    }
    let mut names: Vec<String> = match std::fs::read_dir(run) {
        Ok(d) => d.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| is_record_name(n)).collect(),
        Err(_) => return Err(Found::NoCandidate { run: shown_run.to_string() }),
    };
    names.sort();
    let mut candidates = Vec::new();
    for name in names {
        let Some(r) = record(&run.join(&name)) else { continue };
        if r.pid == parent && format!("{}.json", stem(r.profile.as_deref())) == name {
            candidates.push((name, r));
        }
    }
    if candidates.len() > CANDIDATES_MAX {
        return Err(Found::TooMany { run: shown_run.to_string(), n: candidates.len() });
    }
    let mut held = Vec::new();
    let mut first = None;
    for (name, r) in candidates {
        let outcome =
            if r.protocol != PROTOCOL { Err(Found::Protocol(r.protocol)) } else { try_one(run, &name, &r, parent, ppid, version) };
        match outcome {
            Ok(p) => held.push(p),
            Err(f) => {
                first.get_or_insert(f);
            }
        }
    }
    match held.len() {
        1 => Ok(held.pop().expect("one")),
        0 => Err(first.unwrap_or(Found::NoCandidate { run: shown_run.to_string() })),
        _ => Err(Found::Two { records: held.into_iter().map(|p| p.record).collect() }),
    }
}

fn is_record_name(n: &str) -> bool {
    n == "daemon.json" || n.strip_prefix("daemon-").and_then(|r| r.strip_suffix(".json")).is_some_and(|p| !p.is_empty())
}

fn try_one(run: &Path, name: &str, r: &Record, parent: u32, ppid: &dyn Fn() -> u32, version: &str) -> Result<Proven, Found> {
    let start = Instant::now();
    let stem = name.strip_suffix(".json").expect("a record's name");
    let sock_name = format!("{stem}.sock");
    let dead = || Found::Dead { record: name.to_string(), sock: sock_name.clone() };
    let mut s = sys::connect(&run.join(&sock_name), ATTEMPT).map_err(|_| dead())?;
    let peer = sys::peer(&s).map_err(|_| dead())?;
    if peer.uid != sys::uid() {
        return Err(Found::NotUser { sock: sock_name, uid: peer.uid });
    }
    if let Some(pid) = peer.pid.filter(|p| *p != parent) {
        return Err(Found::Other { sock: sock_name, pid, parent });
    }
    // What is left of the attempt's 2 s; a socket's timeout can't be 0.
    let left = |start: Instant| ATTEMPT.saturating_sub(start.elapsed()).max(Duration::from_millis(1));
    let not_welcome = |what: String| Found::NotWelcome { sock: sock_name.clone(), what };
    let mut line = hello(&uuid(), version);
    line.push('\n');
    s.set_write_timeout(Some(left(start))).map_err(|_| dead())?;
    s.write_all(line.as_bytes()).map_err(|_| dead())?;
    let frame = read_welcome(&s, start + ATTEMPT, FRAME_MAX);
    drop(s);
    let w = match frame {
        Ok(w) => w,
        Err(Read::Over) => return Err(not_welcome(format!("a frame over {FRAME_MAX} bytes"))),
        Err(Read::Slow) => return Err(Found::Slow { sock: sock_name }),
        Err(Read::Closed) => return Err(dead()),
        Err(Read::Bad(e)) => return Err(not_welcome(format!("a frame that isn't one ({e})"))),
    };
    match w.ty.as_deref() {
        Some("welcome") => {}
        Some(t) => return Err(not_welcome(format!("\"{t}\""))),
        None => return Err(not_welcome("a frame with no type".into())),
    }
    let (Some(pid), Some(profile)) = (w.pid, w.profile) else {
        return Err(not_welcome("a welcome without its pid or profile".into()));
    };
    let generation = w.generation.unwrap_or(1);
    if pid != u64::from(parent) {
        return Err(Found::Other { sock: sock_name, pid: u32::try_from(pid).unwrap_or(u32::MAX), parent });
    }
    if profile != r.profile {
        return Err(Found::WrongProfile { sock: sock_name, answered: profile, record: r.profile.clone() });
    }
    let again = record(&run.join(name)).ok_or_else(|| Found::Moved { record: name.to_string() })?;
    if again.pid != r.pid || again.profile != r.profile {
        return Err(Found::Moved { record: name.to_string() });
    }
    if again.generation != generation {
        return Err(Found::Restarting { record: again.generation, answered: generation });
    }
    if ppid() != parent {
        return Err(Found::Moved { record: name.to_string() });
    }
    Ok(Proven { pid: parent, profile, generation, boot_id: w.boot_id.unwrap_or_default(), record: name.to_string() })
}

/// Why a frame wasn't read.
#[derive(Debug)]
enum Read {
    /// Past the frame limit.
    Over,
    /// Past the deadline.
    Slow,
    /// Closed, or failed, before a whole frame.
    Closed,
    Bad(serde_json::Error),
}

/// One frame read from `r` by `deadline`, at most `max` bytes, keeping only
/// the five fields; the rest skipped as it arrives.
fn read_welcome<R: Stream>(r: R, deadline: Instant, max: usize) -> Result<Lite, Read> {
    let mut reader = BufReader::with_capacity(64 * 1024, Bounded { r, deadline, max, read: 0 });
    let mut de = serde_json::Deserializer::from_reader(&mut reader);
    match Lite::deserialize(&mut de) {
        Ok(l) => Ok(l),
        Err(e) if e.is_io() => match e.io_error_kind() {
            Some(io::ErrorKind::FileTooLarge) => Err(Read::Over),
            Some(io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => Err(Read::Slow),
            _ => Err(Read::Closed),
        },
        Err(e) if e.is_eof() => Err(Read::Closed),
        Err(e) => Err(Read::Bad(e)),
    }
}

/// What a frame is read from: a socket, or a test's bytes.
trait Stream: io::Read {
    fn set_timeout(&mut self, left: Duration) -> io::Result<()>;
}

impl Stream for &std::os::unix::net::UnixStream {
    fn set_timeout(&mut self, left: Duration) -> io::Result<()> {
        self.set_read_timeout(Some(left))
    }
}

/// The stream, read by a deadline and within a frame limit.
struct Bounded<R> {
    r: R,
    deadline: Instant,
    max: usize,
    read: usize,
}

impl<R: Stream> io::Read for Bounded<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "no answer in time"));
        }
        if self.read > self.max {
            return Err(io::Error::new(io::ErrorKind::FileTooLarge, "over the frame limit"));
        }
        self.r.set_timeout(left)?;
        let n = self.r.read(buf)?;
        self.read += n;
        Ok(n)
    }
}

/// The five fields of a `welcome` read; every other value skipped as it
/// arrives (serde_json ignores a value without keeping it).
#[derive(Debug, Default)]
struct Lite {
    ty: Option<String>,
    pid: Option<u64>,
    profile: Option<Option<String>>,
    generation: Option<u64>,
    boot_id: Option<String>,
}

enum Key {
    Type,
    Pid,
    Profile,
    Generation,
    BootId,
    Other,
}

impl<'de> de::Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct K;
        impl Visitor<'_> for K {
            type Value = Key;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a key")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Key, E> {
                Ok(match v {
                    "type" => Key::Type,
                    "pid" => Key::Pid,
                    "profile" => Key::Profile,
                    "generation" => Key::Generation,
                    "boot_id" => Key::BootId,
                    _ => Key::Other,
                })
            }
        }
        d.deserialize_identifier(K)
    }
}

impl Lite {
    fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Lite, D::Error> {
        struct L;
        impl<'de> Visitor<'de> for L {
            type Value = Lite;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a daemon frame")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Lite, A::Error> {
                let mut l = Lite::default();
                while let Some(k) = m.next_key::<Key>()? {
                    match k {
                        Key::Type => l.ty = Some(m.next_value()?),
                        Key::Pid => l.pid = Some(m.next_value()?),
                        Key::Profile => l.profile = Some(m.next_value()?),
                        Key::Generation => l.generation = Some(m.next_value()?),
                        Key::BootId => l.boot_id = Some(m.next_value()?),
                        Key::Other => {
                            m.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(l)
            }
        }
        d.deserialize_map(L)
    }
}

#[cfg(test)]
mod tests;
