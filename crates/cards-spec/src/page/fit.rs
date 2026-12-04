//! A value fitted to its path (§3.4): what a slot draws.
//!
//! - A string is sanitized and cut to the field's cap: a markdown's in bytes
//!   of UTF-8 (§2.3's 64 KiB drawn), every other in characters.
//! - **A path that shows the start** (a list's items, a table's rows) takes
//!   an array's first elements up to its drawn cap, and says `+N more`, with
//!   the true `N` where the length is known and `+ more` where it isn't. A
//!   cut array fits here: its start is whole. So does a prefix, as `+ more`.
//! - **A path that shows the end** (a chart's `x` and points, a log's
//!   lines, a tile's sparkline) keeps the newest up to its cap, and counts
//!   the earlier ones it leaves. A cut array or a prefix doesn't fit here:
//!   no value, `input exceeds limit`.
//! - **A page's fitted values are at most [`FITTED_MAX`]** ([`budget`]):
//!   past it, the largest are cut further and say so.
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
use super::kind::{Elem, RowShape, Shape, TILE_VALUE_MAX};
use super::tree::Tree;
use super::{BINDS_PAGE_MAX, FIT_ELEMENT_CHARGE, FITTED_MAX, NODE_CHARGE};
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
    /// An end path's numbers, a gap as `None`, and how many earlier ones
    /// aren't shown (`+N more`).
    Numbers {
        xs: Vec<Option<f64>>,
        earlier: usize,
    },
    /// An end path's labels or lines, and how many earlier ones aren't
    /// shown.
    Texts {
        xs: Vec<String>,
        earlier: usize,
    },
}

fn cell_charge(c: &Cell) -> usize {
    match c {
        Cell::Text(s) => s.len(),
        Cell::Num(_) => 0,
    }
}

fn row_charge(r: &BTreeMap<String, Cell>) -> usize {
    FIT_ELEMENT_CHARGE + r.iter().map(|(k, c)| k.len() + cell_charge(c) + FIT_ELEMENT_CHARGE).sum::<usize>()
}

fn text_charge(s: &str) -> usize {
    s.len() + FIT_ELEMENT_CHARGE
}

/// How many of `parts`, from the first, fit in `room` together, and their
/// sum.
fn fill(parts: impl Iterator<Item = usize>, room: usize) -> (usize, usize) {
    let (mut n, mut sum) = (0, 0);
    for p in parts {
        if sum + p > room {
            break;
        }
        sum += p;
        n += 1;
    }
    (n, sum)
}

impl Fitted {
    /// Its charge (§8.4): the bytes of the strings the fitter made, and
    /// [`FIT_ELEMENT_CHARGE`] an element.
    pub fn charge(&self) -> usize {
        NODE_CHARGE
            + match self {
                Fitted::Text(s) => s.len(),
                Fitted::Cell(c) => cell_charge(c),
                Fitted::Num(_) | Fitted::Word(_) => 0,
                Fitted::Rows { rows, .. } => rows.iter().map(row_charge).sum(),
                Fitted::Numbers { xs, .. } => xs.len() * FIT_ELEMENT_CHARGE,
                Fitted::Texts { xs, .. } => xs.iter().map(String::as_str).map(text_charge).sum(),
            }
    }

    /// Its charge once cut to `size` ([`Fitted::cut_to`]), at most: exact
    /// for a list, and for a text the room its cut has.
    fn charge_at(&self, size: usize) -> usize {
        let room = size.saturating_sub(NODE_CHARGE);
        NODE_CHARGE
            + match self {
                Fitted::Rows { rows, .. } => fill(rows.iter().map(row_charge), room).1,
                Fitted::Numbers { xs, .. } => fill(xs.iter().map(|_| FIT_ELEMENT_CHARGE), room).1,
                Fitted::Texts { xs, .. } => fill(xs.iter().rev().map(String::as_str).map(text_charge), room).1,
                Fitted::Text(s) => s.len().min(room),
                _ => return self.charge(),
            }
    }

    /// Cut to `size` charged, or as near as it goes: a start path keeps its
    /// first rows and an end path its newest, each saying what went; a text
    /// is cut on a character's boundary, ending in `…`. A scalar stays.
    fn cut_to(&mut self, size: usize) {
        let room = size.saturating_sub(NODE_CHARGE);
        match self {
            Fitted::Rows { rows, more } => {
                let gone = rows.len() - fill(rows.iter().map(row_charge), room).0;
                if gone > 0 {
                    rows.truncate(rows.len() - gone);
                    *more = match *more {
                        More::None => More::Known(gone),
                        More::Known(n) => More::Known(n + gone),
                        More::Unknown => More::Unknown,
                    };
                }
            }
            Fitted::Numbers { xs, earlier } => {
                let gone = xs.len() - fill(xs.iter().map(|_| FIT_ELEMENT_CHARGE), room).0;
                xs.drain(..gone);
                *earlier += gone;
            }
            Fitted::Texts { xs, earlier } => {
                let gone = xs.len() - fill(xs.iter().rev().map(String::as_str).map(text_charge), room).0;
                xs.drain(..gone);
                *earlier += gone;
            }
            // `cut_bytes` keeps a text inside `room` as it is.
            Fitted::Text(s) => *s = cut_bytes(s, room),
            _ => {}
        }
    }
}

/// A page's fitted values held inside [`FITTED_MAX`] (§8.4), in place;
/// what they are charged after.
///
/// Inside it, nothing changes. Past it, **the largest are cut further**, to
/// one size: the largest that keeps the page inside. A slot under that size
/// is untouched; one over it is cut ([`Fitted::cut_to`]), a list from its
/// far end, saying `+N more` (a start path's `more`, an end path's
/// `earlier`; an unknown `more` stays unknown), a text at a character's
/// boundary with `…`. An `n of m` is the fit's, beside it, and stays. The
/// result is the same whatever order the slots come in, and a second pass
/// changes nothing.
///
/// **Reading:** §8.4 says the longest lists; a bound markdown is 64 KiB of
/// text, and 24 of them are past 512 KiB with no list at all, so a text is
/// cut too, by the same rule.
///
/// A page has at most [`BINDS_PAGE_MAX`] slots, and a slot that can't be cut
/// (a number, a state, a tile's value) is at most [`NODE_CHARGE`] and 4
/// bytes a character of [`TILE_VALUE_MAX`]: so a page's slots always fit.
pub fn budget(fits: &mut [&mut Fitted]) -> usize {
    let sum = |fits: &[&mut Fitted], size: usize| fits.iter().map(|f| f.charge_at(size)).sum::<usize>();
    let now: usize = fits.iter().map(|f| f.charge()).sum();
    if now <= FITTED_MAX {
        return now;
    }
    // The largest size the page is inside at: none is past `hi`, where
    // nothing is cut and the page is over.
    let (mut lo, mut hi) = (0, fits.iter().map(|f| f.charge()).max().unwrap_or(0));
    while lo + 1 < hi {
        let mid = lo + (hi - lo) / 2;
        if sum(fits, mid) <= FITTED_MAX {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    for f in fits.iter_mut() {
        f.cut_to(lo);
    }
    fits.iter().map(|f| f.charge()).sum()
}

// A page's slots fit at the smallest size (see `budget`).
const _: () = assert!(BINDS_PAGE_MAX * (NODE_CHARGE + 4 * TILE_VALUE_MAX) <= FITTED_MAX);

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
            let earlier = a.items.len().saturating_sub(*cap);
            let tail = &a.items[earlier..];
            match elem {
                Elem::Number => {
                    Fitted::Numbers { xs: tail.iter().map(|t| if let Tree::Num(x) = t { Some(*x) } else { None }).collect(), earlier }
                }
                Elem::Label { max } => {
                    Fitted::Texts { xs: tail.iter().map(|t| text(t, Lines::Single, *max).unwrap_or_default()).collect(), earlier }
                }
                Elem::Line { max } => Fitted::Texts {
                    xs: tail
                        .iter()
                        .map(|t| match t {
                            Tree::Str(_) => text(t, Lines::Single, *max).unwrap_or_default(),
                            other => cut_chars(&ui_sanitize(&compact(other), Lines::Single), *max),
                        })
                        .collect(),
                    earlier,
                },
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
