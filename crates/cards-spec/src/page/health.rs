//! Provenance (§2.2) and health (§3.6): what each value says about itself,
//! and what a source's reader says about its last read.
//!
//! **Three labels, never merged:** origin (where a value came from), health
//! (whether the last read worked, and when), accuracy (nothing: the desk
//! doesn't claim it).
//!
//! - [`Origin`] and [`slots`]: each value slot of a block, typed, read from
//!   a named source, or kept by the user; [`header`] is the block's one
//!   line (`typed · r3`, `checks · file · 10 s`, `3 sources`,
//!   `mixed · 3 read · 1 typed · 1 yours`).
//! - [`Health`]: the record a reader keeps for each source, on the wire.
//!   Times cross the wire as spans, never clock times.
//! - [`Gens`]: `vgen` moves when the value's bytes change, `hgen` when what
//!   the reader would say changes. A failure and a recovery to the same
//!   value move `hgen` twice and `vgen` never.
//! - [`drawn`]: what a source draws as (reading, live, quiet, stale,
//!   failed, off, held), by the desk's monotonic clock; [`stale_after_ms`]
//!   and [`backoff_s`].
//! - [`Slot`]: what a bound slot draws, apart from its source (§3.4's last
//!   table).

use serde::{Serialize, Serializer};

use super::eval::Omitted;
use super::fit::{Fit, Fitted, Good, NoFit};
use super::ids::{Def, Tgt};
use super::model::{Block, Page};
use super::select::SAVED;
use super::source::Source;
use crate::digest::sha256;

/// Where a slot's value comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The agent wrote it into the page: `typed`.
    Typed,
    /// Bound to a named source: `steps · file`. Until it is read on this
    /// definition, it draws `—`.
    Read { source: String, from: &'static str },
    /// The user kept it through a form on this page: `yours`.
    Kept,
}

impl Origin {
    /// Its mark under a value or in a legend.
    pub fn mark(&self) -> String {
        match self {
            Origin::Typed => "typed".into(),
            Origin::Read { source, from } => format!("{source} · {from}"),
            Origin::Kept => "yours".into(),
        }
    }
}

/// A block's value slots that hold something: each path and its origin. A
/// bindable path neither typed nor bound isn't a slot.
pub fn slots(page: &Page, block: &Block) -> Vec<(String, Origin)> {
    block
        .body
        .slots()
        .into_iter()
        .filter_map(|p| {
            let origin = match block.bind.get(&p) {
                Some(sel) if sel.source == SAVED => Origin::Kept,
                Some(sel) => {
                    Origin::Read { source: sel.source.clone(), from: page.sources.get(&sel.source).map_or("source", |s| s.source.from()) }
                }
                None if block.body.typed_at(&p) => Origin::Typed,
                None => return None,
            };
            Some((p, origin))
        })
        .collect()
}

/// A cadence as a header says it: `10 s`, `2 m`.
fn cadence(s: u32) -> String {
    if s >= 60 && s.is_multiple_of(60) { format!("{} m", s / 60) } else { format!("{s} s") }
}

/// The block's header line, after its title (§2.2). A chat holds no
/// values, and says nothing of them: its line is empty.
pub fn header(page: &Page, block: &Block) -> String {
    if block.kind == super::kind::Kind::Chat {
        return String::new();
    }
    let slots = slots(page, block);
    let read: Vec<&String> =
        slots.iter().filter_map(|(_, o)| if let Origin::Read { source, .. } = o { Some(source) } else { None }).collect();
    let typed = slots.iter().filter(|(_, o)| *o == Origin::Typed).count();
    let kept = slots.iter().filter(|(_, o)| *o == Origin::Kept).count();
    let kinds = usize::from(!read.is_empty()) + usize::from(typed > 0) + usize::from(kept > 0);
    if kinds > 1 {
        let mut parts = vec!["mixed".to_string()];
        if !read.is_empty() {
            parts.push(format!("{} read", read.len()));
        }
        if typed > 0 {
            parts.push(format!("{typed} typed"));
        }
        if kept > 0 {
            parts.push(format!("{kept} yours"));
        }
        return parts.join(" · ");
    }
    if kept > 0 {
        return "yours".into();
    }
    let mut names: Vec<&String> = read.clone();
    names.sort();
    names.dedup();
    match names.as_slice() {
        [] => format!("typed · r{}", block.rev),
        [one] => {
            let s = page.sources.get(*one).map(|s| &s.source);
            match s {
                Some(src @ Source::Daemon { .. }) => format!("{one} · {}", src.from()),
                Some(src) => format!("{one} · {} · {}", src.from(), cadence(src.every().unwrap_or(0))),
                None => one.to_string(),
            }
        }
        many => format!("{} sources", many.len()),
    }
}

// ── Health ────────────────────────────────────────────────────────────────

/// What a reader says of a source (§3.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    /// No read of this definition has answered.
    Reading,
    Ok,
    /// Read fine, and not written within its `fresh`.
    Quiet,
    Failed,
    /// It can't run here.
    Off,
}

impl Serialize for State {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(match self {
            State::Reading => "reading",
            State::Ok => "ok",
            State::Quiet => "quiet",
            State::Failed => "failed",
            State::Off => "off",
        })
    }
}

/// Why a source failed or is off: a code and its text.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Reason {
    pub code: String,
    pub text: String,
}

/// The record a reader keeps for one source (§3.6), as a `pages.wait`
/// reply carries it. Every time is a span on the reader's own clock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Health {
    pub def: Def,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tgt: Option<Tgt>,
    pub vgen: u64,
    pub hgen: u64,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_ago_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ok_ago_ms: Option<u64>,
    /// A file's modification time, as a span. Never the daemon's or
    /// telemetry's (§3.2).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub produced_ago_ms: Option<u64>,
    pub skipped: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_in_ms: Option<u64>,
}

/// A source's two generations (§3.6), as its reader moves them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gens {
    pub vgen: u64,
    pub hgen: u64,
    value: Option<[u8; 32]>,
    says: Option<(State, Option<Reason>, u32)>,
}

impl Gens {
    /// A read gave these normalized bytes: `vgen` moves only if they
    /// differ. Returns whether it moved.
    pub fn value(&mut self, bytes: &[u8]) -> bool {
        let h = sha256(bytes);
        let moved = self.value != Some(h);
        if moved {
            self.value = Some(h);
            self.vgen += 1;
        }
        moved
    }

    /// The reader would now say this: `hgen` moves only if it differs.
    pub fn say(&mut self, state: State, reason: Option<Reason>, skipped: u32) -> bool {
        let says = Some((state, reason, skipped));
        let moved = self.says != says;
        if moved {
            self.says = says;
            self.hgen += 1;
        }
        moved
    }
}

/// What a source draws as (§3.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawn {
    Reading,
    Live,
    Quiet,
    Stale,
    Failed,
    Off,
    /// The lane or the daemon is unreachable: the page as it last was.
    Held,
}

/// How a source is renewed, for its stale rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renewal {
    /// A file or telemetry, read every `every` seconds.
    Every(u32),
    /// The daemon's session list.
    List,
    /// An attached session's `stats` and `cache`: never stale, off when
    /// the attachment isn't held.
    Attached,
}

impl Renewal {
    pub fn of(source: &Source) -> Renewal {
        match source.every() {
            Some(e) => Renewal::Every(e),
            None => Renewal::List,
        }
    }
}

/// The daemon list's deadline: five polls.
pub const LIST_STALE_MS: u64 = 15_000;
/// A failure's backoff stops here.
pub const BACKOFF_MAX_S: u32 = 300;

/// No success within this is stale: `max(3 × every, every + 45 s)` for a
/// file or telemetry, 15 s for the daemon's list, never for an attachment.
pub fn stale_after_ms(r: Renewal) -> Option<u64> {
    match r {
        Renewal::Every(e) => {
            let e = u64::from(e) * 1000;
            Some((3 * e).max(e + 45_000))
        }
        Renewal::List => Some(LIST_STALE_MS),
        Renewal::Attached => None,
    }
}

/// The next try after `k` failures in a row: `every × 2^k`, at most 5
/// minutes; `every` again after a success (`k` = 0).
pub fn backoff_s(every: u32, k: u32) -> u32 {
    let x = u64::from(every) << k.min(16);
    x.min(u64::from(BACKOFF_MAX_S).max(u64::from(every))) as u32
}

/// What a source draws as: the reader's state, how long ago its last
/// success was anchored on the desk's monotonic clock, its renewal, and
/// whether the lane is up.
pub fn drawn(state: State, ok_ago_ms: Option<u64>, r: Renewal, lane_up: bool) -> Drawn {
    if !lane_up {
        return Drawn::Held;
    }
    match state {
        State::Off => Drawn::Off,
        State::Reading => Drawn::Reading,
        State::Failed => Drawn::Failed,
        State::Ok | State::Quiet => {
            let stale = match (stale_after_ms(r), ok_ago_ms) {
                (Some(d), Some(a)) => a > d,
                (Some(_), None) => true,
                (None, _) => false,
            };
            match (stale, state) {
                (true, _) => Drawn::Stale,
                (false, State::Quiet) => Drawn::Quiet,
                _ => Drawn::Live,
            }
        }
    }
}

/// What a bound slot draws (§3.4's last table).
#[derive(Clone, Debug, PartialEq)]
pub enum Slot {
    /// The value, and what an aggregate left out (`3 of 5`).
    Value(Fitted, Option<Omitted>),
    /// `—`, a warning mark on the slot, and the reason. Never the old
    /// value.
    NoFit(NoFit),
    /// The last good value of this definition, stepped down, with what it
    /// left out (`3 of 5`) as it said it live.
    LastGood(Fitted, Option<Omitted>),
    /// `—`: nothing read on this definition yet, or nothing good to keep.
    Dash,
}

/// A bound slot, from its source's state, the fit of the last read and the
/// last good fit of this definition.
pub fn slot(source: Drawn, fit: Option<&Fit>, last_good: Option<&Good>) -> Slot {
    match source {
        Drawn::Reading => Slot::Dash,
        Drawn::Live | Drawn::Quiet => match fit {
            Some(Ok((f, om))) => Slot::Value(f.clone(), *om),
            Some(Err(e)) => Slot::NoFit(e.clone()),
            None => Slot::Dash,
        },
        Drawn::Stale | Drawn::Failed | Drawn::Off | Drawn::Held => match last_good {
            Some((f, om)) => Slot::LastGood(f.clone(), *om),
            None => Slot::Dash,
        },
    }
}
