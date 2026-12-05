//! Recovery after a refusal (R2a.1b (2); §1.4, §7.2 rule 12; Shady,
//! Revision 3.5 P2-1). A read the shared reader refuses for a live page
//! marks its entry, in memory: the check that reads that folder again
//! counts one entry for it, changed or not, and one that fails counts none.
//! Each case runs on one connection that parks a `pages.wait` after its
//! refused `pages.get` and sends nothing else, with the keeper's round run
//! by the test.

use super::checked::edit;
use super::paths::{at, park, parked, since};
use super::*;

/// A parked wait's longest, here: a wait that should answer does so at the
/// round, long before it.
const PARK_MS: u64 = 3_000;

/// `a` made as pr-150, `b` and `w` beside it, and a connection: `a`'s
/// incarnation, its row, and the feed's position.
fn setup(l: &mut L) -> (Client, String, Value, Value, u64) {
    let mut c = l.conn();
    let a = l.rich("a");
    l.make("b");
    let row = c.row("a");
    let (boot, seq) = at(&mut c);
    (c, a, row, boot, seq)
}

/// Another text for `a`'s markdown block, at the same `rev`.
fn retext(l: &L, text: &str) {
    edit(&l.dir("a").join("page.json"), |v| {
        let b = v["blocks"].as_array_mut().unwrap().iter_mut().find(|b| b["kind"] == "markdown").unwrap();
        b["body"]["text"] = json!(text);
    });
}

/// After the round, nothing more: the keeper's next round counts nothing.
fn a_round_after_counts_nothing(l: &L, c: &mut Client) {
    let (boot, seq) = at(c);
    l.tick();
    assert!(since(c, &boot, seq).is_empty(), "a round after counted");
}

/// `page.json` replaced by other bytes, the read refused, the first bytes
/// written back, then the round: the wait answers one entry `{id, inc,
/// rev}` at the same `rev`, the row is equal field for field, and the read
/// then answers the page. A round after counts nothing. Then the fault is
/// back (W29): another refusal, and another entry at the round after it.
#[test]
fn the_same_bytes_put_back_are_one_entry() {
    let f = Stuck::default();
    let mut l = served_with(LIMITS, Some(f.hook()));
    let (mut c, a, row, boot, seq) = setup(&mut l);
    let p = l.dir("a").join("page.json");
    let first = std::fs::read(&p).unwrap();
    retext(&l, "other bytes, for a moment");
    assert_eq!(code(&c.err("pages.get", json!({ "inc": a }))), "unavailable");
    std::fs::write(&p, &first).unwrap();
    let id = park(&mut c, &boot, seq, PARK_MS);
    let t = Instant::now();
    f.steps();
    l.tick();
    let (entries, _) = parked(&mut c, id, t);
    assert_eq!(entries, [json!({ "id": "a", "inc": a, "rev": row["rev"] })], "the round didn't pay the refused reader one entry");
    assert_eq!(c.row("a"), row, "the row isn't equal field for field");
    assert_eq!(c.ok("pages.get", json!({ "inc": a }))["page"]["id"], "a");
    a_round_after_counts_nothing(&l, &mut c);
    // The fault is back after a check passed: another cycle, as the first.
    let (boot, seq) = at(&mut c);
    retext(&l, "other bytes, again");
    assert_eq!(code(&c.err("pages.get", json!({ "inc": a }))), "unavailable");
    std::fs::write(&p, &first).unwrap();
    let id = park(&mut c, &boot, seq, PARK_MS);
    let t = Instant::now();
    l.tick();
    let (entries, _) = parked(&mut c, id, t);
    assert_eq!(entries.len(), 1, "{entries:?}");
    a_round_after_counts_nothing(&l, &mut c);
}

/// A record's read made to fail with every byte as it was: `unavailable`
/// in §1.4's words, and then the same. The fault held across three rounds:
/// three failed checks, counted, no entry, and the wait still parked. Then
/// lifted: one entry, and a round after counts nothing.
#[test]
fn a_record_that_cant_be_read_is_one_entry_once_it_can() {
    let f = Stuck::default();
    let mut l = served_with(LIMITS, Some(f.hook()));
    let (mut c, a, row, boot, seq) = setup(&mut l);
    f.arm(Step::Read, "/pages/a/page.json", None);
    let dir = l.dir("a").display().to_string();
    let words = format!("page a couldn't be read (Input/output error (os error 5) on {dir}); the store tries again within a few seconds");
    for _ in 0..2 {
        let e = c.err("pages.get", json!({ "inc": a }));
        assert_eq!((code(&e), e["message"].as_str().unwrap()), ("unavailable", words.as_str()), "{e}");
    }
    let m = l.call(json!({ "page": "a", "read": true })).unwrap_err();
    assert_eq!(
        m,
        format!(
            "cards_page: couldn't read a (Input/output error (os error 5) on {dir}); nothing was read. \
             The store tries again within a few seconds; read it again then"
        )
    );
    let id = park(&mut c, &boot, seq, 30_000);
    let t = Instant::now();
    for n in 1..=3 {
        let k = l.checks();
        l.tick();
        assert_eq!(l.checks(), k + 1, "round {n} ran no check");
        assert!(l.pages.as_ref().unwrap().with_store(|s| s.owed()).unwrap(), "round {n}: the failed check isn't owed");
        assert!(c.quiet_for(100), "round {n}: the wait answered while the check fails");
    }
    f.disarm();
    l.tick();
    let (entries, _) = parked(&mut c, id, t);
    assert_eq!(entries, [json!({ "id": "a", "inc": a, "rev": row["rev"] })]);
    assert_eq!(c.row("a"), row);
    assert_eq!(c.ok("pages.get", json!({ "inc": a }))["page"]["id"], "a");
    a_round_after_counts_nothing(&l, &mut c);
}

/// Four refusals before one round, by `pages.get` on two connections, the
/// tool's `read` and a grant's look: one mark, and one entry.
#[test]
fn four_refusals_are_one_entry() {
    let mut l = served();
    let (mut c, a, row, boot, seq) = setup(&mut l);
    let mut c2 = l.conn();
    let p = l.dir("a").join("page.json");
    let first = std::fs::read(&p).unwrap();
    let def = l
        .pages
        .as_ref()
        .unwrap()
        .with_store(|s| s.read_page(&PageId::parse("a").unwrap()).unwrap().unwrap().sources["checks"].source.def("checks").to_string())
        .unwrap();
    retext(&l, "other bytes, for a moment");
    assert_eq!(code(&c.err("pages.get", json!({ "inc": a }))), "unavailable");
    assert_eq!(code(&c2.err("pages.get", json!({ "inc": a }))), "unavailable");
    assert!(l.call(json!({ "page": "a", "read": true })).is_err());
    let w = c2.ok("pages.watch", json!({ "grants": [{ "inc": a, "source": "checks", "def": def, "tgt": "/t" }] }));
    assert_eq!(w["leases"][0]["why"], "gone", "{w}");
    std::fs::write(&p, &first).unwrap();
    let id = park(&mut c, &boot, seq, PARK_MS);
    let t = Instant::now();
    l.tick();
    let (entries, _) = parked(&mut c, id, t);
    assert_eq!(entries, [json!({ "id": "a", "inc": a, "rev": row["rev"] })]);
    a_round_after_counts_nothing(&l, &mut c);
}

/// A refusal, then other bytes at the same `rev` taken by the round: one
/// entry, not two.
#[test]
fn a_refusal_and_a_change_are_one_entry() {
    let mut l = served();
    let (mut c, a, row, boot, seq) = setup(&mut l);
    retext(&l, "other bytes, to stay");
    assert_eq!(code(&c.err("pages.get", json!({ "inc": a }))), "unavailable");
    let id = park(&mut c, &boot, seq, PARK_MS);
    let t = Instant::now();
    l.tick();
    let (entries, _) = parked(&mut c, id, t);
    assert_eq!(entries, [json!({ "id": "a", "inc": a, "rev": row["rev"] })]);
    assert_eq!(c.row("a"), row);
    assert!(c.ok("pages.get", json!({ "inc": a })).to_string().contains("other bytes, to stay"));
    a_round_after_counts_nothing(&l, &mut c);
}

/// A check that fails on another folder after it has read the marked one:
/// the marked page's entry is counted before the lock goes, and the check
/// is still owed.
#[test]
fn a_check_that_fails_after_the_marked_page_counts_it() {
    let f = Stuck::default();
    let mut l = served_with(LIMITS, Some(f.hook()));
    let (mut c, a, row, boot, seq) = setup(&mut l);
    f.once(Step::Read, "/pages/a/page.json");
    assert_eq!(code(&c.err("pages.get", json!({ "inc": a }))), "unavailable");
    // `b` sorts after `a`: its record written again, so the check reads
    // it, and can't.
    let pb = l.dir("b").join("page.json");
    std::fs::write(&pb, std::fs::read(&pb).unwrap()).unwrap();
    f.arm(Step::Read, "/pages/b/page.json", None);
    let id = park(&mut c, &boot, seq, PARK_MS);
    let t = Instant::now();
    let k = l.checks();
    l.tick();
    assert_eq!(l.checks(), k + 1);
    let (entries, _) = parked(&mut c, id, t);
    assert_eq!(entries, [json!({ "id": "a", "inc": a, "rev": row["rev"] })]);
    assert!(l.pages.as_ref().unwrap().with_store(|s| s.owed()).unwrap(), "the failed check isn't owed");
    f.disarm();
    let k = l.checks();
    l.tick();
    assert_eq!(l.checks(), k + 1, "the owed check didn't run");
}

/// `index.json` has no field for the mark: a row is what the check
/// projected, the fingerprint and the page's chat among it, and nothing
/// that says a read was refused.
#[test]
fn the_index_holds_no_mark() {
    let mut l = served();
    let (mut c, a, ..) = setup(&mut l);
    retext(&l, "other bytes");
    assert_eq!(code(&c.err("pages.get", json!({ "inc": a }))), "unavailable");
    let v = base(&l.call(json!({ "page": "b", "read": true })).unwrap());
    l.call(json!({ "page": "b", "base": v, "title": "B2" })).unwrap();
    let ix: Value = serde_json::from_slice(&std::fs::read(l.dir("index.json")).unwrap()).unwrap();
    let row = ix["pages"].as_array().unwrap().iter().find(|r| r["id"] == "a").unwrap();
    let keys: Vec<&str> = row.as_object().unwrap().keys().map(String::as_str).collect();
    let mut want = vec![
        "blocks",
        "chat",
        "fp",
        "id",
        "ident",
        "inc",
        "rev",
        "sgen",
        "sources",
        "state",
        "stats",
        "sub",
        "title",
        "updated_ms",
        "writer",
    ];
    want.sort_unstable();
    let mut keys = keys;
    keys.sort_unstable();
    assert_eq!(keys, want, "{row}");
    assert!(row["chat"].is_object() && row["fp"].as_str().is_some_and(|f| f.len() == 64), "{row}");
}
