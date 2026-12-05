//! A read of a page's content is the checked page, or refused (R2a.1b (2),
//! §1.4; Shady, Revision 3.3 P2-3 and Revision 3.4 P2-1). `pages.get`, the
//! tool's `read` in each of its four forms, and a grant's look are one
//! read, held to the fingerprint of what the check last read. A read it
//! refuses for a live page writes nothing and counts nothing, and makes a
//! check owed; that check counts the page, at the same `rev` and the same
//! `sgen` too. A list reads no file.

use super::paths::{at, names_gone, since};
use super::*;

/// The tool's `read`, in its four forms.
fn four(id: &str) -> [Value; 4] {
    [
        json!({ "page": id, "read": true }),
        json!({ "page": id, "read": "sources" }),
        json!({ "page": id, "read": ["left"] }),
        json!({ "page": id, "read": { "block": "left", "after": "1" } }),
    ]
}

/// What changed behind the owner, after a check and with no write between.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Behind {
    /// `page.json` replaced by another page's record.
    OtherPage,
    /// `ident.json` and `page.json` both replaced by another page's.
    OtherBoth,
    /// `saved.json` replaced by another incarnation's.
    OtherSaved,
    /// In `page.json`, one block's text, at the same `rev` and counts.
    Text,
    /// In `page.json`, one button's payload.
    Payload,
    /// In `page.json`, one source's path.
    Path,
    /// In `saved.json`, one value, at the same `sgen`.
    Value,
}

const ALL: [Behind; 7] =
    [Behind::OtherPage, Behind::OtherBoth, Behind::OtherSaved, Behind::Text, Behind::Payload, Behind::Path, Behind::Value];

impl Behind {
    /// The page's own content: its row stays equal field for field.
    fn own(self) -> bool {
        matches!(self, Behind::Text | Behind::Payload | Behind::Path | Behind::Value)
    }
}

/// A JSON record of `p`, changed by `f`, written back over it.
pub(super) fn edit(p: &Path, f: impl FnOnce(&mut Value)) {
    let mut v: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    f(&mut v);
    std::fs::write(p, serde_json::to_vec(&v).unwrap()).unwrap();
}

/// The block of `kind` in a page record.
fn block<'a>(v: &'a mut Value, kind: &str) -> &'a mut Value {
    v["blocks"].as_array_mut().unwrap().iter_mut().find(|b| b["kind"] == kind).unwrap()
}

/// Make `what` true of page `a`, from page `b`'s records where it takes
/// another's. What is now on disk, and nowhere else: a string no answer
/// may hold.
fn change(l: &L, what: Behind, b_inc: &str) -> String {
    let (a, b) = (l.dir("a"), l.dir("b"));
    let copy = |name: &str| std::fs::copy(b.join(name), a.join(name)).map(|_| ()).unwrap();
    match what {
        Behind::OtherPage => {
            copy("page.json");
            b_inc.to_string()
        }
        Behind::OtherBoth => {
            copy("ident.json");
            copy("page.json");
            b_inc.to_string()
        }
        Behind::OtherSaved => {
            copy("saved.json");
            b_inc.to_string()
        }
        Behind::Text => {
            edit(&a.join("page.json"), |v| block(v, "markdown")["body"]["text"] = json!("written behind the owner"));
            "written behind the owner".into()
        }
        Behind::Payload => {
            edit(&a.join("page.json"), |v| block(v, "actions")["body"]["buttons"][0]["do"]["tell"] = json!("Do another thing entirely."));
            "Do another thing entirely.".into()
        }
        Behind::Path => {
            edit(&a.join("page.json"), |v| v["sources"]["checks"]["path"] = json!("data/elsewhere.json"));
            "data/elsewhere.json".into()
        }
        Behind::Value => {
            edit(&a.join("saved.json"), |v| v["forms"]["f"]["values"]["note"] = json!("kept behind the owner"));
            "kept behind the owner".into()
        }
    }
}

/// A store with `a` and `b` made as pr-150, each with kept values, and
/// `c`, a page the tool made: their incarnations, and `a`'s `checks`
/// source's `def` as the check took it.
fn three(l: &mut L) -> (String, String, String, String) {
    let a = l.rich("a");
    let b = l.rich("b");
    l.make("c");
    let c = l.inc("c");
    let def = l
        .pages
        .as_ref()
        .unwrap()
        .with_store(|s| {
            let p = s.read_page(&PageId::parse("a").unwrap()).unwrap().unwrap();
            p.sources["checks"].source.def("checks").to_string()
        })
        .unwrap();
    (a, b, c, def)
}

/// How the check after the refusals runs.
#[derive(Clone, Copy, Debug)]
enum By {
    /// One write to another page, through the tool: its admission's check.
    Write,
    /// The keeper's next tick, which the refused read made owed.
    Tick,
}

/// For each of the row's seven, apart, after a check and with no write
/// between: `pages.get` is `unavailable`, the tool's `read` is refused in
/// all four forms, and a grant on the page is answered `gone`. No byte of
/// what is now on disk is in any answer. `pages.index` answers the row it
/// had, `chat` too, and opens no file and hashes nothing. Every file is as
/// the test left it, by bytes and by stat, with nothing set aside. Then the
/// check, by a write to another page and, apart, by the keeper's tick: it
/// does what §1.4's table says, the feed names the page (for the page's
/// own four, at the same `rev` and `sgen`, with the row still equal), and
/// the read then answers what is there.
fn refused_then_checked(what: Behind, by: By) {
    {
        {
            let case = format!("{what:?}, the check by {by:?}");
            let f = Stuck::default();
            let mut l = served_with(LIMITS, Some(f.hook()));
            let mut c = l.conn();
            let (a, b, c_inc, def) = three(&mut l);
            let (boot, seq) = at(&mut c);
            let row = c.row("a");
            assert_eq!(row["state"], "live", "{case}");
            assert!(row["chat"].is_object(), "{case}: pr-150's row has its chat: {row}");
            let disk = change(&l, what, &b);
            let left = files(&l.dir("a"));
            let k = l.checks();
            // The reads, each refused, with nothing of what is on disk.
            let e = c.err("pages.get", json!({ "inc": a }));
            assert_eq!(code(&e), "unavailable", "{case}: {e}");
            assert!(!e.to_string().contains(&disk), "{case}: {e}");
            for input in four("a") {
                let r = l.call(input.clone());
                let m = r.as_ref().err().unwrap_or_else(|| panic!("{case}: {input} answered {r:?}"));
                assert!(
                    m.starts_with("cards_page: a's files aren't the page they were when last checked; nothing was read."),
                    "{case}: {input}: {m}"
                );
                assert!(!m.contains(&disk), "{case}: {m}");
            }
            let w = c.ok("pages.watch", json!({ "grants": [{ "inc": a, "source": "checks", "def": def, "tgt": "/t" }] }));
            assert_eq!(w["leases"][0]["why"], "gone", "{case}: {w}");
            assert!(!w.to_string().contains(&disk), "{case}: {w}");
            // The list: the row it had, read from no file, with no hash.
            f.steps();
            let h = l.hashes();
            assert_eq!(c.row("a"), row, "{case}: the index answered other than the row it had");
            let (read, listed) = opened(&f.steps());
            assert!(read.is_empty() && listed.is_empty(), "{case}: the index read {read:?} and listed {listed:?}");
            assert_eq!(l.hashes(), h, "{case}: the index hashed");
            // Nothing written, set aside or run.
            assert_eq!(files(&l.dir("a")), left, "{case}: a read changed the folder");
            assert_eq!(l.checks(), k, "{case}: a read ran the check");
            assert!(since(&mut c, &boot, seq).is_empty(), "{case}: a read was counted");
            // The check.
            match by {
                By::Write => {
                    let v = base(&l.call(json!({ "page": "c", "read": true })).unwrap());
                    l.call(json!({ "page": "c", "base": v, "title": "C2" })).unwrap();
                }
                By::Tick => {
                    l.tick();
                    assert_eq!(l.checks(), k + 1, "{case}: the refused read made no check owed");
                }
            }
            let entries = since(&mut c, &boot, seq);
            assert!(entries.iter().any(|e| e["id"] == "a"), "{case}: the feed doesn't name a: {entries:?}");
            let now = c.row("a");
            let dir = l.dir("a");
            let aside = |name: &str| std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with(name));
            match what {
                _ if what.own() => {
                    assert_eq!(now, row, "{case}: the row isn't equal field for field");
                    let e = entries.iter().find(|e| e["id"] == "a").unwrap();
                    assert_eq!((&e["inc"], &e["rev"]), (&row["inc"], &row["rev"]), "{case}: {e}");
                    let got = c.ok("pages.get", json!({ "inc": a }));
                    assert!(got.to_string().contains(&disk), "{case}: the read doesn't answer the new content: {got}");
                    assert!(l.call(json!({ "page": "a", "read": true })).is_ok(), "{case}");
                }
                Behind::OtherPage => {
                    assert_eq!((&now["state"], &now["inc"]), (&json!("damaged"), &json!(a)), "{case}: {now}");
                    assert!(aside("page.json.bad."), "{case}: the bad page record isn't kept beside it");
                    assert_eq!(code(&c.err("pages.get", json!({ "inc": a }))), "unavailable", "{case}");
                }
                Behind::OtherBoth => {
                    assert_eq!(now["state"], "damaged", "{case}: {now}");
                    assert!(now["inc"].is_string() && now["inc"] != a && now["inc"] != b, "{case}: an incarnation of its own: {now}");
                    assert!(names_gone(&entries, &a), "{case}: the incarnation the row had isn't gone: {entries:?}");
                    assert_eq!(code(&c.err("pages.get", json!({ "inc": a }))), "not_found", "{case}");
                    let got = c.ok("pages.get", json!({ "inc": b }));
                    assert_eq!(got["ident"]["id"], "b", "{case}: b isn't b: {got}");
                }
                Behind::OtherSaved => {
                    assert_eq!((&now["state"], &now["sgen"]), (&json!("live"), &json!(0)), "{case}: {now}");
                    assert!(aside("saved.json.bad."), "{case}: the other's kept values aren't set aside");
                    let got = c.ok("pages.get", json!({ "inc": a }));
                    assert_eq!(got["saved"], Value::Null, "{case}: {got}");
                }
                _ => unreachable!(),
            }
            let _ = c_inc;
        }
    }
}

macro_rules! cases {
    ($($name:ident: $what:ident, $by:ident;)*) => {
        $(
            #[test]
            fn $name() {
                refused_then_checked(Behind::$what, By::$by);
            }
        )*
    };
}

cases! {
    another_pages_record_then_a_write: OtherPage, Write;
    another_pages_record_then_the_tick: OtherPage, Tick;
    another_pages_two_records_then_a_write: OtherBoth, Write;
    another_pages_two_records_then_the_tick: OtherBoth, Tick;
    another_incarnations_kept_values_then_a_write: OtherSaved, Write;
    another_incarnations_kept_values_then_the_tick: OtherSaved, Tick;
    a_blocks_text_then_a_write: Text, Write;
    a_blocks_text_then_the_tick: Text, Tick;
    a_buttons_payload_then_a_write: Payload, Write;
    a_buttons_payload_then_the_tick: Payload, Tick;
    a_sources_path_then_a_write: Path, Write;
    a_sources_path_then_the_tick: Path, Tick;
    a_kept_value_then_a_write: Value, Write;
    a_kept_value_then_the_tick: Value, Tick;
}

/// Every case, so none is left out of the macro's list.
#[test]
fn the_seven_are_each_a_case() {
    assert_eq!(ALL.len(), 7);
}

/// A read of an unchanged page lists no folder, opens its three records
/// and hashes them once, counted: `pages.get`, the tool's `read` and a
/// grant's look alike. A list opens none and hashes nothing.
#[test]
fn a_read_opens_three_files_and_hashes_once() {
    let f = Stuck::default();
    let mut l = served_with(LIMITS, Some(f.hook()));
    let mut c = l.conn();
    let (a, _, _, def) = three(&mut l);
    let dir = l.dir("a");
    let three = vec![dir.join("ident.json"), dir.join("page.json"), dir.join("saved.json")];
    let grant = json!({ "grants": [{ "inc": a, "source": "checks", "def": def, "tgt": "/t" }] });
    type Read<'a> = Box<dyn FnMut(&mut L, &mut Client) + 'a>;
    let mut reads: Vec<(&str, Read)> = vec![
        ("pages.get", Box::new(|_: &mut L, c: &mut Client| drop(c.ok("pages.get", json!({ "inc": a.clone() }))))),
        ("the tool's read", Box::new(|l: &mut L, _: &mut Client| drop(l.call(json!({ "page": "a", "read": true })).unwrap()))),
        (
            "a grant's look",
            Box::new(|_: &mut L, c: &mut Client| assert_eq!(c.ok("pages.watch", grant.clone())["leases"][0]["why"], "unsupported")),
        ),
    ];
    for (what, read) in reads.iter_mut() {
        f.steps();
        let h = l.hashes();
        read(&mut l, &mut c);
        let (opened_, listed) = opened(&f.steps());
        assert_eq!(opened_, three, "{what}");
        assert!(listed.is_empty(), "{what} listed {listed:?}");
        assert_eq!(l.hashes(), h + 1, "{what} hashed other than once");
    }
    f.steps();
    let h = l.hashes();
    c.ok("pages.index", Value::Null);
    l.call(json!({ "list": true })).unwrap();
    let (opened_, listed) = opened(&f.steps());
    assert!(opened_.is_empty() && listed.is_empty(), "a list read {opened_:?} and listed {listed:?}");
    assert_eq!(l.hashes(), h, "a list hashed");
}

/// A file written again with the same bytes, with no read refused before
/// it, is no entry: the check reads it again (its stat moved), and finds
/// what it had.
#[test]
fn the_same_bytes_again_are_no_entry() {
    let mut l = served();
    let mut c = l.conn();
    three(&mut l);
    let (boot, seq) = at(&mut c);
    for name in ["ident.json", "page.json", "saved.json"] {
        let p = l.dir("a").join(name);
        std::fs::write(&p, std::fs::read(&p).unwrap()).unwrap();
    }
    let v = base(&l.call(json!({ "page": "c", "read": true })).unwrap());
    l.call(json!({ "page": "c", "base": v, "title": "C2" })).unwrap();
    let entries = since(&mut c, &boot, seq);
    assert!(entries.iter().all(|e| e["id"] == "c"), "{entries:?}");
}

/// Two contents of one size, with the stat the store reads made the same
/// by the test: the check passes the folder by, so the read is refused
/// once; the refusal forgets the stat, and the next check reads the folder
/// whatever its stat says, and counts it. The read then answers it.
#[test]
fn a_change_stats_cant_show_is_refused_once_then_counted() {
    let mut l = served();
    let mut c = l.conn();
    let (a, ..) = three(&mut l);
    let p = l.dir("a").join("page.json");
    let before = std::fs::read(&p).unwrap();
    let m = std::fs::metadata(&p).unwrap();
    let stat = (m.size(), m.ctime(), m.ctime_nsec(), m.ino());
    // The same length: each letter of the block's text an `x`.
    let mut v: Value = serde_json::from_slice(&before).unwrap();
    let text = block(&mut v, "markdown")["body"]["text"].as_str().unwrap().to_string();
    let other: String = text.chars().map(|ch| if ch.is_ascii_alphabetic() { 'x' } else { ch }).collect();
    block(&mut v, "markdown")["body"]["text"] = json!(other);
    let after = serde_json::to_vec(&v).unwrap();
    assert_eq!(after.len(), before.len());
    assert_ne!(after, before);
    std::fs::write(&p, &after).unwrap();
    l.store(|s| s.stat_as(p.clone(), stat));
    let (boot, seq) = at(&mut c);
    // A check meanwhile passes it by: the stat is the one it holds.
    let v = base(&l.call(json!({ "page": "c", "read": true })).unwrap());
    l.call(json!({ "page": "c", "base": v, "title": "C2" })).unwrap();
    assert!(since(&mut c, &boot, seq).iter().all(|e| e["id"] != "a"));
    assert_eq!(code(&c.err("pages.get", json!({ "inc": a }))), "unavailable", "the read answered bytes no check took");
    l.tick();
    let entries = since(&mut c, &boot, seq);
    assert_eq!(entries.iter().filter(|e| e["id"] == "a").count(), 1, "{entries:?}");
    let mut page = c.ok("pages.get", json!({ "inc": a }))["page"].clone();
    assert_eq!(block(&mut page, "markdown")["body"]["text"], json!(other));
}

/// A commit whose read back is made to fail: the write answers `ok`; a
/// read of that page is refused in words that say it is stored, and every
/// other page reads; with the fault gone the keeper's next tick takes it,
/// and the feed counts that change once.
#[test]
fn a_commit_not_read_back_is_refused_as_stored_until_a_check() {
    let f = Stuck::default();
    let mut l = served_with(LIMITS, Some(f.hook()));
    let mut c = l.conn();
    let v = l.make("a");
    l.make("b");
    let (a, b) = (l.inc("a"), l.inc("b"));
    let (boot, seq) = at(&mut c);
    f.once(Step::Read, "/pages/a/ident.json");
    let r = l.call(json!({ "page": "a", "base": v, "title": "A2" }));
    assert!(r.as_ref().is_ok_and(|r| r.contains(" r2 ")), "{r:?}");
    assert_eq!(f.hits(), 1, "the read back didn't fail");
    let e = c.err("pages.get", json!({ "inc": a }));
    assert_eq!(code(&e), "unavailable", "{e}");
    assert!(e["message"].as_str().unwrap().contains("last change is stored"), "{e}");
    let m = l.call(json!({ "page": "a", "read": true })).unwrap_err();
    assert_eq!(m, "cards_page: a's last change is stored. It can't be read until the store's next check passes; try again in a moment");
    assert_eq!(c.ok("pages.get", json!({ "inc": b }))["page"]["id"], "b");
    assert!(l.call(json!({ "page": "b", "read": true })).is_ok());
    assert!(since(&mut c, &boot, seq).iter().all(|e| e["id"] != "a"), "counted before it was read back");
    let k = l.checks();
    l.tick();
    assert_eq!(l.checks(), k + 1, "the keeper's tick didn't check");
    let entries = since(&mut c, &boot, seq);
    assert_eq!(entries.iter().filter(|e| e["id"] == "a").count(), 1, "{entries:?}");
    assert_eq!(c.ok("pages.get", json!({ "inc": a }))["page"]["title"], "A2");
    assert_eq!(c.row("a")["rev"], 2);
}

/// An index written before R2a.1b, with no fingerprint and `chat` a flag
/// (`row_of` at `94dd1cc`): no row of it matches, so each folder is read
/// once at the start, and at the start after that none is.
#[test]
fn an_index_without_fingerprints_is_read_again_once() {
    let mut l = served();
    three(&mut l);
    let ix = l.dir("index.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&ix).unwrap()).unwrap();
    for row in v["pages"].as_array_mut().unwrap() {
        let o = row.as_object_mut().unwrap();
        o.remove("fp");
        let chat = o.remove("chat");
        if o.get("state") == Some(&json!("live")) {
            o.insert("chat".into(), json!(chat.is_some_and(|c| c.is_object() || c == true)));
        }
    }
    std::fs::write(&ix, serde_json::to_vec(&v).unwrap()).unwrap();
    let f = Stuck::default();
    l.reopen(Some(f.hook()));
    let (read, _) = opened(&f.steps());
    for id in ["a", "b", "c"] {
        let dir = l.dir(id);
        let mine: Vec<&PathBuf> = read.iter().filter(|p| p.parent() == Some(dir.as_path())).collect();
        // Each of its three records, `saved.json` too where there is none.
        let want: Vec<PathBuf> = ["ident.json", "page.json", "saved.json"].iter().map(|n| dir.join(n)).collect();
        assert_eq!(mine, want.iter().collect::<Vec<_>>(), "{id}: not read once at the start");
    }
    let f = Stuck::default();
    l.reopen(Some(f.hook()));
    let (read, _) = opened(&f.steps());
    assert!(read.is_empty(), "the next start read {read:?}");
}

/// A content change that no read met (§7.2): the check that takes its
/// bytes counts `{id, inc, rev}` for it by its fingerprint alone, with the
/// row equal field for field, at the same `rev` and `sgen`, and no mark to
/// clear (a mutant of R2a.1b's wider pass: with no fingerprint in the feed,
/// only a refused read's mark made that entry).
#[test]
fn a_change_no_read_met_is_an_entry_by_its_fingerprint() {
    for what in [Behind::Text, Behind::Value] {
        let mut l = served_with(LIMITS, None);
        let mut c = l.conn();
        let (a, ..) = three(&mut l);
        let (boot, seq) = at(&mut c);
        let row = c.row("a");
        let disk = change(&l, what, "");
        // Another page's write: its admission's check reads `a` again.
        let k = l.checks();
        l.make("d");
        assert_eq!(l.checks(), k + 1, "{what:?}");
        let entries = since(&mut c, &boot, seq);
        let mine: Vec<&Value> = entries.iter().filter(|e| e["id"] == "a").collect();
        assert_eq!(mine.len(), 1, "{what:?}: {entries:?}");
        assert_eq!((&mine[0]["inc"], &mine[0]["rev"]), (&json!(a), &row["rev"]), "{what:?}");
        assert_eq!(c.row("a"), row, "{what:?}: the row differs");
        assert!(c.ok("pages.get", json!({ "inc": a })).to_string().contains(&disk), "{what:?}");
    }
}

/// A create whose read back is made to fail has no entry until a check
/// reads it: a read of it by its id (the tool) or by its `inc` (the lane)
/// says it is stored, not that there is no such page, and an `inc` that
/// isn't stored is still `not_found`. The next write's check reads it back,
/// and a change whose own read back fails is stored in its turn until the
/// keeper's tick (a mutant of R2a.1b's wider pass: only a change's read
/// back was tested).
#[test]
fn a_create_not_read_back_is_refused_as_stored_until_a_check() {
    let f = Stuck::default();
    let mut l = served_with(LIMITS, Some(f.hook()));
    let mut c = l.conn();
    let v = l.make("a");
    let a = l.inc("a");
    f.once(Step::Read, "/pages/n/ident.json");
    let n = base(&l.call(make("n", "N")).unwrap());
    // A base is `<inc's hex>.<rev>`.
    let n = format!("pg-{}", n.split('.').next().unwrap());
    assert_eq!(f.hits(), 1, "the read back didn't fail");
    assert!(l.pages.as_ref().unwrap().with_store(|s| s.entry(&PageId::parse("n").unwrap()).is_none()).unwrap());
    let stored = "cards_page: n's last change is stored. It can't be read until the store's next check passes; try again in a moment";
    assert_eq!(l.call(json!({ "page": "n", "read": true })).unwrap_err(), stored);
    let e = c.err("pages.get", json!({ "inc": n }));
    assert_eq!(code(&e), "unavailable", "{e}");
    assert!(e["message"].as_str().unwrap().starts_with("page n's last change is stored"), "{e}");
    assert_eq!(code(&c.err("pages.get", json!({ "inc": "pg-000000000000000000000001" }))), "not_found");
    // The next write's check reads n back; that write's own read back fails.
    f.once(Step::Read, "/pages/a/ident.json");
    assert!(l.call(json!({ "page": "a", "base": v, "title": "A2" })).is_ok());
    assert_eq!(f.hits(), 2, "a's read back didn't fail");
    assert_eq!(c.ok("pages.get", json!({ "inc": n }))["page"]["title"], "N");
    assert!(l.call(json!({ "page": "n", "read": true })).is_ok());
    let e = c.err("pages.get", json!({ "inc": a }));
    assert!(e["message"].as_str().unwrap().starts_with("page a's last change is stored"), "{e}");
    let k = l.checks();
    l.tick();
    assert_eq!(l.checks(), k + 1, "the keeper's tick didn't check");
    assert_eq!(c.ok("pages.get", json!({ "inc": a }))["page"]["title"], "A2");
}
