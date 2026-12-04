//! The page record (`page.json`, §1.2, §1.5) and applying a change to it
//! (§5.2): every op checked against the page as it is, the whole call
//! applied or none of it.
//!
//! **What a page always holds** ([`Page::check`]), whoever wrote it:
//! - its `rev` from 1 to [`REV_MAX`](super::ids::REV_MAX), each block's from
//!   1 to the page's (a block moves only with its page);
//! - at most [`BLOCKS_MAX`] blocks, ids unique, at most one `chat`, and the
//!   chat binding exactly when there is one;
//! - at most [`SOURCES_MAX`] sources; every bound selector names one of them
//!   or `saved`; every `refresh` too;
//! - **no bound path holds a typed value** (§2.2), every bound path is one
//!   its kind binds, with its item there; at most [`BINDS_BLOCK_MAX`] a
//!   block and [`BINDS_PAGE_MAX`] a page;
//! - a `tell` (a button's, a form's) only with a chat on the page;
//! - its record is at most [`PAGE_MAX_BYTES`] compact, [`PAGE_MAX_NODES`]
//!   nodes and [`PAGE_MAX_DEPTH`] deep, so its [`charge`] is at most
//!   [`PAGE_CHARGE_MAX`] (§8.4).
//!
//! **Applying** ([`Page::apply`], [`Page::create`]): the title and sub, then
//! the sources, then each op in order. A patch applies in phases: `bind`
//! (binding a path drops what was typed there), `remove`, `append` (a list
//! that rolls keeps its newest), `set` (null removes), `order` (named ids
//! first, the rest after in their order, ids not there ignored), then
//! `title` and `span`; the body is then checked whole, against its bind.
//! A block's `rev` moves, and its `by` becomes the caller, when its title,
//! span, body or bind changed; the page's `rev` moves once a call, when
//! anything it says changed, and the call's receipt is kept (the last
//! [`RECEIPTS_MAX`]). A call that changes nothing moves nothing.
//!
//! **Readings:** a block's `title` is optional; putting a chat block from a
//! conversation that isn't the binding's makes a new binding (a re-point,
//! §1.1); removing the chat block drops the binding; a patch's refusal names
//! the block's body as it would be after the patch (`ops[1].body…`).

use std::collections::BTreeMap;

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use serde_json::Value;

use super::call::{After, Canon, Change, Op, Patch, check_binds};
use super::ids::{BindId, Conv, Inc};
use super::kind::{Body, Bound, Do, Kind, Submit};
use super::select::{SAVED, Selector};
use super::source::Source;
use super::*;
use crate::block::{BlockId, join};
use crate::digest::Digest;

/// Who a page belongs to (§1.2): the conversation that made it, its
/// canonical folder, and that folder as the host wrote it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Owner {
    pub conv: Conv,
    pub cwd: String,
    pub cwd_given: String,
}

/// Who last changed the page: a conversation, or the user (a restore).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    Conv(Conv),
    User,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Writer {
    pub who: Who,
    pub at_ms: u64,
}

impl Serialize for Writer {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(2))?;
        match &self.who {
            Who::Conv(c) => m.serialize_entry("conv", c)?,
            Who::User => m.serialize_entry("user", &true)?,
        }
        m.serialize_entry("at_ms", &self.at_ms)?;
        m.end()
    }
}

/// The page's chat binding (§4.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChatBinding {
    pub bind: BindId,
    pub conv: Conv,
    pub cwd_given: String,
    /// The conversations it followed here, oldest first.
    pub was: Vec<Conv>,
    pub at_ms: u64,
}

/// **Reading:** a binding remembers at most this many conversations it
/// followed.
pub const WAS_MAX: usize = 16;

/// What a receipt says was done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Did {
    Change,
    Delete,
}

impl Serialize for Did {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(match self {
            Did::Change => "change",
            Did::Delete => "delete",
        })
    }
}

/// An applied call's receipt (§5.4): its digest and conversation, the
/// revision it changed, the revision it made, and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Receipt {
    pub digest: Digest,
    pub conv: Conv,
    pub base: u32,
    pub rev: u32,
    pub did: Did,
    pub at_ms: u64,
}

/// A source on a page, and who last changed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sourced {
    pub source: Source,
    pub by: Conv,
}

impl Serialize for Sourced {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        // The source's own keys, then `by`.
        let mut m = s.serialize_map(None)?;
        self.source.entries(&mut m)?;
        m.serialize_entry("by", &self.by)?;
        m.end()
    }
}

/// A block on a page (§2.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub id: BlockId,
    pub kind: Kind,
    pub title: Option<String>,
    pub span: Option<u32>,
    pub rev: u32,
    pub by: Conv,
    pub body: Body,
    pub bind: BTreeMap<String, Selector>,
}

impl Serialize for Block {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("id", &self.id)?;
        m.serialize_entry("kind", &self.kind)?;
        if let Some(t) = &self.title {
            m.serialize_entry("title", t)?;
        }
        if let Some(n) = self.span {
            m.serialize_entry("span", &n)?;
        }
        m.serialize_entry("rev", &self.rev)?;
        m.serialize_entry("by", &self.by)?;
        m.serialize_entry("body", &self.body)?;
        if !self.bind.is_empty() {
            m.serialize_entry("bind", &self.bind)?;
        }
        m.end()
    }
}

impl Block {
    /// What it says: everything but `rev` and `by`.
    fn says(&self) -> (Kind, &Option<String>, Option<u32>, &Body, &BTreeMap<String, Selector>) {
        (self.kind, &self.title, self.span, &self.body, &self.bind)
    }

    /// Whether any of its buttons or its form tells the chat.
    pub fn tells(&self) -> bool {
        match &self.body {
            Body::Actions(a) => a.buttons.iter().any(|b| matches!(b.act, Do::Tell(_))),
            Body::Form(f) => matches!(f.submit, Submit::Tell { .. }),
            _ => false,
        }
    }

    /// The sources its buttons refresh by name.
    pub fn refreshes(&self) -> Vec<&str> {
        match &self.body {
            Body::Actions(a) => a
                .buttons
                .iter()
                .filter_map(|b| if let Do::Refresh(Some(n)) = &b.act { Some(n) } else { None })
                .flatten()
                .map(String::as_str)
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// A page record (`page.json`, format 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub id: PageId,
    pub inc: Inc,
    pub title: String,
    pub sub: Option<String>,
    pub rev: u32,
    pub updated_ms: u64,
    pub owner: Owner,
    pub writer: Writer,
    pub chat: Option<ChatBinding>,
    pub receipts: Vec<Receipt>,
    pub sources: BTreeMap<String, Sourced>,
    pub blocks: Vec<Block>,
}

impl Serialize for Page {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("format", &FORMAT)?;
        m.serialize_entry("catalog", "pages/1")?;
        m.serialize_entry("id", &self.id)?;
        m.serialize_entry("inc", &self.inc)?;
        m.serialize_entry("title", &self.title)?;
        if let Some(t) = &self.sub {
            m.serialize_entry("sub", t)?;
        }
        m.serialize_entry("rev", &self.rev)?;
        m.serialize_entry("updated_ms", &self.updated_ms)?;
        m.serialize_entry("owner", &self.owner)?;
        m.serialize_entry("writer", &self.writer)?;
        if let Some(c) = &self.chat {
            m.serialize_entry("chat", c)?;
        }
        m.serialize_entry("receipts", &self.receipts)?;
        m.serialize_entry("sources", &self.sources)?;
        m.serialize_entry("blocks", &self.blocks)?;
        m.end()
    }
}

/// The caller of a change: its conversation and the folder as the host
/// wrote it, the time, and random bytes for a chat binding it may make.
#[derive(Clone, Debug)]
pub struct Actor {
    pub conv: Conv,
    pub cwd_given: String,
    pub at_ms: u64,
    pub random: [u8; 8],
}

/// A change applied: the page it makes, and whether anything changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub page: Page,
    pub changed: bool,
}

impl Page {
    /// The record's bytes: compact, in normal form.
    pub fn to_vec(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("a page serializes")
    }

    pub fn to_value(&self) -> Value {
        serde_json::from_slice(&self.to_vec()).expect("a page reads back")
    }

    /// Its version (§1.1).
    pub fn ver(&self) -> Ver {
        Ver { inc: self.inc, rev: self.rev }
    }

    /// Its folder's texts, for `where:k=.` and the desk's match (§1.9).
    pub fn folder_texts(&self) -> Vec<String> {
        let mut out = vec![self.owner.cwd.clone(), self.owner.cwd_given.clone()];
        if let Some(c) = &self.chat {
            out.push(c.cwd_given.clone());
        }
        out.sort();
        out.dedup();
        out
    }

    /// Make a page from a call with no `base` (§5.2): rev 1.
    pub fn create(id: PageId, inc: Inc, owner: Owner, change: &Change, digest: Digest, actor: &Actor) -> Result<Page, Error> {
        let _ = digest;
        let empty = Page {
            id,
            inc,
            title: String::new(),
            sub: None,
            rev: 0,
            updated_ms: actor.at_ms,
            owner,
            writer: Writer { who: Who::Conv(actor.conv.clone()), at_ms: actor.at_ms },
            chat: None,
            receipts: Vec::new(),
            sources: BTreeMap::new(),
            blocks: Vec::new(),
        };
        let mut page = empty.edit(change, actor)?;
        page.rev = 1;
        Ok(page)
    }

    /// Apply a change to this page (§5.2). The caller has held its `base`
    /// against the page (§5.4). `digest` is the call's, for its receipt.
    pub fn apply(&self, change: &Change, digest: Digest, actor: &Actor) -> Result<Applied, Error> {
        let mut page = self.edit(change, actor)?;
        if self.rev >= super::ids::REV_MAX && page.says() != self.says() {
            return Err(Error::new("base", format!("{} is at r{}, the last a version can name: make a new page", self.id, self.rev)));
        }
        if page.says() == self.says() {
            return Ok(Applied { page: self.clone(), changed: false });
        }
        page.rev = self.rev + 1;
        page.updated_ms = actor.at_ms;
        page.writer = Writer { who: Who::Conv(actor.conv.clone()), at_ms: actor.at_ms };
        page.receipts.push(Receipt {
            digest,
            conv: actor.conv.clone(),
            base: self.rev,
            rev: page.rev,
            did: Did::Change,
            at_ms: actor.at_ms,
        });
        // One receipt a call: past the last 8, the oldest goes.
        if page.receipts.len() > RECEIPTS_MAX {
            page.receipts.remove(0);
        }
        page.check()?;
        Ok(Applied { page, changed: true })
    }

    /// What the page says: what a change compares.
    #[allow(clippy::type_complexity)]
    fn says(
        &self,
    ) -> (
        Option<(&BindId, &Conv)>,
        &String,
        &Option<String>,
        Vec<(&String, &Source)>,
        Vec<(&BlockId, (Kind, &Option<String>, Option<u32>, &Body, &BTreeMap<String, Selector>))>,
    ) {
        (
            self.chat.as_ref().map(|c| (&c.bind, &c.conv)),
            &self.title,
            &self.sub,
            self.sources.iter().map(|(k, s)| (k, &s.source)).collect(),
            self.blocks.iter().map(|b| (&b.id, b.says())).collect(),
        )
    }

    fn edit(&self, change: &Change, actor: &Actor) -> Result<Page, Error> {
        let mut p = self.clone();
        if let Some(t) = &change.title {
            p.title = t.clone();
        }
        if let Some(s) = &change.sub {
            p.sub = Some(s.clone()).filter(|s| !s.is_empty());
        }
        for (name, s) in &change.sources {
            match s {
                None => {
                    p.sources.remove(name);
                }
                Some(s) => {
                    if p.sources.get(name).map(|x| &x.source) != Some(s) {
                        p.sources.insert(name.clone(), Sourced { source: s.clone(), by: actor.conv.clone() });
                    }
                }
            }
        }
        if p.sources.len() > SOURCES_MAX {
            return Err(Error::new(
                "sources",
                format!("at most {SOURCES_MAX} a page (it would have {}); remove one with null", p.sources.len()),
            ));
        }
        let mut touched: BTreeMap<BlockId, usize> = BTreeMap::new();
        let mut chat_gone: Option<usize> = None;
        for (i, op) in change.ops.iter().enumerate() {
            let at = format!("ops[{i}]");
            match op {
                Op::Put { id, kind, title, span, after, body, bind } => {
                    p.sources_named(bind, &join(&at, "bind"))?;
                    let pos = p.blocks.iter().position(|b| &b.id == id);
                    if *kind == Kind::Chat
                        && let Some(c) = p.blocks.iter().find(|b| b.kind == Kind::Chat && &b.id != id)
                    {
                        return Err(Error::new(
                            &at,
                            format!("a page has one chat, and this one has \"{}\"; put that id to replace it", c.id),
                        ));
                    }
                    let block = Block {
                        id: id.clone(),
                        kind: *kind,
                        title: title.clone(),
                        span: *span,
                        rev: 1,
                        by: actor.conv.clone(),
                        body: body.clone(),
                        bind: bind.clone(),
                    };
                    if let Some(j) = pos
                        && p.blocks[j].kind == Kind::Chat
                        && *kind != Kind::Chat
                    {
                        p.chat = None;
                        chat_gone = Some(i);
                    }
                    match pos {
                        // A replaced block keeps its place; its rev and by
                        // are settled after the ops.
                        Some(j) => p.blocks[j] = block,
                        None => {
                            if p.blocks.len() >= BLOCKS_MAX {
                                return Err(Error::new(&at, format!("{BLOCKS_MAX} blocks already; remove one first")));
                            }
                            let j = p.place(after.as_ref(), &join(&at, "after"))?;
                            p.blocks.insert(j, block);
                        }
                    }
                    if *kind == Kind::Chat {
                        p.dock(actor);
                    }
                    touched.insert(id.clone(), i);
                }
                Op::Patch { id, patch } => {
                    let j = p.find(id, &at)?;
                    let b = p.blocks[j].clone();
                    let (body, bind) = patch_block(&b, patch, &at)?;
                    p.sources_named(&bind, &join(&at, "bind"))?;
                    let title = match &patch.title {
                        Some(t) => Some(t.clone()).filter(|t| !t.is_empty()),
                        None => b.title.clone(),
                    };
                    let span = match patch.span {
                        Some(_) if b.kind == Kind::Chat => {
                            return Err(Error::new(join(&at, "span"), "a chat docks beside the grid; leave span out"));
                        }
                        Some(n) => Some(n),
                        None => b.span,
                    };
                    p.blocks[j] = Block { title, span, body, bind, ..b };
                    touched.insert(id.clone(), i);
                }
                Op::Move { id, after } => {
                    let j = p.find(id, &at)?;
                    let b = p.blocks.remove(j);
                    if matches!(after, After::Block(a) if a == id) {
                        return Err(Error::new(join(&at, "after"), "a block can't go after itself"));
                    }
                    let k = p.place(Some(after), &join(&at, "after"))?;
                    p.blocks.insert(k, b);
                }
                Op::Remove { ids } => {
                    for id in ids {
                        let j = p.find(id, &at)?;
                        if p.blocks[j].kind == Kind::Chat {
                            chat_gone = Some(i);
                            p.chat = None;
                        }
                        p.blocks.remove(j);
                        touched.remove(id);
                    }
                }
            }
        }
        p.settle(self, actor);
        p.check_with(&touched, chat_gone)?;
        Ok(p)
    }

    /// Each block's `rev` and `by`, against the page as it was before the
    /// call: a block the call changed moves once, whatever the number of
    /// its ops, and is the caller's; one it left as it was keeps both.
    fn settle(&mut self, before: &Page, actor: &Actor) {
        for b in &mut self.blocks {
            match before.blocks.iter().find(|o| o.id == b.id) {
                Some(o) if o.says() == b.says() => {
                    b.rev = o.rev;
                    b.by = o.by.clone();
                }
                Some(o) => {
                    // Saturating: a block past its page (a page built
                    // wrong) is refused by the check after, never wrapped.
                    b.rev = o.rev.saturating_add(1);
                    b.by = actor.conv.clone();
                }
                None => {
                    b.rev = 1;
                    b.by = actor.conv.clone();
                }
            }
        }
    }

    /// Make or keep the chat binding: a conversation docks itself (§4.2).
    fn dock(&mut self, actor: &Actor) {
        if self.chat.as_ref().is_some_and(|c| c.conv == actor.conv) {
            return;
        }
        self.chat = Some(ChatBinding {
            bind: BindId::mint(actor.random),
            conv: actor.conv.clone(),
            cwd_given: actor.cwd_given.clone(),
            was: Vec::new(),
            at_ms: actor.at_ms,
        });
    }

    fn find(&self, id: &BlockId, path: &str) -> Result<usize, Error> {
        self.blocks.iter().position(|b| &b.id == id).ok_or_else(|| {
            let ids = listed(self.blocks.iter().map(|b| b.id.as_str()));
            Error::new(path, format!("no block \"{id}\" on {} (it has: {ids})", self.id))
        })
    }

    /// Where a new block goes: last, first, or after a block.
    fn place(&self, after: Option<&After>, path: &str) -> Result<usize, Error> {
        match after {
            None => Ok(self.blocks.len()),
            Some(After::First) => Ok(0),
            Some(After::Block(a)) => self.find(a, path).map(|j| j + 1),
        }
    }

    /// Every selector names a source of the page, or `saved`.
    fn sources_named(&self, bind: &BTreeMap<String, Selector>, path: &str) -> Result<(), Error> {
        for (k, sel) in bind {
            if sel.source != SAVED && !self.sources.contains_key(&sel.source) {
                let names = listed(self.sources.keys().map(String::as_str));
                return Err(Error::new(key_at(path, k), format!("no source \"{}\" (sources: {names})", sel.source)));
            }
        }
        Ok(())
    }

    /// What a page always holds (see the module's docs).
    pub fn check(&self) -> Result<(), Error> {
        let rev = |r: u32| r == 0 || r > super::ids::REV_MAX;
        if rev(self.rev) {
            let max = super::ids::REV_MAX;
            return Err(Error::new("rev", format!("must be a whole number from 1 to {max} (got {})", self.rev)));
        }
        for b in &self.blocks {
            let p = join(&format!("blocks.{}", b.id), "rev");
            if b.rev == 0 {
                return Err(Error::new(p, format!("must be 1 to the page's r{}", self.rev)));
            }
            if b.rev > self.rev {
                return Err(Error::new(
                    p,
                    format!("r{} is past the page's r{}; a block's revision is at most its page's", b.rev, self.rev),
                ));
            }
        }
        self.check_with(&BTreeMap::new(), None)
    }

    fn check_with(&self, touched: &BTreeMap<BlockId, usize>, chat_gone: Option<usize>) -> Result<(), Error> {
        // A refusal names the op that last touched the block, or the one
        // that took what it needed, or the block.
        let at = |b: &Block| match (touched.get(&b.id), chat_gone) {
            (Some(i), _) => format!("ops[{i}]"),
            (None, Some(j)) => format!("ops[{j}]"),
            (None, None) => format!("blocks.{}", b.id),
        };
        if self.blocks.len() > BLOCKS_MAX {
            return Err(Error::new("blocks", format!("at most {BLOCKS_MAX} (got {})", self.blocks.len())));
        }
        if self.sources.len() > SOURCES_MAX {
            return Err(Error::new("sources", format!("at most {SOURCES_MAX} a page (got {}); remove one", self.sources.len())));
        }
        let mut seen = std::collections::BTreeSet::new();
        for b in &self.blocks {
            if !seen.insert(&b.id) {
                return Err(Error::new(format!("blocks.{}", b.id), "is used twice; block ids are unique on a page"));
            }
        }
        let chats = self.blocks.iter().filter(|b| b.kind == Kind::Chat).count();
        if chats > 1 {
            return Err(Error::new("blocks", "a page has one chat"));
        }
        if (chats == 1) != self.chat.is_some() {
            return Err(Error::new("chat", "the chat binding is there exactly when a chat block is"));
        }
        let mut binds = 0;
        for b in &self.blocks {
            if b.bind.len() > BINDS_BLOCK_MAX {
                return Err(Error::new(join(&at(b), "bind"), format!("at most {BINDS_BLOCK_MAX} paths a block (got {})", b.bind.len())));
            }
            binds += b.bind.len();
            if b.body.kind() != b.kind {
                return Err(Error::new(format!("blocks.{}", b.id), "its body isn't its kind's"));
            }
            for (p, sel) in &b.bind {
                if b.body.typed_at(p) {
                    return Err(Error::new(
                        at(b),
                        format!("{p} is bound to {}; drop the typed value (a bound value shows — until it is read)", sel.source),
                    ));
                }
                if sel.source != SAVED && !self.sources.contains_key(&sel.source) {
                    let names = listed(self.sources.keys().map(String::as_str));
                    // An op checks its own binds as it goes, so only the
                    // call's sources (or a record) get here: name them.
                    return Err(Error::new(
                        format!("sources.{}", sel.source),
                        format!(
                            "{}.{p} is bound to {}, which isn't a source (sources: {names}); rebind it or unbind it with null",
                            b.id, sel.source
                        ),
                    ));
                }
            }
            check_binds(&b.body, &b.bind, &join(&at(b), "bind"))?;
            if b.tells() && chats == 0 {
                return Err(Error::new(at(b), "add a chat block: a button tells the page's chat"));
            }
            for name in b.refreshes() {
                if !self.sources.contains_key(name) {
                    let names = listed(self.sources.keys().map(String::as_str));
                    return Err(Error::new(at(b), format!("{} refreshes no source \"{name}\" (sources: {names})", b.id)));
                }
            }
        }
        if binds > BINDS_PAGE_MAX {
            return Err(Error::new("blocks", format!("at most {BINDS_PAGE_MAX} bound paths a page (it would have {binds}); unbind some")));
        }
        page_caps(&self.to_value(), self.to_vec().len())
    }

    /// Read a page record (`page.json`, format 1) and check it.
    pub fn parse(v: &Value) -> Result<Page, Error> {
        super::record::page(v)
    }
}

/// A page record's caps (§1.8): its compact bytes, its nodes and its depth.
/// Inside them, its charge is at most [`PAGE_CHARGE_MAX`].
pub fn page_caps(v: &Value, bytes: usize) -> Result<(), Error> {
    if bytes > PAGE_MAX_BYTES {
        return Err(Error::new("page", format!("would be {bytes} bytes, over {PAGE_MAX_BYTES}; remove or shorten blocks")));
    }
    let nodes = nodes(v);
    if nodes > PAGE_MAX_NODES {
        return Err(Error::new("page", format!("would be {nodes} JSON values, over {PAGE_MAX_NODES}; remove or shorten lists")));
    }
    if crate::deeper_than(v, PAGE_MAX_DEPTH) {
        return Err(Error::new("page", format!("would nest deeper than {PAGE_MAX_DEPTH}")));
    }
    Ok(())
}

/// A JSON value's nodes: every object, array, string, number, boolean and
/// null.
pub fn nodes(v: &Value) -> usize {
    1 + match v {
        Value::Array(a) => a.iter().map(nodes).sum(),
        Value::Object(o) => o.values().map(nodes).sum(),
        _ => 0,
    }
}

/// The charge of a page record (§8.4).
pub fn charge(page: &Page) -> usize {
    tree::charge(&page.to_value())
}

/// Whether `p` is a path `kind` binds, whatever items its body has.
pub(crate) fn binds_pattern(kind: Kind, p: &str) -> bool {
    let segs: Vec<&str> = p.split('.').collect();
    matches!(
        (kind, segs.as_slice()),
        (Kind::Stats, ["tiles", _, "value" | "was" | "state" | "series"]) | (Kind::Chart, ["series", _, "points"] | ["marks", _, "y"])
    )
}

// ── A patch ───────────────────────────────────────────────────────────────

fn patch_block(b: &Block, patch: &Patch, at: &str) -> Result<(Body, BTreeMap<String, Selector>), Error> {
    let kind = b.kind;
    let mut v = serde_json::to_value(&b.body).expect("a body serializes");
    let mut bind = b.bind.clone();
    // 1. bind: binding a path drops what was typed there.
    for (p, sel) in &patch.bind {
        match sel {
            None => {
                bind.remove(p);
            }
            Some(sel) => {
                bind.insert(p.clone(), sel.clone());
                unset(&mut v, p);
            }
        }
    }
    if bind.len() > BINDS_BLOCK_MAX {
        return Err(Error::new(join(at, "bind"), format!("at most {BINDS_BLOCK_MAX} paths a block (it would have {})", bind.len())));
    }
    // 2. remove.
    for (i, r) in patch.remove.iter().enumerate() {
        let rp = format!("{at}.remove[{i}]");
        let (list, item) = r.split_once('.').expect("an item path has a dot");
        if !kind.item_lists().contains(&list) {
            return Err(Error::new(rp, format!("{} has no list of items called {list}", kind.a())));
        }
        let arr = v.get_mut(list).and_then(Value::as_array_mut);
        let Some(arr) = arr.filter(|a| a.iter().any(|e| id_of(e) == Some(item))) else {
            return Err(Error::new(rp, format!("no item \"{item}\" in {list}")));
        };
        arr.retain(|e| id_of(e) != Some(item));
        if let Some(p) = bind.keys().find(|p| p.starts_with(&format!("{r}."))) {
            return Err(Error::new(rp, format!("{p} is bound; unbind it with null to remove {r}")));
        }
    }
    // 3. append.
    for (p, Canon(items)) in &patch.append {
        let ap = key_at(&join(at, "append"), p);
        let segs: Vec<&str> = p.split('.').collect();
        let (last, parent) = segs.split_last().expect("a path has a segment");
        let Some(parent) = walk(&mut v, parent, true) else {
            return Err(Error::new(ap, format!("names nothing on this {kind}")));
        };
        let Some(obj) = parent.as_object_mut() else {
            return Err(Error::new(ap, format!("names nothing on this {kind}")));
        };
        let list = obj.entry(last.to_string()).or_insert_with(|| Value::Array(Vec::new()));
        let Some(arr) = list.as_array_mut() else {
            return Err(Error::new(ap, "isn't a list; set it instead"));
        };
        arr.extend(items.as_array().expect("an append is a list").iter().cloned());
        if let Some(cap) = kind.rolls(last) {
            let n = arr.len().saturating_sub(cap);
            arr.drain(..n);
        }
    }
    // 4. set: null removes.
    for (p, Canon(x)) in &patch.set {
        let sp = key_at(&join(at, "set"), p);
        let segs: Vec<&str> = p.split('.').collect();
        let (last, parent) = segs.split_last().expect("a path has a segment");
        let obj = walk(&mut v, parent, true).and_then(Value::as_object_mut);
        let Some(obj) = obj else {
            return Err(Error::new(sp, format!("names nothing on this {kind}")));
        };
        if x.is_null() {
            obj.remove(*last);
        } else {
            obj.insert(last.to_string(), x.clone());
        }
    }
    // 5. order.
    for (list, ids) in &patch.order {
        let op = key_at(&join(at, "order"), list);
        let segs: Vec<&str> = list.split('.').collect();
        let arr = walk(&mut v, &segs, false).and_then(Value::as_array_mut);
        let Some(arr) = arr else {
            return Err(Error::new(op, format!("names no list on this {kind}")));
        };
        let mut named: Vec<Value> = Vec::new();
        for id in ids {
            if let Some(k) = arr.iter().position(|e| id_of(e) == Some(id.as_str())) {
                named.push(arr.remove(k));
            }
        }
        named.append(arr);
        *arr = named;
    }
    let body = Body::parse(kind, &v, &join(at, "body"), Bound { map: &bind, at })?;
    check_binds(&body, &bind, &join(at, "bind"))?;
    Ok((body, bind))
}

fn id_of(v: &Value) -> Option<&str> {
    v.get("id").and_then(Value::as_str)
}

/// Walk a body by fields and item ids; `create` makes a missing field an
/// object (never an item).
fn walk<'v>(v: &'v mut Value, segs: &[&str], create: bool) -> Option<&'v mut Value> {
    let mut cur = v;
    for seg in segs {
        cur = match cur {
            Value::Object(o) => {
                if create && !o.contains_key(*seg) {
                    o.insert(seg.to_string(), Value::Object(Default::default()));
                }
                o.get_mut(*seg)?
            }
            Value::Array(a) => a.iter_mut().find(|e| id_of(e) == Some(seg))?,
            _ => return None,
        };
    }
    Some(cur)
}

/// Drop what is typed at `p`.
fn unset(v: &mut Value, p: &str) {
    let segs: Vec<&str> = p.split('.').collect();
    let (last, parent) = segs.split_last().expect("a path has a segment");
    if let Some(Value::Object(o)) = walk(v, parent, false) {
        o.remove(*last);
    }
}
