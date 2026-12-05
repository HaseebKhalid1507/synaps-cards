//! Row identity and the index's feed (R2a.1b (1) and (3); §1.4, §7.2;
//! Shady, Revision 3.3 P2-2). An incarnation comes only from a record that
//! names its folder: an unsupported page that no record names has
//! `inc: null`, and a folder that holds another page's identity is
//! recovered with one of its own. The feed holds index rows by `id`, each
//! by every field `pages.index` serves.

use std::os::unix::fs::DirBuilderExt;

use super::paths::{at, since};
use super::*;

/// A folder put there by hand, each record as given.
fn folder(l: &L, id: &str, records: &[(&str, &Value)]) {
    let d = l.dir(id);
    std::fs::DirBuilder::new().mode(0o700).create(&d).unwrap();
    for (name, v) in records {
        std::fs::write(d.join(name), serde_json::to_vec(v).unwrap()).unwrap();
    }
}

/// A folder copied by hand, every file and folder in it.
fn copy_dir(from: &Path, to: &Path) {
    std::fs::DirBuilder::new().mode(0o700).create(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &to.join(e.file_name()));
        } else {
            std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}

/// The check, through the tool: a change to page `w`'s title.
fn write(l: &mut L) {
    let v = base(&l.call(json!({ "page": "w", "read": true })).unwrap());
    let r = l.call(json!({ "page": "w", "base": v, "title": format!("W{}", l.n) }));
    assert!(r.is_ok(), "{r:?}");
}

/// Every row's id, in the order `pages.index` gives them.
fn ids(c: &mut Client) -> Vec<String> {
    c.ok("pages.index", Value::Null)["pages"].as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap().to_string()).collect()
}

/// Two unsupported folders whose records name no incarnation: two rows,
/// each `inc: null`. A third whose id sorts before both is added, then
/// changed, then removed, each found by a check: an entry each time, and
/// every row listed each time. One is replaced by a supported page under
/// its id: the row has that page's `inc`, and an entry. A title changed
/// behind the owner at the same `rev`: an entry. No newer format's record
/// is written to in any of it, byte for byte.
#[test]
fn rows_with_no_incarnation_and_a_feed_by_id() {
    let mut l = served();
    let mut c = l.conn();
    l.make("p");
    l.make("w");
    folder(&l, "u1", &[("page.json", &json!({ "format": 2, "id": "u1", "later": "a newer cards' page" }))]);
    folder(&l, "u2", &[("ident.json", &json!({ "format": 2, "id": "u2" })), ("page.json", &json!({ "format": 2, "id": "u2" }))]);
    let (u1, u2) = (files(&l.dir("u1")), files(&l.dir("u2")));
    let (boot, mut seq) = at(&mut c);
    let after = |c: &mut Client, seq: &mut u64| {
        let e = since(c, &boot, *seq);
        *seq = at(c).1;
        e
    };
    write(&mut l);
    for id in ["u1", "u2"] {
        let row = c.row(id);
        assert_eq!((&row["state"], &row["inc"]), (&json!("unsupported"), &Value::Null), "{row}");
    }
    let e = after(&mut c, &mut seq);
    for id in ["u1", "u2"] {
        assert!(e.iter().any(|e| e["id"] == id && e["inc"].is_null()), "{id}: {e:?}");
    }
    assert_eq!(ids(&mut c), ["p", "u1", "u2", "w"]);
    // A third, before both: added, changed, removed.
    folder(&l, "u0", &[("page.json", &json!({ "format": 3, "id": "u0" }))]);
    let u0 = files(&l.dir("u0"));
    write(&mut l);
    let e = after(&mut c, &mut seq);
    assert!(e.iter().any(|e| e["id"] == "u0" && e["inc"].is_null()), "added: {e:?}");
    assert_eq!(ids(&mut c), ["p", "u0", "u1", "u2", "w"]);
    assert_eq!(c.row("u0")["inc"], Value::Null);
    let x = "pg-0123456789abcdef01234567";
    std::fs::write(l.dir("u0").join("ident.json"), serde_json::to_vec(&json!({ "format": 2, "id": "u0", "inc": x })).unwrap()).unwrap();
    write(&mut l);
    let e = after(&mut c, &mut seq);
    assert!(e.iter().any(|e| e["id"] == "u0" && e["inc"] == x), "changed: {e:?}");
    assert_eq!(ids(&mut c), ["p", "u0", "u1", "u2", "w"]);
    assert_eq!(c.row("u0")["inc"], x);
    assert_eq!(files(&l.dir("u0")).get(&l.dir("u0").join("page.json")), u0.get(&l.dir("u0").join("page.json")));
    std::fs::remove_dir_all(l.dir("u0")).unwrap();
    write(&mut l);
    let e = after(&mut c, &mut seq);
    assert!(e.iter().any(|e| e["id"] == "u0" && e["gone"] == true), "removed: {e:?}");
    assert_eq!(ids(&mut c), ["p", "u1", "u2", "w"]);
    assert_eq!(files(&l.dir("u1")), u1, "a newer cards' record was written to");
    // One replaced by a supported page under its id.
    let mut b = [0u8; 12];
    sys::random(&mut b);
    let (ident, page, _) = rich_records("u1", &l.cwd, Inc::mint(b), WALL0);
    std::fs::remove_file(l.dir("u1").join("page.json")).unwrap();
    std::fs::write(l.dir("u1").join("ident.json"), serde_json::to_vec(&ident).unwrap()).unwrap();
    std::fs::write(l.dir("u1").join("page.json"), page.to_vec()).unwrap();
    write(&mut l);
    let inc = json!(ident.inc);
    let row = c.row("u1");
    assert_eq!((&row["state"], &row["inc"], &row["rev"]), (&json!("live"), &inc, &json!(1)), "{row}");
    let e = after(&mut c, &mut seq);
    assert!(e.iter().any(|e| e["id"] == "u1" && e["inc"] == inc && e["rev"] == 1), "replaced: {e:?}");
    assert_eq!(ids(&mut c), ["p", "u1", "u2", "w"]);
    // A title changed behind the owner, at the same `rev`.
    let rev = c.row("p")["rev"].clone();
    super::checked::edit(&l.dir("p").join("page.json"), |v| v["title"] = json!("Retitled by hand"));
    write(&mut l);
    let row = c.row("p");
    assert_eq!((&row["title"], &row["rev"]), (&json!("Retitled by hand"), &rev), "{row}");
    let e = after(&mut c, &mut seq);
    assert!(e.iter().any(|e| e["id"] == "p" && e["rev"] == rev), "retitled: {e:?}");
    assert_eq!(files(&l.dir("u2")), u2, "a newer cards' record was written to");
}

/// A folder copied by hand to an id that sorts before the original's: a
/// damaged row with an `inc` of its own, and `pages.get` and `pages.trash`
/// by the original's `inc` reach the original.
#[test]
fn a_copied_folder_is_a_damaged_page_of_its_own() {
    let mut l = served();
    let mut c = l.conn();
    let m = l.rich("m");
    l.make("w");
    let (boot, seq) = at(&mut c);
    copy_dir(&l.dir("m"), &l.dir("a"));
    let original = files(&l.dir("m"));
    write(&mut l);
    let row = c.row("a");
    assert_eq!(row["state"], "damaged", "{row}");
    assert!(row["inc"].is_string() && row["inc"] != m, "the copy has the original's incarnation, or none: {row}");
    assert_eq!((&c.row("m")["state"], &c.row("m")["inc"]), (&json!("live"), &json!(m)));
    assert_eq!(files(&l.dir("m")), original, "the original was touched");
    let e = since(&mut c, &boot, seq);
    assert!(e.iter().any(|e| e["id"] == "a" && e["inc"] == row["inc"]), "{e:?}");
    assert!(!e.iter().any(|e| e["id"] == "a" && e["inc"] == m), "the copy was counted under the original's inc: {e:?}");
    let got = c.ok("pages.get", json!({ "inc": m }));
    assert_eq!((&got["ident"]["id"], &got["page"]["id"]), (&json!("m"), &json!("m")), "{got}");
    c.ok("pages.trash", json!({ "inc": m }));
    assert!(!l.dir("m").exists(), "the original wasn't moved");
    assert!(l.dir("a").exists(), "the copy was moved for the original");
    let gone = c.ok("pages.gone", json!({ "limit": 64 }));
    assert_eq!((&gone["gone"][0]["id"], &gone["gone"][0]["inc"]), (&json!("m"), &json!(m)), "{gone}");
    assert_eq!(c.row("a")["inc"], row["inc"]);
}
