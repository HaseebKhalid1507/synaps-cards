//! The store's records, format 1 (§1.3, §1.4, §1.5, §1.10, §2.5): read,
//! checked and written in normal form. Records are the truth; the index is
//! a projection of them (R1b). No I/O here.
//!
//! - `store.json`: [`StoreRecord`];
//! - `<id>/ident.json`: [`Ident`], written once;
//! - `<id>/page.json`: [`Page`] ([`page`] reads it);
//! - `<id>/saved.json`: [`Saved`], the kept form values;
//! - `.gone/<inc>.json`: [`Gone`], a deletion record, or a replay marker.
//!
//! **A newer format** is unsupported, not damaged (§1.4): [`newer`] reads
//! its `format`, and its `id` and `inc`, which keep their meaning in every
//! later format. Nothing else of it is read.
//!
//! **Readings:** a folder (`cwd`, `cwd_given`) is 1 to [`CWD_MAX`] bytes
//! with no NUL, and `cwd` is absolute; the default profile's `store.json`
//! has `profile: null`; a lost create receipt is `{"lost":true}` and a
//! rebuilt identity record says `"recovered":true` (§1.4's table).

use super::{key_at, known};
use std::collections::BTreeMap;

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use super::ids::{BindId, Conv, Inc, REV_MAX, StoreId};
use super::kind::{Bound, Kind};
use super::model::{Block, ChatBinding, Did, Owner, Page, Receipt, Sourced, WAS_MAX, Who, Writer};
use super::select::Selector;
use super::source::{FROMS, Source};
use super::{BLOCK_TITLE_MAX, BLOCKS_MAX, FORMAT, PageId, RECEIPTS_MAX, SAVED_MAX_BYTES, SPAN_MAX, SPAN_MIN, SUB_MAX, TITLE_MAX, small};
use crate::Error;
use crate::block::{BlockId, block_id, join, object};
use crate::digest::Digest;
use crate::doc::{json_quote, string};
use crate::sanitize::Lines;

/// A folder's path, in bytes.
pub const CWD_MAX: usize = 4096;
/// Receipts in a deletion record: the page's 8 and the delete's own.
pub const GONE_RECEIPTS_MAX: usize = RECEIPTS_MAX + 1;
/// A replay marker beside its `cwd` (§1.10, Revision 3.2): its compact
/// bytes, less its `cwd` as JSON writes it. A conversation's id is never
/// escaped ([`Conv`]), so this holds for every marker that reads.
pub const MARKER_MAX_BESIDE_CWD: usize = 2048;

/// A record whose `format` is newer than this build's (§1.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Newer {
    pub format: u64,
    pub id: Option<PageId>,
    pub inc: Option<Inc>,
}

/// `Some` when `v` is an object whose `format` is an integer above 1.
pub fn newer(v: &Value) -> Option<Newer> {
    let format = v.get("format")?.as_u64().filter(|f| *f > u64::from(FORMAT))?;
    let id = v.get("id").and_then(Value::as_str).and_then(PageId::parse);
    let inc = v.get("inc").and_then(Value::as_str).and_then(Inc::parse);
    Some(Newer { format, id, inc })
}

// ── The fingerprint (§1.4) ────────────────────────────────────────────────

/// A page's fingerprint (§1.4): SHA-256 over its three records as they
/// were read, `ident.json`, `page.json` and `saved.json` in that order. For
/// each, one byte for whether it is there (0 or 1), and if it is, its
/// length (eight bytes, little-endian) and its bytes exactly as read. Equal
/// bytes are an equal read in every field there is, and in every field a
/// later format adds. The owner keeps it for a live page; it is never
/// served and never shown.
pub fn fingerprint(records: [Option<&[u8]>; 3]) -> [u8; 32] {
    use sha2::Digest as _;
    let mut h = sha2::Sha256::new();
    for r in records {
        match r {
            None => h.update([0]),
            Some(b) => {
                h.update([1]);
                h.update((b.len() as u64).to_le_bytes());
                h.update(b);
            }
        }
    }
    h.finalize().into()
}

// ── Shared readers ────────────────────────────────────────────────────────

fn format(o: &Map<String, Value>) -> Result<(), Error> {
    match o.get("format").and_then(Value::as_u64) {
        Some(1) => Ok(()),
        Some(n) => Err(Error::new("format", format!("{n} is a newer cards' format; this one reads 1"))),
        None => Err(Error::new("format", "required: 1")),
    }
}

fn u64_of(o: &Map<String, Value>, key: &str, path: &str) -> Result<u64, Error> {
    match o.get(key) {
        Some(v) => crate::block::whole(v, &join(path, key), 0, u64::MAX),
        None => Err(Error::new(join(path, key), "required")),
    }
}

fn u32_of(o: &Map<String, Value>, key: &str, path: &str, min: u32) -> Result<u32, Error> {
    match o.get(key) {
        Some(v) => small(v, &join(path, key), min, u32::MAX),
        None => Err(Error::new(join(path, key), "required")),
    }
}

/// A revision: 1 to the last a version can name ([`REV_MAX`]).
fn rev_of(o: &Map<String, Value>, key: &str, path: &str) -> Result<u32, Error> {
    match o.get(key) {
        Some(v) => small(v, &join(path, key), 1, REV_MAX),
        None => Err(Error::new(join(path, key), "required")),
    }
}

fn token<T>(o: &Map<String, Value>, key: &str, path: &str, parse: fn(&str) -> Option<T>, what: &str) -> Result<T, Error> {
    match o.get(key).and_then(Value::as_str).and_then(parse) {
        Some(t) => Ok(t),
        None => Err(Error::new(join(path, key), format!("must be {what}"))),
    }
}

fn conv(o: &Map<String, Value>, key: &str, path: &str) -> Result<Conv, Error> {
    token(o, key, path, Conv::parse, "a conversation's id")
}

fn folder(o: &Map<String, Value>, key: &str, path: &str, absolute: bool) -> Result<String, Error> {
    let p = join(path, key);
    let Some(s) = o.get(key).and_then(Value::as_str) else {
        return Err(Error::new(p, "required: a folder"));
    };
    if s.is_empty() || s.len() > CWD_MAX || s.contains('\0') || (absolute && !s.starts_with('/')) {
        let what = if absolute { "an absolute folder" } else { "a folder" };
        return Err(Error::new(p, format!("must be {what} of 1 to {CWD_MAX} bytes")));
    }
    Ok(s.to_string())
}

fn owner(v: Option<&Value>, path: &str) -> Result<Owner, Error> {
    let o = object(v.unwrap_or(&Value::Null), path, "{conv, cwd, cwd_given}")?;
    known(o, &["conv", "cwd", "cwd_given"], path, "an owner is conv, cwd and cwd_given")?;
    Ok(Owner { conv: conv(o, "conv", path)?, cwd: folder(o, "cwd", path, true)?, cwd_given: folder(o, "cwd_given", path, false)? })
}

fn digest(o: &Map<String, Value>, key: &str, path: &str) -> Result<Digest, Error> {
    token(o, key, path, Digest::parse, "16 hex digits")
}

fn receipt(v: &Value, path: &str) -> Result<Receipt, Error> {
    let o = object(v, path, "{digest, conv, base, rev, did, at_ms}")?;
    known(o, &["digest", "conv", "base", "rev", "did", "at_ms"], path, "a receipt is digest, conv, base, rev, did and at_ms")?;
    let did = match o.get("did").and_then(Value::as_str) {
        Some("change") => Did::Change,
        Some("delete") => Did::Delete,
        _ => return Err(Error::new(join(path, "did"), "must be change or delete")),
    };
    Ok(Receipt {
        digest: digest(o, "digest", path)?,
        conv: conv(o, "conv", path)?,
        base: rev_of(o, "base", path)?,
        rev: rev_of(o, "rev", path)?,
        did,
        at_ms: u64_of(o, "at_ms", path)?,
    })
}

fn receipts(v: Option<&Value>, path: &str, max: usize) -> Result<Vec<Receipt>, Error> {
    let Some(a) = v.and_then(Value::as_array) else {
        return Err(Error::new(path, "required: a list of receipts"));
    };
    if a.len() > max {
        return Err(Error::new(path, format!("at most {max} (got {})", a.len())));
    }
    a.iter().enumerate().map(|(i, r)| receipt(r, &format!("{path}[{i}]"))).collect()
}

// ── page.json ─────────────────────────────────────────────────────────────

/// Read a page record (format 1) and check it ([`Page::check`]).
pub fn page(v: &Value) -> Result<Page, Error> {
    let o = object(v, "page", "{format, catalog, id, inc, …}")?;
    known(
        o,
        &[
            "format",
            "catalog",
            "id",
            "inc",
            "title",
            "sub",
            "rev",
            "updated_ms",
            "owner",
            "writer",
            "chat",
            "receipts",
            "sources",
            "blocks",
        ],
        "page",
        "a page record is format, catalog, id, inc, title, sub, rev, updated_ms, owner, writer, chat, receipts, sources and blocks",
    )?;
    format(o)?;
    if o.get("catalog").and_then(Value::as_str) != Some("pages/1") {
        return Err(Error::new("catalog", "must be pages/1"));
    }
    let id = super::page_id(o.get("id"), "id")?;
    let inc = token(o, "inc", "", Inc::parse, "pg- and 24 hex digits")?;
    let title = match o.get("title") {
        Some(t) => string(t, "title", Lines::Single, 1, TITLE_MAX, "")?,
        None => return Err(Error::new("title", "required")),
    };
    let sub = o.get("sub").map(|v| string(v, "sub", Lines::Single, 0, SUB_MAX, "")).transpose()?.filter(|s| !s.is_empty());
    let writer = {
        let w = object(o.get("writer").unwrap_or(&Value::Null), "writer", "{conv or user, at_ms}")?;
        known(w, &["conv", "user", "at_ms"], "writer", "a writer is conv or user, and at_ms")?;
        let who = match (w.get("conv"), w.get("user")) {
            (Some(_), None) => Who::Conv(conv(w, "conv", "writer")?),
            (None, Some(Value::Bool(true))) => Who::User,
            _ => return Err(Error::new("writer", "names a conv, or user:true")),
        };
        Writer { who, at_ms: u64_of(w, "at_ms", "writer")? }
    };
    let chat = o.get("chat").map(|v| binding(v, "chat")).transpose()?;
    let mut sources = BTreeMap::new();
    if let Some(v) = o.get("sources") {
        let so = object(v, "sources", "{name: source}")?;
        for (k, sv) in so {
            let p = key_at("sources", k);
            let mut s = object(sv, &p, "{from, …, by}")?.clone();
            let Some(by) = s.remove("by") else {
                return Err(Error::new(join(&p, "by"), "required"));
            };
            let by = by.as_str().and_then(Conv::parse).ok_or_else(|| Error::new(join(&p, "by"), "must be a conversation's id"))?;
            if k == super::select::SAVED || !super::select::source_name(k) {
                return Err(Error::new(p, "a source's name must match ^[a-z][a-z0-9_]{0,15}$, and isn't saved"));
            }
            let source = Source::parse(k, &Value::Object(s), &p, &FROMS)?;
            sources.insert(k.clone(), Sourced { source, by });
        }
    }
    let Some(blocks) = o.get("blocks").and_then(Value::as_array) else {
        return Err(Error::new("blocks", "required: a list of blocks"));
    };
    if blocks.len() > BLOCKS_MAX {
        return Err(Error::new("blocks", format!("at most {BLOCKS_MAX} (got {})", blocks.len())));
    }
    let blocks = blocks.iter().enumerate().map(|(i, b)| block(b, &format!("blocks[{i}]"))).collect::<Result<Vec<_>, _>>()?;
    let page = Page {
        id,
        inc,
        title,
        sub,
        rev: rev_of(o, "rev", "")?,
        updated_ms: u64_of(o, "updated_ms", "")?,
        owner: owner(o.get("owner"), "owner")?,
        writer,
        chat,
        receipts: receipts(o.get("receipts"), "receipts", RECEIPTS_MAX)?,
        sources,
        blocks,
    };
    page.check()?;
    Ok(page)
}

fn binding(v: &Value, path: &str) -> Result<ChatBinding, Error> {
    let o = object(v, path, "{bind, conv, cwd_given, was, at_ms}")?;
    known(o, &["bind", "conv", "cwd_given", "was", "at_ms"], path, "a chat binding is bind, conv, cwd_given, was and at_ms")?;
    let was = match o.get("was").and_then(Value::as_array) {
        Some(a) if a.len() <= WAS_MAX => a
            .iter()
            .map(|c| c.as_str().and_then(Conv::parse).ok_or_else(|| Error::new(join(path, "was"), "lists conversations' ids")))
            .collect::<Result<_, _>>()?,
        _ => return Err(Error::new(join(path, "was"), format!("must be a list of at most {WAS_MAX} conversations"))),
    };
    Ok(ChatBinding {
        bind: token(o, "bind", path, BindId::parse, "cb- and 16 hex digits")?,
        conv: conv(o, "conv", path)?,
        cwd_given: folder(o, "cwd_given", path, false)?,
        was,
        at_ms: u64_of(o, "at_ms", path)?,
    })
}

fn block(v: &Value, path: &str) -> Result<Block, Error> {
    let o = object(v, path, "{id, kind, title?, span?, rev, by, body, bind?}")?;
    known(
        o,
        &["id", "kind", "title", "span", "rev", "by", "body", "bind"],
        path,
        "a block is id, kind, title, span, rev, by, body and bind",
    )?;
    let id: BlockId = block_id(o.get("id"), &join(path, "id"))?;
    let kind = match o.get("kind").and_then(Value::as_str).and_then(Kind::parse) {
        Some(k) => k,
        None => return Err(Error::new(join(path, "kind"), format!("must be a kind ({})", Kind::ALL.join(", ")))),
    };
    let title = o.get("title").map(|v| string(v, &join(path, "title"), Lines::Single, 1, BLOCK_TITLE_MAX, "")).transpose()?;
    let span = match (o.get("span"), kind) {
        (Some(_), Kind::Chat) => return Err(Error::new(join(path, "span"), "a chat has no span")),
        (Some(v), _) => Some(small(v, &join(path, "span"), SPAN_MIN.into(), SPAN_MAX.into())?),
        (None, Kind::Chat) => None,
        (None, _) => return Err(Error::new(join(path, "span"), "required")),
    };
    let mut bind = BTreeMap::new();
    if let Some(bv) = o.get("bind") {
        let bo = object(bv, &join(path, "bind"), "{path: selector}")?;
        for (k, s) in bo {
            let p = key_at(&join(path, "bind"), k);
            if !super::call::path_ok(k) {
                return Err(Error::new(p, "isn't a path"));
            }
            let Some(s) = s.as_str() else {
                return Err(Error::new(p, format!("must be a selector (got {})", json_quote(s))));
            };
            bind.insert(k.clone(), Selector::parse(s, &p)?);
        }
    }
    let Some(bv) = o.get("body") else {
        return Err(Error::new(join(path, "body"), "required"));
    };
    let body = super::kind::Body::parse(kind, bv, &join(path, "body"), Bound { map: &bind, at: path })?;
    Ok(Block { id, kind, title, span, rev: rev_of(o, "rev", path)?, by: conv(o, "by", path)?, body, bind })
}

// ── ident.json ────────────────────────────────────────────────────────────

/// A create's receipt (§5.4): kept in the identity record, where it never
/// rolls off; `Lost` once the record was rebuilt (§1.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Created {
    Kept { digest: Digest, conv: Conv, at_ms: u64 },
    Lost,
}

impl Serialize for Created {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        match self {
            Created::Kept { digest, conv, at_ms } => {
                m.serialize_entry("digest", digest)?;
                m.serialize_entry("conv", conv)?;
                m.serialize_entry("at_ms", at_ms)?;
            }
            Created::Lost => m.serialize_entry("lost", &true)?,
        }
        m.end()
    }
}

fn created(v: Option<&Value>, path: &str) -> Result<Created, Error> {
    let o = object(v.unwrap_or(&Value::Null), path, "{digest, conv, at_ms} or {lost:true}")?;
    if o.get("lost") == Some(&Value::Bool(true)) && o.len() == 1 {
        return Ok(Created::Lost);
    }
    known(o, &["digest", "conv", "at_ms"], path, "a create receipt is digest, conv and at_ms")?;
    Ok(Created::Kept { digest: digest(o, "digest", path)?, conv: conv(o, "conv", path)?, at_ms: u64_of(o, "at_ms", path)? })
}

/// Who a page is (`ident.json`, §1.3): written once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ident {
    pub id: PageId,
    pub inc: Inc,
    pub created_ms: u64,
    pub owner: Owner,
    pub created: Created,
    /// Rebuilt by the check with a new `inc`, both records lost (§1.4).
    pub recovered: bool,
}

impl Serialize for Ident {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("format", &FORMAT)?;
        m.serialize_entry("id", &self.id)?;
        m.serialize_entry("inc", &self.inc)?;
        m.serialize_entry("created_ms", &self.created_ms)?;
        m.serialize_entry("owner", &self.owner)?;
        m.serialize_entry("created", &self.created)?;
        if self.recovered {
            m.serialize_entry("recovered", &true)?;
        }
        m.end()
    }
}

impl Ident {
    pub fn parse(v: &Value) -> Result<Ident, Error> {
        let o = object(v, "ident", "{format, id, inc, created_ms, owner, created}")?;
        known(
            o,
            &["format", "id", "inc", "created_ms", "owner", "created", "recovered"],
            "ident",
            "an identity record is format, id, inc, created_ms, owner, created and recovered",
        )?;
        format(o)?;
        let recovered = match o.get("recovered") {
            None => false,
            Some(Value::Bool(true)) => true,
            Some(_) => return Err(Error::new("recovered", "is written only as true")),
        };
        Ok(Ident {
            id: super::page_id(o.get("id"), "id")?,
            inc: token(o, "inc", "", Inc::parse, "pg- and 24 hex digits")?,
            created_ms: u64_of(o, "created_ms", "")?,
            owner: owner(o.get("owner"), "owner")?,
            created: created(o.get("created"), "created")?,
            recovered,
        })
    }

    /// Whether `page` is this identity's: the same id, inc and owner (else
    /// the page is damaged, §1.4).
    pub fn holds(&self, page: &Page) -> bool {
        self.id == page.id && self.inc == page.inc && self.owner == page.owner
    }
}

// ── store.json ────────────────────────────────────────────────────────────

/// One store (`store.json`): written once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StoreRecord {
    pub format: u32,
    pub store: StoreId,
    /// `None` for the default profile.
    pub profile: Option<String>,
    pub created_ms: u64,
}

impl StoreRecord {
    pub fn parse(v: &Value) -> Result<StoreRecord, Error> {
        let o = object(v, "store", "{format, store, profile, created_ms}")?;
        known(o, &["format", "store", "profile", "created_ms"], "store", "a store record is format, store, profile and created_ms")?;
        format(o)?;
        let profile = match o.get("profile") {
            Some(Value::Null) => None,
            Some(Value::String(s)) if !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_graphic()) && !s.contains('/') => {
                Some(s.clone())
            }
            _ => return Err(Error::new("profile", "must be a profile's name, or null for the default")),
        };
        Ok(StoreRecord {
            format: FORMAT,
            store: token(o, "store", "", StoreId::parse, "st- and 32 hex digits")?,
            profile,
            created_ms: u64_of(o, "created_ms", "")?,
        })
    }
}

// ── saved.json ────────────────────────────────────────────────────────────

/// One form's kept values (§2.5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Kept {
    pub schema: Digest,
    pub n: u32,
    pub values: BTreeMap<String, Value>,
    pub at_ms: u64,
}

/// The kept-values record (`saved.json`): `sgen` counts every save on the
/// page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub inc: Inc,
    pub sgen: u64,
    pub forms: BTreeMap<String, Kept>,
}

impl Serialize for Saved {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("format", &FORMAT)?;
        m.serialize_entry("inc", &self.inc)?;
        m.serialize_entry("sgen", &self.sgen)?;
        m.serialize_entry("forms", &self.forms)?;
        m.end()
    }
}

impl Saved {
    pub fn parse(v: &Value) -> Result<Saved, Error> {
        let o = object(v, "saved", "{format, inc, sgen, forms}")?;
        known(o, &["format", "inc", "sgen", "forms"], "saved", "a saved record is format, inc, sgen and forms")?;
        format(o)?;
        let fo = object(o.get("forms").unwrap_or(&Value::Null), "forms", "{form: kept}")?;
        let mut forms = BTreeMap::new();
        for (k, v) in fo {
            let p = key_at("forms", k);
            block_id(Some(&Value::String(k.clone())), &p)?;
            let ko = object(v, &p, "{schema, n, values, at_ms}")?;
            known(ko, &["schema", "n", "values", "at_ms"], &p, "a kept form is schema, n, values and at_ms")?;
            let vo = object(ko.get("values").unwrap_or(&Value::Null), &join(&p, "values"), "{field: value}")?;
            let mut values = BTreeMap::new();
            for (f, x) in vo {
                let fp = key_at(&join(&p, "values"), f);
                crate::doc::field_id(Some(&Value::String(f.clone())), &fp)?;
                match x {
                    Value::String(s) if s.chars().count() <= crate::LONG_MAX => {}
                    Value::Bool(_) => {}
                    _ => return Err(Error::new(fp, "must be a field's text or true/false")),
                }
                values.insert(f.clone(), x.clone());
            }
            forms.insert(
                k.clone(),
                Kept { schema: digest(ko, "schema", &p)?, n: u32_of(ko, "n", &p, 1)?, values, at_ms: u64_of(ko, "at_ms", &p)? },
            );
        }
        let saved = Saved { inc: token(o, "inc", "", Inc::parse, "pg- and 24 hex digits")?, sgen: u64_of(o, "sgen", "")?, forms };
        let n = serde_json::to_vec(&saved.forms).map_or(usize::MAX, |b| b.len());
        if n > SAVED_MAX_BYTES {
            return Err(Error::new("forms", format!("over {SAVED_MAX_BYTES} bytes of kept values (got {n})")));
        }
        Ok(saved)
    }
}

// ── .gone/<inc>.json ──────────────────────────────────────────────────────

/// Who deleted a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Agent,
    User,
}

/// Where a deletion record is in its moves (§1.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoneState {
    Deleting,
    Gone,
    Restoring,
    Purging,
    /// A replay marker: the record less the page's content.
    Purged,
}

impl GoneState {
    pub const ALL: [&'static str; 5] = ["deleting", "gone", "restoring", "purging", "purged"];

    pub fn as_str(self) -> &'static str {
        Self::ALL[self as usize]
    }
}

/// The page's content in a deletion record: what a marker drops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoneContent {
    pub hold: bool,
    pub until_ms: u64,
    pub rev: u32,
    pub title: String,
}

/// A deletion record, one an incarnation; or a marker (`state:"purged"`),
/// which keeps `id`, `inc`, `cwd`, `by`, `at_ms`, `created` and `receipts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gone {
    pub id: PageId,
    pub inc: Inc,
    pub by: By,
    pub state: GoneState,
    pub at_ms: u64,
    pub cwd: String,
    pub created: Created,
    pub receipts: Vec<Receipt>,
    /// `None` exactly for a marker.
    pub content: Option<GoneContent>,
}

impl Serialize for Gone {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("format", &FORMAT)?;
        m.serialize_entry("id", &self.id)?;
        m.serialize_entry("inc", &self.inc)?;
        m.serialize_entry("by", if self.by == By::Agent { "agent" } else { "user" })?;
        if let Some(c) = &self.content {
            m.serialize_entry("hold", &c.hold)?;
        }
        m.serialize_entry("state", self.state.as_str())?;
        m.serialize_entry("at_ms", &self.at_ms)?;
        if let Some(c) = &self.content {
            m.serialize_entry("until_ms", &c.until_ms)?;
            m.serialize_entry("rev", &c.rev)?;
            m.serialize_entry("title", &c.title)?;
        }
        m.serialize_entry("cwd", &self.cwd)?;
        m.serialize_entry("created", &self.created)?;
        m.serialize_entry("receipts", &self.receipts)?;
        m.end()
    }
}

impl Gone {
    /// This record as a marker: its content taken out (§1.10). Never larger
    /// than the record.
    pub fn marker(&self) -> Gone {
        Gone { state: GoneState::Purged, content: None, ..self.clone() }
    }

    pub fn parse(v: &Value) -> Result<Gone, Error> {
        let o = object(v, "gone", "{format, id, inc, by, state, …}")?;
        known(
            o,
            &["format", "id", "inc", "by", "hold", "state", "at_ms", "until_ms", "rev", "title", "cwd", "created", "receipts"],
            "gone",
            "a deletion record is format, id, inc, by, hold, state, at_ms, until_ms, rev, title, cwd, created and receipts",
        )?;
        format(o)?;
        let by = match o.get("by").and_then(Value::as_str) {
            Some("agent") => By::Agent,
            Some("user") => By::User,
            _ => return Err(Error::new("by", "must be agent or user")),
        };
        let state = match o.get("state").and_then(Value::as_str).and_then(|s| GoneState::ALL.iter().position(|w| *w == s)) {
            Some(0) => GoneState::Deleting,
            Some(1) => GoneState::Gone,
            Some(2) => GoneState::Restoring,
            Some(3) => GoneState::Purging,
            Some(_) => GoneState::Purged,
            None => return Err(Error::new("state", format!("must be one of {}", GoneState::ALL.join(", ")))),
        };
        let content_keys = ["hold", "until_ms", "rev", "title"];
        let content = if state == GoneState::Purged {
            if let Some(k) = content_keys.iter().find(|k| o.contains_key(**k)) {
                return Err(Error::new(*k, "a marker keeps nothing of the page's content"));
            }
            None
        } else {
            let hold = match o.get("hold") {
                Some(Value::Bool(b)) => *b,
                _ => return Err(Error::new("hold", "required: true or false")),
            };
            let title = match o.get("title") {
                Some(t) => string(t, "title", Lines::Single, 1, TITLE_MAX, "")?,
                None => return Err(Error::new("title", "required")),
            };
            Some(GoneContent { hold, until_ms: u64_of(o, "until_ms", "")?, rev: rev_of(o, "rev", "")?, title })
        };
        Ok(Gone {
            id: super::page_id(o.get("id"), "id")?,
            inc: token(o, "inc", "", Inc::parse, "pg- and 24 hex digits")?,
            by,
            state,
            at_ms: u64_of(o, "at_ms", "")?,
            cwd: folder(o, "cwd", "", true)?,
            created: created(o.get("created"), "created")?,
            receipts: receipts(o.get("receipts"), "receipts", GONE_RECEIPTS_MAX)?,
            content,
        })
    }
}
