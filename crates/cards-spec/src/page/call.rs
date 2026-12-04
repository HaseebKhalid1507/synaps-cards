//! A `cards_page` call (§5.2): its input validated and normalized, its
//! digest, and the result's first line (§5.3).
//!
//! A call is one of four things: a **change** (`title`, `sub`, `sources` and
//! `ops`, in any mix; with no `base` it makes the page), a `read`, a `list`
//! or a `delete`. [`parse_call`] knows no page: the extension then applies a
//! change to the page it holds ([`super::model`]), and the desk hashes the
//! call in a transcript with this same function (§7.1).
//!
//! **Normal form:** [`Call`] serializes its keys in schema order (`page`,
//! `base`, `title`, `sub`, `sources`, `ops`, `read`, `list`, `delete`), an
//! op's in its own, maps in byte order. A `put`'s body is normalized by its
//! kind. A patch's `set` and `append` values can't be: a patch names no kind.
//! They are written canonically ([`Canon`]): objects' keys in byte order,
//! numbers as [`crate::block::Num`] writes them. So a call spelled two ways
//! (key order, spaces, escapes, `1.0` for `1`, a default given) has one
//! digest.
//!
//! **Readings:**
//! - a new page needs a `title`; `sub:""` clears the sub;
//! - `list` and `read` take nothing else (a `read` takes its `page`);
//! - `delete` takes `page` and `base` alone;
//! - a change with no title, sub, source or op is refused: it would say
//!   nothing;
//! - a patch's paths are `seg(.seg){0,2}`, each segment a field name
//!   (`[a-z_]{1,16}`) or an item id; `remove` names items (`list.item`), at
//!   most [`super::IDS_MAX`]; unbinding a path that isn't bound changes
//!   nothing;
//! - a patch may not set a path it binds, nor set or append inside an item
//!   it removes (the overlap rule, §1.4 of blocks).

use super::key_at;
use std::collections::BTreeMap;

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use super::ids::Ver;
use super::kind::{Body, Bound, Kind};
use super::select::Selector;
use super::source::{FROMS, Source, parse_map};
use super::{
    BINDS_BLOCK_MAX, BLOCK_TITLE_MAX, CALL_MAX_BYTES, CALL_MAX_DEPTH, IDS_MAX, OPS_MAX, PageId, SPAN_MAX, SPAN_MIN, SUB_MAX, TITLE_MAX,
};
use crate::block::{BlockId, ItemId, Num, block_id, decimal, join, object};
use crate::digest::Digest;
use crate::doc::{json_quote, quote, string};
use crate::sanitize::Lines;
use crate::{Error, deeper_than, first_key, json_len_within};

/// What this build implements of `pages/1` (§7.4): the kinds it makes and
/// the sources it reads. A call for anything else is refused with what is.
#[derive(Clone, Copy, Debug)]
pub struct Offer {
    pub kinds: &'static [Kind],
    pub froms: &'static [&'static str],
}

impl Offer {
    /// All of `pages/1`.
    pub const ALL: Offer = Offer {
        kinds: &[
            Kind::Markdown,
            Kind::Stats,
            Kind::Status,
            Kind::Plan,
            Kind::List,
            Kind::Table,
            Kind::Chart,
            Kind::Log,
            Kind::Chat,
            Kind::Actions,
            Kind::Form,
        ],
        froms: &FROMS,
    };
}

/// Where a block goes (§5.2): first (`"after":""`), or after a block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum After {
    First,
    Block(BlockId),
}

impl Serialize for After {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            After::First => s.serialize_str(""),
            After::Block(b) => b.serialize(s),
        }
    }
}

/// A JSON value written canonically: objects' keys in byte order, numbers
/// as [`Num`] writes them. Every number in it is finite (JSON's are).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canon(pub Value);

impl Serialize for Canon {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        canon(&self.0, s)
    }
}

fn canon<S: Serializer>(v: &Value, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Value::Number(_) => Num::parse(v).expect("a JSON number is finite").serialize(s),
        Value::Array(a) => s.collect_seq(a.iter().map(|v| Canon(v.clone()))),
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            let mut m = s.serialize_map(Some(keys.len()))?;
            for k in keys {
                m.serialize_entry(k, &Canon(o[k].clone()))?;
            }
            m.end()
        }
        other => other.serialize(s),
    }
}

/// A patch's parts (§5.2), each map in byte order of its paths.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize)]
pub struct Patch {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub set: BTreeMap<String, Canon>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub append: BTreeMap<String, Canon>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub remove: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub order: BTreeMap<String, Vec<ItemId>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bind: BTreeMap<String, Option<Selector>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<u32>,
}

/// One block op (§5.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Put {
        id: BlockId,
        kind: Kind,
        title: Option<String>,
        /// 12 when not given; never on a chat.
        span: Option<u32>,
        after: Option<After>,
        body: Body,
        bind: BTreeMap<String, Selector>,
    },
    Patch {
        id: BlockId,
        patch: Patch,
    },
    Move {
        id: BlockId,
        after: After,
    },
    Remove {
        ids: Vec<BlockId>,
    },
}

impl Serialize for Op {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        match self {
            Op::Put { id, kind, title, span, after, body, bind } => {
                m.serialize_entry("op", "put")?;
                m.serialize_entry("id", id)?;
                m.serialize_entry("kind", kind)?;
                if let Some(t) = title {
                    m.serialize_entry("title", t)?;
                }
                if let Some(n) = span {
                    m.serialize_entry("span", n)?;
                }
                if let Some(a) = after {
                    m.serialize_entry("after", a)?;
                }
                m.serialize_entry("body", body)?;
                if !bind.is_empty() {
                    m.serialize_entry("bind", bind)?;
                }
            }
            Op::Patch { id, patch } => {
                m.serialize_entry("op", "patch")?;
                m.serialize_entry("id", id)?;
                if !patch.set.is_empty() {
                    m.serialize_entry("set", &patch.set)?;
                }
                if !patch.append.is_empty() {
                    m.serialize_entry("append", &patch.append)?;
                }
                if !patch.remove.is_empty() {
                    m.serialize_entry("remove", &patch.remove)?;
                }
                if !patch.order.is_empty() {
                    m.serialize_entry("order", &patch.order)?;
                }
                if !patch.bind.is_empty() {
                    m.serialize_entry("bind", &patch.bind)?;
                }
                if let Some(t) = &patch.title {
                    m.serialize_entry("title", t)?;
                }
                if let Some(n) = patch.span {
                    m.serialize_entry("span", &n)?;
                }
            }
            Op::Move { id, after } => {
                m.serialize_entry("op", "move")?;
                m.serialize_entry("id", id)?;
                m.serialize_entry("after", after)?;
            }
            Op::Remove { ids } => {
                m.serialize_entry("op", "remove")?;
                m.serialize_entry("ids", ids)?;
            }
        }
        m.end()
    }
}

/// What a `read` asks for (§5.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadWhat {
    Outline,
    Blocks(Vec<BlockId>),
    Sources,
    /// The next part of a long block, after an item or a line.
    Part {
        block: BlockId,
        after: String,
    },
}

impl Serialize for ReadWhat {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            ReadWhat::Outline => s.serialize_bool(true),
            ReadWhat::Blocks(ids) => ids.serialize(s),
            ReadWhat::Sources => s.serialize_str("sources"),
            ReadWhat::Part { block, after } => {
                let mut m = s.serialize_map(Some(2))?;
                m.serialize_entry("block", block)?;
                m.serialize_entry("after", after)?;
                m.end()
            }
        }
    }
}

/// A change (§5.2): no `base` makes the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub page: PageId,
    pub base: Option<Ver>,
    pub title: Option<String>,
    /// `Some("")` clears it.
    pub sub: Option<String>,
    /// A name to its source, or to `None`, which removes it.
    pub sources: BTreeMap<String, Option<Source>>,
    pub ops: Vec<Op>,
}

/// A validated, normalized call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    Change(Change),
    Read { page: PageId, what: ReadWhat },
    List { after: Option<PageId> },
    Delete { page: PageId, base: Ver },
}

impl Serialize for Call {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        match self {
            Call::Change(c) => {
                m.serialize_entry("page", &c.page)?;
                if let Some(b) = &c.base {
                    m.serialize_entry("base", b)?;
                }
                if let Some(t) = &c.title {
                    m.serialize_entry("title", t)?;
                }
                if let Some(t) = &c.sub {
                    m.serialize_entry("sub", t)?;
                }
                if !c.sources.is_empty() {
                    m.serialize_entry("sources", &c.sources)?;
                }
                if !c.ops.is_empty() {
                    m.serialize_entry("ops", &c.ops)?;
                }
            }
            Call::Read { page, what } => {
                m.serialize_entry("page", page)?;
                m.serialize_entry("read", what)?;
            }
            Call::List { after: None } => m.serialize_entry("list", &true)?,
            Call::List { after: Some(a) } => {
                struct After<'a>(&'a PageId);
                impl Serialize for After<'_> {
                    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                        let mut m = s.serialize_map(Some(1))?;
                        m.serialize_entry("after", self.0)?;
                        m.end()
                    }
                }
                m.serialize_entry("list", &After(a))?;
            }
            Call::Delete { page, base } => {
                m.serialize_entry("page", page)?;
                m.serialize_entry("base", base)?;
                m.serialize_entry("delete", &true)?;
            }
        }
        m.end()
    }
}

impl Call {
    /// What the digest hashes: the normalized call, compact.
    pub fn preimage(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("a call serializes")
    }

    /// The first 16 hex of SHA-256 over [`Call::preimage`] (§5.3), as the
    /// cards' digest is built.
    pub fn digest(&self) -> Digest {
        Digest::of(&self.preimage())
    }
}

const SHAPE: &str = "{page, base?, title?, sub?, sources?, ops?} or {page, read} or {list} or {page, base, delete:true}";

/// Validate and normalize a `cards_page` input. `offer` is what this build
/// makes and reads (§7.4). Checks run cheapest first: depth, bytes, then the
/// keys in schema order; the first failure is the refusal.
pub fn parse_call(input: &Value, offer: &Offer) -> Result<Call, Error> {
    if deeper_than(input, CALL_MAX_DEPTH) {
        return Err(Error::new("input", format!("nested too deep: a call nests at most {CALL_MAX_DEPTH} levels")));
    }
    if json_len_within(input, CALL_MAX_BYTES).is_none() {
        return Err(Error::new("input", format!("over {CALL_MAX_BYTES} bytes; split the ops over calls")));
    }
    let Some(o) = input.as_object() else {
        return Err(Error::new("input", format!("must be a JSON object {SHAPE}")));
    };
    let keys = ["page", "base", "title", "sub", "sources", "ops", "read", "list", "delete"];
    if let Some(k) = first_key(o, |k, _| !keys.contains(&k)) {
        return Err(Error::new(
            key_at("", k),
            "unknown parameter; a call takes page, base, title, sub, sources, ops, read, list and delete",
        ));
    }
    let only = |allowed: &[&str], what: &str| -> Result<(), Error> {
        match first_key(o, |k, _| !allowed.contains(&k)) {
            Some(k) => Err(Error::new(key_at("", k), format!("{what}; leave it out"))),
            None => Ok(()),
        }
    };
    if let Some(l) = o.get("list") {
        only(&["list"], "list lists your folder's pages and takes nothing else")?;
        return list(l);
    }
    let page = super::page_id(o.get("page"), "page")?;
    if let Some(r) = o.get("read") {
        only(&["page", "read"], "read takes the page alone")?;
        return Ok(Call::Read { page, what: read(r)? });
    }
    let base = o.get("base").map(base).transpose()?;
    if let Some(d) = o.get("delete") {
        if d != true {
            return Err(Error::new("delete", "must be true"));
        }
        only(&["page", "base", "delete"], "delete takes page and base alone")?;
        let Some(base) = base else {
            return Err(Error::new("base", "required to delete: the base= token of the last result for this page, or read it"));
        };
        return Ok(Call::Delete { page, base });
    }
    let title =
        o.get("title").map(|v| string(v, "title", Lines::Single, 1, TITLE_MAX, "; shorten it (the sub holds up to 120)")).transpose()?;
    if base.is_none() && title.is_none() {
        return Err(Error::new("title", "a new page needs a title; give one, or send the base= token to change a page that exists"));
    }
    let sub = o.get("sub").map(|v| string(v, "sub", Lines::Single, 0, SUB_MAX, "; shorten it")).transpose()?;
    let sources = match o.get("sources") {
        Some(v) => parse_map(v, "sources", offer.froms, true)?,
        None => BTreeMap::new(),
    };
    let ops = match o.get("ops") {
        Some(v) => {
            let Some(items) = v.as_array() else {
                return Err(Error::new("ops", format!("must be a list of 0 to {OPS_MAX} ops")));
            };
            if items.len() > OPS_MAX {
                return Err(Error::new("ops", format!("at most {OPS_MAX} (got {}); split them over calls", items.len())));
            }
            items.iter().enumerate().map(|(i, v)| op(v, &format!("ops[{i}]"), offer)).collect::<Result<Vec<_>, _>>()?
        }
        None => Vec::new(),
    };
    if title.is_none() && sub.is_none() && sources.is_empty() && ops.is_empty() {
        return Err(Error::new("input", "this call changes nothing; give ops, title, sub or sources, or read:true"));
    }
    Ok(Call::Change(Change { page, base, title, sub, sources, ops }))
}

fn base(v: &Value) -> Result<Ver, Error> {
    match v.as_str().and_then(Ver::parse) {
        Some(ver) => Ok(ver),
        None => Err(Error::new(
            "base",
            format!("{} isn't a page's version; copy the base= token of the last result, or read the page", json_quote(v)),
        )),
    }
}

fn list(v: &Value) -> Result<Call, Error> {
    match v {
        Value::Bool(true) => Ok(Call::List { after: None }),
        Value::Object(o) => {
            super::known(o, &["after"], "list", "list takes after")?;
            Ok(Call::List { after: Some(super::page_id(o.get("after"), "list.after")?) })
        }
        _ => Err(Error::new("list", "must be true, or {\"after\":<page id>} for the next 16")),
    }
}

fn read(v: &Value) -> Result<ReadWhat, Error> {
    match v {
        Value::Bool(true) => Ok(ReadWhat::Outline),
        Value::String(s) if s == "sources" => Ok(ReadWhat::Sources),
        Value::Array(a) => {
            if a.is_empty() || a.len() > super::BLOCKS_MAX {
                return Err(Error::new("read", format!("names 1 to {} blocks", super::BLOCKS_MAX)));
            }
            let mut ids: Vec<BlockId> = Vec::new();
            for (i, v) in a.iter().enumerate() {
                let p = format!("read[{i}]");
                let id = block_id(Some(v), &p)?;
                if ids.contains(&id) {
                    return Err(Error::new(p, format!("{} is listed twice", json_quote(v))));
                }
                ids.push(id);
            }
            Ok(ReadWhat::Blocks(ids))
        }
        Value::Object(o) => {
            super::known(o, &["block", "after"], "read", "a part takes block and after")?;
            let block = block_id(o.get("block"), "read.block")?;
            let after = match o.get("after").and_then(Value::as_str) {
                Some(a) if !a.is_empty() && a.len() <= 24 => a.to_string(),
                _ => return Err(Error::new("read.after", "required: the item or line the last part ended at (its more: says)")),
            };
            Ok(ReadWhat::Part { block, after })
        }
        _ => Err(Error::new("read", "must be true, [block ids], \"sources\" or {block, after}")),
    }
}

fn span(v: &Value, path: &str) -> Result<u32, Error> {
    super::small(v, path, SPAN_MIN.into(), SPAN_MAX.into())
}

fn after(v: &Value, path: &str) -> Result<After, Error> {
    if v == "" { Ok(After::First) } else { block_id(Some(v), path).map(After::Block) }
}

/// A patch's or a bind's path: `seg(.seg){0,2}`, each segment a field or
/// an item's id. Every field of every kind is a valid item id
/// (`[a-z0-9][a-z0-9_-]{0,23}`), so one grammar reads both.
pub fn path_ok(p: &str) -> bool {
    p.split('.').count() <= 3 && p.split('.').all(|s| ItemId::parse(s).is_some())
}

fn path_key(k: &str, path: &str) -> Result<String, Error> {
    if path_ok(k) {
        Ok(k.to_string())
    } else {
        Err(Error::new(key_at(path, k), "isn't a path: a field, then items by id and their fields (tiles.cost.value, progress.n)"))
    }
}

fn op(v: &Value, path: &str, offer: &Offer) -> Result<Op, Error> {
    let o = object(v, path, "{op, id, …}")?;
    let name = match o.get("op") {
        Some(Value::String(s)) => s.as_str(),
        Some(other) => return Err(Error::new(join(path, "op"), format!("{} is not an op (put, patch, move, remove)", json_quote(other)))),
        None => return Err(Error::new(join(path, "op"), "required: put, patch, move or remove")),
    };
    match name {
        "put" => put(o, path, offer),
        "patch" => patch(o, path),
        "move" => {
            super::known(o, &["op", "id", "after"], path, "move takes id and after")?;
            let id = block_id(o.get("id"), &join(path, "id"))?;
            let Some(a) = o.get("after") else {
                return Err(Error::new(join(path, "after"), "required: a block's id, or \"\" for first"));
            };
            Ok(Op::Move { id, after: after(a, &join(path, "after"))? })
        }
        "remove" => {
            super::known(o, &["op", "id", "ids"], path, "remove takes id or ids")?;
            match (o.get("id"), o.get("ids")) {
                (Some(_), Some(_)) => Err(Error::new(join(path, "ids"), "give id or ids, not both")),
                (Some(id), None) => Ok(Op::Remove { ids: vec![block_id(Some(id), &join(path, "id"))?] }),
                (None, Some(ids)) => {
                    Ok(Op::Remove { ids: crate::block::id_list(ids, &join(path, "ids"), block_id, "; remove the rest in another op")? })
                }
                (None, None) => Err(Error::new(join(path, "id"), "required: the block to remove")),
            }
        }
        other => Err(Error::new(join(path, "op"), format!("{} is not an op (put, patch, move, remove)", quote(other)))),
    }
}

fn binds(v: &Value, path: &str, nulls: bool) -> Result<BTreeMap<String, Option<Selector>>, Error> {
    let o = object(v, path, "{path: selector}")?;
    if o.len() > BINDS_BLOCK_MAX {
        return Err(Error::new(path, format!("at most {BINDS_BLOCK_MAX} paths a block (got {}); split the block", o.len())));
    }
    let mut out = BTreeMap::new();
    let mut keys: Vec<&String> = o.keys().collect();
    keys.sort();
    for k in keys {
        let p = path_key(k, path)?;
        let at = key_at(path, k);
        let sel = match &o[k] {
            Value::Null if nulls => None,
            Value::String(s) => Some(Selector::parse(s, &at)?),
            other => {
                let what = if nulls { "a selector, or null to unbind" } else { "a selector" };
                return Err(Error::new(at, format!("must be {what} (got {})", json_quote(other))));
            }
        };
        out.insert(p, sel);
    }
    Ok(out)
}

fn put(o: &Map<String, Value>, path: &str, offer: &Offer) -> Result<Op, Error> {
    super::known(
        o,
        &["op", "id", "kind", "title", "span", "after", "body", "bind"],
        path,
        "put takes id, kind, title, span, after, body and bind",
    )?;
    let id = block_id(o.get("id"), &join(path, "id"))?;
    let kp = join(path, "kind");
    let kind = match o.get("kind") {
        Some(v) => match v.as_str().and_then(Kind::parse) {
            Some(k) => k,
            None => return Err(Error::new(&kp, format!("{} is not a kind ({})", json_quote(v), Kind::ALL.join(", ")))),
        },
        None => return Err(Error::new(&kp, format!("required: {}", Kind::ALL.join(", ")))),
    };
    if !offer.kinds.contains(&kind) {
        let makes = super::listed(offer.kinds.iter().map(|k| k.as_str()));
        return Err(Error::new(kp, format!("this cards doesn't make \"{kind}\" yet (it makes: {makes})")));
    }
    let title = o.get("title").map(|v| string(v, &join(path, "title"), Lines::Single, 0, BLOCK_TITLE_MAX, "; shorten it")).transpose()?;
    let title = title.filter(|t| !t.is_empty());
    let span = match (o.get("span"), kind) {
        (Some(_), Kind::Chat) => return Err(Error::new(join(path, "span"), "a chat docks beside the grid; leave span out")),
        (Some(v), _) => Some(span(v, &join(path, "span"))?),
        (None, Kind::Chat) => None,
        (None, _) => Some(u32::from(SPAN_MAX)),
    };
    let after = o.get("after").map(|v| after(v, &join(path, "after"))).transpose()?;
    let bind: BTreeMap<String, Selector> = match o.get("bind") {
        Some(v) => binds(v, &join(path, "bind"), false)?.into_iter().map(|(k, s)| (k, s.expect("no null in a put's bind"))).collect(),
        None => BTreeMap::new(),
    };
    let Some(bv) = o.get("body") else {
        return Err(Error::new(join(path, "body"), "required: the block's body"));
    };
    let body = Body::parse(kind, bv, &join(path, "body"), Bound { map: &bind, at: path })?;
    check_binds(&body, &bind, &join(path, "bind"))?;
    Ok(Op::Put { id, kind, title, span, after, body, bind })
}

/// Every bound path is one the body's kind binds, with its item there.
pub(crate) fn check_binds(body: &Body, bind: &BTreeMap<String, Selector>, path: &str) -> Result<(), Error> {
    let kind = body.kind();
    for p in bind.keys() {
        if body.shape(p).is_none() {
            let at = key_at(path, p);
            let why = if super::model::binds_pattern(kind, p) {
                format!("{p} names no item of this {kind}; add it first, or bind an item it has")
            } else {
                format!("{} can't bind {p}; it binds {}", kind.a(), kind.binds())
            };
            return Err(Error::new(at, why));
        }
    }
    Ok(())
}

fn patch(o: &Map<String, Value>, path: &str) -> Result<Op, Error> {
    super::known(
        o,
        &["op", "id", "set", "append", "remove", "order", "bind", "title", "span"],
        path,
        "patch takes id, set, append, remove, order, bind, title and span",
    )?;
    let id = block_id(o.get("id"), &join(path, "id"))?;
    let mut p = Patch::default();
    if let Some(v) = o.get("set") {
        let sp = join(path, "set");
        for (k, v) in sorted(object(v, &sp, "{path: value}")?) {
            p.set.insert(path_key(k, &sp)?, Canon(v.clone()));
        }
    }
    if let Some(v) = o.get("append") {
        let ap = join(path, "append");
        for (k, v) in sorted(object(v, &ap, "{list: [items]}")?) {
            let key = path_key(k, &ap)?;
            if !v.is_array() {
                return Err(Error::new(key_at(&ap, k), "must be a list of what to add"));
            }
            p.append.insert(key, Canon(v.clone()));
        }
    }
    if let Some(v) = o.get("remove") {
        let rp = join(path, "remove");
        let Some(items) = v.as_array() else {
            return Err(Error::new(rp, format!("must be a list of 1 to {IDS_MAX} items (list.item)")));
        };
        if items.is_empty() || items.len() > IDS_MAX {
            return Err(Error::new(rp, format!("names 1 to {IDS_MAX} items (got {}); remove the rest in another patch", items.len())));
        }
        for (i, it) in items.iter().enumerate() {
            let ip = format!("{rp}[{i}]");
            let s = it.as_str().filter(|s| path_ok(s) && s.split('.').count() == 2);
            let Some(s) = s else {
                return Err(Error::new(ip, format!("{} isn't an item's path (list.item)", json_quote(it))));
            };
            if p.remove.iter().any(|r| r == s) {
                return Err(Error::new(ip, format!("{} is listed twice", quote(s))));
            }
            p.remove.push(s.to_string());
        }
    }
    if let Some(v) = o.get("order") {
        let op = join(path, "order");
        for (k, v) in sorted(object(v, &op, "{list: [ids]}")?) {
            let key = path_key(k, &op)?;
            let lp = key_at(&op, k);
            let ids = match v.as_array() {
                Some(a) => a,
                None => return Err(Error::new(lp, "must be a list of item ids")),
            };
            let mut out: Vec<ItemId> = Vec::new();
            for (i, id) in ids.iter().enumerate() {
                let ip = format!("{lp}[{i}]");
                let Some(id) = id.as_str().and_then(ItemId::parse) else {
                    return Err(Error::new(ip, format!("{} isn't an item id", json_quote(id))));
                };
                if out.contains(&id) {
                    return Err(Error::new(ip, format!("\"{id}\" is listed twice")));
                }
                out.push(id);
            }
            p.order.insert(key, out);
        }
    }
    if let Some(v) = o.get("bind") {
        p.bind = binds(v, &join(path, "bind"), true)?;
    }
    if let Some(v) = o.get("title") {
        p.title = Some(string(v, &join(path, "title"), Lines::Single, 0, BLOCK_TITLE_MAX, "; shorten it")?);
    }
    if let Some(v) = o.get("span") {
        p.span = Some(span(v, &join(path, "span"))?);
    }
    if p == Patch::default() {
        return Err(Error::new(path, "changes nothing; give set, append, remove, order, bind, title or span"));
    }
    // The overlap rule.
    for (k, s) in &p.bind {
        if s.is_some() && p.set.contains_key(k) {
            return Err(Error::new(
                key_at(&join(path, "set"), k),
                format!("{k} is bound in this patch; drop the typed value (a bound value shows — until it is read)"),
            ));
        }
    }
    for r in &p.remove {
        let inside = |k: &String| k == r || k.starts_with(&format!("{r}."));
        if let Some(k) = p.set.keys().chain(p.append.keys()).find(|k| inside(k)) {
            return Err(Error::new(join(path, "remove"), format!("{r} is removed, and this patch also changes {k}; do one")));
        }
    }
    Ok(Op::Patch { id, patch: p })
}

fn sorted(o: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut v: Vec<(&String, &Value)> = o.iter().collect();
    v.sort_by(|a, b| a.0.cmp(b.0));
    v
}

// ── The result's first line (§5.3) ───────────────────────────────────────

/// What a change's line says between its revision and its version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    Applied,
    NoChange,
    AlreadyApplied,
}

/// A success result's first line, at most [`super::RESULT_MAX_BYTES`]:
///
/// ```text
/// ok pr-150 r15 base=5b1e0c9a77d24f08a3c61e2d.15 (pages/1 #3f9a1c2e4b5d6f70)
/// ok pr-150 r14 no change base=5b1e0c9a77d24f08a3c61e2d.14 (pages/1 #…)
/// ok pr-150 r15 already applied base=5b1e0c9a77d24f08a3c61e2d.15 (pages/1 #…)
/// ok pr-150 deleted (pages/1 #…)
/// ok 3 pages (pages/1 #…)
/// ```
///
/// The desk opens a chip's page by the incarnation in `base=`, never by
/// its name (§7.1). Any other line is a plain row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Envelope {
    Page { page: PageId, note: Note, ver: Ver, catalog: u32, digest: Digest },
    Deleted { page: PageId, catalog: u32, digest: Digest },
    Listed { n: u32, catalog: u32, digest: Digest },
}

impl std::fmt::Display for Envelope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Envelope::Page { page, note, ver, catalog, digest } => {
                let note = match note {
                    Note::Applied => "",
                    Note::NoChange => " no change",
                    Note::AlreadyApplied => " already applied",
                };
                write!(f, "ok {page} r{}{note} base={ver} (pages/{catalog} #{digest})", ver.rev)
            }
            Envelope::Deleted { page, catalog, digest } => write!(f, "ok {page} deleted (pages/{catalog} #{digest})"),
            Envelope::Listed { n, catalog, digest } => {
                let s = if *n == 1 { "" } else { "s" };
                write!(f, "ok {n} page{s} (pages/{catalog} #{digest})")
            }
        }
    }
}

impl Envelope {
    /// The envelope on a result's first line, if it is exactly one.
    pub fn parse(result: &str) -> Option<Self> {
        // At most 160 bytes by construction: the longest that parses (a
        // 32-character id, 9-digit rev and catalog, `already applied`) is
        // 138, and a test pins it.
        let line = result.split('\n').next().unwrap_or_default();
        let rest = line.strip_prefix("ok ")?;
        let (head, tail) = rest.split_once(" (pages/")?;
        let (catalog, tail) = decimal(tail)?;
        let (hex, tail) = tail.strip_prefix(" #")?.split_at_checked(16)?;
        let digest = Digest::parse(hex)?;
        if tail != ")" {
            return None;
        }
        // A list counts from 0: a folder with no pages.
        let count = match head.strip_prefix('0') {
            Some(rest) => Some((0, rest)),
            None => decimal(head),
        };
        if let Some((n, word)) = count.filter(|(_, w)| *w == " pages" || *w == " page")
            && (word == " page") == (n == 1)
        {
            return Some(Envelope::Listed { n, catalog, digest });
        }
        if let Some(name) = head.strip_suffix(" deleted") {
            return Some(Envelope::Deleted { page: PageId::parse(name)?, catalog, digest });
        }
        let (name, rest) = head.split_once(' ')?;
        let page = PageId::parse(name)?;
        let (rev, rest) = decimal(rest.strip_prefix('r')?)?;
        let (note, ver) = if let Some(v) = rest.strip_prefix(" base=") {
            (Note::Applied, v)
        } else if let Some(v) = rest.strip_prefix(" no change base=") {
            (Note::NoChange, v)
        } else {
            (Note::AlreadyApplied, rest.strip_prefix(" already applied base=")?)
        };
        let ver = Ver::parse(ver)?;
        (ver.rev == rev).then_some(Envelope::Page { page, note, ver, catalog, digest })
    }

    /// Whether this is the result of exactly `call`: this build's catalog
    /// and the digest of the call's own input, normalized (§7.1).
    pub fn binds(&self, call: &Call) -> bool {
        let (catalog, digest) = match self {
            Envelope::Page { catalog, digest, .. }
            | Envelope::Deleted { catalog, digest, .. }
            | Envelope::Listed { catalog, digest, .. } => (*catalog, *digest),
        };
        catalog == super::CATALOG && digest == call.digest()
    }
}

/// Parse an op body for tests of the bound rule: `Body::parse` with a bind.
#[doc(hidden)]
pub fn body_with(kind: Kind, body: &Value, bind: &BTreeMap<String, Selector>) -> Result<Body, Error> {
    Body::parse(kind, body, "body", Bound { map: bind, at: "op" })
}
