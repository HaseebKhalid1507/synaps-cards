//! A removal for good that the check starts itself (§1.10: a record past
//! its 30 days) and that can't finish (Shady, #22 Round 1, P2-1). X is
//! deleted and past its days, P live, and F a fault that lasts on X's
//! removal: at step 2 (`.trash/<x>/` removed) or step 3 (its record
//! removed: at 30 days every horizon has ended, so no marker is left). The
//! check that commits X's removal fails with what failed, as every check
//! that meets a journal it can't finish does: it stays owed, and the write
//! it was admitting doesn't run.

use cards_spec::page::GONE_MS;
use cards_spec::page::record::GoneState;

use super::admission::{snapshot, store_dir};
use super::paths::{at, did_nothing, gone_n, names_gone, since, tool_did_nothing, trash_dir};
use super::*;
use crate::page::keep_once;

/// Where F falls in X's removal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    /// Step 2: `.trash/<x>/` can't be removed.
    Two,
    /// Step 3: X's record can't be removed, its folder already gone.
    Three,
}

const BOTH: [At; 2] = [At::Two, At::Three];

/// P live, X deleted by the user; then 30 days and a moment pass with
/// nothing run, so X is past its days and the expiry is due; then F, on
/// X's removal from now on.
struct Expired {
    l: L,
    c: Client,
    f: Stuck,
    /// P's version and incarnation.
    ver: String,
    p: String,
    x: String,
    /// `gone_n` and the feed's place before the expiry.
    n: u64,
    boot: Value,
    seq: u64,
}

fn expired(at_: At) -> Expired {
    let f = Stuck::default();
    let mut l = served_with(LIMITS, Some(f.hook()));
    let mut c = l.conn();
    let ver = l.make("p");
    let p = l.inc("p");
    l.make("x");
    let x = l.inc("x");
    c.ok("pages.trash", json!({ "inc": x }));
    let n = gone_n(&mut c);
    let (boot, seq) = at(&mut c);
    l.clock.pass(GONE_MS + 1);
    match at_ {
        At::Two => f.arm(Step::Remove, &format!("/.trash/{x}"), None),
        At::Three => f.arm(Step::Remove, &format!("/.gone/{x}.json"), None),
    }
    Expired { l, c, f, ver, p, x, n, boot, seq }
}

impl Expired {
    fn page_p(&self) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
        snapshot(&store_dir(&self.l).join("p"))
    }

    /// X as F leaves it: `purging`, still one of `gone_n`, no deleted row.
    fn purging(&mut self, what: &str) {
        assert_eq!(self.l.state_of(&self.x), Some(GoneState::Purging), "{what}: X's removal isn't committed");
        assert_eq!(gone_n(&mut self.c), self.n, "{what}: X isn't one of gone_n");
        let g = self.c.ok("pages.gone", json!({ "limit": 64 }));
        assert!(g["gone"].as_array().unwrap().iter().all(|r| r["inc"] != self.x), "{what}: X is a deleted row: {g}");
    }

    /// While F lasts, each tick's check runs, meets X's removal again and
    /// fails: X stays `purging`, and nothing more is counted.
    fn ticks_with_f(&mut self, what: &str) {
        let s = self.l.shared();
        let (_, seq) = at(&mut self.c);
        for tick in 1..=3 {
            let (k, hits) = (self.l.checks(), self.f.hits());
            assert!(keep_once(&s, Some(7)));
            assert_eq!(self.l.checks(), k + 1, "{what}: tick {tick} ran no check, F still there");
            assert!(self.f.hits() > hits, "{what}: tick {tick} didn't try X's removal again");
            self.purging(what);
        }
        assert!(since(&mut self.c, &self.boot, seq).is_empty(), "{what}: counted with F still there");
    }

    /// F gone: the next tick's check finishes X's removal (no record, no
    /// folder), the feed counts it, and `gone_n` is one less; the tick
    /// after runs none.
    fn ticks_without_f(&mut self, what: &str) {
        let s = self.l.shared();
        let (_, seq) = at(&mut self.c);
        self.f.disarm();
        let k = self.l.checks();
        assert!(keep_once(&s, Some(7)));
        assert_eq!(self.l.checks(), k + 1, "{what}: the tick with F gone ran no check");
        assert_eq!(self.l.state_of(&self.x), None, "{what}: X's record is still there");
        assert!(!trash_dir(&self.l, &self.x).exists(), "{what}: X's folder is still there");
        assert!(names_gone(&since(&mut self.c, &self.boot, seq), &self.x), "{what}: the finish isn't counted");
        assert_eq!(gone_n(&mut self.c), self.n - 1, "{what}");
        assert!(keep_once(&s, Some(7)));
        assert_eq!(self.l.checks(), k + 1, "{what}: a check ran with nothing owed or due");
    }
}

/// The keeper's own tick starts X's removal: its check commits it, F fails
/// it, and the check fails. The commit is counted; the check is owed, so
/// each tick runs it again while F lasts, and the first without F finishes
/// X and counts that. P is never touched.
#[test]
fn an_expiry_that_cant_finish_fails_the_keepers_check_until_it_does() {
    for at_ in BOTH {
        let what = &format!("{at_:?}");
        let mut e = expired(at_);
        let page = e.page_p();
        let s = e.l.shared();
        let k = e.l.checks();
        assert!(keep_once(&s, Some(7)));
        assert_eq!(e.l.checks(), k + 1, "{what}: the due check didn't run");
        assert!(e.f.hits() > 0, "{what}: F wasn't met");
        e.purging(what);
        let first = since(&mut e.c, &e.boot, e.seq);
        assert!(names_gone(&first, &e.x), "{what}: the commit isn't counted: {first:?}");
        e.ticks_with_f(what);
        e.ticks_without_f(what);
        assert_eq!(e.page_p(), page, "{what}: P changed");
        assert_eq!(e.l.state_of(&e.p), None, "{what}");
    }
}

/// A write's admission starts X's removal: its check commits it, F fails
/// it, and the check fails, so the write doesn't run (§1.10: the store
/// writes nothing past a journal it can't finish). From the tool, a change
/// of P: §1.4's refusal, P's record as it was, no receipt. From the lane, a
/// trash of P: A3, P live. The commit is counted, the keeper retries at
/// each tick while F lasts and finishes X without it, and the write sent
/// again then runs.
#[test]
fn an_expiry_that_cant_finish_admits_no_write() {
    for at_ in BOTH {
        for by in ["tool", "lane"] {
            let what = &format!("{at_:?}, {by}");
            let mut e = expired(at_);
            let page = e.page_p();
            let change = json!({ "page": "p", "base": e.ver, "title": "P2" });
            let k = e.l.checks();
            if by == "tool" {
                let r = e.l.call(change.clone());
                tool_did_nothing(&r, what);
            } else {
                let r = e.c.err("pages.trash", json!({ "inc": e.p }));
                did_nothing(&r, what);
            }
            assert_eq!(e.l.checks(), k + 1, "{what}: the write's check didn't run");
            assert!(e.f.hits() > 0, "{what}: F wasn't met");
            assert_eq!(e.page_p(), page, "{what}: the write ran past X's removal");
            assert_eq!(e.l.state_of(&e.p), None, "{what}: P has a deletion record");
            e.purging(what);
            let first = since(&mut e.c, &e.boot, e.seq);
            assert!(names_gone(&first, &e.x), "{what}: the commit isn't counted: {first:?}");
            assert!(first.iter().all(|r| r["inc"] != e.p), "{what}: P is named: {first:?}");
            e.ticks_with_f(what);
            e.ticks_without_f(what);
            assert_eq!(e.page_p(), page, "{what}: P changed with no write");
            if by == "tool" {
                let r = e.l.call(change).unwrap();
                assert!(r.starts_with("ok p r2"), "{what}: {r}");
                assert!(!r.contains("already applied"), "{what}: {r}");
            } else {
                e.c.ok("pages.trash", json!({ "inc": e.p }));
                assert_eq!(e.l.state_of(&e.p), Some(GoneState::Gone), "{what}");
            }
        }
    }
}
