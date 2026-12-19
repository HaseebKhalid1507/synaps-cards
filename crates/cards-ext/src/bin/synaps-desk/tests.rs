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
fn every_global_flag_has_its_place() {
    let (g, a) = parsed(
        "--desk 3fa91c --window w1 --pane p2 --tab t3 --showing zero-1 --if-rev 7 --wait 2s --timeout 9s --profile work --socket /s --human pane split",
    );
    let want = Globals {
        desk: Some("3fa91c".into()),
        window: Some("w1".into()),
        pane: Some("p2".into()),
        tab: Some("t3".into()),
        showing: Some("zero-1".into()),
        if_rev: Some(7),
        wait_ms: Some(2_000),
        timeout_ms: Some(9_000),
        profile: Some("work".into()),
        socket: Some("/s".into()),
        human: true,
        ..Globals::default()
    };
    assert_eq!((g, a), (want, Ask::Call { cmd: "pane.split".into(), args: Map::new() }));
    assert_eq!(parsed("--target 3fa91c/w1 state").0.target.as_deref(), Some("3fa91c/w1"));
    let twice = vec!["state".to_string(), "--args".into(), "{}".into(), "--args".into(), "{}".into()];
    assert_eq!(cli::parse(&twice).unwrap_err(), "--args is given once");
}

/// Unix paths: the relay is Unix only in this version (§1.6).
#[cfg(unix)]
#[test]
fn where_the_relay_is() {
    use std::ffi::OsString;
    use std::path::PathBuf;
    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v))
    }
    let none = parsed("state").0;
    let home = [("HOME", "/h")];
    assert_eq!(cli::socket(&none, &env(&home)), Ok(PathBuf::from("/h/.synaps-cli/run/synaps-desk-control.sock")));
    assert_eq!(
        cli::socket(&parsed("--profile work state").0, &env(&home)),
        Ok(PathBuf::from("/h/.synaps-cli/run/synaps-desk-control-work.sock"))
    );
    let prof = [("HOME", "/h"), ("SYNAPS_PROFILE", "p")];
    assert_eq!(cli::socket(&none, &env(&prof)), Ok(PathBuf::from("/h/.synaps-cli/run/synaps-desk-control-p.sock")));
    assert_eq!(
        cli::socket(&parsed("--profile work state").0, &env(&prof)),
        Ok(PathBuf::from("/h/.synaps-cli/run/synaps-desk-control-work.sock")),
        "the flag first"
    );
    let empty = [("HOME", "/h"), ("SYNAPS_PROFILE", ""), ("SYNAPS_DESK_CONTROL_SOCKET", "")];
    assert_eq!(cli::socket(&none, &env(&empty)), Ok(PathBuf::from("/h/.synaps-cli/run/synaps-desk-control.sock")), "empty is unset");
    let set = [("HOME", "/h"), ("SYNAPS_DESK_CONTROL_SOCKET", "/e.sock")];
    assert_eq!(cli::socket(&none, &env(&set)), Ok(PathBuf::from("/e.sock")));
    assert_eq!(cli::socket(&parsed("--socket /f.sock state").0, &env(&set)), Ok(PathBuf::from("/f.sock")), "the flag first");
    assert!(cli::socket(&none, &env(&[])).is_err(), "no HOME");
    assert!(cli::socket(&none, &env(&[("HOME", "rel")])).is_err(), "a relative HOME");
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
    assert_eq!(cli::reply_wait(&c), std::time::Duration::from_millis(17_000), "the deadline and 2 s");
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
        assert!(v["error"]["message"].as_str().unwrap().starts_with("no reply by the deadline"), "{v}");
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

    /// The relay's other answers, one connection each: `info`'s result as
    /// it is, past another id's error; a relay that closes at hello; a hello refused for its protocol (exit 9) or for load (exit
    /// 3, nothing to talk to); a line the relay refuses whole, with no id.
    #[test]
    fn a_played_relays_other_answers() {
        let dir = std::env::temp_dir().join(format!("synaps-desk-cli-other-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("r.sock");
        let l = UnixListener::bind(&sock).unwrap();
        const WELCOME: &str = r#"{"id":0,"result":{"relay_boot":"00000000000000000000000000000000","features":[],"daemon":{"pid":1,"generation":1,"boot_id":"b","profile":null}}}"#;
        let script: Vec<(Option<Value>, Option<Value>)> = vec![
            (None, Some(json!([{"id": 7, "error": {"code": "busy", "message": "not this call's"}}, {"id": 1, "result": {"desks": []}}]))),
            (Some(Value::Null), None),
            (
                None,
                Some(
                    json!([{"method": "routed", "params": {"request_id": "r", "desk": "desktop-3fa91c"}}, {"id": 1, "result": {"request_id": "r", "result": {"pane": "p3"}, "rev": 4}}]),
                ),
            ),
            (Some(json!({"id": 0, "error": {"code": "protocol", "message": "this relay speaks protocol 1"}})), None),
            (Some(json!({"id": 0, "error": {"code": "overloaded", "message": "at most 64 cli connections"}})), None),
            (None, Some(json!({"id": null, "error": {"code": "too_large", "message": "a frame is at most 65536 bytes"}}))),
        ];
        let relay = std::thread::spawn(move || {
            for (hello, answer) in script {
                let (s, _) = l.accept().unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut w = s;
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                match hello {
                    Some(Value::Null) => continue,
                    Some(h) => {
                        writeln!(w, "{h}").unwrap();
                        continue;
                    }
                    None => {}
                }
                writeln!(w, "{WELCOME}").unwrap();
                line.clear();
                r.read_line(&mut line).unwrap();
                match answer.unwrap() {
                    Value::Array(lines) => lines.iter().for_each(|l| writeln!(w, "{l}").unwrap()),
                    one => writeln!(w, "{one}").unwrap(),
                }
            }
        });
        let s = sock.display();
        assert_eq!(run(&format!("--socket {s} info")), (0, json!({"ok": true, "result": {"desks": []}})), "another id's error is skipped");
        let (code, v) = run(&format!("--socket {s} state"));
        assert_eq!((code, v["error"]["message"].clone()), (3, json!("the relay's hello: closed")), "{v}");
        let (code, v) = run(&format!("--socket {s} state"));
        assert_eq!(
            (code, v["result"].clone(), v["rev"].clone()),
            (0, json!({"pane": "p3"}), json!(4)),
            "a call's answer, its fields beside ok: {v}"
        );
        let (code, v) = run(&format!("--socket {s} state"));
        assert_eq!((code, v["error"]["code"].clone()), (9, json!("protocol")), "{v}");
        let (code, v) = run(&format!("--socket {s} state"));
        assert_eq!((code, v["error"]["code"].clone()), (3, json!("overloaded")), "a refused hello is nothing to talk to: {v}");
        let (code, v) = run(&format!("--socket {s} state"));
        assert_eq!((code, v["error"]["code"].clone()), (2, json!("too_large")), "{v}");
        relay.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
