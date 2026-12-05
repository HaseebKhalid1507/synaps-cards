//! What the owner owes (R2a.1a (4) and (5)): the keeper's check at its next
//! tick while one is owed (§1.4), a folder's sync not confirmed among the
//! steps after a commit, and none before it is due when nothing is; and a
//! deleted row's record changed behind the owner, counted by the feed
//! (§7.2).

use cards_spec::page::record::GoneState;

use super::admission::store_dir;
use super::*;
use crate::page::keep_once;
use crate::page::store::EXPIRY_AFTER_START_MS;

/// With nothing owed, the keeper runs no check before one is due: 15
/// minutes after the owner's start, then daily.
#[test]
fn with_nothing_owed_the_keeper_runs_no_check_before_it_is_due() {
    let mut l = served();
    l.make("a");
    let s = l.shared();
    let k = l.checks();
    for _ in 0..3 {
        assert!(keep_once(&s, Some(7)));
    }
    assert_eq!(l.checks(), k, "a check ran with nothing owed or due");
    l.clock.pass(EXPIRY_AFTER_START_MS);
    assert!(keep_once(&s, Some(7)));
    assert_eq!(l.checks(), k + 1, "the due check didn't run");
    assert!(keep_once(&s, Some(7)));
    assert_eq!(l.checks(), k + 1);
}

/// A step after a commit made to fail (the index's write after a change; a
/// delete's move): the keeper's next tick runs the check, which finishes
/// it, and the tick after runs none.
#[test]
fn a_step_after_a_commit_that_failed_is_checked_at_the_next_tick() {
    let f = Stuck::default();
    let mut l = served_with(LIMITS, Some(f.hook()));
    let mut c = l.conn();
    let ver = l.make("a");
    let s = l.shared();
    f.once(Step::Rename, "/pages/index.json");
    let r = l.call(json!({ "page": "a", "base": ver, "title": "A2" }));
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(f.hits(), 1, "the index's write didn't fail");
    let k = l.checks();
    assert!(keep_once(&s, Some(7)));
    assert_eq!(l.checks(), k + 1, "the owed check didn't run at the next tick");
    assert!(keep_once(&s, Some(7)));
    assert_eq!(l.checks(), k + 1, "a check ran with nothing owed");
    l.make("b");
    let b = l.inc("b");
    f.once(Step::Rename, &format!("/.trash/{b}"));
    c.ask("pages.trash", json!({ "inc": b }));
    assert_eq!(f.hits(), 2);
    assert_eq!(l.state_of(&b), Some(GoneState::Deleting));
    let k = l.checks();
    assert!(keep_once(&s, Some(7)));
    assert_eq!(l.checks(), k + 1, "the owed check didn't run at the next tick");
    assert_eq!(l.state_of(&b), Some(GoneState::Gone));
    assert!(store_dir(&l).join(".trash").join(&b).is_dir());
    assert!(keep_once(&s, Some(7)));
    assert_eq!(l.checks(), k + 1, "a check ran with nothing owed");
}

/// A folder's sync after a commit that failed (§1.4: the write is `ok`,
/// with its warning, and `info` says `unsynced`) is a step after a commit
/// too (Shady, #22 Round 1, P2-2): the owner owes a check, the keeper's
/// next tick runs it and its sync confirms the folder, and the tick after
/// runs none.
#[test]
fn a_folder_sync_that_failed_after_a_commit_is_checked_at_the_next_tick() {
    let f = Stuck::default();
    let mut l = served_with(LIMITS, Some(f.hook()));
    let mut c = l.conn();
    let ver = l.make("a");
    let s = l.shared();
    f.once(Step::SyncDir, "/pages/a");
    let r = l.call(json!({ "page": "a", "base": ver, "title": "A2" })).unwrap();
    assert_eq!(f.hits(), 1, "the folder's sync didn't fail");
    assert!(r.contains("\nStored, but the disk didn't confirm it ("), "{r}");
    assert_eq!(c.ok("info", Value::Null)["unsynced"], true);
    let k = l.checks();
    assert!(keep_once(&s, Some(7)));
    assert_eq!(l.checks(), k + 1, "the owed check didn't run at the next tick");
    assert!(c.ok("info", Value::Null).get("unsynced").is_none(), "the check didn't sync it");
    assert!(keep_once(&s, Some(7)));
    assert_eq!(l.checks(), k + 1, "a check ran with nothing owed");
}

/// The same with a fault that lasts: each tick's check tries the sync
/// again and still owes it, though it found nothing else to do, so a check
/// that passes doesn't settle it; `unsynced` stays. The fault gone, the
/// next tick's sync confirms it, and the tick after runs none.
#[test]
fn a_folder_sync_that_keeps_failing_is_tried_at_each_tick() {
    let f = Stuck::default();
    let mut l = served_with(LIMITS, Some(f.hook()));
    let mut c = l.conn();
    let ver = l.make("a");
    let s = l.shared();
    f.arm(Step::SyncDir, "/pages/a", None);
    let r = l.call(json!({ "page": "a", "base": ver, "title": "A2" })).unwrap();
    assert!(r.contains("\nStored, but the disk didn't confirm it ("), "{r}");
    for tick in 1..=3 {
        let (k, hits) = (l.checks(), f.hits());
        assert!(keep_once(&s, Some(7)));
        assert_eq!(l.checks(), k + 1, "tick {tick} ran no check, the folder unsynced");
        assert!(f.hits() > hits, "tick {tick}'s check didn't try the sync again");
        assert_eq!(c.ok("info", Value::Null)["unsynced"], true, "tick {tick}");
    }
    f.disarm();
    let k = l.checks();
    assert!(keep_once(&s, Some(7)));
    assert_eq!(l.checks(), k + 1);
    assert!(c.ok("info", Value::Null).get("unsynced").is_none(), "the check didn't sync it");
    assert!(keep_once(&s, Some(7)));
    assert_eq!(l.checks(), k + 1, "a check ran with nothing owed");
}

/// A deleted row's record changed behind the owner (its title): the check
/// that reads it counts an entry for it, and the row says what the record
/// does now.
#[test]
fn a_deleted_rows_record_changed_behind_the_owner_is_an_entry() {
    let mut l = served();
    let mut c = l.conn();
    l.make("x");
    let x = l.inc("x");
    c.ok("pages.trash", json!({ "inc": x }));
    let ix = c.ok("pages.index", Value::Null);
    let p = store_dir(&l).join(".gone").join(format!("{x}.json"));
    let mut r: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    r["title"] = json!("Renamed behind the owner");
    std::fs::write(&p, r.to_string()).unwrap();
    l.clock.pass(EXPIRY_AFTER_START_MS);
    let k = l.checks();
    assert!(keep_once(&l.shared(), Some(7)));
    assert_eq!(l.checks(), k + 1);
    let w = c.ok("pages.wait", json!({ "since": { "boot": ix["boot"], "seq": ix["seq"] }, "timeout_ms": 0 }));
    let named = w["pages"].as_array().unwrap().iter().any(|e| e["inc"] == x && e["gone"] == true);
    assert!(named, "no entry for the changed record: {w}");
    let g = c.ok("pages.gone", json!({ "limit": 64 }));
    assert_eq!(g["gone"][0]["title"], "Renamed behind the owner", "{g}");
}
