//! A value fitted to its path (§3.4): what a slot draws.
//!
//! - A string is sanitized and cut to the field's cap: a markdown's in bytes
//!   of UTF-8 (§2.3's 64 KiB drawn), every other in characters.
//! - **A path that shows the start** (a list's items, a table's rows) takes
//!   an array's first elements up to its drawn cap, and says `+N more`, with
//!   the true `N` where the length is known and `+ more` where it isn't. A
//!   cut array fits here: its start is whole. So does a prefix, as `+ more`.
//! - **A path that shows the end** (a chart's `x` and points, a log's
//!   lines, a tile's sparkline) keeps the newest up to its cap. A cut array
//!   or a prefix doesn't fit here: no value, `input exceeds limit`.
//! - A state goes through the kind's `states` map, and an unknown word is
//!   the kind's neutral one.
//! - An answer's `n of m` travels with what it fits.
//!
//! **Readings:** a number fitted to text is its canonical JSON, a boolean
//! `true` or `false`; null is no value at a scalar path (`—`), and a gap in
//! a series; a non-number in a series is a gap; a log line that isn't a
//! string is its compact JSON; a row's cell is a string or a number, and
//! any other value leaves the cell empty.

use std::collections::BTreeMap;

use super::eval::{Answer, Extent, Miss, Omitted};
use super::kind::{Elem, RowShape, Shape};
use super::tree::Tree;
use super::{FIT_ELEMENT_CHARGE, NODE_CHARGE};
use crate::block::Num;
use crate::sanitize::{Lines, cut_bytes, cut_chars, ui_sanitize};

/// What a start path says after its rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum More {
    None,
    /// `+N more`: the true count past what is shown.
    Known(usize),
    /// `+ more`: more may follow, and how many isn't known.
    Unknown,
}

/// A row's cell.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Text(String),
    Num(f64),
}

/// What a slot draws.
#[derive(Clone, Debug, PartialEq)]
pub enum Fitted {
    Text(String),
    Num(f64),
    /// A tile's value: a number (its `fmt` formats it) or text.
    Cell(Cell),
    /// A state word of the kind's.
    Word(&'static str),
    /// A start path's rows: each the cells its shape names, by field.
    Rows {
        rows: Vec<BTreeMap<String, Cell>>,
        more: More,
    },
    /// An end path's numbers, a gap as `None`.
    Numbers(Vec<Option<f64>>),
    /// An end path's labels or lines.
    Texts(Vec<String>),
}

impl Fitted {
    /// Its charge (§8.4): the bytes of the strings the fitter made, and
    /// [`FIT_ELEMENT_CHARGE`] an element.
    pub fn charge(&self) -> usize {
        let cell = |c: &Cell| match c {
            Cell::Text(s) => s.len(),
            Cell::Num(_) => 0,
        };
        NODE_CHARGE
            + match self {
                Fitted::Text(s) => s.len(),
                Fitted::Cell(c) => cell(c),
                Fitted::Num(_) | Fitted::Word(_) => 0,
                Fitted::Rows { rows, .. } => rows
                    .iter()
                    .map(|r| FIT_ELEMENT_CHARGE + r.iter().map(|(k, c)| k.len() + cell(c) + FIT_ELEMENT_CHARGE).sum::<usize>())
                    .sum(),
                Fitted::Numbers(xs) => xs.len() * FIT_ELEMENT_CHARGE,
                Fitted::Texts(xs) => xs.iter().map(|s| s.len() + FIT_ELEMENT_CHARGE).sum(),
            }
    }
}

/// Why a read value doesn't fit its path: the slot draws `—` and says so.
#[derive(Clone, Debug, PartialEq)]
pub enum NoFit {
    /// The selector gave no value.
    Miss(Miss),
    /// It gave a value this path can't draw: `not a number`, `not text`,
    /// `not a list`, `null`.
    Wrong(&'static str),
}

impl std::fmt::Display for NoFit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NoFit::Miss(m) => m.fmt(f),
            NoFit::Wrong(w) => f.write_str(w),
        }
    }
}

/// A fit that worked: what the slot draws, and its `n of m`. A last good
/// value is one of these, kept whole (§3.6): it says what it left out as
/// it did live.
pub type Good = (Fitted, Option<Omitted>);

/// What fitting gives: the drawn value and its `n of m`, or why not.
pub type Fit = Result<Good, NoFit>;

/// Fit an evaluator's answer to a path of shape `shape`.
pub fn fit(answer: &Answer, shape: &Shape) -> Fit {
    let got = match answer {
        Answer::Miss(m) => return Err(NoFit::Miss(m.clone())),
        Answer::Got(g) => g,
    };
    let f = match shape {
        Shape::Text { max, lines } => Fitted::Text(text(&got.value, *lines, *max).ok_or(NoFit::Wrong(wrong_text(&got.value)))?),
        Shape::Markdown { bytes } => {
            let t = scalar(&got.value).ok_or(NoFit::Wrong(wrong_text(&got.value)))?;
            Fitted::Text(cut_bytes(&ui_sanitize(&t, Lines::Multi), *bytes))
        }
        Shape::Value { max } => match &got.value {
            Tree::Num(x) => Fitted::Cell(Cell::Num(*x)),
            t => Fitted::Cell(Cell::Text(text(t, Lines::Single, *max).ok_or(NoFit::Wrong(wrong_text(t)))?)),
        },
        Shape::Number => match &got.value {
            Tree::Num(x) => Fitted::Num(*x),
            Tree::Null => return Err(NoFit::Wrong("null")),
            _ => return Err(NoFit::Wrong("not a number")),
        },
        Shape::State { words, neutral, map } => match &got.value {
            Tree::Str(s) => Fitted::Word(state(s, words, neutral, map)),
            Tree::Null => return Err(NoFit::Wrong("null")),
            _ => return Err(NoFit::Wrong("not a state's word")),
        },
        Shape::Start { cap, row } => {
            let Tree::Arr(a) = &got.value else {
                return Err(NoFit::Wrong("not a list"));
            };
            // A cut input shows the whole's first rows, or nothing: it
            // never draws fewer than the whole would (never with the
            // source's caps, where 5,000 are read and 200 shown).
            if let Extent::Cut { len } = got.extent
                && a.items.len() < (*cap).min(len)
            {
                return Err(NoFit::Miss(Miss::Exceeds { len, read: a.items.len() }));
            }
            let shown = a.items.len().min(*cap);
            let rows = a.items[..shown].iter().map(|r| fit_row(r, row)).collect();
            let more = match got.extent {
                Extent::Whole if a.items.len() > shown => More::Known(a.items.len() - shown),
                Extent::Whole => More::None,
                Extent::Cut { len } => More::Known(len - shown),
                Extent::Prefix { .. } => More::Unknown,
            };
            Fitted::Rows { rows, more }
        }
        Shape::End { cap, elem } => {
            let Tree::Arr(a) = &got.value else {
                return Err(NoFit::Wrong("not a list"));
            };
            match got.extent {
                Extent::Whole => {}
                Extent::Cut { len } => return Err(NoFit::Miss(Miss::Exceeds { len, read: a.items.len() })),
                Extent::Prefix { len, read } => return Err(NoFit::Miss(Miss::Exceeds { len, read })),
            }
            let tail = &a.items[a.items.len().saturating_sub(*cap)..];
            match elem {
                Elem::Number => Fitted::Numbers(tail.iter().map(|t| if let Tree::Num(x) = t { Some(*x) } else { None }).collect()),
                Elem::Label { max } => Fitted::Texts(tail.iter().map(|t| text(t, Lines::Single, *max).unwrap_or_default()).collect()),
                Elem::Line { max } => Fitted::Texts(
                    tail.iter()
                        .map(|t| match t {
                            Tree::Str(_) => text(t, Lines::Single, *max).unwrap_or_default(),
                            other => cut_chars(&ui_sanitize(&compact(other), Lines::Single), *max),
                        })
                        .collect(),
                ),
            }
        }
    };
    Ok((f, got.omitted))
}

fn wrong_text(t: &Tree) -> &'static str {
    match t {
        Tree::Null => "null",
        _ => "not text",
    }
}

/// A scalar as drawn text, sanitized and cut to `max` characters; `None`
/// for null and containers.
fn text(t: &Tree, lines: Lines, max: usize) -> Option<String> {
    scalar(t).map(|s| cut_chars(&ui_sanitize(&s, lines), max))
}

/// A scalar as text: a string, a number's canonical JSON, `true` or
/// `false`; `None` for null and containers.
fn scalar(t: &Tree) -> Option<String> {
    match t {
        Tree::Str(s) => Some(s.clone()),
        Tree::Num(x) => Some(num_text(*x)),
        Tree::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn num_text(x: f64) -> String {
    Num::parse(&serde_json::Value::from(x)).and_then(|n| serde_json::to_string(&n).ok()).unwrap_or_default()
}

/// A value as compact JSON, its numbers in canonical form (`2`, not `2.0`).
fn compact(t: &Tree) -> String {
    match t {
        Tree::Null => "null".into(),
        Tree::Bool(b) => b.to_string(),
        Tree::Num(x) => num_text(*x),
        Tree::Str(s) => serde_json::to_string(s).unwrap_or_default(),
        Tree::Arr(a) => format!("[{}]", a.items.iter().map(compact).collect::<Vec<_>>().join(",")),
        Tree::Obj(o) => {
            let kv: Vec<String> =
                o.iter().map(|(k, v)| format!("{}:{}", serde_json::to_string(k).unwrap_or_default(), compact(v))).collect();
            format!("{{{}}}", kv.join(","))
        }
    }
}

fn state(s: &str, words: &[&'static str], neutral: &'static str, map: &BTreeMap<String, String>) -> &'static str {
    let s = map.get(s).map_or(s, String::as_str);
    words.iter().copied().find(|w| *w == s).unwrap_or(neutral)
}

/// One row: each field its key names, as a cell.
fn fit_row(t: &Tree, shape: &RowShape) -> BTreeMap<String, Cell> {
    let Tree::Obj(o) = t else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for (field, key, max) in &shape.fields {
        let cell = match o.get(key) {
            Some(Tree::Num(x)) => Cell::Num(*x),
            Some(v @ (Tree::Str(_) | Tree::Bool(_))) => Cell::Text(text(v, Lines::Single, *max).unwrap_or_default()),
            _ => continue,
        };
        out.insert(field.clone(), cell);
    }
    if let Some((key, words, neutral, map)) = &shape.state
        && let Some(Tree::Str(s)) = o.get(key)
    {
        out.insert("state".into(), Cell::Text(state(s, words, neutral, map).into()));
    }
    out
}
