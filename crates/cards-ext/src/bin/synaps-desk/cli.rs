//! The CLI's words, flags and output (`docs/control.md` §3.5), apart from
//! the socket: what a test can run without one.
#![allow(unused, clippy::all)]
// Red: every body is `todo!()` until the next commit.

use cards_spec::control::code::{Code, Fault};
use cards_spec::control::frame::{Call, Cmd, Failure};
use cards_spec::control::rid::RequestId;
use cards_spec::control::target::{Flags, Target};
use cards_spec::control::{DEADLINE_MAX_MS, TIMEOUT_EXTRA_MS, WAIT_MAX_MS, WAIT_MS};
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
    todo!()
}

fn ask(words: &[String], g: &mut Globals, own: Map<String, Value>, typed: Option<Map<String, Value>>) -> Result<Ask, String> {
    todo!()
}

/// `5s`, `500ms`, `2m`; a bare number is seconds.
pub fn duration(s: &str) -> Result<u64, String> {
    todo!()
}

/// The call a command makes, its id given: its wait, its deadline (the
/// timeout, `--wait` plus 10 s unless given), and its target from the flags.
pub fn call(g: &Globals, cmd: &str, args: Map<String, Value>, request_id: RequestId) -> Result<Call, String> {
    todo!()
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
    todo!()
}

/// An error, the lane's or the CLI's own. A code this CLI doesn't know is
/// `protocol`'s exit: an older CLI.
pub fn failed(request_id: Option<&str>, desk: Option<&str>, error: Value) -> Out {
    todo!()
}

/// The CLI's own failure, with its code.
pub fn own(request_id: Option<&str>, fault: Fault, message: impl Into<String>) -> Out {
    todo!()
}

/// `--human`'s line.
pub fn human(o: &Out) -> String {
    todo!()
}

pub const USAGE: &str = "\
usage: synaps-desk [flags] <noun> <verb> [positional] [--arg value]...
       synaps-desk state | commands [--all] | log [--request-id ID] [--last N]
       synaps-desk request-id
       synaps-desk info

Drives a synaps-desk window whose user lets agents drive it (Let agents
drive this window). Layout only: open, show and close tabs, split, panels,
Settings, Usage, scroll. One JSON object on stdout; the exit says what to do.

flags: --desk ID  --window ID  --pane ID  --tab ID  --target DESK/WINDOW/PANE/TAB
       --showing CHAT  --if-rev N  --wait DUR (5s; at most 30s)
       --request-id ID  --timeout DUR (--wait + 10s)  --profile NAME
       --socket PATH  --human  --args '{...}'

retries: RID=$(synaps-desk request-id), then resend the same --request-id
         \"$RID\" with the same command and target: it runs at most once.

exit: 0 ok  1 ran and failed  2 fix the call  3 no desk  4 not allowed
      5 stale  6 busy  7 rate limited  8 not found  9 unsupported
      10 unknown outcome (read state and log)  11 cancelled

The desk lists what it can do now: synaps-desk commands.
";
