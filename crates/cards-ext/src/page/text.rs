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
//!   `after` is the number of lines already given; a line too long for a
//!   part alone continues in the next at a character's boundary, and its
//!   `after` is `<lines>:<bytes>`, the bytes of the next line already given.
//!   Each part is measured as it is sent, escaped. Any other long block
//!   comes by item, after the last item's id;
//! - an oversized block read beside others is named like any block that
//!   doesn't fit, with the call that reads it alone (in parts); every id a
//!   read names is given or named, inside [`BLOCKS_MAX`];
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

/// `read: [ids]`: those blocks, at most [`BLOCKS_MAX`] in all; a block that
/// doesn't fit beside the others is named, with the call that reads it
/// alone, and one over the cap read alone comes in parts (Shady P2-7: no id
/// is dropped, and the names are inside the bound too).
pub fn blocks(page: &Page, ids: &[&Block]) -> Vec<String> {
    if let [b] = ids
        && compact(b).len() > BLOCKS_MAX
    {
        return part(page, b, None);
    }
    let shown: Vec<String> = ids.iter().map(|b| compact(b)).collect();
    let named: Vec<String> = ids
        .iter()
        .zip(&shown)
        .map(|(b, s)| {
            let kib = s.len().div_ceil(1024);
            format!("{} not shown ({kib} KiB): read {} alone", b.id, json!([b.id.as_str()]))
        })
        .collect();
    let mut out = Vec::new();
    let mut used = 0;
    for i in 0..ids.len() {
        // Room for this block, and a name for each after it.
        let later: usize = named[i + 1..].iter().map(|n| n.len() + 1).sum();
        if used + shown[i].len() + 1 + later <= BLOCKS_MAX + 1 {
            used += shown[i].len() + 1;
            out.push(shown[i].clone());
        } else {
            used += named[i].len() + 1;
            out.push(named[i].clone());
        }
    }
    out
}

/// A character's bytes in a JSON string, escaped as `serde_json` sends it.
fn escaped(c: char) -> usize {
    match c {
        '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
        c if (c as u32) < 0x20 => 6,
        c => c.len_utf8(),
    }
}

/// A markdown part's start: `<lines>`, or `<lines>:<bytes>` into the next
/// line, held to the text (a byte off a character's boundary goes back to
/// one).
fn cursor(after: Option<&str>, lines: &[&str]) -> (usize, usize) {
    let Some(a) = after else { return (0, 0) };
    let (l, b) = a.split_once(':').unwrap_or((a, "0"));
    let line = l.parse::<usize>().unwrap_or(0).min(lines.len());
    let Some(text) = lines.get(line) else { return (line, 0) };
    let mut byte = b.parse::<usize>().unwrap_or(0).min(text.len().saturating_sub(1));
    while !text.is_char_boundary(byte) {
        byte -= 1;
    }
    (line, byte)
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
        let (from, from_byte) = cursor(after, &lines);
        let skeleton = {
            let mut s = v.clone();
            s["body"]["text"] = json!("");
            s.to_string().len()
        };
        // What the text may take, escaped, beside the block's other fields.
        let budget = room.saturating_sub(skeleton);
        let mut taken = String::new();
        let mut used = 0;
        let (mut line, mut byte) = (from, from_byte);
        while line < lines.len() {
            let rest = &lines[line][byte..];
            let need: usize = rest.chars().map(escaped).sum();
            if used + need <= budget {
                taken.push_str(rest);
                used += need;
                line += 1;
                byte = 0;
                continue;
            }
            if !taken.is_empty() {
                // By line where lines fit: this part ends at a line's end.
                break;
            }
            // A line too long for a part alone: as much as fits.
            let start = byte;
            for c in rest.chars() {
                if used + escaped(c) > budget {
                    break;
                }
                used += escaped(c);
                byte += c.len_utf8();
            }
            taken.push_str(&lines[line][start..byte]);
            break;
        }
        v["body"]["text"] = json!(taken);
        let n = lines.len();
        let label = match (from_byte, byte) {
            (0, 0) => format!("part: lines {}–{} of {n}", from + 1, line),
            (f, 0) => format!("part: lines {}–{} of {n}, line {} from byte {}", from + 1, line, from + 1, f + 1),
            (f, b) => format!("part: line {} of {n}, bytes {}–{} of {}", line + 1, f + 1, b, lines[line].len()),
        };
        let mut out = vec![v.to_string(), label];
        if line < n {
            out.push(next(b, if byte == 0 { line.to_string() } else { format!("{line}:{byte}") }));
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
    match (&e.state, &e.summary, e.inc) {
        (State::Live, Some(s), Some(inc)) => {
            let ver = cards_spec::page::ids::Ver { inc, rev: s.rev };
            format!("{} base={ver} · {}", e.id, cut(&s.title, 60))
        }
        (State::Unsupported(f), ..) => format!("{} made by a newer cards (format {f})", e.id),
        _ => match e.behind {
            // Damaged to this owner alone: nothing was set aside (§1.4).
            Some((was, mark)) => format!("{} replaced by an earlier revision (r{was}, after r{mark}); the user can delete it", e.id),
            None => format!("{} damaged (kept beside it; the user can delete it)", e.id),
        },
    }
}
