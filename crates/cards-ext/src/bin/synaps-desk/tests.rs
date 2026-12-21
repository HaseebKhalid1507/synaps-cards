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
    // The filter is given once: a second, by --args, is refused, not
    // overwritten.
    let both = ["log", "--request-id", "r1-x", "--args", r#"{"request_id":"r1-y"}"#].map(String::from);
    assert!(cli::parse(&both).is_err());
}

#[test]
fn the_clis_own_words() {
    assert_eq!(parsed("request-id").1, Ask::RequestId);
    assert_eq!(parsed("info").1, Ask::Info);
    assert_eq!(parsed("watch").1, Ask::Watch);
    assert_eq!(parsed("").1, Ask::Help(None));
    assert_eq!(parsed("pane split --help").1, Ask::Help(None));
    assert_eq!(parsed("help pane.split").1, Ask::Help(Some("pane.split".into())));
    // The CLI's spelling too: a noun and its verb are one command.
    assert_eq!(parsed("help pane split").1, Ask::Help(Some("pane.split".into())));
    assert_eq!(parsed("help state").1, Ask::Help(Some("state".into())));
    assert!(cli::parse(&argv("help pane split now")).is_err(), "one command");
    assert!(cli::parse(&argv("help Pane.Split")).is_err(), "not a command's name");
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

/// No environment at all: no socket and no cache to be found.
fn bare_env(_: &str) -> Option<std::ffi::OsString> {
    None
}

#[test]
fn help_is_usage_and_exits_0() {
    let mut out = Vec::new();
    assert_eq!(super::run(&argv("--help"), &bare_env, &mut out), 0);
    assert_eq!(String::from_utf8(out).unwrap(), cli::USAGE, "no cache: the usage alone");
    let mut out = Vec::new();
    assert_eq!(super::run(&argv("pane"), &bare_env, &mut out), 2);
    let v: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(v["error"]["code"], "bad_params");
    // A command's own help is the desk's: with no relay to ask (and no
    // cache), said so with its code's exit, never the usage as if it were
    // looked up. Windows' CLI is Unix only in this version.
    let want = if cfg!(unix) { Code::Unavailable.exit() } else { Code::Unsupported.exit() };
    for human in ["", "--human "] {
        let mut out = Vec::new();
        let code = super::run(&argv(&format!("{human}help pane.split")), &bare_env, &mut out);
        let text = String::from_utf8(out).unwrap();
        assert_eq!(code, want, "{text}");
        assert!(!text.contains("usage:"), "{text}");
    }
    let mut out = Vec::new();
    assert_eq!(super::run(&argv("help Pane"), &bare_env, &mut out), 2, "not a command's name: fix the call");
    let mut out = Vec::new();
    assert_eq!(super::run(&argv("help"), &bare_env, &mut out), 0, "help alone is the usage");
}

#[cfg(unix)]
mod unix {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    use super::*;

    /// A signal mid-read or mid-write is tried again, on the same deadline;
    /// a timeout is the deadline; anything else is the connection lost.
    #[test]
    fn an_interrupted_io_is_tried_again() {
        use crate::unix::{Lost, lost};
        use std::io::{Error, ErrorKind};
        assert!(lost(Error::from(ErrorKind::Interrupted)).is_none());
        assert!(matches!(lost(Error::from(ErrorKind::WouldBlock)), Some(Lost::Timeout)));
        assert!(matches!(lost(Error::from(ErrorKind::TimedOut)), Some(Lost::Timeout)));
        assert!(matches!(lost(Error::from(ErrorKind::BrokenPipe)), Some(Lost::Closed(_))));
    }

    fn run(s: &str) -> (u8, Value) {
        let mut out = Vec::new();
        let code = crate::run(&argv(s), &bare_env, &mut out);
        (code, serde_json::from_slice(&out).unwrap())
    }

    /// Shady's B11: the id alone on its line, not JSON, so the shell's
    /// `RID=$(synaps-desk request-id)` takes it as it is; `--human` too.
    #[test]
    fn a_minted_id_is_this_hosts_and_fresh() {
        let raw = |s: &str| {
            let mut out = Vec::new();
            let code = crate::run(&argv(s), &bare_env, &mut out);
            (code, String::from_utf8(out).unwrap())
        };
        let (code, text) = raw("request-id");
        assert_eq!(code, 0);
        let line = text.strip_suffix('\n').expect("one line");
        assert!(!line.contains('"') && !line.contains('\n'), "{text:?}");
        let id = RequestId::parse(line).unwrap();
        let now = crate::clock::now().unwrap();
        assert_eq!(id.boot(), now.boot);
        assert!(id.check(now).is_ok(), "fresh, and never from the future");
        let (_, other) = raw("request-id");
        assert_ne!(text, other);
        let (code, human) = raw("--human request-id");
        assert_eq!(code, 0);
        assert!(RequestId::parse(human.trim_end()).is_ok(), "{human:?}");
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
                        format!(
                            "{}\n",
                            json!({"method": "routed", "params": {"request_id": rid, "desk": "desktop-3fa91c0d5e6f708192a3b4c5d6e7f801"}})
                        )
                        .as_bytes(),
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
        assert_eq!(v["target"], json!({"desk": "desktop-3fa91c0d5e6f708192a3b4c5d6e7f801"}));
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

    /// The relay's other answers, one connection each: a reply to an id the
    /// CLI never asked (`protocol`); a relay that closes at hello; a call's
    /// answer; a hello refused for its protocol (exit 9) or for load (exit
    /// 7, its code's); a line the relay refuses whole, with no id.
    #[test]
    fn a_played_relays_other_answers() {
        let dir = std::env::temp_dir().join(format!("synaps-desk-cli-other-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("r.sock");
        let l = UnixListener::bind(&sock).unwrap();
        const WELCOME: &str = r#"{"id":0,"result":{"relay_boot":"00000000000000000000000000000000","features":[],"daemon":{"pid":1,"generation":1,"boot_id":"b","profile":null}}}"#;
        let script: Vec<(Option<Value>, Option<Value>)> = vec![
            (None, Some(json!([{"id": 7, "result": {"desks": []}}, {"id": 1, "result": {"desks": []}}]))),
            (Some(Value::Null), None),
            (
                None,
                Some(
                    json!([{"method": "routed", "params": {"request_id": "r1-9c41d2e0-5843210-7f3a0c11d2e94b5a8c6f1e2d3b4a5960", "desk": "desktop-3fa91c0d5e6f708192a3b4c5d6e7f801"}}, {"id": 1, "result": {"request_id": "r1-9c41d2e0-5843210-7f3a0c11d2e94b5a8c6f1e2d3b4a5960", "result": {"pane": "p3"}, "rev": 4}}]),
                ),
            ),
            (Some(json!({"id": 0, "error": {"code": "protocol", "message": "this relay speaks protocol 1"}})), None),
            (Some(json!({"id": 0, "error": {"code": "overloaded", "message": "at most 64 cli connections"}})), None),
            (None, Some(json!({"id": null, "error": {"code": "too_large", "message": "a frame is at most 65536 bytes"}}))),
            (None, Some(json!({"id": null, "error": {"code": "too_large", "message": "m"}, "and": "more"}))),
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
                // The CLI may be gone already (a reply to an id it never
                // asked ends it): what it doesn't read is dropped.
                match answer.unwrap() {
                    Value::Array(lines) => lines.iter().for_each(|l| {
                        let _ = writeln!(w, "{l}");
                    }),
                    one => {
                        let _ = writeln!(w, "{one}");
                    }
                }
            }
        });
        let s = sock.display();
        let (code, v) = run(&format!("--socket {s} info"));
        assert_eq!((code, v["error"]["code"].clone()), (9, json!("protocol")), "a reply to an id never asked: {v}");
        assert!(v["error"]["message"].as_str().unwrap().contains("a reply to 7, which wasn't asked"), "{v}");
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
        assert_eq!((code, v["error"]["code"].clone()), (7, json!("overloaded")), "the code's own exit (B10): {v}");
        let (code, v) = run(&format!("--socket {s} state"));
        assert_eq!((code, v["error"]["code"].clone()), (2, json!("too_large")), "{v}");
        let (code, v) = run(&format!("--socket {s} state"));
        assert_eq!((code, v["error"]["code"].clone()), (9, json!("protocol")), "a refusal is the id and the error alone: {v}");
        relay.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A relay played by `script`: each connection is handed to it.
    fn played(
        name: &str,
        script: Vec<Box<dyn FnOnce(std::os::unix::net::UnixStream) + Send>>,
    ) -> (std::path::PathBuf, std::thread::JoinHandle<()>) {
        let dir = std::env::temp_dir().join(format!("synaps-desk-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("r.sock");
        let l = UnixListener::bind(&sock).unwrap();
        let h = std::thread::spawn(move || {
            for one in script {
                let (s, _) = l.accept().unwrap();
                one(s);
            }
        });
        (sock, h)
    }

    const WELCOME: &str = r#"{"id":0,"result":{"relay_boot":"00000000000000000000000000000000","features":[],"daemon":{"pid":1,"generation":1,"boot_id":"b","profile":null}}}"#;

    /// Read the hello, answer `welcome`, read the call, then `then`.
    fn after_call(
        welcome: &'static str,
        then: impl FnOnce(&mut std::os::unix::net::UnixStream) + Send + 'static,
    ) -> Box<dyn FnOnce(std::os::unix::net::UnixStream) + Send> {
        Box::new(move |s| {
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            writeln!(w, "{welcome}").unwrap();
            line.clear();
            let _ = r.read_line(&mut line);
            then(&mut w);
            // Hold the connection until the CLI is done with it.
            let mut rest = String::new();
            let _ = r.read_line(&mut rest);
        })
    }

    /// Shady's B7: the CLI's reads are bounded and deadlined like the
    /// relay's. A line past 64 KiB is `protocol` (read no further); a line
    /// begun and never ended is `timeout` at the deadline and 2 s, not
    /// later; a welcome that isn't one, or a line that isn't a frame, is
    /// `protocol`; an exact 64 KiB line is a frame.
    #[test]
    fn the_clis_reads_are_bounded_and_deadlined() {
        let script: Vec<Box<dyn FnOnce(std::os::unix::net::UnixStream) + Send>> = vec![
            after_call(WELCOME, |w| {
                let _ = w.write_all("x".repeat(70 * 1024).as_bytes());
            }),
            after_call(WELCOME, |w| {
                let _ = w.write_all(br#"{"id":1,"result":{"pa"#);
                std::thread::sleep(std::time::Duration::from_millis(3_000));
            }),
            after_call(r#"{"id":0,"result":{"hello":"there"}}"#, |_| {}),
            after_call(WELCOME, |w| {
                let _ = writeln!(w, "not json");
            }),
            after_call(WELCOME, |w| {
                // Exactly 64 KiB with its newline: a frame, read whole.
                let head = r#"{"id":1,"result":{"pad":""#;
                let tail = r#""}}"#;
                let pad = "p".repeat(spec_frame_max() - 1 - head.len() - tail.len());
                let _ = writeln!(w, "{head}{pad}{tail}");
            }),
        ];
        let (sock, h) = played("bounded", script);
        let s = sock.display();
        let (code, v) = run(&format!("--socket {s} state"));
        assert_eq!((code, v["error"]["code"].clone()), (9, json!("protocol")), "{v}");
        let start = std::time::Instant::now();
        let (code, v) = run(&format!("--socket {s} --wait 0s --timeout 500ms state"));
        assert_eq!((code, v["error"]["code"].clone()), (10, json!("timeout")), "{v}");
        let took = start.elapsed();
        assert!(
            took >= std::time::Duration::from_millis(2_400) && took < std::time::Duration::from_millis(3_400),
            "{took:?}: 500 ms + 2 s"
        );
        let (code, v) = run(&format!("--socket {s} state"));
        assert_eq!((code, v["error"]["code"].clone()), (9, json!("protocol")), "a welcome that isn't one: {v}");
        let (code, v) = run(&format!("--socket {s} state"));
        assert_eq!((code, v["error"]["code"].clone()), (9, json!("protocol")), "{v}");
        let (code, v) = run(&format!("--socket {s} state"));
        assert_eq!(code, 0, "{v}");
        assert_eq!(v["result"]["pad"].as_str().map(str::len), Some(spec_frame_max() - 1 - r#"{"id":1,"result":{"pad":""#.len() - 3));
        h.join().unwrap();
    }

    fn spec_frame_max() -> usize {
        cards_spec::control::FRAME_MAX
    }

    /// Shady's B7: a call past a frame is refused before any socket.
    #[test]
    fn a_call_past_a_frame_is_too_large_before_connecting() {
        let dir = std::env::temp_dir().join(format!("synaps-desk-cli-big-{}", std::process::id()));
        let big = format!(r#"{{"text":"{}"}}"#, "x".repeat(spec_frame_max()));
        let a = ["--socket".to_string(), format!("{}/none.sock", dir.display()), "pane".into(), "split".into(), "--args".into(), big];
        let mut out = Vec::new();
        let code = crate::run(&a, &bare_env, &mut out);
        let v: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!((code, v["error"]["code"].clone()), (2, json!("too_large")), "not unavailable: never connected");
    }

    /// A line past a frame, its bytes arriving out of step with the reads:
    /// the CLI reads to a frame and no further (`protocol` at once), never
    /// on to its deadline.
    #[test]
    fn a_line_past_a_frame_is_read_no_further() {
        let script: Vec<Box<dyn FnOnce(std::os::unix::net::UnixStream) + Send>> = vec![after_call(WELCOME, |w| {
            let head = r#"{"id":1,"result":{"pad":""#;
            let _ = w.write_all(format!("{head}{}", "p".repeat(spec_frame_max() - 6 - head.len())).as_bytes());
            std::thread::sleep(std::time::Duration::from_millis(300));
            let _ = w.write_all("p".repeat(8_000).as_bytes());
        })];
        let (sock, h) = played("onepast", script);
        let start = std::time::Instant::now();
        let (code, v) = run(&format!("--socket {} --wait 0s --timeout 2s state", sock.display()));
        assert_eq!((code, v["error"]["code"].clone()), (9, json!("protocol")), "{v}");
        assert!(start.elapsed() < std::time::Duration::from_millis(2_000), "at a frame, not at the deadline");
        h.join().unwrap();
    }

    /// A relay gone with the hello unread: the connection is reset, and the
    /// CLI says so (unavailable), not a timeout.
    #[test]
    fn a_relay_reset_is_unavailable_not_a_timeout() {
        let script: Vec<Box<dyn FnOnce(std::os::unix::net::UnixStream) + Send>> = vec![Box::new(|s| {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(s);
        })];
        let (sock, h) = played("reset", script);
        let (code, v) = run(&format!("--socket {} state", sock.display()));
        assert_eq!((code, v["error"]["code"].clone()), (3, json!("unavailable")), "{v}");
        #[cfg(target_os = "linux")]
        assert!(v["error"]["message"].as_str().unwrap().contains("reset"), "{v}");
        h.join().unwrap();
    }

    /// The bound before connecting, at its edge: a call of exactly a frame
    /// is sent (here: no relay, unavailable); one byte more is too_large.
    #[test]
    fn a_call_of_exactly_a_frame_is_sent() {
        let dir = std::env::temp_dir().join(format!("synaps-desk-cli-edge-{}", std::process::id()));
        let with = |n: usize| {
            let a = [
                "--socket".to_string(),
                format!("{}/none.sock", dir.display()),
                "pane".into(),
                "split".into(),
                "--args".into(),
                format!(r#"{{"text":"{}"}}"#, "x".repeat(n)),
            ];
            let mut out = Vec::new();
            let code = crate::run(&a, &bare_env, &mut out);
            (code, serde_json::from_slice::<Value>(&out).unwrap())
        };
        let (_, v) = with(spec_frame_max());
        let m = v["error"]["message"].as_str().unwrap().to_string();
        let size: usize = m.trim_start_matches("this call is ").split(' ').next().unwrap().parse().unwrap();
        let fits = spec_frame_max() - (size - spec_frame_max());
        let (code, v) = with(fits);
        assert_eq!((code, v["error"]["code"].clone()), (3, json!("unavailable")), "exactly a frame: {v}");
        let (code, v) = with(fits + 1);
        assert_eq!((code, v["error"]["code"].clone()), (2, json!("too_large")), "{v}");
        let one_more = format!("this call is {} bytes as a frame", spec_frame_max() + 1);
        assert!(v["error"]["message"].as_str().unwrap().starts_with(&one_more), "{v}");
    }

    // ── help <cmd> and the cached listing (§3.5 "Help") ────────────────

    const DESK: &str = "desktop-3fa91c0d5e6f708192a3b4c5d6e7f801";

    /// An environment of these names only: nothing else is read.
    fn env_of(pairs: Vec<(&'static str, std::path::PathBuf)>) -> impl Fn(&str) -> Option<std::ffi::OsString> {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone().into_os_string())
    }

    fn text_in(s: &str, env: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> (u8, String) {
        let mut out = Vec::new();
        let code = crate::run(&argv(s), env, &mut out);
        (code, String::from_utf8(out).unwrap())
    }

    fn json_in(s: &str, env: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> (u8, Value) {
        let (code, text) = text_in(s, env);
        (code, serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text}")))
    }

    /// A fresh folder of this test's.
    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("synaps-desk-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A desk's live listing, `commands --all`'s: `off` as its window has
    /// it now, and a Spec that is the user's only.
    fn listing() -> Value {
        let arg =
            |name: &str, kind: &str, positional: bool| json!({"name": name, "kind": kind, "required": false, "positional": positional});
        json!([
            {"id": "pane.split", "title": "Split a pane", "summary": "Split a pane right or down",
             "args": [arg("side", "enum:right|down", false), arg("pane", "id:pane", false)],
             "effects": ["LAYOUT", "PERSIST"], "agent": {"effects": ["LAYOUT", "PERSIST"], "how": "a pane that isn't focused"},
             "palette": true, "rows": [], "off": "split panes are off"},
            {"id": "pane.close", "title": "Close a pane", "summary": "Close a pane and its tabs",
             "args": [{"name": "pane", "kind": "id:pane", "required": true, "positional": true}], "effects": ["LAYOUT", "REMOVE", "PERSIST"],
             "agent": {"effects": ["LAYOUT", "REMOVE", "PERSIST"], "how": "a pane that isn't focused"}, "palette": true, "rows": [], "off": null},
            {"id": "state", "title": "The window", "summary": "Its panes, tabs and rev", "args": [], "effects": ["READ"],
             "agent": {"effects": ["READ"], "how": "read in one turn"}, "palette": false, "rows": [], "off": null},
            {"id": "theme.set", "title": "Set the theme", "summary": "The window's theme", "args": [arg("theme", "text", true)],
             "effects": ["PERSIST"], "agent": null, "palette": true, "rows": [], "off": "not now"},
        ])
    }

    /// The listing as a cache keeps it: no `off`.
    fn bare(specs: &Value) -> Value {
        let one = |s: &Value| {
            let mut s = s.clone();
            s.as_object_mut().unwrap().remove("off");
            s
        };
        match specs {
            Value::Array(a) => Value::Array(a.iter().map(one).collect()),
            s => one(s),
        }
    }

    /// The agent's Specs of a listing (`commands` without `--all`).
    fn agents(specs: &Value) -> Value {
        Value::Array(specs.as_array().unwrap().iter().filter(|s| !s["agent"].is_null()).cloned().collect())
    }

    /// A relay's answer to a call: the desk's `listing`.
    fn answered(listing: Value) -> Value {
        json!([
            {"method": "routed", "params": {"request_id": "r1-9c41d2e0-5843210-7f3a0c11d2e94b5a8c6f1e2d3b4a5960", "desk": DESK}},
            {"id": 1, "result": {"target": {"desk": DESK, "window": "w1"}, "rev": 7, "result": listing, "subject": "any"}},
        ])
    }

    /// A relay that answers each connection's call with the next of
    /// `answers` (its lines), and keeps the calls it was sent.
    fn answering(name: &str, answers: Vec<Value>) -> (std::path::PathBuf, std::thread::JoinHandle<Vec<Value>>) {
        let dir = folder(name);
        let sock = dir.join("r.sock");
        let l = UnixListener::bind(&sock).unwrap();
        let h = std::thread::spawn(move || {
            let mut calls = Vec::new();
            for answer in answers {
                let (s, _) = l.accept().unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut w = s;
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                writeln!(w, "{WELCOME}").unwrap();
                line.clear();
                r.read_line(&mut line).unwrap();
                calls.push(serde_json::from_str::<Value>(&line).unwrap());
                for l in answer.as_array().cloned().unwrap_or_else(|| vec![answer.clone()]) {
                    writeln!(w, "{l}").unwrap();
                }
                let mut rest = String::new();
                let _ = r.read_line(&mut rest);
            }
            calls
        });
        (sock, h)
    }

    fn mode(p: &std::path::Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    fn now_ms() -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64
    }

    /// `help <cmd>` is the desk's: the CLI reads its listing (`commands
    /// --all`), answers with that one Spec, `off` and all, and keeps the
    /// listing in its cache without `off`: the window's now, which goes
    /// stale. A command the desk doesn't list is `bad_params`.
    #[test]
    fn help_is_the_desks_and_refreshes_the_cache() {
        let cache = folder("help-cache");
        let env = env_of(vec![("XDG_CACHE_HOME", cache.clone())]);
        let (sock, relay) = answering("help", vec![answered(listing()); 4]);
        let s = sock.display();
        let before = now_ms();
        let (code, v) = json_in(&format!("--socket {s} help pane.split"), &env);
        assert_eq!(code, 0, "{v}");
        assert_eq!(v["ok"], true);
        assert_eq!(v["result"], listing()[0], "the desk's Spec, its off as the window has it now");
        assert_eq!(v["target"]["desk"], DESK);
        assert_eq!(v["rev"], 7);
        assert!(v["request_id"].as_str().unwrap().starts_with("r1-"), "{v}");
        assert!(v.get("cached").is_none(), "live: {v}");
        let file = cache.join("synaps-desk/commands.json");
        let kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let at = kept["at"].as_u64().unwrap();
        assert!(before <= at && at <= now_ms(), "{kept}");
        assert_eq!(kept, json!({"version": 1, "at": at, "desk": DESK, "all": true, "specs": bare(&listing())}));
        assert_eq!((mode(&file), mode(file.parent().unwrap())), (0o600, 0o700));
        let names: Vec<String> =
            std::fs::read_dir(file.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        assert_eq!(names, ["commands.json"], "written whole, nothing else left");
        let (code, v) = json_in(&format!("--socket {s} help pane split"), &env);
        assert_eq!((code, v["result"].clone()), (0, listing()[0].clone()), "the CLI's spelling: {v}");
        let (code, text) = text_in(&format!("--socket {s} --human help pane.split"), &env);
        assert_eq!(code, 0, "{text}");
        let want = "pane.split: Split a pane\n  Split a pane right or down\n  args: side (enum:right|down), pane (id:pane)\n  effects: LAYOUT, PERSIST\n  an agent's: LAYOUT, PERSIST (a pane that isn't focused)\n  off: split panes are off\n";
        assert_eq!(text, want);
        let (code, v) = json_in(&format!("--socket {s} help pane.nope"), &env);
        assert_eq!((code, v["error"]["code"].clone()), (2, json!("bad_params")), "{v}");
        let m = v["error"]["message"].as_str().unwrap();
        assert!(m.contains("pane.nope") && m.contains("synaps-desk commands"), "{m}");
        for call in relay.join().unwrap() {
            let p = &call["params"];
            assert_eq!(
                (call["method"].clone(), p["cmd"].clone(), p["args"].clone()),
                (json!("call"), json!("commands"), json!({"all": true})),
                "{call}"
            );
        }
        let _ = std::fs::remove_dir_all(&cache);
    }

    /// Every live `commands` refreshes the cache, `--all` or not, and its
    /// answer is the desk's as it came. Where the cache goes:
    /// `$XDG_CACHE_HOME` when absolute, else `~/.cache`; with neither, no
    /// cache. A cache that can't be written changes nothing.
    #[test]
    fn a_live_commands_refreshes_the_cache() {
        let home = folder("commands-home");
        let blocked = home.join("a-file");
        std::fs::write(&blocked, "not a folder").unwrap();
        let live = agents(&listing());
        let (sock, relay) = answering("commands", vec![answered(live.clone()); 4]);
        let s = sock.display();
        let in_home = home.join(".cache/synaps-desk/commands.json");
        let env = env_of(vec![("HOME", home.clone()), ("XDG_CACHE_HOME", "relative/cache".into())]);
        let (code, v) = json_in(&format!("--socket {s} commands"), &env);
        assert_eq!((code, v["result"].clone()), (0, live.clone()), "the desk's answer, off and all: {v}");
        let kept: Value = serde_json::from_slice(&std::fs::read(&in_home).unwrap()).unwrap();
        assert_eq!((kept["all"].clone(), kept["desk"].clone(), kept["specs"].clone()), (json!(false), json!(DESK), bare(&live)), "{kept}");
        assert!(!home.join("relative").exists() && !std::path::Path::new("relative").exists(), "a relative XDG_CACHE_HOME isn't used");
        std::fs::remove_file(&in_home).unwrap();
        let (code, v) =
            json_in(&format!("--socket {s} commands"), &env_of(vec![("XDG_CACHE_HOME", blocked.clone()), ("HOME", home.clone())]));
        assert_eq!((code, v["result"].clone()), (0, live.clone()), "a cache that can't be written is said nothing of: {v}");
        assert!(!in_home.exists(), "an absolute XDG_CACHE_HOME is the place, written or not");
        let (code, v) = json_in(&format!("--socket {s} commands"), &bare_env);
        assert_eq!((code, v["result"].clone()), (0, live.clone()), "no HOME: no cache, the answer as it is: {v}");
        let (code, v) = json_in(&format!("--socket {s} --args {{\"all\":true}} commands"), &env_of(vec![("HOME", home.clone())]));
        assert_eq!(code, 0, "{v}");
        let kept: Value = serde_json::from_slice(&std::fs::read(&in_home).unwrap()).unwrap();
        assert_eq!(kept["all"], true, "--args' all is --all: {kept}");
        relay.join().unwrap();
        let _ = std::fs::remove_dir_all(&home);
    }

    /// The cache is at most a frame as it is written: a listing whose
    /// cache would be exactly a frame is kept, one a byte past it isn't (a
    /// reply's own envelope can be smaller than the cache's), and its
    /// answer is the desk's either way.
    #[test]
    fn a_cache_past_a_frame_isnt_written() {
        let cache = folder("big-cache");
        let env = env_of(vec![("XDG_CACHE_HOME", cache.clone())]);
        let file = cache.join("synaps-desk/commands.json");
        // The listing whose cache is `n` bytes: `at` has as many digits as now's.
        let listing = |n: usize| {
            let specs = |pad: usize| json!([{"id": "pane.split", "agent": null, "pad": "p".repeat(pad)}]);
            let size =
                |pad: usize| json!({"version": 1, "at": now_ms(), "desk": null, "all": false, "specs": specs(pad)}).to_string().len();
            specs(n - size(0))
        };
        let answers = [spec_frame_max(), spec_frame_max() + 1].map(|n| json!({"id": 1, "result": {"result": listing(n)}}));
        let (sock, relay) = answering("big", answers.to_vec());
        let s = sock.display();
        let (code, v) = json_in(&format!("--socket {s} commands"), &env);
        assert_eq!((code, v["result"].clone()), (0, listing(spec_frame_max())), "{}", v["error"]);
        assert_eq!(std::fs::metadata(&file).map(|m| m.len()).ok(), Some(spec_frame_max() as u64), "exactly a frame: kept");
        std::fs::remove_file(&file).unwrap();
        let (code, v) = json_in(&format!("--socket {s} commands"), &env);
        assert_eq!((code, v["result"].clone()), (0, listing(spec_frame_max() + 1)), "{}", v["error"]);
        assert!(!file.exists(), "a byte past a frame: not kept");
        relay.join().unwrap();
        let _ = std::fs::remove_dir_all(&cache);
    }

    /// No desk (exit 3): `commands` and `help <cmd>` still fail as they
    /// did, with the last listing beside the error, marked cached: when,
    /// from which desk, whether it holds the user's Specs too. Never `off`.
    /// Any other failure, and any other read, has no `cached`.
    #[test]
    fn without_a_desk_the_last_listing_is_shown_cached() {
        let cache = folder("nodesk-cache");
        let env = env_of(vec![("XDG_CACHE_HOME", cache.clone())]);
        let no_desk = json!({"id": 1, "error": {"code": "no_desk", "message": "no desk lets agents drive it"}});
        let limited = json!({"id": 1, "error": {"code": "rate_limited", "message": "commands: at most 2 a second", "retry_ms": 400}});
        let (sock, relay) = answering("nodesk", vec![answered(listing()), no_desk, limited]);
        let s = sock.display();
        let (code, _) = json_in(&format!("--socket {s} commands --all"), &env);
        assert_eq!(code, 0);
        let at = serde_json::from_slice::<Value>(&std::fs::read(cache.join("synaps-desk/commands.json")).unwrap()).unwrap()["at"].clone();
        let (code, v) = json_in(&format!("--socket {s} commands"), &env);
        assert_eq!((code, v["ok"].clone(), v["error"]["code"].clone()), (3, json!(false), json!("no_desk")), "{v}");
        assert_eq!(v["cached"], json!({"at": at, "desk": DESK, "all": false, "result": bare(&agents(&listing()))}), "{v}");
        let (code, v) = json_in(&format!("--socket {s} commands"), &env);
        assert_eq!((code, v["error"]["code"].clone()), (7, json!("rate_limited")), "{v}");
        assert!(v.get("cached").is_none(), "only nothing to talk to (exit 3) shows the cache: {v}");
        relay.join().unwrap();
        let none = format!("--socket {}/none.sock", cache.display());
        let (code, v) = json_in(&format!("{none} commands --all"), &env);
        assert_eq!((code, v["error"]["code"].clone()), (3, json!("unavailable")), "{v}");
        assert_eq!(v["cached"], json!({"at": at, "desk": DESK, "all": true, "result": bare(&listing())}), "{v}");
        let (code, v) = json_in(&format!("{none} help pane.split"), &env);
        assert_eq!((code, v["ok"].clone(), v["error"]["code"].clone()), (3, json!(false), json!("unavailable")), "{v}");
        assert_eq!(v["cached"], json!({"at": at, "desk": DESK, "all": true, "result": bare(&listing()[0])}), "{v}");
        let (_, v) = json_in(&format!("{none} help theme set"), &env);
        assert_eq!(v["cached"]["result"], bare(&listing()[3]), "{v}");
        let (code, v) = json_in(&format!("{none} help pane.nope"), &env);
        assert_eq!((code, v["cached"].clone()), (3, json!({"at": at, "desk": DESK, "all": true, "result": null})), "{v}");
        let (code, v) = json_in(&format!("{none} state"), &env);
        assert_eq!(code, 3);
        assert!(v.get("cached").is_none(), "state is never cached: {v}");
        let (code, text) = text_in(&format!("{none} --human commands"), &env);
        assert_eq!(code, 3);
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].starts_with("unavailable: no relay at "), "{text}");
        assert!(lines[1].starts_with("cached ") && lines[1].ends_with(&format!(", from {DESK}:")), "{text}");
        assert_eq!(
            lines[2..].iter().map(|l| l.split_whitespace().take(2).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>(),
            ["pane split", "pane close", "state The"],
            "{text}"
        );
        let (_, text) = text_in(&format!("{none} --human help pane.split"), &env);
        assert!(text.lines().nth(1).is_some_and(|l| l.starts_with("cached ")), "{text}");
        assert!(text.contains("\npane.split: Split a pane\n") && !text.contains("off:"), "{text}");
        let (_, text) = text_in(&format!("{none} --human commands"), &env_of(vec![]));
        assert_eq!(text.lines().nth(1), Some("no cached listing"), "{text}");
        let _ = std::fs::remove_dir_all(&cache);
    }

    /// A cache that isn't one is no cache: `cached: null`, the failure as
    /// it is. A file past a frame isn't read; one of exactly a frame is.
    /// An `off` planted in it is dropped as it is read.
    #[test]
    fn a_bad_cache_is_no_cache() {
        let cache = folder("bad-cache");
        let env = env_of(vec![("XDG_CACHE_HOME", cache.clone())]);
        let file = cache.join("synaps-desk/commands.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let none = format!("--socket {}/none.sock", cache.display());
        let good = || json!({"version": 1, "at": 951782400000u64, "desk": DESK, "all": true, "specs": bare(&listing())});
        let with = |k: &str, v: Value| {
            let mut c = good();
            c[k] = v;
            c
        };
        let cached = |content: &[u8]| {
            std::fs::write(&file, content).unwrap();
            let (code, v) = json_in(&format!("{none} commands --all"), &env);
            assert_eq!(code, 3, "{v}");
            v["cached"].clone()
        };
        assert_eq!(cached(good().to_string().as_bytes())["result"], bare(&listing()));
        let mut planted = good();
        planted["specs"][1]["off"] = json!("one pane");
        assert_eq!(cached(planted.to_string().as_bytes())["result"], bare(&listing()), "off is never shown from a cache");
        let no_desk = with("desk", Value::Null);
        assert_eq!(cached(no_desk.to_string().as_bytes())["desk"], Value::Null, "a desk not known is null");
        let mut no_id = good();
        no_id["specs"][0].as_object_mut().unwrap().remove("id");
        let bad = [
            b"not json".to_vec(),
            b"[]".to_vec(),
            with("version", json!(2)).to_string().into_bytes(),
            with("at", json!("today")).to_string().into_bytes(),
            with("desk", json!(7)).to_string().into_bytes(),
            with("all", json!("yes")).to_string().into_bytes(),
            with("specs", json!({})).to_string().into_bytes(),
            with("specs", json!([1])).to_string().into_bytes(),
            with("specs", json!([{"id": 3}])).to_string().into_bytes(),
            no_id.to_string().into_bytes(),
        ];
        for b in bad {
            assert_eq!(cached(&b), Value::Null, "{}", String::from_utf8_lossy(&b));
        }
        for key in ["version", "at", "desk", "all", "specs"] {
            let mut c = good();
            c.as_object_mut().unwrap().remove(key);
            assert_eq!(cached(c.to_string().as_bytes()), Value::Null, "without {key}");
        }
        // Exactly a frame is read; a byte more is not.
        let sized = |n: usize| {
            let mut c = good();
            c["specs"][0]["pad"] = json!("");
            let pad = n - c.to_string().len();
            c["specs"][0]["pad"] = json!("p".repeat(pad));
            let b = c.to_string().into_bytes();
            assert_eq!(b.len(), n);
            b
        };
        assert_ne!(cached(&sized(spec_frame_max())), Value::Null, "exactly a frame");
        assert_eq!(cached(&sized(spec_frame_max() + 1)), Value::Null, "past a frame");
        let mut newline = sized(spec_frame_max());
        newline.push(b'\n');
        assert_eq!(cached(&newline), Value::Null, "past a frame, if only by a newline after a whole cache");
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        let (code, v) = json_in(&format!("{none} commands --all"), &env);
        assert_eq!((code, v["cached"].clone()), (3, Value::Null), "a folder where the file goes: {v}");
        let _ = std::fs::remove_dir_all(&cache);
    }

    /// `--help` is the usage, then the cached listing by noun, marked
    /// cached when and from which desk: the file read, never the socket.
    #[test]
    fn help_lists_the_cached_commands_by_noun_and_never_connects() {
        let cache = folder("usage-cache");
        let sock = cache.join("r.sock");
        let l = UnixListener::bind(&sock).unwrap();
        l.set_nonblocking(true).unwrap();
        let env = env_of(vec![("XDG_CACHE_HOME", cache.clone()), ("SYNAPS_DESK_CONTROL_SOCKET", sock.clone())]);
        let (code, text) = text_in("--help", &env);
        assert_eq!((code, text.as_str()), (0, cli::USAGE), "no cache: the usage alone");
        let file = cache.join("synaps-desk/commands.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let arg = |name: &str| json!({"name": name, "kind": "flag", "required": false, "positional": false});
        let spec = |id: &str, title: &str, agent: bool| {
            json!({"id": id, "title": title, "summary": "s", "args": [arg("x")], "effects": ["SHOW"],
                   "agent": if agent { json!({"effects": ["SHOW"], "how": "h"}) } else { Value::Null }, "palette": false, "rows": []})
        };
        let specs = json!([
            spec("tab.show", "Show a tab", true),
            spec("pane.split", "Split a pane", true),
            spec("tab.close", "Close a tab", true),
            spec("state", "The window", true),
            spec("theme.set", "Set the theme", false),
        ]);
        let dates = [
            (0u64, "1970-01-01 00:00 UTC"),
            (951_782_400_000, "2000-02-29 00:00 UTC"),
            (951_868_799_999, "2000-02-29 23:59 UTC"),
            (951_868_800_000, "2000-03-01 00:00 UTC"),
            (1_704_067_199_000, "2023-12-31 23:59 UTC"),
            (1_709_164_800_000, "2024-02-29 00:00 UTC"),
            (1_797_875_584_914, "2026-12-21 17:53 UTC"),
            (4_107_542_340_000, "2100-02-28 23:59 UTC"),
            (4_107_542_400_000, "2100-03-01 00:00 UTC"),
        ];
        for (at, when) in dates {
            let c = json!({"version": 1, "at": at, "desk": DESK, "all": true, "specs": specs});
            std::fs::write(&file, c.to_string()).unwrap();
            for ask in ["--help", "help"] {
                let (code, text) = text_in(ask, &env);
                assert_eq!(code, 0);
                let rest = text.strip_prefix(cli::USAGE).unwrap_or_else(|| panic!("the usage first: {text}"));
                let head = format!("\nThe desk's commands, cached {when}, from {DESK} (synaps-desk commands asks it now):\n");
                assert!(rest.starts_with(&head), "{rest}");
                let lines: Vec<Vec<&str>> = rest[head.len()..].lines().map(|l| l.split_whitespace().collect()).collect();
                let want: [&[&str]; 5] = [
                    &["tab", "show", "Show", "a", "tab"],
                    &["tab", "close", "Close", "a", "tab"],
                    &["pane", "split", "Split", "a", "pane"],
                    &["state", "The", "window"],
                    &["theme", "set", "Set", "the", "theme", "(user", "only)"],
                ];
                assert_eq!(lines, want, "by noun, in the desk's order: {rest}");
            }
        }
        let c = json!({"version": 1, "at": 0, "desk": null, "all": false, "specs": [spec("state", "The window", true)]});
        std::fs::write(&file, c.to_string()).unwrap();
        let (_, text) = text_in("--help", &env);
        assert!(text.contains(", cached 1970-01-01 00:00 UTC, from a desk (synaps-desk"), "{text}");
        std::fs::write(&file, "{").unwrap();
        let (_, text) = text_in("--help", &env);
        assert_eq!(text, cli::USAGE, "a bad cache: the usage alone");
        assert!(matches!(l.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock), "--help never connects");
        let _ = std::fs::remove_dir_all(&cache);
    }
}
