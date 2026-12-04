//! What `read` and `list` give (§5.3): bounded, and able to reach
//! everything. An outline in at most [`OUTLINE_MAX`]; blocks as stored, in
//! normal form, at most [`BLOCKS_MAX`] a call, a long one in parts, each
//! ending with the call for the next; [`LIST_PAGE`] pages a list call.
//!
//! **Readings:**
//! - an outline's block line is `<id> <kind>[ <n>] · r<rev>`: `n` is the
//!   number of items of a kind that has them, and `← <source>` follows each
//!   bound path's source;
//! - a markdown block over [`BLOCKS_MAX`] comes in parts by line, and its
//!   `after` is the number of lines already given; any other long block, by
//!   item, after the last item's id;
//! - a list line is `<id> base=<ver> · <title>`, or `<id> damaged …` and
//!   `<id> made by a newer cards (format <n>)`: those have no version.

use cards_spec::page::model::{Block, Page};
use cards_spec::page::record::Saved;
use serde_json::{Value, json};

use super::store::{Entry, State};

/// An outline's bytes after line 1.
pub const OUTLINE_MAX: usize = 2 * 1024;
/// Blocks a `read` gives in one call.
pub const BLOCKS_MAX: usize = 6 * 1024;
/// Pages a `list` call gives.
pub const LIST_PAGE: usize = 16;

/// Lines, kept inside `max` bytes; the last says what was left out.
struct Lines {
    lines: Vec<String>,
    used: usize,
    max: usize,
    left: usize,
}

impl Lines {
    fn new(max: usize) -> Self {
        Lines { lines: Vec::new(), used: 0, max, left: 0 }
    }

    /// Keep a line if it fits beside a closing `…and N more` line.
    fn push(&mut self, line: String) {
        let room_for_tail = 24;
        if self.left > 0 || self.used + line.len() + 1 + room_for_tail > self.max {
            self.left += 1;
            return;
        }
        self.used += line.len() + 1;
        self.lines.push(line);
    }

    fn done(mut self) -> Vec<String> {
        if self.left > 0 {
            self.lines.push(format!("…and {} more", self.left));
        }
        self.lines
    }
}

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// One block's line in an outline.
fn block_line(b: &Block) -> String {
    let body = serde_json::to_value(&b.body).unwrap_or(Value::Null);
    let n: usize = b.kind.item_lists().iter().filter_map(|l| body.get(l).and_then(Value::as_array)).map(Vec::len).sum();
    let mut line = format!("{} {}", b.id, b.kind.as_str());
    if !b.kind.item_lists().is_empty() {
        line.push_str(&format!(" {n}"));
    }
    if let Some(t) = &b.title {
        line.push_str(&format!(" \"{}\"", cut(t, 40)));
    }
    for (path, sel) in &b.bind {
        line.push_str(&format!(" · {path} ← {}", sel.source));
    }
    line.push_str(&format!(" · r{}", b.rev));
    line
}

/// `read: true`: line 1 is the caller's; then the outline.
pub fn outline(page: &Page, saved: Option<&Saved>, conv: &str) -> Vec<String> {
    let mut out = Lines::new(OUTLINE_MAX);
    let mut head = format!("\"{}\"", page.title);
    if let Some(s) = &page.sub {
        head.push_str(&format!(" · {s}"));
    }
    out.push(head);
    if page.blocks.is_empty() {
        out.push("no blocks".into());
    }
    for b in &page.blocks {
        out.push(block_line(b));
    }
    for (name, s) in &page.sources {
        let v = serde_json::to_value(&s.source).unwrap_or(Value::Null);
        let from = v.get("from").and_then(Value::as_str).unwrap_or("?");
        out.push(format!("source {name}: {from}"));
    }
    if let Some(c) = &page.chat {
        let who = if c.conv.as_str() == conv { "this conversation" } else { "another conversation" };
        out.push(format!("chat: {who}"));
    }
    if let Some(saved) = saved {
        for (form, kept) in &saved.forms {
            for (field, v) in &kept.values {
                out.push(format!("saved: {form}.{field}={}", cut(&v.to_string(), 60)));
            }
        }
    }
    out.done()
}

/// A block as stored, in normal form.
fn compact(b: &Block) -> String {
    serde_json::to_string(b).expect("a block serializes")
}

/// `read: [ids]`: those blocks, at most [`BLOCKS_MAX`]; a block that
/// doesn't fit beside the others is named, and one over the cap alone comes
/// in parts.
pub fn blocks(page: &Page, ids: &[&Block]) -> Vec<String> {
    let mut out = Vec::new();
    let mut used = 0;
    for (i, b) in ids.iter().enumerate() {
        let s = compact(b);
        if used + s.len() <= BLOCKS_MAX {
            used += s.len() + 1;
            out.push(s);
        } else if s.len() > BLOCKS_MAX && i == 0 {
            return part(page, b, None);
        } else {
            let kib = s.len().div_ceil(1024);
            let alone = json!([b.id.as_str()]).to_string();
            out.push(format!("{} not shown ({kib} KiB): read {alone} alone", b.id));
        }
    }
    out
}

/// One part of a long block: after `after` (an item's id, or for markdown
/// the lines given), as much as fits, then the call for the next.
pub fn part(page: &Page, b: &Block, after: Option<&str>) -> Vec<String> {
    let _ = page;
    let mut v = serde_json::to_value(b).expect("a block serializes");
    let room = BLOCKS_MAX - 160;
    let next = |b: &Block, after: String| format!("more: {}", json!({ "read": { "block": b.id.as_str(), "after": after } }));
    if let Some(text) = v.pointer("/body/text").and_then(Value::as_str).map(str::to_string)
        && b.kind.item_lists().is_empty()
    {
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        let from: usize = after.and_then(|a| a.parse().ok()).unwrap_or(0).min(lines.len());
        let skeleton = {
            let mut s = v.clone();
            s["body"]["text"] = json!("");
            s.to_string().len()
        };
        let mut taken = String::new();
        let mut to = from;
        while to < lines.len() {
            let more = serde_json::to_string(lines[to]).map_or(0, |s| s.len());
            if skeleton + serde_json::to_string(&taken).map_or(0, |s| s.len()) + more > room && to > from {
                break;
            }
            taken.push_str(lines[to]);
            to += 1;
        }
        v["body"]["text"] = json!(taken);
        let mut out = vec![v.to_string(), format!("part: lines {}–{} of {}", from + 1, to, lines.len())];
        if to < lines.len() {
            out.push(next(b, to.to_string()));
        }
        return out;
    }
    // By item: the first list with items, after the item named.
    let Some(list) = b.kind.item_lists().iter().find(|l| v.pointer(&format!("/body/{l}")).is_some()) else {
        return vec![v.to_string()];
    };
    let items = v["body"][list].as_array().cloned().unwrap_or_default();
    let from = match after {
        None => 0,
        Some(a) => items.iter().position(|i| i.get("id").and_then(Value::as_str) == Some(a)).map_or(items.len(), |p| p + 1),
    };
    let mut skeleton = v.clone();
    skeleton["body"][list] = json!([]);
    let mut used = skeleton.to_string().len();
    let mut to = from;
    while to < items.len() {
        let n = items[to].to_string().len() + 1;
        if used + n > room && to > from {
            break;
        }
        used += n;
        to += 1;
    }
    v["body"][list] = Value::Array(items[from..to].to_vec());
    let mut out = vec![v.to_string(), format!("part: {list} {}–{} of {}", from + 1, to, items.len())];
    if to < items.len()
        && let Some(id) = items[to - 1].get("id").and_then(Value::as_str)
    {
        out.push(next(b, id.to_string()));
    }
    out
}

/// One page's line in a list.
pub fn list_line(e: &Entry) -> String {
    match (&e.state, &e.summary) {
        (State::Live, Some(s)) => {
            let ver = cards_spec::page::ids::Ver { inc: e.inc, rev: s.rev };
            format!("{} base={ver} · {}", e.id, cut(&s.title, 60))
        }
        (State::Unsupported(f), _) => format!("{} made by a newer cards (format {f})", e.id),
        _ => format!("{} damaged (kept beside it; the user can delete it)", e.id),
    }
}
