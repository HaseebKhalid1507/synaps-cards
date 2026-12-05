//! The lane's methods (§7.2): R2a's read-only service, and the user's
//! trash, restore and purge, each under the one lock the tool writes by.

use std::collections::BTreeMap;
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};

use cards_spec::page::ids::{Def, Inc};
use cards_spec::page::record::{By, Gone, GoneState};
use cards_spec::page::{CATALOG, FORMAT, GONE_MAX, MARKERS_MAX, PAGE_ID_MAX, PAGES_MAX, PageId};
use serde_json::{Map, Value, json};

use super::conn::{Answer, Error};
use super::{Cfg, GONE_PAGE_MAX, PROTOCOL, SERVICE, Shared, WAIT_MAX_MS, changed};
use crate::page::store::{Entry, Purged, State, Store, StoreError, Unread};
use crate::page::{Fence, OFFER, Own, admit, proven_parent};

pub const METHODS: &[&str] =
    &["info", "pages.index", "pages.gone", "pages.get", "pages.watch", "pages.wait", "pages.trash", "pages.restore", "pages.purge"];

/// A connection's watch (§7.2): what its desk has on screen, the grants
/// its user gave, and what it draws. Replaced whole by each `pages.watch`;
/// gone with the connection.
#[derive(Default, Debug)]
pub struct Watch {
    pub pages: BTreeMap<Inc, Vec<String>>,
    pub grants: Vec<(Inc, String, Def, String)>,
    pub draws: Option<Value>,
}

fn bad(m: impl Into<String>) -> Error {
    Error::new("bad_params", m)
}

/// A request's params: each taken once; an optional one sent as `null` is
/// absent; any left over is refused.
struct P(Map<String, Value>);

impl P {
    fn take(&mut self, k: &str) -> Option<Value> {
        self.0.remove(k).filter(|v| !v.is_null())
    }

    fn inc(&mut self) -> Result<Inc, Error> {
        match self.take("inc") {
            Some(Value::String(s)) => Inc::parse(&s).ok_or_else(|| bad(format!("inc: {s:?} isn't an incarnation (pg- and 24 hex digits)"))),
            Some(_) => Err(bad("inc: a string")),
            None => Err(bad("inc is required")),
        }
    }

    fn done(self) -> Result<(), Error> {
        match self.0.keys().next() {
            Some(k) => Err(bad(format!("unknown param {k}"))),
            None => Ok(()),
        }
    }
}

/// One request: its params checked, then its method's state.
pub fn call(s: &Arc<Shared>, cfg: &Cfg, watch: &mut Watch, method: &str, params: Map<String, Value>) -> Answer {
    let mut p = P(params);
    let r = match method {
        "info" => p.done().and_then(|()| info(s, cfg)),
        "pages.index" => index_params(&mut p)
            .and_then(|after| p.done().map(|()| after))
            .and_then(|after| with(s, |st, f| index(st, f, after.as_ref(), cfg.limits.reply))),
        "pages.gone" => gone_params(&mut p)
            .and_then(|q| p.done().map(|()| q))
            .and_then(|(after, limit)| with(s, |st, f| gone(st, f, after.as_deref(), limit, cfg.limits.reply))),
        "pages.get" => p.inc().and_then(|inc| p.done().map(|()| inc)).and_then(|inc| with(s, |st, _| get(st, &inc))),
        "pages.watch" => watch_params(&mut p).and_then(|w| p.done().map(|()| w)).and_then(|w| {
            *watch = w;
            with(s, |st, _| leases(st, watch))
        }),
        "pages.wait" => {
            return match wait_params(&mut p).and_then(|w| p.done().map(|()| w)) {
                Ok((boot, seq, timeout)) => Answer::Park { boot, seq, until: Instant::now() + Duration::from_millis(timeout) },
                Err(e) => Answer::Now(Err(e)),
            };
        }
        "pages.trash" => p.inc().and_then(|inc| p.done().map(|()| inc)).and_then(|inc| write(s, Act::Trash, &inc, |st| trash(st, &inc))),
        "pages.restore" => {
            p.inc().and_then(|inc| p.done().map(|()| inc)).and_then(|inc| write(s, Act::Restore, &inc, |st| restore(st, &inc)))
        }
        "pages.purge" => p.inc().and_then(|inc| p.done().map(|()| inc)).and_then(|inc| write(s, Act::Purge, &inc, |st| purge(st, &inc))),
        _ => Err(Error::new("unknown_method", format!("no method {method}"))),
    };
    Answer::Now(r)
}

/// The store and its feed, held. An invariant, not two facts: they are set
/// together (`page::open`) and cleared together (`Own::close`), under
/// `own`, so no caller sees one without the other. Both are tested only so
/// that no `expect` after this can fire (a mutant of this `||` to `&&` is
/// equivalent on every state that can be reached: Shady, #21 Round 1).
fn owned(s: &Shared) -> Result<MutexGuard<'_, Own>, Error> {
    let own = s.own.lock().expect("own");
    if own.store.is_none() || own.feed.is_none() {
        return Err(Error::new("unavailable", "this process doesn't own the store now"));
    }
    Ok(own)
}

/// A read, under the lock.
fn with(s: &Shared, f: impl FnOnce(&mut Store, &super::Feed) -> Result<Value, Error>) -> Result<Value, Error> {
    let mut own = owned(s)?;
    let own = &mut *own;
    f(own.store.as_mut().expect("owned"), own.feed.as_ref().expect("owned"))
}

/// One of the lane's three acts, each naming an incarnation (§1.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Trash,
    Restore,
    Purge,
}

impl Act {
    /// The state of the named record this act's own commit leaves.
    fn commits(self) -> GoneState {
        match self {
            Act::Trash => GoneState::Deleting,
            Act::Restore => GoneState::Restoring,
            Act::Purge => GoneState::Purging,
        }
    }

    /// Committed, and not finished (§1.10, rule 10): `unavailable` with
    /// `committed: true`, and what failed.
    fn unfinished(self, inc: &Inc, why: &str) -> Error {
        let what = match self {
            Act::Trash => "delete",
            Act::Restore => "restore",
            Act::Purge => "removal for good",
        };
        Error {
            committed: true,
            ..Error::new(
                "unavailable",
                format!("{inc}'s {what} is committed and not finished ({why}). Sent again once that is gone, it finishes"),
            )
        }
    }
}

/// A write whose admission's check failed (§1.10, A1 to A3): nothing of it
/// ran. Classified under the same lock, from the record of the incarnation
/// it names as the failed check left it: A2 where that record is in the
/// state this act's own commit leaves, else A3. Neither says `nothing
/// changed` (an earlier sending of it may have committed), done,
/// `not_found` or `full`.
fn unchecked(store: &Store, act: Act, inc: &Inc, e: &StoreError) -> Error {
    match store.gone_of(inc) {
        Some(g) if g.state == act.commits() => act.unfinished(inc, &e.why()),
        _ => Error::new("unavailable", format!("the store couldn't be checked before this write ({}); this request did nothing", e.why())),
    }
}

/// A write, under the lock the tool writes by: one after the other,
/// whichever lane each came by. Admitted as the tool's is (§1.3, §1.4:
/// `page::admit`), once it holds the lock: the parent read again, then the
/// check, whose failure is classified (`unchecked`). The parent gone,
/// pages close for good, here. What changed, the check's work included, is
/// counted before the lock goes.
fn write(s: &Shared, act: Act, inc: &Inc, f: impl FnOnce(&mut Store) -> Result<Value, Error>) -> Result<Value, Error> {
    let mut own = owned(s)?;
    let parent = proven_parent(s);
    let r = match admit(parent, &s.env, own.store.as_mut().expect("owned")) {
        Ok(()) => f(own.store.as_mut().expect("owned")),
        Err(Fence::Check(e)) => Err(unchecked(own.store.as_ref().expect("owned"), act, inc, &e)),
        Err(Fence::ParentGone) => {
            let lane = own.close();
            drop(own);
            if let Some(l) = lane {
                l.stop_soon();
            }
            return Err(Error::new("unavailable", PARENT_GONE));
        }
    };
    changed(s, &mut own);
    r
}

/// A write's answer once the parent is gone.
const PARENT_GONE: &str = "the daemon that started this process is gone; pages are closed. Nothing changed";

fn failed(e: StoreError) -> Error {
    match e {
        StoreError::Refused(m) => Error::new("not_allowed", m),
        StoreError::Before { error, dir } => {
            Error::new("unavailable", format!("couldn't store it ({error} on {}); nothing changed", dir.display()))
        }
        StoreError::Crashed => Error::new("internal", "stopped"),
        // Its room-making removal is committed and not finished: this
        // delete didn't commit, and no `committed` goes with it (§1.10, row
        // 14).
        StoreError::NoRoom { id, why, .. } => Error::new(
            "unavailable",
            format!(
                "{GONE_MAX} deleted pages are kept already. Removing {id} for good to make room isn't finished ({why}); this page wasn't deleted. Send it again"
            ),
        ),
        StoreError::Full => Error::new("full", format!("{PAGES_MAX} pages already; delete one to restore this one")),
    }
}

fn info(s: &Shared, cfg: &Cfg) -> Result<Value, Error> {
    let own = owned(s)?;
    let (store, feed) = (own.store.as_ref().expect("owned"), own.feed.as_ref().expect("owned"));
    let mut v = json!({
        "service": SERVICE,
        "protocol": PROTOCOL,
        "version": s.env.version,
        "store": store.id().to_string(),
        "boot": feed.boot.to_string(),
        "profile": cfg.profile,
        "daemon": { "pid": cfg.pid },
        "host": cfg.host,
        "catalogs": [format!("pages/{CATALOG}")],
        "formats": [FORMAT],
        "kinds": OFFER.kinds.iter().map(|k| k.as_str()).collect::<Vec<_>>(),
        "sources": [],
        "acts": [],
        "limits": cfg.limits.json(),
        "methods": METHODS,
    });
    if store.unsynced() {
        v["unsynced"] = json!(true);
    }
    Ok(v)
}

fn state_name(s: &State) -> &'static str {
    match s {
        State::Live => "live",
        State::Damaged => "damaged",
        State::Unsupported(_) => "unsupported",
    }
}

/// One index row (§7.2): the entry as the check last saw it, its `chat`
/// too, so the index reads no file and hashes nothing (§1.4). A damaged or
/// unsupported page has its id, `inc` (null where no record names one),
/// `state` and, when its identity reads, its folder; the rest is null.
pub(super) fn row(e: &Entry) -> Value {
    let (cwd, cwd_given) = e.ident.as_ref().map_or((Value::Null, Value::Null), |i| (json!(i.owner.cwd), json!(i.owner.cwd_given)));
    let mut r = json!({
        "id": e.id, "inc": e.inc, "state": state_name(&e.state), "cwd": cwd, "cwd_given": cwd_given,
        "rev": null, "title": null, "sub": null, "updated_ms": null, "writer": null, "blocks": null, "sources": null, "sgen": null, "chat": null,
    });
    if let (State::Live, Some(sm)) = (&e.state, &e.summary) {
        r["rev"] = json!(sm.rev);
        r["title"] = json!(sm.title);
        r["sub"] = json!(sm.sub);
        r["updated_ms"] = json!(sm.updated_ms);
        r["writer"] = serde_json::to_value(&sm.writer).unwrap_or(Value::Null);
        r["blocks"] = json!(sm.blocks);
        r["sources"] = json!(sm.sources);
        r["sgen"] = json!(sm.sgen);
        if let Some(c) = &sm.chat {
            r["chat"] = json!({ "bind": c.bind, "conv": c.conv, "cwd_given": c.cwd_given });
        }
    }
    r
}

// ── Replies paged by bytes (Shady, #21 Round 1, P2-3) ─────────────────────

/// A reply's bytes beside its result, at their most: `{"id":`,
/// `,"result":` and `}`, its newline, and the longest id a request may
/// have, quoted (128 characters, each at most six bytes as JSON writes
/// it).
const ENVELOPE_MAX: usize = r#"{"id":,"result":}"#.len() + 1 + 2 + 128 * 6;

fn json_len(v: &Value) -> usize {
    serde_json::to_vec(v).map_or(usize::MAX, |b| b.len())
}

/// The rows of one reply: at most `most`, and no more than keep the reply
/// within `reply` bytes beside its `head` (its result without them, its
/// `next` at its longest) and the envelope. At least one, so a reader
/// always moves on: one row at every cap is under 80 KiB, far inside a
/// reply (`lane/tests/bounds.rs`).
fn fill(rows: impl Iterator<Item = Value>, most: usize, head: &Value, reply: usize) -> Vec<Value> {
    let room = reply.saturating_sub(ENVELOPE_MAX.saturating_add(json_len(head)));
    let mut out = Vec::new();
    let mut used: usize = 0;
    for r in rows.take(most) {
        let n = json_len(&r).saturating_add(usize::from(!out.is_empty()));
        if !out.is_empty() && used.saturating_add(n) > room {
            break;
        }
        used = used.saturating_add(n);
        out.push(r);
    }
    out
}

fn index_params(p: &mut P) -> Result<Option<PageId>, Error> {
    match p.take("after") {
        None => Ok(None),
        Some(Value::String(a)) => PageId::parse(&a).map(Some).ok_or_else(|| bad("after: the `next` a page of the index gave")),
        Some(_) => Err(bad("after: the `next` a page of the index gave")),
    }
}

/// The index (§7.2), in id order, from after `after`: the rows that fit
/// one reply, and `next`, the last one's id, when rows are left. A row is
/// as it is when its page is read: a reader of every page waits from the
/// first's `seq`, and what changed meanwhile comes in that wait.
fn index(store: &mut Store, feed: &super::Feed, after: Option<&PageId>, reply: usize) -> Result<Value, Error> {
    let entries: Vec<Entry> = store.entries().filter(|e| after.is_none_or(|a| &e.id > a)).cloned().collect();
    let mut v = json!({
        "store": store.id().to_string(), "boot": feed.boot.to_string(), "seq": feed.seq, "pages": [], "gone_n": store.deleted_n(),
        "next": "x".repeat(PAGE_ID_MAX),
    });
    let pages = fill(entries.iter().map(row), PAGES_MAX, &v, reply);
    if pages.len() < entries.len()
        && let Some(last) = pages.len().checked_sub(1).map(|i| &entries[i])
    {
        v["next"] = json!(last.id);
    } else {
        v.as_object_mut().expect("an object").remove("next");
    }
    v["pages"] = Value::Array(pages);
    Ok(v)
}

fn gone_params(p: &mut P) -> Result<(Option<String>, usize), Error> {
    let after = match p.take("after") {
        None => None,
        Some(Value::String(a)) if cursor(&a).is_some() => Some(a),
        Some(_) => return Err(bad("after: the `next` a page of deleted rows gave")),
    };
    let limit = match p.take("limit") {
        Some(Value::Number(n)) => {
            n.as_u64().filter(|n| (1..=GONE_PAGE_MAX as u64).contains(n)).ok_or_else(|| bad(format!("limit: 1 to {GONE_PAGE_MAX}")))?
        }
        Some(_) => return Err(bad(format!("limit: an integer, 1 to {GONE_PAGE_MAX}"))),
        None => return Err(bad("limit is required")),
    };
    Ok((after, limit as usize))
}

fn cursor(a: &str) -> Option<(u64, Inc)> {
    let (ms, inc) = a.split_once('.')?;
    Some((ms.parse().ok()?, Inc::parse(inc)?))
}

/// A deletion record's row in Ctrl P (§7.2), or `None` for one being
/// removed for good, or a marker: neither is a row.
pub(super) fn gone_row(g: &Gone) -> Option<Value> {
    let c = g.content.as_ref().filter(|_| g.state != GoneState::Purging)?;
    Some(json!({
        "id": g.id, "inc": g.inc, "by": if g.by == By::Agent { "agent" } else { "user" }, "hold": c.hold,
        "at_ms": g.at_ms, "until_ms": c.until_ms, "title": c.title, "cwd": g.cwd,
    }))
}

/// Deleted rows, newest first, from after `after`: at most `limit`, and
/// those that fit one reply; `next` when rows are left.
fn gone(store: &mut Store, _: &super::Feed, after: Option<&str>, limit: usize, reply: usize) -> Result<Value, Error> {
    let mut rows: Vec<&Gone> = store.gone().filter(|g| gone_row(g).is_some()).collect();
    rows.sort_by_key(|g| std::cmp::Reverse((g.at_ms, g.inc)));
    let from = after.and_then(cursor).map_or(0, |c| rows.iter().take_while(|g| (g.at_ms, g.inc) >= c).count());
    let head = json!({ "gone": [], "next": format!("{}.{}", u64::MAX, Inc::mint([0; 12])) });
    let page = fill(rows[from..].iter().filter_map(|g| gone_row(g)), limit, &head, reply);
    let taken = from + page.len();
    let mut v = json!({ "gone": page });
    if taken < rows.len()
        && let Some(last) = taken.checked_sub(1).map(|i| rows[i])
    {
        v["next"] = json!(format!("{}.{}", last.at_ms, last.inc));
    }
    Ok(v)
}

fn entry_of(store: &Store, inc: &Inc) -> Option<Entry> {
    store.entries().find(|e| e.inc.as_ref() == Some(inc)).cloned()
}

/// A read refused (§1.4), in the lane's words: `unavailable`, with nothing
/// of what was read.
fn unread(id: &PageId, u: &Unread) -> Error {
    Error::new(
        "unavailable",
        match u {
            Unread::Stored => format!("page {id}'s last change is stored, and waits for a check that passes before it is read"),
            Unread::Failed(why) => format!("page {id} couldn't be read ({why}); the store tries again within a few seconds"),
            Unread::Changed => {
                format!("page {id}'s files aren't the page they were when last checked; the store checks them within a few seconds")
            }
        },
    )
}

/// A page's records (§7.2), by the read every reader shares (§1.4): held
/// to the fingerprint of the page last checked, or `unavailable`.
fn get(store: &mut Store, inc: &Inc) -> Result<Value, Error> {
    let Some(e) = entry_of(store, inc) else {
        // A create whose read back failed: stored, and not read yet.
        if let Some(id) = store.stored_inc(inc) {
            return Err(unread(id, &Unread::Stored));
        }
        return Err(Error::new("not_found", format!("no live page is {inc}")));
    };
    match e.state {
        State::Unsupported(n) => return Err(Error::new("unsupported", format!("page {} was written by a newer cards (format {n})", e.id))),
        State::Damaged => return Err(Error::new("unavailable", format!("page {} is damaged", e.id))),
        State::Live => {}
    }
    let c = store.read(&e.id).map_err(|u| unread(&e.id, &u))?;
    Ok(json!({ "ident": c.ident, "page": c.page, "saved": c.saved }))
}

fn watch_params(p: &mut P) -> Result<Watch, Error> {
    let mut w = Watch::default();
    match p.take("watch") {
        None => {}
        Some(Value::Array(a)) => {
            for x in a {
                let o = x.as_object().ok_or_else(|| bad("watch: [{inc, sources}]"))?;
                if o.keys().any(|k| k != "inc" && k != "sources") {
                    return Err(bad("watch: [{inc, sources}]"));
                }
                let inc = o.get("inc").and_then(Value::as_str).and_then(Inc::parse).ok_or_else(|| bad("watch: inc"))?;
                let sources = match o.get("sources") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(Value::Array(s)) => s
                        .iter()
                        .map(|n| n.as_str().map(str::to_string))
                        .collect::<Option<Vec<_>>>()
                        .ok_or_else(|| bad("watch: sources are names"))?,
                    Some(_) => return Err(bad("watch: sources are names")),
                };
                w.pages.insert(inc, sources);
            }
        }
        Some(_) => return Err(bad("watch: an array")),
    }
    match p.take("grants") {
        None => {}
        Some(Value::Array(a)) => {
            for x in a {
                let o = x.as_object().ok_or_else(|| bad("grants: [{inc, source, def, tgt}]"))?;
                if o.keys().any(|k| !["inc", "source", "def", "tgt"].contains(&k.as_str())) {
                    return Err(bad("grants: [{inc, source, def, tgt}]"));
                }
                let inc = o.get("inc").and_then(Value::as_str).and_then(Inc::parse).ok_or_else(|| bad("grants: inc"))?;
                let source = o.get("source").and_then(Value::as_str).ok_or_else(|| bad("grants: source"))?.to_string();
                let def = o.get("def").and_then(Value::as_str).and_then(Def::parse).ok_or_else(|| bad("grants: def"))?;
                let tgt = o.get("tgt").and_then(Value::as_str).ok_or_else(|| bad("grants: tgt"))?.to_string();
                w.grants.push((inc, source, def, tgt));
            }
        }
        Some(_) => return Err(bad("grants: an array")),
    }
    match p.take("draws") {
        None => {}
        Some(d @ Value::Object(_)) => w.draws = Some(d),
        Some(_) => return Err(bad("draws: {catalog, kinds, sources, acts}")),
    }
    Ok(w)
}

/// Each grant checked again (§3.7): the page's incarnation (`gone`), the
/// source's `def` (`changed`); one that passes both gets no lease here,
/// `unsupported`, since this build reads no file.
fn leases(store: &mut Store, w: &Watch) -> Result<Value, Error> {
    let mut out = Vec::new();
    for (inc, source, def, _) in &w.grants {
        // A page that isn't live is `gone`, whatever its page record
        // reads: a newer kept-values record leaves it readable. So is one
        // that doesn't read as the page last checked: its look is the read
        // every reader shares (§1.4, §3.7).
        let page = match entry_of(store, inc) {
            Some(e) if e.state == State::Live => store.read(&e.id).ok().map(|c| c.page),
            _ => None,
        };
        let why = match page {
            None => "gone",
            Some(p) => match p.sources.get(source) {
                Some(s) if &s.source.def(source) == def => "unsupported",
                _ => "changed",
            },
        };
        out.push(json!({ "inc": inc, "source": source, "held": false, "why": why }));
    }
    Ok(json!({ "leases": out }))
}

fn wait_params(p: &mut P) -> Result<(String, u64, u64), Error> {
    let since = p.take("since").ok_or_else(|| bad("since is required: {boot, seq}"))?;
    let o = since.as_object().filter(|o| o.len() == 2).ok_or_else(|| bad("since: {boot, seq}"))?;
    let boot = o.get("boot").and_then(Value::as_str).ok_or_else(|| bad("since: boot"))?.to_string();
    let seq = o.get("seq").and_then(Value::as_u64).ok_or_else(|| bad("since: seq, an integer"))?;
    let t = match p.take("timeout_ms") {
        Some(Value::Number(n)) => n.as_u64().filter(|t| *t <= WAIT_MAX_MS).ok_or_else(|| bad(format!("timeout_ms: 0 to {WAIT_MAX_MS}")))?,
        Some(_) => return Err(bad(format!("timeout_ms: an integer, 0 to {WAIT_MAX_MS}"))),
        None => return Err(bad("timeout_ms is required")),
    };
    Ok((boot, seq, t))
}

/// A wait's answer, if it has one now: what changed after `seq`, `reset`
/// for another `boot` or a `since` older than the changes kept; or, when
/// `force`, nothing (its timeout, or another request).
pub fn waited(s: &Shared, boot: &str, seq: u64, force: bool) -> Result<Option<Value>, Error> {
    let own = owned(s)?;
    let feed = own.feed.as_ref().expect("owned");
    let head = |reset: bool, pages: Vec<Value>| {
        let mut v = json!({ "boot": feed.boot.to_string(), "seq": feed.seq, "pages": pages, "saved": [], "health": [] });
        if reset {
            v["reset"] = json!(true);
        }
        v
    };
    if feed.boot.to_string() != boot {
        return Ok(Some(head(true, Vec::new())));
    }
    match feed.since(seq) {
        None => Ok(Some(head(true, Vec::new()))),
        Some(c) if c.is_empty() => Ok(force.then(|| head(false, Vec::new()))),
        Some(c) => Ok(Some(head(false, c.iter().map(|c| c.json()).collect()))),
    }
}

fn trash(store: &mut Store, inc: &Inc) -> Result<Value, Error> {
    if let Some(e) = entry_of(store, inc) {
        if store.deleted_n() >= GONE_MAX && store.places() >= MARKERS_MAX {
            return Err(at_cap(store));
        }
        let done = store.delete(&e.id, By::User, None).map_err(failed)?;
        // The answer is the record's (§1.10): left `deleting`, the folder
        // isn't moved, and the delete isn't finished.
        if store.gone_of(inc).is_some_and(|g| g.state == GoneState::Deleting) {
            return Err(Act::Trash.unfinished(inc, done.committed.left.as_deref().unwrap_or("its folder isn't moved")));
        }
    }
    match store.gone_of(inc).and_then(gone_row) {
        Some(r) => Ok(r),
        None => Err(Error::new("not_found", format!("no page or deleted page is {inc}"))),
    }
}

/// Every place held (§1.10): the span until the soonest marker's horizon
/// ends, on the owner's clock.
fn at_cap(store: &Store) -> Error {
    let (mono, _) = store.now();
    let in_ms =
        store.gone().filter(|g| g.state == GoneState::Purged).map(|g| store.deadline(&g.inc).saturating_sub(mono)).min().unwrap_or(0);
    Error {
        in_ms: Some(in_ms),
        ..Error::new("overloaded", format!("{MARKERS_MAX} places are held; it can be removed for good in {in_ms} ms"))
    }
}

fn restore(store: &mut Store, inc: &Inc) -> Result<Value, Error> {
    if entry_of(store, inc).is_none() {
        if store.gone_of(inc).is_none_or(|g| !matches!(g.state, GoneState::Gone | GoneState::Restoring)) {
            return Err(Error::new("not_found", format!("no deleted page is {inc}")));
        }
        let done = store.restore(inc).map_err(failed)?;
        // Committed, and a later step failed: the record says `restoring`,
        // and the next write's check finishes it (§1.10, rule 10).
        if store.gone_of(inc).is_some_and(|g| g.state == GoneState::Restoring) {
            return Err(Act::Restore.unfinished(inc, done.left.as_deref().unwrap_or("its page isn't back")));
        }
    }
    let e = entry_of(store, inc).ok_or_else(|| Error::new("unavailable", format!("{inc} isn't back: its record says it is deleted")))?;
    Ok(row(&e))
}

fn purge(store: &mut Store, inc: &Inc) -> Result<Value, Error> {
    if let Some(e) = entry_of(store, inc) {
        return Err(Error::new("not_allowed", format!("page {} is live; it is deleted before it is removed for good", e.id)));
    }
    // `{removed: true}` only once the files and the marker are done
    // (§1.10).
    match store.purge(inc).map_err(failed)? {
        Purged::Removed { .. } => Ok(json!({ "removed": true })),
        Purged::Unfinished { why } => Err(Act::Purge.unfinished(inc, &why)),
        Purged::Wait { in_ms } => Err(Error {
            in_ms: Some(in_ms),
            ..Error::new("overloaded", format!("{MARKERS_MAX} places are held; it can be removed for good in {in_ms} ms"))
        }),
    }
}
