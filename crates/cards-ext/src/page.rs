//! The `page` tool (`docs/pages.md` §5), which the model sees as
//! `cards_page`, and the store it owns (§1.3, §1.4, §1.10). R1b: it makes
//! `markdown`, `stats` and `status`, typed, and reads no source.
//!
//! **Declared** only when the manifest's `pages` config is on and `HOME`
//! names the roots (check 1, §1.3). **Served** only once the parent has
//! proven itself the daemon of the default roots (checks 2 and 3,
//! [`roots`], [`proof`]). Check 2 is answered at `initialize` from its own
//! params. Check 3 runs after `initialize` is answered, on its own thread
//! ([`Pages::start`]), and until it holds nothing under any `pages/` is
//! opened. Then this process takes the store's lock, runs the check and
//! owns the store ([`store`]); it reads the parent's pid again before each
//! write and every 5 s, and stops when it changed.
//!
//! **Readings** (agent-visible, where the design leaves a choice):
//! - a call that parses counts toward the rate, refused or not (blocks
//!   count only calls they accept; here the store refuses after counting,
//!   since a call can't be uncounted once applied), and reads and lists
//!   count;
//! - `already applied · …` and `restored since` are the result's second
//!   line: the first is always exactly an envelope (§5.3), which the desk
//!   binds;
//! - a replay of a deleted page's create answers with the version it had
//!   when deleted (from a marker, the last its receipts name, or r1);
//! - a new page's result says `New page.` alone: this build reads no
//!   source, so it names no folder a source may read; and `No desk is
//!   showing pages now.`, since no desk connects before R2;
//! - at 64 pages the refusal names the caller's folder's three pages
//!   untouched longest, never another folder's;
//! - times are shown in UTC: the host passes no `TZ`;
//! - the time a page was deleted is the deletion record's wall time.

pub mod clock;
pub mod folder;
pub mod lane;
pub mod proof;
pub mod roots;
pub mod store;
pub mod sys;
pub mod text;

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use cards_spec::page::call::{Call, Change, Envelope, Note, Offer, ReadWhat, parse_call};
use cards_spec::page::ids::{Conv, Inc, Ver};
use cards_spec::page::kind::Kind;
use cards_spec::page::model::{Actor, Did, Owner, Page, Receipt, Who};
use cards_spec::page::record::{By, Created, Gone, GoneState, Ident};
use cards_spec::page::{CATALOG, GONE_MAX, PAGES_MAX, PageId};
use serde_json::Value;

use self::clock::Clock;
use self::proof::{Found, Proven};
use self::roots::Roots;
use self::store::{Checked, OpenError, State, Store, StoreError, Unread};
use crate::chats::{CHATS_MAX, Chats};
use crate::tool::Refusal;

/// The tool's name as the extension declares it; the model sees `cards_page`.
pub const NAME: &str = "page";
/// The manifest's config key (`extension.cards.pages`), default `false`.
pub const GATE: &str = "pages";
/// R1b's description: what this build makes, and nothing else (§5.6, §7.4).
pub const DESCRIPTION: &str = include_str!("description-page.md");
/// R1b's schema: §5.7, cut to what this build makes.
pub const SCHEMA: &str = include_str!("schema-page.json");
pub const PREFIX: &str = "cards_page: ";
pub const WORKER: &str = "cards_page: only the main chat makes pages";
pub const NO_CHAT: &str = "cards_page: this host doesn't say which chat is calling, and a page needs an owner";
pub const GONE_PARENT: &str = "cards_page: this chat's daemon has stopped; pages are closed. Nothing was made";

/// What R1b makes and reads (§10): three kinds, typed, and no source.
pub const OFFER: Offer = Offer { kinds: &[Kind::Markdown, Kind::Stats, Kind::Status], froms: &[] };

/// §5.5, per chat.
pub const CALLS_PER_MINUTE: usize = 20;
pub const CALLS_PER_TEN_MINUTES: usize = 120;
const MINUTE: Duration = Duration::from_secs(60);
/// How long a call waits on a proof in progress (§1.3).
pub const CALL_WAITS: Duration = Duration::from_secs(2);
/// How often the owner reads its parent's pid again, and tries for a lock
/// another process holds (§1.3).
pub const KEEPER_EVERY: Duration = Duration::from_secs(5);
/// Discovery's attempts after `initialize` (§1.3): at once, then at 250 ms,
/// 500 ms and 1 s, then every 2 s for a minute; after that, only at a call.
pub const DISCOVERY: [u64; 4] = [0, 250, 500, 1000];
pub const DISCOVERY_EVERY_MS: u64 = 2000;
pub const DISCOVERY_FOR_MS: u64 = 60_000;

/// Whether `initialize`'s `params.config` turns pages on: as blocks read
/// theirs ([`crate::block::gate`]).
pub fn gate(config: Option<&Value>) -> bool {
    crate::block::gate_of(config, GATE, "pages")
}

/// The process around the tool: what the binary gives, a test replaces.
#[derive(Clone)]
pub struct Env {
    pub clock: Arc<dyn Clock>,
    pub ppid: Arc<dyn Fn() -> u32 + Send + Sync>,
    pub version: &'static str,
    /// The real process exits when its parent is gone (§1.3); a test's
    /// doesn't.
    pub exit_when_orphaned: bool,
    /// The real process serves the pages lane once it owns the store
    /// (§7.2); a test binds it itself.
    pub lane: bool,
}

impl Env {
    pub fn system() -> Self {
        Env {
            clock: Arc::new(clock::System),
            ppid: Arc::new(sys::ppid),
            version: env!("CARGO_PKG_VERSION"),
            exit_when_orphaned: true,
            lane: true,
        }
    }
}

#[derive(Default)]
struct Disc {
    proven: Option<Proven>,
    last: Option<Found>,
    running: bool,
    /// The keeper has started: once, with the first proof.
    keeping: bool,
}

impl Disc {
    /// The proof held: keep it, and say whether the keeper starts now. It
    /// starts with the first proof, whoever obtained it, discovery or a
    /// call past discovery's minute, and never twice (Shady P2-5).
    fn prove(&mut self, p: Proven) -> bool {
        self.proven = Some(p);
        self.last = None;
        !std::mem::replace(&mut self.keeping, true)
    }
}

#[derive(Default)]
struct Own {
    store: Option<Store>,
    /// The owner's changes, counted for the lane (§7.2): with the store.
    feed: Option<lane::Feed>,
    /// The lane, while it is served.
    lane: Option<lane::Lane>,
    /// Why the store can't be owned yet (another process holds it).
    busy: Option<String>,
    /// The parent is gone: closed for good.
    gone: bool,
}

impl Own {
    /// Closed for good: the store let go, and the lane taken out, to be
    /// stopped once the lock is let go (its connections take it).
    fn close(&mut self) -> Option<lane::Lane> {
        self.store = None;
        self.feed = None;
        self.gone = true;
        self.lane.take()
    }
}

struct Shared {
    roots: Roots,
    env: Env,
    disc: Mutex<Disc>,
    cv: Condvar,
    own: Mutex<Own>,
    /// What waits on the lane: parked waits, the accept loop.
    hub: Arc<lane::Hub>,
    #[cfg(test)]
    probe: Probe,
}

impl Shared {
    fn new(roots: Roots, env: Env, disc: Disc, own: Own) -> Shared {
        Shared {
            roots,
            env,
            disc: Mutex::new(disc),
            cv: Condvar::new(),
            own: Mutex::new(own),
            hub: Arc::default(),
            #[cfg(test)]
            probe: Probe::default(),
        }
    }
}

/// A test's view of an attempt (Shady R2-P3-1): a pause between its proof
/// and its store, and the store's opens, counted.
#[cfg(test)]
#[derive(Default)]
struct Probe {
    between: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    opens: std::sync::atomic::AtomicUsize,
    /// The faults each open of the store is given (a start's, §1.10 row 17).
    hook: Mutex<Option<Arc<dyn Fn() -> store::Hook + Send + Sync>>>,
}

pub struct Pages {
    shared: Arc<Shared>,
    /// Check 2 failed, or the parent isn't a daemon: every call is told so.
    closed: Option<String>,
    started: bool,
    rate: Rate,
}

impl Pages {
    /// `initialize` with `pages` on: check 1 (no `HOME`, no tool) and check
    /// 2, from the params alone. Nothing is opened here.
    pub fn initialize(params: &Value, home: Option<std::ffi::OsString>, env: Env) -> Option<Pages> {
        let roots = Roots::from_home(home)?;
        let mut closed = roots.check_plugin_root(params.get("plugin_root").and_then(Value::as_str)).err();
        if closed.is_none() && roots::parent_is_daemon((env.ppid)()) == Some(false) {
            closed = Some(roots::IN_PROCESS.to_string());
        }
        let shared = Arc::new(Shared::new(roots, env, Disc::default(), Own::default()));
        Some(Pages { shared, closed, started: false, rate: Rate::default() })
    }

    /// For tests of the tool: a store already proven, at `dir/pages`.
    #[cfg(test)]
    pub fn proven(roots: Roots, profile: Option<&str>, env: Env, hook: Option<store::Hook>) -> Result<Pages, OpenError> {
        let pid = (env.ppid)();
        let dir = roots.profile_dir(profile);
        let store = Store::open(&dir, profile, env.clock.clone(), hook)?;
        let disc = Disc {
            proven: Some(Proven {
                pid,
                profile: profile.map(str::to_string),
                generation: 1,
                boot_id: String::new(),
                record: "test".into(),
            }),
            ..Disc::default()
        };
        let own = Own { feed: Some(lane::Feed::new(&store)), store: Some(store), ..Own::default() };
        let shared = Arc::new(Shared::new(roots, env, disc, own));
        Ok(Pages { shared, closed: None, started: true, rate: Rate::default() })
    }

    /// For tests of a start (§1.10 row 17): the parent proven and the store
    /// not opened yet; each open is given `hook()`'s faults.
    #[cfg(test)]
    pub fn unopened(roots: Roots, env: Env, hook: Arc<dyn Fn() -> store::Hook + Send + Sync>) -> Pages {
        let pid = (env.ppid)();
        let disc = Disc {
            proven: Some(Proven { pid, profile: None, generation: 1, boot_id: String::new(), record: "test".into() }),
            ..Disc::default()
        };
        let shared = Arc::new(Shared::new(roots, env, disc, Own::default()));
        *shared.probe.hook.lock().expect("probe") = Some(hook);
        Pages { shared, closed: None, started: true, rate: Rate::default() }
    }

    /// After `initialize` is answered: discovery on its own thread, then the
    /// keeper. Never inside `initialize` (§1.3).
    pub fn start(&mut self) {
        if self.started || self.closed.is_some() {
            return;
        }
        self.started = true;
        let shared = self.shared.clone();
        std::thread::spawn(move || discover(&shared));
    }

    /// Run `f` on the store, if this process owns it (for tests).
    #[cfg(test)]
    pub fn with_store<T>(&self, f: impl FnOnce(&mut Store) -> T) -> Option<T> {
        self.shared.own.lock().expect("own").store.as_mut().map(f)
    }

    /// One `tool.call` of `page`.
    pub fn call(&mut self, params: &Value, now: Instant) -> Result<String, Refusal> {
        if crate::tool::chat_of(params).is_none() {
            return Err(Refusal::refused(WORKER.into()));
        }
        let Some(conv) = params.get("session_id").and_then(Value::as_str).and_then(Conv::parse) else {
            return Err(Refusal::refused(NO_CHAT.into()));
        };
        let call = parse_call(params.get("input").unwrap_or(&Value::Null), &OFFER).map_err(|e| Refusal::invalid(format!("{PREFIX}{e}")))?;
        if let Some(c) = &self.closed {
            return Err(Refusal::refused(c.clone()));
        }
        self.rate.admit(conv.as_str(), now).map_err(Refusal::refused)?;
        let cwd_given = params.get("cwd").and_then(Value::as_str);
        let cwd = folder::canonical(cwd_given)
            .map_err(|why| Refusal::refused(format!("{PREFIX}this chat's folder can't be resolved ({why}); a page needs one")))?;
        let mut own = self.ready()?;
        let parent = proven_parent(&self.shared);
        let at = Caller {
            conv: conv.clone(),
            cwd,
            cwd_given: cwd_given.unwrap_or_default().to_string(),
            roots: &self.shared.roots,
            env: &self.shared.env,
            parent,
        };
        let store = own.store.as_mut().expect("ready");
        let r = at.serve(store, &call);
        lane::changed(&self.shared, &mut own);
        if matches!(&r, Err(r) if r.message == GONE_PARENT) {
            let lane = own.close();
            drop(own);
            if let Some(l) = lane {
                l.stop();
            }
        }
        r
    }

    /// The store, once the parent is proven and this process holds the
    /// lock; or the refusal that says why not (§1.3).
    fn ready(&self) -> Result<MutexGuard<'_, Own>, Refusal> {
        let s = &self.shared;
        let proven = {
            let mut d = s.disc.lock().expect("disc");
            if d.proven.is_none() && !d.running {
                d.running = true;
                let shared = s.clone();
                std::thread::spawn(move || attempt(&shared));
            }
            // An attempt has 2 s from its connect; one under way when the
            // call came ends inside this.
            let deadline = Instant::now() + CALL_WAITS + Duration::from_millis(250);
            while d.proven.is_none() && d.running {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                d = s.cv.wait_timeout(d, left).expect("disc").0;
            }
            match (&d.proven, &d.last) {
                (Some(p), _) => p.clone(),
                (None, Some(f)) => return Err(Refusal::refused(f.to_string())),
                (None, None) => return Err(Refusal::refused(Found::Pending.to_string())),
            }
        };
        let mut own = s.own.lock().expect("own");
        if own.gone {
            return Err(Refusal::refused(GONE_PARENT.into()));
        }
        if own.store.is_none() {
            open(s, &proven, &mut own);
        }
        match (&own.store, &own.busy) {
            (Some(_), _) => Ok(own),
            (None, Some(why)) => Err(Refusal::refused(why.clone())),
            (None, None) => Err(Refusal::refused(format!("{PREFIX}the page store can't be opened. Nothing was made"))),
        }
    }
}

/// Discovery's attempts (§1.3), in ms from its start: [`DISCOVERY`], then
/// every [`DISCOVERY_EVERY_MS`] to [`DISCOVERY_FOR_MS`]. App control's
/// relay proves its parent on the same schedule.
pub fn discovery_times() -> Vec<u64> {
    let mut times: Vec<u64> = DISCOVERY.to_vec();
    let mut t = DISCOVERY_EVERY_MS;
    while t <= DISCOVERY_FOR_MS {
        times.push(t);
        t += DISCOVERY_EVERY_MS;
    }
    times
}

/// Sleep until `at` ms after `start`, if that is still ahead.
pub fn sleep_until(start: Instant, at: u64) {
    let due = start + Duration::from_millis(at);
    if let Some(wait) = due.checked_duration_since(Instant::now()) {
        std::thread::sleep(wait);
    }
}

/// Discovery's schedule (§1.3), stopping once proven.
fn discover(s: &Arc<Shared>) {
    let start = Instant::now();
    for at in discovery_times() {
        sleep_until(start, at);
        {
            let mut d = s.disc.lock().expect("disc");
            if d.proven.is_some() {
                break;
            }
            if d.running {
                continue;
            }
            d.running = true;
        }
        attempt(s);
    }
}

/// One attempt, its `running` already set; then, if it held, the store,
/// and with the first proof the keeper.
fn attempt(s: &Arc<Shared>) {
    let run = s.roots.run.clone();
    let shown = s.roots.shown(&run);
    let ppid = s.env.ppid.clone();
    let r = proof::attempt(&run, &shown, &*ppid, s.env.version);
    if publish(s, r) {
        let s = s.clone();
        std::thread::spawn(move || keep(&s));
    }
    s.cv.notify_all();
}

/// An attempt's result, kept under `disc`; then, if it held, the store
/// opened under `own`. Whether the keeper starts now (the first proof).
fn publish(s: &Arc<Shared>, r: Result<Proven, Found>) -> bool {
    let (proven, keeper) = {
        let mut d = s.disc.lock().expect("disc");
        d.running = false;
        match r {
            Ok(p) => {
                let keeper = d.prove(p.clone());
                (Some(p), keeper)
            }
            Err(f) => {
                d.last = Some(f);
                (None, false)
            }
        }
    };
    #[cfg(test)]
    if let Some(pause) = s.probe.between.lock().expect("probe").take() {
        pause();
    }
    if let Some(p) = proven {
        let mut own = s.own.lock().expect("own");
        // `disc` is let go before `own` is taken, so a call can come
        // between: it sees the proof, and opens the store, or then finds
        // the parent gone and closes pages for good (Shady R2-P3-1). Either
        // way nothing is opened here: no second open of the store this
        // process holds, and none after the closing.
        if own.store.is_none() && !own.gone {
            open(s, &p, &mut own);
        }
    }
    keeper
}

/// Take the store's lock and run the check (§1.3), or say why not. Then,
/// and only then, the lane is bound (§7.2).
fn open(s: &Arc<Shared>, p: &Proven, own: &mut Own) {
    #[cfg(test)]
    s.probe.opens.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = s.roots.profile_dir(p.profile.as_deref());
    #[cfg(test)]
    let hook = s.probe.hook.lock().expect("probe").as_ref().map(|h| h());
    #[cfg(not(test))]
    let hook = None;
    match Store::open(&dir, p.profile.as_deref(), s.env.clock.clone(), hook) {
        Ok(store) => {
            own.feed = Some(lane::Feed::new(&store));
            own.store = Some(store);
            own.busy = None;
            if s.env.lane && own.lane.is_none() {
                match lane::bind(s, &s.roots.run, lane::Cfg::of(p)) {
                    Ok(l) => own.lane = Some(l),
                    Err(lane::Dormant(why)) => eprintln!("cards: the pages lane isn't served: {why}"),
                }
            }
        }
        Err(OpenError::Busy(pid)) => {
            let pid = pid.map_or_else(String::new, |p| format!(" (pid {p})"));
            own.busy = Some(format!("{PREFIX}another cards process owns this profile's pages{pid}"));
        }
        Err(OpenError::NotPrivate(why) | OpenError::NotAStore(why) | OpenError::Io(why)) => {
            let home = s.roots.home.to_string_lossy();
            let why = if home.len() > 1 { why.replace(&format!("{home}/"), "~/") } else { why };
            own.busy = Some(format!("{PREFIX}{why}; pages stay closed. Nothing was made"));
        }
    }
}

/// The owner's keeper (§1.3, §1.10): every 5 s, [`keep_once`]; when the
/// parent is gone, exit.
fn keep(s: &Arc<Shared>) {
    let parent = s.disc.lock().expect("disc").proven.as_ref().map(|p| p.pid);
    loop {
        std::thread::sleep(KEEPER_EVERY);
        if !keep_once(s, parent) {
            if s.env.exit_when_orphaned {
                eprintln!("cards: the daemon that started this process is gone; pages closed");
                std::process::exit(0);
            }
            return;
        }
    }
}

/// One round of the keeper: the parent's pid read again (gone: stop
/// serving and free the lock, and say so), a lock another process held
/// tried again (a start whose check failed among them, §1.10 row 17), and
/// the check when it is due (records past their 30 days) or owed: a step
/// after a commit failed (a folder's sync not confirmed among them), or
/// the last check did (§1.4).
fn keep_once(s: &Arc<Shared>, parent: Option<u32>) -> bool {
    let mut own = s.own.lock().expect("own");
    if Some((s.env.ppid)()) != parent {
        let lane = own.close();
        drop(own);
        if let Some(l) = lane {
            l.stop();
        }
        return false;
    }
    match own.store.as_mut() {
        Some(store) => {
            if store.expiry_due() || store.owed() {
                // What it did before a failure is counted too.
                let _ = store.check();
                lane::changed(s, &mut own);
            }
        }
        None => {
            let p = s.disc.lock().expect("disc").proven.clone();
            if let Some(p) = p {
                open(s, &p, &mut own);
            }
        }
    }
    true
}

// ── A write's admission, from either lane ────────────────────────────────

/// Why a write wasn't admitted.
enum Fence {
    /// The proven parent is gone: pages close for good.
    ParentGone,
    /// The check before it failed: nothing was written.
    Check(StoreError),
}

/// Before each write, the tool's or the socket's, under `own` (§1.3,
/// §1.4): the parent's pid read again against the proven one, then the
/// check, which finishes what an earlier write left to it (a record's
/// journal, a marker whose horizon ended) before this write reads any
/// state. The caller keeps `own` from here to its write's end.
fn admit(parent: Option<u32>, env: &Env, store: &mut Store) -> Result<(), Fence> {
    if parent.is_some_and(|p| (env.ppid)() != p) {
        return Err(Fence::ParentGone);
    }
    store.check().map(|_| ()).map_err(Fence::Check)
}

/// The proven parent's pid, if any (read under `own`, as each write does).
fn proven_parent(s: &Shared) -> Option<u32> {
    s.disc.lock().expect("disc").proven.as_ref().map(|p| p.pid)
}

// ── A call against the store ──────────────────────────────────────────────

struct Caller<'a> {
    conv: Conv,
    cwd: String,
    cwd_given: String,
    roots: &'a Roots,
    env: &'a Env,
    parent: Option<u32>,
}

fn refused(s: impl std::fmt::Display) -> Refusal {
    Refusal::refused(format!("{PREFIX}{s}"))
}

fn store_failed(e: StoreError) -> Refusal {
    match e {
        StoreError::Before { error, dir } => refused(format!("couldn't store the page ({error} on {}); nothing changed", dir.display())),
        StoreError::Crashed => refused("couldn't store the page (stopped); nothing changed"),
        StoreError::Refused(r) => Refusal::refused(r),
        e @ (StoreError::NoRoom { .. } | StoreError::Full) => refused(format!("{}; nothing changed", e.why())),
    }
}

/// A write whose admission's check failed (§1.4, §1.10 A1 and A3): nothing
/// of it ran. In words that name no page (the folder comes first, and the
/// check held no caller to one), and never `nothing changed`: an earlier
/// sending of it may have committed.
fn unchecked(e: &StoreError) -> Refusal {
    refused(format!("the store couldn't be checked before this write ({}). This call did nothing. Send it again later", e.why()))
}

/// A record that couldn't be read now (a mode, an I/O error): said as that,
/// never as a damaged page (Shady R2-P2-1).
fn read_failed(id: &PageId, e: StoreError) -> Refusal {
    match e {
        StoreError::Before { error, dir } => refused(format!("couldn't read page {id} ({error} on {}); nothing changed", dir.display())),
        e => store_failed(e),
    }
}

/// A page that isn't live, in §1.4's words for it: damaged (a bad record,
/// kept beside it), or damaged to this owner alone (an earlier revision
/// than it took, left as it is).
fn not_live(id: &PageId, e: &store::Entry) -> Refusal {
    match e.behind {
        Some((was, mark)) => refused(format!(
            "{id}'s file was replaced by an earlier revision (r{was}, after r{mark}). It isn't used while this cards runs, \
             and nothing was changed in it. Tell the user: they can delete the page, or restart synaps to take it as r{was}"
        )),
        None => refused(format!("{id}'s file is damaged (kept beside it); use another id, or ask the user to delete it")),
    }
}

/// A read the store refused (§1.4), in the tool's words: nothing of what
/// was read is in them.
fn unread(id: &PageId, u: Unread) -> Refusal {
    refused(match u {
        Unread::Stored => {
            format!("{id}'s last change is stored. It can't be read until the store's next check passes; try again in a moment")
        }
        Unread::Failed(why) => {
            format!("couldn't read {id} ({why}); nothing was read. The store tries again within a few seconds; read it again then")
        }
        Unread::Changed => format!(
            "{id}'s files aren't the page they were when last checked; nothing was read. The store checks them within a few seconds; \
             read it again then"
        ),
    })
}

/// The result with what a commit said after it.
fn with(head: String, lines: impl IntoIterator<Item = String>) -> String {
    let mut out = vec![head];
    out.extend(lines);
    out.join("\n")
}

impl Caller<'_> {
    fn now(&self) -> u64 {
        self.env.clock.wall_ms()
    }

    fn when(&self, at_ms: u64) -> String {
        clock::shown(at_ms, self.now())
    }

    fn shown(&self, p: &str) -> String {
        folder::shown(p, &self.roots.home)
    }

    fn belongs(&self, id: &PageId, cwd: &str) -> Refusal {
        refused(format!("page {id} belongs to {}; use another id", self.shown(cwd)))
    }

    /// A write's admission ([`admit`]): the parent, then the check.
    fn admit(&self, store: &mut Store) -> Result<(), Refusal> {
        admit(self.parent, self.env, store).map_err(|f| match f {
            Fence::ParentGone => Refusal::refused(GONE_PARENT.into()),
            Fence::Check(e) => unchecked(&e),
        })
    }

    fn who(&self, w: &Who) -> &'static str {
        match w {
            Who::User => "the user",
            Who::Conv(c) if *c == self.conv => "this chat",
            Who::Conv(_) => "another chat in this folder",
        }
    }

    fn serve(&self, store: &mut Store, call: &Call) -> Result<String, Refusal> {
        let digest = call.digest();
        let env =
            |page: &PageId, note: Note, ver: Ver| Envelope::Page { page: page.clone(), note, ver, catalog: CATALOG, digest }.to_string();
        match call {
            Call::List { after } => Ok(self.list(store, after.as_ref(), digest)),
            Call::Read { page, what } => self.read(store, page, what, env),
            Call::Change(c) => {
                self.admit(store)?;
                match &c.base {
                    None => self.create(store, c, call, env),
                    Some(base) => self.change(store, c, *base, call, env),
                }
            }
            Call::Delete { page, base } => {
                self.admit(store)?;
                self.delete(store, page, *base, call, env)
            }
        }
    }

    fn actor(&self) -> Actor {
        let mut random = [0u8; 8];
        sys::random(&mut random);
        Actor { conv: self.conv.clone(), cwd_given: self.cwd_given.clone(), at_ms: self.now(), random }
    }

    fn matches(&self, digest: cards_spec::digest::Digest, created: &Created) -> bool {
        matches!(created, Created::Kept { digest: d, conv, .. } if *d == digest && *conv == self.conv)
    }

    fn has_receipt(&self, digest: cards_spec::digest::Digest, receipts: &[Receipt]) -> Option<Did> {
        receipts.iter().rev().find(|r| r.digest == digest && r.conv == self.conv).map(|r| r.did)
    }

    /// `already applied · that page was deleted 01:02[ and removed for
    /// good]`. Removed for good is said from a marker only (§1.10): a
    /// record `purging` answers no retry (the check before the write has
    /// finished it, or refused the write), and has its own words should a
    /// path ever meet it.
    fn gone_line(&self, g: &Gone) -> String {
        let removed = match g.state {
            GoneState::Purged => " and removed for good",
            GoneState::Purging => "; its removal for good isn't finished",
            _ => "",
        };
        format!("already applied · that page was deleted {}{removed}", self.when(g.at_ms))
    }

    /// The version a deleted incarnation had.
    fn gone_ver(g: &Gone) -> Ver {
        let rev = g.content.as_ref().map(|c| c.rev).or_else(|| g.receipts.iter().map(|r| r.rev).max()).unwrap_or(1);
        Ver { inc: g.inc, rev }
    }

    fn create(&self, store: &mut Store, c: &Change, call: &Call, env: impl Fn(&PageId, Note, Ver) -> String) -> Result<String, Refusal> {
        let digest = call.digest();
        let id = &c.page;
        let live = store.entry(id).cloned();
        // A replay is found before any refusal, in this folder only (§5.4:
        // the folder first). The live page's own create receipt...
        if let Some(e) = &live
            && e.cwd() == Some(self.cwd.as_str())
            && let (State::Live, Some(s), Some(i), Some(inc)) = (&e.state, &e.summary, &e.ident, e.inc)
            && self.matches(digest, &i.created)
            && store.inside(&inc, &i.created)
        {
            return Ok(env(id, Note::AlreadyApplied, Ver { inc, rev: s.rev }));
        }
        // ...then a deleted incarnation's, from its record or its marker,
        // whatever has the id now (Shady P2-6): that page's fate, never the
        // newer page's.
        let replayed = store
            .gone()
            .filter(|g| &g.id == id && g.cwd == self.cwd && self.matches(digest, &g.created) && store.inside(&g.inc, &g.created))
            .max_by_key(|g| g.at_ms)
            .cloned();
        if let Some(g) = replayed {
            return Ok(with(env(id, Note::AlreadyApplied, Self::gone_ver(&g)), [self.gone_line(&g)]));
        }
        if let Some(e) = live {
            if let State::Unsupported(f) = e.state {
                return Err(refused(format!("page {id} was written by a newer cards (format {f}); this one can't change it")));
            }
            if let Some(cwd) = e.cwd()
                && cwd != self.cwd
            {
                return Err(self.belongs(id, cwd));
            }
            return Err(if e.state == State::Live {
                refused(format!("page {id} exists. read it, then change it with its base"))
            } else {
                not_live(id, &e)
            });
        }
        let held = store.gone().any(|g| {
            &g.id == id && g.content.as_ref().is_some_and(|c| c.hold) && !matches!(g.state, GoneState::Purging | GoneState::Purged)
        });
        if held {
            return Err(refused(format!("the user deleted page {id}. Don't make it again unless they ask; a new page needs another id")));
        }
        if store.full() {
            let mut mine: Vec<(u64, &PageId)> = store
                .entries()
                .filter(|e| e.cwd() == Some(self.cwd.as_str()))
                .map(|e| (e.summary.as_ref().map_or(0, |s| s.updated_ms), &e.id))
                .collect();
            mine.sort();
            let names: Vec<&str> = mine.iter().take(3).map(|(_, id)| id.as_str()).collect();
            return Err(refused(if names.is_empty() {
                format!("{PAGES_MAX} pages already, none of them this folder's; ask the user to delete some")
            } else {
                format!("{PAGES_MAX} pages already; delete one first (untouched longest: {})", names.join(", "))
            }));
        }
        let actor = self.actor();
        let mut inc = [0u8; 12];
        sys::random(&mut inc);
        let inc = Inc::mint(inc);
        let owner = Owner { conv: self.conv.clone(), cwd: self.cwd.clone(), cwd_given: self.cwd_given.clone() };
        let page = Page::create(id.clone(), inc, owner.clone(), c, digest, &actor).map_err(|e| Refusal::invalid(format!("{PREFIX}{e}")))?;
        let ident = Ident {
            id: id.clone(),
            inc,
            created_ms: actor.at_ms,
            owner,
            created: Created::Kept { digest, conv: self.conv.clone(), at_ms: actor.at_ms },
            recovered: false,
        };
        let done = store.create(&ident, &page).map_err(store_failed)?;
        let mut lines = vec!["New page.".to_string(), "No desk is showing pages now.".to_string()];
        lines.extend(done.warning);
        Ok(with(env(id, Note::Applied, page.ver()), lines))
    }

    fn change(
        &self,
        store: &mut Store,
        c: &Change,
        base: Ver,
        call: &Call,
        env: impl Fn(&PageId, Note, Ver) -> String,
    ) -> Result<String, Refusal> {
        let digest = call.digest();
        let id = &c.page;
        let page = match self.incarnation(store, id, base, digest, false, &env)? {
            Found2::Answer(a) => return Ok(a),
            Found2::Page(p) => p,
        };
        let applied = page.apply(c, digest, &self.actor()).map_err(|e| Refusal::invalid(format!("{PREFIX}{e}")))?;
        if !applied.changed {
            return Ok(env(id, Note::NoChange, page.ver()));
        }
        let done = store.write_page(&applied.page).map_err(store_failed)?;
        Ok(with(env(id, Note::Applied, applied.page.ver()), done.warning))
    }

    fn delete(
        &self,
        store: &mut Store,
        id: &PageId,
        base: Ver,
        call: &Call,
        env: impl Fn(&PageId, Note, Ver) -> String,
    ) -> Result<String, Refusal> {
        let digest = call.digest();
        let deleted = Envelope::Deleted { page: id.clone(), catalog: CATALOG, digest }.to_string();
        let page = match self.incarnation(store, id, base, digest, true, &env)? {
            Found2::Answer(a) => return Ok(a),
            Found2::Page(p) => p,
        };
        let receipt = Receipt { digest, conv: self.conv.clone(), base: page.rev, rev: page.rev, did: Did::Delete, at_ms: self.now() };
        let done = store.delete(id, By::Agent, Some(receipt)).map_err(|e| match e {
            // Its room-making removal is committed and not finished: no
            // room is made, and this delete didn't commit (§1.10, row 14).
            StoreError::NoRoom { id: x, at_ms, why } => refused(format!(
                "{GONE_MAX} deleted pages are kept already. Removing {x} (deleted {}) for good to make room isn't finished ({why}); \
                 {id} wasn't deleted. Send the delete again",
                self.when(at_ms)
            )),
            e => store_failed(e),
        })?;
        let mut lines: Vec<String> = Vec::new();
        if let Some((gone, at)) = done.made_room {
            lines.push(format!("Removed for good to make room: {gone} (deleted {})", self.when(at)));
        }
        lines.extend(done.committed.warning);
        Ok(with(deleted, lines))
    }

    /// Hold a `base` against the store (§5.4): the live page at that
    /// revision, or the answer (a retry's, from its receipts) or the
    /// refusal.
    fn incarnation(
        &self,
        store: &mut Store,
        id: &PageId,
        base: Ver,
        digest: cards_spec::digest::Digest,
        delete: bool,
        env: &impl Fn(&PageId, Note, Ver) -> String,
    ) -> Result<Found2, Refusal> {
        let deleted = || Envelope::Deleted { page: id.clone(), catalog: CATALOG, digest }.to_string();
        let live = store.entry(id).cloned();
        if let Some(e) = live.as_ref().filter(|e| e.inc == Some(base.inc)) {
            if let Some(cwd) = e.cwd()
                && cwd != self.cwd
            {
                return Err(self.belongs(id, cwd));
            }
            if let State::Unsupported(f) = e.state {
                return Err(refused(format!("page {id} was written by a newer cards (format {f}); this one can't change it")));
            }
            let live = e.state == State::Live;
            let Some(page) = (if live { store.read_page(id).map_err(|e| read_failed(id, e))? } else { None }) else {
                return Err(if live {
                    refused(format!("{id}'s file is damaged (kept beside it); use another id, or ask the user to delete it"))
                } else {
                    not_live(id, e)
                });
            };
            if page.rev == base.rev {
                return Ok(Found2::Page(Box::new(page)));
            }
            return match self.has_receipt(digest, &page.receipts) {
                Some(Did::Delete) => {
                    Ok(Found2::Answer(with(env(id, Note::AlreadyApplied, page.ver()), ["already applied · restored since".to_string()])))
                }
                Some(_) => Ok(Found2::Answer(env(id, Note::AlreadyApplied, page.ver()))),
                None => Err(refused(format!(
                    "{id} is at r{}, not r{} (changed {} by {}). read it, then send your change with its base",
                    page.rev,
                    base.rev,
                    self.when(page.updated_ms),
                    self.who(&page.writer.who)
                ))),
            };
        }
        if let Some(g) = store.gone_of(&base.inc).filter(|g| &g.id == id).cloned() {
            if g.cwd != self.cwd {
                return Err(self.belongs(id, &g.cwd));
            }
            if self.has_receipt(digest, &g.receipts).is_some() {
                // From a marker, in a create's words (§1.10).
                let removing = matches!(g.state, GoneState::Purged | GoneState::Purging);
                return Ok(Found2::Answer(if delete {
                    let tail = if removing { self.gone_line(&g) } else { "already applied".to_string() };
                    with(deleted(), [tail])
                } else {
                    with(env(id, Note::AlreadyApplied, Self::gone_ver(&g)), [self.gone_line(&g)])
                }));
            }
            let by = match g.by {
                By::User => "by the user",
                By::Agent => "by a chat",
            };
            let now = if live.is_some() {
                format!("{id} is another page now: read it")
            } else {
                format!("{id} is free: make it again if you mean to")
            };
            return Err(refused(format!("the page you are changing was deleted {} ({by}). {now}", self.when(g.at_ms))));
        }
        if let Some(other) = store.entries().find(|e| e.inc == Some(base.inc)) {
            return Err(refused(format!("base: that version is page {}'s, not {id}'s; read {id}", other.id)));
        }
        Err(refused(format!("base isn't a version of any page here; read {id}")))
    }

    /// A read (§1.4): the store's one read of a page's content, held to
    /// the fingerprint of what the check last took; the identity it
    /// returns, and the folder the caller is held to, are the ones just
    /// read.
    fn read(&self, store: &mut Store, id: &PageId, what: &ReadWhat, env: impl Fn(&PageId, Note, Ver) -> String) -> Result<String, Refusal> {
        let Some(e) = store.entry(id).cloned() else {
            // A create whose read back failed: stored, and not read yet.
            if store.stored(id).is_some() {
                return Err(unread(id, Unread::Stored));
            }
            return Err(refused(format!("no page {id} in this folder; list:true shows them")));
        };
        if let Some(cwd) = e.cwd()
            && cwd != self.cwd
        {
            return Err(self.belongs(id, cwd));
        }
        if let State::Unsupported(f) = e.state {
            return Err(refused(format!("page {id} was written by a newer cards (format {f}); this one can't read it")));
        }
        if e.state != State::Live {
            return Err(not_live(id, &e));
        }
        let Checked { ident, page, saved } = store.read(id).map_err(|u| unread(id, u))?;
        if ident.owner.cwd != self.cwd {
            return Err(self.belongs(id, &ident.owner.cwd));
        }
        let head = env(id, Note::Applied, page.ver());
        let lines = match what {
            ReadWhat::Outline => text::outline(&page, saved.as_ref(), self.conv.as_str()),
            ReadWhat::Sources => vec![serde_json::to_string(&page.sources).expect("sources serialize")],
            ReadWhat::Blocks(ids) => {
                let mut found = Vec::new();
                for b in ids {
                    match page.blocks.iter().find(|x| &x.id == b) {
                        Some(x) => found.push(x),
                        None => return Err(no_block(&page, b.as_str(), "read")),
                    }
                }
                text::blocks(&page, &found)
            }
            ReadWhat::Part { block, after } => match page.blocks.iter().find(|x| &x.id == block) {
                Some(b) => text::part(&page, b, Some(after)),
                None => return Err(no_block(&page, block.as_str(), "read.block")),
            },
        };
        Ok(with(head, lines))
    }

    fn list(&self, store: &Store, after: Option<&PageId>, digest: cards_spec::digest::Digest) -> String {
        let mine: Vec<&store::Entry> = store.entries().filter(|e| e.cwd() == Some(self.cwd.as_str())).collect();
        let head = Envelope::Listed { n: mine.len() as u32, catalog: CATALOG, digest }.to_string();
        let from: Vec<&&store::Entry> = mine.iter().filter(|e| after.is_none_or(|a| &e.id > a)).collect();
        let mut lines: Vec<String> = from.iter().take(text::LIST_PAGE).map(|e| text::list_line(e)).collect();
        if from.len() > text::LIST_PAGE {
            let last = &from[text::LIST_PAGE - 1].id;
            lines.push(format!("more: {}", serde_json::json!({ "list": { "after": last.as_str() } })));
        }
        with(head, lines)
    }
}

enum Found2 {
    Page(Box<Page>),
    Answer(String),
}

fn no_block(page: &Page, id: &str, path: &str) -> Refusal {
    let has: Vec<&str> = page.blocks.iter().map(|b| b.id.as_str()).collect();
    let has = if has.is_empty() { "no blocks".to_string() } else { format!("it has: {}", has.join(", ")) };
    refused(format!("{path}: no block \"{id}\" on {} ({has})", page.id))
}

// ── The rate (§5.5) ───────────────────────────────────────────────────────

/// Calls per chat: at most 20 a minute and 120 in 10 minutes, in the shared
/// chats table's bounds ([`Chats`]).
#[derive(Default)]
pub struct Rate {
    calls: Chats<()>,
}

impl Rate {
    pub fn admit(&mut self, chat: &str, now: Instant) -> Result<(), String> {
        let place = self.calls.at(chat, now);
        let calls = place.entries();
        if calls.len() >= CALLS_PER_TEN_MINUTES {
            let n = CALLS_PER_TEN_MINUTES + 1;
            return Err(format!("{PREFIX}{n} calls in the last 10 minutes; put more in one call (up to 16 ops)"));
        }
        if calls.iter().filter(|&&(t, ())| now.saturating_duration_since(t) < MINUTE).count() >= CALLS_PER_MINUTE {
            let n = CALLS_PER_MINUTE + 1;
            return Err(format!("{PREFIX}{n} calls in the last minute; put more in one call (up to 16 ops)"));
        }
        place.push(()).map_err(|wait| {
            let s = (wait.as_secs() + u64::from(wait.subsec_nanos() > 0)).max(1);
            format!("{PREFIX}{CHATS_MAX} other chats used pages in the last 10 minutes; try again in {s} s")
        })
    }
}

#[cfg(test)]
mod tests;
