//! The pages lane (`docs/pages.md` §7.2): the socket this process serves
//! while it owns its profile's store, for the desk. R2a: the read-only
//! service and the user's trash, restore and purge. No file is read for a
//! page here and no act is taken (R5, R6).
//!
//! **Where:** `<base>/run/synaps-pages.sock`, or `synaps-pages-<profile>.sock`
//! for a profile's daemon: the default run folder, the only one `pages/1`
//! serves (§1.3).
//!
//! **When:** bound only once the parent is proven, this process holds the
//! store's lock and the check has run ([`super::open`]), and never before.
//! It stays while the process owns the store, and goes when the parent
//! does.
//!
//! **The socket's rules,** synaps-dash's one by one (its README's
//! "Startup" and "Stop"): the run folder must be a real folder of this
//! user's with no group or other bits; an instance serves only while it
//! holds `<socket>.lock`, opened with no link followed; a stale socket is
//! replaced only if the path still names it; another live listener, or
//! anything that isn't a socket, is left alone and this instance binds
//! nothing; on stop the path is removed only if it is still this
//! instance's. And the rule the dash's accept path doesn't have: each
//! peer's credentials are read on accept, and a peer that isn't this user
//! is closed before a byte is read from it.
//!
//! **Readings** (where the design leaves a choice):
//! - the socket is bound in a private folder (0700) made for it in the run
//!   folder, set to 0600 and then moved into place, rather than under a
//!   `umask` of 0177: a umask is the whole process's, and this one has
//!   other threads making files. It never exists with a wider mode where
//!   anyone else can reach it;
//! - a connection reads more only while fewer than 16 requests and
//!   256 KiB are read and not answered, as the dash; a reply is written
//!   before the next request is worked on, so a client that never reads
//!   its replies stops its own requests, and is closed after 30 s of no
//!   progress;
//! - a parked `pages.wait` answers when any byte arrives on its connection;
//! - `pages.watch`'s grants are checked for the page's incarnation
//!   (`gone`) and the source's `def` (`changed`); one that passes both gets
//!   no lease here, `why:"unsupported"`: this build has no file reader,
//!   and `info.sources` says so (empty);
//! - `saved` and `health` in a `pages.wait` are empty: nothing saves a
//!   form, and no source is read, before R5 and R6. A page's save count
//!   moving is a page entry;
//! - `pages.gone`'s `after` is the `next` it was given: `<at_ms>.<inc>` of
//!   the last row, so a row that goes between two pages moves nothing. A
//!   record being removed for good (`purging`) is no row, as a marker isn't;
//! - `pages.index` and `pages.gone` are paged by bytes as well as rows
//!   (Shady, #21 Round 1, P2-3): a folder's path is up to 4,096 bytes,
//!   which JSON can write in six times that, so 64 rows can be over 4 MiB.
//!   A reply holds the rows that keep it under 1 MiB, and `next` when rows
//!   are left; the index takes `after`, its rows in id order. A row at
//!   every cap is under 80 KiB, so each reply holds one;
//! - a write from the socket is admitted as the tool's (`page::admit`):
//!   under the owner's lock, the parent read again, then the check. The
//!   parent gone, it is `unavailable` and pages close for good;
//! - an index row of a damaged or unsupported page has its `id`, `inc`,
//!   `state` and, when its identity reads, its folder; the rest is null.
//!   `pages.get` of one is `unsupported` (a newer format) or `unavailable`
//!   (damaged);
//! - a wait's `in_ms` is the error's: `{"code":"overloaded","message",
//!   "in_ms"}`, for a purge, and for the user's trash at the cap of deleted
//!   pages with every place held (§1.10). Other store refusals of a trash
//!   or a restore are `not_allowed`, with the store's words; a write that
//!   couldn't be stored is `unavailable`;
//! - a purge of an incarnation that is neither live nor deleted answers
//!   `{removed:true}`: it is in the state asked for.

mod conn;
mod methods;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cards_spec::page::ids::{Boot, Inc};
use cards_spec::page::record::GoneState;
use cards_spec::page::{PAGES_MAX, PageId};
use serde_json::{Value, json};

use super::proof::Proven;
use super::store::{Fp, State, Store};
use super::{Own, Shared, sys};

/// The lane's protocol (§7.2): 1. New methods, optional params and result
/// fields keep it.
pub const PROTOCOL: u32 = 1;
pub const SERVICE: &str = "synaps-pages";

/// The changes a `pages.wait` can be answered from: a `since` older than
/// these answers `reset`. Also the most entries one reply carries.
pub const CHANGES_KEPT: usize = 256;
/// The longest a `pages.wait` parks.
pub const WAIT_MAX_MS: u64 = 30_000;
/// `pages.gone`'s page.
pub const GONE_PAGE_MAX: usize = 64;

/// The limits of §7.2, with the dash's meanings, in `info.limits`. A test
/// sets smaller ones.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// One request line, without its newline: past it, `too_large`.
    pub request: usize,
    /// One reply line: the methods' caps keep under it; past it,
    /// `too_large` with the request's id.
    pub reply: usize,
    /// Reading pauses at this many requests read and not answered...
    pub pause_requests: usize,
    /// ...or this many bytes.
    pub pause_bytes: usize,
    /// At most this many bytes read and not answered: a read past it is
    /// `overloaded`, and the connection closed.
    pub pending: usize,
    /// Connections at once: past it, `overloaded`, and closed.
    pub connections: usize,
    /// A connection holding work with no progress this long is closed.
    pub stall: Duration,
    /// One read's most.
    pub chunk: usize,
}

/// A request line's limit, which is also one read's most.
const REQUEST: usize = 64 * 1024;

pub const LIMITS: Limits = Limits {
    request: REQUEST,
    reply: 1024 * 1024,
    pause_requests: 16,
    pause_bytes: 256 * 1024,
    pending: 1024 * 1024,
    connections: 8,
    stall: Duration::from_secs(30),
    chunk: REQUEST,
};

impl Limits {
    fn json(&self) -> Value {
        json!({
            "max_request_bytes": self.request,
            "max_response_bytes": self.reply,
            "pause_requests": self.pause_requests,
            "pause_bytes": self.pause_bytes,
            "max_pending_bytes": self.pending,
            "max_connections": self.connections,
            "stall_ms": self.stall.as_millis() as u64,
            "wait_max_ms": WAIT_MAX_MS,
            "changes_kept": CHANGES_KEPT,
            "gone_page_max": GONE_PAGE_MAX,
            "pages_max": PAGES_MAX,
        })
    }
}

/// The socket's path for a profile's daemon, in the default run folder.
pub fn path(run: &Path, profile: Option<&str>) -> PathBuf {
    run.join(match profile {
        None => format!("{SERVICE}.sock"),
        Some(p) => format!("{SERVICE}-{p}.sock"),
    })
}

fn lock_path(sock: &Path) -> PathBuf {
    let mut s = sock.as_os_str().to_owned();
    s.push(".lock");
    PathBuf::from(s)
}

// ── What a change is, counted ─────────────────────────────────────────────

/// One change the owner made or found (§7.2's `seq`). An `inc` is null
/// for a row that has none (§1.4), and a `rev` for a row that isn't live.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// A row that came or differs: a page written, restored, or found
    /// changed, or read again after a refusal: `{id, inc, rev}`.
    Page { id: PageId, inc: Option<Inc>, rev: Option<u32> },
    /// A row that left, the incarnation a row had before another took its
    /// `id`, and a deletion record that came, differs, stopped being a row
    /// or went: `{id, inc, gone:true}`.
    Gone { id: PageId, inc: Option<Inc> },
}

impl Change {
    fn json(&self) -> Value {
        match self {
            Change::Page { id, inc, rev } => json!({ "id": id, "inc": inc, "rev": rev }),
            Change::Gone { id, inc } => json!({ "id": id, "inc": inc, "gone": true }),
        }
    }
}

/// An index row as the feed holds it (§7.2; R2a.1b): by every field
/// `pages.index` serves, by its fingerprint, and by the marks a check has
/// cleared (§1.4), which nothing serves. So any difference in what the
/// index or a read of the page would answer is an entry, and so is the end
/// of a refusal.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    inc: Option<Inc>,
    rev: Option<u32>,
    row: Value,
    fp: Option<Fp>,
    cleared: u64,
}

/// A deletion record, or a marker, as the lists answer it (§7.2; R2a.1a):
/// its deleted row by every field `pages.gone` serves, or none when it
/// isn't one (`purging`, a marker); and whether it is one of the index's
/// `gone_n`. So a record that came, went, changed a field, stopped being a
/// row or stopped being counted differs here.
#[derive(Clone, Debug, PartialEq)]
struct Kept {
    id: PageId,
    row: Option<Value>,
    counted: bool,
}

/// The owner's changes since its start: `boot`, `seq`, the last
/// [`CHANGES_KEPT`], and what the store looked like when last counted.
/// Kept with the store, under the one lock both lanes write by.
pub struct Feed {
    pub boot: Boot,
    pub seq: u64,
    changes: VecDeque<(u64, Change)>,
    /// Index rows, by `id`: the index's own key, so no two stand for each
    /// other (§7.2).
    rows: BTreeMap<PageId, Seen>,
    gone: BTreeMap<Inc, Kept>,
}

impl Feed {
    /// A new owner's: a new `boot`, and the store as it is now.
    pub fn new(store: &Store) -> Feed {
        let mut b = [0u8; Boot::HEX / 2];
        sys::random(&mut b);
        Feed { boot: Boot::mint(b), seq: 0, changes: VecDeque::new(), rows: Self::rows_of(store), gone: Self::gone_of(store) }
    }

    fn rows_of(store: &Store) -> BTreeMap<PageId, Seen> {
        store
            .entries()
            .map(|e| {
                let rev = e.summary.as_ref().filter(|_| e.state == State::Live).map(|s| s.rev);
                (e.id.clone(), Seen { inc: e.inc, rev, row: methods::row(e), fp: e.fp().copied(), cleared: e.cleared })
            })
            .collect()
    }

    /// Deletion records and markers, held by `inc` (their files' names),
    /// each as the lists answer it. Counted as the index counts `gone_n`
    /// (`Store::deleted_n`): every record but a marker. (`counted` is only
    /// ever compared, so its polarity is free: a mutant of its `!=` to `==`
    /// flips it for every record alike, and differs where this does. It is
    /// equivalent; a purge's finish, `purging` to a marker, is the case
    /// that needs the field, and `row_05` holds it.)
    fn gone_of(store: &Store) -> BTreeMap<Inc, Kept> {
        store.gone().map(|g| (g.inc, Kept { id: g.id.clone(), row: methods::gone_row(g), counted: g.state != GoneState::Purged })).collect()
    }

    /// Count what changed since last time. Whether anything did.
    pub fn observe(&mut self, store: &Store) -> bool {
        let rows = Self::rows_of(store);
        let gone = Self::gone_of(store);
        let mut out = Vec::new();
        // Each `{id, inc, gone:true}` once, however many causes it has.
        let mut went: BTreeSet<(PageId, Option<Inc>)> = BTreeSet::new();
        for (id, s) in &rows {
            match self.rows.get(id) {
                Some(was) if was == s => {}
                was => {
                    // The incarnation the row had before another took its id.
                    if let Some(was) = was.filter(|w| w.inc != s.inc) {
                        went.insert((id.clone(), was.inc));
                    }
                    out.push(Change::Page { id: id.clone(), inc: s.inc, rev: s.rev });
                }
            }
        }
        for (id, was) in &self.rows {
            if !rows.contains_key(id) {
                went.insert((id.clone(), was.inc));
            }
        }
        // A record that went because its page is a row again is that row's
        // entry.
        let incs: BTreeSet<Inc> = rows.values().filter_map(|s| s.inc).collect();
        for (inc, g) in &gone {
            if self.gone.get(inc) != Some(g) {
                went.insert((g.id.clone(), Some(*inc)));
            }
        }
        for (inc, g) in &self.gone {
            if !gone.contains_key(inc) && !incs.contains(inc) {
                went.insert((g.id.clone(), Some(*inc)));
            }
        }
        out.extend(went.into_iter().map(|(id, inc)| Change::Gone { id, inc }));
        self.rows = rows;
        self.gone = gone;
        for c in out.iter() {
            self.seq += 1;
            self.changes.push_back((self.seq, c.clone()));
            if self.changes.len() > CHANGES_KEPT {
                self.changes.pop_front();
            }
        }
        !out.is_empty()
    }

    /// The changes after `seq`, or `None` when some of them aren't kept
    /// (or `seq` is ahead of this owner's).
    pub fn since(&self, seq: u64) -> Option<Vec<&Change>> {
        if seq > self.seq {
            return None;
        }
        match self.changes.front() {
            Some(c) if seq + 1 < c.0 => None,
            _ => Some(self.changes.iter().filter(|c| c.0 > seq).map(|c| &c.1).collect()),
        }
    }
}

// ── Waking what waits ─────────────────────────────────────────────────────

/// Each parked `pages.wait`, and the accept loop, wait on a socket pair's
/// far end; a change or a stop writes a byte to every near end.
#[derive(Default)]
pub struct Hub {
    wakers: Mutex<Vec<(u64, UnixStream)>>,
    next: AtomicU64,
    stop: AtomicBool,
}

impl Hub {
    /// A new waker: its id and the end to poll.
    fn waker(&self) -> io::Result<(u64, UnixStream)> {
        let (near, far) = UnixStream::pair()?;
        near.set_nonblocking(true)?;
        far.set_nonblocking(true)?;
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        self.wakers.lock().expect("wakers").push((id, near));
        Ok((id, far))
    }

    fn drop_waker(&self, id: u64) {
        self.wakers.lock().expect("wakers").retain(|w| w.0 != id);
    }

    /// How many wait on it now.
    #[cfg(test)]
    pub fn waiters(&self) -> usize {
        self.wakers.lock().expect("wakers").len()
    }

    /// Wake every waiter.
    pub fn wake(&self) {
        for (_, w) in self.wakers.lock().expect("wakers").iter_mut() {
            let _ = w.write(&[1]);
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

/// Drain a waker's far end.
fn drain(far: &mut UnixStream) {
    let mut b = [0u8; 64];
    while matches!(io::Read::read(far, &mut b), Ok(n) if n > 0) {}
}

// ── Binding ───────────────────────────────────────────────────────────────

/// What the lane serves with: the store's process state, the proof, the
/// limits, who "this user" is, and this host's name.
pub struct Cfg {
    pub limits: Limits,
    pub me: u32,
    pub host: String,
    pub pid: u32,
    pub profile: Option<String>,
    /// A test's "this user" for the accept check alone, so every real
    /// peer is another.
    #[cfg(test)]
    pub peers_as: Option<u32>,
    /// A test's failed look at the socket's path in [`bind`]: this errno,
    /// once, in place of the stat.
    #[cfg(test)]
    pub look_fails: Option<i32>,
    /// A test's read errors: each read of a connection takes the first, if
    /// any, in place of the socket's.
    #[cfg(test)]
    pub reads: Arc<Mutex<VecDeque<io::ErrorKind>>>,
}

impl Cfg {
    pub fn of(p: &Proven) -> Cfg {
        Cfg {
            limits: LIMITS,
            me: sys::uid(),
            host: sys::hostname(),
            pid: p.pid,
            profile: p.profile.clone(),
            #[cfg(test)]
            peers_as: None,
            #[cfg(test)]
            look_fails: None,
            #[cfg(test)]
            reads: Arc::default(),
        }
    }

    /// Who a peer must be.
    fn peer_uid(&self) -> u32 {
        #[cfg(test)]
        if let Some(u) = self.peers_as {
            return u;
        }
        self.me
    }
}

/// A lane being served.
pub struct Lane {
    pub path: PathBuf,
    ours: (u64, u64),
    hub: Arc<Hub>,
    accept: Option<std::thread::JoinHandle<()>>,
    _lock: File,
    #[cfg_attr(not(test), allow(dead_code))]
    pub counts: Arc<Counts>,
}

/// What the lane did, counted.
#[derive(Default, Debug)]
pub struct Counts {
    /// Bytes read from every connection.
    pub read: AtomicUsize,
    /// Peers refused on accept.
    pub refused: AtomicUsize,
    /// Connections served now.
    pub conns: AtomicUsize,
    /// Times a loop of the lane woke from its `poll`: an idle lane wakes
    /// only for a change, a byte or a stop.
    pub polls: AtomicUsize,
}

/// Why nothing was bound: said in the extension's log, and to a test.
#[derive(Debug, PartialEq, Eq)]
pub struct Dormant(pub String);

/// What is at the socket's path (a stat, not followed); a test can fail it.
fn look(sock: &Path, cfg: &Cfg) -> io::Result<std::fs::Metadata> {
    #[cfg(test)]
    if let Some(n) = cfg.look_fails {
        return Err(io::Error::from_raw_os_error(n));
    }
    let _ = cfg;
    std::fs::symlink_metadata(sock)
}

fn same(m: &std::fs::Metadata) -> (u64, u64) {
    (m.dev(), m.ino())
}

/// Bind the lane under the dash's rules, and serve it on its own thread.
pub(super) fn bind(s: &Arc<Shared>, run: &Path, cfg: Cfg) -> Result<Lane, Dormant> {
    let sock = path(run, cfg.profile.as_deref());
    let shown = sock.display().to_string();
    let dormant = |why: String| Dormant(why);
    // The run folder: a real folder of this user's, private.
    let m = std::fs::symlink_metadata(run).map_err(|e| dormant(format!("{e} on {}", run.display())))?;
    if !m.is_dir() || m.uid() != cfg.me || m.mode() & 0o077 != 0 {
        return Err(dormant(format!(
            "{} isn't a private folder of this user's (uid {}, mode {:o}); the pages lane isn't served",
            run.display(),
            m.uid(),
            m.mode() & 0o777
        )));
    }
    // The lock, from before the path is looked at until the lane stops.
    let lock = sys::open_lock(&lock_path(&sock)).map_err(|e| dormant(format!("{e} on {shown}.lock")))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Err(dormant(format!("another instance holds {shown}.lock"))),
        Err(std::fs::TryLockError::Error(e)) => return Err(dormant(format!("{e} on {shown}.lock"))),
    }
    // What is at the path: nothing, a stale socket, or something left alone.
    // A look that fails is never taken for nothing there: nothing is bound.
    let stale = match look(&sock, &cfg) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(dormant(format!("{e} on {shown}"))),
        Ok(m) if m.file_type().is_socket() => match sys::connect(&sock, Duration::from_secs(1)) {
            Ok(_) => return Err(dormant(format!("another live process answers on {shown}; left alone"))),
            Err(e) if e.raw_os_error() == Some(libc::ECONNREFUSED) => Some(same(&m)),
            Err(e) => return Err(dormant(format!("{e} on {shown}; left alone"))),
        },
        Ok(_) => return Err(dormant(format!("{shown} isn't a socket; left alone"))),
    };
    // Bound at a private name, set to 0600, then moved into place.
    let mut r = [0u8; 8];
    sys::random(&mut r);
    let tmp = run.join(format!(".{SERVICE}-{}-{}.tmp", sys::pid(), r.iter().map(|b| format!("{b:02x}")).collect::<String>()));
    sys::mkdir(&tmp).map_err(|e| dormant(format!("{e} on {}", tmp.display())))?;
    let at = tmp.join("s");
    let placed = (|| -> io::Result<UnixListener> {
        let l = UnixListener::bind(&at)?;
        std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o600))?;
        match stale {
            None => sys::rename_noreplace(&at, &sock)?,
            Some(id) => {
                // Replaced only if the path still names that same socket.
                let now = std::fs::symlink_metadata(&sock)?;
                if same(&now) != id {
                    return Err(io::Error::other("the path changed while it was looked at; left alone"));
                }
                std::fs::rename(&at, &sock)?;
            }
        }
        Ok(l)
    })();
    let _ = std::fs::remove_file(&at);
    let _ = std::fs::remove_dir(&tmp);
    let listener = placed.map_err(|e| dormant(format!("{e} on {shown}")))?;
    let ours = std::fs::symlink_metadata(&sock).map(|m| same(&m)).map_err(|e| dormant(format!("{e} on {shown}")))?;
    let hub = s.hub.clone();
    hub.stop.store(false, Ordering::SeqCst);
    let (stop_id, stop_far) = hub.waker().map_err(|e| dormant(format!("{e}: no waker")))?;
    let counts = Arc::new(Counts::default());
    let cfg = Arc::new(cfg);
    let accept = {
        let s = s.clone();
        let counts = counts.clone();
        std::thread::Builder::new()
            .name("pages-lane".into())
            .spawn(move || accept_loop(&s, listener, stop_far, stop_id, &cfg, &counts))
            .map_err(|e| dormant(format!("{e}: no thread")))?
    };
    Ok(Lane { path: sock, ours, hub, accept: Some(accept), _lock: lock, counts })
}

impl Lane {
    /// Stop serving: every connection closed, and the path removed only if
    /// it is still this instance's socket. The lock file stays.
    pub fn stop(mut self) {
        self.hub.stop.store(true, Ordering::SeqCst);
        self.hub.wake();
        if let Some(t) = self.accept.take() {
            let _ = t.join();
        }
        if std::fs::symlink_metadata(&self.path).is_ok_and(|m| same(&m) == self.ours) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    /// Stop serving, from one of its own connections (a write found the
    /// parent gone): every connection is told to stop here, and the rest
    /// of [`Lane::stop`] runs on a thread of its own, since it waits for
    /// every connection, this one among them.
    pub fn stop_soon(self) {
        self.hub.stop.store(true, Ordering::SeqCst);
        self.hub.wake();
        let _ = std::thread::Builder::new().name("pages-lane-stop".into()).spawn(move || self.stop());
    }
}

fn poll2(a: i32, b: i32, timeout_ms: i32) -> (bool, bool) {
    let mut p = [libc::pollfd { fd: a, events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: b, events: libc::POLLIN, revents: 0 }];
    // SAFETY: two pollfds.
    let n = unsafe { libc::poll(p.as_mut_ptr(), 2, timeout_ms) };
    if n <= 0 {
        return (false, false);
    }
    (p[0].revents != 0, p[1].revents != 0)
}

fn accept_loop(s: &Arc<Shared>, listener: UnixListener, mut stop: UnixStream, stop_id: u64, cfg: &Arc<Cfg>, counts: &Arc<Counts>) {
    let _ = listener.set_nonblocking(true);
    let mut threads = Vec::new();
    loop {
        let (ready, woken) = poll2(listener.as_raw_fd(), stop.as_raw_fd(), -1);
        counts.polls.fetch_add(1, Ordering::SeqCst);
        if woken {
            drain(&mut stop);
        }
        if s.hub.stopped() {
            break;
        }
        if !ready {
            continue;
        }
        let Ok((stream, _)) = listener.accept() else { continue };
        // The peer, before a byte is read: this user, or closed.
        match sys::peer(&stream) {
            Ok(p) if p.uid == cfg.peer_uid() => {}
            _ => {
                counts.refused.fetch_add(1, Ordering::SeqCst);
                drop(stream);
                continue;
            }
        }
        if counts.conns.load(Ordering::SeqCst) >= cfg.limits.connections {
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
            let _ = (&stream).write_all(conn::error_line(&Value::Null, "overloaded", "too many connections; closed", None).as_bytes());
            continue;
        }
        counts.conns.fetch_add(1, Ordering::SeqCst);
        let (s2, cfg2, counts2) = (s.clone(), cfg.clone(), counts.clone());
        let t = std::thread::Builder::new().name("pages-conn".into()).spawn(move || {
            conn::serve(&s2, stream, &cfg2, &counts2);
            counts2.conns.fetch_sub(1, Ordering::SeqCst);
        });
        if let Ok(t) = t {
            threads.push(t);
        } else {
            counts.conns.fetch_sub(1, Ordering::SeqCst);
        }
        threads.retain(|t| !t.is_finished());
    }
    s.hub.drop_waker(stop_id);
    for t in threads {
        let _ = t.join();
    }
}

/// Count what changed, and wake what waits.
pub(super) fn changed(s: &Shared, own: &mut Own) {
    if let (Some(store), Some(feed)) = (own.store.as_ref(), own.feed.as_mut())
        && feed.observe(store)
    {
        s.hub.wake();
    }
}
