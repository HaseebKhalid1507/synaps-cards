//! A button's or a form's message (§7.3), built and parsed:
//!
//! ```text
//! [page pr-150 r14 acts.round] Ask shady for another round on the current head.
//! ```
//! ```text
//! [page b2-war-room r31 throttle.submit] Throttle to 3 workers.
//! {"fields":{"n":"3","why":"the db is hot"}}
//! ```
//!
//! - **Line 1:** the page, the revision the user was looking at, the block
//!   and the button (a form's is `submit`), then the text: at most
//!   [`LINE_MAX`] characters, one line.
//! - **Line 2,** a form's only: its values as JSON, keys in byte order, at
//!   most [`VALUES_MAX_BYTES`].
//!
//! It is a user message with a typed message's authority and no more. Only
//! a genuine outer user message is one: the desk decides that, not this
//! parser, which only reads the text.
//!
//! **Readings:** a template's `{id}` is replaced by that field's value as
//! one line (a check's is `true` or `false`); line 2 is read for what it
//! says (another JSON spelling of the same values is the same message),
//! and a value is a string or a boolean; a button whose id is `submit` has
//! no line 2.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use super::PageId;
use super::kind::{FieldValue, placeholders};
use crate::block::{BlockId, ItemId, decimal};
use crate::sanitize::{Lines, char_len, ui_sanitize};

pub const LINE_MAX: usize = 600;
pub const VALUES_MAX_BYTES: usize = 4 * 1024;

/// What was pressed: a button, or a form's submit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pressed {
    Button(ItemId),
    Submit,
}

/// A press, as its message says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Press {
    pub page: PageId,
    pub rev: u32,
    pub block: BlockId,
    pub pressed: Pressed,
    pub text: String,
    /// A form's values (line 2).
    pub fields: Option<BTreeMap<String, FieldValue>>,
}

/// Why a message can't be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TooLong {
    Line(usize),
    Values(usize),
}

#[derive(Serialize)]
struct Line2<'a> {
    fields: &'a BTreeMap<String, FieldValue>,
}

impl Press {
    /// The message's text.
    pub fn build(&self) -> Result<String, TooLong> {
        let button = match &self.pressed {
            Pressed::Button(b) => b.as_str(),
            Pressed::Submit => "submit",
        };
        let text = ui_sanitize(&self.text, Lines::Single);
        let line = format!("[page {} r{} {}.{button}] {text}", self.page, self.rev, self.block);
        let n = char_len(&line);
        if n > LINE_MAX {
            return Err(TooLong::Line(n));
        }
        match &self.fields {
            None => Ok(line),
            Some(f) => {
                let json = serde_json::to_string(&Line2 { fields: f }).expect("values serialize");
                if json.len() > VALUES_MAX_BYTES {
                    return Err(TooLong::Values(json.len()));
                }
                Ok(format!("{line}\n{json}"))
            }
        }
    }

    /// The press a message is, if it is exactly one.
    pub fn parse(msg: &str) -> Option<Press> {
        let (line, rest) = match msg.split_once('\n') {
            Some((l, r)) => (l, Some(r)),
            None => (msg, None),
        };
        if char_len(line) > LINE_MAX || line.chars().any(char::is_control) {
            return None;
        }
        let r = line.strip_prefix("[page ")?;
        let (page, r) = r.split_once(' ')?;
        let page = PageId::parse(page)?;
        let (rev, r) = decimal(r.strip_prefix('r')?)?;
        let (target, text) = r.strip_prefix(' ')?.split_once("] ")?;
        let (block, button) = target.split_once('.')?;
        let block = BlockId::parse(block)?;
        let pressed = if button == "submit" && rest.is_some() { Pressed::Submit } else { Pressed::Button(ItemId::parse(button)?) };
        if text.trim().is_empty() || ui_sanitize(text, Lines::Single) != text {
            return None;
        }
        let fields = match rest {
            None => None,
            Some(r) => {
                if r.contains('\n') || r.len() > VALUES_MAX_BYTES {
                    return None;
                }
                Some(values(r)?)
            }
        };
        Some(Press { page, rev, block, pressed, text: text.to_string(), fields })
    }
}

fn values(r: &str) -> Option<BTreeMap<String, FieldValue>> {
    let v = crate::decode_json(r).ok()?;
    let o = v.as_object()?;
    if o.len() != 1 {
        return None;
    }
    let f = o.get("fields")?.as_object()?;
    let mut out = BTreeMap::new();
    for (k, x) in f {
        crate::doc::field_id(Some(&Value::String(k.clone())), "").ok()?;
        let x = match x {
            Value::String(s) if !s.chars().any(|c| c.is_control() && c != '\n' && c != '\t') => FieldValue::Text(s.clone()),
            Value::Bool(b) => FieldValue::Check(*b),
            _ => return None,
        };
        out.insert(k.clone(), x);
    }
    Some(out)
}

/// A form's `tell` with each `{id}` replaced by that field's value, as one
/// line, in one pass: a value is never read as a template. An `{id}` with
/// no value is left as written.
pub fn fill(template: &str, values: &BTreeMap<String, FieldValue>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let named = after.find('}').map(|j| &after[..j]).filter(|n| placeholders(&format!("{{{n}}}")) == [*n]);
        match named.and_then(|n| values.get(n).map(|v| (n, v))) {
            Some((n, v)) => {
                match v {
                    FieldValue::Text(t) => out.push_str(&ui_sanitize(t, Lines::Single)),
                    FieldValue::Check(b) => out.push_str(if *b { "true" } else { "false" }),
                }
                rest = &after[n.len() + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}
