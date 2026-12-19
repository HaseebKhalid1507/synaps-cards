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
//! - a desk still in its handshake (after `hello`, before its `desk.hello`
//!   is answered) has no id: a call with no desk named is `ambiguous` while
//!   one is, and a named desk never matches it.
#![allow(unused, clippy::all)]
// Red: every body is `todo!()` until the next commit.

use std::collections::{BTreeMap, BTreeSet};

use cards_spec::control::code::{Code, Fault, Why};
use cards_spec::control::frame::{Call, DaemonLife, DeskHello, DeskInfo, Desks, Failure, Held, Summary, WindowInfo, WindowSummary};
use cards_spec::control::rid::{Clock, RequestId};
use cards_spec::control::{DeskId, GrantId, ROUTE_PER_S, ROUTES_MAX, SEEN_DESKS_MAX, WindowId};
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
        todo!()
    }

    /// Take a token, or say in how many ms one is there.
    fn take(&mut self, now: u64) -> Result<(), u64> {
        todo!()
    }
}

/// The relay's state, for one bind.
pub struct Router {
    daemon: DaemonLife,
    bound: Clock,
    desks: BTreeMap<Conn, Desk>,
    stamps: BTreeMap<GrantId, u64>,
    log: BTreeMap<RequestId, Route>,
    expiry: BTreeSet<(u64, RequestId)>,
    rate: Bucket,
}

fn refuse(code: Code, why: Option<Why>, message: impl Into<String>) -> Go {
    todo!()
}

fn failure(code: Code, why: Option<Why>, message: impl Into<String>) -> Failure {
    todo!()
}

impl Router {
    /// A relay bound at `bound`, for the daemon its parent proved to be.
    pub fn new(daemon: DaemonLife, bound: Clock) -> Self {
        todo!()
    }

    /// A connection said `hello` as a desk: it is in its handshake.
    pub fn desk_open(&mut self, conn: Conn) {
        todo!()
    }

    /// Its `desk.hello` (§2.1): `wrong_daemon` unless its daemon lifetime
    /// is this relay's; `duplicate` while another connection holds its
    /// instance, with that connection for the lane to ping (§2.1: replaced
    /// only if the ping goes unanswered, by [`Router::desk_closed`]).
    pub fn desk_hello(&mut self, conn: Conn, hello: DeskHello) -> Result<(), (Failure, Option<Conn>)> {
        todo!()
    }

    /// Its `desk.summary`: what it shows now. Each grant no stamp holds is
    /// stamped `now` (the birth rule); stamps no desk shows any more go.
    pub fn desk_summary(&mut self, conn: Conn, summary: Summary, now: Clock) -> Result<(), Failure> {
        todo!()
    }

    /// The connection closed: its desk and its summary go. Routes pinned to
    /// it stay, and answer `desk_gone` until it is back.
    pub fn desk_closed(&mut self, conn: Conn) {
        todo!()
    }

    fn unstamp(&mut self) {
        todo!()
    }

    /// When `grant` was stamped, if it is.
    #[cfg(test)]
    pub fn stamp(&self, grant: &GrantId) -> Option<u64> {
        todo!()
    }

    /// `info`'s answer: the connected desks, no chat names.
    pub fn info(&self) -> Desks {
        todo!()
    }

    /// The routes held now.
    #[cfg(test)]
    pub fn routes(&self) -> usize {
        todo!()
    }

    /// Where `id` is pinned, if it is.
    #[cfg(test)]
    pub fn route(&self, id: &RequestId) -> Option<&Route> {
        todo!()
    }

    fn ready(&self) -> impl Iterator<Item = (Conn, &DeskHello, &Desk)> {
        todo!();
        std::iter::empty()
    }

    fn conn_of(&self, desk: &DeskId) -> Option<Conn> {
        todo!()
    }

    /// Drop the routes whose ids have expired at `now`.
    pub fn expire(&mut self, now: Clock) {
        todo!()
    }

    /// One `call` at `now` (§3.6's order): the id's check; a read routed
    /// and never logged; an id in the log to its route; one minted before
    /// this bind to `desk.seen`; else §2.5's target, the birth rule, the
    /// route rate and the log's room, and the route pinned before it goes.
    pub fn call(&mut self, call: &Call, now: Clock) -> Go {
        todo!()
    }

    fn pin(&mut self, id: &RequestId, route: Route) {
        todo!()
    }

    fn pinned(&self, target: &cards_spec::control::Target, route: Route) -> Go {
        todo!()
    }

    /// The answers to [`Go::Seen`] (§3.6), each desk's entry or none; a
    /// desk that didn't answer in time is "not here". One holds it: its
    /// binding is pinned again and the call goes there. Several:
    /// `several_desks`. None: `relay_restarted`.
    pub fn seen(&mut self, call: &Call, answers: &[(Conn, Option<Held>)], now: Clock) -> Go {
        todo!()
    }

    /// §2.5: the desk, then the window, and its grant.
    fn resolve(&self, t: &cards_spec::control::Target) -> Result<(Conn, Route), Failure> {
        todo!()
    }
}

fn ambiguous(names: impl Iterator<Item = String>, flag: &str) -> Failure {
    todo!()
}

fn check_message(f: Fault) -> &'static str {
    todo!()
}

#[cfg(test)]
mod tests;
