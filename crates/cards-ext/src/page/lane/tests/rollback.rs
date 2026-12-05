//! No lower revision in one owner's life (R2a.1b (4); §1.4; Shady,
//! Revision 3.4 P3-1), and the three pins of Shady's Revision 3.6 ruling:
//! a page damaged so is read again by a new owner, never trusted from the
//! index by its stats; the owner's mark outlives the entry through a
//! delete and a restore; and a commit raises it though its read back
//! failed.

use super::paths::{at, since};
use super::*;

/// The page record's bytes now.
fn bytes(l: &L, id: &str) -> Vec<u8> {
    std::fs::read(l.dir(id).join("page.json")).unwrap()
}

/// `a` made and changed to r7 through the tool: its incarnation, the bytes
/// of its page record at r4 and at r7, and its base at r7.
fn to_r7(l: &mut L) -> (String, Vec<u8>, Vec<u8>, String) {
    let mut v = l.make("a");
    let mut r4 = Vec::new();
    for n in 2..=7 {
        v = base(&l.call(json!({ "page": "a", "base": v, "title": format!("A{n}") })).unwrap());
        if n == 4 {
            r4 = bytes(l, "a");
        }
    }
    (l.inc("a"), r4, bytes(l, "a"), v)
}

/// §1.4's words for it, the tool's.
fn words(id: &str, was: u32, mark: u32) -> String {
    format!(
        "cards_page: {id}'s file was replaced by an earlier revision (r{was}, after r{mark}). It isn't used while this cards runs, \
         and nothing was changed in it. Tell the user: they can delete the page, or restart synaps to take it as r{was}"
    )
}

/// `a` at r7, `b` beside it; then `a`'s page record replaced by its own r4,
/// and a check: when `read_first`, the read refused and the keeper's check
/// that the refusal made owed; else a write to `b`.
struct Behind {
    l: L,
    c: Client,
    a: String,
    r7: Vec<u8>,
    v7: String,
    boot: Value,
    seq: u64,
    left: BTreeMap<PathBuf, Option<(Vec<u8>, FileStat)>>,
}

fn behind(read_first: bool) -> Behind {
    let mut l = served();
    let mut c = l.conn();
    let (a, r4, r7, v7) = to_r7(&mut l);
    l.make("b");
    let (boot, seq) = at(&mut c);
    std::fs::write(l.dir("a").join("page.json"), &r4).unwrap();
    let left = files(&l.dir("a"));
    let k = l.checks();
    if read_first {
        assert_eq!(code(&c.err("pages.get", json!({ "inc": a }))), "unavailable", "the earlier revision was read");
        l.tick();
    } else {
        let v = base(&l.call(json!({ "page": "b", "read": true })).unwrap());
        l.call(json!({ "page": "b", "base": v, "title": "B1" })).unwrap();
    }
    assert_eq!(l.checks(), k + 1, "no check ran");
    Behind { l, c, a, r7, v7, boot, seq, left }
}

/// The page record replaced by its own earlier revision. The read is
/// refused; after the check the row is `damaged` with the same `inc`, never
/// `live` at the lower `rev`, and an entry names it. `pages.get` is
/// `unavailable`, and every call of the tool on it is refused in §1.4's
/// words. The file is as the test left it, by bytes and by stat, with
/// nothing set aside. A second check changes nothing and counts nothing. A
/// desk's new connection reads the same row under the same `boot`.
#[test]
fn an_earlier_revision_is_damaged_to_this_owner() {
    let Behind { mut l, mut c, a, v7, boot, seq, left, .. } = behind(true);
    let row = c.row("a");
    assert_eq!((&row["state"], &row["inc"], &row["rev"]), (&json!("damaged"), &json!(a), &Value::Null), "{row}");
    let e = since(&mut c, &boot, seq);
    assert!(e.iter().any(|e| e["id"] == "a" && e["inc"] == a), "{e:?}");
    let e = c.err("pages.get", json!({ "inc": a }));
    assert_eq!(code(&e), "unavailable", "{e}");
    let v4 = v7.replace(".7", ".4");
    let calls = [
        json!({ "page": "a", "read": true }),
        json!({ "page": "a", "read": "sources" }),
        json!({ "page": "a", "read": ["m"] }),
        json!({ "page": "a", "read": { "block": "m", "after": "1" } }),
        json!({ "page": "a", "base": v7, "title": "A8" }),
        json!({ "page": "a", "base": v4, "title": "A5" }),
        json!({ "page": "a", "base": v7, "delete": true }),
        make("a", "again"),
    ];
    for input in calls {
        let r = l.call(input.clone());
        assert_eq!(r, Err(words("a", 4, 7)), "{input}");
    }
    assert_eq!(files(&l.dir("a")), left, "the file wasn't left as it was");
    let (boot2, seq2) = at(&mut c);
    let k = l.checks();
    let v = base(&l.call(json!({ "page": "b", "read": true })).unwrap());
    l.call(json!({ "page": "b", "base": v, "title": "B2" })).unwrap();
    assert_eq!(l.checks(), k + 1);
    assert!(since(&mut c, &boot2, seq2).iter().all(|e| e["id"] != "a"), "a second check counted it");
    assert_eq!(c.row("a"), row);
    assert_eq!(files(&l.dir("a")), left);
    let mut c2 = l.conn();
    assert_eq!(c2.row("a"), row);
    assert_eq!(c2.ok("pages.index", Value::Null)["boot"], boot);
}

/// The later record put back: the next check takes it, live at its `rev`,
/// and counts it.
#[test]
fn the_later_record_put_back_is_taken() {
    let Behind { mut l, mut c, a, r7, .. } = behind(false);
    let (boot, seq) = at(&mut c);
    std::fs::write(l.dir("a").join("page.json"), &r7).unwrap();
    let v = base(&l.call(json!({ "page": "b", "read": true })).unwrap());
    l.call(json!({ "page": "b", "base": v, "title": "B2" })).unwrap();
    let row = c.row("a");
    assert_eq!((&row["state"], &row["rev"]), (&json!("live"), &json!(7)), "{row}");
    assert!(since(&mut c, &boot, seq).iter().any(|e| e["id"] == "a" && e["inc"] == a && e["rev"] == 7));
}

/// The user's delete, then a restore under the same owner (Shady's pin 2):
/// the delete takes its entry away, and the mark stays with the
/// incarnation, so the restored page is damaged as before.
#[test]
fn deleted_and_restored_it_is_damaged_as_before() {
    let Behind { mut l, mut c, a, left, .. } = behind(false);
    c.ok("pages.trash", json!({ "inc": a }));
    assert!(c.ok("pages.index", Value::Null)["pages"].as_array().unwrap().iter().all(|r| r["id"] != "a"), "the entry outlived the delete");
    assert_eq!(c.ok("pages.gone", json!({ "limit": 64 }))["gone"][0]["inc"], a);
    c.ok("pages.restore", json!({ "inc": a }));
    let row = c.row("a");
    assert_eq!((&row["state"], &row["inc"]), (&json!("damaged"), &json!(a)), "{row}");
    assert_eq!(std::fs::read(l.dir("a").join("page.json")).unwrap(), left[&l.dir("a").join("page.json")].as_ref().unwrap().0);
    assert_eq!(l.call(json!({ "page": "a", "read": true })), Err(words("a", 4, 7)));
}

/// A page deleted at r7, its record replaced by its r4 in the trash, then
/// restored under the same owner (Shady's pin 2, through the entry's
/// removal): damaged, never live at r4.
#[test]
fn restored_at_an_earlier_revision_it_is_damaged() {
    let mut l = served();
    let mut c = l.conn();
    let (a, r4, ..) = to_r7(&mut l);
    c.ok("pages.trash", json!({ "inc": a }));
    let trashed = l.tmp.0.join(".synaps-cli/pages/.trash").join(&a).join("page.json");
    std::fs::write(&trashed, &r4).unwrap();
    c.ok("pages.restore", json!({ "inc": a }));
    let row = c.row("a");
    assert_eq!((&row["state"], &row["inc"]), (&json!("damaged"), &json!(a)), "{row}");
    assert_eq!(bytes(&l, "a"), r4, "the earlier record was written to");
    assert_eq!(l.call(json!({ "page": "a", "read": true })), Err(words("a", 4, 7)));
}

/// A new owner (Shady's pin 1): the index was written while this owner
/// held the page damaged, and the file is as it was, so its stats match.
/// The new owner reads it again all the same, and takes it: live at r4,
/// under a new `boot`.
#[test]
fn a_new_owner_takes_it_as_it_is() {
    let Behind { mut l, mut c, a, boot, left, .. } = behind(false);
    let ix: Value = serde_json::from_slice(&std::fs::read(l.dir("index.json")).unwrap()).unwrap();
    let row = ix["pages"].as_array().unwrap().iter().find(|r| r["id"] == "a").cloned().unwrap();
    assert_eq!(row["state"], "damaged", "the index wasn't written while it was damaged: {row}");
    assert_eq!(files(&l.dir("a")), left);
    drop(c);
    l.reopen(None);
    c = l.conn();
    let now = c.ok("pages.index", Value::Null);
    assert_ne!(now["boot"], boot, "the same boot");
    let row = c.row("a");
    assert_eq!((&row["state"], &row["inc"], &row["rev"]), (&json!("live"), &json!(a), &json!(4)), "{row}");
    assert_eq!(c.ok("pages.get", json!({ "inc": a }))["page"]["rev"], 4);
}

/// A committed revision raises the mark though its read back failed
/// (Shady's pin 3): the entry is still r1, the record r2. Its r1 put back
/// by hand isn't taken by the owner's next check.
#[test]
fn a_commit_not_read_back_raises_the_mark() {
    let f = Stuck::default();
    let mut l = served_with(LIMITS, Some(f.hook()));
    let mut c = l.conn();
    let v = l.make("a");
    let r1 = bytes(&l, "a");
    f.once(Step::Read, "/pages/a/ident.json");
    let r = l.call(json!({ "page": "a", "base": v, "title": "A2" }));
    assert!(r.as_ref().is_ok_and(|r| r.contains(" r2 ")), "{r:?}");
    assert_eq!(f.hits(), 1, "the read back didn't fail");
    std::fs::write(l.dir("a").join("page.json"), &r1).unwrap();
    l.tick();
    let row = c.row("a");
    assert_eq!(row["state"], "damaged", "r1 was taken after r2's commit: {row}");
    assert_eq!(l.call(json!({ "page": "a", "read": true })), Err(words("a", 1, 2)));
}

/// The owner's marks are for the incarnations the store holds, as a page
/// or as a deletion record (§1.4): one outlives its entry as long as its
/// record (pin 2) or its marker stands, and goes once nothing names it. So
/// they are never more than the store's own rows, however many pages come
/// and go in one owner's life.
#[test]
fn a_mark_lasts_while_the_store_holds_its_incarnation() {
    use cards_spec::page::REPLAY_HORIZON_MS;
    let mut l = served();
    let mut c = l.conn();
    let marks = |l: &L| l.pages.as_ref().unwrap().with_store(|s| s.marks()).unwrap();
    // A check that passes, now: the keeper's tick runs one only when due.
    let check = |l: &L| l.pages.as_ref().unwrap().with_store(|s| s.check().map(|_| ())).unwrap().unwrap();
    l.make("keep");
    for i in 0..3 {
        let id = format!("p{i}");
        l.make(&id);
        let inc = l.inc(&id);
        c.ok("pages.trash", json!({ "inc": inc }));
        check(&l);
        assert_eq!(marks(&l), 2 + i, "{i}: a deleted page's mark went with its entry");
        assert_eq!(c.ok("pages.purge", json!({ "inc": inc })), json!({ "removed": true }), "{i}");
        check(&l);
        assert_eq!(marks(&l), 2 + i, "{i}: a marker's incarnation lost its mark");
    }
    // Every marker's horizon ends: nothing names those incarnations now.
    l.clock.pass(REPLAY_HORIZON_MS + 1);
    check(&l);
    assert_eq!(marks(&l), 1);
    assert_eq!(c.row("keep")["state"], "live");
}

/// The page record replaced by its own earlier revision and the identity
/// record lost with it (missing, or unreadable): damaged to this owner as
/// with the identity there. Nothing is written or set aside, the identity
/// record's loss included, and the tool says §1.4's words. The index marks
/// the row, so the next owner reads the folder again and takes it, live at
/// r4, its identity written from the page record's spare copy (pin 1; a
/// mutant of R2a.1b's wider pass dropped the mark in this branch).
#[test]
fn an_earlier_revision_with_its_identity_lost_is_damaged_to_this_owner() {
    for lost in ["missing", "not json"] {
        let mut l = served();
        let mut c = l.conn();
        let (a, r4, _, _) = to_r7(&mut l);
        let v = l.make("b");
        let dir = l.dir("a");
        std::fs::write(dir.join("page.json"), &r4).unwrap();
        match lost {
            "missing" => std::fs::remove_file(dir.join("ident.json")).unwrap(),
            _ => std::fs::write(dir.join("ident.json"), "not json").unwrap(),
        }
        let left = files(&dir);
        l.call(json!({ "page": "b", "base": v, "title": "B1" })).unwrap();
        let row = c.row("a");
        assert_eq!((&row["state"], &row["inc"], &row["rev"]), (&json!("damaged"), &json!(a), &Value::Null), "{lost}: {row}");
        assert_eq!(l.call(json!({ "page": "a", "read": true })), Err(words("a", 4, 7)), "{lost}");
        assert_eq!(files(&dir), left, "{lost}: the folder was touched");
        drop(c);
        l.reopen(None);
        c = l.conn();
        let row = c.row("a");
        assert_eq!((&row["state"], &row["inc"], &row["rev"]), (&json!("live"), &json!(a), &json!(4)), "{lost}: {row}");
        assert_eq!(c.ok("pages.get", json!({ "inc": a }))["page"]["rev"], 4, "{lost}");
    }
}
