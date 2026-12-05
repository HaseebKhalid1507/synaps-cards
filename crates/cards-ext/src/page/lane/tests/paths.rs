//! §1.10's paths with a removal that can't finish (R2a.1a; Shady, Revisions
//! 3.3 and 3.4), each row of its table by its number, apart. X is a deleted
//! incarnation, and F a fault that lasts: it fails X's removal at step 2
//! (`.trash/<x>/` removed) or step 3 (its marker written, once the folder
//! is gone). In every row the check's runs are counted, so none passes by
//! skipping admission; and no answer but row 2's says `nothing changed`.

use std::collections::BTreeMap;

use cards_spec::page::REPLAY_HORIZON_MS;
use cards_spec::page::ids::Inc;
use cards_spec::page::record::GoneState;

use super::admission::{snapshot, store_dir};
use super::*;

/// Where F falls in X's removal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    /// Step 2: `.trash/<x>/` can't be removed.
    Two,
    /// Step 3: the marker can't be written, the folder already gone.
    Three,
}

const BOTH: [At; 2] = [At::Two, At::Three];

fn lane_with_f() -> (L, Stuck) {
    let f = Stuck::default();
    let l = served_with(LIMITS, Some(f.hook()));
    (l, f)
}

pub(super) fn trash_dir(l: &L, x: &str) -> PathBuf {
    store_dir(l).join(".trash").join(x)
}

pub(super) fn record(l: &L, x: &str) -> Option<Value> {
    std::fs::read(store_dir(l).join(".gone").join(format!("{x}.json"))).ok().map(|b| serde_json::from_slice(&b).unwrap())
}

/// `.trash/<x>/` as it is: each file's bytes, or nothing there.
fn trash_of(l: &L, x: &str) -> Option<BTreeMap<PathBuf, Option<Vec<u8>>>> {
    let d = trash_dir(l, x);
    d.is_dir().then(|| snapshot(&d))
}

/// F on X's removal, from now on.
fn arm(l: &L, f: &Stuck, x: &str, at: At) {
    match at {
        At::Two => f.arm(Step::Remove, &format!("/.trash/{x}"), None),
        At::Three => f.arm(Step::Rename, &format!("/.gone/{x}.json"), Some(trash_dir(l, x))),
    }
}

/// A page `id` made and deleted: by the user, from the lane, or by this
/// chat, with the tool's receipt. Its incarnation, and the delete's input.
fn deleted(l: &mut L, c: &mut Client, id: &str, by_chat: bool) -> (String, Value) {
    let ver = l.make(id);
    let inc = l.inc(id);
    let input = json!({ "page": id, "base": ver, "delete": true });
    if by_chat {
        l.call(input.clone()).unwrap();
    } else {
        c.ok("pages.trash", json!({ "inc": inc }));
    }
    (inc, input)
}

pub(super) fn at(c: &mut Client) -> (Value, u64) {
    let ix = c.ok("pages.index", Value::Null);
    (ix["boot"].clone(), ix["seq"].as_u64().unwrap())
}

pub(super) fn gone_n(c: &mut Client) -> u64 {
    c.ok("pages.index", Value::Null)["gone_n"].as_u64().unwrap()
}

/// The feed's entries after `seq`, now.
pub(super) fn since(c: &mut Client, boot: &Value, seq: u64) -> Vec<Value> {
    let w = c.ok("pages.wait", json!({ "since": { "boot": boot, "seq": seq }, "timeout_ms": 0 }));
    w["pages"].as_array().unwrap().clone()
}

pub(super) fn names_gone(entries: &[Value], inc: &str) -> bool {
    entries.iter().any(|e| e["inc"] == inc && e["gone"] == true)
}

/// A `pages.wait` sent and not read yet: parked, or answered.
pub(super) fn park(c: &mut Client, boot: &Value, seq: u64, timeout_ms: u64) -> u64 {
    c.id += 1;
    let req = json!({ "id": c.id, "method": "pages.wait", "params": { "since": { "boot": boot, "seq": seq }, "timeout_ms": timeout_ms } });
    c.send(&format!("{req}\n"));
    c.id
}

/// The parked wait's answer: its entries, and how long it took.
pub(super) fn parked(c: &mut Client, id: u64, from: Instant) -> (Vec<Value>, Duration) {
    let r = c.reply();
    assert_eq!(r["id"], id, "{r}");
    (r["result"]["pages"].as_array().unwrap_or_else(|| panic!("{r}")).clone(), from.elapsed())
}

fn message(e: &Value) -> &str {
    e["message"].as_str().unwrap()
}

/// No answer says what isn't known: that nothing changed (row 2's alone),
/// that it was applied, or that a page was removed for good.
fn says_nothing_false(answer: &str, what: &str) {
    for w in ["nothing changed", "already applied", "removed for good"] {
        assert!(!answer.contains(w), "{what} says {w:?}: {answer}");
    }
}

/// A2: the request's own act is the one committed (§1.10).
pub(super) fn committed(e: &Value, what: &str) {
    assert_eq!(code(e), "unavailable", "{what}: {e}");
    assert_eq!(e["committed"], true, "{what}: {e}");
    assert!(message(e).contains("committed and not finished"), "{what}: {e}");
    assert!(message(e).contains("Input/output error"), "{what}: the fault isn't named: {e}");
    says_nothing_false(message(e), what);
}

/// A3: the check before the write failed, and the request did nothing.
pub(super) fn did_nothing(e: &Value, what: &str) {
    assert_eq!(code(e), "unavailable", "{what}: {e}");
    assert!(e.get("committed").is_none(), "{what}: {e}");
    assert!(message(e).contains("couldn't be checked before this write"), "{what}: {e}");
    assert!(message(e).contains("did nothing"), "{what}: {e}");
    assert!(message(e).contains("Input/output error"), "{what}: the fault isn't named: {e}");
    says_nothing_false(message(e), what);
}

/// The tool's refusal behind a failed check (§1.4's words, which name no
/// page).
pub(super) fn tool_did_nothing(r: &Result<String, String>, what: &str) {
    let m = r.as_ref().err().unwrap_or_else(|| panic!("{what}: answered {r:?}"));
    assert!(m.starts_with("cards_page: the store couldn't be checked before this write ("), "{what}: {m}");
    assert!(m.contains("Input/output error"), "{what}: {m}");
    assert!(m.ends_with("This call did nothing. Send it again later"), "{what}: {m}");
    says_nothing_false(m, what);
}

/// What a row that leaves X `purging` leaves (§1.10): the record, with the
/// receipts it had; `.trash/<x>/` as F left it; no deleted row; and X
/// still one of `gone_n`.
fn as_f_left(l: &L, c: &mut Client, x: &str, receipts: &Value, trash: &Option<BTreeMap<PathBuf, Option<Vec<u8>>>>, n: u64) {
    assert_eq!(l.state_of(x), Some(GoneState::Purging));
    let r = record(l, x).expect("X's record");
    assert_eq!(r["state"], "purging", "{r}");
    assert_eq!(&r["receipts"], receipts, "X's receipts");
    assert_eq!(&trash_of(l, x), trash, ".trash/{x}/ isn't as F left it");
    let g = c.ok("pages.gone", json!({ "limit": 64 }));
    assert!(g["gone"].as_array().unwrap().iter().all(|r| r["inc"] != x), "X is a deleted row: {g}");
    assert_eq!(gone_n(c), n, "X isn't one of gone_n");
}

/// Row 3, as a setup: X deleted, then its purge with F there. What the
/// rows after it start from: X's receipts and its trash as F left them,
/// `gone_n`, and the feed's place after the commit.
struct Purging {
    x: String,
    /// X's delete, as the tool sent it (when a chat deleted it).
    delete: Value,
    receipts: Value,
    trash: Option<BTreeMap<PathBuf, Option<Vec<u8>>>>,
    n: u64,
    boot: Value,
    seq: u64,
}

fn purging(l: &mut L, c: &mut Client, f: &Stuck, step: At, by_chat: bool) -> Purging {
    let (x, delete) = deleted(l, c, "x", by_chat);
    let receipts = record(l, &x).unwrap()["receipts"].clone();
    let n = gone_n(c);
    arm(l, f, &x, step);
    c.ask("pages.purge", json!({ "inc": x }));
    assert_eq!(l.state_of(&x), Some(GoneState::Purging), "{step:?}: the purge didn't commit");
    let trash = trash_of(l, &x);
    let (boot, seq) = at(c);
    Purging { x, delete, receipts, trash, n, boot, seq }
}

// ── The rows ──────────────────────────────────────────────────────────────

/// Row 1: a purge whose check passes and whose steps all go. One request:
/// `{removed: true}`, the feed names X, and `gone_n` is one less.
#[test]
fn row_01_a_purge_that_finishes() {
    let (mut l, _f) = lane_with_f();
    let mut c = l.conn();
    let (x, _) = deleted(&mut l, &mut c, "x", false);
    let (boot, seq) = at(&mut c);
    let n = gone_n(&mut c);
    let k = l.checks();
    assert_eq!(c.ok("pages.purge", json!({ "inc": x })), json!({ "removed": true }));
    assert_eq!(l.checks(), k + 1, "the check ran once");
    assert!(names_gone(&since(&mut c, &boot, seq), &x), "the feed is empty");
    assert_eq!(gone_n(&mut c), n - 1);
    assert_eq!(l.state_of(&x), Some(GoneState::Purged), "a marker: its create receipt is inside the horizon");
    assert!(!trash_dir(&l, &x).exists());
}

/// Row 2: the purge's own step 1 fails, or every place is held: X stays
/// `gone`, as it was; `nothing changed`, or `overloaded` with `in_ms`; the
/// feed is empty.
#[test]
fn row_02_a_purge_that_doesnt_commit() {
    let (mut l, f) = lane_with_f();
    let mut c = l.conn();
    let (x, _) = deleted(&mut l, &mut c, "x", false);
    let before = snapshot(&store_dir(&l));
    let (boot, seq) = at(&mut c);
    let k = l.checks();
    f.once(Step::Rename, &format!("/.gone/{x}.json"));
    let e = c.err("pages.purge", json!({ "inc": x }));
    assert_eq!(f.hits(), 1, "step 1 didn't fail");
    assert_eq!(l.checks(), k + 1);
    assert_eq!(code(&e), "unavailable", "{e}");
    assert!(message(&e).contains("nothing changed"), "{e}");
    assert!(e.get("committed").is_none(), "{e}");
    assert_eq!(l.state_of(&x), Some(GoneState::Gone));
    assert_eq!(snapshot(&store_dir(&l)), before);
    assert!(since(&mut c, &boot, seq).is_empty(), "the feed counted a purge that didn't commit");
    // Every place held: 256 markers, one made and the rest its copies under
    // incarnations of their own.
    let (m, _) = deleted(&mut l, &mut c, "m", false);
    assert_eq!(c.ok("pages.purge", json!({ "inc": m })), json!({ "removed": true }));
    let marker = record(&l, &m).unwrap();
    for i in 1..cards_spec::page::MARKERS_MAX {
        let mut b = [0u8; 12];
        b[..8].copy_from_slice(&(i as u64).to_be_bytes());
        b[8] = 0xee;
        let inc = Inc::mint(b).to_string();
        let mut copy = marker.clone();
        copy["inc"] = json!(inc);
        std::fs::write(store_dir(&l).join(".gone").join(format!("{inc}.json")), copy.to_string()).unwrap();
    }
    let (boot, seq) = at(&mut c);
    let k = l.checks();
    let e = c.err("pages.purge", json!({ "inc": x }));
    assert_eq!(l.checks(), k + 1);
    assert_eq!(code(&e), "overloaded", "{e}");
    assert!(e["in_ms"].as_u64().is_some_and(|ms| ms > 0), "{e}");
    assert_eq!(l.state_of(&x), Some(GoneState::Gone));
    let w = since(&mut c, &boot, seq);
    assert!(!names_gone(&w, &x), "{w:?}");
}

/// Row 3: the purge commits and F fails its step 2 or 3. `unavailable`
/// with `committed: true` and F's error, never `{removed: true}`. A second
/// connection settled on the deleted rows, a `wait` parked, hears at once
/// at the commit, with F still there.
#[test]
fn row_03_a_purge_committed_and_not_finished() {
    for at_ in BOTH {
        let (mut l, f) = lane_with_f();
        let mut c = l.conn();
        let mut watcher = l.conn();
        let (x, _) = deleted(&mut l, &mut c, "x", false);
        let receipts = record(&l, &x).unwrap()["receipts"].clone();
        let n = gone_n(&mut c);
        let (boot, seq) = at(&mut watcher);
        let rows = watcher.ok("pages.gone", json!({ "limit": 64 }));
        assert_eq!(rows["gone"][0]["inc"], x, "{rows}");
        let t = Instant::now();
        let id = park(&mut watcher, &boot, seq, 20_000);
        std::thread::sleep(Duration::from_millis(50));
        arm(&l, &f, &x, at_);
        let k = l.checks();
        let trash = trash_of(&l, &x);
        let e = c.err("pages.purge", json!({ "inc": x }));
        assert_eq!(l.checks(), k + 1, "{at_:?}");
        assert!(f.hits() > 0, "{at_:?}: F didn't fall");
        committed(&e, &format!("{at_:?}"));
        assert!(message(&e).starts_with(&format!("{x}'s removal for good is committed and not finished (")), "{e}");
        let (w, took) = parked(&mut watcher, id, t);
        assert!(names_gone(&w, &x), "{at_:?}: the commit isn't in the feed: {w:?}");
        assert!(took < Duration::from_secs(10), "{at_:?}: the wait answered at its timeout");
        let trash = if at_ == At::Two { trash } else { None };
        as_f_left(&l, &mut c, &x, &receipts, &trash, n);
    }
}

/// Row 4: the same purge again, F still there. Its check fails, on F; the
/// answer is row 3's, by A2; nothing is counted.
#[test]
fn row_04_the_purge_again_with_f_still_there() {
    for at_ in BOTH {
        let (mut l, f) = lane_with_f();
        let mut c = l.conn();
        let mut watcher = l.conn();
        let p = purging(&mut l, &mut c, &f, at_, false);
        let t = Instant::now();
        let id = park(&mut watcher, &p.boot, p.seq, 1500);
        std::thread::sleep(Duration::from_millis(50));
        let (k, hits) = (l.checks(), f.hits());
        let e = c.err("pages.purge", json!({ "inc": p.x }));
        assert_eq!(l.checks(), k + 1, "{at_:?}");
        assert!(f.hits() > hits, "{at_:?}: the check didn't meet F");
        committed(&e, &format!("{at_:?}"));
        let (w, _) = parked(&mut watcher, id, t);
        assert!(w.is_empty(), "{at_:?}: row 4 added an entry: {w:?}");
        as_f_left(&l, &mut c, &p.x, &p.receipts, &p.trash, p.n);
    }
}

/// Row 5: the purge again, F gone: its check finishes X first, and the
/// answer is `{removed: true}`; the feed names X once more; the marker
/// goes when its horizon ends.
#[test]
fn row_05_the_purge_again_with_f_gone() {
    for at_ in BOTH {
        let (mut l, f) = lane_with_f();
        let mut c = l.conn();
        let mut watcher = l.conn();
        let p = purging(&mut l, &mut c, &f, at_, false);
        let t = Instant::now();
        let id = park(&mut watcher, &p.boot, p.seq, 20_000);
        std::thread::sleep(Duration::from_millis(50));
        f.disarm();
        let k = l.checks();
        assert_eq!(c.ok("pages.purge", json!({ "inc": p.x })), json!({ "removed": true }), "{at_:?}");
        assert_eq!(l.checks(), k + 1, "{at_:?}");
        let (w, took) = parked(&mut watcher, id, t);
        assert!(names_gone(&w, &p.x) && took < Duration::from_secs(10), "{at_:?}: {w:?}");
        assert_eq!(l.state_of(&p.x), Some(GoneState::Purged), "{at_:?}");
        assert!(!trash_dir(&l, &p.x).exists());
        assert_eq!(gone_n(&mut c), p.n - 1);
        // Its horizon ends: the next check lets the marker go.
        l.clock.pass(REPLAY_HORIZON_MS + 1);
        assert!(crate::page::keep_once(&l.shared(), Some(7)));
        assert_eq!(l.state_of(&p.x), None, "{at_:?}: the marker outlived its horizon");
    }
}

/// Row 6: a purge of X, `gone`, while another record's journal can't
/// finish: A3, and X is as it was.
#[test]
fn row_06_a_purge_behind_another_records_journal() {
    let (mut l, f) = lane_with_f();
    let mut c = l.conn();
    // X is `w`, deleted; the other record, `x`, is left `purging` by F.
    let (x, _) = deleted(&mut l, &mut c, "w", false);
    let y = purging(&mut l, &mut c, &f, At::Two, false);
    let before = snapshot(&store_dir(&l));
    let (boot, seq) = at(&mut c);
    let k = l.checks();
    let e = c.err("pages.purge", json!({ "inc": x }));
    assert_eq!(l.checks(), k + 1);
    did_nothing(&e, "row 6");
    assert_eq!(l.state_of(&x), Some(GoneState::Gone));
    assert_eq!(snapshot(&store_dir(&l)), before);
    assert!(since(&mut c, &boot, seq).is_empty());
    as_f_left(&l, &mut c, &y.x, &y.receipts, &y.trash, y.n);
}

/// Row 7: a restore of X, `purging`, F still there: A3, never `not_found`.
#[test]
fn row_07_a_restore_of_x_with_f_still_there() {
    for at_ in BOTH {
        let (mut l, f) = lane_with_f();
        let mut c = l.conn();
        let p = purging(&mut l, &mut c, &f, at_, false);
        let k = l.checks();
        let e = c.err("pages.restore", json!({ "inc": p.x }));
        assert_eq!(l.checks(), k + 1, "{at_:?}");
        did_nothing(&e, &format!("{at_:?}"));
        assert!(since(&mut c, &p.boot, p.seq).is_empty());
        as_f_left(&l, &mut c, &p.x, &p.receipts, &p.trash, p.n);
    }
}

/// Row 8: the restore with F gone: the check finishes X, and the restore
/// is `not_found`; the feed names X (the finish).
#[test]
fn row_08_a_restore_of_x_with_f_gone() {
    for at_ in BOTH {
        let (mut l, f) = lane_with_f();
        let mut c = l.conn();
        let p = purging(&mut l, &mut c, &f, at_, false);
        f.disarm();
        let k = l.checks();
        let e = c.err("pages.restore", json!({ "inc": p.x }));
        assert_eq!(l.checks(), k + 1, "{at_:?}");
        assert_eq!(code(&e), "not_found", "{at_:?}: {e}");
        assert_eq!(l.state_of(&p.x), Some(GoneState::Purged));
        assert!(names_gone(&since(&mut c, &p.boot, p.seq), &p.x), "{at_:?}");
    }
}

/// Row 9: a restore of Y left `restoring`, its own step failing still:
/// `committed: true` (A2), the first time and every time after. A trash of
/// a page left `deleting` is the same, its first answer too (Shady,
/// Revision 3.5: the first post-commit failure, not only its repeat).
#[test]
fn row_09_a_restore_or_trash_left_half_way_says_committed() {
    // The restore: its page record can't be written at r2.
    let (mut l, f) = lane_with_f();
    let mut c = l.conn();
    let (y, _) = deleted(&mut l, &mut c, "y", false);
    f.arm(Step::Rename, "/y/page.json", None);
    for n in 0..3 {
        let (boot, seq) = at(&mut c);
        let k = l.checks();
        let e = c.err("pages.restore", json!({ "inc": y }));
        assert_eq!(l.checks(), k + 1, "{n}");
        committed(&e, &format!("restore {n}"));
        assert!(message(&e).starts_with(&format!("{y}'s restore is committed and not finished (")), "{e}");
        assert_eq!(l.state_of(&y), Some(GoneState::Restoring));
        if n > 0 {
            assert!(since(&mut c, &boot, seq).is_empty(), "{n}");
        }
    }
    f.disarm();
    let r = c.ok("pages.restore", json!({ "inc": y }));
    assert_eq!((r["state"].clone(), r["rev"].clone()), (json!("live"), json!(2)), "{r}");
    // The trash: its folder can't be moved.
    let (mut l, f) = lane_with_f();
    let mut c = l.conn();
    l.make("z");
    let z = l.inc("z");
    f.arm(Step::Rename, &format!("/.trash/{z}"), None);
    for n in 0..3 {
        let (boot, seq) = at(&mut c);
        let k = l.checks();
        let e = c.err("pages.trash", json!({ "inc": z }));
        assert_eq!(l.checks(), k + 1, "{n}");
        committed(&e, &format!("trash {n}"));
        assert!(message(&e).starts_with(&format!("{z}'s delete is committed and not finished (")), "{e}");
        assert_eq!(l.state_of(&z), Some(GoneState::Deleting));
        assert!(store_dir(&l).join("z").is_dir());
        if n > 0 {
            assert!(since(&mut c, &boot, seq).is_empty(), "{n}");
        }
    }
    f.disarm();
    let r = c.ok("pages.trash", json!({ "inc": z }));
    assert_eq!(r["inc"], z, "{r}");
    assert_eq!(l.state_of(&z), Some(GoneState::Gone));
}

/// Row 10: any other write from the lane, F still there: a trash, a
/// restore and a purge of other pages. A3, and each page is as it was.
#[test]
fn row_10_the_lanes_other_writes_with_f_there() {
    let (mut l, f) = lane_with_f();
    let mut c = l.conn();
    l.make("a");
    let a = l.inc("a");
    let (b, _) = deleted(&mut l, &mut c, "b", false);
    let (d, _) = deleted(&mut l, &mut c, "d", false);
    let p = purging(&mut l, &mut c, &f, At::Two, false);
    let before = snapshot(&store_dir(&l));
    for (method, inc) in [("pages.trash", &a), ("pages.restore", &b), ("pages.purge", &d)] {
        let k = l.checks();
        let e = c.err(method, json!({ "inc": inc }));
        assert_eq!(l.checks(), k + 1, "{method}");
        did_nothing(&e, method);
    }
    assert_eq!(snapshot(&store_dir(&l)), before);
    assert_eq!((l.state_of(&b), l.state_of(&d)), (Some(GoneState::Gone), Some(GoneState::Gone)));
    assert!(since(&mut c, &p.boot, p.seq).is_empty());
    as_f_left(&l, &mut c, &p.x, &p.receipts, &p.trash, p.n);
}

/// Row 11: the tool, F still there: a create, a change and a delete, each
/// refused in §1.4's words. No page changes and no receipt is written.
#[test]
fn row_11_the_tools_writes_with_f_there() {
    let (mut l, f) = lane_with_f();
    let mut c = l.conn();
    let ver = l.make("a");
    let p = purging(&mut l, &mut c, &f, At::Two, false);
    let before = snapshot(&store_dir(&l));
    for (what, input) in [
        ("create", make("n", "N")),
        ("change", json!({ "page": "a", "base": ver, "title": "A2" })),
        ("delete", json!({ "page": "a", "base": ver, "delete": true })),
    ] {
        let k = l.checks();
        let r = l.call(input);
        assert_eq!(l.checks(), k + 1, "{what}");
        tool_did_nothing(&r, what);
    }
    assert_eq!(snapshot(&store_dir(&l)), before);
    assert!(since(&mut c, &p.boot, p.seq).is_empty());
    as_f_left(&l, &mut c, &p.x, &p.receipts, &p.trash, p.n);
}

/// Row 12: the tool, F still there, a call sent again whose receipt X's
/// record holds (X's delete, and its create): row 11's refusal. Never
/// `already applied`, and never `removed for good`.
#[test]
fn row_12_a_retry_whose_receipt_x_holds_with_f_there() {
    let (mut l, f) = lane_with_f();
    let mut c = l.conn();
    let p = purging(&mut l, &mut c, &f, At::Two, true);
    let before = snapshot(&store_dir(&l));
    let delete = record(&l, &p.x).unwrap()["receipts"].as_array().unwrap().iter().any(|r| r["did"] == "delete");
    assert!(delete, "X's record holds no delete receipt");
    for (what, input) in [("the delete", p.delete.clone()), ("the create", make("x", "x"))] {
        let k = l.checks();
        let r = l.call(input);
        assert_eq!(l.checks(), k + 1, "{what}");
        tool_did_nothing(&r, what);
    }
    assert_eq!(snapshot(&store_dir(&l)), before);
    as_f_left(&l, &mut c, &p.x, &p.receipts, &p.trash, p.n);
}

/// Row 13: row 12's calls with F gone: the check finishes X, and each is
/// answered from the marker, `already applied · that page was deleted …
/// and removed for good`. Where no marker is kept (its horizon ended
/// first), the delete is §5.4's refusal for an incarnation the store
/// doesn't have.
#[test]
fn row_13_the_retry_with_f_gone() {
    for marker in [true, false] {
        let (mut l, f) = lane_with_f();
        let mut c = l.conn();
        let p = purging(&mut l, &mut c, &f, At::Two, true);
        f.disarm();
        if !marker {
            l.clock.pass(REPLAY_HORIZON_MS + 1);
        }
        let k = l.checks();
        let r = l.call(p.delete.clone());
        assert_eq!(l.checks(), k + 1, "{marker}");
        assert!(names_gone(&since(&mut c, &p.boot, p.seq), &p.x), "{marker}: the finish isn't in the feed");
        if marker {
            assert_eq!(l.state_of(&p.x), Some(GoneState::Purged));
            let r = r.unwrap();
            let line = r.lines().nth(1).unwrap_or_default();
            assert!(line.starts_with("already applied · that page was deleted ") && line.ends_with(" and removed for good"), "{r}");
            let r = l.call(make("x", "x")).unwrap();
            let line = r.lines().nth(1).unwrap_or_default();
            assert!(line.starts_with("already applied · that page was deleted ") && line.ends_with(" and removed for good"), "{r}");
        } else {
            assert_eq!(l.state_of(&p.x), None);
            assert_eq!(r, Err("cards_page: base isn't a version of any page here; read x".to_string()));
        }
    }
}

/// 256 deletion records, X the oldest, every one past the horizon: X made
/// and deleted (by a chat, or the user), the rest copies of its record
/// under incarnations of their own, each a minute later. And a live page
/// `p`.
fn at_the_cap(l: &mut L, c: &mut Client, by_chat: bool) -> (String, String) {
    let (x, _) = deleted(l, c, "x", by_chat);
    let ver = l.make("p");
    let r = record(l, &x).unwrap();
    for i in 1..cards_spec::page::GONE_MAX {
        let mut b = [0u8; 12];
        b[..8].copy_from_slice(&(i as u64).to_be_bytes());
        b[8] = 0xcc;
        let inc = Inc::mint(b).to_string();
        let mut copy = r.clone();
        copy["inc"] = json!(inc);
        copy["at_ms"] = json!(r["at_ms"].as_u64().unwrap() + 60_000 * i as u64);
        std::fs::write(store_dir(l).join(".gone").join(format!("{inc}.json")), copy.to_string()).unwrap();
    }
    l.clock.pass(REPLAY_HORIZON_MS + 1);
    // The keeper's check, due now, reads them.
    assert!(crate::page::keep_once(&l.shared(), Some(7)));
    (x, ver)
}

/// Records that aren't markers, on disk.
fn records_n(l: &L) -> usize {
    std::fs::read_dir(store_dir(l).join(".gone"))
        .unwrap()
        .filter(|e| {
            let p = e.as_ref().unwrap().path();
            p.extension().is_some_and(|x| x == "json")
                && serde_json::from_slice::<Value>(&std::fs::read(&p).unwrap()).unwrap()["state"] != "purged"
        })
        .count()
}

/// Row 14: a delete at 256 records, an agent's or the user's, whose
/// room-making removal of X meets F. Refused before its own commit,
/// naming what isn't finished: the page live at its `rev` with no receipt
/// added, 256 records and never 257. Sent again with F there, it is row 10
/// or 11; with F gone, it deletes.
#[test]
fn row_14_a_delete_at_the_cap_whose_room_isnt_made() {
    for by_chat in [true, false] {
        let what = if by_chat { "the agent's" } else { "the user's" };
        let (mut l, f) = lane_with_f();
        let mut c = l.conn();
        let (x, ver) = at_the_cap(&mut l, &mut c, by_chat);
        let p = l.inc("p");
        assert_eq!(gone_n(&mut c), 256, "{what}");
        let page = std::fs::read(store_dir(&l).join("p/page.json")).unwrap();
        let receipts = record(&l, &x).unwrap()["receipts"].clone();
        let trash = trash_of(&l, &x);
        let (boot, seq) = at(&mut c);
        arm(&l, &f, &x, At::Two);
        let k = l.checks();
        let delete = json!({ "page": "p", "base": ver, "delete": true });
        if by_chat {
            let r = l.call(delete.clone());
            let m = r.as_ref().err().unwrap_or_else(|| panic!("{what}: {r:?}"));
            assert!(m.starts_with("cards_page: 256 deleted pages are kept already. Removing x (deleted "), "{m}");
            assert!(m.contains(") for good to make room isn't finished (") && m.contains("Input/output error"), "{m}");
            assert!(m.ends_with("; p wasn't deleted. Send the delete again"), "{m}");
        } else {
            let e = c.err("pages.trash", json!({ "inc": p }));
            assert_eq!(code(&e), "unavailable", "{e}");
            assert!(e.get("committed").is_none(), "{e}");
            assert!(message(&e).contains("isn't finished") && message(&e).contains("wasn't deleted"), "{e}");
            assert!(message(&e).contains("Input/output error"), "{e}");
        }
        assert_eq!(l.checks(), k + 1, "{what}");
        assert_eq!(l.state_of(&x), Some(GoneState::Purging), "{what}");
        assert_eq!(std::fs::read(store_dir(&l).join("p/page.json")).unwrap(), page, "{what}: p changed");
        assert_eq!(c.ok("pages.index", Value::Null)["pages"][0]["inc"], p);
        assert_eq!(records_n(&l), 256, "{what}");
        assert!(names_gone(&since(&mut c, &boot, seq), &x), "{what}: X's commit isn't in the feed");
        as_f_left(&l, &mut c, &x, &receipts, &trash, 256);
        // Again, F there: rows 11 and 10.
        let k = l.checks();
        if by_chat {
            tool_did_nothing(&l.call(delete.clone()), what);
        } else {
            did_nothing(&c.err("pages.trash", json!({ "inc": p })), what);
        }
        assert_eq!(l.checks(), k + 1, "{what}");
        assert_eq!(records_n(&l), 256, "{what}");
        // F gone: it deletes, and there are 256 still.
        f.disarm();
        if by_chat {
            l.call(delete).unwrap();
        } else {
            c.ok("pages.trash", json!({ "inc": p }));
        }
        assert_eq!(l.state_of(&x), None, "{what}: X is past its horizon, so no marker");
        assert_eq!(l.state_of(&p), Some(GoneState::Gone));
        assert_eq!(records_n(&l), 256, "{what}");
        assert_eq!(gone_n(&mut c), 256, "{what}");
    }
}

/// Row 15: reads, by either lane, F still there: none runs the check, and
/// each answers as ever. X is no deleted row, and is one of `gone_n`.
#[test]
fn row_15_reads_with_f_there() {
    let (mut l, f) = lane_with_f();
    let mut c = l.conn();
    l.make("a");
    let a = l.inc("a");
    let p = purging(&mut l, &mut c, &f, At::Two, false);
    let k = l.checks();
    let ix = c.ok("pages.index", Value::Null);
    assert_eq!((ix["gone_n"].as_u64(), ix["pages"][0]["inc"].clone()), (Some(p.n), json!(a)), "{ix}");
    let g = c.ok("pages.gone", json!({ "limit": 64 }));
    assert!(g["gone"].as_array().unwrap().iter().all(|r| r["inc"] != p.x.as_str()), "{g}");
    assert_eq!(c.ok("pages.get", json!({ "inc": a }))["page"]["inc"], a);
    assert!(since(&mut c, &p.boot, p.seq).is_empty());
    assert!(l.call(json!({ "page": "a", "read": true })).is_ok());
    assert!(l.call(json!({ "list": true })).unwrap().contains("a"));
    as_f_left(&l, &mut c, &p.x, &p.receipts, &p.trash, p.n);
    assert_eq!(l.checks(), k, "a read ran the check");
}

/// Row 16: the keeper, F still there, then gone. With F, its check fails
/// at each tick and nothing is counted; then it passes and finishes X, the
/// feed names X, and nothing more is owed: the next tick runs none.
#[test]
fn row_16_the_keeper() {
    for at_ in BOTH {
        let (mut l, f) = lane_with_f();
        let mut c = l.conn();
        let p = purging(&mut l, &mut c, &f, at_, false);
        let s = l.shared();
        for tick in 1..=3 {
            let (k, hits) = (l.checks(), f.hits());
            assert!(crate::page::keep_once(&s, Some(7)));
            assert_eq!(l.checks(), k + 1, "{at_:?}: tick {tick} ran no check");
            assert!(f.hits() > hits, "{at_:?}");
        }
        assert!(since(&mut c, &p.boot, p.seq).is_empty());
        as_f_left(&l, &mut c, &p.x, &p.receipts, &p.trash, p.n);
        f.disarm();
        let k = l.checks();
        assert!(crate::page::keep_once(&s, Some(7)));
        assert_eq!(l.checks(), k + 1, "{at_:?}");
        assert_eq!(l.state_of(&p.x), Some(GoneState::Purged));
        assert!(names_gone(&since(&mut c, &p.boot, p.seq), &p.x));
        assert!(crate::page::keep_once(&s, Some(7)));
        assert_eq!(l.checks(), k + 1, "{at_:?}: a check ran with nothing owed");
    }
}

/// Row 17: a start, F still there. Its check fails: pages stay closed,
/// nothing is served, and every call is refused, saying why; the keeper
/// tries again at each tick. With F gone it opens, X is a marker (its
/// horizon begun again at this start), under a new `boot`.
#[test]
fn row_17_a_start_with_f_there() {
    let (mut l, f) = lane_with_f();
    let mut c = l.conn();
    let p = purging(&mut l, &mut c, &f, At::Two, false);
    // X's horizon, as this owner gave it, ends.
    l.clock.pass(REPLAY_HORIZON_MS + 1);
    drop(c);
    l.lane.take().unwrap().stop();
    // The process ends: its store, and the lock with it, let go.
    {
        let s = l.shared();
        let mut own = s.own.lock().unwrap();
        own.store = None;
        own.feed = None;
    }
    l.pages = None;
    let roots = Roots::from_home(Some(l.tmp.0.clone().into_os_string())).unwrap();
    let mut e = env(&l.clock, &l.parent);
    e.lane = true;
    let f2 = f.clone();
    l.pages = Some(Pages::unopened(roots, e, Arc::new(move || f2.hook())));
    let s = l.shared();
    let opens = || s.probe.opens.load(Ordering::SeqCst);
    for tick in 1..=2 {
        let (o, hits) = (opens(), f.hits());
        assert!(crate::page::keep_once(&s, Some(7)));
        assert_eq!(opens(), o + 1, "tick {tick}: not tried again");
        assert!(f.hits() > hits, "tick {tick}: the start's check didn't meet F");
        assert!(l.pages.as_ref().unwrap().with_store(|_| ()).is_none(), "tick {tick}: pages opened");
        assert!(!l.sock().exists(), "tick {tick}: served before the check passed");
        let r = l.call(make("n", "N"));
        let m = r.as_ref().err().unwrap_or_else(|| panic!("{r:?}"));
        assert!(m.contains("pages stay closed") && m.contains("Input/output error"), "{m}");
    }
    f.disarm();
    assert!(crate::page::keep_once(&s, Some(7)));
    assert_eq!(l.state_of(&p.x), Some(GoneState::Purged), "no marker: the start's horizon wasn't begun again");
    assert!(!trash_dir(&l, &p.x).exists());
    let mut c = l.conn();
    let boot = c.ok("info", Value::Null)["boot"].clone();
    assert_ne!(boot, p.boot, "the same boot after a start");
    let lane = s.own.lock().unwrap().lane.take().unwrap();
    lane.stop();
}

/// A walk of the deleted rows in two replies, a purge's commit between
/// them (F there): a `wait` from the `seq` read before the walk isn't
/// empty.
#[test]
fn a_walk_of_the_deleted_rows_with_a_purge_committed_between() {
    let (mut l, f) = lane_with_f();
    let mut c = l.conn();
    let (y, _) = deleted(&mut l, &mut c, "y", false);
    let (x, _) = deleted(&mut l, &mut c, "x", false);
    let (boot, seq) = at(&mut c);
    let one = c.ok("pages.gone", json!({ "limit": 1 }));
    assert_eq!(one["gone"][0]["inc"], x, "{one}");
    arm(&l, &f, &y, At::Two);
    committed(&c.err("pages.purge", json!({ "inc": y })), "the purge");
    let two = c.ok("pages.gone", json!({ "after": one["next"], "limit": 1 }));
    assert!(two["gone"].as_array().unwrap().is_empty(), "{two}");
    assert!(names_gone(&since(&mut c, &boot, seq), &y), "the walk's lists aren't whole, and the feed says nothing");
}
