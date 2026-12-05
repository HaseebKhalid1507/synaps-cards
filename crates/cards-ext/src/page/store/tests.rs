//! The store's state machine (§1.3, §1.4, §1.10): every write's
//! boundaries, crashed and failed; the check; damaged and newer records;
//! deleting, restoring and removing for good; the places.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use cards_spec::digest::Digest;
use cards_spec::page::call::{Call, Change, Offer, parse_call};
use cards_spec::page::ids::{Conv, Inc, REV_MAX, StoreId};
use cards_spec::page::model::{Actor, Did, Owner, Page, Receipt};
use cards_spec::page::record::{By, CWD_MAX, Created, Gone, GoneState, Ident, Kept as KeptForm, MARKER_MAX_BESIDE_CWD, Saved};
use cards_spec::page::{GONE_MAX, MARKERS_MAX, PageId, REPLAY_HORIZON_MS};
use serde_json::json;

use super::*;
use crate::page::clock::Hand;

pub(crate) static N: AtomicUsize = AtomicUsize::new(0);

/// A folder of its own under the temp dir, removed when dropped.
pub(crate) struct Tmp(pub PathBuf);

impl Tmp {
    pub fn new(name: &str) -> Tmp {
        let n = N.fetch_add(1, Ordering::SeqCst);
        let d = std::env::temp_dir().join(format!("cards-store-{}-{name}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Tmp(std::fs::canonicalize(&d).unwrap())
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

const WALL0: u64 = 1_796_396_534_218;

fn hand() -> Hand {
    Hand::new(10_000, WALL0)
}

fn open(t: &Tmp, h: &Hand) -> Store {
    Store::open(&t.0, None, Arc::new(h.clone()), None).unwrap()
}

fn open_with(t: &Tmp, h: &Hand, hook: Hook) -> Store {
    Store::open(&t.0, None, Arc::new(h.clone()), Some(hook)).unwrap()
}

fn conv(s: &str) -> Conv {
    Conv::parse(s).unwrap()
}

const OFFER: Offer = crate::page::OFFER;

fn change(v: serde_json::Value) -> (Change, Digest) {
    let call = parse_call(&v, &OFFER).unwrap();
    let d = call.digest();
    match call {
        Call::Change(c) => (c, d),
        other => panic!("{other:?}"),
    }
}

fn actor(c: &str, at: u64) -> Actor {
    Actor { conv: conv(c), cwd_given: "/p".into(), at_ms: at, random: [7; 8] }
}

/// A page and its identity, as a create makes them.
fn made(id: &str, title: &str, inc: u8) -> (Ident, Page) {
    let (c, d) =
        change(json!({ "page": id, "title": title, "ops": [{ "op": "put", "id": "m", "kind": "markdown", "body": { "text": "hi" } }] }));
    let owner = Owner { conv: conv("s1"), cwd: "/p".into(), cwd_given: "/p".into() };
    let inc = Inc::mint([inc; 12]);
    let page = Page::create(PageId::parse(id).unwrap(), inc, owner.clone(), &c, d, &actor("s1", WALL0)).unwrap();
    let ident = Ident {
        id: page.id.clone(),
        inc,
        created_ms: WALL0,
        owner,
        created: Created::Kept { digest: d, conv: conv("s1"), at_ms: WALL0 },
        recovered: false,
    };
    (ident, page)
}

fn changed(page: &Page, title: &str) -> Page {
    let (c, d) = change(json!({ "page": page.id.as_str(), "base": page.ver().to_string(), "title": title }));
    page.apply(&c, d, &actor("s1", WALL0 + 1)).unwrap().page
}

fn pid(s: &str) -> PageId {
    PageId::parse(s).unwrap()
}

/// Every file and folder under the store but `.lock`, with its bytes.
fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
            if rel == LOCK {
                continue;
            }
            if p.is_dir() {
                out.insert(format!("{rel}/"), Vec::new());
                stack.push(p);
            } else {
                out.insert(rel, std::fs::read(&p).unwrap());
            }
        }
    }
    out
}

/// What the records say, the index aside: a store's truth, the trash and
/// what it keeps among it (Shady P3-2: a deleted page's payload is part of
/// the state a crash must keep).
fn truth(root: &Path) -> BTreeMap<String, Vec<u8>> {
    // `store.json` aside too: each setup mints its own store id.
    tree(root).into_iter().filter(|(k, _)| k != INDEX && k != STORE).collect()
}

fn temporaries(root: &Path) -> Vec<String> {
    tree(root).into_keys().filter(|k| k.contains(".tmp.") || k.contains(".new.")).collect()
}

/// A hook that crashes, or fails with `errno`, at the `k`th step (from 1).
fn at_step(k: usize, fault: Fault, steps: Arc<Mutex<Vec<(Step, PathBuf)>>>) -> Hook {
    let n = Arc::new(AtomicUsize::new(0));
    Box::new(move |step, path| {
        steps.lock().unwrap().push((step, path.to_path_buf()));
        (n.fetch_add(1, Ordering::SeqCst) + 1 == k).then_some(fault)
    })
}

/// One write of each kind, from a store holding page `a` (and `b` deleted,
/// for the restore), and what it is before and after.
#[derive(Clone, Copy, Debug)]
enum Write {
    Create,
    Change,
    Save,
    Delete,
    Restore,
}

fn setup(t: &Tmp, h: &Hand) -> Inc {
    let mut s = open(t, h);
    let root = t.0.join("pages");
    for (id, title, n) in [("a", "A", 1), ("b", "B", 2)] {
        let (i, p) = made(id, title, n);
        s.create(&i, &p).unwrap();
        // Each page's payload, recognizable: kept values, and a file its
        // scripts wrote.
        s.save(&pid(id), &saved(i.inc, 7)).unwrap();
        std::fs::write(root.join(id).join(DATA).join("note.txt"), note(id)).unwrap();
    }
    s.delete(&pid("b"), By::User, None).unwrap();
    Inc::mint([2; 12])
}

fn note(id: &str) -> Vec<u8> {
    format!("{id}'s own data, written by its scripts\n").into_bytes()
}

/// The payload's invariant, held apart from what the implementation's own
/// whole run gives (Shady P3-2): each seeded page's kept values and data
/// file are in exactly one place, its folder or its trash folder, as they
/// were seeded (a's values, or the `Save` write's).
fn payload_holds(root: &Path, w: Write, k: usize) {
    for (id, n) in [("a", 1u8), ("b", 2)] {
        let inc = Inc::mint([n; 12]);
        let places: Vec<PathBuf> = [root.join(id), root.join(TRASH).join(inc.to_string())]
            .into_iter()
            .filter(|d| {
                std::fs::read(d.join(IDENT))
                    .ok()
                    .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                    .and_then(|v| Ident::parse(&v).ok())
                    .is_some_and(|i| i.inc == inc)
            })
            .collect();
        assert_eq!(places.len(), 1, "{w:?} at {k}: {id}'s incarnation is in {places:?}");
        let d = &places[0];
        assert_eq!(std::fs::read(d.join(DATA).join("note.txt")).ok(), Some(note(id)), "{w:?} at {k}: {id}'s data");
        let kept = std::fs::read(d.join(SAVED)).unwrap();
        let seeded = serde_json::to_vec(&saved(inc, 7)).unwrap();
        let saved_now = serde_json::to_vec(&saved(inc, 8)).unwrap();
        assert!(kept == seeded || (id == "a" && matches!(w, Write::Save) && kept == saved_now), "{w:?} at {k}: {id}'s kept values");
    }
}

fn saved(inc: Inc, n: u32) -> Saved {
    let mut forms = BTreeMap::new();
    forms.insert(
        "f".to_string(),
        KeptForm {
            schema: Digest::parse("0123456789abcdef").unwrap(),
            n,
            values: [("limit".to_string(), json!(format!("{n}")))].into(),
            at_ms: WALL0,
        },
    );
    Saved { inc, sgen: u64::from(n), forms }
}

/// The write, and the warning its result carries (§1.4: a folder's sync
/// that failed after the commit is said).
fn write(s: &mut Store, w: Write, b_inc: Inc) -> Result<Option<String>, StoreError> {
    match w {
        Write::Create => {
            let (i, p) = made("c", "C", 3);
            s.create(&i, &p).map(|c| c.warning)
        }
        Write::Change => {
            let p = s.read_page(&pid("a"))?.unwrap();
            s.write_page(&changed(&p, "A2")).map(|c| c.warning)
        }
        Write::Save => {
            let inc = s.entry(&pid("a")).unwrap().inc.unwrap();
            s.save(&pid("a"), &saved(inc, 8)).map(|c| c.warning)
        }
        Write::Delete => s.delete(&pid("a"), By::Agent, None).map(|d| d.committed.warning),
        Write::Restore => s.restore(&b_inc).map(|c| c.warning),
    }
}

/// §1.4: a crash before and after each rename and each sync, for each
/// write. After it, a restart's check leaves exactly the old state or the
/// new one, no temporary, and an index that the next check doesn't change.
#[test]
fn a_crash_at_every_step_of_every_write_leaves_the_old_state_or_the_new() {
    let mut counted = BTreeMap::new();
    for w in [Write::Create, Write::Change, Write::Save, Write::Delete, Write::Restore] {
        // The two states: before, and after the write runs whole.
        let (before, after) = {
            let t = Tmp::new("whole");
            let h = hand();
            let b = setup(&t, &h);
            let root = t.0.join("pages");
            let before = truth(&root);
            let mut s = open(&t, &h);
            write(&mut s, w, b).unwrap();
            drop(s);
            let _ = open(&t, &h);
            (before, truth(&root))
        };
        assert_ne!(before, after, "{w:?} changed nothing");
        let mut k = 1;
        loop {
            let t = Tmp::new("crash");
            let h = hand();
            let b = setup(&t, &h);
            let root = t.0.join("pages");
            let steps = Arc::new(Mutex::new(Vec::new()));
            let mut s = open(&t, &h);
            s.set_hook(at_step(k, Fault::Crash, steps.clone()));
            let r = write(&mut s, w, b);
            drop(s);
            let at = steps.lock().unwrap().get(k - 1).cloned();
            if r.is_ok() {
                assert!(at.is_none(), "{w:?}: step {k} was reached but didn't crash");
                break;
            }
            assert!(matches!(r, Err(StoreError::Crashed)), "{w:?} at {k}: {r:?}");
            // The restart, and its check.
            let s = open(&t, &h);
            let now = truth(&root);
            assert!(
                now == before || now == after,
                "{w:?}: a crash at step {k} {at:?} left neither state:\n{:#?}",
                diff(&before, &after, &now)
            );
            assert!(temporaries(&root).is_empty(), "{w:?} at {k}: {:?}", temporaries(&root));
            payload_holds(&root, w, k);
            let index = std::fs::read(root.join(INDEX)).unwrap();
            drop(s);
            let mut s = open(&t, &h);
            assert!(!s.check().unwrap(), "{w:?} at {k}: a second check changed something");
            assert_eq!(std::fs::read(root.join(INDEX)).unwrap(), index, "{w:?} at {k}: the index moved");
            k += 1;
        }
        counted.insert(format!("{w:?}"), k - 1);
    }
    println!("a crash at every step: {counted:?} steps");
}

fn diff(before: &BTreeMap<String, Vec<u8>>, after: &BTreeMap<String, Vec<u8>>, now: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let keys: std::collections::BTreeSet<&String> = before.keys().chain(after.keys()).chain(now.keys()).collect();
    keys.into_iter()
        .filter_map(|k| {
            let (b, a, n) = (before.get(k), after.get(k), now.get(k));
            (n != b && n != a).then(|| format!("{k}: before {:?} after {:?} now {:?}", b.map(Vec::len), a.map(Vec::len), n.map(Vec::len)))
        })
        .collect()
}

/// §1.4's table: a failure before the commit is refused and changes
/// nothing; after it the answer is `ok`: a folder's sync that failed says
/// so and is tried again by the next check, and any later step (the index,
/// a deletion record's move) is finished by the next check, which comes to
/// the write's whole result.
#[test]
fn a_failure_before_the_commit_changes_nothing_and_after_it_is_ok() {
    let mut seen = (0, 0, 0);
    for w in [Write::Create, Write::Change, Write::Save, Write::Delete, Write::Restore] {
        let after = {
            let t = Tmp::new("whole");
            let h = hand();
            let b = setup(&t, &h);
            let mut s = open(&t, &h);
            write(&mut s, w, b).unwrap();
            drop(s);
            let _ = open(&t, &h);
            truth(&t.0.join("pages"))
        };
        let mut k = 1;
        loop {
            let t = Tmp::new("eio");
            let h = hand();
            let b = setup(&t, &h);
            let root = t.0.join("pages");
            let before = truth(&root);
            let steps = Arc::new(Mutex::new(Vec::new()));
            let mut s = open(&t, &h);
            s.set_hook(at_step(k, Fault::Errno(5), steps.clone()));
            let r = write(&mut s, w, b);
            let at = steps.lock().unwrap().get(k - 1).cloned();
            let Some((step, path)) = at else {
                assert!(matches!(r, Ok(None)), "{w:?}: {r:?}");
                break;
            };
            match r {
                Err(StoreError::Before { error, .. }) => {
                    assert_eq!(error.raw_os_error(), Some(5));
                    drop(s);
                    let _ = open(&t, &h);
                    let now = truth(&root);
                    assert!(
                        now == before,
                        "{w:?}: a failure at {step:?} (step {k}) changed something: {:#?}",
                        diff(&before, &before, &now)
                    );
                    seen.0 += 1;
                }
                Ok(warning) => {
                    if step == Step::SyncDir {
                        assert!(s.unsynced(), "{w:?} at {k}: {path:?}");
                        let warning = warning.unwrap_or_else(|| panic!("{w:?} at {k}: {path:?}'s sync failed and the result doesn't say"));
                        assert!(warning.starts_with("Stored, but the disk didn't confirm it ("), "{warning}");
                        s.check().unwrap();
                        assert!(!s.unsynced(), "{w:?} at {k}: the next check syncs");
                        seen.1 += 1;
                    } else {
                        seen.2 += 1;
                    }
                    drop(s);
                    let _ = open(&t, &h);
                    payload_holds(&root, w, k);
                    let now = truth(&root);
                    assert!(
                        now == after,
                        "{w:?}: after a failure at {step:?} (step {k}) the check didn't finish: {:#?}",
                        diff(&after, &after, &now)
                    );
                }
                Err(e) => panic!("{w:?} at {k}: {e:?}"),
            }
            k += 1;
        }
    }
    println!("failures: {} before a commit, {} of a folder's sync after it, {} of a later step", seen.0, seen.1, seen.2);
    assert!(seen.0 > 10 && seen.1 > 5 && seen.2 >= 5, "{seen:?}");
}

/// A full disk: refused with the error and the folder, nothing changed.
#[test]
fn a_full_disk_is_refused_and_changes_nothing() {
    let t = Tmp::new("full");
    let h = hand();
    setup(&t, &h);
    let root = t.0.join("pages");
    let before = truth(&root);
    let mut s = open_with(&t, &h, Box::new(|step, _| (step == Step::Write).then_some(Fault::Errno(28))));
    let (i, p) = made("c", "C", 3);
    match s.create(&i, &p) {
        Err(StoreError::Before { error, dir }) => {
            assert_eq!(error.raw_os_error(), Some(28));
            assert!(dir.starts_with(&root), "{dir:?}");
        }
        other => panic!("{other:?}"),
    }
    drop(s);
    let _ = open(&t, &h);
    assert_eq!(truth(&root), before);
}

#[test]
fn the_index_missing_stale_or_corrupt_is_rebuilt_from_the_records() {
    let t = Tmp::new("index");
    let h = hand();
    setup(&t, &h);
    let root = t.0.join("pages");
    let good = std::fs::read(root.join(INDEX)).unwrap();
    let rows = |b: &[u8]| serde_json::from_slice::<serde_json::Value>(b).unwrap()["pages"].clone();
    // Missing.
    std::fs::remove_file(root.join(INDEX)).unwrap();
    drop(open(&t, &h));
    assert_eq!(rows(&std::fs::read(root.join(INDEX)).unwrap()), rows(&good));
    // Corrupt.
    std::fs::write(root.join(INDEX), b"{not json").unwrap();
    drop(open(&t, &h));
    assert_eq!(rows(&std::fs::read(root.join(INDEX)).unwrap()), rows(&good));
    // Stale: a row for a page that isn't there, and none for one that is.
    let mut s = open(&t, &h);
    let (i, p) = made("c", "C", 3);
    s.create(&i, &p).unwrap();
    let with_c = std::fs::read(root.join(INDEX)).unwrap();
    drop(s);
    std::fs::write(root.join(INDEX), &good).unwrap();
    let s = open(&t, &h);
    assert_eq!(s.entry(&pid("c")).map(|e| e.state.clone()), Some(State::Live));
    assert_eq!(rows(&std::fs::read(root.join(INDEX)).unwrap()), rows(&with_c));
    drop(s);
    std::fs::remove_dir_all(root.join("c")).unwrap();
    let s = open(&t, &h);
    assert!(s.entry(&pid("c")).is_none());
    // A row whose stats match a changed record is never trusted over it:
    // the stats are of the record as it was read.
    assert_eq!(rows(&std::fs::read(root.join(INDEX)).unwrap()), rows(&good));
}

/// A page damaged, then the index lost, then a restart: still damaged,
/// the same `inc`, and the user can delete it, which frees the id.
#[test]
fn a_damaged_page_stays_damaged_across_the_index_and_a_restart() {
    let t = Tmp::new("damaged");
    let h = hand();
    setup(&t, &h);
    let root = t.0.join("pages");
    let inc = open(&t, &h).entry(&pid("a")).unwrap().inc.unwrap();
    std::fs::write(root.join("a").join(PAGE), b"{\"format\":1,\"broken\":").unwrap();
    let s = open(&t, &h);
    assert_eq!(s.entry(&pid("a")).unwrap().state, State::Damaged);
    assert_eq!(s.entry(&pid("a")).unwrap().inc, Some(inc));
    let bad: Vec<String> = tree(&root.join("a")).into_keys().filter(|k| k.starts_with("page.json.bad.")).collect();
    assert_eq!(bad.len(), 1, "{bad:?}");
    drop(s);
    std::fs::remove_file(root.join(INDEX)).unwrap();
    let mut s = open(&t, &h);
    let e = s.entry(&pid("a")).unwrap().clone();
    assert_eq!((e.state.clone(), e.inc), (State::Damaged, Some(inc)));
    s.delete(&pid("a"), By::User, None).unwrap();
    let g = s.gone_of(&inc).unwrap();
    assert!(!g.content.as_ref().unwrap().hold, "a damaged page the user deletes holds no id");
    assert!(s.entry(&pid("a")).is_none());
}

/// Both records unreadable: a new identity, marked recovered, with a new
/// `inc`; nothing of the lost incarnation applies.
#[test]
fn both_records_unreadable_make_a_recovered_identity() {
    let t = Tmp::new("bothbad");
    let h = hand();
    setup(&t, &h);
    let root = t.0.join("pages");
    let inc = open(&t, &h).entry(&pid("a")).unwrap().inc.unwrap();
    std::fs::write(root.join("a").join(IDENT), b"nope").unwrap();
    std::fs::write(root.join("a").join(PAGE), b"nope").unwrap();
    let s = open(&t, &h);
    let e = s.entry(&pid("a")).unwrap();
    assert_eq!(e.state, State::Damaged);
    assert_ne!(e.inc, Some(inc));
    let i = e.ident.as_ref().unwrap();
    assert!(i.recovered);
    assert_eq!(i.created, Created::Lost);
    assert_eq!(i.owner.conv.as_str(), "recovered");
}

/// The identity lost, the page record whole: the identity is written again
/// from the page's spare copy, its create receipt lost.
#[test]
fn a_lost_identity_is_rebuilt_from_the_page_record() {
    let t = Tmp::new("identlost");
    let h = hand();
    setup(&t, &h);
    let root = t.0.join("pages");
    let inc = open(&t, &h).entry(&pid("a")).unwrap().inc.unwrap();
    std::fs::remove_file(root.join("a").join(IDENT)).unwrap();
    let s = open(&t, &h);
    let e = s.entry(&pid("a")).unwrap();
    assert_eq!((e.state.clone(), e.inc), (State::Live, Some(inc)));
    assert_eq!(e.ident.as_ref().unwrap().created, Created::Lost);
    assert!(!e.ident.as_ref().unwrap().recovered);
}

/// One owner a store: a second process finds the lock held and writes
/// nothing; it takes the store once the first stops.
#[test]
fn a_second_owner_finds_the_lock_held() {
    let t = Tmp::new("second");
    let h = hand();
    let s = open(&t, &h);
    let root = t.0.join("pages");
    let before = tree(&root);
    match Store::open(&t.0, None, Arc::new(h.clone()), None) {
        Err(OpenError::Busy(pid)) => assert_eq!(pid, Some(std::process::id())),
        Err(other) => panic!("{other:?}"),
        Ok(_) => panic!("two owners"),
    }
    assert_eq!(tree(&root), before);
    drop(s);
    assert!(Store::open(&t.0, None, Arc::new(h), None).is_ok());
}

/// A newer format of each record: the store refuses to open, a page is
/// unsupported and left exactly as it is, a deletion record is left alone.
#[test]
fn a_newer_format_of_each_record_is_left_alone() {
    let h = hand();
    // store.json
    let t = Tmp::new("newer-store");
    drop(open(&t, &h));
    std::fs::write(t.0.join("pages").join(STORE), json!({ "format": 2, "store": "st-x" }).to_string()).unwrap();
    assert!(
        matches!(Store::open(&t.0, None, Arc::new(h.clone()), None), Err(OpenError::NotAStore(m)) if m.contains("newer cards (format 2)"))
    );
    // ident.json, page.json, saved.json
    for name in [IDENT, PAGE, SAVED] {
        let t = Tmp::new("newer-page");
        setup(&t, &h);
        let root = t.0.join("pages");
        let inc = open(&t, &h).entry(&pid("a")).unwrap().inc.unwrap();
        let newer = json!({ "format": 2, "id": "a", "inc": inc, "whatever": [1, 2, 3] }).to_string();
        std::fs::write(root.join("a").join(name), &newer).unwrap();
        let before = tree(&root.join("a"));
        let s = open(&t, &h);
        let e = s.entry(&pid("a")).unwrap();
        assert_eq!((e.state.clone(), e.inc), (State::Unsupported(2), Some(inc)), "{name}");
        assert_eq!(tree(&root.join("a")), before, "{name}: an unsupported page was touched");
    }
    // .gone/<inc>.json
    let t = Tmp::new("newer-gone");
    let b = setup(&t, &h);
    let root = t.0.join("pages");
    let path = root.join(GONE).join(format!("{b}.json"));
    let newer = json!({ "format": 2, "id": "b", "inc": b }).to_string();
    std::fs::write(&path, &newer).unwrap();
    let mut s = open(&t, &h);
    assert!(s.gone_of(&b).is_none());
    s.check().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
}

/// A `pages/` that isn't a store, or isn't private, isn't used.
#[test]
fn a_pages_folder_that_isnt_a_store_or_isnt_private_is_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let h = hand();
    let t = Tmp::new("notastore");
    std::fs::create_dir(t.0.join("pages")).unwrap();
    std::fs::set_permissions(t.0.join("pages"), std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(t.0.join("pages/notes.txt"), b"a profile named pages").unwrap();
    assert!(matches!(Store::open(&t.0, None, Arc::new(h.clone()), None), Err(OpenError::NotAStore(_))));
    assert!(!t.0.join("pages/.lock").exists());
    let t = Tmp::new("wide");
    std::fs::create_dir(t.0.join("pages")).unwrap();
    std::fs::set_permissions(t.0.join("pages"), std::fs::Permissions::from_mode(0o750)).unwrap();
    assert!(matches!(Store::open(&t.0, None, Arc::new(h), None), Err(OpenError::NotPrivate(_))));
    assert!(!t.0.join("pages/.lock").exists());
}

// ── §1.10 ─────────────────────────────────────────────────────────────────

/// Recovery finishes whichever step a deletion record's state says is left.
#[test]
fn recovery_finishes_each_state() {
    let h = hand();
    // `deleting`, the folder still at <id>/: moved.
    let t = Tmp::new("deleting");
    let mut s = open(&t, &h);
    let (i, p) = made("a", "A", 1);
    s.create(&i, &p).unwrap();
    drop(s);
    let into_trash =
        Box::new(|step: Step, p: &Path| (step == Step::Rename && p.to_string_lossy().contains("/.trash/")).then_some(Fault::Crash));
    let mut s = open_with(&t, &h, into_trash);
    assert!(matches!(s.delete(&pid("a"), By::Agent, None), Err(StoreError::Crashed)));
    drop(s);
    assert_eq!(
        Gone::parse(&serde_json::from_slice(&std::fs::read(t.0.join(format!("pages/.gone/{}.json", i.inc))).unwrap()).unwrap())
            .unwrap()
            .state,
        GoneState::Deleting
    );
    assert!(t.0.join("pages/a").is_dir());
    let s = open(&t, &h);
    assert!(s.entry(&pid("a")).is_none());
    assert_eq!(s.gone_of(&i.inc).unwrap().state, GoneState::Gone);
    assert!(t.0.join(format!("pages/.trash/{}", i.inc)).is_dir());
    // `restoring`, the folder in the trash, then back at its rev: step 3.
    drop(s);
    let mut k = 1;
    loop {
        let t2 = Tmp::new("restoring");
        let mut s = open(&t2, &h);
        s.create(&i, &p).unwrap();
        s.delete(&pid("a"), By::User, None).unwrap();
        drop(s);
        let steps = Arc::new(Mutex::new(Vec::new()));
        let mut s = open(&t2, &h);
        s.set_hook(at_step(k, Fault::Crash, steps.clone()));
        let r = s.restore(&i.inc);
        drop(s);
        if r.is_ok() {
            break;
        }
        // Only a crash ends it short (a refusal would never end the loop).
        assert!(matches!(r, Err(StoreError::Crashed)), "a restore at {k}: {r:?}");
        let mut s = open(&t2, &h);
        let gone = s.gone_of(&i.inc).cloned();
        match gone {
            // Before the commit: still deleted.
            Some(g) if g.state == GoneState::Gone => assert!(s.entry(&pid("a")).is_none()),
            Some(g) => panic!("a restore left {:?} after a restart", g.state),
            // After it: restored, one revision on, the record gone.
            None => assert_eq!(s.read_page(&pid("a")).unwrap().unwrap().rev, 2, "a restore crashed at {k}"),
        }
        k += 1;
    }
}

/// Delete A, make the id again as B, delete B: two records, two trash
/// folders, each restorable; a restore needs the id free.
#[test]
fn several_incarnations_of_one_id() {
    let t = Tmp::new("incs");
    let h = hand();
    let mut s = open(&t, &h);
    let (ia, pa) = made("a", "A", 1);
    s.create(&ia, &pa).unwrap();
    s.delete(&pid("a"), By::User, None).unwrap();
    let (ib, pb) = made("a", "B", 2);
    s.create(&ib, &pb).unwrap();
    assert!(matches!(s.restore(&ia.inc), Err(StoreError::Refused(m)) if m == "a is in use by a newer page"));
    s.delete(&pid("a"), By::User, None).unwrap();
    assert_eq!(s.deleted_n(), 2);
    s.restore(&ia.inc).unwrap();
    let back = s.read_page(&pid("a")).unwrap().unwrap();
    assert_eq!((back.inc, back.title.as_str(), back.rev), (ia.inc, "A", 2));
    assert!(matches!(s.restore(&ib.inc), Err(StoreError::Refused(_))));
    assert!(s.gone_of(&ib.inc).is_some());
}

/// An agent's delete at the cap removes for good the oldest agent-deleted
/// page past the horizon, and says which; with none, it is refused. The
/// user's removes the oldest deleted page.
#[test]
fn a_delete_at_the_cap() {
    let t = Tmp::new("cap");
    let h = hand();
    let mut s = open(&t, &h);
    for n in 0..GONE_MAX {
        let (i, p) = made(&format!("p{n}"), "P", 0);
        let i = Ident { inc: Inc::mint(inc_bytes(n)), ..i };
        let p = Page { inc: i.inc, ..p };
        s.create(&i, &p).unwrap();
        h.pass(1);
        s.delete(&p.id, if n == 0 { By::User } else { By::Agent }, None).unwrap();
    }
    let (i, p) = made("z", "Z", 0);
    let i = Ident { inc: Inc::mint(inc_bytes(9999)), ..i };
    let p = Page { inc: i.inc, ..p };
    s.create(&i, &p).unwrap();
    // Every agent-deleted page is inside the horizon: refused.
    match s.delete(&pid("z"), By::Agent, None) {
        Err(StoreError::Refused(m)) => assert!(m.contains("256 deleted pages are kept already"), "{m}"),
        other => panic!("{other:?}"),
    }
    assert!(s.entry(&pid("z")).is_some());
    // Past the horizon: the oldest agent-deleted one (p1, not the user's p0).
    h.pass(REPLAY_HORIZON_MS);
    let d = s.delete(&pid("z"), By::Agent, None).unwrap();
    assert_eq!(d.made_room.as_ref().map(|(id, _)| id.as_str()), Some("p1"));
    assert_eq!(s.deleted_n(), GONE_MAX);
    assert_eq!(s.places(), 0, "past the horizon, no marker");
}

fn inc_bytes(n: usize) -> [u8; 12] {
    let mut b = [0u8; 12];
    b[..8].copy_from_slice(&(n as u64 + 1).to_be_bytes());
    b
}

/// The places (§1.10): at 256 a removal waits and says how long; a crash
/// after `purging` is committed, then a start with every place taken, keeps
/// that record's fence and place, and the count is never 257.
#[test]
fn the_places_are_counted_before_anything_is_removed() {
    let t = Tmp::new("places");
    let h = hand();
    let mut s = open(&t, &h);
    let mut incs = Vec::new();
    for n in 0..MARKERS_MAX + 1 {
        let (i, p) = made(&format!("p{n}"), "P", 0);
        let i = Ident { inc: Inc::mint(inc_bytes(n)), ..i };
        let p = Page { inc: i.inc, ..p };
        s.create(&i, &p).unwrap();
        s.delete(&p.id, By::User, None).unwrap();
        incs.push(i.inc);
        if n < MARKERS_MAX - 1 {
            assert_eq!(s.purge(&i.inc).unwrap(), Purged::Removed { marker: true, warning: None });
        }
    }
    assert_eq!(s.places(), MARKERS_MAX - 1);
    // The 256th: crashed after its `purging` is committed.
    let last = incs[MARKERS_MAX - 1];
    drop(s);
    let crash = Box::new(|step: Step, p: &Path| (step == Step::Remove && p.to_string_lossy().contains(".trash")).then_some(Fault::Crash));
    let mut s = open_with(&t, &h, crash);
    assert!(matches!(s.purge(&last), Err(StoreError::Crashed)));
    drop(s);
    // A restart: every horizon starts again; the record holds its place.
    h.reboot(5);
    let mut s = open(&t, &h);
    assert_eq!(s.gone_of(&last).unwrap().state, GoneState::Purged, "recovery made it a marker");
    assert_eq!(s.places(), MARKERS_MAX);
    // The 257th waits, and says how long, on the horizon's clock.
    let waits = s.purge(&incs[MARKERS_MAX]).unwrap();
    assert_eq!(waits, Purged::Wait { in_ms: REPLAY_HORIZON_MS });
    assert_eq!(s.places(), MARKERS_MAX);
    assert_eq!(s.gone_of(&incs[MARKERS_MAX]).unwrap().state, GoneState::Gone);
    // When the horizon ends, the markers go at the next check, and it can.
    h.pass(REPLAY_HORIZON_MS);
    s.check().unwrap();
    assert_eq!(s.places(), 0);
    assert_eq!(s.purge(&incs[MARKERS_MAX]).unwrap(), Purged::Removed { marker: false, warning: None });
}

/// The largest marker: the longest folder a create accepts, at its widest
/// escaping, and nine receipts at their longest. Beside its `cwd` it is at
/// most 2 KiB, and never larger than its record.
#[test]
fn the_largest_marker_is_inside_its_bound() {
    let t = Tmp::new("marker");
    let h = hand();
    let mut s = open(&t, &h);
    let cwd: String = format!("/{}", "\u{1}".repeat(CWD_MAX - 1));
    let long = conv(&"c".repeat(64));
    let (i, p) = made("a", &"T".repeat(80), 1);
    let owner = Owner { conv: long.clone(), cwd: cwd.clone(), cwd_given: cwd.clone() };
    let receipt = |did| Receipt {
        digest: Digest::parse("fedcba9876543210").unwrap(),
        conv: long.clone(),
        base: REV_MAX,
        rev: REV_MAX,
        did,
        at_ms: u64::MAX,
    };
    let mut p = Page { owner: owner.clone(), rev: REV_MAX, ..p };
    p.receipts = vec![receipt(Did::Change); 8];
    let i = Ident {
        owner,
        created: Created::Kept { digest: Digest::parse("00112233aabbccdd").unwrap(), conv: long.clone(), at_ms: u64::MAX },
        ..i
    };
    s.create(&i, &p).unwrap();
    s.delete(&pid("a"), By::Agent, Some(receipt(Did::Delete))).unwrap();
    let path = t.0.join("pages").join(GONE).join(format!("{}.json", i.inc));
    let record = std::fs::read(&path).unwrap();
    assert_eq!(s.purge(&i.inc).unwrap(), Purged::Removed { marker: true, warning: None });
    let marker = std::fs::read(&path).unwrap();
    let cwd_json = serde_json::to_string(&cwd).unwrap().len();
    let beside = marker.len() - cwd_json;
    println!(
        "the largest marker: {} bytes, {beside} beside its cwd ({cwd_json} bytes escaped); its record {} bytes",
        marker.len(),
        record.len()
    );
    assert!(beside <= MARKER_MAX_BESIDE_CWD, "{beside}");
    assert!(marker.len() <= record.len());
    let g: Gone = Gone::parse(&serde_json::from_slice(&marker).unwrap()).unwrap();
    assert_eq!(g.receipts.len(), 9);
}

/// Records past their 30 days are removed 15 minutes after the owner's
/// start, and daily: not at the start, where every horizon has just begun
/// again and a removal would leave a marker for each.
#[test]
fn records_past_their_thirty_days_go_after_the_start() {
    let t = Tmp::new("expiry");
    let h = hand();
    let mut s = open(&t, &h);
    let (i, p) = made("a", "A", 1);
    s.create(&i, &p).unwrap();
    s.delete(&pid("a"), By::User, None).unwrap();
    drop(s);
    h.set_wall(WALL0 + cards_spec::page::GONE_MS + 1);
    h.reboot(0);
    let mut s = open(&t, &h);
    assert_eq!(s.gone_of(&i.inc).unwrap().state, GoneState::Gone, "not at the start");
    h.pass(EXPIRY_AFTER_START_MS - 1);
    assert!(!s.expiry_due());
    h.pass(1);
    assert!(s.expiry_due());
    s.check().unwrap();
    // Every horizon this owner gave has ended by then: no marker is left.
    assert!(s.gone_of(&i.inc).is_none());
    assert!(!t.0.join(format!("pages/.trash/{}", i.inc)).exists());
    assert!(!s.expiry_due());
}

/// After the first pass, records past their 30 days go daily (§1.10): one
/// that comes past its days between two passes stays until the next, and
/// goes then. The keeper (`expiry_due`) and the check say due alike, or
/// the keeper would run a check at each tick that never counts as the
/// day's pass (a mutant of #22's wider pass).
#[test]
fn records_past_their_thirty_days_go_daily() {
    let t = Tmp::new("expiry-daily");
    let h = hand();
    let mut s = open(&t, &h);
    let (a, pa) = made("a", "A", 1);
    s.create(&a, &pa).unwrap();
    s.delete(&pid("a"), By::User, None).unwrap();
    h.pass(DAY_MS / 2);
    let (b, pb) = made("b", "B", 2);
    s.create(&b, &pb).unwrap();
    s.delete(&pid("b"), By::User, None).unwrap();
    // A is past its days and B not yet: the first pass removes A alone.
    h.pass(cards_spec::page::GONE_MS - DAY_MS / 2 + 1);
    assert!(s.expiry_due());
    s.check().unwrap();
    assert!(s.gone_of(&a.inc).is_none());
    assert_eq!(s.gone_of(&b.inc).unwrap().state, GoneState::Gone);
    assert!(!s.expiry_due());
    // Half a day on, B is past its days too, and no pass is due: a check
    // then leaves it.
    h.pass(DAY_MS / 2);
    assert!(!s.expiry_due());
    s.check().unwrap();
    assert_eq!(s.gone_of(&b.inc).unwrap().state, GoneState::Gone, "removed before the day's pass");
    // A day after the first pass, the check is the day's: B goes.
    h.pass(DAY_MS / 2 - 1);
    assert!(!s.expiry_due());
    h.pass(1);
    assert!(s.expiry_due());
    s.check().unwrap();
    assert!(s.gone_of(&b.inc).is_none(), "not removed at the day's pass");
    assert!(!s.expiry_due(), "the day's pass didn't count");
}

/// The horizon's clock is named, and it is the one that stands still in a
/// suspend (§5.4).
#[test]
fn the_horizon_clock_is_named() {
    let (id, name) = sys::HORIZON_CLOCK;
    if cfg!(any(target_os = "linux", target_os = "android")) {
        assert_eq!((id, name), (libc::CLOCK_MONOTONIC, "CLOCK_MONOTONIC"));
    }
    if cfg!(target_vendor = "apple") {
        assert_eq!(name, "CLOCK_UPTIME_RAW");
    }
    let a = sys::mono_ms();
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert!(sys::mono_ms() >= a + 20);
}

// ── Round 2 (Shady, review of #19) ────────────────────────────────────────

/// Not root: a mode then stops this process as it stops a user's.
fn modes_bind() -> bool {
    sys::uid() != 0
}

fn chmod(p: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn gone_record(root: &Path, inc: &Inc) -> Gone {
    Gone::parse(&serde_json::from_slice(&std::fs::read(root.join(GONE).join(format!("{inc}.json"))).unwrap()).unwrap()).unwrap()
}

/// The store's files, the index and the lock aside: what a refused write,
/// or a record left alone, must not move.
fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    tree(root).into_iter().filter(|(k, _)| k != INDEX).collect()
}

/// P2-1: a restore moves `rev` (§1.10), so at the last revision there is
/// no next one: it is refused before its commit and nothing moves. One
/// below, it moves to the last. A record found `restoring` at the last
/// revision (no build of this one writes it) goes back to `gone`, its
/// folder in the trash.
#[test]
fn a_restore_needs_a_revision_to_move_to() {
    for (rev, restores) in [(REV_MAX - 1, true), (REV_MAX, false)] {
        let t = Tmp::new("revmax");
        let h = hand();
        let root = t.0.join("pages");
        let mut s = open(&t, &h);
        let (i, mut p) = made("a", "A", 1);
        p.rev = rev;
        s.create(&i, &p).unwrap();
        s.delete(&pid("a"), By::User, None).unwrap();
        let before = files(&root);
        let r = s.restore(&i.inc);
        if restores {
            r.unwrap();
            assert_eq!(s.read_page(&pid("a")).unwrap().unwrap().rev, REV_MAX);
            continue;
        }
        match r {
            Err(StoreError::Refused(m)) => assert!(m.contains("last revision"), "{m}"),
            other => panic!("a restore at r{rev}: {other:?}"),
        }
        assert_eq!(files(&root), before, "a refused restore moved something");
        assert_eq!(s.gone_of(&i.inc).unwrap().state, GoneState::Gone);
        drop(s);
        let s = open(&t, &h);
        assert!(s.entry(&pid("a")).is_none());
        assert_eq!(files(&root), before);
    }
    // Recovery: `restoring` at the last revision, the folder in the trash.
    let t = Tmp::new("revmax-restoring");
    let h = hand();
    let root = t.0.join("pages");
    let mut s = open(&t, &h);
    let (i, mut p) = made("a", "A", 1);
    p.rev = REV_MAX;
    s.create(&i, &p).unwrap();
    s.delete(&pid("a"), By::User, None).unwrap();
    drop(s);
    let g = gone_record(&root, &i.inc);
    std::fs::write(
        root.join(GONE).join(format!("{}.json", i.inc)),
        serde_json::to_vec(&Gone { state: GoneState::Restoring, ..g }).unwrap(),
    )
    .unwrap();
    let page_before = std::fs::read(root.join(TRASH).join(i.inc.to_string()).join(PAGE)).unwrap();
    let s = open(&t, &h);
    assert!(s.entry(&pid("a")).is_none(), "a restore with no revision to move to was finished");
    assert_eq!(s.gone_of(&i.inc).unwrap().state, GoneState::Gone);
    assert_eq!(std::fs::read(root.join(TRASH).join(i.inc.to_string()).join(PAGE)).unwrap(), page_before);
}

/// P2-2: a newer `saved.json` (§1.4, §1.7). The page is unsupported, and
/// the record stays where it is, as it is: not set aside, not replaced,
/// across the index's loss and a restart.
#[test]
fn a_newer_saved_record_leaves_the_page_unsupported_and_untouched() {
    let t = Tmp::new("newer-saved");
    let h = hand();
    setup(&t, &h);
    let root = t.0.join("pages");
    let inc = Inc::mint([1; 12]);
    let newer = json!({ "format": 2, "id": "a", "inc": inc, "kept": { "f": 1 } }).to_string();
    std::fs::write(root.join("a").join(SAVED), &newer).unwrap();
    let before = tree(&root.join("a"));
    for lose_index in [false, true] {
        if lose_index {
            std::fs::remove_file(root.join(INDEX)).unwrap();
        }
        let s = open(&t, &h);
        let e = s.entry(&pid("a")).unwrap();
        assert_eq!((e.state.clone(), e.inc), (State::Unsupported(2), Some(inc)), "index lost: {lose_index}");
        drop(s);
        assert_eq!(tree(&root.join("a")), before, "index lost: {lose_index}: the newer record was moved");
        assert_eq!(std::fs::read_to_string(root.join("a").join(SAVED)).unwrap(), newer);
    }
}

/// P2-2: the identity missing or unreadable beside a newer page record.
/// The page is unsupported, with the `id` and `inc` the newer record names
/// (§1.4: those keys keep their meaning in every format), and nothing is
/// written, rebuilt or set aside, across the index's loss and a restart.
#[test]
fn a_lost_identity_beside_a_newer_page_record_is_unsupported_and_untouched() {
    for ident in [None, Some("not json")] {
        let t = Tmp::new("newer-page-noident");
        let h = hand();
        setup(&t, &h);
        let root = t.0.join("pages");
        let inc = Inc::mint([1; 12]);
        let newer = json!({ "format": 2, "id": "a", "inc": inc, "rows": [] }).to_string();
        std::fs::write(root.join("a").join(PAGE), &newer).unwrap();
        match ident {
            None => std::fs::remove_file(root.join("a").join(IDENT)).unwrap(),
            Some(b) => std::fs::write(root.join("a").join(IDENT), b).unwrap(),
        }
        let before = tree(&root.join("a"));
        for lose_index in [false, true] {
            if lose_index {
                std::fs::remove_file(root.join(INDEX)).unwrap();
            }
            let s = open(&t, &h);
            let e = s.entry(&pid("a")).unwrap();
            assert_eq!((e.state.clone(), e.inc), (State::Unsupported(2), Some(inc)), "{ident:?}, index lost: {lose_index}");
            drop(s);
            assert_eq!(tree(&root.join("a")), before, "{ident:?}, index lost: {lose_index}: the folder was touched");
        }
    }
}

/// P2-3: the user deletes a page whose identity a newer cards wrote
/// (§1.4, §1.10). Its folder moves to the trash, by the `inc` the record
/// names, with the index or without it, and stays deleted across a
/// restart; a crash at any step leaves it live or moved, never both, never
/// "gone" with the folder still there.
#[test]
fn deleting_a_newer_identity_moves_its_folder() {
    let h = hand();
    let inc = Inc::mint([1; 12]);
    let newer = json!({ "format": 2, "id": "a", "inc": inc, "owner": { "who": "someone" } }).to_string();
    let seed = |t: &Tmp, lose_index: bool| {
        setup(t, &h);
        let root = t.0.join("pages");
        std::fs::write(root.join("a").join(IDENT), &newer).unwrap();
        if lose_index {
            std::fs::remove_file(root.join(INDEX)).unwrap();
        }
    };
    for lose_index in [false, true] {
        let t = Tmp::new("newer-ident-delete");
        seed(&t, lose_index);
        let root = t.0.join("pages");
        let mut s = open(&t, &h);
        assert_eq!(s.entry(&pid("a")).unwrap().state, State::Unsupported(2));
        s.delete(&pid("a"), By::User, None).unwrap();
        assert!(!root.join("a").exists(), "index lost: {lose_index}: deleted, and the folder is still there");
        assert_eq!(std::fs::read_to_string(root.join(TRASH).join(inc.to_string()).join(IDENT)).unwrap(), newer);
        assert_eq!(s.gone_of(&inc).unwrap().state, GoneState::Gone);
        assert!(!s.gone_of(&inc).unwrap().content.as_ref().unwrap().hold);
        drop(s);
        std::fs::remove_file(root.join(INDEX)).unwrap();
        let s = open(&t, &h);
        assert!(s.entry(&pid("a")).is_none(), "index lost: {lose_index}: back after a restart");
        assert!(root.join(TRASH).join(inc.to_string()).is_dir());
    }
    let mut k = 1;
    loop {
        let t = Tmp::new("newer-ident-crash");
        seed(&t, false);
        let root = t.0.join("pages");
        let steps = Arc::new(Mutex::new(Vec::new()));
        let mut s = open(&t, &h);
        s.set_hook(at_step(k, Fault::Crash, steps));
        let r = s.delete(&pid("a"), By::User, None);
        drop(s);
        if r.is_ok() {
            break;
        }
        let s = open(&t, &h);
        let here = root.join("a").exists();
        let moved = root.join(TRASH).join(inc.to_string()).join(IDENT).is_file();
        assert!(here != moved, "a crash at {k}: here {here}, moved {moved}");
        match s.gone_of(&inc) {
            None => assert!(here && s.entry(&pid("a")).is_some_and(|e| e.state == State::Unsupported(2)), "a crash at {k}"),
            Some(g) => assert!(moved && g.state == GoneState::Gone, "a crash at {k}: {:?}, moved {moved}", g.state),
        }
        k += 1;
    }
    // A newer record that names no `inc`: which page it is can't be told,
    // so the delete is refused and nothing moves.
    let t = Tmp::new("newer-noinc");
    setup(&t, &h);
    let root = t.0.join("pages");
    for name in [IDENT, PAGE] {
        std::fs::write(root.join("a").join(name), json!({ "format": 2 }).to_string()).unwrap();
    }
    let mut s = open(&t, &h);
    let before = files(&root);
    assert!(matches!(s.delete(&pid("a"), By::User, None), Err(StoreError::Refused(_))));
    assert_eq!(files(&root), before);
}

/// P2-4: an unlistable `pages/` isn't an empty one. The check fails, every
/// entry stays, and the index isn't rewritten without them; once it lists
/// again, all is as it was.
#[test]
fn an_unlistable_store_keeps_its_entries() {
    if !modes_bind() {
        return;
    }
    let t = Tmp::new("unlistable");
    let h = hand();
    setup(&t, &h);
    let root = t.0.join("pages");
    let mut s = open(&t, &h);
    let index = std::fs::read(root.join(INDEX)).unwrap();
    chmod(&root, 0o300);
    let r = s.check();
    chmod(&root, 0o700);
    assert!(matches!(r, Err(StoreError::Before { .. })), "{r:?}");
    assert_eq!(s.entry(&pid("a")).map(|e| e.state.clone()), Some(State::Live));
    assert_eq!(std::fs::read(root.join(INDEX)).unwrap(), index);
    assert!(!s.check().unwrap());
}

/// P2-4: an unlistable `.gone/` isn't an empty one. The deletion records
/// the owner knew stay, so their fences hold; the check fails.
#[test]
fn an_unlistable_gone_folder_keeps_its_records() {
    if !modes_bind() {
        return;
    }
    let t = Tmp::new("gone-unlistable");
    let h = hand();
    let b = setup(&t, &h);
    let root = t.0.join("pages");
    let mut s = open(&t, &h);
    chmod(&root.join(GONE), 0o300);
    let r = s.check();
    chmod(&root.join(GONE), 0o700);
    assert!(matches!(r, Err(StoreError::Before { .. })), "{r:?}");
    assert_eq!(s.gone_of(&b).map(|g| g.state), Some(GoneState::Gone));
    s.check().unwrap();
    assert_eq!(s.gone_of(&b).map(|g| g.state), Some(GoneState::Gone));
}

/// P2-4: a record that can't be read for a reason other than its absence
/// (a mode, an I/O error) isn't a damaged one: nothing is set aside or
/// rebuilt, the check fails, and once it reads the page is as it was, its
/// create receipt kept.
#[test]
fn an_unreadable_record_is_not_a_damaged_one() {
    if !modes_bind() {
        return;
    }
    for name in [IDENT, PAGE, SAVED] {
        let t = Tmp::new("unreadable");
        let h = hand();
        setup(&t, &h);
        let root = t.0.join("pages");
        let before = files(&root);
        // The index lost too, so the check must read the folder.
        std::fs::remove_file(root.join(INDEX)).unwrap();
        chmod(&root.join("a").join(name), 0o000);
        let r = Store::open(&t.0, None, Arc::new(h.clone()), None);
        chmod(&root.join("a").join(name), 0o600);
        assert!(r.is_err(), "{name}: the check read an unreadable record as damaged");
        drop(r);
        assert_eq!(files(&root), before, "{name}: a record that couldn't be read was moved or rebuilt");
        let s = open(&t, &h);
        let e = s.entry(&pid("a")).unwrap();
        assert_eq!((e.state.clone(), e.inc), (State::Live, Some(Inc::mint([1; 12]))), "{name}");
        assert!(matches!(e.ident.as_ref().unwrap().created, Created::Kept { .. }), "{name}");
    }
}

/// P2-4: a removal for good isn't finished on files it couldn't see go
/// (§1.10). While the trash can't be looked into, the record stays
/// `purging`, holding its receipts and its place, and no marker stands for
/// files still there; the next check that can finishes it.
#[test]
fn a_removal_for_good_needs_its_files_gone() {
    if !modes_bind() {
        return;
    }
    let t = Tmp::new("purge-unseen");
    let h = hand();
    let b = setup(&t, &h);
    let root = t.0.join("pages");
    let trashed = root.join(TRASH).join(b.to_string());
    let mut s = open(&t, &h);
    chmod(&root.join(TRASH), 0o600);
    let r = s.purge(&b);
    chmod(&root.join(TRASH), 0o700);
    assert!(r.is_ok(), "{r:?}: committed, so `ok`; the check finishes it");
    assert!(trashed.is_dir());
    assert_eq!(gone_record(&root, &b).state, GoneState::Purging, "a marker stands for files that are still there");
    s.check().unwrap();
    assert!(!trashed.exists());
    assert_eq!(gone_record(&root, &b).state, GoneState::Purged);
}

/// P2-8: a restore's syncs after its commit (§1.4). A failure of either
/// folder's sync, `pages/` or `.trash/`, is in its result, the store is
/// `unsynced`, and the next check syncs.
#[test]
fn a_restores_folder_syncs_are_in_its_result() {
    for which in ["pages", "trash"] {
        let t = Tmp::new("restore-sync");
        let h = hand();
        let b = setup(&t, &h);
        let root = t.0.join("pages");
        let target = if which == "pages" { root.clone() } else { root.join(TRASH) };
        let back = root.join("b");
        let moved = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let failed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut s = open(&t, &h);
        s.set_hook(Box::new(move |step, p| {
            if step == Step::Rename && p == back {
                moved.store(true, Ordering::SeqCst);
            }
            (step == Step::SyncDir && p == target && moved.load(Ordering::SeqCst) && !failed.swap(true, Ordering::SeqCst))
                .then_some(Fault::Errno(5))
        }));
        let done = s.restore(&b).unwrap();
        assert!(s.unsynced(), "{which}");
        let w = done.warning.unwrap_or_else(|| panic!("{which}'s sync failed after the restore's rename, and the result doesn't say"));
        assert!(w.starts_with("Stored, but the disk didn't confirm it ("), "{w}");
        s.check().unwrap();
        assert!(!s.unsynced(), "{which}: the next check syncs");
    }
}

/// P3-1: the horizons this owner keeps are the ones still running (§5.4).
/// Pages made, deleted and removed for good, again and again, leave none of
/// the past behind once their horizons end.
#[test]
fn the_horizons_kept_are_only_the_running_ones() {
    let t = Tmp::new("horizons");
    let h = hand();
    let mut s = open(&t, &h);
    for n in 0..40 {
        let (i, p) = made(&format!("p{n}"), "P", 0);
        let i = Ident { inc: Inc::mint(inc_bytes(n)), ..i };
        let p = Page { inc: i.inc, ..p };
        s.create(&i, &p).unwrap();
        s.delete(&p.id, By::Agent, None).unwrap();
        s.purge(&i.inc).unwrap();
        h.pass(REPLAY_HORIZON_MS / 4);
    }
    h.pass(REPLAY_HORIZON_MS);
    s.check().unwrap();
    assert_eq!(s.deadlines.len(), 0, "horizons kept after they ended");
    let (i, p) = made("q", "Q", 0);
    let i = Ident { inc: Inc::mint(inc_bytes(99)), ..i };
    s.create(&i, &Page { inc: i.inc, ..p }).unwrap();
    s.check().unwrap();
    assert_eq!(s.deadlines.len(), 1, "a running horizon is kept");
}

/// P2-4: a failed observation at any step of the check (a folder listed, a
/// stat, a record read) changes nothing: no record moves, and every page
/// and deletion record the owner knew is still there, in its state.
#[test]
fn a_failed_observation_at_any_step_of_the_check_keeps_every_fence() {
    let h = hand();
    let mut seen = BTreeMap::new();
    let mut k = 1;
    loop {
        let t = Tmp::new("observe");
        let b = setup(&t, &h);
        let root = t.0.join("pages");
        let mut s = open(&t, &h);
        // Records rewritten as they were: new stats, so the check reads
        // each of them again.
        for p in [root.join("a").join(PAGE), root.join("a").join(SAVED), root.join(GONE).join(format!("{b}.json"))] {
            let bytes = std::fs::read(&p).unwrap();
            std::fs::remove_file(&p).unwrap();
            std::fs::write(&p, bytes).unwrap();
        }
        let before = files(&root);
        let pages: Vec<(PageId, Option<Inc>, State)> = s.entries().map(|e| (e.id.clone(), e.inc, e.state.clone())).collect();
        let gone: Vec<(Inc, GoneState)> = s.gone().map(|g| (g.inc, g.state)).collect();
        let steps = Arc::new(Mutex::new(Vec::new()));
        s.set_hook(at_step(k, Fault::Errno(5), steps.clone()));
        let r = s.check();
        let Some((step, path)) = steps.lock().unwrap().get(k - 1).cloned() else {
            r.unwrap();
            break;
        };
        *seen.entry(format!("{step:?}")).or_insert(0) += 1;
        // An observation that fails is the check's failure. (The index's
        // write is the one write here: its failure is left to the next
        // check, §1.4.)
        if matches!(step, Step::List | Step::Stat | Step::Read) {
            assert!(
                matches!(r, Err(StoreError::Before { .. })),
                "a failed {step:?} of {path:?} (step {k}) wasn't the check's failure: {r:?}"
            );
        }
        assert_eq!(files(&root), before, "a failed {step:?} of {path:?} moved a record");
        for (id, inc, state) in &pages {
            let e = s.entry(id).unwrap_or_else(|| panic!("a failed {step:?} of {path:?} dropped page {id}"));
            assert_eq!((&e.inc, &e.state), (inc, state), "{step:?} {path:?}");
        }
        for (inc, state) in &gone {
            assert_eq!(s.gone_of(inc).map(|g| g.state), Some(*state), "a failed {step:?} of {path:?} dropped a deletion record");
        }
        k += 1;
    }
    println!("a failed observation at each step of the check: {seen:?}");
    assert!(["List", "Stat", "Read"].iter().all(|s| seen.contains_key(*s)), "{seen:?}");
}

// ── Round 2's mutation pass: each test names what it pins ─────────────────

fn rewrite_gone(root: &Path, inc: &Inc, state: GoneState) {
    let g = gone_record(root, inc);
    std::fs::write(root.join(GONE).join(format!("{inc}.json")), serde_json::to_vec(&Gone { state, ..g }).unwrap()).unwrap();
}

fn index_of(root: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(root.join(INDEX)).unwrap()).unwrap()
}

/// A deletion record that went (by hand, or a lost write) is a change: the
/// check says so and the index's count follows.
#[test]
fn the_check_counts_a_deletion_record_that_went() {
    let t = Tmp::new("gone-went");
    let h = hand();
    let b = setup(&t, &h);
    let root = t.0.join("pages");
    let mut s = open(&t, &h);
    assert_eq!(index_of(&root)["gone_n"], 1);
    std::fs::remove_file(root.join(GONE).join(format!("{b}.json"))).unwrap();
    assert!(s.check().unwrap(), "a deletion record went and the check saw no change");
    assert_eq!(index_of(&root)["gone_n"], 0);
}

/// A record changed by hand is read and projected again, and the index
/// follows.
#[test]
fn a_changed_record_is_projected_again() {
    let t = Tmp::new("projected");
    let h = hand();
    setup(&t, &h);
    let root = t.0.join("pages");
    let mut s = open(&t, &h);
    let p = changed(&s.read_page(&pid("a")).unwrap().unwrap(), "Retitled");
    std::fs::write(root.join("a").join(PAGE), p.to_vec()).unwrap();
    assert!(s.check().unwrap());
    let rows = index_of(&root)["pages"].clone();
    assert!(rows.as_array().unwrap().iter().any(|r| r["id"] == "a" && r["title"] == "Retitled"), "{rows}");
}

/// A page record of another incarnation, valid and of the same id, isn't
/// the page: the page is damaged, its identity's `inc` kept, the record
/// set aside.
#[test]
fn a_page_record_of_another_incarnation_is_damaged() {
    let t = Tmp::new("other-inc");
    let h = hand();
    setup(&t, &h);
    let root = t.0.join("pages");
    let (_, other) = made("a", "Other", 9);
    std::fs::write(root.join("a").join(PAGE), other.to_vec()).unwrap();
    std::fs::remove_file(root.join(INDEX)).unwrap();
    let s = open(&t, &h);
    let e = s.entry(&pid("a")).unwrap();
    assert_eq!((e.state.clone(), e.inc), (State::Damaged, Some(Inc::mint([1; 12]))));
    assert!(tree(&root.join("a")).keys().any(|k| k.starts_with("page.json.bad.")));
}

/// The kept values' count is projected from `saved.json`, across a restart
/// with the index lost; one of another incarnation is set aside, and counts
/// none.
#[test]
fn the_kept_values_count_is_projected() {
    let t = Tmp::new("sgen");
    let h = hand();
    setup(&t, &h);
    let root = t.0.join("pages");
    std::fs::remove_file(root.join(INDEX)).unwrap();
    let s = open(&t, &h);
    assert_eq!(s.entry(&pid("a")).unwrap().summary.as_ref().unwrap().sgen, 7);
    drop(s);
    std::fs::write(root.join("a").join(SAVED), serde_json::to_vec(&saved(Inc::mint([9; 12]), 5)).unwrap()).unwrap();
    let s = open(&t, &h);
    assert_eq!(s.entry(&pid("a")).unwrap().summary.as_ref().unwrap().sgen, 0);
    assert!(tree(&root.join("a")).keys().any(|k| k.starts_with("saved.json.bad.")));
}

/// A stale `deleting` record (a lost write) whose id a newer page has now:
/// the newer page isn't moved; the record is `gone`, its own folder kept.
#[test]
fn a_stale_deleting_record_never_moves_a_newer_page() {
    let t = Tmp::new("stale-deleting");
    let h = hand();
    let root = t.0.join("pages");
    let mut s = open(&t, &h);
    let (ia, pa) = made("a", "A", 1);
    s.create(&ia, &pa).unwrap();
    s.delete(&pid("a"), By::Agent, None).unwrap();
    let (ib, pb) = made("a", "B", 2);
    s.create(&ib, &pb).unwrap();
    drop(s);
    rewrite_gone(&root, &ia.inc, GoneState::Deleting);
    let mut s = open(&t, &h);
    assert_eq!(s.entry(&pid("a")).and_then(|e| e.inc), Some(ib.inc));
    assert_eq!(s.read_page(&pid("a")).unwrap().unwrap().title, "B");
    assert_eq!(s.gone_of(&ia.inc).unwrap().state, GoneState::Gone);
    assert!(root.join(TRASH).join(ia.inc.to_string()).join(IDENT).is_file());
}

/// A stale `restoring` record whose id a newer page has: the restore didn't
/// happen. The record goes back to `gone`, keeping its folder in the trash,
/// and the newer page is untouched.
#[test]
fn a_restoring_record_beside_a_newer_page_goes_back_to_gone() {
    let t = Tmp::new("stale-restoring");
    let h = hand();
    let root = t.0.join("pages");
    let mut s = open(&t, &h);
    let (ia, pa) = made("a", "A", 1);
    s.create(&ia, &pa).unwrap();
    s.delete(&pid("a"), By::User, None).unwrap();
    let (ib, pb) = made("a", "B", 2);
    s.create(&ib, &pb).unwrap();
    drop(s);
    rewrite_gone(&root, &ia.inc, GoneState::Restoring);
    let page_b = std::fs::read(root.join("a").join(PAGE)).unwrap();
    let s = open(&t, &h);
    assert_eq!(s.gone_of(&ia.inc).map(|g| g.state), Some(GoneState::Gone));
    assert!(root.join(TRASH).join(ia.inc.to_string()).join(IDENT).is_file());
    assert_eq!(std::fs::read(root.join("a").join(PAGE)).unwrap(), page_b);
    assert_eq!(s.entry(&pid("a")).and_then(|e| e.inc), Some(ib.inc));
}

/// A `restoring` record with nothing left to restore (its trash folder
/// gone): back to `gone`, its receipts kept for a retry; and a restore
/// then is refused, nothing written.
#[test]
fn a_restore_with_nothing_left_in_the_trash() {
    let t = Tmp::new("restore-nothing");
    let h = hand();
    let b = setup(&t, &h);
    let root = t.0.join("pages");
    std::fs::remove_dir_all(root.join(TRASH).join(b.to_string())).unwrap();
    let mut s = open(&t, &h);
    let before = files(&root);
    assert!(matches!(s.restore(&b), Err(StoreError::Refused(m)) if m.contains("nothing of page b is left")));
    assert_eq!(files(&root), before);
    drop(s);
    rewrite_gone(&root, &b, GoneState::Restoring);
    let s = open(&t, &h);
    assert_eq!(s.gone_of(&b).map(|g| g.state), Some(GoneState::Gone), "its receipts went with the record");
    assert!(s.entry(&pid("b")).is_none());
}

/// A `restoring` record at the last revision, its folder already back, or
/// back and in the trash both (no build writes either): the folder goes
/// back to the trash, or stays where it is; the record is `gone`; the check
/// doesn't fail.
#[test]
fn a_restoring_record_at_the_last_revision_in_each_place() {
    for both in [false, true] {
        let t = Tmp::new("revmax-places");
        let h = hand();
        let root = t.0.join("pages");
        let mut s = open(&t, &h);
        let (i, mut p) = made("a", "A", 1);
        p.rev = REV_MAX;
        s.create(&i, &p).unwrap();
        s.delete(&pid("a"), By::User, None).unwrap();
        drop(s);
        let trashed = root.join(TRASH).join(i.inc.to_string());
        if both {
            std::fs::create_dir(root.join("a")).unwrap();
            for f in [IDENT, PAGE] {
                std::fs::copy(trashed.join(f), root.join("a").join(f)).unwrap();
            }
        } else {
            std::fs::rename(&trashed, root.join("a")).unwrap();
        }
        rewrite_gone(&root, &i.inc, GoneState::Restoring);
        let s = Store::open(&t.0, None, Arc::new(h.clone()), None).unwrap_or_else(|e| panic!("both: {both}: {e:?}"));
        assert_eq!(s.gone_of(&i.inc).map(|g| g.state), Some(GoneState::Gone), "both: {both}");
        assert!(trashed.join(IDENT).is_file(), "both: {both}");
        assert_eq!(root.join("a").exists(), both);
    }
}

/// A restore's recovery after its page record was written: the revision
/// moves once, the delete's receipt is in it once, and the time is the
/// first write's.
#[test]
fn a_restores_recovery_never_moves_the_revision_twice() {
    let t = Tmp::new("restore-twice");
    let h = hand();
    let root = t.0.join("pages");
    let mut s = open(&t, &h);
    let (i, p) = made("a", "A", 1);
    s.create(&i, &p).unwrap();
    let own =
        Receipt { digest: Digest::parse("0123456789abcdef").unwrap(), conv: conv("s1"), base: 1, rev: 1, did: Did::Delete, at_ms: WALL0 };
    s.delete(&pid("a"), By::Agent, Some(own)).unwrap();
    // Crash as the record is removed: the page is written, one revision on.
    let gone = root.join(GONE).join(format!("{}.json", i.inc));
    s.set_hook(Box::new(move |step, p| (step == Step::Remove && p == gone).then_some(Fault::Crash)));
    assert!(matches!(s.restore(&i.inc), Err(StoreError::Crashed)));
    drop(s);
    let first = s_page(&root);
    assert_eq!(first.rev, 2);
    h.pass(60_000);
    let mut s = open(&t, &h);
    let back = s.read_page(&pid("a")).unwrap().unwrap();
    assert_eq!((back.rev, back.updated_ms), (2, first.updated_ms));
    assert_eq!(back.receipts.iter().filter(|r| r.did == Did::Delete).count(), 1);
    assert!(s.gone_of(&i.inc).is_none());
}

fn s_page(root: &Path) -> Page {
    cards_spec::page::record::page(&serde_json::from_slice(&std::fs::read(root.join("a").join(PAGE)).unwrap()).unwrap()).unwrap()
}

/// An agent's delete at the cap: a page exactly at its horizon's deadline
/// is past it, and is the one removed.
#[test]
fn the_horizon_ends_at_its_deadline() {
    let t = Tmp::new("deadline-edge");
    let h = hand();
    let mut s = open(&t, &h);
    for n in 0..GONE_MAX {
        let (i, p) = made(&format!("p{n}"), "P", 0);
        let i = Ident { inc: Inc::mint(inc_bytes(n)), ..i };
        s.create(&i, &Page { inc: i.inc, ..p.clone() }).unwrap();
        s.delete(&pid(&format!("p{n}")), By::Agent, None).unwrap();
    }
    let i0 = Inc::mint(inc_bytes(0));
    let at = s.deadline(&i0);
    h.pass(at - h.mono_ms());
    assert!(!s.inside(&i0, &s.gone_of(&i0).unwrap().created.clone()));
    let (i, p) = made("last", "L", 0);
    let i = Ident { inc: Inc::mint(inc_bytes(GONE_MAX)), ..i };
    s.create(&i, &Page { inc: i.inc, ..p }).unwrap();
    let d = s.delete(&pid("last"), By::Agent, None).unwrap_or_else(|e| panic!("at the deadline: {e:?}"));
    assert_eq!(d.made_room.map(|(id, _)| id), Some(pid("p0")));
}

/// Removing for good at the cap of places (§1.10): a record already
/// `purging` goes on in the place it holds; a marker asked again is
/// removed already; and the wait is the soonest marker's, not another
/// record's.
#[test]
fn removing_for_good_at_the_cap_of_places() {
    let t = Tmp::new("places-cap");
    let h = hand();
    let mut s = open(&t, &h);
    let make = |s: &mut Store, n: usize| {
        let (i, p) = made(&format!("p{n}"), "P", 0);
        let i = Ident { inc: Inc::mint(inc_bytes(n)), ..i };
        s.create(&i, &Page { inc: i.inc, ..p }).unwrap();
        s.delete(&pid(&format!("p{n}")), By::User, None).unwrap();
        i.inc
    };
    let mut incs = Vec::new();
    for n in 0..MARKERS_MAX - 1 {
        let inc = make(&mut s, n);
        assert!(matches!(s.purge(&inc).unwrap(), Purged::Removed { marker: true, .. }));
        incs.push(inc);
    }
    // The 256th: its files fail to go, so it stays `purging`, in its place.
    let x = make(&mut s, MARKERS_MAX - 1);
    s.set_hook(Box::new(|step, p| (step == Step::Remove && p.to_string_lossy().contains("/.trash/")).then_some(Fault::Errno(5))));
    // Committed and not finished: never said removed (§1.10).
    let r = s.purge(&x).unwrap();
    assert!(!matches!(r, Purged::Removed { .. }), "removed, its files still there: {r:?}");
    assert_eq!(s.gone_of(&x).unwrap().state, GoneState::Purging);
    assert_eq!(s.places(), MARKERS_MAX);
    s.set_hook(Box::new(|_, _| None));
    assert!(matches!(s.purge(&x).unwrap(), Purged::Removed { marker: true, .. }), "a purging record waited for its own place");
    assert_eq!(s.gone_of(&x).unwrap().state, GoneState::Purged);
    // A marker asked again: removed already, at the cap.
    assert!(matches!(s.purge(&incs[0]).unwrap(), Purged::Removed { marker: true, .. }));
    // A minute on, one more: it waits for the soonest marker's horizon.
    h.pass(60_000);
    let y = make(&mut s, MARKERS_MAX);
    assert_eq!(s.purge(&y).unwrap(), Purged::Wait { in_ms: REPLAY_HORIZON_MS - 60_000 });
    assert_eq!(s.places(), MARKERS_MAX);
}

// ── Round 3: a read that failed is never a record that isn't there ────────

/// The page record on disk, as written, read apart from the store.
fn on_disk(root: &Path, at: &Path) -> Page {
    cards_spec::page::record::page(&serde_json::from_slice(&std::fs::read(root.join(at).join(PAGE)).unwrap()).unwrap()).unwrap()
}

/// Page `a` made at r1 and deleted by a chat with its receipt.
fn deleted_a(t: &Tmp, h: &Hand) -> (Inc, Receipt) {
    let mut s = open(t, h);
    let (i, p) = made("a", "A", 1);
    s.create(&i, &p).unwrap();
    let own =
        Receipt { digest: Digest::parse("0123456789abcdef").unwrap(), conv: conv("s1"), base: 1, rev: 1, did: Did::Delete, at_ms: WALL0 };
    s.delete(&pid("a"), By::Agent, Some(own.clone())).unwrap();
    (i.inc, own)
}

/// A hook that fails each read of `at` with EIO while `on` is set.
fn eio_reading(at: PathBuf, on: Arc<std::sync::atomic::AtomicBool>, hits: Arc<AtomicUsize>) -> Hook {
    Box::new(move |step, p| {
        (on.load(Ordering::SeqCst) && step == Step::Read && p == at).then(|| {
            hits.fetch_add(1, Ordering::SeqCst);
            Fault::Errno(5)
        })
    })
}

/// Shady R2-P2-1: the restore's page record can't be read after its
/// commit (its mode, or an I/O error). The read is the decision's, so it
/// goes through the hook; its failure keeps the record `restoring`, with
/// the delete's receipt, and the page at its old revision. The check fails
/// while the read does. Once it reads, the revision moves, exactly once,
/// with the receipt, and only then does the record go.
#[test]
fn a_restore_that_cant_read_its_page_keeps_its_journal() {
    for how in ["mode", "eio"] {
        if how == "mode" && !modes_bind() {
            continue;
        }
        let t = Tmp::new("restore-unread");
        let h = hand();
        let root = t.0.join("pages");
        let (inc, own) = deleted_a(&t, &h);
        let trashed = root.join(TRASH).join(inc.to_string());
        let live = root.join("a").join(PAGE);
        let on = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let hits = Arc::new(AtomicUsize::new(0));
        let mut s = open(&t, &h);
        match how {
            "mode" => chmod(&trashed.join(PAGE), 0o000),
            _ => s.set_hook(eio_reading(live.clone(), on.clone(), hits.clone())),
        }
        let r = s.restore(&inc);
        assert!(r.is_ok(), "{how}: committed, so ok (§1.4): {r:?}");
        if how == "eio" {
            assert!(hits.load(Ordering::SeqCst) >= 1, "eio: the restore's read of its page goes through the hook");
        }
        let g = s.gone_of(&inc).cloned().unwrap_or_else(|| panic!("{how}: a read that failed dropped the deletion record"));
        assert_eq!(g.state, GoneState::Restoring, "{how}");
        assert!(g.receipts.contains(&own), "{how}: the delete's receipt is kept");
        assert!(live.is_file() && !trashed.exists(), "{how}: the folder is back");
        // While the read fails, the check fails, and keeps the record.
        assert!(matches!(s.check(), Err(StoreError::Before { .. })), "{how}");
        assert_eq!(s.gone_of(&inc).map(|g| g.state), Some(GoneState::Restoring), "{how}");
        match how {
            "mode" => chmod(&live, 0o600),
            _ => on.store(false, Ordering::SeqCst),
        }
        assert_eq!(on_disk(&root, Path::new("a")).rev, 1, "{how}: nothing moved the revision while it couldn't be read");
        s.check().unwrap();
        let p = on_disk(&root, Path::new("a"));
        assert_eq!(p.rev, 2, "{how}");
        assert_eq!(p.receipts.iter().filter(|r| **r == own).count(), 1, "{how}: the delete's receipt, once");
        assert!(s.gone_of(&inc).is_none(), "{how}: the record goes once the revision moved");
        assert_eq!(s.entry(&pid("a")).map(|e| (e.state.clone(), e.inc)), Some((State::Live, Some(inc))), "{how}");
        assert!(!s.check().unwrap(), "{how}");
        drop(s);
        let s = open(&t, &h);
        assert_eq!(on_disk(&root, Path::new("a")).rev, 2, "{how}: a restart moves it no further");
        assert!(s.gone_of(&inc).is_none(), "{how}");
    }
}

/// Shady R2-P2-1, every step: a `restoring` record found by the check
/// (the folder still in the trash, as a crash just after the commit
/// leaves it), and each step of the check that finishes it failing (EIO)
/// or the process dying there. After it the record is kept `restoring`
/// with the delete's receipt, or it went and the page is one revision on
/// with that receipt; then a check that runs whole moves the revision
/// exactly once. The restore's read of its page is among the steps.
#[test]
fn every_step_of_a_restores_recovery_keeps_its_journal_or_finishes_it() {
    let mut seen_read = false;
    for fault in [Fault::Errno(5), Fault::Crash] {
        let mut k = 1;
        loop {
            let t = Tmp::new("restore-steps");
            let h = hand();
            let root = t.0.join("pages");
            let (inc, own) = deleted_a(&t, &h);
            let mut s = open(&t, &h);
            rewrite_gone(&root, &inc, GoneState::Restoring);
            let steps = Arc::new(Mutex::new(Vec::new()));
            s.set_hook(at_step(k, fault, steps.clone()));
            let r = s.check();
            let Some((step, path)) = steps.lock().unwrap().get(k - 1).cloned() else {
                r.unwrap();
                break;
            };
            let the_read = step == Step::Read && path == root.join("a").join(PAGE);
            let s = match fault {
                Fault::Crash => {
                    assert!(matches!(r, Err(StoreError::Crashed)), "{fault:?} at {k} ({step:?} {path:?}): {r:?}");
                    drop(s);
                    None
                }
                _ => Some(s),
            };
            // What the failed step left: the journal, or the page moved.
            let record = root.join(GONE).join(format!("{inc}.json"));
            if record.exists() {
                let g = gone_record(&root, &inc);
                assert_eq!(g.state, GoneState::Restoring, "{fault:?} at {k} ({step:?} {path:?})");
                assert!(g.receipts.contains(&own), "{fault:?} at {k} ({step:?} {path:?})");
                seen_read |= the_read;
            } else {
                let p = on_disk(&root, Path::new("a"));
                assert_eq!(p.rev, 2, "{fault:?} at {k} ({step:?} {path:?}): the record went before the revision moved");
                assert!(p.receipts.contains(&own), "{fault:?} at {k} ({step:?} {path:?})");
            }
            // Then the check whole: once on.
            let s = match s {
                Some(mut s) => {
                    s.set_hook(Box::new(|_, _| None));
                    s.check().unwrap_or_else(|e| panic!("{fault:?} at {k} ({step:?} {path:?}): {e:?}"));
                    s
                }
                None => open(&t, &h),
            };
            let p = on_disk(&root, Path::new("a"));
            assert_eq!(p.rev, 2, "{fault:?} at {k} ({step:?} {path:?})");
            assert_eq!(p.receipts.iter().filter(|r| **r == own).count(), 1, "{fault:?} at {k} ({step:?} {path:?})");
            assert!(s.gone_of(&inc).is_none() && !record.exists(), "{fault:?} at {k} ({step:?} {path:?})");
            k += 1;
        }
    }
    assert!(seen_read, "no step failed the restore's own read of its page and kept the record");
}

/// Shady R2-P2-1's audit: a delete takes the page's receipts and revision
/// from its record before anything is committed. A read that fails (its
/// mode, or an I/O error) refuses the delete with that error: nothing is
/// deleted, and at the cap nothing is removed for good to make room.
#[test]
fn a_delete_that_cant_read_its_page_deletes_nothing() {
    for (how, cap) in [("mode", false), ("eio", false), ("eio", true)] {
        if how == "mode" && !modes_bind() {
            continue;
        }
        let t = Tmp::new("delete-unread");
        let h = hand();
        let root = t.0.join("pages");
        let mut s = open(&t, &h);
        if cap {
            for n in 0..GONE_MAX {
                let (i, p) = made(&format!("p{n}"), "P", 0);
                let i = Ident { inc: Inc::mint(inc_bytes(n)), ..i };
                s.create(&i, &Page { inc: i.inc, ..p }).unwrap();
                s.delete(&pid(&format!("p{n}")), By::User, None).unwrap();
            }
        }
        let (i, p) = made("a", "A", 1);
        s.create(&i, &p).unwrap();
        s.write_page(&changed(&p, "A2")).unwrap();
        let receipts = on_disk(&root, Path::new("a")).receipts;
        assert!(!receipts.is_empty());
        let before = files(&root);
        let live = root.join("a").join(PAGE);
        let on = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let hits = Arc::new(AtomicUsize::new(0));
        match how {
            "mode" => chmod(&live, 0o000),
            _ => s.set_hook(eio_reading(live.clone(), on.clone(), hits.clone())),
        }
        let r = s.delete(&pid("a"), By::User, None);
        assert!(matches!(&r, Err(StoreError::Before { .. })), "{how} cap {cap}: {r:?}");
        match how {
            "mode" => chmod(&live, 0o600),
            _ => on.store(false, Ordering::SeqCst),
        }
        assert_eq!(files(&root), before, "{how} cap {cap}: something moved");
        assert!(s.entry(&pid("a")).is_some(), "{how} cap {cap}");
        assert_eq!(s.deleted_n(), if cap { GONE_MAX } else { 0 }, "{how} cap {cap}");
        // It reads: the delete takes the page's revision and receipts.
        s.delete(&pid("a"), By::User, None).unwrap();
        let g = gone_record(&root, &i.inc);
        assert_eq!(g.content.as_ref().map(|c| (c.rev, c.title.as_str())), Some((2, "A2")), "{how} cap {cap}");
        assert_eq!(g.receipts, receipts, "{how} cap {cap}: the page's receipts");
    }
}

// ── Round 3's mutation recheck: each test names what it pins ──────────────

/// `Store::restore` is refused while a folder has the id, whether or not a
/// check has seen it yet (made since the last check): nothing moves, and
/// the record stays `gone`.
#[test]
fn a_restore_is_refused_by_a_folder_no_check_has_seen() {
    let t = Tmp::new("restore-unseen");
    let h = hand();
    let root = t.0.join("pages");
    let (inc, _) = deleted_a(&t, &h);
    let mut s = open(&t, &h);
    sys::mkdir(&root.join("a")).unwrap();
    let before = files(&root);
    let r = s.restore(&inc);
    assert!(matches!(&r, Err(StoreError::Refused(m)) if m.contains("in use by a newer page")), "{r:?}");
    assert_eq!(files(&root), before);
    assert_eq!(s.gone_of(&inc).map(|g| g.state), Some(GoneState::Gone));
}

/// `Store::open`'s first making: a `pages/` holding only the lock and a
/// `store.json` temporary (a first open that died before its rename) is
/// empty, and is made a store.
#[test]
fn a_first_open_that_died_is_made_again() {
    let t = Tmp::new("first-died");
    let h = hand();
    let root = t.0.join("pages");
    sys::mkdir(&root).unwrap();
    std::fs::write(root.join(LOCK), b"3999999\n").unwrap();
    std::fs::write(root.join(format!("{STORE}.tmp.3999999.0")), b"{").unwrap();
    let s = Store::open(&t.0, None, Arc::new(h.clone()), None);
    assert!(s.is_ok(), "{:?}", s.err());
    assert!(root.join(STORE).is_file());
}

/// `Store::open`'s folders: the default profile's folder is never made,
/// only a named profile's (privately). One that can't be made, and a
/// `pages/` that can't be, are refused with their error, and nothing is
/// made or tried again.
#[test]
fn open_makes_only_a_named_profiles_folder() {
    let t = Tmp::new("open-folders");
    let h = hand();
    let clock = || -> Arc<dyn Clock> { Arc::new(h.clone()) };
    let base = t.0.join("base");
    let r = Store::open(&base, None, clock(), None);
    assert!(matches!(&r, Err(OpenError::Io(m)) if m.starts_with("No such file or directory")), "{:?}", r.err());
    assert!(!base.exists(), "the default profile's folder was made");
    sys::mkdir(&base).unwrap();
    let work = base.join("work");
    Store::open(&work, Some("work"), clock(), None).unwrap();
    assert_eq!(std::fs::metadata(&work).unwrap().mode() & 0o777, 0o700);
    if modes_bind() {
        chmod(&base, 0o500);
        let r = Store::open(&base.join("home"), Some("home"), clock(), None);
        chmod(&base, 0o700);
        assert!(matches!(&r, Err(OpenError::Io(m)) if m.starts_with("Permission denied")), "{:?}", r.err());
        assert!(!base.join("home").exists());
        let ro = t.0.join("ro");
        sys::mkdir(&ro).unwrap();
        chmod(&ro, 0o500);
        let r = Store::open(&ro, None, clock(), None);
        chmod(&ro, 0o700);
        assert!(matches!(&r, Err(OpenError::Io(m)) if m.starts_with("Permission denied")), "{:?}", r.err());
        assert!(!ro.join("pages").exists());
    }
}

/// `Store::open` reads `store.json`: one that can't be read (its mode) is
/// refused with that error, and nothing is written beside it.
#[test]
fn an_unreadable_store_record_is_refused_and_left() {
    if !modes_bind() {
        return;
    }
    let t = Tmp::new("store-unread");
    let h = hand();
    drop(open(&t, &h));
    let root = t.0.join("pages");
    let names = || -> Vec<std::ffi::OsString> {
        let mut v: Vec<_> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name()).collect();
        v.sort();
        v
    };
    let before = names();
    chmod(&root.join(STORE), 0o000);
    let r = Store::open(&t.0, None, Arc::new(h.clone()), None);
    chmod(&root.join(STORE), 0o600);
    assert!(matches!(&r, Err(OpenError::Io(m)) if m.starts_with("Permission denied")), "{:?}", r.err());
    assert_eq!(names(), before);
}

mod first_open;

/// A record whose read says what it is (a link, a folder, over 1 MiB) is
/// unreadable for good, as bad JSON is (§1.4's table): the page is damaged
/// and the record set aside, and the check passes. Never an error that
/// fails every check while the record stands (a mutant of R2a.1b's wider
/// pass: `says_what_it_is` lived since R1b).
#[test]
fn a_record_that_says_what_it_is_is_unreadable_for_good() {
    for form in ["link", "folder", "large"] {
        let t = Tmp::new("says");
        let h = hand();
        setup(&t, &h);
        let root = t.0.join("pages");
        let page = root.join("a").join(PAGE);
        let real = std::fs::read(&page).unwrap();
        std::fs::remove_file(&page).unwrap();
        match form {
            "link" => {
                let elsewhere = t.0.join("elsewhere.json");
                std::fs::write(&elsewhere, &real).unwrap();
                std::os::unix::fs::symlink(&elsewhere, &page).unwrap();
            }
            "folder" => std::fs::create_dir(&page).unwrap(),
            _ => std::fs::write(&page, vec![b' '; 1024 * 1024 + 1]).unwrap(),
        }
        std::fs::remove_file(root.join(INDEX)).unwrap();
        let s = Store::open(&t.0, None, Arc::new(h.clone()), None).unwrap_or_else(|e| panic!("{form}: {e:?}"));
        assert_eq!(s.entry(&pid("a")).unwrap().state, State::Damaged, "{form}");
        assert!(tree(&root.join("a")).keys().any(|k| k.starts_with("page.json.bad.")), "{form}: not set aside");
        assert!(!page.exists() && page.symlink_metadata().is_err(), "{form}: still in place");
    }
}

/// An unsupported folder's incarnation for its delete, from its records
/// as the row's (§1.4): a newer identity record that names this folder
/// says it alone, with no page record beside it; one that names another
/// folder says nothing here, and the page record that names this one does.
/// Either way the user's delete is held to it, and goes through.
#[test]
fn an_unsupported_folder_is_deleted_by_the_incarnation_that_names_it() {
    for case in ["only its identity", "an identity of another folder"] {
        let t = Tmp::new("newer-ident");
        let h = hand();
        setup(&t, &h);
        let root = t.0.join("pages");
        let (x, y) = (Inc::mint([7; 12]), Inc::mint([8; 12]));
        let dir = root.join("a");
        match case {
            "only its identity" => {
                std::fs::write(dir.join(IDENT), json!({ "format": 2, "id": "a", "inc": x }).to_string()).unwrap();
                std::fs::remove_file(dir.join(PAGE)).unwrap();
            }
            _ => {
                std::fs::write(dir.join(IDENT), json!({ "format": 2, "id": "z", "inc": y }).to_string()).unwrap();
                std::fs::write(dir.join(PAGE), json!({ "format": 2, "id": "a", "inc": x, "rows": [] }).to_string()).unwrap();
            }
        }
        std::fs::remove_file(dir.join(SAVED)).unwrap();
        let mut s = open(&t, &h);
        let e = s.entry(&pid("a")).unwrap().clone();
        assert_eq!((e.state, e.inc), (State::Unsupported(2), Some(x)), "{case}");
        s.delete(&pid("a"), By::User, None).unwrap_or_else(|e| panic!("{case}: {e:?}"));
        assert!(s.entry(&pid("a")).is_none(), "{case}");
        assert_eq!(s.gone_of(&x).map(|g| g.id.clone()), Some(pid("a")), "{case}");
        assert!(s.gone_of(&y).is_none(), "{case}");
    }
}

/// The page record names the folder's incarnation where the identity
/// record doesn't (§1.4): read at the delete, an identity record that
/// became unreadable, or names another folder, leaves the format-1 page
/// record that names this one to say it, and the delete goes through; a
/// page record of another folder says nothing, and it is refused (a mutant
/// of R2a.1b's wider pass).
#[test]
fn a_delete_reads_the_incarnation_from_the_page_record_that_names_it() {
    for (ident, page_of_a, deleted) in [("not json", true, true), ("another's", true, true), ("not json", false, false)] {
        let t = Tmp::new("delete-page-inc");
        let h = hand();
        setup(&t, &h);
        let root = t.0.join("pages");
        let mut s = open(&t, &h);
        let inc = s.entry(&pid("a")).unwrap().inc.unwrap();
        let dir = root.join("a");
        match ident {
            "not json" => std::fs::write(dir.join(IDENT), "not json").unwrap(),
            _ => {
                let (other, _) = made("z", "Z", 9);
                std::fs::write(dir.join(IDENT), serde_json::to_vec(&other).unwrap()).unwrap();
            }
        }
        if !page_of_a {
            let (_, other) = made("z", "Z", 1);
            std::fs::write(dir.join(PAGE), other.to_vec()).unwrap();
        }
        let r = s.delete(&pid("a"), By::User, None);
        let case = format!("{ident}, a's page record: {page_of_a}");
        assert_eq!(r.is_ok(), deleted, "{case}: {r:?}");
        assert_eq!(s.gone_of(&inc).is_some(), deleted, "{case}");
        assert_eq!(dir.exists(), !deleted, "{case}");
    }
}

/// The index is a cache taken only whole and as this store's (§1.4): this
/// store's, of format 1 and up to 4 MiB, is taken, and the start reads no
/// folder; another store's, or another format's, is not, and the start
/// reads every folder (mutants of R2a.1b's wider pass: the limit read as
/// 5 KiB, and `||` as `&&`). The limit read as about 1 MiB is
/// [`a_large_index_is_taken_up_to_4_mib_and_the_start_reads_no_record`]'s.
#[test]
fn the_index_is_taken_only_as_this_stores() {
    let t = Tmp::new("index-taken");
    let h = hand();
    let mut s = open(&t, &h);
    for n in 0..12u8 {
        let (i, p) = made(&format!("p{n:02}"), "P", n + 1);
        s.create(&i, &p).unwrap();
    }
    let other = StoreId::mint([9; 16]);
    assert_ne!(s.id(), &other);
    drop(s);
    let index = t.0.join("pages").join(INDEX);
    let whole = std::fs::read(&index).unwrap();
    assert!(whole.len() > 5 * 1024, "{}", whole.len());
    assert_eq!(open(&t, &h).hashes(), 0, "this store's index wasn't taken");
    for (key, value) in [("store", json!(other)), ("format", json!(2))] {
        let mut v: Value = serde_json::from_slice(&whole).unwrap();
        v[key] = value;
        std::fs::write(&index, serde_json::to_vec(&v).unwrap()).unwrap();
        assert_eq!(open(&t, &h).hashes(), 12, "{key}: another's index was taken");
    }
}

/// The identity record lost beside a valid page record (§1.4's table): the
/// page is live at once, as the check found it. Its entry has its title,
/// its page record stays where it is, and its first read answers, with an
/// identity written from the page record's spare copy (mutants of R2a.1b's
/// wider pass: a page record set aside, a row with no summary, and an
/// entry with no fingerprint, each healed only by a later check).
#[test]
fn a_page_whose_identity_is_rebuilt_reads_at_once() {
    for lost in ["missing", "not json"] {
        let t = Tmp::new("ident-rebuilt");
        let h = hand();
        setup(&t, &h);
        let dir = t.0.join("pages").join("a");
        let page = std::fs::read(dir.join(PAGE)).unwrap();
        match lost {
            "missing" => std::fs::remove_file(dir.join(IDENT)).unwrap(),
            _ => std::fs::write(dir.join(IDENT), "not json").unwrap(),
        }
        let mut s = open(&t, &h);
        let e = s.entry(&pid("a")).unwrap().clone();
        assert_eq!(e.state, State::Live, "{lost}");
        assert_eq!(e.summary.as_ref().map(|s| s.title.as_str()), Some("A"), "{lost}");
        assert_eq!(std::fs::read(dir.join(PAGE)).unwrap(), page, "{lost}: the page record was moved");
        let c = s.read(&pid("a")).unwrap_or_else(|u| panic!("{lost}: {u:?}"));
        assert_eq!(c.page.title, "A", "{lost}");
        assert!(matches!(c.ident.created, Created::Lost), "{lost}");
    }
}

/// A row of the index whose fingerprint isn't 64 lowercase hex digits (cut
/// short, in capitals, or with a byte that isn't ASCII where a digit
/// should be), or whose stat isn't four numbers, is no row: its folder is
/// read again at the start, and nothing panics on it (mutants of R2a.1b's
/// wider pass: three of them indexed or sliced such a value, and panicked).
#[test]
fn an_index_row_that_doesnt_read_is_read_again() {
    let t = Tmp::new("bad-fp");
    let h = hand();
    setup(&t, &h);
    drop(open(&t, &h));
    let index = t.0.join("pages").join(INDEX);
    let whole: Value = serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
    let row_a = |v: &Value| v["pages"].as_array().unwrap().iter().position(|r| r["id"] == "a").unwrap();
    let fp = whole["pages"][row_a(&whole)]["fp"].as_str().unwrap().to_string();
    assert_eq!(fp.len(), 64);
    assert_ne!(fp.to_uppercase(), fp);
    let stat = whole["pages"][row_a(&whole)]["stats"][0].clone();
    assert_eq!(stat.as_array().map(Vec::len), Some(4), "{stat}");
    // The identity record's stat cut to three numbers, the others as kept.
    let mut stats = whole["pages"][row_a(&whole)]["stats"].clone();
    stats[0] = json!(stat.as_array().unwrap()[..3]);
    let bad = [fp[..63].to_string(), fp.to_uppercase(), format!("a\u{e9}{}", &fp[3..])].map(|f| ("fp", json!(f)));
    for (key, bad) in bad.into_iter().chain([("stats", stats)]) {
        let mut v = whole.clone();
        let i = row_a(&v);
        v["pages"][i][key] = bad.clone();
        std::fs::write(&index, serde_json::to_vec(&v).unwrap()).unwrap();
        let s = open(&t, &h);
        assert_eq!(s.hashes(), 1, "{bad}: its folder wasn't read again");
        assert_eq!(s.entry(&pid("a")).unwrap().state, State::Live, "{bad}");
    }
}

/// An unsupported folder (a newer `saved.json`) with no identity record:
/// its incarnation is its format-1 page record's when that names the
/// folder, and none when it names another; the newer record's says nothing
/// here (§1.4; a mutant of R2a.1b's wider pass).
#[test]
fn an_unsupported_folders_page_record_names_it_or_nothing() {
    for (of, named) in [("a", true), ("z", false)] {
        let t = Tmp::new("unsupported-page");
        let h = hand();
        setup(&t, &h);
        let dir = t.0.join("pages").join("a");
        let (_, p) = made(of, "P", 5);
        std::fs::write(dir.join(PAGE), p.to_vec()).unwrap();
        std::fs::remove_file(dir.join(IDENT)).unwrap();
        std::fs::write(dir.join(SAVED), json!({ "format": 2, "id": "a", "inc": Inc::mint([6; 12]), "kept": {} }).to_string()).unwrap();
        let s = open(&t, &h);
        let e = s.entry(&pid("a")).unwrap();
        assert_eq!((e.state.clone(), e.inc), (State::Unsupported(2), named.then(|| Inc::mint([5; 12]))), "{of}");
    }
}

/// A store at rest is taken whole from its index at the next start (§1.4):
/// a page a conversation wrote last, one the user did (restored), a
/// damaged page and an unsupported one. No record of any is read and no
/// fingerprint computed (mutants of R2a.1b's wider pass: rows of the user's
/// writer, and unsupported rows, were read again each start).
#[test]
fn a_store_at_rest_is_taken_whole_from_its_index() {
    let t = Tmp::new("at-rest");
    let h = hand();
    let b = setup(&t, &h);
    let mut s = open(&t, &h);
    s.restore(&b).unwrap();
    for (id, n) in [("c", 3), ("d", 4)] {
        let (i, p) = made(id, id, n);
        s.create(&i, &p).unwrap();
    }
    drop(s);
    let root = t.0.join("pages");
    std::fs::write(root.join("c").join(PAGE), "not json").unwrap();
    let inc = Inc::mint([4; 12]);
    std::fs::write(root.join("d").join(SAVED), json!({ "format": 2, "id": "d", "inc": inc, "kept": {} }).to_string()).unwrap();
    let s = open(&t, &h);
    let states: Vec<(String, State)> = s.entries().map(|e| (e.id.to_string(), e.state.clone())).collect();
    assert_eq!(
        states,
        [("a", State::Live), ("b", State::Live), ("c", State::Damaged), ("d", State::Unsupported(2))].map(|(i, s)| (i.to_string(), s))
    );
    assert!(matches!(s.entry(&pid("b")).unwrap().summary.as_ref().unwrap().writer.who, Who::User));
    drop(s);
    let reads = Arc::new(Mutex::new(Vec::new()));
    let r = reads.clone();
    let s = open_with(
        &t,
        &h,
        Box::new(move |step, p| {
            if step == Step::Read {
                r.lock().unwrap().push(p.to_path_buf());
            }
            None
        }),
    );
    let read: Vec<PathBuf> = reads.lock().unwrap().iter().filter(|p| p.parent().and_then(Path::parent) == Some(&root)).cloned().collect();
    assert_eq!(read, Vec::<PathBuf>::new(), "a record was read again");
    assert_eq!(s.hashes(), 0);
    assert_eq!(s.entries().count(), 4);
}

/// The index is taken whole up to 4 MiB, at any size below it (§1.4), and
/// a cache that isn't taken is not the same start: a row taken from it
/// whose stats match answers without its folder being read, so a start
/// that took it succeeds where one that reads every folder fails on a read
/// that fails (Shady's P3-1 on #23: the limit cut to `4 + 1024 * 1024`
/// bytes was called equivalent, and isn't). Here the index is large by its
/// rows (24 pages, each owner's folder 4,096 bytes at its widest escaping),
/// then padded to exactly 4 MiB, then one byte past it. Up to 4 MiB it is
/// taken: no record is read and no fingerprint computed, and a page record
/// whose read fails with EIO is never reached, so the store opens. Past it
/// every record is read, and that read fails the open.
#[test]
fn a_large_index_is_taken_up_to_4_mib_and_the_start_reads_no_record() {
    const MAX: usize = 4 * 1024 * 1024;
    const PAGES: u8 = 24;
    let t = Tmp::new("index-large");
    let h = hand();
    let mut s = open(&t, &h);
    let cwd: String = format!("/{}", "\u{1}".repeat(CWD_MAX - 1));
    let owner = Owner { conv: conv("s1"), cwd: cwd.clone(), cwd_given: cwd };
    for n in 0..PAGES {
        let (i, p) = made(&format!("p{n:02}"), "P", n + 1);
        s.create(&Ident { owner: owner.clone(), ..i }, &Page { owner: owner.clone(), ..p }).unwrap();
    }
    drop(s);
    let root = t.0.join("pages");
    let index = root.join(INDEX);
    let natural = std::fs::read(&index).unwrap();
    assert!((1024 * 1024 + 5..MAX).contains(&natural.len()), "the index is {} bytes", natural.len());
    let padded = |len: usize| {
        let mut b = natural.clone();
        b.resize(len, b' ');
        b
    };
    let records = |p: &Path| [IDENT, PAGE, SAVED].iter().any(|r| p.file_name().is_some_and(|n| n == *r));
    let failing = root.join("p07").join(PAGE);
    let before = tree(&root.join("p07"));
    for (bytes, taken) in [(natural.clone(), true), (padded(MAX), true), (padded(MAX + 1), false)] {
        let case = format!("an index of {} bytes", bytes.len());
        // Fault-free: the records read, and the fingerprints computed.
        std::fs::write(&index, &bytes).unwrap();
        let reads = Arc::new(AtomicUsize::new(0));
        let n = reads.clone();
        let s = open_with(
            &t,
            &h,
            Box::new(move |step, p| {
                if step == Step::Read && records(p) {
                    n.fetch_add(1, Ordering::SeqCst);
                }
                None
            }),
        );
        // Past the limit, each folder's three records are read (one isn't
        // there: `saved.json`), and each folder's fingerprint computed.
        let want = if taken { (0, 0) } else { (usize::from(PAGES) * 3, u64::from(PAGES)) };
        assert_eq!((reads.load(Ordering::SeqCst), s.hashes()), want, "{case}: (records read, fingerprints)");
        assert_eq!(s.entries().count(), usize::from(PAGES), "{case}");
        drop(s);
        // One page record whose read fails.
        std::fs::write(&index, &bytes).unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let on = Arc::new(std::sync::atomic::AtomicBool::new(true));
        match Store::open(&t.0, None, Arc::new(h.clone()), Some(eio_reading(failing.clone(), on, hits.clone()))) {
            Ok(s) => {
                assert!(taken, "{case}: the store opened past a record it couldn't read");
                assert_eq!((hits.load(Ordering::SeqCst), s.hashes()), (0, 0), "{case}");
                assert_eq!(s.entry(&pid("p07")).map(|e| e.state.clone()), Some(State::Live), "{case}");
            }
            Err(e) => {
                assert!(!taken, "{case}: the store didn't open (the index wasn't taken, and a record's read failed): {e:?}");
                assert_eq!(hits.load(Ordering::SeqCst), 1, "{case}: {e:?}");
                assert!(matches!(&e, OpenError::Io(m) if m.contains("p07")), "{case}: {e:?}");
            }
        }
        assert_eq!(tree(&root.join("p07")), before, "{case}: the page's records changed");
    }
}
