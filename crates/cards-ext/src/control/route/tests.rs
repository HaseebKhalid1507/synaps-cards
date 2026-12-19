//! The relay's tables (`docs/control.md` §3.6, family 1's relay side):
//! each case a short trace of desks, summaries and calls on a fake clock,
//! and exactly where each call goes or what it is told.

use cards_spec::control::frame::{self, Call, DaemonLife, DeskHello, EntryState, Held, Summary, WindowSummary};
use cards_spec::control::rid::{BootTag, Clock, RequestId};
use cards_spec::control::{DeskId, GrantId, HORIZON_MS, ROUTES_MAX, WindowId};
use serde_json::json;

use super::*;

const BOOT: &str = "9c41d2e0";
const BIND: u64 = 1_000_000;

fn at(ms: u64) -> Clock {
    Clock { boot: BootTag::parse(BOOT).unwrap(), ms }
}

fn life() -> DaemonLife {
    DaemonLife { boot_id: "b-1".into(), generation: 2, pid: 41 }
}

fn desk(n: u8) -> DeskId {
    DeskId::mint([n; 16])
}

fn grant(n: u8) -> GrantId {
    GrantId::mint([n; 8])
}

fn w(n: u64) -> WindowId {
    WindowId::new(n).unwrap()
}

fn id(ms: u64, n: u8) -> RequestId {
    RequestId::mint(at(ms), [n; 16])
}

fn call(rid: &RequestId, cmd: &str, target: serde_json::Value) -> Call {
    let mut v = json!({"request_id": rid, "cmd": cmd, "args": {}, "wait_ms": 5000, "deadline_ms": 15000});
    if !target.as_object().unwrap().is_empty() {
        v["target"] = target;
    }
    frame::params(v.as_object().unwrap()).unwrap()
}

fn split(rid: &RequestId) -> Call {
    call(rid, "pane.split", json!({}))
}

fn window(n: u64, g: Option<u8>, showing: &[&str]) -> WindowSummary {
    let showing = showing.iter().map(|c| serde_json::from_value(json!(c)).unwrap()).collect();
    WindowSummary { id: w(n), any: g.is_some(), grant: g.map(grant), showing }
}

/// A desk on `conn`, `host`, through its handshake, with `windows`
/// summarized at `ms`.
fn connect(r: &mut Router, conn: Conn, d: DeskId, host: &str, windows: Vec<WindowSummary>, ms: u64) {
    r.desk_open(conn);
    r.desk_hello(conn, DeskHello { instance: d, host: host.into(), version: "0.9".into(), daemon: life() }).unwrap();
    r.desk_summary(conn, Summary { windows }, at(ms)).unwrap();
}

/// The usual start: desk 1 on conn 1, w1 with grant 1 stamped at BIND + 100.
fn one_desk() -> Router {
    let mut r = Router::new(life(), at(BIND));
    connect(&mut r, 1, desk(1), "bella", vec![window(1, Some(1), &["zero-1"])], BIND + 100);
    r
}

fn to(conn: Conn, d: u8, win: u64, g: u8) -> Go {
    Go::Desk { conn, route: Route { desk: desk(d), window: w(win), grant: grant(g) } }
}

fn code(go: &Go) -> String {
    match go {
        Go::Refuse(f) => f.fault.to_string(),
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn a_fresh_id_is_pinned_before_it_goes_and_a_retry_follows_its_pin() {
    let mut r = one_desk();
    let rid = id(BIND + 200, 1);
    assert_eq!(r.call(&split(&rid), at(BIND + 300)), to(1, 1, 1, 1));
    assert_eq!(r.route(&rid), Some(&Route { desk: desk(1), window: w(1), grant: grant(1) }), "in the log once routed");
    assert_eq!(r.routes(), 1);
    // Retries, from other CLI processes: the same route, no new entry.
    assert_eq!(r.call(&split(&rid), at(BIND + 400)), to(1, 1, 1, 1));
    assert_eq!(r.call(&call(&rid, "pane.split", json!({"pane": "p9"})), at(BIND + 500)), to(1, 1, 1, 1), "a pane is the desk's to judge");
    assert_eq!(r.call(&call(&rid, "pane.split", json!({"desk": "bella", "window": "w1"})), at(BIND + 500)), to(1, 1, 1, 1));
    assert_eq!(r.routes(), 1);
}

#[test]
fn a_retry_naming_another_target_is_conflict() {
    let mut r = one_desk();
    connect(&mut r, 2, desk(2), "laptop", vec![window(1, Some(2), &[])], BIND + 100);
    let rid = id(BIND + 200, 1);
    assert_eq!(r.call(&call(&rid, "pane.split", json!({"desk": "bella"})), at(BIND + 300)), to(1, 1, 1, 1));
    assert_eq!(code(&r.call(&call(&rid, "pane.split", json!({"desk": "laptop"})), at(BIND + 400))), "conflict");
    assert_eq!(code(&r.call(&call(&rid, "pane.split", json!({"window": "w2"})), at(BIND + 400))), "conflict");
    assert_eq!(code(&r.call(&call(&rid, "pane.split", json!({"desk": desk(2).hex()})), at(BIND + 400))), "conflict");
    assert_eq!(r.route(&rid).unwrap().desk, desk(1), "a conflict moves no pin");
}

/// §3.6's birth rule, and R3-1's trace as the relay sees it.
#[test]
fn an_id_starts_a_route_only_under_a_grant_stamped_before_it() {
    let mut r = one_desk();
    // Minted before the stamp (after the bind): refused, and not logged.
    let early = id(BIND + 50, 1);
    assert_eq!(code(&r.call(&split(&early), at(BIND + 300))), "not_allowed: id_predates_grant");
    // At the stamp's own ms: not before it.
    let same = id(BIND + 100, 2);
    assert_eq!(code(&r.call(&split(&same), at(BIND + 300))), "not_allowed: id_predates_grant");
    assert_eq!(r.routes(), 0);
    assert_eq!(r.call(&split(&id(BIND + 101, 3)), at(BIND + 300)), to(1, 1, 1, 1));
}

#[test]
fn an_id_minted_while_the_window_was_off_never_runs_under_a_later_grant() {
    let mut r = Router::new(life(), at(BIND));
    connect(&mut r, 1, desk(1), "bella", vec![window(1, None, &[])], BIND + 100);
    let rid = id(BIND + 200, 1);
    assert_eq!(code(&r.call(&split(&rid), at(BIND + 300))), "no_desk");
    r.desk_summary(1, Summary { windows: vec![window(1, Some(1), &[])] }, at(BIND + 400)).unwrap();
    assert_eq!(r.stamp(&grant(1)), Some(BIND + 400));
    assert_eq!(code(&r.call(&split(&rid), at(BIND + 500))), "not_allowed: id_predates_grant");
    // The same for rate_limited, overloaded, ambiguous and no_desk: none of
    // them logs, so the birth rule is what a retry meets.
    assert_eq!(r.routes(), 0);
}

/// R3-1's trace: routed under g1, refused at the desk, STOP, a new grant;
/// the retry stays pinned to g1, so the desk answers it under g1 (Dead).
#[test]
fn a_routed_id_stays_under_its_grant_after_stop_and_a_new_grant() {
    let mut r = one_desk();
    let rid = id(BIND + 200, 1);
    assert_eq!(r.call(&split(&rid), at(BIND + 300)), to(1, 1, 1, 1));
    r.desk_summary(1, Summary { windows: vec![window(1, None, &[])] }, at(BIND + 400)).unwrap();
    assert_eq!(r.stamp(&grant(1)), None, "no desk shows g1");
    r.desk_summary(1, Summary { windows: vec![window(1, Some(2), &[])] }, at(BIND + 500)).unwrap();
    assert_eq!(r.call(&split(&rid), at(BIND + 600)), to(1, 1, 1, 1), "still g1: never under g2");
}

#[test]
fn a_desk_gone_is_desk_gone_until_it_comes_back() {
    let mut r = one_desk();
    let rid = id(BIND + 200, 1);
    assert_eq!(r.call(&split(&rid), at(BIND + 300)), to(1, 1, 1, 1));
    r.desk_closed(1);
    assert_eq!(code(&r.call(&split(&rid), at(BIND + 400))), "unknown_outcome: desk_gone");
    // Another desk can't take it, even named.
    connect(&mut r, 2, desk(2), "laptop", vec![window(1, Some(2), &[])], BIND + 450);
    assert_eq!(code(&r.call(&call(&rid, "pane.split", json!({"desk": "laptop"})), at(BIND + 500))), "unknown_outcome: desk_gone");
    // The same instance on a new connection: there again.
    connect(&mut r, 3, desk(1), "bella", vec![window(1, Some(1), &[])], BIND + 600);
    assert_eq!(r.call(&split(&rid), at(BIND + 700)), to(3, 1, 1, 1));
}

#[test]
fn a_restarted_desk_is_a_new_desk() {
    let mut r = one_desk();
    let rid = id(BIND + 200, 1);
    assert_eq!(r.call(&split(&rid), at(BIND + 300)), to(1, 1, 1, 1));
    r.desk_closed(1);
    connect(&mut r, 2, desk(9), "bella", vec![window(1, Some(9), &[])], BIND + 400);
    assert_eq!(code(&r.call(&split(&rid), at(BIND + 500))), "unknown_outcome: desk_gone");
    let minted_before_restart = id(BIND + 350, 2);
    assert_eq!(code(&r.call(&split(&minted_before_restart), at(BIND + 500))), "not_allowed: id_predates_grant");
}

/// A relay reload: a new bind, and ids minted before it.
#[test]
fn after_a_reload_an_id_is_asked_of_every_desk() {
    let rid = id(BIND - 5_000, 1);
    let held = |g| Some(Held { is: EntryState::Committed, window: w(1), grant: grant(g) });
    let reloaded = || {
        let mut r = one_desk();
        connect(&mut r, 2, desk(2), "laptop", vec![window(1, Some(2), &[])], BIND + 100);
        r
    };

    let mut r = reloaded();
    assert_eq!(r.call(&split(&rid), at(BIND + 300)), Go::Seen(vec![1, 2]));
    // One holds it: there, and pinned again.
    assert_eq!(r.seen(&split(&rid), &[(1, None), (2, held(2))], at(BIND + 1_300)), to(2, 2, 1, 2));
    assert_eq!(r.route(&rid).unwrap().desk, desk(2));
    assert_eq!(r.call(&split(&rid), at(BIND + 1_400)), to(2, 2, 1, 2), "from the log now");

    let mut r = reloaded();
    assert_eq!(code(&r.seen(&split(&rid), &[(1, held(1)), (2, held(2))], at(BIND + 1_300))), "unknown_outcome: several_desks");
    assert_eq!(code(&r.seen(&split(&rid), &[(1, None), (2, None)], at(BIND + 1_300))), "unknown_outcome: relay_restarted");
    assert_eq!(code(&r.seen(&split(&rid), &[], at(BIND + 1_300))), "unknown_outcome: relay_restarted");
    assert_eq!(r.routes(), 0);
    // With --desk: only that desk is asked.
    assert_eq!(r.call(&call(&rid, "pane.split", json!({"desk": "laptop"})), at(BIND + 300)), Go::Seen(vec![2]));
    // The holder named by --desk wins over a second holder never asked.
    assert_eq!(r.seen(&call(&rid, "pane.split", json!({"desk": "laptop"})), &[(2, held(2))], at(BIND + 1_300)), to(2, 2, 1, 2));
    // A holder whose window the selectors don't name: conflict.
    let mut r = reloaded();
    assert_eq!(code(&r.seen(&call(&rid, "pane.split", json!({"window": "w5"})), &[(1, held(1))], at(BIND + 1_300))), "conflict");
}

#[test]
fn ids_the_relay_refuses_before_anything() {
    let mut r = one_desk();
    let now = at(BIND + HORIZON_MS);
    assert_eq!(code(&r.call(&split(&id(BIND + HORIZON_MS + 1, 1)), now)), "bad_request", "from the future");
    assert_eq!(code(&r.call(&split(&id(BIND, 1)), now)), "unknown_outcome: expired", "at mint + H");
    let other = RequestId::mint(Clock { boot: BootTag::parse("0badb007").unwrap(), ms: BIND + 200 }, [1; 16]);
    assert_eq!(code(&r.call(&split(&other), at(BIND + 300))), "unknown_outcome: expired", "another boot");
    assert_eq!(r.routes(), 0);
    // Each says what to do.
    let mut message = |rid: &RequestId, now| match r.call(&split(rid), now) {
        Go::Refuse(f) => f.message,
        other => panic!("{other:?}"),
    };
    assert!(message(&id(BIND + HORIZON_MS + 1, 1), now).contains("mint one with synaps-desk request-id"));
    let expired = message(&id(BIND, 1), now);
    assert!(expired.contains("past its 15 minutes") && expired.contains("mint a new one"), "{expired}");
}

/// An id minted in the very ms the relay bound is this relay's (§3.6's
/// "before" is strict): no desk is asked, and the birth rule judges it.
/// Every grant is stamped at or after the bind, so it can't be born.
#[test]
fn an_id_of_the_binds_own_ms_is_this_relays() {
    let mut r = Router::new(life(), at(BIND));
    connect(&mut r, 1, desk(1), "bella", vec![window(1, Some(1), &[])], BIND);
    assert_eq!(code(&r.call(&split(&id(BIND, 1)), at(BIND + 10))), "not_allowed: id_predates_grant");
    assert!(matches!(r.call(&split(&id(BIND - 1, 2)), at(BIND + 10)), Go::Seen(_)), "the ms before: the desks are asked");
}

#[test]
fn the_default_target() {
    let fresh = |n| id(BIND + 200, n);
    // No desk.
    let mut r = Router::new(life(), at(BIND));
    let message = |r: &mut Router, c: &Call| match r.call(c, at(BIND + 300)) {
        Go::Refuse(f) => format!("{}: {}", f.fault, f.message),
        other => panic!("{other:?}"),
    };
    let hint = message(&mut r, &split(&fresh(1)));
    assert!(hint.starts_with("no_desk") && hint.contains("\"Let agents drive this window\""), "the hint to ask the user: {hint}");
    let named = message(&mut r, &call(&fresh(1), "pane.split", json!({"desk": "bella"})));
    assert_eq!(named, "no_desk: no connected desk is named so");
    // A desk whose only window is Off.
    connect(&mut r, 1, desk(1), "bella", vec![window(1, None, &[])], BIND + 100);
    assert_eq!(code(&r.call(&split(&fresh(1)), at(BIND + 300))), "no_desk");
    assert_eq!(code(&r.call(&call(&fresh(1), "pane.split", json!({"desk": "bella"})), at(BIND + 300))), "not_allowed: off");
    assert_eq!(code(&r.call(&call(&fresh(1), "pane.split", json!({"desk": "bella", "window": "w1"})), at(BIND + 300))), "not_allowed: off");
    assert_eq!(code(&r.call(&call(&fresh(1), "pane.split", json!({"desk": "bella", "window": "w2"})), at(BIND + 300))), "not_found");
    assert_eq!(code(&r.call(&call(&fresh(1), "pane.split", json!({"desk": "laptop"})), at(BIND + 300))), "no_desk");
    // Two Any windows on one desk.
    r.desk_summary(1, Summary { windows: vec![window(1, Some(1), &[]), window(2, Some(2), &[])] }, at(BIND + 100)).unwrap();
    let Go::Refuse(f) = r.call(&split(&fresh(1)), at(BIND + 300)) else { panic!() };
    assert_eq!((f.fault.to_string(), f.extra["candidates"].clone()), ("ambiguous".into(), json!(["w1", "w2"])));
    assert_eq!(r.call(&call(&fresh(2), "pane.split", json!({"window": "w2"})), at(BIND + 300)), to(1, 1, 2, 2));
    // Two desks with Any: the relay never picks.
    connect(&mut r, 2, desk(2), "laptop", vec![window(1, Some(3), &[])], BIND + 100);
    assert_eq!(code(&r.call(&split(&fresh(3)), at(BIND + 300))), "ambiguous");
    assert_eq!(r.call(&call(&fresh(4), "pane.split", json!({"desk": "laptop"})), at(BIND + 300)), to(2, 2, 1, 3));
    // A desk still in its handshake makes the default ambiguous.
    let mut r = one_desk();
    r.desk_open(7);
    assert_eq!(code(&r.call(&split(&fresh(5)), at(BIND + 300))), "ambiguous");
    assert_eq!(r.call(&call(&fresh(6), "pane.split", json!({"desk": "bella"})), at(BIND + 300)), to(1, 1, 1, 1), "named, it isn't");
    r.desk_closed(7);
    assert_eq!(r.call(&split(&fresh(7)), at(BIND + 300)), to(1, 1, 1, 1));
    // Two desks on one host: the host names neither.
    let mut r = one_desk();
    connect(&mut r, 2, desk(2), "bella", vec![window(1, Some(2), &[])], BIND + 100);
    assert_eq!(code(&r.call(&call(&fresh(8), "pane.split", json!({"desk": "bella"})), at(BIND + 300))), "ambiguous");
    assert_eq!(r.call(&call(&fresh(9), "pane.split", json!({"desk": desk(2).short()})), at(BIND + 300)), to(2, 2, 1, 2));
}

#[test]
fn showing_picks_the_desk_and_window() {
    let mut r = one_desk();
    connect(&mut r, 2, desk(2), "laptop", vec![window(1, Some(2), &["zero-2", "shared"]), window(2, None, &["zero-1"])], BIND + 100);
    let s = |chat: &str, n| call(&id(BIND + 200, n), "pane.split", json!({"showing": chat}));
    assert_eq!(r.call(&s("zero-1", 1), at(BIND + 300)), to(1, 1, 1, 1), "a window without Any doesn't count");
    assert_eq!(r.call(&s("zero-2", 2), at(BIND + 300)), to(2, 2, 1, 2));
    assert_eq!(code(&r.call(&s("nobody", 3), at(BIND + 300))), "no_desk");
    r.desk_summary(1, Summary { windows: vec![window(1, Some(1), &["shared"])] }, at(BIND + 100)).unwrap();
    assert_eq!(code(&r.call(&s("shared", 4), at(BIND + 300))), "ambiguous");
}

#[test]
fn reads_are_routed_and_never_logged_stamped_or_charged() {
    let mut r = one_desk();
    let early = id(BIND + 50, 1);
    for cmd in ["state", "commands", "log"] {
        assert_eq!(r.call(&call(&early, cmd, json!({})), at(BIND + 300)), to(1, 1, 1, 1), "{cmd}: no birth check");
    }
    for n in 0..100 {
        assert_eq!(r.call(&call(&id(BIND + 200, n), "state", json!({})), at(BIND + 300)), to(1, 1, 1, 1));
    }
    assert_eq!(r.routes(), 0);
    // The route rate is untouched: a burst of 20 still goes.
    for n in 0..20 {
        assert_eq!(r.call(&split(&id(BIND + 200, 100 + n)), at(BIND + 300)), to(1, 1, 1, 1), "{n}");
    }
    // A read of a pre-bind id isn't asked of the desks either.
    assert_eq!(r.call(&call(&id(BIND - 10, 1), "state", json!({})), at(BIND + 300)), to(1, 1, 1, 1));
}

#[test]
fn new_routes_are_at_most_20_then_4_a_second() {
    let mut r = one_desk();
    let t = BIND + 1_000;
    for n in 0..20 {
        assert_eq!(r.call(&split(&id(BIND + 200, n)), at(t)), to(1, 1, 1, 1), "{n}");
    }
    let Go::Refuse(f) = r.call(&split(&id(BIND + 200, 20)), at(t)) else { panic!() };
    assert_eq!((f.fault.to_string(), f.extra["retry_ms"].clone()), ("rate_limited".into(), json!(250)));
    // 100 ms on, 400 of the 1,000 milli-tokens are back: 150 ms more.
    let Go::Refuse(f) = r.call(&split(&id(BIND + 200, 20)), at(t + 100)) else { panic!() };
    assert_eq!(f.extra["retry_ms"], json!(150));
    assert_eq!(code(&r.call(&split(&id(BIND + 200, 20)), at(t + 249))), "rate_limited");
    assert_eq!(r.call(&split(&id(BIND + 200, 20)), at(t + 250)), to(1, 1, 1, 1));
    // A retry of a routed id costs nothing.
    assert_eq!(r.call(&split(&id(BIND + 200, 0)), at(t + 250)), to(1, 1, 1, 1));
    assert_eq!(r.routes(), 21);
}

/// §5.3: driven at its maximum rate for longer than H, the log never
/// reaches its cap, and expired routes leave at mint + H.
#[test]
fn the_log_at_its_maximum_rate_never_fills() {
    let mut r = one_desk();
    let mut most = 0;
    for (n, ms) in (0_u128..).zip((BIND + 200..BIND + 200 + 2 * HORIZON_MS).step_by(250)) {
        let rid = RequestId::mint(at(ms), n.to_be_bytes());
        assert_eq!(r.call(&split(&rid), at(ms)), to(1, 1, 1, 1), "{ms}");
        most = most.max(r.routes());
    }
    assert!(most <= 3_620, "{most}: §3.6's bound");
    assert_eq!(most, (HORIZON_MS / 250) as usize, "one route a 250 ms, each kept H");
}

#[test]
fn past_the_logs_cap_a_new_id_is_overloaded() {
    let mut r = one_desk();
    for n in 0..ROUTES_MAX as u64 {
        r.pin(&RequestId::mint(at(BIND + 200), (n as u128).to_be_bytes()), Route { desk: desk(1), window: w(1), grant: grant(1) });
    }
    assert_eq!(code(&r.call(&split(&id(BIND + 300, 0xff)), at(BIND + 400))), "overloaded");
    assert_eq!(r.routes(), ROUTES_MAX);
    // Once they expire there is room.
    assert_eq!(r.call(&split(&id(BIND + 199 + HORIZON_MS, 0xfe)), at(BIND + 200 + HORIZON_MS)), to(1, 1, 1, 1));
    assert_eq!(r.routes(), 1);
}

#[test]
fn a_route_expires_at_mint_plus_h() {
    let mut r = one_desk();
    let rid = id(BIND + 200, 1);
    r.call(&split(&rid), at(BIND + 300));
    r.expire(at(BIND + 200 + HORIZON_MS - 1));
    assert!(r.route(&rid).is_some());
    r.expire(at(BIND + 200 + HORIZON_MS));
    assert!(r.route(&rid).is_none());
}

#[test]
fn desk_handshakes() {
    let mut r = one_desk();
    r.desk_open(2);
    let hello = |d, daemon| DeskHello { instance: d, host: "laptop".into(), version: "0.9".into(), daemon };
    let wrong = DaemonLife { generation: 3, ..life() };
    let (f, old) = r.desk_hello(2, hello(desk(2), wrong)).unwrap_err();
    assert_eq!((f.fault.to_string(), old), ("wrong_daemon".into(), None));
    let (f, old) = r.desk_hello(2, hello(desk(1), life())).unwrap_err();
    assert_eq!((f.fault.to_string(), old), ("duplicate".into(), Some(1)), "ping the old one");
    assert_eq!(
        r.desk_summary(2, Summary { windows: vec![] }, at(BIND)).unwrap_err().fault.to_string(),
        "protocol",
        "no summary before desk.hello"
    );
    // The old one didn't answer its ping: it is closed, and the new one
    // redials.
    r.desk_closed(1);
    r.desk_hello(2, hello(desk(1), life())).unwrap();
    assert_eq!(r.desk_hello(2, hello(desk(1), life())).unwrap_err().0.fault.to_string(), "protocol", "twice");
    assert_eq!(r.desk_hello(9, hello(desk(3), life())).unwrap_err().0.fault.to_string(), "protocol", "no hello first");
    let info = r.info();
    assert_eq!(info.desks.len(), 1);
    assert_eq!(info.desks[0].id, desk(1));
}

#[test]
fn stamps_live_while_a_desk_shows_their_grant() {
    let mut r = one_desk();
    assert_eq!(r.stamp(&grant(1)), Some(BIND + 100));
    r.desk_summary(1, Summary { windows: vec![window(1, Some(1), &["x"])] }, at(BIND + 900)).unwrap();
    assert_eq!(r.stamp(&grant(1)), Some(BIND + 100), "a stamp is never moved");
    r.desk_closed(1);
    assert_eq!(r.stamp(&grant(1)), None);
    connect(&mut r, 2, desk(1), "bella", vec![window(1, Some(1), &[])], BIND + 2_000);
    assert_eq!(r.stamp(&grant(1)), Some(BIND + 2_000), "stamped anew: older ids fail closed");
    assert_eq!(code(&r.call(&split(&id(BIND + 1_500, 1)), at(BIND + 2_100))), "not_allowed: id_predates_grant");
    let info = r.info();
    assert_eq!(info.desks[0].windows, vec![frame::WindowInfo { id: w(1), any: true }]);
}
