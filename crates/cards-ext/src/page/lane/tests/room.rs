//! A restore needs room (§1.8, §1.10; R2a.1a (1)): with 64 pages in the
//! store it is `full`, before its commit, and it is the last refusal
//! checked. Every folder counts, and a restore left half way is finished
//! before anything else is counted, so there is never a 65th.

use cards_spec::page::PAGES_MAX;
use cards_spec::page::ids::REV_MAX;
use cards_spec::page::record::GoneState;

use super::admission::{snapshot, store_dir};
use super::*;

/// `x` deleted by this chat (so no hold keeps its id), then `n` pages live
/// beside it, `p0` on.
fn deleted_x_and(l: &mut L, _: &mut Client, n: usize) -> String {
    let ver = l.make("x");
    let x = l.inc("x");
    l.call(json!({ "page": "x", "base": ver, "delete": true })).unwrap();
    for i in 0..n {
        l.make(&format!("p{i}"));
    }
    x
}

fn full(e: &Value, what: &str) {
    assert_eq!(code(e), "full", "{what}: {e}");
    assert!(e.get("committed").is_none(), "{what}: {e}");
    assert!(e["message"].as_str().unwrap().contains("64 pages"), "{what}: {e}");
}

fn pages_n(l: &L) -> usize {
    l.pages.as_ref().unwrap().with_store(|s| s.entries().count()).unwrap()
}

/// At 64 pages: `full`, the record still `gone` and the folder still in
/// the trash, byte for byte; sent again, `full` again; the tool's create
/// refused as before. After one delete, the restore goes. `info` says 64.
#[test]
fn at_64_pages_a_restore_is_full_until_one_is_deleted() {
    let mut l = served();
    let mut c = l.conn();
    assert_eq!(c.ok("info", Value::Null)["limits"]["pages_max"], PAGES_MAX);
    let x = deleted_x_and(&mut l, &mut c, PAGES_MAX);
    let before = snapshot(&store_dir(&l));
    for n in 0..2 {
        let k = l.checks();
        full(&c.err("pages.restore", json!({ "inc": x })), &format!("restore {n}"));
        assert_eq!(l.checks(), k + 1, "{n}");
        assert_eq!(l.state_of(&x), Some(GoneState::Gone));
        assert_eq!(snapshot(&store_dir(&l)), before, "{n}: something moved");
    }
    let r = l.call(make("n", "N"));
    assert!(r.as_ref().is_err_and(|m| m.contains("64 pages already")), "{r:?}");
    let p0 = l.inc("p0");
    c.ok("pages.trash", json!({ "inc": p0 }));
    let r = c.ok("pages.restore", json!({ "inc": x }));
    assert_eq!((r["inc"].clone(), r["state"].clone()), (json!(x), json!("live")), "{r}");
    assert_eq!(pages_n(&l), PAGES_MAX);
}

/// A restore from 63 to 64 that went through, sent again, answers its row:
/// it is in the state asked for, and `full` is never its answer.
#[test]
fn a_restore_to_64_sent_again_answers_its_row() {
    let mut l = served();
    let mut c = l.conn();
    let x = deleted_x_and(&mut l, &mut c, PAGES_MAX - 1);
    let r = c.ok("pages.restore", json!({ "inc": x }));
    assert_eq!(pages_n(&l), PAGES_MAX);
    assert_eq!(c.ok("pages.restore", json!({ "inc": x })), r);
}

/// Damaged and unsupported folders count toward the 64: they hold their
/// ids.
#[test]
fn damaged_and_unsupported_folders_count() {
    let mut l = served();
    let mut c = l.conn();
    let x = deleted_x_and(&mut l, &mut c, PAGES_MAX);
    let p1 = l.inc("p1");
    std::fs::write(store_dir(&l).join("p0/page.json"), b"{ not a record").unwrap();
    std::fs::write(store_dir(&l).join("p1/saved.json"), json!({ "format": 2, "id": "p1", "inc": p1 }).to_string()).unwrap();
    full(&c.err("pages.restore", json!({ "inc": x })), "restore");
    let states = l
        .pages
        .as_ref()
        .unwrap()
        .with_store(|s| s.entries().filter(|e| e.state != crate::page::store::State::Live).map(|e| e.state.clone()).collect::<Vec<_>>())
        .unwrap();
    assert_eq!(states, vec![crate::page::store::State::Damaged, crate::page::store::State::Unsupported(2)]);
    assert_eq!(pages_n(&l), PAGES_MAX);
}

/// The refusals that are about the page answer before `full`: its id
/// taken by a newer page, nothing of it left in the trash, its last
/// revision. Each at 64 pages.
#[test]
fn the_pages_own_refusals_come_before_full() {
    for case in ["in use", "no trash", "last revision"] {
        let mut l = served();
        let mut c = l.conn();
        let x = deleted_x_and(&mut l, &mut c, PAGES_MAX - 1);
        let gone = store_dir(&l).join(".gone").join(format!("{x}.json"));
        match case {
            "in use" => {
                // Another page under the id (not a replay of the first's create).
                l.call(make("x", "X again")).unwrap();
            }
            "no trash" => {
                l.make("q");
                std::fs::remove_dir_all(store_dir(&l).join(".trash").join(&x)).unwrap();
            }
            _ => {
                l.make("q");
                let mut r: Value = serde_json::from_slice(&std::fs::read(&gone).unwrap()).unwrap();
                r["rev"] = json!(REV_MAX);
                std::fs::write(&gone, r.to_string()).unwrap();
            }
        }
        assert_eq!(pages_n(&l), PAGES_MAX, "{case}");
        let k = l.checks();
        let e = c.err("pages.restore", json!({ "inc": x }));
        assert_eq!(l.checks(), k + 1, "{case}");
        assert_eq!(code(&e), "not_allowed", "{case}: {e}");
        let want = match case {
            "in use" => "x is in use by a newer page",
            "no trash" => "nothing of page x is left in the trash",
            _ => "the last revision a version can name",
        };
        assert!(e["message"].as_str().unwrap().contains(want), "{case}: {e}");
    }
}

/// A restore left `restoring` at 63 pages (its folder couldn't come back):
/// the check before the next write finishes it before that write counts,
/// so a create then is refused at 64. Never a 65th.
#[test]
fn a_restore_left_half_way_is_finished_before_a_create_is_counted() {
    let f = Stuck::default();
    let mut l = served_with(LIMITS, Some(f.hook()));
    let mut c = l.conn();
    let x = deleted_x_and(&mut l, &mut c, PAGES_MAX - 1);
    f.once(Step::Rename, "/pages/x");
    c.ask("pages.restore", json!({ "inc": x }));
    assert_eq!(f.hits(), 1);
    assert_eq!(l.state_of(&x), Some(GoneState::Restoring));
    assert_eq!(pages_n(&l), PAGES_MAX - 1);
    let k = l.checks();
    let r = l.call(make("n", "N"));
    assert_eq!(l.checks(), k + 1);
    assert!(r.as_ref().is_err_and(|m| m.contains("64 pages already")), "{r:?}");
    assert_eq!(l.state_of(&x), None);
    assert_eq!(pages_n(&l), PAGES_MAX);
    assert!(!store_dir(&l).join("n").exists());
}
