//! The CLI's words and output (§3.5), and its exits against the spec's
//! table; then, on Unix, the CLI against a relay that isn't there and one
//! played here.

use cards_spec::control::code::{Code, Fault, Why};
use cards_spec::control::rid::{BootTag, Clock, RequestId};
use serde_json::{Map, Value, json};

use super::cli::{self, Ask, Globals};

fn argv(s: &str) -> Vec<String> {
    s.split_whitespace().map(String::from).collect()
}

fn parsed(s: &str) -> (Globals, Ask) {
    cli::parse(&argv(s)).unwrap()
}

fn args(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

#[test]
fn a_noun_and_a_verb_are_one_command() {
    let (g, a) = parsed("--request-id RID pane split --side right");
    assert_eq!(g.request_id.as_deref(), Some("RID"));
    assert_eq!(a, Ask::Call { cmd: "pane.split".into(), args: args(json!({"side": "right"})) });
    let (g, a) = parsed("tab show t7 --if-rev 418");
    assert_eq!(g.if_rev, Some(418));
    assert_eq!(a, Ask::Call { cmd: "tab.show".into(), args: args(json!({"_": ["t7"]})) });
    let (g, a) = parsed("session open zero-17664 --split right --wait 10s");
    assert_eq!(g.wait_ms, Some(10_000));
    assert_eq!(a, Ask::Call { cmd: "session.open".into(), args: args(json!({"_": ["zero-17664"], "split": "right"})) });
}

#[test]
fn the_reads_are_one_word() {
    assert_eq!(parsed("state").1, Ask::Call { cmd: "state".into(), args: Map::new() });
    assert_eq!(parsed("commands --all").1, Ask::Call { cmd: "commands".into(), args: args(json!({"all": true})) });
    let (g, a) = parsed("log --request-id r1-x --last 20");
    assert_eq!(g.request_id, None, "the read's own id is fresh");
    assert_eq!(a, Ask::Call { cmd: "log".into(), args: args(json!({"request_id": "r1-x", "last": "20"})) });
}

#[test]
fn the_clis_own_words() {
    assert_eq!(parsed("request-id").1, Ask::RequestId);
    assert_eq!(parsed("info").1, Ask::Info);
    assert_eq!(parsed("watch").1, Ask::Watch);
    assert_eq!(parsed("").1, Ask::Help(None));
    assert_eq!(parsed("pane split --help").1, Ask::Help(None));
    assert_eq!(parsed("help pane.split").1, Ask::Help(Some("pane.split".into())));
    assert!(parsed("--human state").0.human);
}

#[test]
fn a_bad_call_is_said_before_any_socket() {
    for bad in [
        "pane",
        "request-id now",
        "Pane.Split",
        "pane split --wait soon",
        "pane split --wait 5h",
        "pane split --if-rev -1",
        "pane split --side a --side b",
        "pane split --desk a --desk b",
        "pane split --window",
        "pane split --args [1]",
    ] {
        assert!(cli::parse(&argv(bad)).is_err(), "{bad}");
    }
    let typed = vec!["pane".to_string(), "split".into(), "--args".into(), "{\"side\":\"right\"}".into(), "--side".into(), "left".into()];
    assert!(cli::parse(&typed).is_err(), "one arg twice");
    let typed = vec!["pane".to_string(), "split".into(), "--args".into(), "{\"ratio\":40,\"focus\":false}".into()];
    assert_eq!(cli::parse(&typed).unwrap().1, Ask::Call { cmd: "pane.split".into(), args: args(json!({"ratio": 40, "focus": false})) });
    assert_eq!(parsed("pane split --side=right").1, Ask::Call { cmd: "pane.split".into(), args: args(json!({"side": "right"})) });
}

#[test]
fn durations() {
    assert_eq!(cli::duration("5s"), Ok(5_000));
    assert_eq!(cli::duration("500ms"), Ok(500));
    assert_eq!(cli::duration("2m"), Ok(120_000));
    assert_eq!(cli::duration("7"), Ok(7_000));
    for bad in ["", "s", "1h", "-1s", "1.5s", "99999999999999999999m"] {
        assert!(cli::duration(bad).is_err(), "{bad}");
    }
}

fn rid() -> RequestId {
    RequestId::mint(Clock { boot: BootTag::parse("9c41d2e0").unwrap(), ms: 5_843_210 }, [7; 16])
}

#[test]
fn the_call_frame() {
    let g = parsed("--target 3fa91c/w1 --if-rev 3 pane split").0;
    let c = cli::call(&g, "pane.split", Map::new(), rid()).unwrap();
    assert_eq!((c.wait_ms, c.deadline_ms, c.if_rev), (5_000, 15_000, Some(3)), "the timeout is --wait plus 10 s");
    let v = serde_json::to_value(&c).unwrap();
    assert_eq!(v["target"], json!({"desk": "3fa91c", "window": "w1"}));
    let g = parsed("pane split").0;
    let v = serde_json::to_value(cli::call(&g, "pane.split", Map::new(), rid()).unwrap()).unwrap();
    assert!(v.get("target").is_none(), "no flags, no target: §2.5's default");
    let g = parsed("--wait 30s --timeout 90s pane split").0;
    assert!(cli::call(&g, "pane.split", Map::new(), rid()).is_ok());
    for bad in [
        "--wait 31s pane split",
        "--timeout 91s pane split",
        "--timeout 0ms pane split",
        "--target 3fa91c --desk 3fa91c pane split",
        "--showing x --window w1 pane split",
    ] {
        assert!(cli::call(&parsed(bad).0, "pane.split", Map::new(), rid()).is_err(), "{bad}");
    }
}

/// Every code's exit is the spec's table (`fixtures/control/codes.json`),
/// as the CLI reads an error off the wire.
#[test]
fn each_code_exits_as_the_table_says() {
    let table: Value = serde_json::from_str(include_str!("../../../../../fixtures/control/codes.json")).unwrap();
    let mut n = 0;
    for row in table["codes"].as_array().unwrap() {
        let code = row["code"].as_str().unwrap();
        let mut e = json!({"code": code, "message": "m"});
        if let Some(w) = row["why"].as_array().and_then(|w| w.first()) {
            e[row["reason_key"].as_str().unwrap()] = w.clone();
        }
        let o = cli::failed(Some("r"), None, e);
        assert_eq!(u64::from(o.exit), row["exit"].as_u64().unwrap(), "{code}");
        n += 1;
    }
    assert_eq!(n, 24);
    assert_eq!(cli::failed(None, None, json!({"code": "from_the_future", "message": "m"})).exit, 9, "an older CLI");
}

#[test]
fn the_output_is_one_object() {
    let called = json!({"request_id": "r", "result": {"pane": "p3"}, "target": {"desk": "d", "window": "w1"}, "rev": 418, "subject": "any", "grant": "g", "life": {}});
    let o = cli::ok("r", called);
    assert_eq!(o.exit, 0);
    assert_eq!(o.json["ok"], true);
    assert_eq!((o.json["result"].clone(), o.json["rev"].clone()), (json!({"pane": "p3"}), json!(418)));
    assert_eq!(cli::ok("r", json!({"pane": "p3"})).json, json!({"ok": true, "request_id": "r", "result": {"pane": "p3"}}));
    let o = cli::failed(Some("r"), Some("desktop-3fa91c"), json!({"code": "stale", "message": "w1 is at rev 421"}));
    assert_eq!(
        o.json,
        json!({"ok": false, "request_id": "r", "error": {"code": "stale", "message": "w1 is at rev 421"}, "target": {"desk": "desktop-3fa91c"}})
    );
    assert_eq!(o.exit, 5);
    let o = cli::own(None, Fault::with(Code::Busy, Why::Gesture), "a gesture");
    assert_eq!(cli::human(&o), "busy (gesture): a gesture");
    assert_eq!(cli::human(&cli::ok("r", json!(1))), "ok r 1");
}

#[test]
fn help_is_usage_and_exits_0() {
    let mut out = Vec::new();
    assert_eq!(super::run(&argv("--help"), &mut out), 0);
    assert!(String::from_utf8(out).unwrap().starts_with("usage: synaps-desk"));
    let mut out = Vec::new();
    assert_eq!(super::run(&argv("pane"), &mut out), 2);
    let v: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(v["error"]["code"], "bad_params");
}

#[cfg(unix)]
mod unix {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    use super::*;

    fn run(s: &str) -> (u8, Value) {
        let mut out = Vec::new();
        let code = crate::run(&argv(s), &mut out);
        (code, serde_json::from_slice(&out).unwrap())
    }

    #[test]
    fn a_minted_id_is_this_hosts_and_fresh() {
        let (code, v) = run("request-id");
        assert_eq!(code, 0);
        let id = RequestId::parse(v.as_str().unwrap()).unwrap();
        let now = crate::clock::now().unwrap();
        assert_eq!(id.boot(), now.boot);
        assert!(id.check(now).is_ok(), "fresh, and never from the future");
        let (_, w) = run("request-id");
        assert_ne!(v, w);
    }

    #[test]
    fn no_relay_is_unavailable_exit_3() {
        let dir = std::env::temp_dir().join(format!("synaps-desk-cli-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let (code, v) = run(&format!("--socket {}/none.sock state", dir.display()));
        assert_eq!((code, v["error"]["code"].clone()), (3, json!("unavailable")));
        assert!(v["request_id"].as_str().unwrap().starts_with("r1-"), "the id is said even so");
        let (code, v) = run(&format!("--socket {}/none.sock --request-id nope state", dir.display()));
        assert_eq!((code, v["error"]["code"].clone()), (2, json!("bad_request")));
    }

    /// A relay played here: the CLI's hello, its call, a `routed`, then the
    /// answer; and a relay that never answers, which is `timeout`.
    #[test]
    fn against_a_played_relay() {
        let dir = std::env::temp_dir().join(format!("synaps-desk-cli-relay-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("r.sock");
        let l = UnixListener::bind(&sock).unwrap();
        let relay = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for answer in [true, false] {
                let (s, _) = l.accept().unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut w = s;
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                seen.push(serde_json::from_str::<Value>(&line).unwrap());
                w.write_all(b"{\"id\":0,\"result\":{\"relay_boot\":\"00000000000000000000000000000000\",\"features\":[],\"daemon\":{\"pid\":1,\"generation\":1,\"boot_id\":\"b\",\"profile\":null}}}\n").unwrap();
                line.clear();
                r.read_line(&mut line).unwrap();
                let call: Value = serde_json::from_str(&line).unwrap();
                let rid = call["params"]["request_id"].clone();
                seen.push(call);
                if answer {
                    w.write_all(
                        format!("{}\n", json!({"method": "routed", "params": {"request_id": rid, "desk": "desktop-3fa91c"}})).as_bytes(),
                    )
                    .unwrap();
                    w.write_all(
                        b"{\"id\":1,\"error\":{\"code\":\"not_allowed\",\"message\":\"the focused pane\",\"why\":\"focused_pane\"}}\n",
                    )
                    .unwrap();
                } else {
                    let mut rest = String::new();
                    let _ = r.read_line(&mut rest);
                }
            }
            seen
        });
        let (code, v) = run(&format!("--socket {} --wait 0s --timeout 300ms pane split --side right", sock.display()));
        assert_eq!(code, 4, "{v}");
        assert_eq!(v["error"]["why"], "focused_pane");
        assert_eq!(v["target"], json!({"desk": "desktop-3fa91c"}));
        let (code, v) = run(&format!("--socket {} --wait 0s --timeout 1ms state", sock.display()));
        assert_eq!((code, v["error"]["code"].clone()), (10, json!("timeout")), "the deadline and 2 s: no reply");
        let seen = relay.join().unwrap();
        assert_eq!(seen[0], json!({"id": 0, "method": "hello", "params": {"role": "cli", "protocol": 1}}));
        let p = &seen[1]["params"];
        assert_eq!(
            (seen[1]["method"].clone(), p["cmd"].clone(), p["args"].clone()),
            (json!("call"), json!("pane.split"), json!({"side": "right"}))
        );
        assert_eq!((p["wait_ms"].clone(), p["deadline_ms"].clone()), (json!(0), json!(300)));
        assert_eq!(seen[3]["params"]["cmd"], "state");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
