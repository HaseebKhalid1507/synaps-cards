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
//!   the last row, so a row that goes between two pages moves nothing.

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use cards_spec::page::ids::Boot;
#[cfg(test)]
use cards_spec::page::{PageId, ids::Inc};
use serde_json::{Value, json};

use super::proof::Proven;
use super::store::Store;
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

pub const LIMITS: Limits = Limits {
    request: 64 * 1024,
    reply: 1024 * 1024,
    pause_requests: 16,
    pause_bytes: 256 * 1024,
    pending: 1024 * 1024,
    connections: 8,
    stall: Duration::from_secs(30),
    chunk: 64 * 1024,
};

impl Limits {
    #[allow(dead_code)]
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

#[allow(dead_code)]
fn lock_path(sock: &Path) -> PathBuf {
    let mut s = sock.as_os_str().to_owned();
    s.push(".lock");
    PathBuf::from(s)
}

// ── Stubs (R2a, red): the lane's API, and nothing served ─────────────────

/// One change the owner made or found (§7.2's `seq`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {}

/// The owner's changes since its start.
pub struct Feed {
    pub boot: Boot,
    pub seq: u64,
}

impl Feed {
    pub fn new(_: &Store) -> Feed {
        let mut b = [0u8; Boot::HEX / 2];
        sys::random(&mut b);
        Feed { boot: Boot::mint(b), seq: 0 }
    }
}

#[derive(Default)]
pub struct Hub;

pub struct Cfg {
    pub limits: Limits,
    pub me: u32,
    pub host: String,
    pub pid: u32,
    pub profile: Option<String>,
    #[cfg(test)]
    pub peers_as: Option<u32>,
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
        }
    }
}

pub struct Lane {
    pub path: PathBuf,
    #[cfg(test)]
    pub counts: Arc<Counts>,
}

#[cfg(test)]
#[derive(Default)]
pub struct Counts {
    pub read: AtomicUsize,
    pub refused: AtomicUsize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Dormant(pub String);

pub(super) fn bind(_: &std::sync::Arc<Shared>, _: &Path, _: Cfg) -> Result<Lane, Dormant> {
    Err(Dormant("not served yet".into()))
}

impl Lane {
    pub fn stop(self) {}
}

pub(super) fn changed(_: &Shared, _: &mut Own) {}
