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
#![allow(unused, clippy::all)]
// Red: every body is `todo!()` until the next commit.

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
    todo!()
}

/// One invocation: what it printed and its exit.
fn run(argv: &[String], out: &mut impl Write) -> u8 {
    todo!()
}

fn print(out: &mut impl Write, human: bool, o: &Out) -> u8 {
    todo!()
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
        todo!()
    }

    /// Where the relay is (§1.3, the CLI's side).
    pub fn socket(g: &Globals) -> Result<PathBuf, String> {
        todo!()
    }

    pub fn ask(g: &Globals, ask: Ask) -> Out {
        todo!()
    }

    enum Lost {
        Timeout,
        Closed(String),
    }

    impl std::fmt::Display for Lost {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            todo!()
        }
    }

    struct Lane {
        w: UnixStream,
        r: BufReader<UnixStream>,
    }

    impl Lane {
        fn new(s: UnixStream) -> Lane {
            todo!()
        }

        /// Send `line` and read until the reply to `id`, by `within`: its
        /// result or error, and the desk a `routed` named.
        fn ask(&mut self, line: &str, id: u64, within: Duration) -> Result<(Result<Value, Value>, Option<String>), Lost> {
            todo!()
        }
    }
}
