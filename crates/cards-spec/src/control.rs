//! App control (`docs/control.md` v4.1): the contract of the lane through
//! which agents drive synaps-desk. The `cards` extension relays; the desk
//! decides and acts; the `synaps-desk` CLI calls. All three build on this
//! module, so they parse, refuse and hash alike. No I/O: clocks, boot ids and
//! random bytes come from the caller.
//!
//! - [`code`]: the error codes, their reasons and the code↔exit table
//!   (§1.4, §3.5).
//! - [`rid`]: the request id's grammar, its boot tag and its horizon (§3.6).
//! - [`ids`]: desks, windows, panes, tabs, grants and the relay's boot
//!   (§2.1).
//! - [`target`]: the selectors and the target grammar (§2.3, §2.5).
//! - [`op`]: an attempt's `op`, the hash a retry must repeat (§3.6).
//! - [`frame`]: lines, methods, roles and every method's params (§1.3,
//!   §1.4).
//!
//! The limits below are §1.3's, §3.5's, §3.6's and §5.3's. Each is a
//! constant here so the relay, the desk and the CLI hold the same ones.

// Tests first: every body is a stub until the next commit.
#![allow(unused, clippy::all)]

/// A closed set of names, each its own string on the wire.
macro_rules! names {
    ($(#[$m:meta])* $name:ident { $($v:ident = $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum $name { $($v),+ }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$v),+];

            /// Its name on the wire.
            pub fn as_str(self) -> &'static str {
                match self { $($name::$v => $s),+ }
            }

            /// From its name on the wire, exactly.
            pub fn parse(s: &str) -> Option<Self> {
                match s { $($s => Some($name::$v),)+ _ => None }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.as_str())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = <std::borrow::Cow<'de, str>>::deserialize(d)?;
                $name::parse(&s).ok_or_else(|| serde::de::Error::custom(format_args!("unknown {}: {s:?}", stringify!($name))))
            }
        }
    };
}

pub mod code;
pub mod frame;
pub mod ids;
pub mod op;
pub mod rid;
pub mod target;

pub use code::{Code, Fault, Why};
pub use ids::{DeskId, GrantId, PaneId, RelayBoot, TabId, WindowId};
pub use op::Op;
pub use rid::{BootTag, Clock, RequestId};
pub use target::{DeskSel, Target};

/// The lane's protocol, in every `hello` (§1.3).
pub const PROTOCOL: u32 = 1;
/// The socket's name in the run folder; a profile's daemon adds
/// `-<profile>` before `.sock` (§1.3).
pub const SOCKET: &str = "synaps-desk-control";
/// The CLI's and the desk's override of the socket's path (§1.3).
pub const SOCKET_ENV: &str = "SYNAPS_DESK_CONTROL_SOCKET";

/// One request frame, the line included (§5.3): past it, `too_large`.
pub const FRAME_MAX: usize = 64 * 1024;
/// The first frame is `hello`, within this, or the connection closes.
pub const HELLO_MS: u64 = 2_000;
/// An id's horizon, H (§3.6): from its mint, an id is accepted for 15
/// minutes, and the relay's routing log keeps it that long.
pub const HORIZON_MS: u64 = 15 * 60 * 1_000;
/// A desk keeps an entry H + 2 minutes from its reservation (§3.6).
pub const ENTRY_MS: u64 = HORIZON_MS + 2 * 60 * 1_000;

/// `--wait` by default and at most (§3.5).
pub const WAIT_MS: u64 = 5_000;
pub const WAIT_MAX_MS: u64 = 30_000;
/// `--timeout` by default is `--wait` plus this (§3.5).
pub const TIMEOUT_EXTRA_MS: u64 = 10_000;
/// The CLI waits for a reply this long past its deadline, then says
/// `timeout` (§3.5).
pub const GRACE_MS: u64 = 2_000;
/// **Reading:** §3.5 bounds `--wait` but not `--timeout`. A deadline is a
/// waiter's lifetime at the relay and the desk, so it is bounded too: the
/// longest wait, plus a minute.
pub const DEADLINE_MAX_MS: u64 = WAIT_MAX_MS + 60_000;

/// The relay's routing log (§3.6, §5.3): at most this many ids, and new
/// ones routed at most [`ROUTE_PER_S`] a second relay-wide.
pub const ROUTES_MAX: usize = 4_096;
pub const ROUTE_PER_S: u32 = 4;
/// `desk.seen` asks at most this many desks, and waits this long (§3.6).
pub const SEEN_DESKS_MAX: usize = 8;
pub const SEEN_MS: u64 = 1_000;
/// A `desk.hello` reusing a connected instance pings the old connection,
/// and replaces it only if this passes unanswered (§2.1).
pub const DUPLICATE_PING_MS: u64 = 1_000;

/// Connections the relay takes (§5.3); more are refused at accept.
pub const CLI_CONNS_MAX: usize = 64;
pub const DESK_CONNS_MAX: usize = 8;
/// Calls in flight on one CLI connection (§5.3).
pub const IN_FLIGHT_MAX: usize = 4;
/// Pending output: per CLI connection, relay-wide, desk-side (§5.3).
pub const PENDING_CLI_MAX: usize = 1024 * 1024;
pub const PENDING_RELAY_MAX: usize = 16 * 1024 * 1024;
pub const PENDING_DESK_MAX: usize = 4 * 1024 * 1024;
/// A peer that doesn't read, and an idle CLI connection, close (§5.3).
pub const NOT_READING_MS: u64 = 30_000;
pub const IDLE_MS: u64 = 60_000;

/// A desk sends `desk.summary` at most this often (§1.4).
pub const SUMMARY_PER_S: u32 = 4;
/// A desk redials from 1 s, doubling, up to 30 s (§1.3).
pub const REDIAL_MS: (u64, u64) = (1_000, 30_000);

/// The desk's bounds the relay must know of (§3.6, §5.3): waiting calls
/// per window and per desk, waiters per entry, the replay table's records.
pub const WAITING_PER_WINDOW: usize = 8;
pub const WAITING_PER_DESK: usize = 32;
pub const WAITERS_MAX: usize = 8;
pub const ENTRIES_MAX: usize = 2_112;

/// `state` at most, and its strings (§3.4).
pub const STATE_MAX: usize = 64 * 1024;
pub const LABEL_MAX: usize = 120;
pub const PATH_MAX: usize = 1024;
/// `log --last N` at most (§3.4).
pub const LOG_LAST_MAX: u32 = 200;
/// The desk's host label, at most (§4.6).
pub const HOST_MAX: usize = 64;

#[cfg(test)]
mod tests;
