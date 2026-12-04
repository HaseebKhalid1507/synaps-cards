//! Agent-made pages (`pages/1`): the contract (R1a of
//! `docs/pages.md`, which points to the design, Revision 3.1). The `cards`
//! extension's `page` tool and the desk both run this module, so both read a
//! page, a call, a selector and a source's value alike.
//!
//! - [`ids`]: the identities of §1.1 ([`StoreId`], [`Inc`], [`Ver`], [`Def`],
//!   [`Tgt`], [`LeaseId`], [`BindId`], [`Boot`], [`Conv`]) and [`PageId`].
//! - [`kind`]: the eleven block kinds of §2.3, their bodies, and what each
//!   path takes ([`Shape`]).
//! - [`source`]: a page's sources (§3.2), normalized, and their [`Def`].
//! - [`select`]: the selector grammar (§3.4); [`tree`]: a source's value as
//!   decoded under its caps, cut arrays and all; [`eval`]: the evaluator;
//!   [`fit`]: a value fitted to its path.
//! - [`call`]: a `cards_page` call's input, validated and normalized, its
//!   digest, and the result's line (§5.2, §5.3).
//! - [`model`]: the page record and applying a change to it (§1.2, §1.5,
//!   §5.2), the bound-path rule (§2.2), the page's caps and its charge
//!   (§1.8, §8.4).
//! - [`record`]: the store's other records (§1.3, §1.4, §1.10, §2.5).
//! - [`health`]: provenance and health (§2.2, §3.6).
//! - [`message`]: a button's or a form's message (§7.3).
//!
//! No I/O, no clock and no randomness: a caller passes the time and the
//! random bytes in. Nothing here is switched on; the tool (R1b) and the desk
//! (R3) use it.
//!
//! **Normal form**, as `cards_spec::block`'s: every record and op is a struct
//! with its keys in schema order, every map a `BTreeMap` (keys in byte
//! order), strings sanitized, numbers canonical ([`crate::block::Num`]), an
//! empty optional string absent. serde_json's `preserve_order` never touches
//! it. The digests hash that form.
//!
//! **Readings.** Where the design leaves a choice open, this module takes one
//! and says so (`Reading:` in the docs); `docs/pages.md` lists them.

use serde::{Serialize, Serializer};

use crate::Error;

pub mod call;
pub mod eval;
pub mod fit;
pub mod health;
pub mod ids;
pub mod kind;
pub mod message;
pub mod model;
pub mod record;
pub mod select;
pub mod source;
pub mod tree;

pub use call::{Call, Envelope, Note, Op, ReadWhat, parse_call};
pub use eval::{Answer, Ctx, Extent, Got, Miss, Omitted, Outcome};
pub use fit::{Fitted, More, fit};
pub use ids::*;
pub use kind::{Body, Kind, Shape};
pub use model::{Block, Page, charge, page_caps};
pub use select::Selector;
pub use source::Source;
pub use tree::{Caps, Tree, decode};

/// The catalog this module implements: `pages/1` (§1.7).
pub const CATALOG: u32 = 1;
/// The records' layout (§1.7): `format` in each record.
pub const FORMAT: u32 = 1;

/// The tool's names: the API name, then the runtime name (§5.1).
pub const NAMES: [&str; 2] = ["cards_page", "cards:page"];

// ── Bounds (§1.8, §3.4, §8.4). Each is tested at N and N+1. ──────────────

/// Live pages in a store.
pub const PAGES_MAX: usize = 64;
/// A page record (`page.json`), compact.
pub const PAGE_MAX_BYTES: usize = 128 * 1024;
/// JSON nodes in a page record: every object, array, string, number,
/// boolean and null.
pub const PAGE_MAX_NODES: usize = 8_000;
/// A page record's nesting, scalars counted (as cards count depth).
pub const PAGE_MAX_DEPTH: usize = 12;
/// What a page inside its caps is charged at most (§8.4).
pub const PAGE_CHARGE_MAX: usize = 512 * 1024;
pub const BLOCKS_MAX: usize = 24;
pub const SOURCES_MAX: usize = 8;
/// Bound paths a block, and a page.
pub const BINDS_BLOCK_MAX: usize = 8;
pub const BINDS_PAGE_MAX: usize = 32;
/// Kept form values a page (`saved.json`'s forms, compact).
pub const SAVED_MAX_BYTES: usize = 4 * 1024;
/// A call's ops, and its compact bytes.
pub const OPS_MAX: usize = 16;
pub const CALL_MAX_BYTES: usize = 16 * 1024;
/// **Reading:** a call nests at most as deep as a page (§1.8's 12).
pub const CALL_MAX_DEPTH: usize = PAGE_MAX_DEPTH;
/// The ids one `remove` names (§5.2).
pub const IDS_MAX: usize = 8;
/// Receipts a page keeps, its create receipt aside (§5.4).
pub const RECEIPTS_MAX: usize = 8;
/// Deletion records in a store, and replay markers (§1.10).
pub const GONE_MAX: usize = 256;
pub const MARKERS_MAX: usize = 256;
/// A deletion record's life.
pub const GONE_MS: u64 = 30 * 24 * 60 * 60 * 1000;
/// The replay horizon, on the owner's monotonic clock (§5.4).
pub const REPLAY_HORIZON_MS: u64 = 15 * 60 * 1000;
/// A success result's first line, in bytes (§5.3).
pub const RESULT_MAX_BYTES: usize = 160;
/// A page's title and sub, in characters (§1.2).
pub const TITLE_MAX: usize = 80;
pub const SUB_MAX: usize = 120;
/// A block's title (§2.1).
pub const BLOCK_TITLE_MAX: usize = 80;
/// A span, of 12 columns (§1.6).
pub const SPAN_MIN: u8 = 4;
pub const SPAN_MAX: u8 = 12;

/// The charge of one node (§8.4): to be measured in R3, and raised there
/// (with the node caps lowered) if a node costs more.
pub const NODE_CHARGE: usize = 48;

// A page inside its caps is inside its charge (§8.4): every node is charged
// 48 and every byte of a string or key once, so the charge is at most its
// bytes and 48 a node. A cap raised past the charge doesn't build.
const _: () = assert!(PAGE_MAX_BYTES + PAGE_MAX_NODES * NODE_CHARGE <= PAGE_CHARGE_MAX);
/// What a decode charges a key it holds while it skips an object (a span of
/// its scratch), beside the key's bytes: released when the object ends.
/// To be measured in R3, as [`NODE_CHARGE`] is.
pub const HELD_KEY_CHARGE: usize = 16;
/// What the fitter charges an element it makes (§8.4).
pub const FIT_ELEMENT_CHARGE: usize = 16;
/// A page's fitted values, all slots (§8.4).
pub const FITTED_MAX: usize = 512 * 1024;

/// A page's id (§1.2), the agent's choice: `^[a-z][a-z0-9_-]{0,31}$`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PageId(String);

/// Its longest, in characters.
pub const PAGE_ID_MAX: usize = 32;

impl PageId {
    pub fn parse(s: &str) -> Option<Self> {
        let b = s.as_bytes();
        let ok = !b.is_empty()
            && b.len() <= PAGE_ID_MAX
            && b[0].is_ascii_lowercase()
            && b[1..].iter().all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-');
        ok.then(|| PageId(s.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for PageId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for PageId {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

/// `v` as a page id, or the refusal that teaches the grammar.
pub(crate) fn page_id(v: Option<&serde_json::Value>, path: &str) -> Result<PageId, Error> {
    let Some(v) = v else {
        return Err(Error::new(path, "required: the page's id"));
    };
    let Some(s) = v.as_str() else {
        return Err(Error::new(path, "must be a page id"));
    };
    PageId::parse(s).ok_or_else(|| {
        Error::new(
            path,
            format!(
                "{} must match ^[a-z][a-z0-9_-]{{0,31}}$: a lowercase letter, then up to 31 lowercase letters, digits, _ or -",
                crate::doc::quote(s)
            ),
        )
    })
}

/// A whole number from `min` to `max` as a `u32`.
pub(crate) fn small(v: &serde_json::Value, path: &str, min: u32, max: u32) -> Result<u32, Error> {
    crate::block::whole(v, path, min.into(), max.into()).map(|n| n as u32)
}

/// Names joined for a refusal: `a, b, c`, or `none`.
pub(crate) fn listed<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let v: Vec<&str> = names.into_iter().collect();
    if v.is_empty() { "none".to_string() } else { v.join(", ") }
}

#[cfg(test)]
mod tests;

/// A refusal's path to the key `k` under `path`, as the design spells it:
/// `bind.text` for a plain key, and `bind["tiles.cost.value"]` for any
/// other (§5.3), quoted and cut as the crate quotes a key.
pub(crate) fn key_at(path: &str, k: &str) -> String {
    let q = crate::key_path(k);
    if q.starts_with('"') { format!("{path}[{q}]") } else { crate::block::join(path, &q) }
}

/// The first key of `o` (in byte order) not in `keys`, refused with what
/// the object takes: `crate::block::known`, with the key spelled as
/// [`key_at`] spells it.
pub(crate) fn known(o: &serde_json::Map<String, serde_json::Value>, keys: &[&str], path: &str, teach: &str) -> Result<(), Error> {
    match crate::first_key(o, |k, _| !keys.contains(&k)) {
        Some(k) => Err(Error::new(key_at(path, k), format!("unknown key; {teach}"))),
        None => Ok(()),
    }
}
