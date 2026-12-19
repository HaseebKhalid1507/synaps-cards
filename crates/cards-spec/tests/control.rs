//! App control's corpus (`fixtures/control/`, docs/control.md v4.1) against
//! `cards_spec::control`'s public API. The code↔exit table, each request
//! id's verdict and each `op` are written by `scripts/oracle_control.py`, a
//! second implementation, and so is each wire target's verdict; the flags
//! and frames below are written by hand.
//! CI runs this in both of serde_json's map orders.

use std::path::PathBuf;

use cards_spec::control::code::{Code, EXIT_NO_LANE, EXIT_OK, Fault, Why};
use cards_spec::control::frame::{self, Frame, Method, Role};
use cards_spec::control::op::{self, Op};
use cards_spec::control::rid::{BootTag, Clock, RequestId};
use cards_spec::control::target::{Flags, Target};
use cards_spec::control::{DeskId, FRAME_MAX, WindowId};
use serde_json::{Map, Value, json};

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/control")).join(name);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_str(&text).unwrap()
}

fn cases(name: &str) -> Vec<Value> {
    fixture(name)["cases"].as_array().unwrap().clone()
}

#[test]
fn the_code_exit_table_is_the_oracles() {
    let f = fixture("codes.json");
    assert_eq!(f["exit_ok"], json!(EXIT_OK));
    assert_eq!(f["exit_no_lane"], json!(EXIT_NO_LANE));
    assert_eq!(EXIT_NO_LANE, Code::Unavailable.exit(), "a lane that can't be reached says unavailable");
    let rows = f["codes"].as_array().unwrap();
    assert_eq!(rows.len(), Code::ALL.len());
    for (row, &code) in rows.iter().zip(Code::ALL) {
        let (whys, required) = code.whys();
        let got = json!({
            "code": code.as_str(),
            "exit": code.exit(),
            "reason_key": code.reason_key(),
            "why": whys.iter().map(|w| w.as_str()).collect::<Vec<_>>(),
            "why_required": required,
        });
        assert_eq!(row, &got, "{code}");
        assert_eq!(Code::parse(code.as_str()), Some(code));
    }
    // Every reason belongs to some code.
    for &w in Why::ALL {
        assert!(Code::ALL.iter().any(|c| c.whys().0.contains(&w)), "{w} is no code's");
        assert_eq!(Why::parse(w.as_str()), Some(w));
    }
}

#[test]
fn request_ids_are_the_oracles() {
    let mut n = 0;
    for c in cases("request_ids.json") {
        let about = c["about"].as_str().unwrap();
        let now = Clock { boot: BootTag::parse(c["now"]["boot"].as_str().unwrap()).unwrap(), ms: c["now"]["ms"].as_u64().unwrap() };
        let got = match RequestId::parse(c["id"].as_str().unwrap()) {
            Err(f) => f.to_string(),
            Ok(id) => {
                assert_eq!(id.as_str(), c["id"].as_str().unwrap());
                assert_eq!(serde_json::to_value(&id).unwrap(), c["id"], "{about}");
                match id.check(now) {
                    Ok(()) => "ok".to_string(),
                    Err(f) => f.to_string(),
                }
            }
        };
        assert_eq!(got, c["verdict"].as_str().unwrap(), "{about}");
        n += 1;
    }
    assert!(n >= 25, "{n}");
}

#[test]
fn ops_are_the_oracles() {
    for c in cases("ops.json") {
        let about = c["about"].as_str().unwrap();
        let args: Map<String, Value> = c.get("args").map(|a| a.as_object().unwrap().clone()).unwrap_or_default();
        let target: Target = serde_json::from_value(c.get("target").cloned().unwrap_or(json!({}))).unwrap();
        let if_rev = c.get("if_rev").and_then(Value::as_u64);
        let cmd = c["cmd"].as_str().unwrap();
        let pre = op::preimage(cmd, &args, if_rev, &target);
        assert_eq!(String::from_utf8(pre).unwrap(), c["preimage"].as_str().unwrap(), "{about}");
        assert_eq!(Op::of(cmd, &args, if_rev, &target).to_string(), c["op"].as_str().unwrap(), "{about}");
    }
}

fn flags<'a>(pairs: &[(&str, &'a str)]) -> Flags<'a> {
    let mut f = Flags::default();
    for (k, v) in pairs {
        let slot = match *k {
            "target" => &mut f.target,
            "desk" => &mut f.desk,
            "window" => &mut f.window,
            "pane" => &mut f.pane,
            "tab" => &mut f.tab,
            "showing" => &mut f.showing,
            _ => unreachable!(),
        };
        *slot = Some(v);
    }
    f
}

/// §2.3's grammar: what each set of flags is, as the wire carries it.
#[test]
fn targets_from_flags() {
    let ok: &[(&[(&str, &str)], Value)] = &[
        (&[], json!({})),
        (&[("target", "3fa91c/w1/p2/t7")], json!({"desk": "3fa91c", "window": "w1", "pane": "p2", "tab": "t7"})),
        (&[("target", "desktop-3fa91c/w1")], json!({"desk": "3fa91c", "window": "w1"})),
        (&[("target", "bella")], json!({"desk": "bella"})),
        (&[("target", "bella/w2"), ("pane", "p3"), ("tab", "next")], json!({"desk": "bella", "window": "w2", "pane": "p3", "tab": "next"})),
        (&[("desk", "3fa91c"), ("window", "w1")], json!({"desk": "3fa91c", "window": "w1"})),
        (&[("pane", "p2"), ("tab", "nth:3")], json!({"pane": "p2", "tab": "nth:3"})),
        (&[("tab", "last")], json!({"tab": "last"})),
        (&[("tab", "prev")], json!({"tab": "prev"})),
        (&[("showing", "zero-17664"), ("pane", "p4")], json!({"pane": "p4", "showing": "zero-17664"})),
        (&[("desk", "BELLA.local")], json!({"desk": "BELLA.local"})),
        // Under 6 hex digits, it is a host's name, never a prefix.
        (&[("target", "3fa91/w1")], json!({"desk": "3fa91", "window": "w1"})),
        (&[("desk", "3fa91c0d5e6f708192a3b4c5d6e7f801")], json!({"desk": "3fa91c0d5e6f708192a3b4c5d6e7f801"})),
        (&[("window", "w18446744073709551615")], json!({"window": "w18446744073709551615"})),
    ];
    for (f, want) in ok {
        let t = Target::from_flags(&flags(f)).unwrap_or_else(|e| panic!("{f:?}: {e}"));
        assert_eq!(&serde_json::to_value(&t).unwrap(), want, "{f:?}");
        let back: Target = serde_json::from_value(want.clone()).unwrap();
        assert_eq!(back, t, "{f:?} reads back");
        let checked: Target = params(want.clone()).unwrap_or_else(|e| panic!("{f:?}: the wire takes what the flags make: {e}"));
        assert_eq!(checked, t, "{f:?}: and means the same by it");
    }
    let refused: &[(&[(&str, &str)], &str)] = &[
        (&[("target", "3fa91c/w1/p2/t7/x")], "--target"),
        (&[("target", "3fa91c/p2")], "--target"),
        (&[("target", "3fa91c/w1/p2/next")], "--target"),
        (&[("target", "3fa91c//p2")], "--target"),
        (&[("target", "")], "--target"),
        (&[("target", "desktop-3fa91")], "--target"),
        (&[("target", "desktop-bella")], "--target"),
        (&[("target", "3fa91c/w0")], "--target"),
        (&[("target", "3fa91c/w01")], "--target"),
        (&[("target", "3fa91c/w1"), ("window", "w1")], "--window"),
        (&[("target", "3fa91c"), ("desk", "3fa91c")], "--desk"),
        (&[("target", "3fa91c/w1/p2"), ("pane", "p2")], "--pane"),
        (&[("target", "3fa91c/w1/p2/t1"), ("tab", "next")], "--tab"),
        (&[("desk", "-bella")], "--desk"),
        (&[("desk", "bel la")], "--desk"),
        (&[("desk", &"a".repeat(65))], "--desk"),
        (&[("window", "w")], "--window"),
        (&[("window", "w18446744073709551616")], "--window"),
        (&[("pane", "2")], "--pane"),
        (&[("tab", "nth:0")], "--tab"),
        (&[("tab", "nth:4294967296")], "--tab"),
        (&[("tab", "first")], "--tab"),
        (&[("showing", "zero"), ("desk", "bella")], "--showing"),
        (&[("showing", "zero"), ("window", "w1")], "--showing"),
        (&[("showing", "zero"), ("target", "bella")], "--showing"),
        (&[("showing", "a b")], "--showing"),
        (&[("showing", "")], "--showing"),
    ];
    for (f, path) in refused {
        let e = Target::from_flags(&flags(f)).expect_err(&format!("{f:?}"));
        assert_eq!(e.path(), *path, "{f:?}: {e}");
    }
    assert!(Target::from_flags(&flags(&[("desk", &"a".repeat(64))])).is_ok());
    assert!(Target::from_flags(&flags(&[("showing", &"a".repeat(128))])).is_ok());
    assert!(Target::from_flags(&flags(&[("showing", &"a".repeat(129))])).is_err());
}

/// §2.3's grammar at the wire's own doors: a target, a `call` carrying it
/// and a `desk.call` carrying it take exactly what the oracle does, and the
/// rule across selectors is the flags' rule, not a second one.
#[test]
fn wire_targets_are_the_oracles() {
    let mut n = 0;
    for c in cases("targets.json") {
        let about = c["about"].as_str().unwrap();
        let ok = match c["verdict"].as_str().unwrap() {
            "ok" => true,
            "bad_params" => false,
            v => panic!("{about}: {v}"),
        };
        assert_eq!(params::<Target>(c["target"].clone()).is_ok(), ok, "{about}: the target");
        let call = json!({"request_id": RID, "target": c["target"], "cmd": "pane.split", "wait_ms": 0, "deadline_ms": 1000});
        assert_eq!(params::<frame::Call>(call.clone()).is_ok(), ok, "{about}: a call");
        let mut dc = call;
        dc["window"] = json!("w1");
        dc["grant"] = json!("g5e0c1a2b3c4d5e6f");
        assert_eq!(params::<frame::DeskCall>(dc).is_ok(), ok, "{about}: a desk.call");
        n += 1;
    }
    assert!(n >= 30, "{n} cases");
    // The flags refuse what the wire refuses, under their own flag's name.
    let both = Target::from_flags(&flags(&[("showing", "zero"), ("window", "w1")])).unwrap_err();
    assert_eq!(both.path(), "--showing");
    let wire = params::<Target>(json!({"window": "w1", "showing": "zero"})).unwrap_err();
    assert!(wire.contains("target.showing"), "{wire}");
}

#[test]
fn the_flags_and_the_path_are_one_op() {
    let args = json!({"side": "right"}).as_object().unwrap().clone();
    let op = |f: &[(&str, &str)]| Op::of("pane.split", &args, None, &Target::from_flags(&flags(f)).unwrap());
    let path = op(&[("target", "3fa91c/w1/p2")]);
    assert_eq!(path, op(&[("desk", "3fa91c"), ("window", "w1"), ("pane", "p2")]));
    assert_eq!(path, op(&[("target", "desktop-3fa91c/w1"), ("pane", "p2")]));
    assert_ne!(path, op(&[("target", "3fa91c0/w1/p2")]), "a longer prefix is another target as given");
    assert_ne!(path, op(&[("target", "3fa91c/w1/p3")]));
    assert_ne!(path, op(&[("target", "3fa91c/w2/p2")]));
    assert_ne!(path, op(&[("target", "3fa91c/w1")]));
    assert_ne!(op(&[]), op(&[("tab", "next")]));
    assert_ne!(Op::of("pane.split", &args, None, &Target::default()), Op::of("pane.close", &args, None, &Target::default()));
    assert_ne!(Op::of("pane.split", &args, None, &Target::default()), Op::of("pane.split", &args, Some(1), &Target::default()));
    assert_ne!(Op::of("pane.split", &args, Some(1), &Target::default()), Op::of("pane.split", &args, Some(10), &Target::default()));
    let other = json!({"side": "down"}).as_object().unwrap().clone();
    assert_ne!(Op::of("pane.split", &args, None, &Target::default()), Op::of("pane.split", &other, None, &Target::default()));
}

#[test]
fn a_desk_is_named_by_a_prefix_or_its_only_host() {
    let a = DeskId::parse("desktop-3fa91c0d5e6f708192a3b4c5d6e7f801").unwrap();
    let b = DeskId::parse("desktop-3fa91cff5e6f708192a3b4c5d6e7f801").unwrap();
    let c = DeskId::parse("desktop-0123456789abcdef0123456789abcdef").unwrap();
    let desks = [(a, "bella"), (b, "bella"), (c, "laptop")];
    let named = |s: &str| {
        let sel = cards_spec::control::DeskSel::parse(s).unwrap();
        desks.iter().filter(|(id, host)| sel.matches(id, host)).map(|(id, _)| id.short()).collect::<Vec<_>>()
    };
    assert_eq!(named("3fa91c"), ["3fa91c", "3fa91c"], "a shared prefix is ambiguous");
    assert_eq!(named("3fa91c0"), ["3fa91c"]);
    assert_eq!(named("desktop-3fa91cf"), ["3fa91c"]);
    assert_eq!(named("3fa91c0d5e6f708192a3b4c5d6e7f801"), ["3fa91c"]);
    assert_eq!(named("bella").len(), 2, "a host with two desks is ambiguous");
    assert_eq!(named("laptop"), ["012345"]);
    assert_eq!(named("012345"), ["012345"]);
    assert!(named("abcdef").is_empty());
    assert!(named("Laptop").is_empty());
    assert_eq!(a.short(), "3fa91c");
    // A host spelled as hex is named either way.
    let hexhost = [(a, "beef00")];
    let sel = cards_spec::control::DeskSel::parse("beef00").unwrap();
    assert!(hexhost.iter().all(|(id, h)| sel.matches(id, h)));
}

#[test]
fn a_retrys_selectors_agree_with_its_route_or_conflict() {
    let a = DeskId::parse("desktop-3fa91c0d5e6f708192a3b4c5d6e7f801").unwrap();
    let w1 = WindowId::parse("w1").unwrap();
    let t = |f: &[(&str, &str)]| Target::from_flags(&flags(f)).unwrap();
    assert!(t(&[]).agrees(&a, "bella", w1));
    assert!(t(&[("desk", "3fa91c")]).agrees(&a, "bella", w1));
    assert!(t(&[("desk", "bella"), ("window", "w1")]).agrees(&a, "bella", w1));
    assert!(t(&[("pane", "p9"), ("showing", "x")]).agrees(&a, "bella", w1), "panes and tabs are the desk's");
    assert!(!t(&[("desk", "laptop")]).agrees(&a, "bella", w1));
    assert!(!t(&[("desk", "3fa91d")]).agrees(&a, "bella", w1));
    assert!(!t(&[("window", "w2")]).agrees(&a, "bella", w1));
    assert!(!t(&[("target", "3fa91c/w2")]).agrees(&a, "bella", w1));
}

fn refused(line: &str) -> (Option<u64>, String) {
    match Frame::parse(line.as_bytes()) {
        Ok(f) => panic!("{line}: read as {f:?}"),
        Err(r) => (r.id, r.fault.to_string()),
    }
}

/// §1.3 and §1.4: what is a frame, and what each line that isn't is told.
#[test]
fn frames() {
    let ok = |l: &str| Frame::parse(l.as_bytes()).unwrap_or_else(|r| panic!("{l}: {r:?}"));
    assert_eq!(
        ok(r#"{"id":1,"method":"hello","params":{"role":"cli","protocol":1}}"#),
        Frame::Request { id: 1, method: Method::Hello, params: json!({"role":"cli","protocol":1}).as_object().unwrap().clone() }
    );
    assert_eq!(ok(r#"{"method":"info","id":9007199254740992}"#), Frame::Request { id: 1 << 53, method: Method::Info, params: Map::new() });
    assert_eq!(
        ok(r#"{"method":"desk.summary","params":{"windows":[]}}"#),
        Frame::Notification { method: Method::DeskSummary, params: json!({"windows":[]}).as_object().unwrap().clone() }
    );
    assert_eq!(ok(r#"{"id":3,"result":{}}"#), Frame::Reply { id: 3, outcome: Ok(json!({})) });
    match ok(r#"{"id":4,"error":{"code":"busy","message":"a gesture","why":"gesture","retry_ms":200}}"#) {
        Frame::Reply { id: 4, outcome: Err(f) } => {
            assert_eq!(f.fault, Fault::with(Code::Busy, Why::Gesture));
            assert_eq!(f.extra, json!({"retry_ms": 200}).as_object().unwrap().clone());
        }
        other => panic!("{other:?}"),
    }
    match ok(r#"{"id":5,"error":{"code":"unknown_outcome","message":"m","detail":"desk_gone"}}"#) {
        Frame::Reply { outcome: Err(f), .. } => assert_eq!(f.fault, Fault::with(Code::UnknownOutcome, Why::DeskGone)),
        other => panic!("{other:?}"),
    }
    match ok(r#"{"id":6,"error":{"code":"cancelled","message":"m","why":"grant_ended","detail":{"outcome":"refused"}}}"#) {
        Frame::Reply { outcome: Err(f), .. } => {
            assert_eq!(f.fault, Fault::with(Code::Cancelled, Why::GrantEnded));
            assert_eq!(f.extra["detail"], json!({"outcome": "refused"}));
        }
        other => panic!("{other:?}"),
    }

    let cases: &[(&str, Option<u64>, &str)] = &[
        ("", None, "bad_request"),
        ("[]", None, "bad_request"),
        ("{\"id\":1,\"method\":\"info\"} x", None, "bad_request"),
        (r#"{"id":1,"id":2,"method":"info"}"#, None, "bad_request"),
        (r#"{"id":1,"method":"call","params":{"a":1,"a":2}}"#, None, "bad_request"),
        (r#"{"id":-1,"method":"info"}"#, None, "bad_request"),
        (r#"{"id":1.5,"method":"info"}"#, None, "bad_request"),
        (r#"{"id":"1","method":"info"}"#, None, "bad_request"),
        (r#"{"id":9007199254740993,"method":"info"}"#, None, "bad_request"),
        (r#"{"id":1,"method":"nope"}"#, Some(1), "unknown_method"),
        (r#"{"id":1,"method":"Info"}"#, Some(1), "unknown_method"),
        (r#"{"id":1,"method":7}"#, Some(1), "bad_request"),
        (r#"{"id":1,"method":"info","params":[]}"#, Some(1), "bad_request"),
        (r#"{"id":1,"method":"info","extra":1}"#, Some(1), "bad_request"),
        (r#"{"method":"info"}"#, None, "bad_request"),
        (r#"{"id":2,"method":"routed","params":{}}"#, Some(2), "bad_request"),
        (r#"{"id":2,"method":"desk.cancel"}"#, Some(2), "bad_request"),
        (r#"{"result":{}}"#, None, "bad_request"),
        (r#"{"id":3}"#, Some(3), "bad_request"),
        (r#"{"id":3,"result":{},"error":{"code":"internal","message":"m"}}"#, Some(3), "bad_request"),
        (r#"{"id":3,"result":{},"x":1}"#, Some(3), "bad_request"),
        (r#"{"id":3,"error":{"code":"nope","message":"m"}}"#, Some(3), "bad_request"),
        (r#"{"id":3,"error":{"code":"busy","message":"m"}}"#, Some(3), "bad_request"),
        (r#"{"id":3,"error":{"code":"busy","message":"m","why":"deadline"}}"#, Some(3), "bad_request"),
        (r#"{"id":3,"error":{"code":"stale","message":"m","why":"fold"}}"#, Some(3), "bad_request"),
        (r#"{"id":3,"error":{"code":"unknown_outcome","message":"m","why":"expired"}}"#, Some(3), "bad_request"),
        (r#"{"id":3,"error":{"code":"internal"}}"#, Some(3), "bad_request"),
    ];
    for (line, id, code) in cases {
        assert_eq!(refused(line), (*id, code.to_string()), "{line}");
    }
    assert_eq!(refused("\u{0}\u{1}\u{ff}"), (None, "bad_request".into()));
    assert!(
        matches!(Frame::parse(b"{\"id\":1,\"method\":\"info\",\"params\":{\"x\":\"\xff\"}}"), Err(r) if r.fault.code() == Code::BadRequest)
    );
}

#[test]
fn a_frame_is_at_most_64_kib_with_its_newline() {
    let pad = |n: usize| {
        let head = r#"{"id":1,"method":"call","params":{"p":""#;
        let tail = r#""}}"#;
        format!("{head}{}{tail}", "x".repeat(n - head.len() - tail.len()))
    };
    let fits = pad(FRAME_MAX - 1);
    assert_eq!(fits.len() + 1, FRAME_MAX);
    assert!(Frame::parse(fits.as_bytes()).is_ok());
    let over = pad(FRAME_MAX);
    let r = Frame::parse(over.as_bytes()).unwrap_err();
    assert_eq!((r.id, r.fault), (None, Fault::plain(Code::TooLarge)));
}

#[test]
fn each_role_sends_only_its_own() {
    let cli: Vec<_> = Method::ALL.iter().filter(|m| Role::Cli.may_send(**m)).map(|m| m.as_str()).collect();
    let desk: Vec<_> = Method::ALL.iter().filter(|m| Role::Desk.may_send(**m)).map(|m| m.as_str()).collect();
    assert_eq!(cli, ["info", "call", "watch"]);
    assert_eq!(desk, ["desk.hello", "desk.summary"]);
    let notes: Vec<_> = Method::ALL.iter().filter(|m| m.is_notification()).map(|m| m.as_str()).collect();
    assert_eq!(notes, ["routed", "desk.cancel", "desk.summary"]);
    assert_eq!(Role::parse("cli"), Some(Role::Cli));
    assert_eq!(Role::parse("Desk"), None);
}

fn params<T: serde::de::DeserializeOwned + frame::Check>(v: Value) -> Result<T, String> {
    frame::params::<T>(v.as_object().unwrap()).map_err(|e| e.to_string())
}

const RID: &str = "r1-9c41d2e0-5843210-7f3a0c11d2e94b5a8c6f1e2d3b4a5960";

#[test]
fn every_methods_params() {
    let hello: frame::Hello = params(json!({"role": "desk", "protocol": 1})).unwrap();
    assert_eq!(hello, frame::Hello { role: Role::Desk, protocol: 1 });
    assert!(params::<frame::Hello>(json!({"role": "desk", "protocol": 1, "x": 0})).is_err());
    assert!(params::<frame::Hello>(json!({"role": "relay", "protocol": 1})).is_err());
    assert!(params::<frame::Info>(json!({})).is_ok());
    assert!(params::<frame::Info>(json!({"desk": "bella"})).is_err());

    let call = json!({"request_id": RID, "cmd": "pane.split", "args": {"side": "right"}, "wait_ms": 5000, "deadline_ms": 15000});
    let c: frame::Call = params(call.clone()).unwrap();
    assert_eq!(c.op(), Op::of("pane.split", call["args"].as_object().unwrap(), None, &Target::default()));
    assert_eq!(serde_json::to_value(&c).unwrap(), call, "it writes back what it read");
    let with = |k: &str, v: Value| {
        let mut x = call.clone();
        x[k] = v;
        params::<frame::Call>(x)
    };
    assert!(with("wait_ms", json!(30_000)).is_ok());
    assert!(with("wait_ms", json!(30_001)).is_err());
    assert!(with("deadline_ms", json!(90_000)).is_ok());
    assert!(with("deadline_ms", json!(90_001)).is_err());
    assert!(with("deadline_ms", json!(0)).is_err());
    assert!(with("deadline_ms", json!(1)).is_ok());
    assert!(with("cmd", json!("Pane.split")).is_err());
    assert!(with("cmd", json!("pane..split")).is_err());
    assert!(with("cmd", json!("a.b.c.d.e")).is_err());
    assert!(with("cmd", json!("a.b.c.d")).is_ok());
    assert!(with("cmd", json!("x".repeat(65))).is_err());
    assert!(with("cmd", json!("x".repeat(64))).is_ok());
    assert!(with("cmd", json!("view_2.open")).is_ok(), "digits and _ after the first letter");
    assert!(with("cmd", json!("view-2.open")).is_err());
    assert!(with("cmd", json!("2view.open")).is_err());
    assert!(with("cmd", json!("_view.open")).is_err());
    assert!(with("request_id", json!("r1-9c41d2e0-5843210-7f3a")).is_err());
    assert!(with("args", json!([])).is_err());
    assert!(with("target", json!({"desk": "3fa91c", "pane": "p2"})).is_ok());
    assert!(with("target", json!({"desk": "3fa91c", "room": "p2"})).is_err());
    assert!(with("caller", json!("zero")).is_err(), "the wire carries no caller claim (§2.4)");
    assert!(with("if_rev", json!(-1)).is_err());

    let summary = |w: Value| params::<frame::Summary>(json!({ "windows": w }));
    assert!(summary(json!([{"id": "w1", "any": true, "grant": "g5e0c1a2b3c4d5e6f", "showing": ["zero-1"]}])).is_ok());
    assert!(summary(json!([{"id": "w1", "any": false}])).is_ok());
    assert!(summary(json!([{"id": "w1", "any": true}])).is_err(), "Any without a grant");
    assert!(summary(json!([{"id": "w1", "any": false, "grant": "g5e0c1a2b3c4d5e6f"}])).is_err(), "a grant without Any");
    assert!(summary(json!([{"id": "w1", "any": false}, {"id": "w1", "any": false}])).is_err(), "a window twice");
    assert!(
        summary(json!([{"id": "w1", "any": true, "grant": "g5e0c1a2b3c4d5e6f"}, {"id": "w2", "any": true, "grant": "g5e0c1a2b3c4d5e6f"}]))
            .is_err(),
        "a grant is one window's (§2.4: a fresh one per enabling)"
    );
    assert!(
        summary(json!([{"id": "w1", "any": true, "grant": "g5e0c1a2b3c4d5e6f"}, {"id": "w2", "any": true, "grant": "g5e0c1a2b3c4d5e6e"}]))
            .is_ok()
    );
    assert!(
        summary(json!(
            vec![json!({"id": "w1", "any": false}); 1]
                .into_iter()
                .chain((2..=8).map(|i| json!({"id": format!("w{i}"), "any": false})))
                .collect::<Vec<_>>()
        ))
        .is_ok()
    );
    assert!(summary(json!((1..=9).map(|i| json!({"id": format!("w{i}"), "any": false})).collect::<Vec<_>>())).is_err());
    assert!(summary(json!([{"id": "w1", "any": false, "showing": vec!["c"; 9]}])).is_ok());
    assert!(summary(json!([{"id": "w1", "any": false, "showing": vec!["c"; 10]}])).is_err());

    let hello = json!({"instance": "desktop-3fa91c0d5e6f708192a3b4c5d6e7f801", "host": "bella", "version": "0.9.3 (a965a58)", "daemon": {"boot_id": "b-1", "generation": 2, "pid": 41}});
    assert!(params::<frame::DeskHello>(hello.clone()).is_ok());
    let dh = |k: &str, v: Value| {
        let mut x = hello.clone();
        x[k] = v;
        params::<frame::DeskHello>(x)
    };
    assert!(dh("host", json!("bel la")).is_err());
    assert!(dh("host", json!("3fa91c")).is_ok(), "a host may look like hex");
    assert!(dh("host", json!("h".repeat(65))).is_err());
    assert!(dh("version", json!("")).is_err());
    assert!(dh("version", json!("v\n1")).is_err());
    assert!(dh("version", json!("v".repeat(65))).is_err());
    assert!(dh("version", json!("v".repeat(64))).is_ok());
    assert!(dh("daemon", json!({"boot_id": "", "generation": 2, "pid": 41})).is_ok(), "an older daemon has no boot id");
    assert!(dh("daemon", json!({"boot_id": "x".repeat(129), "generation": 2, "pid": 41})).is_err());
    assert!(dh("daemon", json!({"boot_id": "x".repeat(128), "generation": 2, "pid": 41})).is_ok());
    assert!(dh("instance", json!("desktop-3FA91C0D5E6F708192A3B4C5D6E7F801")).is_err());

    let seen: frame::Seen = params(json!({"state": {"is": "committed", "window": "w1", "grant": "g5e0c1a2b3c4d5e6f"}})).unwrap();
    assert_eq!(seen.state.unwrap().is, frame::EntryState::Committed);
    assert_eq!(params::<frame::Seen>(json!({})).unwrap(), frame::Seen { state: None });
    assert!(params::<frame::DeskCancel>(json!({"request_id": RID, "call": 7})).is_ok());
    assert!(params::<frame::DeskSeen>(json!({"request_id": RID})).is_ok());
    assert!(params::<frame::Routed>(json!({"request_id": RID, "desk": "desktop-3fa91c0d5e6f708192a3b4c5d6e7f801"})).is_ok());
}

/// `hello`'s answer, checked as a desk or the CLI reads it.
#[test]
fn the_welcome_is_bounded() {
    let welcome =
        json!({"relay_boot": "0".repeat(32), "features": [], "daemon": {"pid": 41, "generation": 2, "boot_id": "b-1", "profile": null}});
    let w: frame::Welcome = params(welcome.clone()).unwrap();
    assert_eq!(w.daemon.life(), frame::DaemonLife { boot_id: "b-1".into(), generation: 2, pid: 41 });
    let with = |k: &str, v: Value| {
        let mut x = welcome.clone();
        x[k] = v;
        params::<frame::Welcome>(x)
    };
    let feature = |n: usize| json!((0..n).map(|i| format!("f{i}")).collect::<Vec<_>>());
    assert!(with("features", feature(16)).is_ok());
    assert!(with("features", feature(17)).is_err());
    assert!(with("features", json!(["own"])).is_ok(), "Own's, later (§8)");
    assert!(with("features", json!([""])).is_err());
    assert!(with("features", json!(["x".repeat(32)])).is_ok());
    assert!(with("features", json!(["x".repeat(33)])).is_err());
    assert!(with("daemon", json!({"pid": 41, "generation": 2, "boot_id": "x".repeat(129), "profile": null})).is_err());
    assert!(with("daemon", json!({"pid": 41, "generation": 2, "boot_id": "", "profile": "work"})).is_ok());
    assert!(with("daemon", json!({"pid": 41, "generation": 2, "boot_id": "b", "profile": ""})).is_err());
    assert!(with("daemon", json!({"pid": 41, "generation": 2, "boot_id": "b", "profile": "p".repeat(64)})).is_ok());
    assert!(with("daemon", json!({"pid": 41, "generation": 2, "boot_id": "b", "profile": "p".repeat(65)})).is_err());
    assert!(with("relay_boot", json!("0".repeat(31))).is_err());
}

#[test]
fn only_the_reads_are_reads() {
    let read = |c: &str| frame::Cmd::parse(c).unwrap().is_read();
    assert!(read("state") && read("commands") && read("log"));
    assert!(!read("pane.split") && !read("session.open") && !read("watch") && !read("state.x"));
}

#[test]
fn a_desk_call_carries_its_call_whole() {
    let call: frame::Call = params(json!({"request_id": RID, "target": {"pane": "p2"}, "cmd": "tab.show", "args": {"tab": "t7"}, "if_rev": 418, "wait_ms": 5000, "deadline_ms": 15000})).unwrap();
    let w1 = WindowId::parse("w1").unwrap();
    let g = cards_spec::control::GrantId::parse("g5e0c1a2b3c4d5e6f").unwrap();
    let dc = frame::DeskCall::of(&call, w1, g, 14_000, Some(4242));
    let line = frame::request(9, Method::DeskCall, &dc);
    assert!(line.ends_with('\n') && !line[..line.len() - 1].contains('\n'));
    let Frame::Request { id: 9, method: Method::DeskCall, params: p } = Frame::parse(line.trim_end().as_bytes()).unwrap() else { panic!() };
    let back: frame::DeskCall = frame::params(&p).unwrap();
    assert_eq!(back, dc);
    assert_eq!(back.call().op(), call.op(), "the desk hashes what the CLI sent");
    assert_eq!(back.deadline_ms, 14_000);
    assert_eq!(back.call().deadline_ms, 14_000);
    assert_eq!((back.window, back.grant, back.peer_pid), (w1, g, Some(4242)));
    // A desk checks what the relay hands it as the relay checked the call.
    let mut v = serde_json::to_value(&dc).unwrap();
    v["wait_ms"] = json!(30_001);
    assert!(frame::params::<frame::DeskCall>(v.as_object().unwrap()).is_err());
    v["wait_ms"] = json!(30_000);
    assert!(frame::params::<frame::DeskCall>(v.as_object().unwrap()).is_ok());
    v["deadline_ms"] = json!(0);
    assert!(frame::params::<frame::DeskCall>(v.as_object().unwrap()).is_err());
}

#[test]
fn replies_and_refusals_are_one_line_each() {
    let f = frame::Failure::new(Fault::with(Code::NotAllowed, Why::IdPredatesGrant), "mint a new id");
    let line = frame::reply(7, Err::<&Value, _>(&f));
    assert_eq!(line, "{\"id\":7,\"error\":{\"code\":\"not_allowed\",\"message\":\"mint a new id\",\"why\":\"id_predates_grant\"}}\n");
    let Frame::Reply { id: 7, outcome: Err(back) } = Frame::parse(line.trim_end().as_bytes()).unwrap() else { panic!() };
    assert_eq!(back, f);
    let u = frame::Failure::new(Fault::with(Code::UnknownOutcome, Why::SeveralDesks), "give --desk");
    assert_eq!(u.to_json(), json!({"code": "unknown_outcome", "message": "give --desk", "detail": "several_desks"}));
    let mut extra = frame::Failure::new(Fault::with(Code::Cancelled, Why::GrantEnded), "m");
    extra.extra.insert("rev".into(), json!(3));
    extra.extra.insert("detail".into(), json!({"outcome": "refused", "at": 1}));
    assert_eq!(
        frame::reply(1, Err::<&Value, _>(&extra)),
        "{\"id\":1,\"error\":{\"code\":\"cancelled\",\"message\":\"m\",\"why\":\"grant_ended\",\"detail\":{\"at\":1,\"outcome\":\"refused\"},\"rev\":3}}\n",
        "the same bytes in both map orders"
    );
    assert_eq!(frame::reply(2, Ok(&json!({"z": 1, "a": {"y": 2, "b": 3}}))), "{\"id\":2,\"result\":{\"a\":{\"b\":3,\"y\":2},\"z\":1}}\n");
    assert_eq!(
        frame::notification(Method::Routed, &json!({"request_id": RID, "desk": "d"})),
        format!("{{\"method\":\"routed\",\"params\":{{\"desk\":\"d\",\"request_id\":\"{RID}\"}}}}\n")
    );
    let ok = frame::reply(8, Ok(&json!({"desks": []})));
    assert_eq!(Frame::parse(ok.trim_end().as_bytes()).unwrap(), Frame::Reply { id: 8, outcome: Ok(json!({"desks": []})) });
    let r = Frame::parse(br#"{"id":5,"method":"nope"}"#).unwrap_err();
    let line = frame::refusal(&r);
    let v: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(v["id"], json!(5));
    assert_eq!(v["error"]["code"], json!("unknown_method"));
    let r = Frame::parse(b"nope").unwrap_err();
    let v: Value = serde_json::from_str(&frame::refusal(&r)).unwrap();
    assert_eq!(v["id"], Value::Null);
    assert_eq!(frame::not_yet(Method::Watch).fault, Fault::with(Code::Unsupported, Why::Phase));
    // A field of its own never stands in for the code, message or reason.
    let mut forged = frame::Failure::new(Fault::with(Code::Busy, Why::Gesture), "m");
    for (k, v) in [("code", "internal"), ("message", "x"), ("why", "fold")] {
        forged.extra.insert(k.into(), json!(v));
    }
    assert_eq!(forged.to_json(), json!({"code": "busy", "message": "m", "why": "gesture"}));
    assert_eq!(
        frame::reply(3, Err::<&Value, _>(&forged)),
        "{\"id\":3,\"error\":{\"code\":\"busy\",\"message\":\"m\",\"why\":\"gesture\"}}\n"
    );
}

/// `docs/control.md` is the design embedded byte for byte below its line:
/// the workspace's v4.1, the one Shady approved (`## Round 5 (v4.1)`).
#[test]
fn the_design_is_embedded_byte_for_byte() {
    use sha2::Digest as _;
    let doc = std::fs::read(format!("{}/../../docs/control.md", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let line = b"\n---\n\n";
    let at = doc.windows(line.len()).position(|w| w == line).expect("the line under the note") + line.len();
    let hex: String = sha2::Sha256::digest(&doc[at..]).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, DESIGN_SHA256, "below the line isn't v4.1");
}

const DESIGN_SHA256: &str = "7ce22ddaeac8a2ba15c11541918a4182957124da942640a53e46a3b9d2813629";
