//! The survivors of the mutation pass at `d937995` that Shady ruled not
//! equivalent (#21 Round 1, P3-1), each pinned through a test's seam.

use super::*;

/// A look at the socket's path that fails (an I/O error, not an absence)
/// binds nothing: it is never taken for "nothing there".
#[test]
fn a_failed_look_at_the_path_binds_nothing() {
    let l = unbound(None);
    let mut c = cfg(LIMITS);
    c.look_fails = Some(libc::EIO);
    let r = l.bind(c);
    assert!(matches!(&r, Err(Dormant(w)) if w.contains("Input/output error")), "{:?}", r.err());
    assert!(std::fs::symlink_metadata(l.sock()).is_err(), "bound after a failed look");
    // Its lock is let go: the next bind, its look whole, serves.
    let mut l = l;
    l.lane = Some(l.bind(cfg(LIMITS)).unwrap());
    assert_eq!(l.conn().ok("info", Value::Null)["service"], "synaps-pages");
}

/// A read that was interrupted, or would block, is tried again: the
/// request behind it is answered.
#[test]
fn an_interrupted_read_is_tried_again() {
    let l = unbound(None);
    let c = cfg(LIMITS);
    let reads = c.reads.clone();
    let mut l = l;
    l.lane = Some(l.bind(c).unwrap());
    for k in [std::io::ErrorKind::Interrupted, std::io::ErrorKind::WouldBlock] {
        reads.lock().unwrap().push_back(k);
        let mut cl = l.conn();
        assert_eq!(cl.ok("info", Value::Null)["service"], "synaps-pages", "{k:?}");
        assert!(reads.lock().unwrap().is_empty(), "{k:?} wasn't read");
    }
}

/// Any other read error ends the connection at once, with the request
/// that was sent unanswered (never tried again): whether the lane has
/// closed before the client sends (Shady, #21 Round 2, R2-P3-2: the
/// injected error is read at once, before any byte) or not yet.
#[test]
fn a_read_error_ends_the_connection() {
    let l = unbound(None);
    let c = cfg(LIMITS);
    let reads = c.reads.clone();
    let mut l = l;
    l.lane = Some(l.bind(c).unwrap());
    for k in [std::io::ErrorKind::ConnectionReset, std::io::ErrorKind::Other] {
        for early in [true, false] {
            reads.lock().unwrap().push_back(k);
            let mut cl = l.conn();
            if early {
                until("the injected error is read", || reads.lock().unwrap().is_empty());
                until("the connection ends", || conns(&l) == 0);
            }
            cl.send_closing("{\"id\":1,\"method\":\"info\"}\n");
            // An end of file or a reset: a real close, never a read that
            // only timed out.
            assert!(cl.closed(), "{k:?}, early {early}: answered, or not closed, after a read error");
            assert!(reads.lock().unwrap().is_empty(), "{k:?} wasn't read");
        }
    }
    until("the connections end", || conns(&l) == 0);
}

/// A read that only timed out is no close: `closed` says so only of an end
/// of file or a reset (R2-P3-2), and the connection still answers.
#[test]
fn a_read_that_timed_out_isnt_a_close() {
    let l = served();
    let mut cl = l.conn();
    cl.w.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    assert!(!cl.closed(), "a read that timed out was taken for a close");
    cl.w.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    assert_eq!(cl.ok("info", Value::Null)["service"], "synaps-pages");
}

/// A page whose kept values a newer cards wrote is unsupported (§1.4), its
/// page record still format 1 and readable: a grant of its source is
/// `gone`, as for any page that isn't live, never `unsupported` or
/// `changed` from that record.
#[test]
fn a_grant_on_a_page_that_isnt_live_is_gone() {
    use cards_spec::page::model::Sourced;
    use cards_spec::page::source::FROMS;
    let mut l = served();
    l.make("a");
    let inc = l.inc("a");
    let src = cards_spec::page::Source::parse("x", &json!({ "from": "file", "path": "data/a.json" }), "sources.x", &FROMS).unwrap();
    let id = PageId::parse("a").unwrap();
    let state = l
        .pages
        .as_ref()
        .unwrap()
        .with_store(|s| {
            let mut p = s.read_page(&id).unwrap().unwrap();
            p.sources
                .insert("x".into(), Sourced { source: src.clone(), by: cards_spec::page::Conv::parse("20261203-212004-9f3a").unwrap() });
            s.write_page(&p).unwrap();
            let saved = serde_json::to_vec(&json!({ "format": 2, "id": "a", "inc": inc })).unwrap();
            std::fs::write(s.folder(&id).join("saved.json"), saved).unwrap();
            s.check().unwrap();
            assert!(s.read_page(&id).unwrap().is_some(), "its page record doesn't read");
            s.entry(&id).unwrap().state.clone()
        })
        .unwrap();
    assert_eq!(state, crate::page::store::State::Unsupported(2));
    let mut c = l.conn();
    let def = src.def("x").to_string();
    let w = c.ok("pages.watch", json!({ "grants": [{ "inc": inc, "source": "x", "def": def, "tgt": "/t" }] }));
    assert_eq!(w["leases"][0]["why"], "gone", "{w}");
}
