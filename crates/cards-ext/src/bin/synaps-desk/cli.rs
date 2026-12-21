//! The CLI's words, flags and output (`docs/control.md` §3.5), apart from
//! the socket: what a test can run without one.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use cards_spec::control::code::{Code, Fault};
use cards_spec::control::frame::{Call, Cmd, Failure};
use cards_spec::control::rid::RequestId;
use cards_spec::control::target::{Flags, Target};
use cards_spec::control::{DEADLINE_MAX_MS, GRACE_MS, SOCKET, SOCKET_ENV, TIMEOUT_EXTRA_MS, WAIT_MAX_MS, WAIT_MS};
use serde_json::{Map, Value, json};

/// What was asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// `request-id`: mint one and print it.
    RequestId,
    /// `--help`, `help [cmd]`.
    Help(Option<String>),
    /// `info`: the relay's connected desks.
    Info,
    /// `watch`, which this phase doesn't serve.
    Watch,
    /// A command for a desk: an action or a read.
    Call { cmd: String, args: Map<String, Value> },
}

/// The global flags (§3.5), as given.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Globals {
    pub target: Option<String>,
    pub desk: Option<String>,
    pub window: Option<String>,
    pub pane: Option<String>,
    pub tab: Option<String>,
    pub showing: Option<String>,
    pub if_rev: Option<u64>,
    pub wait_ms: Option<u64>,
    pub request_id: Option<String>,
    pub timeout_ms: Option<u64>,
    pub profile: Option<String>,
    pub socket: Option<String>,
    pub human: bool,
}

/// The flags that take a value and aren't a command's.
const VALUED: [&str; 13] =
    ["desk", "window", "pane", "tab", "target", "showing", "if-rev", "wait", "request-id", "timeout", "profile", "socket", "args"];

/// The words and flags given: the globals and what is asked. A command's
/// own flags go into its args as strings (`--side right`), or `true` alone
/// (`--all`); `--args '{…}'` gives them typed. Positionals go into args as
/// `_`, in order: the desk's registry names them.
pub fn parse(argv: &[String]) -> Result<(Globals, Ask), String> {
    let mut g = Globals::default();
    let mut words: Vec<String> = Vec::new();
    let mut own: Map<String, Value> = Map::new();
    let mut typed: Option<Map<String, Value>> = None;
    let mut it = argv.iter().peekable();
    while let Some(a) = it.next() {
        let Some(flag) = a.strip_prefix("--") else {
            words.push(a.clone());
            continue;
        };
        if flag.is_empty() {
            words.extend(it.by_ref().cloned());
            break;
        }
        let (name, inline) = match flag.split_once('=') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (flag, None),
        };
        match name {
            "help" => return Ok((g, Ask::Help(None))),
            "human" => {
                g.human = true;
                continue;
            }
            _ => {}
        }
        let value = |it: &mut std::iter::Peekable<std::slice::Iter<String>>| -> Option<String> {
            inline.clone().or_else(|| if it.peek().is_some_and(|n| !n.starts_with("--")) { it.next().cloned() } else { None })
        };
        if VALUED.contains(&name) {
            let v = value(&mut it).ok_or_else(|| format!("--{name} takes a value"))?;
            let slot = match name {
                "desk" => &mut g.desk,
                "window" => &mut g.window,
                "pane" => &mut g.pane,
                "tab" => &mut g.tab,
                "target" => &mut g.target,
                "showing" => &mut g.showing,
                "request-id" => &mut g.request_id,
                "profile" => &mut g.profile,
                "socket" => &mut g.socket,
                "if-rev" => {
                    g.if_rev = Some(v.parse().map_err(|_| format!("--if-rev {v:?} isn't a revision"))?);
                    continue;
                }
                "wait" => {
                    g.wait_ms = Some(duration(&v)?);
                    continue;
                }
                "timeout" => {
                    g.timeout_ms = Some(duration(&v)?);
                    continue;
                }
                _ => {
                    match serde_json::from_str::<Value>(&v) {
                        Ok(Value::Object(m)) if typed.is_none() => typed = Some(m),
                        Ok(Value::Object(_)) => return Err("--args is given once".into()),
                        _ => return Err("--args takes a JSON object".into()),
                    }
                    continue;
                }
            };
            if slot.replace(v).is_some() {
                return Err(format!("--{name} is given once"));
            }
            continue;
        }
        let key = name.replace('-', "_");
        let v = value(&mut it).map(Value::String).unwrap_or(Value::Bool(true));
        if own.insert(key, v).is_some() {
            return Err(format!("--{name} is given once"));
        }
    }
    let ask = ask(&words, &mut g, own, typed)?;
    Ok((g, ask))
}

fn ask(words: &[String], g: &mut Globals, own: Map<String, Value>, typed: Option<Map<String, Value>>) -> Result<Ask, String> {
    let Some(first) = words.first() else { return Ok(Ask::Help(None)) };
    let lone = |a: Ask| if words.len() == 1 { Ok(a) } else { Err(format!("{first} takes no words after it")) };
    match first.as_str() {
        "request-id" => return lone(Ask::RequestId),
        "info" => return lone(Ask::Info),
        "watch" => return lone(Ask::Watch),
        "help" => {
            // `help pane.split`, or as the CLI spells it, `help pane split`.
            let cmd = match &words[1..] {
                [] => return Ok(Ask::Help(None)),
                [one] => one.clone(),
                [noun, verb] => format!("{noun}.{verb}"),
                _ => return Err("help takes one command (help pane split)".into()),
            };
            Cmd::parse(&cmd).ok_or_else(|| format!("{cmd:?} isn't a command"))?;
            return Ok(Ask::Help(Some(cmd)));
        }
        _ => {}
    }
    // The reads are one word; every other command is a noun and a verb.
    let (cmd, rest) = match first.as_str() {
        "state" | "commands" | "log" => (first.clone(), &words[1..]),
        _ => match words.get(1) {
            Some(verb) => (format!("{first}.{verb}"), &words[2..]),
            None => return Err(format!("{first}: a noun takes a verb (synaps-desk --help)")),
        },
    };
    Cmd::parse(&cmd).ok_or_else(|| format!("{cmd:?} isn't a command"))?;
    let mut args = typed.unwrap_or_default();
    for (k, v) in own {
        if args.insert(k.clone(), v).is_some() {
            return Err(format!("{k} is in --args and given as a flag"));
        }
    }
    // `log --request-id ID` reads that id's entries: reads are never
    // reserved, so the read's own id is a fresh one.
    if cmd == "log"
        && let Some(id) = g.request_id.take()
        && args.insert("request_id".into(), Value::String(id)).is_some()
    {
        return Err("log: --request-id and --args' request_id both; give one".into());
    }
    if !rest.is_empty() {
        if args.contains_key("_") {
            return Err("positionals and --args' \"_\" both".into());
        }
        args.insert("_".into(), json!(rest));
    }
    Ok(Ask::Call { cmd, args })
}

/// `5s`, `500ms`, `2m`; a bare number is seconds.
pub fn duration(s: &str) -> Result<u64, String> {
    let bad = || format!("{s:?} isn't a duration (5s, 500ms, 2m)");
    let (n, unit) = match s.find(|c: char| !c.is_ascii_digit()) {
        Some(i) => s.split_at(i),
        None => (s, "s"),
    };
    let n: u64 = n.parse().map_err(|_| bad())?;
    let per = match unit {
        "ms" => 1,
        "s" => 1_000,
        "m" => 60_000,
        _ => return Err(bad()),
    };
    n.checked_mul(per).ok_or_else(bad)
}

/// The call a command makes, its id given: its wait, its deadline (the
/// timeout, `--wait` plus 10 s unless given), and its target from the flags.
pub fn call(g: &Globals, cmd: &str, args: Map<String, Value>, request_id: RequestId) -> Result<Call, String> {
    let wait_ms = g.wait_ms.unwrap_or(WAIT_MS);
    if wait_ms > WAIT_MAX_MS {
        return Err(format!("--wait is at most {} s", WAIT_MAX_MS / 1000));
    }
    let deadline_ms = g.timeout_ms.unwrap_or(wait_ms + TIMEOUT_EXTRA_MS);
    if deadline_ms == 0 || deadline_ms > DEADLINE_MAX_MS {
        return Err(format!("--timeout is 1 ms to {} s", DEADLINE_MAX_MS / 1000));
    }
    let flags = Flags {
        target: g.target.as_deref(),
        desk: g.desk.as_deref(),
        window: g.window.as_deref(),
        pane: g.pane.as_deref(),
        tab: g.tab.as_deref(),
        showing: g.showing.as_deref(),
    };
    let target = Target::from_flags(&flags).map_err(|e| e.to_string())?;
    let target = (target != Target::default()).then_some(target);
    Ok(Call { request_id, target, cmd: Cmd::parse(cmd).ok_or("no such command")?, args, if_rev: g.if_rev, wait_ms, deadline_ms })
}

/// How long the CLI waits for a call's reply: its deadline and 2 s (§3.5).
pub fn reply_wait(c: &Call) -> Duration {
    Duration::from_millis(c.deadline_ms + GRACE_MS)
}

/// Where the relay is (§1.3, the CLI's side): `--socket`, else
/// `$SYNAPS_DESK_CONTROL_SOCKET`, else the run folder's socket for
/// `--profile` or `$SYNAPS_PROFILE`. `var` reads the environment.
pub fn socket(g: &Globals, var: &dyn Fn(&str) -> Option<OsString>) -> Result<PathBuf, String> {
    if let Some(s) = &g.socket {
        return Ok(PathBuf::from(s));
    }
    if let Some(s) = var(SOCKET_ENV).filter(|s| !s.is_empty()) {
        return Ok(PathBuf::from(s));
    }
    let home = var("HOME").map(PathBuf::from).filter(|h| h.is_absolute()).ok_or("HOME isn't set")?;
    let profile = g.profile.clone().or_else(|| var("SYNAPS_PROFILE").and_then(|p| p.into_string().ok())).filter(|p| !p.is_empty());
    let name = match profile {
        None => format!("{SOCKET}.sock"),
        Some(p) => format!("{SOCKET}-{p}.sock"),
    };
    Ok(home.join(".synaps-cli/run").join(name))
}

/// What the CLI prints and exits with.
#[derive(Clone, Debug, PartialEq)]
pub struct Out {
    pub json: Value,
    pub exit: u8,
}

/// A desk's answer to a call: its result's fields beside `ok`, with the
/// request id always.
pub fn ok(request_id: &str, result: Value) -> Out {
    let mut o = Map::new();
    o.insert("ok".into(), Value::Bool(true));
    o.insert("request_id".into(), json!(request_id));
    match result {
        Value::Object(m) if m.contains_key("result") => {
            for (k, v) in m {
                o.entry(k).or_insert(v);
            }
        }
        r => {
            o.insert("result".into(), r);
        }
    }
    Out { json: Value::Object(o), exit: 0 }
}

/// An error, the lane's or the CLI's own. A code this CLI doesn't know is
/// `protocol`'s exit: an older CLI.
pub fn failed(request_id: Option<&str>, desk: Option<&str>, error: Value) -> Out {
    let exit = match Failure::read(&error) {
        Ok(f) => f.fault.exit(),
        Err(_) => Code::Protocol.exit(),
    };
    let mut o = Map::new();
    o.insert("ok".into(), Value::Bool(false));
    if let Some(r) = request_id {
        o.insert("request_id".into(), json!(r));
    }
    o.insert("error".into(), error);
    if let Some(d) = desk {
        o.insert("target".into(), json!({ "desk": d }));
    }
    Out { json: Value::Object(o), exit }
}

/// The CLI's own failure, with its code.
pub fn own(request_id: Option<&str>, fault: Fault, message: impl Into<String>) -> Out {
    failed(request_id, None, Failure::new(fault, message).to_json())
}

/// `--human`'s line.
pub fn human(o: &Out) -> String {
    let j = &o.json;
    if j["ok"] == true {
        let rest = match &j["result"] {
            Value::Null => String::new(),
            r => format!(" {r}"),
        };
        return format!("ok {}{rest}", j["request_id"].as_str().unwrap_or(""));
    }
    let e = &j["error"];
    let why = e.get("why").or_else(|| e.get("detail")).and_then(Value::as_str).map(|w| format!(" ({w})")).unwrap_or_default();
    let line = format!("{}{why}: {}", e["code"].as_str().unwrap_or("error"), e["message"].as_str().unwrap_or(""));
    match j.get("cached") {
        None => line,
        Some(Value::Null) => format!("{line}\nno cached listing"),
        Some(c) => format!("{line}\n{}", cached(c).trim_end()),
    }
}

/// A `cached` beside a failure, as lines: when and from which desk, then
/// the listing or the one Spec.
fn cached(c: &Value) -> String {
    let desk = c["desk"].as_str().unwrap_or("a desk");
    let head = format!("cached {}, from {desk}:\n", when(c["at"].as_u64().unwrap_or(0)));
    match &c["result"] {
        Value::Array(specs) => head + &lines(specs),
        Value::Null => head + "  not in it\n",
        spec => head + &spec_text(spec),
    }
}

/// A listing by noun, in the desk's order: each Spec's CLI spelling, its
/// title, and whether it is the user's only.
pub fn lines(specs: &[Value]) -> String {
    let id = |s: &Value| s["id"].as_str().unwrap_or("").to_string();
    let noun = |s: &Value| id(s).split('.').next().unwrap_or("").to_string();
    let mut nouns: Vec<String> = Vec::new();
    for s in specs {
        if !nouns.contains(&noun(s)) {
            nouns.push(noun(s));
        }
    }
    let width = specs.iter().map(|s| id(s).len()).max().unwrap_or(0);
    let mut out = String::new();
    for n in &nouns {
        for s in specs.iter().filter(|s| &noun(s) == n) {
            let user = if s["agent"].is_null() { " (user only)" } else { "" };
            let spelled = id(s).replace('.', " ");
            out += &format!("  {spelled:width$}  {}{user}\n", s["title"].as_str().unwrap_or(""));
        }
    }
    out
}

/// One Spec as `help <cmd>` shows it: its args, effects, an agent's
/// version, and `off` when the window has it.
pub fn spec_text(s: &Value) -> String {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let words = |v: &Value| v.as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    let arg = |a: &Value| {
        let mut how = vec![text(&a["kind"])];
        if a["required"] == true {
            how.push("required".into());
        }
        if a["positional"] == true {
            how.push("positional".into());
        }
        format!("{} ({})", text(&a["name"]), how.join(", "))
    };
    let args = s["args"].as_array().map(|a| a.iter().map(arg).collect::<Vec<_>>().join(", ")).filter(|a| !a.is_empty());
    let mut t = format!("{}: {}\n  {}\n", text(&s["id"]), text(&s["title"]), text(&s["summary"]));
    t += &format!("  args: {}\n", args.as_deref().unwrap_or("none"));
    t += &format!("  effects: {}\n", words(&s["effects"]));
    t += &match &s["agent"] {
        Value::Null => "  an agent's: none (the user's only)\n".to_string(),
        a => format!("  an agent's: {} ({})\n", words(&a["effects"]), text(&a["how"])),
    };
    if let Some(off) = s["off"].as_str() {
        t += &format!("  off: {off}\n");
    }
    t
}

/// When, in UTC to the minute: `2026-12-21 17:53 UTC`.
pub fn when(at_ms: u64) -> String {
    let secs = at_ms / 1000;
    let (y, m, d) = civil(secs / 86_400);
    let day = secs % 86_400;
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", day / 3600, day % 3600 / 60)
}

/// The Gregorian date `days` after 1970-01-01 (Howard Hinnant's
/// `civil_from_days`, for days on or after it).
fn civil(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (era * 400 + yoe + u64::from(m <= 2), m, d)
}

pub const USAGE: &str = "\
usage: synaps-desk [flags] <noun> <verb> [positional] [--arg value]...
       synaps-desk state | commands [--all] | log [--request-id ID] [--last N]
       synaps-desk help <noun> <verb>
       synaps-desk request-id
       synaps-desk info

Drives a synaps-desk window whose user lets agents drive it (Let agents
drive this window). Layout only: open, show and close tabs, split, panels,
Settings, Usage, scroll. One JSON object on stdout; the exit says what to do.

flags: --desk ID  --window ID  --pane ID  --tab ID  --target DESK/WINDOW/PANE/TAB
       --showing CHAT  --if-rev N  --wait DUR (5s; at most 30s)
       --request-id ID  --timeout DUR (--wait + 10s)  --profile NAME
       --socket PATH  --human  --args '{...}'

retries: RID=$(synaps-desk request-id) prints the id alone; resend it with
         --request-id \"$RID\" and the same command, args, --if-rev and
         target flags, spelled the same: it runs at most once. A changed
         call is a new id, after reading state and log --request-id.

exit: 0 ok  1 ran and failed  2 fix the call  3 no desk  4 not allowed
      5 stale  6 busy  7 rate limited  8 not found  9 unsupported
      10 unknown outcome (read state and log)  11 cancelled

The desk lists what it can do now: synaps-desk commands; help <noun>
<verb> is one command's args and effects, the desk's. With no desk (exit
3), both still exit 3, the last listing read beside, marked cached.
";
