//! The relay's routing core (`docs/control.md` §2.5, §3.6): which desks are
//! connected and what they show, each grant's birth stamp, the routing log,
//! and what each `call` does. Pure: the lane's threads feed it what arrives
//! with the boot clock's reading, and carry out what it decides. It holds no
//! socket, sends nothing and persists nothing.
//!
//! **The bindings it keeps** (§3.6), each immutable once made:
//! - **Birth.** The first `desk.summary` that shows a grant stamps it with
//!   this relay's clock. An id may start a route only under a grant stamped
//!   before the id was minted; otherwise `not_allowed: id_predates_grant`.
//! - **Route.** Before the first `desk.call` of an id, the log takes `id →
//!   {desk, window, grant}`, kept until mint + H. Every later attempt goes
//!   there, under that grant; selectors naming another desk or window are
//!   `conflict`, and a pinned desk not connected is `unknown_outcome:
//!   desk_gone`.
//! - An id minted before this relay bound, and not in its log, is asked of
//!   every connected desk (`desk.seen`): the one that holds it takes it back
//!   into the log; several are `several_desks`, none `relay_restarted`.
//!   When the answers are in, the log is read again: a route pinned
//!   meanwhile (another lookup of the same id won) is the route, and only an
//!   id still absent takes the holder's.
//! - **Every insertion** into the log, fresh or recovered, passes the same
//!   door ([`Router::admit`]): the cap of [`ROUTES_MAX`], then the route
//!   rate. A refused insertion forwards nothing and binds nothing.
//!
//! **Reads** (`state`, `commands`, `log`) are routed by §2.5 and never
//! logged, stamped against or charged to the route rate (§3.6).
//!
//! **Readings:**
//! - a stamp is kept while some connected desk's summary shows its grant,
//!   and dropped when none does: a grant shown again after that (a desk that
//!   reconnected) is stamped anew, so ids minted before then fail closed;
//! - "stamped before the id was minted" is strict: a stamp at the id's own
//!   millisecond is not before it;
//! - the route rate is a bucket of 20, refilled at 4 a second, relay-wide
//!   (§3.6's 3,620 within H is 20 + 4 × 900);
//! - a desk is **ready** once its first `desk.summary` lands. Before that
//!   (after `hello`, before or after its `desk.hello`) it is connecting:
//!   not "no windows", but not described yet. While any desk is connecting,
//!   a call that names no desk (the default, or `showing`) and would
//!   otherwise pick one is `ambiguous`; one that would find none is
//!   `no_desk`. A desk named by its selector is taken only once ready. The
//!   lane closes a desk still connecting at its handshake's 2 s;
//! - the log is a sorted vector of compact entries, 64 bytes each (the id's
//!   mint ms, its random part packed, and the route): at its cap of 4,096,
//!   256 KiB with its allocation, measured (`route/tests.rs`). Entries leave
//!   at mint + H by [`Router::expire`], which the lane's timer calls at
//!   [`Router::next_expiry`] whether or not calls come, and not at all while
//!   the log is empty.

use std::collections::{BTreeMap, BTreeSet};

use cards_spec::control::code::{Code, Fault, Why};
use cards_spec::control::frame::{Call, DaemonLife, DeskHello, DeskInfo, Desks, Failure, Held, Summary, WindowInfo, WindowSummary};
use cards_spec::control::rid::{Clock, RequestId};
use cards_spec::control::{DeskId, GrantId, HORIZON_MS, ROUTE_PER_S, ROUTES_MAX, SEEN_DESKS_MAX, WindowId};
use serde_json::{Value, json};

/// A connection, as the lane numbers them.
pub type Conn = u64;

/// The route rate's burst (see the readings).
pub const ROUTE_BURST: u32 = 20;

/// Where an id goes (§3.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub desk: DeskId,
    pub window: WindowId,
    pub grant: GrantId,
}

/// What a call does next.
#[derive(Clone, Debug, PartialEq)]
pub enum Go {
    /// Hand it to this desk connection, under this route.
    Desk { conn: Conn, route: Route },
    /// Ask these desks whether they hold it (`desk.seen`), then
    /// [`Router::seen`].
    Seen(Vec<Conn>),
    /// Answer with this, and hand it to no desk.
    Refuse(Failure),
}

/// One desk connection past its `hello`.
#[derive(Clone, Debug, Default)]
struct Desk {
    hello: Option<DeskHello>,
    windows: Vec<WindowSummary>,
    /// Its first summary landed: what it shows is known.
    described: bool,
}

impl Desk {
    fn ready(&self) -> bool {
        self.hello.is_some() && self.described
    }
}

/// A logged id, compact: its mint ms, then its random part's hex length and
/// its digits packed two to a byte. The boot is the relay's own: an id of
/// another boot is expired before the log is read. Ordered by ms first, so
/// the next to expire is the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    ms: u64,
    len: u8,
    rand: [u8; 16],
}

impl Key {
    fn of(id: &RequestId) -> Key {
        let hex = id.as_str().rsplit('-').next().unwrap_or("");
        let mut rand = [0u8; 16];
        for (i, b) in hex.bytes().take(32).enumerate() {
            let v = (b as char).to_digit(16).unwrap_or(0) as u8;
            rand[i / 2] |= if i % 2 == 0 { v << 4 } else { v };
        }
        Key { ms: id.ms(), len: hex.len() as u8, rand }
    }

    fn expires_ms(&self) -> u64 {
        self.ms.saturating_add(HORIZON_MS)
    }
}

/// A token bucket on the boot clock's ms.
#[derive(Clone, Debug)]
struct Bucket {
    /// Thousandths of a token, so a refill at 4 a second is exact.
    milli: u64,
    at: u64,
}

impl Bucket {
    const FULL: u64 = ROUTE_BURST as u64 * 1_000;

    fn new(now: u64) -> Self {
        Bucket { milli: Self::FULL, at: now }
    }

    /// Take a token, or say in how many ms one is there.
    fn take(&mut self, now: u64) -> Result<(), u64> {
        let gained = now.saturating_sub(self.at).saturating_mul(u64::from(ROUTE_PER_S));
        self.milli = self.milli.saturating_add(gained).min(Self::FULL);
        self.at = self.at.max(now);
        if self.milli >= 1_000 {
            self.milli -= 1_000;
            Ok(())
        } else {
            Err((1_000 - self.milli).div_ceil(u64::from(ROUTE_PER_S)))
        }
    }
}

/// The relay's state, for one bind.
pub struct Router {
    daemon: DaemonLife,
    bound: Clock,
    desks: BTreeMap<Conn, Desk>,
    stamps: BTreeMap<GrantId, u64>,
    /// Sorted by key; see the readings.
    log: Vec<(Key, Route)>,
    rate: Bucket,
}

fn refuse(code: Code, why: Option<Why>, message: impl Into<String>) -> Go {
    Go::Refuse(failure(code, why, message))
}

fn failure(code: Code, why: Option<Why>, message: impl Into<String>) -> Failure {
    Failure::new(Fault::new(code, why).expect("a reason of its code"), message)
}

impl Router {
    /// A relay bound at `bound`, for the daemon its parent proved to be.
    pub fn new(daemon: DaemonLife, bound: Clock) -> Self {
        Router { daemon, bound, desks: BTreeMap::new(), stamps: BTreeMap::new(), log: Vec::new(), rate: Bucket::new(bound.ms) }
    }

    /// A connection said `hello` as a desk: it is in its handshake.
    pub fn desk_open(&mut self, conn: Conn) {
        self.desks.insert(conn, Desk::default());
    }

    /// Its `desk.hello` (§2.1): `wrong_daemon` unless its daemon lifetime
    /// is this relay's; `duplicate` while another connection holds its
    /// instance, with that connection for the lane to ping (§2.1: replaced
    /// only if the ping goes unanswered, by [`Router::desk_closed`]).
    pub fn desk_hello(&mut self, conn: Conn, hello: DeskHello) -> Result<(), (Failure, Option<Conn>)> {
        if hello.daemon != self.daemon {
            let f = failure(Code::WrongDaemon, None, "this relay serves another daemon lifetime; dial the daemon your desk is attached to");
            return Err((f, None));
        }
        let holder = self.desks.iter().find(|(c, d)| **c != conn && d.hello.as_ref().is_some_and(|h| h.instance == hello.instance));
        if let Some((&old, _)) = holder {
            return Err((failure(Code::Duplicate, None, format!("{} is connected already", hello.instance)), Some(old)));
        }
        let Some(desk) = self.desks.get_mut(&conn) else {
            return Err((failure(Code::Protocol, None, "desk.hello before hello"), None));
        };
        if desk.hello.is_some() {
            return Err((failure(Code::Protocol, None, "desk.hello twice"), None));
        }
        desk.hello = Some(hello);
        Ok(())
    }

    /// Its `desk.summary`: what it shows now. Each grant no stamp holds is
    /// stamped `now` (the birth rule); stamps no desk shows any more go.
    pub fn desk_summary(&mut self, conn: Conn, summary: Summary, now: Clock) -> Result<(), Failure> {
        let Some(desk) = self.desks.get_mut(&conn).filter(|d| d.hello.is_some()) else {
            return Err(failure(Code::Protocol, None, "desk.summary before desk.hello"));
        };
        desk.windows = summary.windows;
        desk.described = true;
        for g in desk.windows.iter().filter_map(|w| w.grant) {
            self.stamps.entry(g).or_insert(now.ms);
        }
        self.unstamp();
        Ok(())
    }

    /// The connection closed: its desk and its summary go. Routes pinned to
    /// it stay, and answer `desk_gone` until it is back.
    pub fn desk_closed(&mut self, conn: Conn) {
        self.desks.remove(&conn);
        self.unstamp();
    }

    fn unstamp(&mut self) {
        let shown: BTreeSet<GrantId> = self.desks.values().flat_map(|d| d.windows.iter().filter_map(|w| w.grant)).collect();
        self.stamps.retain(|g, _| shown.contains(g));
    }

    /// When `grant` was stamped, if it is.
    #[cfg(test)]
    pub fn stamp(&self, grant: &GrantId) -> Option<u64> {
        self.stamps.get(grant).copied()
    }

    /// `info`'s answer: the connected desks, no chat names.
    pub fn info(&self) -> Desks {
        let desks = self
            .named()
            .map(|(_, h, d)| DeskInfo {
                id: h.instance,
                host: h.host.clone(),
                version: h.version.clone(),
                windows: d.windows.iter().map(|w| WindowInfo { id: w.id, any: w.any }).collect(),
            })
            .collect();
        Desks { desks }
    }

    /// Whether `conn` is a desk past its first summary.
    pub fn is_ready(&self, conn: Conn) -> bool {
        self.desks.get(&conn).is_some_and(Desk::ready)
    }

    /// The routes held now.
    #[cfg(test)]
    pub fn routes(&self) -> usize {
        self.log.len()
    }

    /// The log's allocation, in entries.
    #[cfg(test)]
    pub fn log_capacity(&self) -> usize {
        self.log.capacity()
    }

    /// Where `id` is pinned, if it is.
    #[cfg(test)]
    pub fn route(&self, id: &RequestId) -> Option<&Route> {
        self.find(id).ok().map(|i| &self.log[i].1)
    }

    fn find(&self, id: &RequestId) -> Result<usize, usize> {
        let k = Key::of(id);
        self.log.binary_search_by(|(e, _)| e.cmp(&k))
    }

    fn lookup(&self, id: &RequestId) -> Option<Route> {
        self.find(id).ok().map(|i| self.log[i].1.clone())
    }

    fn ready(&self) -> impl Iterator<Item = (Conn, &DeskHello, &Desk)> {
        self.desks.iter().filter(|(_, d)| d.described).filter_map(|(c, d)| d.hello.as_ref().map(|h| (*c, h, d)))
    }

    fn named(&self) -> impl Iterator<Item = (Conn, &DeskHello, &Desk)> {
        self.desks.iter().filter_map(|(c, d)| d.hello.as_ref().map(|h| (*c, h, d)))
    }

    fn conn_of(&self, desk: &DeskId) -> Option<Conn> {
        self.named().find(|(_, h, _)| h.instance == *desk).map(|(c, _, _)| c)
    }

    /// Drop the routes whose ids have expired at `now`, and give back the
    /// room an emptied log no longer needs.
    pub fn expire(&mut self, now: Clock) {
        let n = self.log.partition_point(|(k, _)| k.expires_ms() <= now.ms);
        self.log.drain(..n);
        // A no-op at 8 or under: shrink_to never grows.
        if self.log.len() <= self.log.capacity() / 4 {
            self.log.shrink_to((self.log.len() * 2).max(8));
        }
    }

    /// When the next route expires (boot ms), if any is held: the lane's
    /// timer wakes for it then, and not at all while the log is empty.
    pub fn next_expiry(&self) -> Option<u64> {
        self.log.first().map(|(k, _)| k.expires_ms())
    }

    /// One `call` at `now` (§3.6's order): the id's check; a read routed
    /// and never logged; an id in the log to its route; one minted before
    /// this bind to `desk.seen`; else §2.5's target, the birth rule, the
    /// route rate and the log's room, and the route pinned before it goes.
    pub fn call(&mut self, call: &Call, now: Clock) -> Go {
        if let Err(f) = call.request_id.check(now) {
            return Go::Refuse(Failure::new(f, check_message(f)));
        }
        self.expire(now);
        let target = call.target.clone().unwrap_or_default();
        if call.cmd.is_read() {
            return match self.resolve(&target) {
                Ok((conn, route)) => Go::Desk { conn, route },
                Err(f) => Go::Refuse(f),
            };
        }
        if let Some(route) = self.lookup(&call.request_id) {
            return self.pinned(&target, route);
        }
        if call.request_id.ms() < self.bound.ms {
            let asked: Vec<Conn> = self
                .named()
                .filter(|(_, h, _)| target.desk.as_ref().is_none_or(|s| s.matches(&h.instance, &h.host)))
                .map(|(c, _, _)| c)
                .take(SEEN_DESKS_MAX)
                .collect();
            return Go::Seen(asked);
        }
        let (conn, route) = match self.resolve(&target) {
            Ok(r) => r,
            Err(f) => return Go::Refuse(f),
        };
        let born = self.stamps.get(&route.grant).is_some_and(|s| *s < call.request_id.ms());
        if !born {
            return refuse(
                Code::NotAllowed,
                Some(Why::IdPredatesGrant),
                "this id was minted before this window's grant; mint a new one (synaps-desk request-id)",
            );
        }
        if let Err(f) = self.admit(&call.request_id, route.clone(), now) {
            return Go::Refuse(f);
        }
        Go::Desk { conn, route }
    }

    /// The one door into the log, for a fresh route and a recovered one
    /// alike: the cap, then the route rate, then the entry. The caller has
    /// read the log and found the id absent.
    fn admit(&mut self, id: &RequestId, route: Route, now: Clock) -> Result<(), Failure> {
        let Err(at) = self.find(id) else {
            return Err(failure(Code::Internal, None, "this id is in the log already"));
        };
        if self.log.len() >= ROUTES_MAX {
            return Err(failure(Code::Overloaded, None, format!("the relay holds {ROUTES_MAX} routes; try again later")));
        }
        if let Err(ms) = self.rate.take(now.ms) {
            let mut f = failure(Code::RateLimited, None, format!("at most {ROUTE_PER_S} new calls a second; retry after {ms} ms"));
            f.extra.insert("retry_ms".into(), json!(ms));
            return Err(f);
        }
        self.grow();
        self.log.insert(at, (Key::of(id), route));
        Ok(())
    }

    /// Room for one more entry: doubling, never past the cap's worth.
    fn grow(&mut self) {
        if self.log.len() == self.log.capacity() {
            let want = (self.log.capacity().max(4) * 2).min(ROUTES_MAX);
            self.log.reserve_exact(want.saturating_sub(self.log.len()));
        }
    }

    /// Pin `id` past the door, as a test fills the log.
    #[cfg(test)]
    pub fn pin(&mut self, id: &RequestId, route: Route) {
        let Err(at) = self.find(id) else { return };
        self.grow();
        self.log.insert(at, (Key::of(id), route));
    }

    fn pinned(&self, target: &cards_spec::control::Target, route: Route) -> Go {
        let Some(conn) = self.conn_of(&route.desk) else {
            return refuse(
                Code::UnknownOutcome,
                Some(Why::DeskGone),
                format!("{} held this id and isn't connected; read state and log there", route.desk),
            );
        };
        let host = self.desks[&conn].hello.as_ref().map_or("", |h| h.host.as_str());
        if !target.agrees(&route.desk, host, route.window) {
            return refuse(
                Code::Conflict,
                None,
                format!("this id is bound to {}/{}; resend it without other selectors", route.desk, route.window),
            );
        }
        Go::Desk { conn, route }
    }

    /// The answers to [`Go::Seen`] (§3.6), each desk's entry or none; a
    /// desk that didn't answer in time is "not here". The id is checked
    /// again, and the log read again: a route pinned since the lookup began
    /// is the route, whatever these answers say. Otherwise, one holds it:
    /// its binding enters the log through [`Router::admit`] and the call
    /// goes there. Several: `several_desks`. None: `relay_restarted`.
    pub fn seen(&mut self, call: &Call, answers: &[(Conn, Option<Held>)], now: Clock) -> Go {
        if let Err(f) = call.request_id.check(now) {
            return Go::Refuse(Failure::new(f, check_message(f)));
        }
        self.expire(now);
        let target = call.target.clone().unwrap_or_default();
        if let Some(route) = self.lookup(&call.request_id) {
            return self.pinned(&target, route);
        }
        let holders: Vec<(Conn, &Held)> = answers.iter().filter_map(|(c, h)| h.as_ref().map(|h| (*c, h))).collect();
        match holders.as_slice() {
            [] => refuse(
                Code::UnknownOutcome,
                Some(Why::RelayRestarted),
                "the relay restarted since this id was minted, and no desk holds it; read state and log",
            ),
            [(conn, held)] => {
                let Some(desk) = self.desks.get(conn).and_then(|d| d.hello.as_ref()).map(|h| h.instance) else {
                    return refuse(Code::UnknownOutcome, Some(Why::DeskGone), "the desk that held this id left");
                };
                let route = Route { desk, window: held.window, grant: held.grant };
                if let Err(f) = self.admit(&call.request_id, route.clone(), now) {
                    return Go::Refuse(f);
                }
                self.pinned(&target, route)
            }
            _ => refuse(Code::UnknownOutcome, Some(Why::SeveralDesks), "more than one desk holds this id; name one with --desk"),
        }
    }

    /// §2.5: the desk, then the window, and its grant.
    fn resolve(&self, t: &cards_spec::control::Target) -> Result<(Conn, Route), Failure> {
        let connecting = self.desks.values().any(|d| !d.ready());
        let mut found: Vec<(Conn, DeskId, &WindowSummary)> = Vec::new();
        if let Some(chat) = &t.showing {
            for (c, h, d) in self.ready() {
                for w in d.windows.iter().filter(|w| w.any && w.showing.contains(chat)) {
                    found.push((c, h.instance, w));
                }
            }
            if connecting && !found.is_empty() {
                let names = found.iter().map(|(_, d, w)| format!("{d}/{}", w.id)).chain(["(a desk still connecting)".into()]);
                return Err(ambiguous(names, "--desk"));
            }
            return match found.as_slice() {
                [] => Err(failure(Code::NoDesk, None, format!("no window that lets agents drive shows {chat}"))),
                [(c, desk, w)] => Ok((*c, Route { desk: *desk, window: w.id, grant: w.grant.expect("any") })),
                _ => Err(ambiguous(found.iter().map(|(_, d, w)| format!("{d}/{}", w.id)), "--showing")),
            };
        }
        let desks: Vec<(Conn, &DeskHello, &Desk)> = match &t.desk {
            Some(sel) => {
                let named: Vec<_> = self.named().filter(|(_, h, _)| sel.matches(&h.instance, &h.host)).collect();
                if let [(_, h, d)] = named.as_slice()
                    && !d.ready()
                {
                    return Err(failure(Code::NoDesk, None, format!("{} is still connecting; try again", h.instance)));
                }
                named
            }
            None => {
                let handshaking = connecting;
                let any: Vec<_> = self.ready().filter(|(_, _, d)| d.windows.iter().any(|w| w.any)).collect();
                if handshaking && !any.is_empty() {
                    return Err(ambiguous(
                        any.iter().map(|(_, h, _)| h.instance.to_string()).chain(["(a desk still connecting)".into()]),
                        "--desk",
                    ));
                }
                any
            }
        };
        let (conn, hello, desk) = match desks.as_slice() {
            [] if t.desk.is_some() => return Err(failure(Code::NoDesk, None, "no connected desk is named so")),
            [] => {
                return Err(failure(
                    Code::NoDesk,
                    None,
                    "no desk lets agents drive a window; ask the user for \"Let agents drive this window\"",
                ));
            }
            [one] => *one,
            _ => return Err(ambiguous(desks.iter().map(|(_, h, _)| format!("{} ({})", h.instance, h.host)), "--desk")),
        };
        let window = match t.window {
            Some(id) => match desk.windows.iter().find(|w| w.id == id) {
                None => return Err(failure(Code::NotFound, None, format!("{} has no window {id}", hello.instance))),
                Some(w) if !w.any => return Err(failure(Code::NotAllowed, Some(Why::Off), format!("{id} doesn't let agents drive it"))),
                Some(w) => w,
            },
            None => {
                let any: Vec<&WindowSummary> = desk.windows.iter().filter(|w| w.any).collect();
                match any.as_slice() {
                    [] => {
                        return Err(failure(
                            Code::NotAllowed,
                            Some(Why::Off),
                            format!("no window of {} lets agents drive it", hello.instance),
                        ));
                    }
                    [w] => *w,
                    _ => return Err(ambiguous(any.iter().map(|w| w.id.to_string()), "--window")),
                }
            }
        };
        let grant = window.grant.expect("a window with Any has a grant (Summary::check)");
        Ok((conn, Route { desk: hello.instance, window: window.id, grant }))
    }
}

fn ambiguous(names: impl Iterator<Item = String>, flag: &str) -> Failure {
    let names: Vec<String> = names.collect();
    let mut f = failure(Code::Ambiguous, None, format!("{} match; name one with {flag}", names.len()));
    f.extra.insert("candidates".into(), Value::from(names));
    f
}

fn check_message(f: Fault) -> &'static str {
    if f.code() == Code::BadRequest {
        "not a request id from this host's clock; mint one with synaps-desk request-id"
    } else {
        "this id is past its 15 minutes, or from another boot; read state and log, and mint a new one"
    }
}

#[cfg(test)]
mod tests;
