//! The store (§1.3, §1.4, §1.10): one a profile, one owner, private modes.
//! Records are the truth; `index.json` is a projection of them that the
//! check holds against the records and rebuilds.
//!
//! ```text
//! <dir>/pages/               0700
//!   store.json               {format, store, profile, created_ms}. Written once
//!   .lock                    held by the owner for as long as it runs
//!   index.json               a projection of the records below
//!   <id>/ident.json          who this page is. Written once
//!   <id>/page.json           the page record
//!   <id>/saved.json          the kept-values record (§2.5)
//!   <id>/data/               files the page's sources may read (§3.3)
//!   .gone/<inc>.json         a deletion record, or a replay marker (§1.10)
//!   .trash/<inc>/            a deleted incarnation's folder
//! ```
//!
//! **Every write is the owner's, one at a time,** and each commits by one
//! rename: a create by its folder's (refusing to replace anything), a change
//! by its record's, a delete or a restore by its deletion record's. A failure
//! before the rename leaves the old state whole and is refused; one after it
//! (a folder's sync, the index) is `ok` with what wasn't confirmed, and the
//! check finishes what is left. Nothing is undone after a rename.
//!
//! **The horizon** (§5.4) is the owner's: each create receipt it writes gets
//! a deadline [`REPLAY_HORIZON_MS`] on, on the horizon's clock, and every
//! one it finds at its start counts as inside for its own first
//! [`REPLAY_HORIZON_MS`]. No horizon is a difference of wall times.
//!
//! **Places** (§1.10): a replay marker, or a record being removed for good.
//! At most [`MARKERS_MAX`], counted before anything is removed, and held from
//! the removal's commit on.
//!
//! **Readings:**
//! - every folder under `pages/` counts toward the 64 pages, damaged and
//!   unsupported ones too: they hold their ids, and the index has a row for
//!   each;
//! - a bad `saved.json` is renamed aside as a bad `page.json` is, and the
//!   page reads as having no kept values;
//! - a rebuilt identity record whose page record is lost too has the owner
//!   `{conv: "recovered", cwd: "/", cwd_given: "/"}`: it only lets the page
//!   be named and deleted;
//! - a delete's receipt names the revision it deleted as both its `base` and
//!   its `rev`: a delete makes no revision;
//! - a restore whose page record can't be read moves no revision: the page
//!   is damaged, and comes back damaged;
//! - a deletion record found `restoring` whose id is held by another page
//!   goes back to `gone`;
//! - a deletion record's 30 days are wall days: past them it is removed for
//!   good (§1.10), and its replay, if its horizon hasn't ended, is still
//!   answered by its marker;
//! - a newer `format` in any of a folder's records, `saved.json` too, makes
//!   the page unsupported with the `inc` its records name, and nothing in
//!   that folder is moved, set aside or rewritten (Shady, Round 2, P2-2);
//! - an observation that fails (a folder that can't be listed, a stat or a
//!   read that errs other than `NotFound`) fails the check: nothing is
//!   decided on it, and every page and deletion record the owner knew stays
//!   (P2-4). A link, a folder or an oversized file where a record should be
//!   is unreadable for good, and damaged;
//! - a delete and its recovery are held to the incarnation the folder's
//!   records name, never to an index entry (P2-3);
//! - a restore at the last revision a version can name is refused before
//!   its commit (P2-1).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cards_spec::page::ids::{BindId, Conv, Inc, REV_MAX, StoreId};
use cards_spec::page::model::{Did, Owner, Page, Receipt, Who, Writer};
use cards_spec::page::record::{self, By, Created, Gone, GoneContent, GoneState, Ident, Saved, StoreRecord};
use cards_spec::page::{FORMAT, GONE_MAX, GONE_MS, MARKERS_MAX, PAGES_MAX, PageId, RECEIPTS_MAX, REPLAY_HORIZON_MS};
use serde_json::{Value, json};

use super::clock::Clock;
use super::sys;

pub const STORE: &str = "store.json";
pub const LOCK: &str = ".lock";
pub const INDEX: &str = "index.json";
pub const IDENT: &str = "ident.json";
pub const PAGE: &str = "page.json";
pub const SAVED: &str = "saved.json";
pub const GONE: &str = ".gone";
pub const TRASH: &str = ".trash";
pub const DATA: &str = "data";
/// Bad page and kept-value records kept beside a page.
pub const BAD_KEPT: usize = 3;
/// The largest record read: a page record is at most 128 KiB, and anything
/// larger fails its validation anyway.
const READ_MAX: usize = 1024 * 1024;
/// Records past their 30 days are removed this long after the owner's start
/// (every horizon has just begun again then), and then daily.
pub const EXPIRY_AFTER_START_MS: u64 = 15 * 60 * 1000;
pub const DAY_MS: u64 = 24 * 60 * 60 * 1000;

// ── Faults, for the tests of every commit's boundaries ────────────────────

/// A step a write or the check takes, where a test can make it fail or the
/// process die: the writes, and the reads the check decides by (a folder
/// listed, a file's stat, a record read: Shady P2-4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Mkdir,
    Write,
    Sync,
    Rename,
    SyncDir,
    Remove,
    List,
    Stat,
    Read,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub enum Fault {
    /// The process dies here: nothing after this step runs, nothing is
    /// cleaned up.
    Crash,
    /// The step fails with this errno.
    Errno(i32),
}

pub type Hook = Box<dyn FnMut(Step, &Path) -> Option<Fault> + Send>;

/// A test's hand in the first open, before the lock (Shady R3-P3-1): it
/// sees each step before it runs (each stat, each `mkdir`, the listing
/// and each name in it), and can fail it, or make what a competing process
/// would at that moment. Kept apart from [`Hook`], so a write's steps are
/// counted as before. Outside tests it is [`no_boot`].
pub(crate) type Boot<'a> = &'a mut dyn FnMut(Step, &Path) -> Option<Fault>;

/// Held by a test while it spawns a process. Until its exec, a spawned
/// process holds a copy of each of this one's descriptors, so a store's
/// lock let go in that moment would seem held still; a test's lock is
/// tried under this, never in that moment.
#[cfg(test)]
pub(crate) static SPAWNING: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn no_boot(_: Step, _: &Path) -> Option<Fault> {
    None
}

/// A boot step: `Ok` runs it.
fn boot_at(boot: &mut dyn FnMut(Step, &Path) -> Option<Fault>, step: Step, p: &Path) -> io::Result<()> {
    match boot(step, p) {
        None => Ok(()),
        Some(Fault::Errno(n)) => Err(io::Error::from_raw_os_error(n)),
        Some(Fault::Crash) => Err(io::Error::other("stopped")),
    }
}

// ── Errors ────────────────────────────────────────────────────────────────

#[derive(Debug)]
pub enum StoreError {
    /// It failed before the commit: nothing changed.
    Before { error: io::Error, dir: PathBuf },
    /// The process died there (a test's crash): nothing after ran.
    Crashed,
    /// The store refuses (a cap): the refusal.
    Refused(String),
    /// A delete at the cap of deleted pages whose room-making removal of
    /// `id` (deleted at `at_ms`) committed and didn't finish: refused
    /// before its own commit, since an unfinished removal makes no room
    /// (§1.10, row 14).
    NoRoom { id: PageId, at_ms: u64, why: String },
    /// A restore with the store at its 64 pages (§1.8, §1.10): refused
    /// before its commit, after every refusal about the page itself.
    Full,
}

impl StoreError {
    fn io(error: io::Error, dir: &Path) -> Self {
        StoreError::Before { error, dir: dir.to_path_buf() }
    }

    /// What failed, and where: `<error> on <dir>`.
    pub fn why(&self) -> String {
        match self {
            StoreError::Before { error, dir } => format!("{error} on {}", dir.display()),
            StoreError::Crashed => "stopped".into(),
            StoreError::Refused(r) => r.clone(),
            StoreError::NoRoom { why, .. } => why.clone(),
            StoreError::Full => format!("{PAGES_MAX} pages already"),
        }
    }
}

/// Why a store can't be opened (§1.3).
#[derive(Debug, PartialEq, Eq)]
pub enum OpenError {
    /// `pages/` isn't this user's, or isn't private, or is a link.
    NotPrivate(String),
    /// `pages/` isn't empty and has no valid `store.json`.
    NotAStore(String),
    /// Another process holds the lock (its pid, as it wrote it).
    Busy(Option<u32>),
    Io(String),
}

// ── The projection ────────────────────────────────────────────────────────

/// What a folder's records were when they were last read: size, change
/// time and inode of each of `ident.json`, `page.json` and `saved.json`.
type Stats = [Option<(u64, i64, i64, u64)>; 3];

/// What a folder `<id>/` is (§1.4's table).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Live,
    Damaged,
    /// A newer cards wrote it: left exactly as it is.
    Unsupported(u64),
}

/// A page's chat as its row shows it (§7.2): kept with the entry, so the
/// index reads no file (§1.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chat {
    pub bind: BindId,
    pub conv: Conv,
    pub cwd_given: String,
}

/// A page's fingerprint (§1.4): SHA-256 over its three records as the
/// check took them ([`record::fingerprint`]).
pub type Fp = [u8; 32];

/// A live page, as the index projects it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub title: String,
    pub sub: Option<String>,
    pub rev: u32,
    pub updated_ms: u64,
    pub writer: Writer,
    pub blocks: usize,
    pub sources: usize,
    pub chat: Option<Chat>,
    pub sgen: u64,
}

/// One folder `<id>/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: PageId,
    /// The incarnation a record that names this folder says (§1.4): none
    /// for an unsupported page that no such record names.
    pub inc: Option<Inc>,
    pub state: State,
    /// The identity record, when it reads (not for a newer format).
    pub ident: Option<Ident>,
    /// For a live page.
    pub summary: Option<Summary>,
    /// Damaged to this owner alone (§1.4): a whole page record of this
    /// incarnation at a `rev` (`.0`) below the highest this owner has taken
    /// (`.1`). Not taken, and its files are left as they are.
    pub behind: Option<(u32, u32)>,
    stats: Stats,
    /// For a live page: its fingerprint, as the check took its records.
    fp: Option<Fp>,
    /// A read of this live page was refused since a check last settled its
    /// folder (§1.4). In memory only: never written, never served.
    mark: bool,
    /// How many marks a check has cleared: the feed holds it beside the
    /// row, so a cleared mark is an entry where nothing else differs (§1.4,
    /// §7.2). In memory only, and never served.
    pub cleared: u64,
}

impl Entry {
    /// The folder the page belongs to, when its identity reads.
    pub fn cwd(&self) -> Option<&str> {
        self.ident.as_ref().map(|i| i.owner.cwd.as_str())
    }

    /// Its fingerprint, for a live page.
    pub fn fp(&self) -> Option<&Fp> {
        self.fp.as_ref()
    }

    /// A folder that isn't live: damaged or unsupported.
    fn other(id: &PageId, inc: Option<Inc>, state: State, ident: Option<Ident>, stats: Stats) -> Entry {
        Entry { id: id.clone(), inc, state, ident, summary: None, behind: None, stats, fp: None, mark: false, cleared: 0 }
    }
}

/// What a read answers (§1.4): the identity, the page and its kept values,
/// as read now, held to the fingerprint of what the check last took and
/// to each other.
#[derive(Debug)]
pub struct Checked {
    pub ident: Ident,
    pub page: Page,
    pub saved: Option<Saved>,
}

/// Why a read was refused (§1.4). Nothing of what was read is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
    /// The page's last change is the owner's own commit, not read back
    /// yet: it is stored, and waits for a check that passes.
    Stored,
    /// A record couldn't be read: `<error> on <dir>`.
    Failed(String),
    /// Its files aren't the page they were when last checked.
    Changed,
}

/// A deletion record or a marker, and its file's stat.
#[derive(Clone, Debug)]
struct Kept {
    gone: Option<Gone>,
    stat: (u64, i64, i64, u64),
}

/// What a commit says beside `ok`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Committed {
    /// After the commit, a folder's sync failed (§1.4): `Stored, but the
    /// disk didn't confirm it (<error>): a power loss now could undo it`.
    pub warning: Option<String>,
    /// A journal's step after the commit failed (`<error> on <dir>`): a
    /// delete or a restore committed and not finished (§1.10). The record
    /// says which state is left, and the check finishes it.
    pub left: Option<String>,
}

/// A removal for good (§1.10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purged {
    /// Removed; `marker` when a replay marker stands for it, and what a
    /// folder's sync after the commit didn't confirm (§1.4).
    Removed { marker: bool, warning: Option<String> },
    /// Committed, and step 2 or 3 failed (`<error> on <dir>`): the record
    /// is `purging`, its files or its marker not done. Never said removed
    /// (§1.10).
    Unfinished { why: String },
    /// Every place is held: it waits this long on the horizon's clock.
    Wait { in_ms: u64 },
}

/// [`Purged`], as the store's own callers see it: an unfinished removal's
/// failure kept whole, which the check's expiry fails with.
enum Removal {
    Removed { marker: bool, warning: Option<String> },
    Unfinished(StoreError),
    Wait { in_ms: u64 },
}

/// A delete done (§1.10): and what was removed for good to make room (its
/// warning is in `committed`'s).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deleted {
    pub committed: Committed,
    pub made_room: Option<(PageId, u64)>,
}

// ── The store ─────────────────────────────────────────────────────────────

pub struct Store {
    root: PathBuf,
    _lock: File,
    pub record: StoreRecord,
    entries: BTreeMap<PageId, Entry>,
    gone: BTreeMap<Inc, Kept>,
    /// Horizons this owner gave the create receipts it wrote.
    deadlines: HashMap<Inc, u64>,
    start: u64,
    last_expiry: Option<u64>,
    unsynced: BTreeSet<PathBuf>,
    index_ok: bool,
    clock: Arc<dyn Clock>,
    hook: Option<Hook>,
    pid: u32,
    n: u64,
    /// The check's runs, counted: a test holds each write to its admission.
    checks: u64,
    /// Fingerprints computed (§1.4), counted: a test holds a list to
    /// hashing nothing, and a read to hashing once.
    hashes: u64,
    /// A test's stat for a record's file, in place of the one read: so two
    /// contents of one size can look the same to the check (§1.4).
    #[cfg(test)]
    stat_as: HashMap<PathBuf, (u64, i64, i64, u64)>,
    /// A step after a commit failed, or the last check did, and no check
    /// has passed since: the keeper checks at its next tick (§1.4).
    owed: bool,
    /// The highest `rev` each incarnation's entry has held in this owner's
    /// life, from a commit of its own or from a check (§1.4). Kept by
    /// incarnation, not by entry, so it outlives a delete and a restore,
    /// and raised at the commit, before any read back. In memory only.
    mark: HashMap<Inc, u32>,
    /// The start's check has run. It holds no mark and takes each record
    /// as it finds it (§1.4): only after it is a lower `rev` not taken.
    started: bool,
    /// Commits whose read back failed (§1.4), with their incarnation: a
    /// read of that page says it is stored, until a check reads it.
    stored: BTreeMap<PageId, Inc>,
}

/// What is at `p`, not followed. `NotFound` is the one absence: any other
/// error is an observation that failed, and is the caller's error, never an
/// absence (Shady P2-4).
fn there(p: &Path) -> io::Result<Option<std::fs::Metadata>> {
    match std::fs::symlink_metadata(p) {
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn file_stat(m: &std::fs::Metadata) -> Option<(u64, i64, i64, u64)> {
    m.is_file().then(|| (m.size(), m.ctime(), m.ctime_nsec(), m.ino()))
}

/// Whether a read's error says what the record is (a link, a folder, too
/// large: unreadable for good, so damaged) rather than that this read
/// failed (a mode, an I/O error: the check fails, and nothing is decided).
fn says_what_it_is(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::InvalidData || matches!(e.raw_os_error(), Some(libc::ELOOP | libc::EISDIR | libc::ENXIO | libc::EMLINK))
}

fn mint<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    sys::random(&mut b);
    b
}

/// The longest name a temporary has: `<name>.tmp.<pid>.<n>`.
fn temp_of(name: &str) -> Option<(&str, u32)> {
    let (base, rest) = name.rsplit_once(".tmp.").or_else(|| name.rsplit_once(".new."))?;
    let (pid, n) = rest.split_once('.')?;
    (n.bytes().all(|b| b.is_ascii_digit()) && !n.is_empty()).then_some(())?;
    Some((base, pid.parse().ok()?))
}

impl Store {
    /// Open the store in `<dir>/pages/`, making it if there is none, take
    /// its lock, and run the check (§1.3). `profile` is the proven one.
    pub fn open(dir: &Path, profile: Option<&str>, clock: Arc<dyn Clock>, hook: Option<Hook>) -> Result<Store, OpenError> {
        Store::open_booting(dir, profile, clock, hook, &mut no_boot)
    }

    /// [`Store::open`], each step before the lock shown to `boot` first.
    pub(crate) fn open_booting(
        dir: &Path,
        profile: Option<&str>,
        clock: Arc<dyn Clock>,
        hook: Option<Hook>,
        boot: Boot<'_>,
    ) -> Result<Store, OpenError> {
        let root = dir.join("pages");
        let shown = root.display().to_string();
        let io = |e: io::Error| OpenError::Io(format!("{e} on {shown}"));
        let stat = |boot: &mut dyn FnMut(Step, &Path) -> Option<Fault>, p: &Path| boot_at(boot, Step::Stat, p).and_then(|()| there(p));
        // A named profile's folder is made by its first session; pages may
        // come first. Only that one folder is made, privately.
        if profile.is_some() && stat(boot, dir).map_err(io)?.is_none() {
            match boot_at(boot, Step::Mkdir, dir).and_then(|()| sys::mkdir(dir)) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(io(e)),
            }
        }
        match boot_at(boot, Step::Stat, &root).and_then(|()| std::fs::symlink_metadata(&root)) {
            Ok(m) => {
                if !m.is_dir() {
                    return Err(OpenError::NotPrivate(format!("{shown} isn't a folder")));
                }
                if m.uid() != sys::uid() || m.mode() & 0o077 != 0 {
                    return Err(OpenError::NotPrivate(format!(
                        "{shown} is uid {}'s with mode {:o}; it must be this user's alone (0700)",
                        m.uid(),
                        m.mode() & 0o777
                    )));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => match boot_at(boot, Step::Mkdir, &root).and_then(|()| sys::mkdir(&root)) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Store::open_booting(dir, profile, clock, hook, boot),
                Err(e) => return Err(io(e)),
            },
            Err(e) => return Err(io(e)),
        }
        let has_store = stat(boot, &root.join(STORE)).map_err(io)?.is_some();
        if !has_store {
            // An entry that can't be read is an error, never one that isn't
            // there: a store is made only in a folder known empty.
            let mut others = 0;
            boot_at(boot, Step::List, &root).map_err(io)?;
            for e in std::fs::read_dir(&root).map_err(io)? {
                // A test's fault at a name is that entry's error.
                let e = e.and_then(|e| boot_at(boot, Step::List, &root.join(e.file_name())).map(|()| e));
                let n = e.map_err(io)?.file_name();
                let n = n.to_string_lossy();
                if n != LOCK && !n.starts_with("store.json.tmp.") {
                    others += 1;
                }
            }
            // A store another process made since the stat above is a store
            // (Shady R3-P3-1): it's made under the lock, and only the lock
            // and its temporary come before `store.json`. So a name besides
            // them means `store.json` was there first, or this folder isn't
            // a store's; a second look tells which. The lock then says who
            // owns it.
            if others > 0 && stat(boot, &root.join(STORE)).map_err(io)?.is_none() {
                return Err(OpenError::NotAStore(format!("{shown} isn't empty and has no store.json: it isn't a page store")));
            }
        }
        let mut lock = sys::open_lock(&root.join(LOCK)).map_err(io)?;
        #[cfg(test)]
        let spawning = SPAWNING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let tried = lock.try_lock();
        #[cfg(test)]
        drop(spawning);
        match tried {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                let pid = std::fs::read_to_string(root.join(LOCK)).ok().and_then(|s| s.trim().parse().ok());
                return Err(OpenError::Busy(pid));
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(io(e)),
        }
        let pid = sys::pid();
        let _ = lock.set_len(0).and_then(|()| lock.write_all(format!("{pid}\n").as_bytes()));
        let record = match sys::read_max(&root.join(STORE), READ_MAX) {
            Ok(bytes) => {
                let v: Value = serde_json::from_slice(&bytes)
                    .map_err(|_| OpenError::NotAStore(format!("{shown}/store.json isn't JSON: it isn't a page store")))?;
                if let Some(n) = record::newer(&v) {
                    return Err(OpenError::NotAStore(format!("{shown} was made by a newer cards (format {})", n.format)));
                }
                let r = StoreRecord::parse(&v).map_err(|e| OpenError::NotAStore(format!("{shown}/store.json: {e}")))?;
                if r.profile.as_deref() != profile {
                    let p = |p: Option<&str>| p.map_or_else(|| "the default profile".to_string(), |p| format!("profile {p}"));
                    return Err(OpenError::NotAStore(format!("{shown} is {}'s store, not {}'s", p(r.profile.as_deref()), p(profile))));
                }
                r
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let r = StoreRecord {
                    format: FORMAT,
                    store: StoreId::mint(mint()),
                    profile: profile.map(str::to_string),
                    created_ms: clock.wall_ms(),
                };
                let bytes = serde_json::to_vec(&r).expect("a store record serializes");
                let tmp = root.join(format!("{STORE}.tmp.{pid}.0"));
                let _ = std::fs::remove_file(&tmp);
                let mut f = sys::create_new(&tmp).map_err(io)?;
                f.write_all(&bytes).and_then(|()| f.sync_all()).map_err(io)?;
                sys::rename_noreplace(&tmp, &root.join(STORE)).map_err(io)?;
                let _ = sys::sync_dir(&root);
                r
            }
            Err(e) => return Err(io(e)),
        };
        let start = clock.mono_ms();
        let mut store = Store {
            root,
            _lock: lock,
            record,
            entries: BTreeMap::new(),
            gone: BTreeMap::new(),
            deadlines: HashMap::new(),
            start,
            last_expiry: None,
            unsynced: BTreeSet::new(),
            index_ok: false,
            clock,
            hook,
            pid,
            n: 0,
            checks: 0,
            hashes: 0,
            #[cfg(test)]
            stat_as: HashMap::new(),
            owed: false,
            mark: HashMap::new(),
            started: false,
            stored: BTreeMap::new(),
        };
        store.read_index();
        match store.check() {
            Ok(_) => {
                store.started = true;
                Ok(store)
            }
            Err(StoreError::Crashed) => Err(OpenError::Io("crashed".into())),
            Err(StoreError::Before { error, dir }) => Err(OpenError::Io(format!("{error} on {}", dir.display()))),
            Err(e) => Err(OpenError::Io(e.why())),
        }
    }

    /// A test's faults, from here on.
    #[cfg(test)]
    pub fn set_hook(&mut self, hook: Hook) {
        self.hook = Some(hook);
    }

    /// The store's id (`store.json`'s `store`).
    pub fn id(&self) -> &StoreId {
        &self.record.store
    }

    pub fn now(&self) -> (u64, u64) {
        (self.clock.mono_ms(), self.clock.wall_ms())
    }

    /// Whether records past their 30 days are due to be removed (§1.10):
    /// 15 minutes after the owner's start, then daily.
    pub fn expiry_due(&self) -> bool {
        let mono = self.clock.mono_ms();
        mono.saturating_sub(self.start) >= EXPIRY_AFTER_START_MS && self.last_expiry.is_none_or(|t| mono.saturating_sub(t) >= DAY_MS)
    }

    /// How many times the check has run, the start's among them.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn checks(&self) -> u64 {
        self.checks
    }

    /// How many incarnations the owner holds a mark of the highest `rev`
    /// for (§1.4).
    #[cfg(test)]
    pub fn marks(&self) -> usize {
        self.mark.len()
    }

    /// How many fingerprints have been computed (§1.4).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn hashes(&self) -> u64 {
        self.hashes
    }

    /// From here on, the check reads `stat` for the file at `p`, whatever
    /// is there (while there is a file).
    #[cfg(test)]
    pub fn stat_as(&mut self, p: PathBuf, stat: (u64, i64, i64, u64)) {
        self.stat_as.insert(p, stat);
    }

    /// Whether the owner owes a check (§1.4): a step after a commit failed
    /// (a journal's later step, the index's write, a folder's sync), or the
    /// last check did, and none has passed since. The keeper runs it at its
    /// next tick. A folder whose sync isn't confirmed is owed until a check
    /// confirms it or finds it gone, whatever else that check found (Shady,
    /// #22 Round 1, P2-2): a check that passes doesn't settle it.
    pub fn owed(&self) -> bool {
        self.owed || !self.index_ok || !self.unsynced.is_empty()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    /// Whether a folder's sync hasn't been confirmed yet (`info` says
    /// `unsynced`).
    pub fn unsynced(&self) -> bool {
        !self.unsynced.is_empty()
    }

    // ── Steps, each where a test can fail it ──────────────────────────────

    fn at(&mut self, step: Step, path: &Path) -> Result<(), StoreError> {
        match self.hook.as_mut().and_then(|h| h(step, path)) {
            Some(Fault::Crash) => Err(StoreError::Crashed),
            Some(Fault::Errno(n)) => Err(StoreError::io(io::Error::from_raw_os_error(n), path.parent().unwrap_or(path))),
            None => Ok(()),
        }
    }

    fn next(&mut self) -> u64 {
        self.n += 1;
        self.n
    }

    fn mkdir(&mut self, p: &Path) -> Result<(), StoreError> {
        self.at(Step::Mkdir, p)?;
        sys::mkdir(p).map_err(|e| StoreError::io(e, p))
    }

    /// A new file, written and synced.
    fn write_new(&mut self, p: &Path, bytes: &[u8]) -> Result<(), StoreError> {
        let dir = p.parent().unwrap_or(p).to_path_buf();
        self.at(Step::Write, p)?;
        let mut f = sys::create_new(p).map_err(|e| StoreError::io(e, &dir))?;
        f.write_all(bytes).map_err(|e| StoreError::io(e, &dir))?;
        self.at(Step::Sync, p)?;
        f.sync_all().map_err(|e| StoreError::io(e, &dir))
    }

    fn rename(&mut self, from: &Path, to: &Path, replace: bool) -> Result<(), StoreError> {
        self.at(Step::Rename, to)?;
        let r = if replace { std::fs::rename(from, to) } else { sys::rename_noreplace(from, to) };
        r.map_err(|e| StoreError::io(e, to.parent().unwrap_or(to)))
    }

    /// Write `bytes` to `<dir>/<name>` by a private temporary beside it,
    /// synced, then renamed over it: the rename is the commit. Before it, a
    /// failure removes the temporary and leaves the old file whole.
    fn put(&mut self, dir: &Path, name: &str, bytes: &[u8]) -> Result<(), StoreError> {
        let n = self.next();
        let tmp = dir.join(format!("{name}.tmp.{}.{n}", self.pid));
        let r = self.write_new(&tmp, bytes).and_then(|()| self.rename(&tmp, &dir.join(name), true));
        if let Err(StoreError::Before { .. }) = &r {
            let _ = std::fs::remove_file(&tmp);
        }
        r
    }

    /// After a commit: sync a folder, or remember that it isn't synced and
    /// say so (§1.4).
    fn sync_after(&mut self, dir: &Path) -> Result<Option<String>, StoreError> {
        let r = match self.at(Step::SyncDir, dir) {
            Err(StoreError::Crashed) => return Err(StoreError::Crashed),
            Err(StoreError::Before { error, .. }) => Err(error),
            Err(StoreError::Refused(_) | StoreError::NoRoom { .. } | StoreError::Full) => unreachable!(),
            Ok(()) => sys::sync_dir(dir),
        };
        match r {
            Ok(()) => Ok(None),
            Err(e) => {
                self.unsynced.insert(dir.to_path_buf());
                Ok(Some(format!("Stored, but the disk didn't confirm it ({e}): a power loss now could undo it")))
            }
        }
    }

    fn remove_file(&mut self, p: &Path) -> Result<(), StoreError> {
        self.at(Step::Remove, p)?;
        match std::fs::remove_file(p) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(StoreError::io(e, p.parent().unwrap_or(p))),
        }
    }

    /// Remove a folder and all in it, not followed. Done only when it is
    /// known gone: a stat that fails is the caller's error (Shady P2-4).
    fn remove_dir(&mut self, p: &Path) -> Result<(), StoreError> {
        self.at(Step::Remove, p)?;
        let dir = p.parent().unwrap_or(p);
        match there(p).map_err(|e| StoreError::io(e, dir))? {
            Some(m) if m.is_dir() => std::fs::remove_dir_all(p).map_err(|e| StoreError::io(e, p)),
            Some(_) => std::fs::remove_file(p).map_err(|e| StoreError::io(e, dir)),
            None => Ok(()),
        }
    }

    // ── Reads the check decides by, each where a test can fail it ─────────

    /// What is at `p` (a stat, not followed).
    fn look(&mut self, p: &Path) -> Result<Option<std::fs::Metadata>, StoreError> {
        self.at(Step::Stat, p)?;
        there(p).map_err(|e| StoreError::io(e, p.parent().unwrap_or(p)))
    }

    /// A record's file's stat, `None` when there is no file there.
    fn file_at(&mut self, p: &Path) -> Result<Option<(u64, i64, i64, u64)>, StoreError> {
        let st = self.look(p)?.as_ref().and_then(file_stat);
        #[cfg(test)]
        if let Some(s) = self.stat_as.get(p) {
            return Ok(st.map(|_| *s));
        }
        Ok(st)
    }

    /// A folder's names. A folder that isn't there has none; one that can't
    /// be listed is an error, never an empty folder (Shady P2-4).
    fn list(&mut self, dir: &Path) -> Result<Vec<(std::ffi::OsString, std::fs::FileType)>, StoreError> {
        self.at(Step::List, dir)?;
        let err = |e| StoreError::io(e, dir);
        let rd = match std::fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(err(e)),
        };
        let mut out = Vec::new();
        for e in rd {
            let e = e.map_err(err)?;
            out.push((e.file_name(), e.file_type().map_err(err)?));
        }
        Ok(out)
    }

    /// A record read: missing, unreadable for good, newer, or its JSON. A
    /// read that failed is an error (Shady P2-4).
    fn read_record(&mut self, p: &Path) -> Result<Read, StoreError> {
        Ok(self.read_raw(p)?.read)
    }

    /// [`Store::read_record`], with the bytes it read whole, for the
    /// fingerprint (§1.4): none where there was no file to read.
    fn read_raw(&mut self, p: &Path) -> Result<Raw, StoreError> {
        self.at(Step::Read, p)?;
        match sys::read_max(p, READ_MAX) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Raw { read: Read::Missing, bytes: None }),
            Err(e) if says_what_it_is(&e) => Ok(Raw { read: Read::Bad, bytes: None }),
            Err(e) => Err(StoreError::io(e, p.parent().unwrap_or(p))),
            Ok(b) => {
                let read = match serde_json::from_slice::<Value>(&b) {
                    Ok(v) => match record::newer(&v) {
                        Some(n) => Read::Newer(n),
                        None => Read::Value(v),
                    },
                    Err(_) => Read::Bad,
                };
                Ok(Raw { read, bytes: Some(b) })
            }
        }
    }

    /// The fingerprint of three records' bytes (§1.4), counted.
    fn fingerprint(&mut self, records: [Option<&[u8]>; 3]) -> Fp {
        self.hashes += 1;
        record::fingerprint(records)
    }

    /// Which incarnation `<id>/` is, from its records on disk, never from
    /// an index entry (Shady P2-3), and only from one that names this
    /// folder (§1.4; Shady, Revision 3.3, P2-2): its identity record's
    /// `inc`, of format 1 or the header of a newer one (§1.4: `id` and `inc`
    /// keep their meaning in every format); failing that, its page
    /// record's. `None` when no such record names one.
    fn folder_inc(&mut self, id: &PageId) -> Result<Option<Inc>, StoreError> {
        let dir = self.folder(id);
        match self.read_record(&dir.join(IDENT))? {
            Read::Value(v) => {
                if let Ok(i) = Ident::parse(&v)
                    && &i.id == id
                {
                    return Ok(Some(i.inc));
                }
            }
            Read::Newer(n) if n.id.as_ref() == Some(id) && n.inc.is_some() => return Ok(n.inc),
            _ => {}
        }
        Ok(match self.read_record(&dir.join(PAGE))? {
            Read::Value(v) => record::page(&v).ok().filter(|p| &p.id == id).map(|p| p.inc),
            Read::Newer(n) => n.inc.filter(|_| n.id.as_ref() == Some(id)),
            Read::Missing | Read::Bad => None,
        })
    }

    // ── Paths ─────────────────────────────────────────────────────────────

    pub fn folder(&self, id: &PageId) -> PathBuf {
        self.root.join(id.as_str())
    }

    fn gone_path(&self, inc: &Inc) -> PathBuf {
        self.root.join(GONE).join(format!("{inc}.json"))
    }

    fn trash_path(&self, inc: &Inc) -> PathBuf {
        self.root.join(TRASH).join(inc.to_string())
    }

    // ── Reading ───────────────────────────────────────────────────────────

    pub fn entry(&self, id: &PageId) -> Option<&Entry> {
        self.entries.get(id)
    }

    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values()
    }

    /// Every deletion record and marker of format 1, by incarnation.
    pub fn gone(&self) -> impl Iterator<Item = &Gone> {
        self.gone.values().filter_map(|k| k.gone.as_ref())
    }

    pub fn gone_of(&self, inc: &Inc) -> Option<&Gone> {
        self.gone.get(inc).and_then(|k| k.gone.as_ref())
    }

    /// Deletion records, markers aside (§1.10's 256).
    pub fn deleted_n(&self) -> usize {
        self.gone().filter(|g| g.state != GoneState::Purged).count()
    }

    /// Places held (§1.10): the markers, and the records being removed.
    pub fn places(&self) -> usize {
        self.gone().filter(|g| matches!(g.state, GoneState::Purged | GoneState::Purging)).count()
    }

    /// The horizon's deadline for an incarnation's create receipt.
    pub fn deadline(&self, inc: &Inc) -> u64 {
        self.deadlines.get(inc).copied().unwrap_or(self.start + REPLAY_HORIZON_MS).max(self.start + REPLAY_HORIZON_MS)
    }

    /// Whether `created` is a create receipt inside its horizon.
    pub fn inside(&self, inc: &Inc, created: &Created) -> bool {
        matches!(created, Created::Kept { .. }) && self.clock.mono_ms() < self.deadline(inc)
    }

    /// A page's record, read through the hook as every read a decision
    /// takes: `None` when it isn't a page of format 1 (missing, damaged or
    /// newer). A read that failed (a mode, an I/O error) is an error, never
    /// a page that isn't there (Shady R2-P2-1).
    pub fn read_page(&mut self, id: &PageId) -> Result<Option<Page>, StoreError> {
        let p = self.folder(id).join(PAGE);
        Ok(match self.read_record(&p)? {
            Read::Value(v) => record::page(&v).ok(),
            Read::Missing | Read::Bad | Read::Newer(_) => None,
        })
    }

    /// The read of a page's content (§1.4), the one the tool's `read`,
    /// `pages.get` and a grant's look share: no check precedes it. Its three
    /// records are read again whole and fingerprinted; bytes that aren't the
    /// entry's fingerprint are refused, and so is a record that couldn't be
    /// read, and records that don't hold together. It answers from what it
    /// read and from nothing it held.
    ///
    /// It writes nothing and counts nothing. A read it refuses for a live
    /// page marks its entry and makes a check owed, in memory: the next
    /// check reads that folder whatever its stats say, and counts one entry
    /// for it once it has (Shady, Revision 3.5, P2-1). The fingerprint and
    /// the mark of the highest `rev` stay as they were.
    pub fn read(&mut self, id: &PageId) -> Result<Checked, Unread> {
        let r = self.read_held(id);
        if r.is_err()
            && let Some(e) = self.entries.get_mut(id).filter(|e| e.state == State::Live)
        {
            e.mark = true;
            self.owed = true;
        }
        r
    }

    fn read_held(&mut self, id: &PageId) -> Result<Checked, Unread> {
        // The owner's own commit, not read back: it knows which case it is.
        if self.stored.contains_key(id) {
            return Err(Unread::Stored);
        }
        let Some(fp) = self.entries.get(id).and_then(|e| e.fp) else { return Err(Unread::Changed) };
        let dir = self.folder(id);
        let failed = |e: StoreError| Unread::Failed(e.why());
        let ident = self.read_raw(&dir.join(IDENT)).map_err(failed)?;
        let page = self.read_raw(&dir.join(PAGE)).map_err(failed)?;
        let saved = self.read_raw(&dir.join(SAVED)).map_err(failed)?;
        if self.fingerprint([ident.bytes.as_deref(), page.bytes.as_deref(), saved.bytes.as_deref()]) != fp {
            return Err(Unread::Changed);
        }
        // Equal bytes are the check's own, which held together; this is the
        // reader's own parse all the same, and fails as any refusal.
        let ident = match ident.read {
            Read::Value(v) => Ident::parse(&v).ok().filter(|i| &i.id == id),
            _ => None,
        }
        .ok_or(Unread::Changed)?;
        let page = match page.read {
            Read::Value(v) => record::page(&v).ok().filter(|p| ident.holds(p)),
            _ => None,
        }
        .ok_or(Unread::Changed)?;
        let saved = match saved.read {
            Read::Missing => None,
            Read::Value(v) => Some(Saved::parse(&v).ok().filter(|s| s.inc == ident.inc).ok_or(Unread::Changed)?),
            Read::Bad | Read::Newer(_) => return Err(Unread::Changed),
        };
        Ok(Checked { ident, page, saved })
    }

    /// The incarnation of a commit whose read back failed, for a page that
    /// has no entry since (a create's): its read says it is stored.
    pub fn stored(&self, id: &PageId) -> Option<&Inc> {
        self.stored.get(id)
    }

    /// The page a commit not read back is, by its incarnation.
    pub fn stored_inc(&self, inc: &Inc) -> Option<&PageId> {
        self.stored.iter().find(|(_, i)| *i == inc).map(|(id, _)| id)
    }

    /// The highest `rev` this owner has taken for `inc` (§1.4), and
    /// whether `rev` is below it: `Some(mark)` when it is, once the start's
    /// check has run.
    fn below(&self, inc: &Inc, rev: u32) -> Option<u32> {
        self.mark.get(inc).copied().filter(|m| self.started && rev < *m)
    }

    /// The mark raised to `rev`: by a commit, or a record a check took.
    fn raise(&mut self, inc: Inc, rev: u32) {
        let m = self.mark.entry(inc).or_insert(rev);
        *m = (*m).max(rev);
    }

    // ── The index ─────────────────────────────────────────────────────────

    /// Take `index.json` whole, if it is this store's, of format 1, and up
    /// to 4 MiB; else take nothing, and the start's check reads every
    /// folder. That fallback is not the same start, only slower: a row
    /// taken here whose stats match answers without its folder being read,
    /// and one not taken is read, so a read that fails (an I/O error, a
    /// mode) fails the open, and the lane isn't bound. So the limit is a
    /// boundary of availability, not only of speed, and a smaller one is no
    /// equivalent (Shady's P3-1 on #23). At the caps with every folder at
    /// its longest the index can pass 4 MiB (§7.2's arithmetic): such a
    /// store reads every folder at each start, and opens only if each read
    /// succeeds. R1b's 4 MiB is kept; R5's sizing may raise it.
    fn read_index(&mut self) {
        let Ok(bytes) = sys::read_max(&self.root.join(INDEX), 4 * 1024 * 1024) else { return };
        let Ok(v) = serde_json::from_slice::<Value>(&bytes) else { return };
        if v.get("format").and_then(Value::as_u64) != Some(1)
            || v.get("store").and_then(Value::as_str) != Some(&self.record.store.to_string())
        {
            return;
        }
        // A row is trusted only as far as its stats: the check reads any
        // folder whose records don't match them, so a row is a cache of a
        // projection, never the truth.
        for row in v.get("pages").and_then(Value::as_array).into_iter().flatten() {
            if let Some(e) = entry_of(row) {
                self.entries.insert(e.id.clone(), e);
            }
        }
        self.index_ok = true;
    }

    /// Rewrite the index. A failure is only remembered: the next check
    /// rebuilds it (§1.4). A test's crash stops here as anywhere.
    fn write_index(&mut self) -> Result<(), StoreError> {
        let rows: Vec<Value> = self.entries.values().map(row_of).collect();
        let v = json!({ "format": FORMAT, "store": self.record.store, "pages": rows, "gone_n": self.deleted_n() });
        let bytes = serde_json::to_vec(&v).expect("an index serializes");
        let root = self.root.clone();
        match self.put(&root, INDEX, &bytes) {
            Ok(()) => self.index_ok = true,
            Err(StoreError::Crashed) => return Err(StoreError::Crashed),
            Err(_) => self.index_ok = false,
        }
        Ok(())
    }

    // ── The check (§1.4) ──────────────────────────────────────────────────

    /// Run the check: sweep dead writers' temporaries, finish each deletion
    /// record's move, hold each folder against the index, sync what wasn't,
    /// and rewrite the index if anything differed. Whether anything did.
    pub fn check(&mut self) -> Result<bool, StoreError> {
        self.checks += 1;
        // The debt a check clears is the one it was run for, before it: a
        // check that fails is still owed (§1.4), and so is a step after a
        // commit that fails inside it (`after`), never erased because the
        // check returned (Shady, #22 Round 1, P2-1). The index and the
        // folders not synced are owed by themselves (`owed`).
        self.owed = false;
        let r = self.check_all();
        self.owed |= r.is_err();
        r
    }

    fn check_all(&mut self) -> Result<bool, StoreError> {
        // A horizon that has ended is dropped: the start's, its floor,
        // ended before it, so it answers nothing (Shady P3-1). (One ending
        // now, kept or dropped, answers the same: `deadline` is only held
        // against now, by `<` or a wait that stops at 0, and it is at or
        // before now either way. So `>=` here is an equivalent mutant.)
        let mono = self.clock.mono_ms();
        self.deadlines.retain(|_, d| *d > mono);
        let mut changed = self.sweep()?;
        changed |= self.scan_gone()?;
        changed |= self.finish_moves()?;
        changed |= self.scan_pages()?;
        // Each folder not synced is tried again; it stays owed until its
        // sync is confirmed or it is known gone.
        let dirs: Vec<PathBuf> = self.unsynced.iter().cloned().collect();
        for d in dirs {
            let synced = match self.at(Step::SyncDir, &d) {
                Err(StoreError::Crashed) => return Err(StoreError::Crashed),
                Err(_) => false,
                Ok(()) => sys::sync_dir(&d).is_ok(),
            };
            if synced || matches!(there(&d), Ok(None)) {
                self.unsynced.remove(&d);
            }
        }
        // A mark is kept for an incarnation the store holds, as a page or
        // as a deletion record (§1.4), and for a commit not read back: one
        // removed for good, its record gone too, is let go. So the marks are
        // as many as the store's own rows.
        let held: BTreeSet<Inc> =
            self.entries.values().filter_map(|e| e.inc).chain(self.gone.keys().copied()).chain(self.stored.values().copied()).collect();
        self.mark.retain(|inc, _| held.contains(inc));
        if changed || !self.index_ok {
            self.write_index()?;
        }
        Ok(changed)
    }

    /// Temporaries of writers that died: regular files and folders of
    /// exactly those name patterns, whose pid is gone or is this owner's
    /// (it holds the lock, and writes nothing during the check). No link is
    /// followed.
    fn sweep(&mut self) -> Result<bool, StoreError> {
        let mut dirs = vec![self.root.clone(), self.root.join(GONE)];
        for id in self.list_folders()? {
            dirs.push(self.folder(&id));
        }
        let mut swept = false;
        for d in dirs {
            let names: Vec<String> = self.list(&d)?.into_iter().filter_map(|(n, _)| n.into_string().ok()).collect();
            for name in names {
                let Some((_, pid)) = temp_of(&name) else { continue };
                if pid != self.pid && sys::alive(pid) {
                    continue;
                }
                let p = d.join(&name);
                let Some(m) = self.look(&p)? else { continue };
                if m.is_file() {
                    self.remove_file(&p)?;
                } else if m.is_dir() && name.contains(".new.") {
                    self.remove_dir(&p)?;
                } else {
                    continue;
                }
                swept = true;
            }
        }
        Ok(swept)
    }

    fn list_folders(&mut self) -> Result<Vec<PageId>, StoreError> {
        let root = self.root.clone();
        let mut out: Vec<PageId> =
            self.list(&root)?.into_iter().filter_map(|(n, t)| t.is_dir().then(|| PageId::parse(n.to_str()?)).flatten()).collect();
        out.sort();
        Ok(out)
    }

    /// Read the deletion records whose files changed.
    /// Read the deletion records whose files changed. A record is dropped
    /// only when its file is known gone: a folder that can't be listed, or
    /// a file that can't be looked at or read, fails the check and keeps
    /// every record the owner knew (Shady P2-4).
    fn scan_gone(&mut self) -> Result<bool, StoreError> {
        let dir = self.root.join(GONE);
        let mut seen = BTreeSet::new();
        let mut changed = false;
        for (name, _) in self.list(&dir)? {
            let Some(name) = name.to_str().map(str::to_string) else { continue };
            let Some(inc) = name.strip_suffix(".json").and_then(Inc::parse) else { continue };
            let p = dir.join(&name);
            let Some(st) = self.file_at(&p)? else { continue };
            if self.gone.get(&inc).is_some_and(|k| k.stat == st) {
                seen.insert(inc);
                continue;
            }
            let gone = match self.read_record(&p)? {
                Read::Missing => continue,
                Read::Value(v) => Gone::parse(&v).ok().filter(|g| g.inc == inc),
                Read::Bad | Read::Newer(_) => None,
            };
            seen.insert(inc);
            self.gone.insert(inc, Kept { gone, stat: st });
            changed = true;
        }
        let before = self.gone.len();
        self.gone.retain(|inc, _| seen.contains(inc));
        Ok(changed || self.gone.len() != before)
    }

    /// Write a deletion record (synced: a commit), and keep it.
    fn write_gone(&mut self, g: &Gone) -> Result<Option<String>, StoreError> {
        let dir = self.root.join(GONE);
        let mut made = None;
        if self.look(&dir)?.is_none() {
            self.mkdir(&dir)?;
            let root = self.root.clone();
            made = self.sync_after(&root)?;
        }
        let bytes = serde_json::to_vec(g).expect("a deletion record serializes");
        self.put(&dir, &format!("{}.json", g.inc), &bytes)?;
        let warning = self.sync_after(&dir)?;
        // Its stat, for the next scan; one that can't be read only makes
        // that scan read the record again.
        let st = there(&self.gone_path(&g.inc)).ok().flatten().as_ref().and_then(file_stat).unwrap_or_default();
        self.gone.insert(g.inc, Kept { gone: Some(g.clone()), stat: st });
        Ok(made.or(warning))
    }

    fn drop_gone(&mut self, inc: &Inc) -> Result<Option<String>, StoreError> {
        let p = self.gone_path(inc);
        self.remove_file(&p)?;
        self.gone.remove(inc);
        let dir = self.root.join(GONE);
        self.sync_after(&dir)
    }

    /// Finish what each deletion record's state says is left (§1.10).
    fn finish_moves(&mut self) -> Result<bool, StoreError> {
        let mut changed = false;
        let (mono, wall) = self.now();
        // Due as the keeper sees it, by the one rule: a check that the
        // keeper ran because it was due is the day's pass.
        let expire = self.expiry_due();
        let mut records: Vec<Gone> = self.gone().cloned().collect();
        records.sort_by_key(|g| (g.at_ms, g.inc));
        for g in records {
            match g.state {
                GoneState::Deleting => {
                    // A folder no record names stays `deleting` until one
                    // does: its move isn't claimed (Shady P2-3).
                    if !matches!(self.move_to_trash(&g)?, Move::Unknown) {
                        self.write_gone(&Gone { state: GoneState::Gone, ..g })?;
                        changed = true;
                    }
                }
                GoneState::Restoring => {
                    self.finish_restore(&g)?;
                    changed = true;
                }
                GoneState::Purging => {
                    self.finish_purge(&g)?;
                    changed = true;
                }
                GoneState::Purged => {
                    if !self.inside(&g.inc, &g.created) {
                        self.drop_gone(&g.inc)?;
                        changed = true;
                    }
                }
                GoneState::Gone => {
                    let past = g.content.as_ref().is_some_and(|c| c.until_ms <= wall);
                    if expire && past {
                        // Each outcome its own (§1.10; Shady, #22 Round 1,
                        // P2-1). A removal committed and not finished fails
                        // this check with what failed, as a journal already
                        // `purging` does above: it stays owed, and nothing
                        // runs past it, no later record's removal and no
                        // write this check admits. Its commit stays, counted
                        // by whoever ran the check. One that waits for a
                        // place committed nothing: the next day's expiry
                        // tries it again.
                        match self.removal(&g.inc)? {
                            Removal::Removed { .. } => changed = true,
                            Removal::Unfinished(e) => return Err(e),
                            Removal::Wait { .. } => {}
                        }
                    }
                }
            }
        }
        if expire {
            self.last_expiry = Some(mono);
        }
        Ok(changed)
    }

    /// A delete's step 2: `<id>/` to `.trash/<inc>/`, if its records say it
    /// is still that incarnation (Shady P2-3: read from the records, never
    /// from an index entry, which the delete has already dropped).
    fn move_to_trash(&mut self, g: &Gone) -> Result<Move, StoreError> {
        let folder = self.folder(&g.id);
        if self.look(&folder)?.is_none() {
            return Ok(Move::Elsewhere);
        }
        match self.folder_inc(&g.id)? {
            Some(inc) if inc == g.inc => {}
            Some(_) => return Ok(Move::Elsewhere),
            None => return Ok(Move::Unknown),
        }
        let trash = self.root.join(TRASH);
        if self.look(&trash)?.is_none() {
            self.mkdir(&trash)?;
        }
        let to = self.trash_path(&g.inc);
        self.rename(&folder, &to, false)?;
        self.entries.remove(&g.id);
        let root = self.root.clone();
        let w1 = self.sync_after(&root)?;
        let w2 = self.sync_after(&trash)?;
        Ok(Move::Moved(w1.or(w2)))
    }

    fn finish_restore(&mut self, g: &Gone) -> Result<Option<String>, StoreError> {
        let folder = self.folder(&g.id);
        let trash = self.trash_path(&g.inc);
        let rev = g.content.as_ref().map_or(0, |c| c.rev);
        let here = self.look(&folder)?.is_some();
        let ours = here && self.folder_inc(&g.id)?.is_none_or(|inc| inc == g.inc);
        if here && !ours {
            // Another page has the id: the restore didn't happen.
            return self.write_gone(&Gone { state: GoneState::Gone, ..g.clone() });
        }
        let t = self.root.join(TRASH);
        let root = self.root.clone();
        let in_trash = self.look(&trash)?.is_some();
        if !here && !in_trash {
            // Neither back nor in the trash: nothing to restore. The record
            // goes back to `gone`, keeping its receipts for a retry (§5.4).
            return self.write_gone(&Gone { state: GoneState::Gone, ..g.clone() });
        }
        if rev >= REV_MAX {
            // No next revision, so no restore (Shady P2-1): the record goes
            // back to `gone`, and the folder stays in, or goes back to, the
            // trash. `restore` refuses this before its commit; only a record
            // this build didn't write gets here.
            let mut warning = None;
            if here && !in_trash {
                self.rename(&folder, &trash, false)?;
                warning = self.sync_after(&root)?;
                warning = warning.or(self.sync_after(&t)?);
            }
            return Ok(warning.or(self.write_gone(&Gone { state: GoneState::Gone, ..g.clone() })?));
        }
        let mut warning = None;
        if !here {
            self.rename(&trash, &folder, false)?;
            // Both folders' syncs confirm that rename (Shady P2-8).
            warning = self.sync_after(&root)?;
            warning = warning.or(self.sync_after(&t)?);
        }
        // The decision's read (Shady R2-P2-1). One that failed fails here,
        // after the commit: the record stays `restoring`, with its
        // receipts, for the check to finish once it reads. The record goes
        // without this write only when what is there isn't this
        // incarnation's page at the record's revision: one revision on (it
        // was written), or damaged, missing or newer (the check takes it as
        // it finds it).
        // A page record below this owner's mark is never written over: it
        // comes back damaged, as it went (§1.4).
        let page = self.read_page(&g.id)?;
        if let Some(mut page) = page.filter(|p| p.inc == g.inc && p.rev == rev && self.below(&p.inc, p.rev).is_none()) {
            let wall = self.clock.wall_ms();
            page.rev = rev + 1;
            page.updated_ms = wall;
            page.writer = Writer { who: Who::User, at_ms: wall };
            if let Some(r) = g.receipts.iter().rev().find(|r| r.did == Did::Delete) {
                page.receipts.push(r.clone());
                let over = page.receipts.len().saturating_sub(RECEIPTS_MAX);
                page.receipts.drain(..over);
            }
            let dir = self.folder(&g.id);
            self.put(&dir, PAGE, &page.to_vec())?;
            self.raise(page.inc, page.rev);
            warning = warning.or(self.sync_after(&dir)?);
        }
        let w = self.drop_gone(&g.inc)?;
        self.entries.remove(&g.id);
        self.refresh(&g.id)?;
        Ok(warning.or(w))
    }

    /// Steps 2 and 3 of a removal for good: the files go, known gone, and
    /// only then the record becomes a marker or goes (Shady P2-4).
    fn finish_purge(&mut self, g: &Gone) -> Result<Option<String>, StoreError> {
        let trash = self.trash_path(&g.inc);
        self.remove_dir(&trash)?;
        let t = self.root.join(TRASH);
        let warning = if self.look(&t)?.is_some() { self.sync_after(&t)? } else { None };
        let w = if self.inside(&g.inc, &g.created) { self.write_gone(&g.marker())? } else { self.drop_gone(&g.inc)? };
        Ok(warning.or(w))
    }

    /// Hold each folder against its entry; read and project what differs.
    fn scan_pages(&mut self) -> Result<bool, StoreError> {
        let mut changed = false;
        let folders = self.list_folders()?;
        let before = self.entries.len();
        let keep: BTreeSet<PageId> = folders.iter().cloned().collect();
        self.entries.retain(|id, _| keep.contains(id));
        self.stored.retain(|id, _| keep.contains(id));
        changed |= self.entries.len() != before;
        for id in folders {
            changed |= self.refresh(&id)?;
        }
        Ok(changed)
    }

    fn stats_of(&mut self, id: &PageId) -> Result<Stats, StoreError> {
        let f = self.folder(id);
        Ok([self.file_at(&f.join(IDENT))?, self.file_at(&f.join(PAGE))?, self.file_at(&f.join(SAVED))?])
    }

    /// Read one folder again if its records changed (§1.4's table), or if
    /// a read was refused for it since (its mark, whatever its stats say).
    /// A read that fails fails the check: nothing is decided, moved or
    /// rebuilt on a record that couldn't be read (Shady P2-4), and a mark
    /// stays. One that settles the folder clears its mark, and counts it.
    fn refresh(&mut self, id: &PageId) -> Result<bool, StoreError> {
        let stats = self.stats_of(id)?;
        if let Some(e) = self.entries.get(id).filter(|e| e.stats == stats && !e.mark) {
            // As the index or the last check had it: its revision is one
            // this owner has taken (the start's check takes the index's
            // rows so, §1.4).
            if let (Some(inc), Some(s)) = (e.inc, &e.summary) {
                let rev = s.rev;
                self.raise(inc, rev);
            }
            return Ok(false);
        }
        let folder = self.folder(id);
        if self.look(&folder)?.is_none() {
            self.stored.remove(id);
            return Ok(self.entries.remove(id).is_some());
        }
        let ident = self.read_raw(&folder.join(IDENT))?;
        let page = self.read_raw(&folder.join(PAGE))?;
        let saved = self.read_raw(&folder.join(SAVED))?;
        let wall = self.clock.wall_ms();
        let mut entry = match unsupported(id, &ident.read, &page.read, &saved.read) {
            // A newer cards wrote one of them: left exactly as it is, with
            // the incarnation a record that names this folder says, or none
            // (Shady P2-2; Revision 3.3, P2-2).
            Some((format, inc, ident)) => Entry::other(id, inc, State::Unsupported(format), ident, stats),
            None => match &ident.read {
                Read::Value(iv) => match Ident::parse(iv) {
                    Ok(i) if &i.id == id => self.named(id, i, ident.bytes, page, saved)?,
                    // An identity record that names another folder isn't
                    // this one's: it reads as unreadable here (§1.4).
                    _ => self.lost_ident(id, true, page, saved, wall)?,
                },
                Read::Bad | Read::Newer(_) => self.lost_ident(id, true, page, saved, wall)?,
                Read::Missing => self.lost_ident(id, false, page, saved, wall)?,
            },
        };
        let old = self.entries.get(id);
        // Read whole and settled: a mark is cleared, and counted (§1.4).
        entry.cleared = old.map_or(0, |o| o.cleared + u64::from(o.mark));
        let changed = old != Some(&entry);
        self.stored.remove(id);
        self.entries.insert(id.clone(), entry);
        Ok(changed)
    }

    /// A folder whose identity record names it (§1.4's table): live, or
    /// damaged, or damaged to this owner alone (a lower `rev`).
    fn named(&mut self, id: &PageId, ident: Ident, ident_bytes: Option<Vec<u8>>, page: Raw, saved: Raw) -> Result<Entry, StoreError> {
        let inc = ident.inc;
        let p = match &page.read {
            Read::Value(pv) => match record::page(pv) {
                Ok(p) if ident.holds(&p) => p,
                _ => return self.damaged(id, ident, true),
            },
            Read::Missing => return self.damaged(id, ident, false),
            Read::Bad | Read::Newer(_) => return self.damaged(id, ident, true),
        };
        if let Some(mark) = self.below(&inc, p.rev) {
            // An earlier revision than this owner has taken: not taken, and
            // its files left exactly as they are (§1.4).
            let stats = self.stats_of(id)?;
            return Ok(Entry { behind: Some((p.rev, mark)), ..Entry::other(id, Some(inc), State::Damaged, Some(ident), stats) });
        }
        let (sgen, saved_bytes) = self.saved_gen(id, &inc, saved)?;
        self.raise(inc, p.rev);
        let fp = self.fingerprint([ident_bytes.as_deref(), page.bytes.as_deref(), saved_bytes.as_deref()]);
        let stats = self.stats_of(id)?;
        Ok(Entry { summary: Some(summary(&p, sgen)), fp: Some(fp), ..Entry::other(id, Some(inc), State::Live, Some(ident), stats) })
    }

    /// The kept values' count, and the bytes the fingerprint takes for
    /// them: a bad `saved.json`, or another incarnation's, is renamed aside
    /// and counts as not there (§1.4). A newer one never reaches here: its
    /// page is unsupported.
    fn saved_gen(&mut self, id: &PageId, inc: &Inc, saved: Raw) -> Result<(u64, Option<Vec<u8>>), StoreError> {
        match saved.read {
            Read::Missing => Ok((0, None)),
            Read::Value(v) => match Saved::parse(&v) {
                Ok(s) if &s.inc == inc => Ok((s.sgen, saved.bytes)),
                _ => {
                    self.set_aside(id, SAVED)?;
                    Ok((0, None))
                }
            },
            Read::Bad | Read::Newer(_) => {
                self.set_aside(id, SAVED)?;
                Ok((0, None))
            }
        }
    }

    /// Rename a bad record to `<name>.bad.<ms>`, keeping at most
    /// [`BAD_KEPT`] of them.
    fn set_aside(&mut self, id: &PageId, name: &str) -> Result<(), StoreError> {
        let dir = self.folder(id);
        let wall = self.clock.wall_ms();
        let mut to = dir.join(format!("{name}.bad.{wall}"));
        let mut k = 0;
        while to.exists() {
            k += 1;
            to = dir.join(format!("{name}.bad.{}", wall + k));
        }
        self.rename(&dir.join(name), &to, false)?;
        let prefix = format!("{name}.bad.");
        let mut bad: Vec<(u64, PathBuf)> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.filter_map(|e| {
                    let e = e.ok()?;
                    let n = e.file_name().into_string().ok()?;
                    let ms = n.strip_prefix(&prefix)?.parse().ok()?;
                    Some((ms, e.path()))
                })
                .collect()
            })
            .unwrap_or_default();
        bad.sort();
        while bad.len() > BAD_KEPT {
            let (_, p) = bad.remove(0);
            self.remove_file(&p)?;
        }
        self.sync_after(&dir)?;
        Ok(())
    }

    fn damaged(&mut self, id: &PageId, ident: Ident, bad: bool) -> Result<Entry, StoreError> {
        if bad {
            self.set_aside(id, PAGE)?;
        }
        let stats = self.stats_of(id)?;
        Ok(Entry::other(id, Some(ident.inc), State::Damaged, Some(ident), stats))
    }

    /// The identity record is missing (`had` false), unreadable, or names
    /// another folder (§1.4's table). Neither record is newer: that page is
    /// unsupported.
    fn lost_ident(&mut self, id: &PageId, had: bool, page: Raw, saved: Raw, wall: u64) -> Result<Entry, StoreError> {
        let dir = self.folder(id);
        let from_page = match &page.read {
            Read::Value(pv) => record::page(pv).ok().filter(|p| &p.id == id),
            _ => None,
        };
        if let Some(p) = &from_page
            && let Some(mark) = self.below(&p.inc, p.rev)
        {
            // An earlier revision than this owner has taken: nothing is
            // written or set aside, the identity record's loss included; its
            // identity is the page record's spare copy, in memory (§1.4).
            let ident = Ident {
                id: id.clone(),
                inc: p.inc,
                created_ms: p.updated_ms,
                owner: p.owner.clone(),
                created: Created::Lost,
                recovered: false,
            };
            let stats = self.stats_of(id)?;
            return Ok(Entry { behind: Some((p.rev, mark)), ..Entry::other(id, Some(p.inc), State::Damaged, Some(ident), stats) });
        }
        if had {
            self.set_aside(id, IDENT)?;
        }
        let (ident, live) = match &from_page {
            Some(p) => (
                Ident {
                    id: id.clone(),
                    inc: p.inc,
                    created_ms: p.updated_ms,
                    owner: p.owner.clone(),
                    created: Created::Lost,
                    recovered: false,
                },
                true,
            ),
            None => (
                Ident {
                    id: id.clone(),
                    inc: Inc::mint(mint()),
                    created_ms: wall,
                    owner: Owner { conv: Conv::parse("recovered").expect("a conversation's id"), cwd: "/".into(), cwd_given: "/".into() },
                    created: Created::Lost,
                    recovered: true,
                },
                false,
            ),
        };
        let bytes = serde_json::to_vec(&ident).expect("an identity record serializes");
        self.put(&dir, IDENT, &bytes)?;
        self.sync_after(&dir)?;
        if !live && matches!(page.read, Read::Bad | Read::Value(_)) {
            self.set_aside(id, PAGE)?;
        }
        let inc = ident.inc;
        Ok(match from_page {
            Some(p) => {
                // The identity record counts as the bytes the check wrote.
                let (sgen, saved_bytes) = self.saved_gen(id, &inc, saved)?;
                self.raise(inc, p.rev);
                let fp = self.fingerprint([Some(&bytes), page.bytes.as_deref(), saved_bytes.as_deref()]);
                let stats = self.stats_of(id)?;
                Entry { summary: Some(summary(&p, sgen)), fp: Some(fp), ..Entry::other(id, Some(inc), State::Live, Some(ident), stats) }
            }
            None => {
                let stats = self.stats_of(id)?;
                Entry::other(id, Some(inc), State::Damaged, Some(ident), stats)
            }
        })
    }

    // ── Writes ────────────────────────────────────────────────────────────

    /// A step after a commit: nothing can undo the commit, so its failure
    /// is left to the next check, which finishes what the record says is
    /// left (§1.4, §1.10), and the owner owes one. What failed is kept
    /// whole, for the answer or for a check it fails. Only a test's crash
    /// stops here.
    fn after<T>(&mut self, r: Result<T, StoreError>) -> Result<Result<T, StoreError>, StoreError> {
        match r {
            Ok(v) => Ok(Ok(v)),
            Err(StoreError::Crashed) => Err(StoreError::Crashed),
            Err(e) => {
                self.index_ok = false;
                self.owed = true;
                Ok(Err(e))
            }
        }
    }

    /// After a commit: project the folder again (its read back) and
    /// rewrite the index. Nothing here can undo the commit, so a failure is
    /// left to the next check (§1.4), and the owner owes one; only a test's
    /// crash stops it. Not read back, the entry is still the last check's,
    /// and a read of that page says it is stored until a check reads it.
    fn settle(&mut self, id: &PageId, inc: Inc) -> Result<(), StoreError> {
        // Only the read back can fail here: the index's write remembers its
        // own failure (`write_index`), and only a test's crash stops it.
        let r = self.refresh(id);
        if r.is_err() {
            self.stored.insert(id.clone(), inc);
        }
        match r.and_then(|_| self.write_index()) {
            Err(StoreError::Crashed) => Err(StoreError::Crashed),
            Err(_) => {
                self.index_ok = false;
                self.owed = true;
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }

    /// Whether another page may be made (§1.8): every folder counts.
    pub fn full(&self) -> bool {
        self.entries.len() >= PAGES_MAX
    }

    /// Make a page (§1.4): built aside in `<id>.new.<pid>.<n>/`, each file
    /// and the folder synced, then renamed to `<id>/`, refusing to replace
    /// anything. The rename is the commit.
    pub fn create(&mut self, ident: &Ident, page: &Page) -> Result<Committed, StoreError> {
        let n = self.next();
        let tmp = self.root.join(format!("{}.new.{}.{n}", ident.id, self.pid));
        let r = (|| {
            self.mkdir(&tmp)?;
            self.write_new(&tmp.join(IDENT), &serde_json::to_vec(ident).expect("an identity record serializes"))?;
            self.write_new(&tmp.join(PAGE), &page.to_vec())?;
            self.mkdir(&tmp.join(DATA))?;
            self.at(Step::SyncDir, &tmp)?;
            sys::sync_dir(&tmp).map_err(|e| StoreError::io(e, &tmp))?;
            let to = self.folder(&ident.id);
            self.rename(&tmp, &to, false)
        })();
        if let Err(e) = r {
            if let StoreError::Before { .. } = e {
                let _ = std::fs::remove_dir_all(&tmp);
            }
            return Err(e);
        }
        let mono = self.clock.mono_ms();
        self.deadlines.insert(ident.inc, mono + REPLAY_HORIZON_MS);
        // The mark is the commit's, whatever its read back finds (Shady's
        // Revision 3.6 pin 3).
        self.raise(ident.inc, page.rev);
        let root = self.root.clone();
        let warning = self.sync_after(&root)?;
        self.settle(&ident.id, ident.inc)?;
        Ok(Committed { warning, left: None })
    }

    /// Change a page (§1.4): its record by a temporary renamed over it.
    pub fn write_page(&mut self, page: &Page) -> Result<Committed, StoreError> {
        let dir = self.folder(&page.id);
        self.put(&dir, PAGE, &page.to_vec())?;
        self.raise(page.inc, page.rev);
        let warning = self.sync_after(&dir)?;
        self.settle(&page.id, page.inc)?;
        Ok(Committed { warning, left: None })
    }

    #[cfg_attr(not(test), allow(dead_code))]
    /// Keep form values (§2.5): `saved.json` by a temporary renamed over it.
    pub fn save(&mut self, id: &PageId, saved: &Saved) -> Result<Committed, StoreError> {
        let bytes = serde_json::to_vec(saved).expect("a saved record serializes");
        // Only a record the check would keep is written.
        if let Err(e) = Saved::parse(&serde_json::from_slice(&bytes).expect("it reads back")) {
            return Err(StoreError::Refused(format!("the kept values can't be stored ({e}); nothing changed")));
        }
        let dir = self.folder(id);
        self.put(&dir, SAVED, &bytes)?;
        let warning = self.sync_after(&dir)?;
        self.settle(id, saved.inc)?;
        Ok(Committed { warning, left: None })
    }

    /// Delete a page (§1.10): its deletion record written with
    /// `state:"deleting"` (the commit), its folder moved to the trash, the
    /// record made `gone`. At 256 deletion records an agent's delete first
    /// removes for good the oldest agent-deleted page past the horizon, or
    /// is refused; the user's removes the oldest deleted page.
    pub fn delete(&mut self, id: &PageId, by: By, own: Option<Receipt>) -> Result<Deleted, StoreError> {
        let Some(entry) = self.entries.get(id).cloned() else {
            return Err(StoreError::Refused(format!("cards_page: no page {id}")));
        };
        // Which incarnation the folder is, from its records (Shady P2-3):
        // the record names it, and the move is held to it. A row with none
        // can't be deleted by one (§1.4).
        let Some(inc) = entry.inc else {
            return Err(StoreError::Refused(format!(
                "cards_page: page {id} names no incarnation, so it can't be deleted by one. Nothing was deleted"
            )));
        };
        if self.folder_inc(id)? != Some(inc) {
            return Err(StoreError::Refused(format!(
                "cards_page: page {id}'s records don't say which page it is, so it can't be deleted by its incarnation. Nothing was deleted"
            )));
        }
        // The page's receipts and revision, read before anything is
        // committed, the removal for good that makes room included: a read
        // that failed refuses the delete, and nothing moves (Shady
        // R2-P2-1). A record that isn't a page of format 1 is a damaged
        // page's.
        let page = if entry.state == State::Live { self.read_page(id)? } else { None };
        let (made_room, w_room) = match self.deleted_n() >= GONE_MAX {
            true => {
                let (gone, at, w) = self.make_room(by)?;
                (Some((gone, at)), w)
            }
            false => (None, None),
        };
        let (receipts, rev, title) = match &page {
            Some(p) => {
                let mut r = p.receipts.clone();
                r.extend(own);
                let over = r.len().saturating_sub(record::GONE_RECEIPTS_MAX);
                r.drain(..over);
                (r, p.rev, p.title.clone())
            }
            None => (own.into_iter().collect(), 1, id.to_string()),
        };
        let ident = entry.ident.clone();
        let wall = self.clock.wall_ms();
        let g = Gone {
            id: id.clone(),
            inc,
            by,
            state: GoneState::Deleting,
            at_ms: wall,
            cwd: ident.as_ref().map_or_else(|| "/".to_string(), |i| i.owner.cwd.clone()),
            created: ident.as_ref().map_or(Created::Lost, |i| i.created.clone()),
            receipts,
            content: Some(GoneContent {
                hold: by == By::User && entry.state == State::Live,
                until_ms: wall.saturating_add(GONE_MS),
                rev,
                title,
            }),
        };
        let w0 = self.write_gone(&g)?;
        // Committed: what is left, the check finishes if it fails here.
        self.entries.remove(id);
        let r = self.move_to_trash(&g);
        let (w1, w2, left) = match self.after(r)? {
            // Moved, or nothing of it here: the record says so. Not moved
            // (a failure, or no record names the folder): it stays
            // `deleting`, which the check moves.
            Ok(m @ (Move::Moved(_) | Move::Elsewhere)) => {
                let w1 = if let Move::Moved(w) = m { w } else { None };
                let r = self.write_gone(&Gone { state: GoneState::Gone, ..g });
                match self.after(r)? {
                    Ok(w2) => (w1, w2, None),
                    Err(e) => (w1, None, Some(e.why())),
                }
            }
            Ok(Move::Unknown) => {
                self.owed = true;
                (None, None, Some(format!("no record in {} names its page", self.folder(id).display())))
            }
            Err(e) => (None, None, Some(e.why())),
        };
        let r = self.write_index();
        let _ = self.after(r)?;
        Ok(Deleted { committed: Committed { warning: w_room.or(w0).or(w1).or(w2), left }, made_room })
    }

    /// At 256 deletion records: remove one for good first (§1.10).
    fn make_room(&mut self, by: By) -> Result<(PageId, u64, Option<String>), StoreError> {
        let mono = self.clock.mono_ms();
        let mut oldest: Vec<&Gone> = self
            .gone()
            .filter(|g| g.state == GoneState::Gone)
            .filter(|g| {
                by == By::User || (g.by == By::Agent && !(matches!(g.created, Created::Kept { .. }) && mono < self.deadline(&g.inc)))
            })
            .collect();
        oldest.sort_by_key(|g| (g.at_ms, g.inc));
        let Some(g) = oldest.first().map(|g| (g.inc, g.id.clone(), g.at_ms)) else {
            return Err(StoreError::Refused(format!(
                "cards_page: {GONE_MAX} deleted pages are kept already; the user can remove some (Ctrl P, page: deleted). Nothing was deleted"
            )));
        };
        match self.purge(&g.0)? {
            Purged::Removed { warning, .. } => Ok((g.1, g.2, warning)),
            // Committed and not finished: no room is made (§1.10, row 14).
            // The record is `purging`, in its place and one of the 256.
            Purged::Unfinished { why } => Err(StoreError::NoRoom { id: g.1, at_ms: g.2, why }),
            Purged::Wait { in_ms } => Err(StoreError::Refused(format!(
                "cards_page: {GONE_MAX} deleted pages are kept already, and none can be removed for good for about {} minutes. \
                 Nothing was deleted",
                in_ms.div_ceil(60_000).max(1)
            ))),
        }
    }

    /// Remove a deleted incarnation for good (§1.10): count the places, and
    /// at [`MARKERS_MAX`] wait; else commit `purging`, remove its folder,
    /// then leave a marker if its create receipt is inside the horizon, or
    /// remove the record.
    pub fn purge(&mut self, inc: &Inc) -> Result<Purged, StoreError> {
        Ok(match self.removal(inc)? {
            Removal::Removed { marker, warning } => Purged::Removed { marker, warning },
            Removal::Unfinished(e) => Purged::Unfinished { why: e.why() },
            Removal::Wait { in_ms } => Purged::Wait { in_ms },
        })
    }

    /// [`Store::purge`], with the failure of a step after its commit kept
    /// whole.
    fn removal(&mut self, inc: &Inc) -> Result<Removal, StoreError> {
        let Some(g) = self.gone_of(inc).cloned() else {
            return Ok(Removal::Removed { marker: false, warning: None });
        };
        let mut w0 = None;
        match g.state {
            GoneState::Purged => return Ok(Removal::Removed { marker: true, warning: None }),
            GoneState::Purging => {}
            _ => {
                if self.places() >= MARKERS_MAX {
                    let mono = self.clock.mono_ms();
                    let soonest = self
                        .gone()
                        .filter(|g| g.state == GoneState::Purged)
                        .map(|g| self.deadline(&g.inc).saturating_sub(mono))
                        .min()
                        .unwrap_or(0);
                    return Ok(Removal::Wait { in_ms: soonest });
                }
                w0 = self.write_gone(&Gone { state: GoneState::Purging, ..g.clone() })?;
            }
        }
        let marker = self.inside(&g.inc, &g.created);
        // Committed: `finish_purge` reads no state, only what to remove.
        let r = self.finish_purge(&g);
        let finished = self.after(r)?;
        let r = self.write_index();
        let _ = self.after(r)?;
        // A step of `finish_purge` that failed left the record `purging`
        // (it is replaced by the marker, or removed, last): committed and
        // not finished, never removed (§1.10).
        Ok(match finished {
            Ok(w1) => Removal::Removed { marker, warning: w0.or(w1) },
            Err(e) => Removal::Unfinished(e),
        })
    }

    #[cfg_attr(not(test), allow(dead_code))]
    /// Restore a deleted incarnation (§1.10): the user's. Refused while a
    /// page has the id. The record says `restoring` (the commit), the folder
    /// comes back, the page moves one revision with the delete's receipt,
    /// and the record goes.
    pub fn restore(&mut self, inc: &Inc) -> Result<Committed, StoreError> {
        let Some(g) = self.gone_of(inc).cloned().filter(|g| matches!(g.state, GoneState::Gone | GoneState::Restoring)) else {
            return Err(StoreError::Refused(format!("{inc} isn't a deleted page here")));
        };
        if self.entries.contains_key(&g.id) || self.look(&self.folder(&g.id))?.is_some() {
            return Err(StoreError::Refused(format!("{} is in use by a newer page", g.id)));
        }
        if self.look(&self.trash_path(inc))?.is_none() {
            return Err(StoreError::Refused(format!("nothing of page {} is left in the trash; it can't be restored", g.id)));
        }
        // A restore moves `rev` (§1.10): at the last revision a version can
        // name there is no next one, and the same version back would make
        // an old delete's `base` valid again (Shady P2-1).
        if g.content.as_ref().is_some_and(|c| c.rev >= REV_MAX) {
            return Err(StoreError::Refused(format!(
                "page {} is at r{REV_MAX}, the last revision a version can name, so a restore can't move it on; it stays deleted",
                g.id
            )));
        }
        // Room (§1.8, §1.10), the last refusal: so `full` means that
        // deleting any one page lets this restore go. Counted after the
        // check before every write, which has finished any restore left
        // half way, so nothing is counted beside one. A restore already
        // committed is finished, never refused.
        if g.state == GoneState::Gone && self.full() {
            return Err(StoreError::Full);
        }
        let w0 = self.write_gone(&Gone { state: GoneState::Restoring, ..g.clone() })?;
        // Committed: what is left, the check finishes if it fails here. A
        // read of the page that fails leaves the record `restoring`, with
        // its receipts (Shady R2-P2-1).
        let r = self.finish_restore(&g);
        let finished = self.after(r)?;
        let r = self.write_index();
        let _ = self.after(r)?;
        Ok(match finished {
            Ok(w1) => Committed { warning: w0.or(w1), left: None },
            Err(e) => Committed { warning: w0, left: Some(e.why()) },
        })
    }
}

/// A record as it was read.
enum Read {
    Missing,
    Bad,
    Newer(record::Newer),
    Value(Value),
}

/// A record as it was read, and its bytes, when there was a file to read.
struct Raw {
    read: Read,
    bytes: Option<Vec<u8>>,
}

/// Whether a newer cards wrote any of a folder's records (§1.4, §1.7: then
/// the page is unsupported, whatever the others are): the newest format,
/// the incarnation the records name, and the identity if it reads as
/// format 1 and names this folder. The `inc` is said only by an identity
/// or page record whose `id` is the folder's name (§1.4; Shady, Revision
/// 3.3, P2-2): a format-1 identity's, else a newer identity's or page
/// record's header, else a format-1 page's. None names one: the page has
/// none, and none is made up for it.
fn unsupported(id: &PageId, ident: &Read, page: &Read, saved: &Read) -> Option<(u64, Option<Inc>, Option<Ident>)> {
    let newer = |r: &Read| match r {
        Read::Newer(n) => Some(n.clone()),
        _ => None,
    };
    let format = [ident, page, saved].into_iter().filter_map(newer).map(|n| n.format).max()?;
    let v1 = match ident {
        Read::Value(v) => Ident::parse(v).ok().filter(|i| &i.id == id),
        _ => None,
    };
    let names = |n: &record::Newer| n.id.as_ref() == Some(id);
    let page_v1 = || match page {
        Read::Value(v) => record::page(v).ok().filter(|p| &p.id == id).map(|p| p.inc),
        _ => None,
    };
    let inc = v1
        .as_ref()
        .map(|i| i.inc)
        .or_else(|| newer(ident).filter(names).and_then(|n| n.inc))
        .or_else(|| newer(page).filter(names).and_then(|n| n.inc))
        .or_else(page_v1);
    Some((format, inc, v1))
}

/// What a delete's move found (§1.10).
enum Move {
    /// Moved to the trash; and a folder's sync it couldn't confirm.
    Moved(Option<String>),
    /// Not there, or another incarnation's: nothing of this one to move.
    Elsewhere,
    /// There, and no record of it names an incarnation: not moved, and not
    /// claimed (Shady P2-3).
    Unknown,
}

fn summary(p: &Page, sgen: u64) -> Summary {
    Summary {
        title: p.title.clone(),
        sub: p.sub.clone(),
        rev: p.rev,
        updated_ms: p.updated_ms,
        writer: p.writer.clone(),
        blocks: p.blocks.len(),
        sources: p.sources.len(),
        chat: p.chat.as_ref().map(|c| Chat { bind: c.bind, conv: c.conv.clone(), cwd_given: c.cwd_given.clone() }),
        sgen,
    }
}

/// The fingerprint as the index keeps it: 64 hex digits.
fn hex(fp: &Fp) -> String {
    fp.iter().map(|b| format!("{b:02x}")).collect()
}

fn fp_of(s: &str) -> Option<Fp> {
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) {
        return None;
    }
    let mut fp = [0u8; 32];
    for (i, b) in fp.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(fp)
}

/// A row of `index.json`: the check's projection, with the stats it was
/// read at, its fingerprint and the page's chat (§1.4), so a start whose
/// stats match reads no file. No mark is written. A row damaged to this
/// owner alone says so, and no start takes it: the next owner reads its
/// folder again (Shady's Revision 3.6 pin 1).
fn row_of(e: &Entry) -> Value {
    let state = match e.state {
        State::Live => "live",
        State::Damaged => "damaged",
        State::Unsupported(_) => "unsupported",
    };
    let mut row = json!({
        "id": e.id, "inc": e.inc, "state": state,
        "stats": e.stats.iter().map(|s| s.map(|(a, b, c, d)| json!([a, b, c, d]))).collect::<Vec<_>>(),
        "fp": e.fp.as_ref().map(hex), "chat": null,
    });
    if let State::Unsupported(f) = e.state {
        row["format"] = json!(f);
    }
    if let Some((rev, mark)) = e.behind {
        row["behind"] = json!([rev, mark]);
    }
    if let Some(i) = &e.ident {
        row["ident"] = serde_json::to_value(i).expect("an identity record serializes");
    }
    if let Some(s) = &e.summary {
        row["title"] = json!(s.title);
        row["sub"] = json!(s.sub);
        row["rev"] = json!(s.rev);
        row["updated_ms"] = json!(s.updated_ms);
        row["writer"] = serde_json::to_value(&s.writer).expect("a writer serializes");
        row["blocks"] = json!(s.blocks);
        row["sources"] = json!(s.sources);
        row["chat"] = s.chat.as_ref().map_or(Value::Null, |c| json!({ "bind": c.bind, "conv": c.conv, "cwd_given": c.cwd_given }));
        row["sgen"] = json!(s.sgen);
    }
    row
}

/// A row read back: only what its stats will be held against. A row of an
/// index written before R2a.1b has no fingerprint and no `chat` of this
/// shape: it is none, and its folder is read once (§1.4). So is a row
/// damaged to the owner that wrote it alone.
fn entry_of(row: &Value) -> Option<Entry> {
    let id = PageId::parse(row.get("id")?.as_str()?)?;
    if row.get("behind").is_some() {
        return None;
    }
    let inc = match row.get("inc")? {
        Value::Null => None,
        v => Some(Inc::parse(v.as_str()?)?),
    };
    let fp = match row.get("fp")? {
        Value::Null => None,
        v => Some(fp_of(v.as_str()?)?),
    };
    let chat = match row.get("chat")? {
        Value::Null => None,
        c => Some(Chat {
            bind: BindId::parse(c.get("bind")?.as_str()?)?,
            conv: Conv::parse(c.get("conv")?.as_str()?)?,
            cwd_given: c.get("cwd_given")?.as_str()?.to_string(),
        }),
    };
    let stats_v = row.get("stats")?.as_array()?;
    if stats_v.len() != 3 {
        return None;
    }
    let mut stats: Stats = [None; 3];
    for (i, s) in stats_v.iter().enumerate() {
        stats[i] = match s {
            Value::Null => None,
            Value::Array(a) if a.len() == 4 => Some((a[0].as_u64()?, a[1].as_i64()?, a[2].as_i64()?, a[3].as_u64()?)),
            _ => return None,
        };
    }
    let ident = match row.get("ident") {
        Some(v) => Some(Ident::parse(v).ok()?),
        None => None,
    };
    let state = match row.get("state")?.as_str()? {
        "live" => State::Live,
        "damaged" => State::Damaged,
        "unsupported" => State::Unsupported(row.get("format")?.as_u64()?),
        _ => return None,
    };
    let summary = if state == State::Live {
        // A live row has its incarnation and its fingerprint.
        inc?;
        fp?;
        let writer = match row.get("writer")? {
            w if w.get("user") == Some(&Value::Bool(true)) => Writer { who: Who::User, at_ms: w.get("at_ms")?.as_u64()? },
            w => Writer { who: Who::Conv(Conv::parse(w.get("conv")?.as_str()?)?), at_ms: w.get("at_ms")?.as_u64()? },
        };
        Some(Summary {
            title: row.get("title")?.as_str()?.to_string(),
            sub: row.get("sub")?.as_str().map(str::to_string),
            rev: u32::try_from(row.get("rev")?.as_u64()?).ok()?,
            updated_ms: row.get("updated_ms")?.as_u64()?,
            writer,
            blocks: row.get("blocks")?.as_u64()? as usize,
            sources: row.get("sources")?.as_u64()? as usize,
            chat,
            sgen: row.get("sgen")?.as_u64()?,
        })
    } else {
        None
    };
    let fp = fp.filter(|_| state == State::Live);
    Some(Entry { summary, fp, ..Entry::other(&id, inc, state, ident, stats) })
}

#[cfg(test)]
pub(crate) mod tests;
