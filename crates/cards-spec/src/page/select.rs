//! The selector grammar (§3.4): what a block's `bind` maps a path to.
//!
//! ```text
//! selector := source ( "." key )* ( "|" op )*
//! key      := [A-Za-z0-9_-]{1,40}            an object's key, or an array's index
//! text     := 1 to 80 characters, none of them "|"
//! n        := 1 to 500
//! op       := "pick:" key | "where:" key "=" text | "count" | "sum" | "avg" | "min" | "max"
//!           | "first" | "last" | "head:" n | "tail:" n | "acc" | ( "." key )+
//! ```
//!
//! At most [`SELECTOR_MAX`] characters and [`OPS_MAX`] ops. There are no
//! loops, no arithmetic between sources and no scripts.
//!
//! **Readings:**
//! - §3.4's table has a key step among the ops (`.k`), and its fixture
//!   writes one after a `where` (`…|.5`): so an op may be a key step, and
//!   `|.a.b` is one op of two steps;
//! - `source` is a source's name (§3.2's `^[a-z][a-z0-9_]{0,15}$`) or
//!   `saved`;
//! - `text` is refused with a control or a bidi character (as every string
//!   the agent writes), and compared as written: it is never shown;
//! - a key is an array's index only when it is a decimal with no leading
//!   zero (`0`, `7`, `4999`); `07` is a key, and no array has it.
//!
//! A selector's normal form is its text: the grammar has one spelling for
//! each selector but `|.a.b` against `|.a|.b`, which differ in their op
//! count and are kept as written.

use serde::{Serialize, Serializer};

use crate::Error;
use crate::doc::quote;
use crate::sanitize::refused_char;

/// A selector's longest, in characters.
pub const SELECTOR_MAX: usize = 160;
/// Its ops, after the source and its key steps.
pub const OPS_MAX: usize = 6;
pub const KEY_MAX: usize = 40;
pub const TEXT_MAX: usize = 80;
/// `head:n` and `tail:n`.
pub const N_MAX: u32 = 500;
/// A source's name (§3.2), and the reserved `saved` (§2.5).
pub const SOURCE_NAME_MAX: usize = 16;
pub const SAVED: &str = "saved";

/// A source's name: `^[a-z][a-z0-9_]{0,15}$`.
pub fn source_name(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= SOURCE_NAME_MAX
        && b[0].is_ascii_lowercase()
        && b[1..].iter().all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

/// A key: `[A-Za-z0-9_-]{1,40}`.
pub fn key(s: &str) -> bool {
    !s.is_empty() && s.len() <= KEY_MAX && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A key read as an array's index: a decimal with no leading zero.
pub fn index(k: &str) -> Option<usize> {
    let ok = !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()) && (k == "0" || !k.starts_with('0'));
    if ok { k.parse().ok() } else { None }
}

/// One step after `|`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    /// `.k(.k)*`
    Key(Vec<String>),
    Pick(String),
    /// `where:k=v`. `v` of `.` is the page's folder texts (§1.9).
    Where(String, String),
    Count,
    Sum,
    Avg,
    Min,
    Max,
    First,
    Last,
    Head(u32),
    Tail(u32),
    Acc,
}

impl Op {
    /// Whether it counts what it left out (§3.4): `n of m`.
    pub fn is_aggregate(&self) -> bool {
        matches!(self, Op::Sum | Op::Avg | Op::Min | Op::Max | Op::Acc)
    }
}

impl std::fmt::Display for Op {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Op::Key(ks) => ks.iter().try_for_each(|k| write!(f, ".{k}")),
            Op::Pick(k) => write!(f, "pick:{k}"),
            Op::Where(k, v) => write!(f, "where:{k}={v}"),
            Op::Count => f.write_str("count"),
            Op::Sum => f.write_str("sum"),
            Op::Avg => f.write_str("avg"),
            Op::Min => f.write_str("min"),
            Op::Max => f.write_str("max"),
            Op::First => f.write_str("first"),
            Op::Last => f.write_str("last"),
            Op::Head(n) => write!(f, "head:{n}"),
            Op::Tail(n) => write!(f, "tail:{n}"),
            Op::Acc => f.write_str("acc"),
        }
    }
}

/// A parsed selector.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Selector {
    pub source: String,
    /// The key steps before the first `|`.
    pub keys: Vec<String>,
    pub ops: Vec<Op>,
}

const OPS_TAUGHT: &str = "pick:key, where:key=text, count, sum, avg, min, max, first, last, head:n, tail:n, acc or .key";

impl Selector {
    /// Parse `s`; `path` names it in a refusal.
    pub fn parse(s: &str, path: &str) -> Result<Self, Error> {
        if let Some((c, why)) = refused_char(s) {
            return Err(Error::new(path, format!("holds U+{:04X} ({why}); remove it", c as u32)));
        }
        let n = s.chars().count();
        if n > SELECTOR_MAX {
            return Err(Error::new(path, format!("at most {SELECTOR_MAX} characters (got {n}); bind fewer steps, or shape the file")));
        }
        let mut parts = s.split('|');
        let head = parts.next().unwrap_or_default();
        let mut segs = head.split('.');
        let source = segs.next().unwrap_or_default();
        if !(source_name(source) || source == SAVED) {
            return Err(Error::new(path, format!("{} must start with a source's name (^[a-z][a-z0-9_]{{0,15}}$, or saved)", quote(s))));
        }
        let keys = segs.map(|k| step(k, s, path)).collect::<Result<Vec<_>, _>>()?;
        let ops = parts.map(|o| op(o, s, path)).collect::<Result<Vec<_>, _>>()?;
        if ops.len() > OPS_MAX {
            return Err(Error::new(path, format!("at most {OPS_MAX} ops (got {}); shape the file instead", ops.len())));
        }
        Ok(Selector { source: source.to_string(), keys, ops })
    }

    /// The source of `saved.<form>.<field>`'s form and field, if it is one.
    pub fn saved(&self) -> Option<(&str, &str)> {
        match (self.source.as_str(), self.keys.as_slice()) {
            (SAVED, [form, field]) => Some((form, field)),
            _ => None,
        }
    }
}

fn step(k: &str, whole: &str, path: &str) -> Result<String, Error> {
    if key(k) {
        Ok(k.to_string())
    } else {
        Err(Error::new(path, format!("{} has a key that isn't one ([A-Za-z0-9_-]{{1,40}}): {}", quote(whole), quote(k))))
    }
}

fn op(o: &str, whole: &str, path: &str) -> Result<Op, Error> {
    let bad = || Error::new(path, format!("{} isn't an op; use {OPS_TAUGHT}", quote(o)));
    if let Some(rest) = o.strip_prefix('.') {
        return Ok(Op::Key(rest.split('.').map(|k| step(k, whole, path)).collect::<Result<_, _>>()?));
    }
    if let Some(k) = o.strip_prefix("pick:") {
        return Ok(Op::Pick(step(k, whole, path)?));
    }
    if let Some(kv) = o.strip_prefix("where:") {
        let Some((k, v)) = kv.split_once('=') else {
            return Err(Error::new(path, format!("{} needs where:key=text", quote(o))));
        };
        let k = step(k, whole, path)?;
        let n = v.chars().count();
        if n == 0 || n > TEXT_MAX {
            return Err(Error::new(path, format!("{}: the text is 1 to {TEXT_MAX} characters (got {n})", quote(o))));
        }
        return Ok(Op::Where(k, v.to_string()));
    }
    for (name, make) in [("head:", Op::Head as fn(u32) -> Op), ("tail:", Op::Tail)] {
        if let Some(n) = o.strip_prefix(name) {
            return match crate::block::decimal(n) {
                Some((n, "")) if n <= N_MAX => Ok(make(n)),
                _ => Err(Error::new(path, format!("{}: n is 1 to {N_MAX}", quote(o)))),
            };
        }
    }
    Ok(match o {
        "count" => Op::Count,
        "sum" => Op::Sum,
        "avg" => Op::Avg,
        "min" => Op::Min,
        "max" => Op::Max,
        "first" => Op::First,
        "last" => Op::Last,
        "acc" => Op::Acc,
        _ => return Err(bad()),
    })
}

impl std::fmt::Display for Selector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.source)?;
        self.keys.iter().try_for_each(|k| write!(f, ".{k}"))?;
        self.ops.iter().try_for_each(|o| write!(f, "|{o}"))
    }
}

impl Serialize for Selector {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
