//! The edges of `control`'s grammar and limits, one at a time.

use super::code::{Code, Fault, Why};
use super::ids::{DeskId, GrantId, PaneId, RelayBoot, TabId, WindowId};
use super::rid::{BootTag, Clock, MAX_LEN, RequestId};
use super::*;

const BOOT: &str = "9c41d2e0";

fn clock(ms: u64) -> Clock {
    Clock { boot: BootTag::parse(BOOT).unwrap(), ms }
}

#[test]
fn a_linux_boot_id_is_its_first_8_hex() {
    let t = BootTag::linux("9C41D2E0-1b2c-4d3e-8f90-a1b2c3d4e5f6\n").unwrap();
    assert_eq!(t.to_string(), BOOT);
    assert_eq!(BootTag::linux("9c41d2e0-1b2c-4d3e-8f90-a1b2c3d4e5f6"), Some(t));
    for bad in [
        "",
        "9c41d2e0",
        "9c41d2e0-1b2c-4d3e-8f90-a1b2c3d4e5f",
        "9c41d2e0-1b2c-4d3e-8f90-a1b2c3d4e5f6-00",
        "9c41d2e01b2c-4d3e-8f90-a1b2c3d4e5f6x",
        "9c41d2eg-1b2c-4d3e-8f90-a1b2c3d4e5f6",
        "9c41d2e0-1b2c-4d3e-8f90-a1b2c3d4e5fg",
        "9c41d2e0-1b2c-4d3e-8f90-a1b2c3d4e5f6\n\n",
        " 9c41d2e0-1b2c-4d3e-8f90-a1b2c3d4e5f6",
        "9c41d2e0-1b2c-4d3e8-f90-a1b2c3d4e5f6",
    ] {
        assert_eq!(BootTag::linux(bad), None, "{bad:?}");
    }
}

#[test]
fn a_macos_boot_time_rounds_to_its_second() {
    let tag = |s, u| BootTag::macos(s, u).map(|t| t.to_string());
    assert_eq!(tag(0x6575_0000, 0).as_deref(), Some("65750000"));
    assert_eq!(tag(0x6575_0000, 499_999).as_deref(), Some("65750000"));
    assert_eq!(tag(0x6575_0000, 500_000).as_deref(), Some("65750001"));
    assert_eq!(tag(0x6575_0000, 999_999).as_deref(), Some("65750001"));
    assert_eq!(tag(0x1_0000_0001, 0).as_deref(), Some("00000001"), "the low 32 bits");
    assert_eq!(tag(0, 0).as_deref(), Some("00000000"));
    assert_eq!(tag(-1, 0), None);
    assert_eq!(tag(1, -1), None);
    assert_eq!(tag(1, 1_000_000), None);
}

#[test]
fn a_minted_id_reads_back() {
    let id = RequestId::mint(clock(5_843_210), [0xab; 16]);
    assert_eq!(id.as_str(), format!("r1-{BOOT}-5843210-{}", "ab".repeat(16)));
    assert_eq!(RequestId::parse(id.as_str()), Ok(id.clone()));
    assert_eq!((id.boot(), id.ms()), (clock(0).boot, 5_843_210));
    assert_eq!(id.expires_ms(), 5_843_210 + HORIZON_MS);
    let longest = RequestId::mint(clock(u64::MAX), [0; 16]);
    assert_eq!(longest.as_str().len(), MAX_LEN);
    assert_eq!(RequestId::parse(longest.as_str()), Ok(longest.clone()), "the longest id reads");
    assert_eq!(format!("{longest}"), longest.as_str(), "it writes as it reads");
    assert_eq!(longest.expires_ms(), u64::MAX, "saturates");
    assert_eq!(RequestId::parse(&format!("{}0", longest.as_str())), Err(Fault::plain(Code::BadRequest)));
    assert_eq!(RequestId::mint(clock(0), [0; 16]).as_str(), format!("r1-{BOOT}-0-{}", "0".repeat(32)));
}

#[test]
fn an_id_lives_from_its_mint_until_just_before_h() {
    let id = RequestId::mint(clock(1_000), [1; 16]);
    let expired = Err(Fault::with(Code::UnknownOutcome, Why::Expired));
    assert_eq!(id.check(clock(1_000)), Ok(()));
    assert_eq!(id.check(clock(1_000 + HORIZON_MS - 1)), Ok(()));
    assert_eq!(id.check(clock(1_000 + HORIZON_MS)), expired);
    assert_eq!(id.check(clock(999)), Err(Fault::plain(Code::BadRequest)), "from the future at all");
    let other = Clock { boot: BootTag::parse("0badb007").unwrap(), ms: 1_000 };
    assert_eq!(id.check(other), expired);
    assert_eq!(id.check(Clock { ms: 0, ..other }), expired, "another boot is expired, whatever its clock says");
}

#[test]
fn ids_of_every_kind() {
    let d = DeskId::mint([0x3f; 16]);
    assert_eq!(d.to_string(), format!("desktop-{}", "3f".repeat(16)));
    assert_eq!(DeskId::parse(&d.to_string()), Some(d));
    assert_eq!(d.short(), "3f3f3f");
    assert_eq!(DeskId::parse(&"3f".repeat(16)), None);
    let g = GrantId::mint([0x5e; 8]);
    assert_eq!(g.to_string(), format!("g{}", "5e".repeat(8)));
    assert_eq!(GrantId::parse(&g.to_string()), Some(g));
    assert_eq!(GrantId::parse(&format!("g{}", "5e".repeat(7))), None);
    let r = RelayBoot::mint([7; 16]);
    assert_eq!(RelayBoot::parse(&r.to_string()), Some(r));
    assert_eq!(r.to_string().len(), 32);

    assert_eq!(WindowId::parse("w1").map(WindowId::get), Some(1));
    assert_eq!(PaneId::parse("p9").map(|p| p.to_string()), Some("p9".into()));
    assert_eq!(TabId::parse("t18446744073709551615").map(TabId::get), Some(u64::MAX));
    for bad in ["t0", "t", "t01", "t18446744073709551616", "t+1", "t1 ", "T1", "p1", "t-1", "t1.0"] {
        assert_eq!(TabId::parse(bad), None, "{bad}");
    }
    assert_eq!(WindowId::new(0), None);
    assert_eq!(WindowId::new(3).map(|w| w.to_string()), Some("w3".into()));
}

#[test]
fn a_chat_reads_back_as_written() {
    let c = target::Chat::parse("zero-17664").unwrap();
    assert_eq!((c.as_str(), c.to_string()), ("zero-17664", "zero-17664".to_string()));
}

#[test]
fn an_ops_bytes_are_its_hex() {
    let op = Op::of("pane.split", &serde_json::Map::new(), None, &Target::default());
    let hex: String = op.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, op.to_string());
    assert_eq!(hex.len(), 32);
}

#[test]
fn faults_take_only_their_codes_reasons() {
    assert_eq!(Fault::new(Code::Busy, None), None, "busy needs a why");
    assert_eq!(Fault::new(Code::Busy, Some(Why::Expired)), None);
    assert_eq!(Fault::new(Code::Full, None).map(Fault::code), Some(Code::Full));
    assert_eq!(Fault::new(Code::Full, Some(Why::Attachments)).and_then(Fault::why), Some(Why::Attachments));
    assert_eq!(Fault::new(Code::Stale, Some(Why::Fold)), None);
    assert_eq!(Fault::with(Code::Cancelled, Why::Deadline).exit(), 11);
    assert_eq!(Fault::plain(Code::Internal).to_string(), "internal");
    assert_eq!(Fault::with(Code::NotAllowed, Why::Off).to_string(), "not_allowed: off");
    for &c in Code::ALL {
        let (whys, needed) = c.whys();
        assert_eq!(Fault::new(c, None).is_some(), !needed, "{c}");
        for &w in Why::ALL {
            assert_eq!(Fault::new(c, Some(w)).is_some(), whys.contains(&w), "{c} {w}");
        }
    }
}

/// Shady's ruling on desk #218: split panes off in a window's settings is
/// `unsupported: split_off`, exit 9, and a desk's reply carrying it parses.
/// Not `busy`: `--wait` doesn't outlast a setting.
#[test]
fn split_off_is_unsupporteds_reason() {
    let w = Why::parse("split_off").expect("a reason");
    let f = Fault::new(Code::Unsupported, Some(w)).expect("unsupported's");
    assert_eq!((f.exit(), f.to_string()), (9, "unsupported: split_off".to_string()));
    assert_eq!(Fault::new(Code::Busy, Some(w)), None);
    let line = br#"{"id":7,"error":{"code":"unsupported","message":"split panes are off in this window","why":"split_off"}}"#;
    match frame::Frame::parse(line) {
        Ok(frame::Frame::Reply { id: 7, outcome: Err(e) }) => assert_eq!(e.fault, f),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_limits_are_the_designs() {
    assert_eq!(FRAME_MAX, 65_536);
    assert_eq!(HORIZON_MS, 900_000);
    assert_eq!(ENTRY_MS, 1_020_000);
    assert_eq!((WAIT_MS, WAIT_MAX_MS, TIMEOUT_EXTRA_MS, GRACE_MS), (5_000, 30_000, 10_000, 2_000));
    assert_eq!((ROUTES_MAX, ROUTE_PER_S, SEEN_DESKS_MAX, SEEN_MS), (4_096, 4, 8, 1_000));
    assert_eq!((CLI_CONNS_MAX, DESK_CONNS_MAX, IN_FLIGHT_MAX), (64, 8, 4));
    assert_eq!((PENDING_CLI_MAX, PENDING_RELAY_MAX, PENDING_DESK_MAX), (1 << 20, 16 << 20, 4 << 20));
    assert_eq!((NOT_READING_MS, IDLE_MS, HELLO_MS), (30_000, 60_000, 2_000));
    assert_eq!((WAITING_PER_WINDOW, WAITING_PER_DESK, WAITERS_MAX, ENTRIES_MAX), (8, 32, 8, 2_112));
    assert_eq!((STATE_MAX, LABEL_MAX, PATH_MAX, LOG_LAST_MAX, HOST_MAX), (65_536, 120, 1_024, 200, 64));
    assert_eq!((SUMMARY_PER_S, REDIAL_MS, DEADLINE_MAX_MS, DUPLICATE_PING_MS), (4, (1_000, 30_000), 90_000, 1_000));
    assert_eq!((PROTOCOL, SOCKET, SOCKET_ENV), (1, "synaps-desk-control", "SYNAPS_DESK_CONTROL_SOCKET"));
    // §3.6: the relay routes at most 4 a second, so within H it can't
    // fill its log.
    assert!(ROUTE_PER_S as u64 * HORIZON_MS / 1_000 < ROUTES_MAX as u64);
    // The desk's reservations: bursts of 20, then 2 a second, over H + 2 min.
    assert!(20 + 2 * ENTRY_MS / 1_000 <= ENTRIES_MAX as u64);
}
