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
//! across bash calls, mint first (`synaps-desk request-id`) and resend it.

// On Windows the CLI only says it is Unix only in this version (§1.6).
#[cfg_attr(not(unix), allow(dead_code))]
mod cli;
#[cfg(test)]
mod tests;

#[cfg(unix)]
#[path = "../../control/clock.rs"]
mod clock;
#[cfg(unix)]
#[allow(dead_code)]
#[path = "../../page/sys.rs"]
mod sys;

use std::io::Write;

use cli::{Ask, Out};

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&argv, &mut std::io::stdout().lock());
    std::process::exit(i32::from(code));
}

/// One invocation: what it printed and its exit.
fn run(argv: &[String], out: &mut impl Write) -> u8 {
    use cards_spec::control::code::{Code, Fault};

    let (g, ask) = match cli::parse(argv) {
        Ok(p) => p,
        Err(e) => return print(out, false, &cli::own(None, Fault::plain(Code::BadParams), format!("{e} (synaps-desk --help)"))),
    };
    match ask {
        Ask::Help(_) => {
            let _ = out.write_all(cli::USAGE.as_bytes());
            0
        }
        #[cfg(unix)]
        ask => {
            let o = unix::ask(&g, ask);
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

fn print(out: &mut impl Write, human: bool, o: &Out) -> u8 {
    let line = if human { cli::human(o) } else { o.json.to_string() };
    let _ = writeln!(out, "{line}");
    o.exit
}

#[cfg(unix)]
mod unix {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use cards_spec::control::code::{Code, Fault};
    use cards_spec::control::frame::{self, Hello, Method, Role};
    use cards_spec::control::rid::RequestId;
    use cards_spec::control::{self as spec, GRACE_MS, HELLO_MS};
    use serde_json::{Map, Value, json};

    use super::cli::{self, Ask, Globals, Out};
    use super::{clock, sys};

    /// A request id from this host's clocks.
    pub fn mint() -> Result<RequestId, String> {
        let now = clock::now().map_err(|e| format!("this host's boot clock can't be read ({e})"))?;
        let mut r = [0u8; 16];
        sys::random(&mut r);
        Ok(RequestId::mint(now, r))
    }

    /// Where the relay is (§1.3, the CLI's side).
    pub fn socket(g: &Globals) -> Result<PathBuf, String> {
        if let Some(s) = &g.socket {
            return Ok(PathBuf::from(s));
        }
        if let Some(s) = std::env::var_os(spec::SOCKET_ENV).filter(|s| !s.is_empty()) {
            return Ok(PathBuf::from(s));
        }
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute()).ok_or("HOME isn't set")?;
        let profile = g.profile.clone().or_else(|| std::env::var("SYNAPS_PROFILE").ok()).filter(|p| !p.is_empty());
        let name = match profile {
            None => format!("{}.sock", spec::SOCKET),
            Some(p) => format!("{}-{p}.sock", spec::SOCKET),
        };
        Ok(home.join(".synaps-cli/run").join(name))
    }

    pub fn ask(g: &Globals, ask: Ask) -> Out {
        let unavailable = |rid: Option<&str>, m: String| cli::own(rid, Fault::plain(Code::Unavailable), m);
        if ask == Ask::RequestId {
            return match mint() {
                Ok(id) => Out { json: json!(id.as_str()), exit: 0 },
                Err(e) => cli::own(None, Fault::plain(Code::Internal), e),
            };
        }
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
                    let wait = Duration::from_millis(c.deadline_ms + GRACE_MS);
                    (Method::Call, serde_json::to_value(&c).expect("a call"), wait)
                }
                Err(e) => return cli::own(rid_s.as_deref(), Fault::plain(Code::BadParams), e),
            },
            Ask::RequestId | Ask::Help(_) => unreachable!("answered above"),
        };
        let path = match socket(g) {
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
        let mut lane = Lane::new(stream);
        let hello = frame::request(0, Method::Hello, &Hello { role: Role::Cli, protocol: spec::PROTOCOL });
        match lane.ask(&hello, 0, Duration::from_millis(HELLO_MS)) {
            Ok((Ok(_), _)) => {}
            Ok((Err(e), _)) => {
                let mut o = cli::failed(rid_s.as_deref(), None, e);
                // A handshake that fails is nothing to talk to, unless the
                // versions differ.
                if o.exit != Code::Protocol.exit() {
                    o.exit = Code::Unavailable.exit();
                }
                return o;
            }
            Err(e) => return unavailable(rid_s.as_deref(), format!("the relay's hello: {e}")),
        }
        let line = format!("{{\"id\":1,\"method\":\"{method}\",\"params\":{params}}}\n");
        match lane.ask(&line, 1, wait) {
            Ok((Ok(v), _)) if method == Method::Call => cli::ok(rid_s.as_deref().unwrap_or(""), v),
            Ok((Ok(v), _)) => Out { json: json!({ "ok": true, "result": v }), exit: 0 },
            Ok((Err(e), desk)) => cli::failed(rid_s.as_deref(), desk.as_deref(), e),
            Err(Lost::Timeout) => {
                let m = "no reply by the deadline; read state and log --request-id, then resend the same id";
                cli::own(rid_s.as_deref(), Fault::plain(Code::Timeout), m)
            }
            Err(Lost::Closed(e)) => {
                let m = format!("the relay closed the connection ({e}); read state and log --request-id, then resend the same id");
                cli::own(rid_s.as_deref(), Fault::plain(Code::Timeout), m)
            }
        }
    }

    enum Lost {
        Timeout,
        Closed(String),
    }

    impl std::fmt::Display for Lost {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Lost::Timeout => f.write_str("no answer in time"),
                Lost::Closed(e) => f.write_str(e),
            }
        }
    }

    struct Lane {
        w: UnixStream,
        r: BufReader<UnixStream>,
    }

    impl Lane {
        fn new(s: UnixStream) -> Lane {
            Lane { w: s.try_clone().expect("a stream"), r: BufReader::new(s) }
        }

        /// Send `line` and read until the reply to `id`, by `within`: its
        /// result or error, and the desk a `routed` named.
        fn ask(&mut self, line: &str, id: u64, within: Duration) -> Result<(Result<Value, Value>, Option<String>), Lost> {
            self.w.write_all(line.as_bytes()).map_err(|e| Lost::Closed(e.to_string()))?;
            let end = Instant::now() + within;
            let mut desk = None;
            let mut buf = String::new();
            loop {
                let left = end.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()).ok_or(Lost::Timeout)?;
                // macOS refuses a timeout on a socket its peer has closed
                // (EINVAL); what is buffered is still read.
                let _ = self.r.get_ref().set_read_timeout(Some(left));
                buf.clear();
                match self.r.read_line(&mut buf) {
                    Ok(0) => return Err(Lost::Closed("closed".into())),
                    Ok(_) => {}
                    Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                        return Err(Lost::Timeout);
                    }
                    Err(e) => return Err(Lost::Closed(e.to_string())),
                }
                let Ok(Value::Object(mut m)) = serde_json::from_str::<Value>(&buf) else { continue };
                if m.get("method").and_then(Value::as_str) == Some("routed") {
                    desk = m.get("params").and_then(|p| p.get("desk")).and_then(Value::as_str).map(String::from);
                    continue;
                }
                let mine = m.get("id").and_then(Value::as_u64) == Some(id);
                // An error with no id is the relay refusing the line itself.
                let refusal = m.get("id").is_none_or(Value::is_null) && m.contains_key("error");
                if !mine && !refusal {
                    continue;
                }
                if let Some(e) = m.remove("error") {
                    return Ok((Err(e), desk));
                }
                return Ok((Ok(m.remove("result").unwrap_or(Value::Object(Map::new()))), desk));
            }
        }
    }
}
