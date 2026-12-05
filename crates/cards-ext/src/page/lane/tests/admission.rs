//! A write from the socket is admitted as the tool's is (Shady, #21 Round
//! 1, P2-1 and P2-2): under the owner's lock, the proven parent read again
//! (§1.3), then the check (§1.4), before any state is read for it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cards_spec::page::record::GoneState;
use cards_spec::page::{MARKERS_MAX, REPLAY_HORIZON_MS};

use super::*;
use crate::page::store::Fault;

/// Every file and folder under `dir`, with each file's bytes: what a
/// refused write must leave exactly as it was.
pub(super) fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut out = BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            let m = std::fs::symlink_metadata(&p).unwrap();
            if m.is_dir() {
                out.insert(p.clone(), None);
                todo.push(p);
            } else {
                out.insert(p.clone(), Some(std::fs::read(&p).unwrap()));
            }
        }
    }
    out
}

pub(super) fn store_dir(l: &L) -> PathBuf {
    l.tmp.0.join(".synaps-cli/pages")
}

impl L {
    /// The lane handed to the owner, as `open` does outside tests: it is
    /// then the owner's to stop.
    pub(super) fn lane_to_owner(&mut self) -> Arc<Counts> {
        let lane = self.lane.take().unwrap();
        let counts = lane.counts.clone();
        self.shared().own.lock().unwrap().lane = Some(lane);
        counts
    }

    fn gone(&self) -> bool {
        self.shared().own.lock().unwrap().gone
    }

    pub(super) fn state_of(&self, inc: &str) -> Option<GoneState> {
        let inc = Inc::parse(inc).unwrap();
        self.pages.as_ref().unwrap().with_store(|s| s.gone_of(&inc).map(|g| g.state)).unwrap()
    }
}

/// A page `a` live and a page `b` deleted (the user's), served by the
/// owner's lane: their incarnations.
fn a_live_b_deleted(l: &mut L, c: &mut Client) -> (String, String) {
    l.make("a");
    l.make("b");
    let (a, b) = (l.inc("a"), l.inc("b"));
    c.ok("pages.trash", json!({ "inc": b }));
    (a, b)
}

/// The parent gone and no keeper round since: a socket trash, restore or
/// purge is refused under the lock, and nothing of the store changes.
/// Pages close for good: the store is let go (its lock with it), the lane
/// stops, the path goes, and this connection ends.
#[test]
fn a_socket_write_after_the_parent_is_gone_is_refused_and_closes_pages() {
    for method in ["pages.trash", "pages.restore", "pages.purge"] {
        let mut l = served();
        let mut c = l.conn();
        let (a, b) = a_live_b_deleted(&mut l, &mut c);
        l.lane_to_owner();
        let before = snapshot(&store_dir(&l));
        l.parent.store(8, Ordering::SeqCst);
        let inc = if method == "pages.trash" { &a } else { &b };
        let e = c.err(method, json!({ "inc": inc }));
        assert_eq!(code(&e), "unavailable", "{method}: {e}");
        assert!(e["message"].as_str().unwrap().contains("daemon that started this process is gone"), "{method}: {e}");
        assert_eq!(snapshot(&store_dir(&l)), before, "{method} changed the store");
        assert!(l.gone(), "{method}: pages aren't closed");
        assert!(l.pages.as_ref().unwrap().with_store(|_| ()).is_none(), "{method}: the store is still held");
        until("the lane stops and its path goes", || !l.sock().exists());
        assert!(c.closed(), "{method}: the connection is still served");
        // The lock is let go: another owner opens the same store.
        let other = Store::open(&l.tmp.0.join(".synaps-cli"), None, Arc::new(l.clock.clone()), None);
        assert!(other.is_ok(), "{method}: {:?}", other.err());
        // A read on a connection made before the stop finished, or the
        // tool: closed too.
        let r = l.call(make("c", "C"));
        assert!(r.is_err_and(|m| m.contains("daemon has stopped")), "{method}");
    }
}

/// A socket write queued behind the owner's lock while the parent goes is
/// checked once it has the lock: refused, and nothing changes.
#[test]
fn a_socket_write_queued_while_the_parent_goes_is_refused() {
    let mut l = served();
    let mut c = l.conn();
    let (a, _) = a_live_b_deleted(&mut l, &mut c);
    let counts = l.lane_to_owner();
    let before = snapshot(&store_dir(&l));
    let shared = l.shared();
    let held = shared.own.lock().unwrap();
    let line = format!("{}\n", json!({ "id": 7, "method": "pages.trash", "params": { "inc": a } }));
    let read0 = counts.read.load(Ordering::SeqCst);
    c.send(&line);
    until("the request is read", || counts.read.load(Ordering::SeqCst) >= read0 + line.len());
    // At the lock now, or about to be.
    std::thread::sleep(Duration::from_millis(100));
    l.parent.store(8, Ordering::SeqCst);
    drop(held);
    let r = c.reply();
    assert_eq!(r["id"], 7, "{r}");
    assert!(r.get("error").is_some(), "the write went through: {r}");
    assert_eq!(code(&r["error"]), "unavailable", "{r}");
    assert_eq!(snapshot(&store_dir(&l)), before);
    assert!(l.gone());
}

/// A one-shot fault: armed with a step and the end of its path, the next
/// such step fails with EIO, once.
#[derive(Clone, Default)]
struct Trap(Arc<Mutex<Option<(Step, String)>>>);

impl Trap {
    fn hook(&self) -> Hook {
        let t = self.0.clone();
        Box::new(move |step, p| {
            let mut armed = t.lock().unwrap();
            match &*armed {
                Some((s, end)) if *s == step && p.to_string_lossy().ends_with(end.as_str()) => {
                    *armed = None;
                    Some(Fault::Errno(libc::EIO))
                }
                _ => None,
            }
        })
    }

    fn arm(&self, step: Step, end: &str) {
        *self.0.lock().unwrap() = Some((step, end.to_string()));
    }

    fn sprung(&self) -> bool {
        self.0.lock().unwrap().is_none()
    }
}

fn trapped() -> (L, Trap) {
    let trap = Trap::default();
    let l = served_with(LIMITS, Some(trap.hook()));
    (l, trap)
}

fn rev_of(l: &L, id: &str) -> Option<u32> {
    l.pages.as_ref().unwrap().with_store(|s| s.read_page(&PageId::parse(id).unwrap()).unwrap().map(|p| p.rev)).unwrap()
}

/// A restore whose page record failed after its commit (the folder is back
/// under its id; the record still says `restoring`): sent again, the check
/// finishes it first, and the answer is its row, one revision on, the
/// record gone. Nothing runs the check between the two but the second
/// write itself.
#[test]
fn a_restore_left_unfinished_is_finished_when_sent_again() {
    let (mut l, trap) = trapped();
    let mut c = l.conn();
    l.make("a");
    let inc = l.inc("a");
    c.ok("pages.trash", json!({ "inc": inc }));
    trap.arm(Step::Rename, "/a/page.json");
    let e = c.err("pages.restore", json!({ "inc": inc }));
    assert!(trap.sprung());
    assert_eq!(l.state_of(&inc), Some(GoneState::Restoring));
    // Committed, and not finished: said so (§1.10, rule 10).
    assert_eq!(e["committed"], true, "{e}");
    assert!(store_dir(&l).join("a").is_dir());
    let r = c.ok("pages.restore", json!({ "inc": inc }));
    assert_eq!((r["inc"].clone(), r["rev"].clone(), r["state"].clone()), (json!(inc), json!(2), json!("live")), "{r}");
    assert_eq!(l.state_of(&inc), None, "the record is left");
    assert_eq!(rev_of(&l, "a"), Some(2));
    // Once: sent a third time, the same row.
    assert_eq!(c.ok("pages.restore", json!({ "inc": inc })), r);
    // The first answer said what to do: send it again.
    assert_eq!(code(&e), "unavailable", "{e}");
    assert!(e["message"].as_str().unwrap().contains("Sent again"), "{e}");
}

/// The same unfinished restore, then a purge of it: the check finishes the
/// restore first, so the page is live and the purge is refused. Its
/// journal isn't taken for a purge's, and the folder stays.
#[test]
fn a_purge_after_an_unfinished_restore_finds_the_page_live() {
    let (mut l, trap) = trapped();
    let mut c = l.conn();
    l.make("a");
    let inc = l.inc("a");
    c.ok("pages.trash", json!({ "inc": inc }));
    trap.arm(Step::Rename, "/a/page.json");
    c.err("pages.restore", json!({ "inc": inc }));
    let e = c.err("pages.purge", json!({ "inc": inc }));
    assert_eq!(code(&e), "not_allowed", "{e}");
    assert_eq!(l.state_of(&inc), None);
    assert_eq!(rev_of(&l, "a"), Some(2));
    let ix = c.ok("pages.index", Value::Null);
    assert_eq!((ix["pages"][0]["inc"].clone(), ix["pages"][0]["state"].clone()), (json!(inc), json!("live")), "{ix}");
}

/// A trash whose move failed after its commit (the folder still under its
/// id, the record `deleting`): `unavailable`, `committed: true`, never its
/// row (Shady, Revision 3.5: the first answer is the one a desk takes).
/// Sent again, the check moves it first; the answer is its row, the folder
/// in the trash, the record `gone`.
#[test]
fn a_trash_left_unfinished_is_finished_when_sent_again() {
    let (mut l, trap) = trapped();
    let mut c = l.conn();
    l.make("a");
    let inc = l.inc("a");
    trap.arm(Step::Rename, &format!("/.trash/{inc}"));
    let e = c.err("pages.trash", json!({ "inc": inc }));
    assert_eq!((code(&e), e["committed"].clone()), ("unavailable", json!(true)), "{e}");
    assert!(trap.sprung());
    assert_eq!(l.state_of(&inc), Some(GoneState::Deleting));
    assert!(store_dir(&l).join("a").is_dir());
    let t2 = c.ok("pages.trash", json!({ "inc": inc }));
    assert_eq!((t2["inc"].clone(), t2["id"].clone()), (json!(inc), json!("a")), "{t2}");
    assert_eq!(l.state_of(&inc), Some(GoneState::Gone));
    assert!(!store_dir(&l).join("a").exists());
    assert!(store_dir(&l).join(".trash").join(&inc).is_dir());
}

/// A purge whose removal failed after its commit (the record `purging`):
/// `unavailable` with `committed: true`, never `{removed: true}` with its
/// files still there (§1.10). Sent again, it is finished; the folder goes,
/// and a marker is left (its create receipt is inside the horizon).
#[test]
fn a_purge_left_unfinished_is_finished_when_sent_again() {
    let (mut l, trap) = trapped();
    let mut c = l.conn();
    l.make("a");
    let inc = l.inc("a");
    c.ok("pages.trash", json!({ "inc": inc }));
    trap.arm(Step::Remove, &format!("/.trash/{inc}"));
    let e = c.err("pages.purge", json!({ "inc": inc }));
    assert_eq!((code(&e), e["committed"].clone()), ("unavailable", json!(true)), "{e}");
    assert!(trap.sprung());
    assert_eq!(l.state_of(&inc), Some(GoneState::Purging));
    assert!(store_dir(&l).join(".trash").join(&inc).is_dir());
    assert_eq!(c.ok("pages.purge", json!({ "inc": inc })), json!({ "removed": true }));
    assert_eq!(l.state_of(&inc), Some(GoneState::Purged));
    assert!(!store_dir(&l).join(".trash").join(&inc).exists());
}

/// Every place held by markers whose horizons have since ended: the
/// purge's check lets them go first, so the purge goes on (never
/// `overloaded` with `in_ms: 0`).
#[test]
fn a_purge_at_the_cap_of_ended_markers_goes_on() {
    let mut l = served();
    let mut c = l.conn();
    for i in 0..MARKERS_MAX {
        let id = format!("m{i}");
        l.make(&id);
        let inc = l.inc(&id);
        c.ok("pages.trash", json!({ "inc": inc }));
        assert_eq!(c.ok("pages.purge", json!({ "inc": inc })), json!({ "removed": true }), "{i}");
    }
    l.make("last");
    let inc = l.inc("last");
    c.ok("pages.trash", json!({ "inc": inc }));
    assert_eq!(l.pages.as_ref().unwrap().with_store(|s| s.places()).unwrap(), MARKERS_MAX);
    // Every marker's horizon ends; the deleted page's own too.
    l.clock.pass(REPLAY_HORIZON_MS + 1);
    let r = c.ask("pages.purge", json!({ "inc": inc }));
    assert_eq!(r["result"], json!({ "removed": true }), "{r}");
    assert_eq!(l.pages.as_ref().unwrap().with_store(|s| s.places()).unwrap(), 0);
}
