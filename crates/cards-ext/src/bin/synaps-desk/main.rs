//! `synaps-desk`: an agent's way to arrange a synaps-desk window whose user
//! lets agents drive it (`docs/control.md` §3.5, §3.6). It speaks to the
//! relay that `cards` serves beside the daemon (§1.3) and prints one JSON
//! object; its exit is the code's (§3.5's table, `cards_spec::control::
//! code`).
//!
//! **The socket:** `--socket`, else `$SYNAPS_DESK_CONTROL_SOCKET`, else
//! `~/.synaps-cli/run/synaps-desk-control.sock` (`-<profile>` before `.sock`
//! for `--profile` or `$SYNAPS_PROFILE`). Its server must be this user.
//!
//! **Ids:** without `--request-id`, one is minted per invocation. To retry
//! across bash calls, mint first (`synaps-desk request-id`, which prints the
//! id alone on its line, not JSON, so `RID=$(synaps-desk request-id)`
//! works) and resend it.
//!
//! **Help:** `help <noun> <verb>` is the desk's: its `commands --all`, read
//! live, and that one Spec. Every live `commands` and `help` keeps the
//! listing, without `off`, in the cache (`cache.rs`); with no desk (exit 3)
//! both still fail, the cached listing beside, marked `cached`. `--help` is
//! the usage, then that cache: the file, never the socket.
//!
//! **Bounds:** the whole talk with the relay has absolute deadlines (the
//! connect and the hello 2 s each; a call its deadline and 2 s), writes
//! included; a line from the relay is read into at most 64 KiB, checked as
//! a frame, and a hello's answer as a `Welcome`. Anything else the relay
//! sends is `protocol` (exit 9).

// On Windows the CLI only says it is Unix only in this version (§1.6).
#[cfg_attr(not(unix), allow(dead_code))]
mod cli;
#[cfg(test)]
mod tests;

#[cfg(unix)]
mod cache;
#[cfg(unix)]
#[path = "../../control/clock.rs"]
mod clock;
#[cfg(unix)]
#[allow(dead_code)]
#[path = "../../page/sys.rs"]
mod sys;

use std::ffi::OsString;
use std::io::Write;

use cli::{Ask, Out};

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&argv, &|k| std::env::var_os(k), &mut std::io::stdout().lock());
    std::process::exit(i32::from(code));
}

/// The environment, read by name: the process's, or a test's.
type Env<'a> = &'a dyn Fn(&str) -> Option<OsString>;

/// One invocation, its environment `env`: what it printed and its exit.
#[cfg_attr(not(unix), allow(unused_variables))]
fn run(argv: &[String], env: Env, out: &mut impl Write) -> u8 {
    use cards_spec::control::code::{Code, Fault};

    let (g, ask) = match cli::parse(argv) {
        Ok(p) => p,
        Err(e) => return print(out, false, &cli::own(None, Fault::plain(Code::BadParams), format!("{e} (synaps-desk --help)"))),
    };
    match ask {
        Ask::Help(None) => {
            let _ = out.write_all(cli::USAGE.as_bytes());
            #[cfg(unix)]
            if let Some(c) = cache::path(env).and_then(|p| cache::read(&p)) {
                let desk = c.desk.as_deref().unwrap_or("a desk");
                let head = format!("The desk's commands, cached {}, from {desk} (synaps-desk commands asks it now):", cli::when(c.at));
                let _ = write!(out, "\n{head}\n{}", cli::lines(&c.specs));
            }
            0
        }
        #[cfg(unix)]
        Ask::Help(Some(cmd)) => {
            let all = serde_json::Map::from_iter([("all".to_string(), serde_json::Value::Bool(true))]);
            let o = listed(unix::ask(&g, env, Ask::Call { cmd: "commands".into(), args: all }), env, true, Some(&cmd));
            if g.human && o.exit == 0 {
                let _ = writeln!(out, "{}", cli::spec_text(&o.json["result"]).trim_end());
                return 0;
            }
            print(out, g.human, &o)
        }
        #[cfg(unix)]
        Ask::RequestId => match unix::mint() {
            // The id alone, raw: `RID=$(synaps-desk request-id)` is the
            // workflow, `--human` or not.
            Ok(id) => {
                let _ = writeln!(out, "{}", id.as_str());
                0
            }
            Err(e) => print(out, g.human, &cli::own(None, Fault::plain(Code::Internal), e)),
        },
        #[cfg(unix)]
        Ask::Call { cmd, args } if cmd == "commands" => {
            let all = args.get("all") == Some(&serde_json::Value::Bool(true));
            let o = unix::ask(&g, env, Ask::Call { cmd, args });
            print(out, g.human, &listed(o, env, all, None))
        }
        #[cfg(unix)]
        ask => {
            let o = unix::ask(&g, env, ask);
            print(out, g.human, &o)
        }
        #[cfg(not(unix))]
        _ => print(
            out,
            g.human,
            &cli::own(
                None,
                Fault::with(Code::Unsupported, cards_spec::control::code::Why::Phase),
                "app control is Unix only in this version",
            ),
        ),
    }
}

/// A `commands` read's answer (`all`: `--all` asked), or `help <cmd>`'s
/// (`one`): a live listing refreshes the cache, and is `cmd`'s Spec for
/// help; a failure with nothing to talk to (exit 3) has the cache beside
/// it, marked `cached` (null: none). Any other failure is as it came.
#[cfg(unix)]
fn listed(mut o: Out, env: Env, all: bool, one: Option<&str>) -> Out {
    use cards_spec::control::code::{Code, Fault};

    let path = cache::path(env);
    if o.exit == 0 {
        let desk = o.json["target"]["desk"].as_str();
        if let (Some(p), Some(c)) = (&path, cache::Cached::of(&o.json["result"], cache::now_ms(), desk, all)) {
            cache::write(p, &c);
        }
        let Some(cmd) = one else { return o };
        let rid = o.json["request_id"].as_str().map(String::from);
        let Some(specs) = o.json["result"].as_array() else {
            return cli::own(rid.as_deref(), Fault::plain(Code::Protocol), "the desk's commands aren't a list");
        };
        return match specs.iter().find(|s| s["id"] == cmd).cloned() {
            Some(spec) => {
                o.json["result"] = spec;
                o
            }
            None => cli::own(
                rid.as_deref(),
                Fault::plain(Code::BadParams),
                format!("the desk lists no {cmd}; synaps-desk commands lists what it has"),
            ),
        };
    }
    if o.exit != Code::NoDesk.exit() {
        return o;
    }
    o.json["cached"] = path.and_then(|p| cache::read(&p)).map_or(serde_json::Value::Null, |c| c.shown(all, one));
    o
}

fn print(out: &mut impl Write, human: bool, o: &Out) -> u8 {
    let line = if human { cli::human(o) } else { o.json.to_string() };
    let _ = writeln!(out, "{line}");
    o.exit
}

#[cfg(unix)]
mod unix {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::time::{Duration, Instant};

    use cards_spec::control::code::{Code, Fault};
    use cards_spec::control::frame::{self, Failure, Frame, Hello, Method, Role, Routed, Welcome};
    use cards_spec::control::rid::RequestId;
    use cards_spec::control::{self as spec, FRAME_MAX, HELLO_MS};
    use serde_json::{Map, Value, json};

    use super::cli::{self, Ask, Globals, Out};
    use super::{Env, clock, sys};

    /// A request id from this host's clocks.
    pub fn mint() -> Result<RequestId, String> {
        let now = clock::now().map_err(|e| format!("this host's boot clock can't be read ({e})"))?;
        let mut r = [0u8; 16];
        sys::random(&mut r);
        Ok(RequestId::mint(now, r))
    }

    pub fn ask(g: &Globals, env: Env, ask: Ask) -> Out {
        let unavailable = |rid: Option<&str>, m: String| cli::own(rid, Fault::plain(Code::Unavailable), m);
        let rid = match (&ask, &g.request_id) {
            (Ask::Call { .. }, Some(given)) => match RequestId::parse(given) {
                Ok(r) => Some(r),
                Err(f) => return cli::own(Some(given), f, format!("{given:?} isn't a request id; mint one with synaps-desk request-id")),
            },
            (Ask::Call { .. }, None) => match mint() {
                Ok(r) => Some(r),
                Err(e) => return cli::own(None, Fault::plain(Code::Internal), e),
            },
            _ => None,
        };
        let rid_s = rid.as_ref().map(|r| r.as_str().to_string());
        let (method, params, wait) = match ask {
            Ask::Info => (Method::Info, json!({}), Duration::from_millis(HELLO_MS)),
            Ask::Watch => (Method::Watch, json!({}), Duration::from_millis(HELLO_MS)),
            Ask::Call { cmd, args } => match cli::call(g, &cmd, args, rid.clone().expect("minted")) {
                Ok(c) => {
                    let wait = cli::reply_wait(&c);
                    (Method::Call, serde_json::to_value(&c).expect("a call"), wait)
                }
                Err(e) => return cli::own(rid_s.as_deref(), Fault::plain(Code::BadParams), e),
            },
            Ask::RequestId | Ask::Help(_) => unreachable!("answered before"),
        };
        let Value::Object(params) = params else { unreachable!("params are an object") };
        let line = frame::request(1, method, &params);
        if line.len() > FRAME_MAX {
            let m = format!("this call is {} bytes as a frame; at most {FRAME_MAX}", line.len());
            return cli::own(rid_s.as_deref(), Fault::plain(Code::TooLarge), m);
        }
        let path = match cli::socket(g, env) {
            Ok(p) => p,
            Err(e) => return unavailable(rid_s.as_deref(), format!("no relay: {e}")),
        };
        let hint = "is the cards relay on (extension.cards.control) and the daemon running?";
        let stream = match sys::connect(&path, Duration::from_millis(HELLO_MS)) {
            Ok(s) => s,
            Err(e) => return unavailable(rid_s.as_deref(), format!("no relay at {}: {e}; {hint}", path.display())),
        };
        match sys::peer(&stream) {
            Ok(p) if p.uid == sys::uid() => {}
            _ => return unavailable(rid_s.as_deref(), format!("{} isn't served by this user", path.display())),
        }
        let mut lane = Lane { s: stream, buf: Vec::new() };
        let hello = frame::request(0, Method::Hello, &Hello { role: Role::Cli, protocol: spec::PROTOCOL });
        match lane.ask(&hello, 0, Duration::from_millis(HELLO_MS)) {
            Ok((Ok(v), _)) => {
                let welcome = v
                    .as_object()
                    .ok_or_else(|| "not an object".to_string())
                    .and_then(|o| frame::params::<Welcome>(o).map_err(|e| e.to_string()));
                if let Err(e) = welcome {
                    return cli::own(rid_s.as_deref(), Fault::plain(Code::Protocol), format!("the relay's hello isn't a welcome ({e})"));
                }
            }
            // The relay's refusal, its code's exit: `overloaded` is 7.
            Ok((Err(f), _)) => return cli::failed(rid_s.as_deref(), None, f.to_json()),
            Err(Lost::Protocol(e)) => return cli::own(rid_s.as_deref(), Fault::plain(Code::Protocol), format!("the relay's hello: {e}")),
            Err(e) => return unavailable(rid_s.as_deref(), format!("the relay's hello: {e}")),
        }
        match lane.ask(&line, 1, wait) {
            Ok((Ok(v), _)) if method == Method::Call => cli::ok(rid_s.as_deref().unwrap_or(""), v),
            Ok((Ok(v), _)) => Out { json: json!({ "ok": true, "result": v }), exit: 0 },
            Ok((Err(f), desk)) => cli::failed(rid_s.as_deref(), desk.as_deref(), f.to_json()),
            Err(Lost::Timeout) => {
                let m = "no reply by the deadline; read state and log --request-id, then resend the same id";
                cli::own(rid_s.as_deref(), Fault::plain(Code::Timeout), m)
            }
            Err(Lost::Closed(e)) => {
                let m = format!("the relay closed the connection ({e}); read state and log --request-id, then resend the same id");
                cli::own(rid_s.as_deref(), Fault::plain(Code::Timeout), m)
            }
            Err(Lost::Protocol(e)) => {
                let m = format!("the relay's answer isn't the protocol's ({e}); read state and log --request-id before resending");
                cli::own(rid_s.as_deref(), Fault::plain(Code::Protocol), m)
            }
        }
    }

    pub(crate) enum Lost {
        Timeout,
        Closed(String),
        Protocol(String),
    }

    impl std::fmt::Display for Lost {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Lost::Timeout => f.write_str("no answer in time"),
                Lost::Closed(e) | Lost::Protocol(e) => f.write_str(e),
            }
        }
    }

    /// What one line from the relay is.
    enum Got {
        Routed(String),
        Reply(u64, Result<Value, Failure>),
        /// A line the relay refused whole, with no id (§1.4).
        Refused(Failure),
    }

    /// One line, read as the shared contract reads a frame.
    fn got(line: &[u8]) -> Result<Got, String> {
        match Frame::parse(line) {
            Ok(Frame::Notification { method: Method::Routed, params }) => {
                frame::params::<Routed>(&params).map(|r| Got::Routed(r.desk.to_string())).map_err(|e| format!("routed: {e}"))
            }
            Ok(Frame::Reply { id, outcome }) => Ok(Got::Reply(id, outcome)),
            Ok(Frame::Request { method, .. } | Frame::Notification { method, .. }) => Err(format!("{method} isn't sent to a CLI")),
            Err(refused) => {
                // `{"id": null, "error": …}` and nothing else: a refusal.
                let v: Value = serde_json::from_slice(line).map_err(|_| refused.message.clone())?;
                let Value::Object(o) = v else { return Err(refused.message) };
                let null_id = o.get("id").is_none_or(Value::is_null);
                let only = o.keys().all(|k| k == "id" || k == "error");
                match (null_id && only, o.get("error")) {
                    (true, Some(e)) => Failure::read(e).map(Got::Refused).map_err(|m| format!("error: {m}")),
                    _ => Err(refused.message),
                }
            }
        }
    }

    struct Lane {
        s: UnixStream,
        /// Bytes read and not yet a line: at most a frame's worth.
        buf: Vec<u8>,
    }

    fn left(end: Instant) -> Result<Duration, Lost> {
        end.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()).ok_or(Lost::Timeout)
    }

    /// What an I/O error means here: try again (`None`, a signal), the
    /// deadline, or the connection lost.
    pub(crate) fn lost(e: std::io::Error) -> Option<Lost> {
        match e.kind() {
            std::io::ErrorKind::Interrupted => None,
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => Some(Lost::Timeout),
            _ => Some(Lost::Closed(e.to_string())),
        }
    }

    impl Lane {
        /// Write all of `line` by `end`.
        fn write(&mut self, line: &[u8], end: Instant) -> Result<(), Lost> {
            let mut at = 0;
            while at < line.len() {
                let _ = self.s.set_write_timeout(Some(left(end)?));
                match self.s.write(&line[at..]) {
                    Ok(0) => return Err(Lost::Closed("closed".into())),
                    Ok(n) => at += n,
                    Err(e) => {
                        if let Some(l) = lost(e) {
                            return Err(l);
                        }
                    }
                }
            }
            Ok(())
        }

        /// The next line by `end`, without its newline. The buffer holds at
        /// most [`FRAME_MAX`] bytes: that many with no newline is a line
        /// past a frame, `protocol`, and nothing more is read.
        fn line(&mut self, end: Instant) -> Result<Vec<u8>, Lost> {
            loop {
                if let Some(i) = self.buf.iter().position(|b| *b == b'\n') {
                    let mut l: Vec<u8> = self.buf.drain(..=i).collect();
                    l.pop();
                    return Ok(l);
                }
                if self.buf.len() == FRAME_MAX {
                    return Err(Lost::Protocol(format!("a line past {FRAME_MAX} bytes")));
                }
                // macOS refuses a timeout on a socket its peer has closed
                // (EINVAL); what is buffered is still read.
                let _ = self.s.set_read_timeout(Some(left(end)?));
                let mut chunk = [0u8; 8192];
                let room = (FRAME_MAX - self.buf.len()).min(chunk.len());
                match self.s.read(&mut chunk[..room]) {
                    Ok(0) => return Err(Lost::Closed("closed".into())),
                    Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                    Err(e) => {
                        if let Some(l) = lost(e) {
                            return Err(l);
                        }
                    }
                }
            }
        }

        /// Send `line` and read until the reply to `id`, all by `within`:
        /// its result or error, and the desk a `routed` named. A reply to
        /// another id, or a line that isn't a frame, is `protocol`.
        fn ask(&mut self, line: &str, id: u64, within: Duration) -> Result<(Result<Value, Failure>, Option<String>), Lost> {
            let end = Instant::now() + within;
            self.write(line.as_bytes(), end)?;
            let mut desk = None;
            loop {
                let l = self.line(end)?;
                match got(&l).map_err(Lost::Protocol)? {
                    Got::Routed(d) => desk = Some(d),
                    Got::Reply(n, outcome) if n == id => {
                        return Ok((outcome.map(|v| if v.is_null() { Value::Object(Map::new()) } else { v }), desk));
                    }
                    Got::Reply(n, _) => return Err(Lost::Protocol(format!("a reply to {n}, which wasn't asked"))),
                    Got::Refused(f) => return Ok((Err(f), desk)),
                }
            }
        }
    }
}
