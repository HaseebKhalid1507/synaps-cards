//! The evaluator (§3.4): a selector over a decoded value, total and bounded.
//!
//! **A cut input gives the whole input's answer, or none.** Being cut, and
//! being an incomplete prefix, are states a value carries through every
//! step, as an aggregate's `n of m` is. A step ends the state only when what
//! was read proves its whole answer (a `head:10` that holds its ten); else
//! it gives no value: [`Miss::Exceeds`], `input exceeds limit`.
//!
//! | Op | Whole | Cut (its true length known) | Incomplete prefix |
//! |---|---|---|---|
//! | `.k` | the member, or the index | an index read: the same; past it: none | an index it holds: the same; else none |
//! | `pick:k` | each element's `k`, a gap where it has none | the same, still cut | the same, still a prefix |
//! | `where:k=v` | the matches | an incomplete prefix | an incomplete prefix |
//! | `count` | the length | the true length | none |
//! | `sum` `avg` `min` `max` | over its numbers, `n of m` | none | none |
//! | `first`, `head:n` | the first, the first `n` | the same once read, whole | the same once it holds them, whole; else none |
//! | `last`, `tail:n` | the last, the last `n` | none | none |
//! | `acc` | running totals, `n of m` | the same, still cut; its `n of m` unknown | the same, still a prefix; its `n of m` unknown |
//!
//! **Readings:**
//! - `acc` is an aggregate: a total at each element, a non-number left out
//!   and counted. Over a cut input or a prefix, what the whole left out
//!   isn't known, so its `n of m` is unknown, and an answer that carries an
//!   unknown `n of m` is no value (§3.4: "an aggregate's `n of m` is the
//!   whole input's");
//! - `n of m` is set by the last aggregate that left elements out, and kept
//!   through every later step;
//! - an answer that holds a cut array anywhere but at its top is no value:
//!   only the top level's state travels to fitting;
//! - `where`'s "as text": a string is itself, a number its canonical JSON,
//!   a boolean `true` or `false`; null, an array and an object never match;
//! - an empty array: `first`, `last` and every aggregate give no value
//!   ([`Miss::Empty`], [`Miss::NoNumber`]); `count` gives 0.

use super::select::{Op, Selector, index};
use super::tree::{Arr, Tree, group};
use crate::block::Num;

/// What a `where:k=.` compares with: the page's folder texts (§1.9).
#[derive(Clone, Copy, Debug, Default)]
pub struct Ctx<'a> {
    pub folder: &'a [String],
}

/// How much of the whole input's answer a value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extent {
    Whole,
    /// The start of an array whose true length is `len`.
    Cut {
        len: usize,
    },
    /// The first matches of a filter over a cut array of `len` elements,
    /// `read` of them read: more may follow, and its length isn't known.
    Prefix {
        len: usize,
        read: usize,
    },
}

/// `n of m`: of `m` elements an aggregate read, `n` had a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Omitted {
    pub n: usize,
    pub m: usize,
}

/// A value: the whole input's answer, or its start where `extent` says so.
#[derive(Clone, Debug, PartialEq)]
pub struct Got {
    /// For a cut or a prefix, the elements read.
    pub value: Tree,
    pub extent: Extent,
    pub omitted: Option<Omitted>,
}

/// Why there is no value. Each is total: every step that doesn't apply
/// gives one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Miss {
    NoKey(String),
    NoIndex(usize),
    NotObject,
    NotArray,
    NoElementHas(String),
    Empty,
    NoNumber,
    /// A sum past `f64`.
    NotFinite,
    /// The answer needs what the decoder cut: the true length, and what was
    /// read.
    Exceeds {
        len: usize,
        read: usize,
    },
}

impl std::fmt::Display for Miss {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Miss::NoKey(k) => write!(f, "no key \"{k}\""),
            Miss::NoIndex(i) => write!(f, "no element {i}"),
            Miss::NotObject => f.write_str("not an object"),
            Miss::NotArray => f.write_str("not an array"),
            Miss::NoElementHas(k) => write!(f, "no element has \"{k}\""),
            Miss::Empty => f.write_str("empty"),
            Miss::NoNumber => f.write_str("no element is a number"),
            Miss::NotFinite => f.write_str("too large a number"),
            Miss::Exceeds { len, read } => write!(f, "input exceeds limit ({} elements, {} read)", group(*len), group(*read)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Got(Got),
    Miss(Miss),
}

/// An answer, and how many elements and steps evaluating it visited.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub answer: Answer,
    pub visited: usize,
}

static NULL: Tree = Tree::Null;

/// A value in flight: a node of the input, a list a step made, or a number.
#[derive(Clone, Debug)]
enum V<'t> {
    Node(&'t Tree),
    List(Vec<V<'t>>, Ext),
    Num(f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ext {
    Whole,
    Cut {
        len: usize,
    },
    /// From a cut of `len` elements, `read` of them read.
    Prefix {
        len: usize,
        read: usize,
    },
}

#[derive(Clone, Copy, Debug)]
enum Om {
    Counted(Omitted),
    /// An aggregate over a cut input: what the whole left out isn't known.
    Unknown {
        len: usize,
        read: usize,
    },
}

struct Run<'c> {
    ctx: Ctx<'c>,
    om: Option<Om>,
    visited: usize,
}

/// Evaluate `sel` over `root`, its source's value: the key steps, then the
/// ops. Every element a step reads counts one visit.
pub fn eval(sel: &Selector, root: &Tree, ctx: &Ctx) -> Outcome {
    let mut run = Run { ctx: *ctx, om: None, visited: 0 };
    let answer = match run.all(sel, root) {
        Ok(v) => run.finish(v),
        Err(m) => Answer::Miss(m),
    };
    Outcome { answer, visited: run.visited }
}

impl<'c> Run<'c> {
    fn all<'t>(&mut self, sel: &Selector, root: &'t Tree) -> Result<V<'t>, Miss> {
        let mut v = V::Node(root);
        for k in &sel.keys {
            v = self.key(v, k)?;
        }
        for op in &sel.ops {
            v = self.op(v, op)?;
        }
        Ok(v)
    }

    fn finish(&mut self, v: V) -> Answer {
        let om = match self.om {
            Some(Om::Unknown { len, read }) => return Answer::Miss(Miss::Exceeds { len, read }),
            Some(Om::Counted(o)) => Some(o),
            None => None,
        };
        let (value, extent) = match v {
            V::Num(x) => (Tree::Num(x), Extent::Whole),
            V::Node(Tree::Arr(a)) if a.is_cut() => {
                if a.items.iter().any(Tree::has_cut) {
                    return Answer::Miss(exceeds_inside(&a.items));
                }
                (Tree::Arr(Arr::whole(a.items.clone())), Extent::Cut { len: a.len })
            }
            V::Node(t) => {
                if t.has_cut() {
                    return Answer::Miss(exceeds_inside(std::slice::from_ref(t)));
                }
                (t.clone(), Extent::Whole)
            }
            V::List(items, ext) => {
                let items: Vec<Tree> = items.into_iter().map(own).collect();
                if items.iter().any(Tree::has_cut) {
                    return Answer::Miss(exceeds_inside(&items));
                }
                let extent = match ext {
                    Ext::Whole => Extent::Whole,
                    Ext::Cut { len } => Extent::Cut { len },
                    Ext::Prefix { len, read } => Extent::Prefix { len, read },
                };
                (Tree::Arr(Arr::whole(items)), extent)
            }
        };
        Answer::Got(Got { value, extent, omitted: om })
    }

    /// An array's elements and its state, or no value.
    fn list<'t>(&mut self, v: V<'t>) -> Result<(Vec<V<'t>>, Ext), Miss> {
        match v {
            V::Node(Tree::Arr(a)) => {
                let ext = if a.is_cut() { Ext::Cut { len: a.len } } else { Ext::Whole };
                Ok((a.items.iter().map(V::Node).collect(), ext))
            }
            V::List(items, ext) => Ok((items, ext)),
            _ => Err(Miss::NotArray),
        }
    }

    fn key<'t>(&mut self, v: V<'t>, k: &str) -> Result<V<'t>, Miss> {
        self.visited += 1;
        match v {
            V::Node(Tree::Obj(o)) => o.get(k).map(V::Node).ok_or_else(|| Miss::NoKey(k.to_string())),
            V::Node(Tree::Arr(_)) | V::List(..) => {
                let (mut items, ext) = self.list(v)?;
                let Some(i) = index(k) else {
                    return Err(Miss::NoKey(k.to_string()));
                };
                if i < items.len() {
                    return Ok(items.swap_remove(i));
                }
                match ext {
                    Ext::Whole => Err(Miss::NoIndex(i)),
                    Ext::Cut { len } if i < len => Err(Miss::Exceeds { len, read: items.len() }),
                    Ext::Cut { .. } => Err(Miss::NoIndex(i)),
                    Ext::Prefix { len, read } => Err(Miss::Exceeds { len, read }),
                }
            }
            _ => Err(Miss::NotObject),
        }
    }

    fn op<'t>(&mut self, v: V<'t>, op: &Op) -> Result<V<'t>, Miss> {
        self.visited += 1;
        match op {
            Op::Key(ks) => ks.iter().try_fold(v, |v, k| self.key(v, k)),
            Op::Pick(k) => {
                if let V::Node(Tree::Obj(_)) = v {
                    return self.key(v, k);
                }
                let (items, ext) = self.list(v)?;
                self.visited += items.len();
                let any = !items.is_empty();
                let mut found = false;
                let mut out = Vec::with_capacity(items.len());
                for e in items {
                    match member(e, k)? {
                        Some(m) => {
                            found = true;
                            out.push(m);
                        }
                        None => out.push(V::Node(&NULL)),
                    }
                }
                // Whether none has it is the unread elements' to say too.
                if !found {
                    whole(ext, out.len())?;
                    if any {
                        return Err(Miss::NoElementHas(k.clone()));
                    }
                }
                Ok(V::List(out, ext))
            }
            Op::Where(k, want) => {
                let (items, ext) = self.list(v)?;
                self.visited += items.len();
                let read = items.len();
                let folder = self.ctx.folder;
                let out: Vec<V> = items
                    .into_iter()
                    .filter(|e| match e {
                        V::Node(Tree::Obj(o)) => {
                            o.get(k).and_then(as_text).is_some_and(|t| if want == "." { folder.contains(&t) } else { *want == t })
                        }
                        _ => false,
                    })
                    .collect();
                let ext = match ext {
                    Ext::Whole => Ext::Whole,
                    Ext::Cut { len } => Ext::Prefix { len, read },
                    p @ Ext::Prefix { .. } => p,
                };
                Ok(V::List(out, ext))
            }
            Op::Count => {
                let (items, ext) = self.list(v)?;
                match ext {
                    Ext::Whole => Ok(V::Num(items.len() as f64)),
                    Ext::Cut { len } => Ok(V::Num(len as f64)),
                    Ext::Prefix { len, read } => Err(Miss::Exceeds { len, read }),
                }
            }
            Op::Sum | Op::Avg | Op::Min | Op::Max => {
                let (items, ext) = self.list(v)?;
                whole(ext, items.len())?;
                self.visited += items.len();
                let xs: Vec<f64> = items.iter().filter_map(number).collect();
                if xs.is_empty() {
                    return Err(if items.is_empty() { Miss::Empty } else { Miss::NoNumber });
                }
                let x = match op {
                    Op::Sum => xs.iter().sum::<f64>(),
                    Op::Avg => xs.iter().sum::<f64>() / xs.len() as f64,
                    Op::Min => xs.iter().copied().fold(f64::INFINITY, f64::min),
                    _ => xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                };
                if !x.is_finite() {
                    return Err(Miss::NotFinite);
                }
                self.left_out(xs.len(), items.len());
                Ok(V::Num(x))
            }
            Op::First | Op::Last => {
                let (mut items, ext) = self.list(v)?;
                let last = matches!(op, Op::Last);
                if last || items.is_empty() {
                    whole(ext, items.len())?;
                }
                if items.is_empty() {
                    return Err(Miss::Empty);
                }
                Ok(if last { items.pop().expect("not empty") } else { items.swap_remove(0) })
            }
            Op::Head(n) | Op::Tail(n) => {
                let n = *n as usize;
                let (mut items, ext) = self.list(v)?;
                let tail = matches!(op, Op::Tail(_));
                if tail || items.len() < n {
                    whole(ext, items.len())?;
                }
                if tail {
                    let start = items.len().saturating_sub(n);
                    items.drain(..start);
                } else {
                    items.truncate(n);
                }
                Ok(V::List(items, Ext::Whole))
            }
            Op::Acc => {
                let (items, ext) = self.list(v)?;
                self.visited += items.len();
                let mut total = 0.0f64;
                let mut n = 0;
                let mut out = Vec::with_capacity(items.len());
                for e in &items {
                    if let Some(x) = number(e) {
                        total += x;
                        n += 1;
                    }
                    if !total.is_finite() {
                        return Err(Miss::NotFinite);
                    }
                    out.push(V::Num(total));
                }
                if n == 0 && !items.is_empty() {
                    return Err(Miss::NoNumber);
                }
                match ext {
                    Ext::Whole => self.left_out(n, items.len()),
                    Ext::Cut { len } => self.om = Some(Om::Unknown { len, read: items.len() }),
                    Ext::Prefix { len, read } => self.om = Some(Om::Unknown { len, read }),
                }
                Ok(V::List(out, ext))
            }
        }
    }

    /// An aggregate read `m` elements and `n` had a number. An unknown
    /// `n of m` stays unknown.
    fn left_out(&mut self, n: usize, m: usize) {
        if n < m && !matches!(self.om, Some(Om::Unknown { .. })) {
            self.om = Some(Om::Counted(Omitted { n, m }));
        }
    }
}

/// No value unless the array is whole.
fn whole(ext: Ext, read: usize) -> Result<(), Miss> {
    match ext {
        Ext::Whole => Ok(()),
        Ext::Cut { len } => Err(Miss::Exceeds { len, read }),
        Ext::Prefix { len, read } => Err(Miss::Exceeds { len, read }),
    }
}

/// An element's `k`: an object's key, or an array's index (a pair's
/// `pick:1`). `None` is a gap; an index the decoder cut is no value.
fn member<'t>(e: V<'t>, k: &str) -> Result<Option<V<'t>>, Miss> {
    match e {
        V::Node(Tree::Obj(o)) => Ok(o.get(k).map(V::Node)),
        V::Node(Tree::Arr(a)) => match index(k) {
            Some(i) if i < a.items.len() => Ok(Some(V::Node(&a.items[i]))),
            Some(i) if i < a.len => Err(Miss::Exceeds { len: a.len, read: a.items.len() }),
            _ => Ok(None),
        },
        V::List(mut items, ext) => match index(k) {
            Some(i) if i < items.len() => Ok(Some(items.swap_remove(i))),
            Some(i) => match ext {
                Ext::Cut { len } if i < len => Err(Miss::Exceeds { len, read: items.len() }),
                Ext::Prefix { len, read } => Err(Miss::Exceeds { len, read }),
                _ => Ok(None),
            },
            None => Ok(None),
        },
        _ => Ok(None),
    }
}

fn number(v: &V) -> Option<f64> {
    match v {
        V::Node(Tree::Num(x)) | V::Num(x) => Some(*x),
        _ => None,
    }
}

/// A member's text, for `where` (see the module's readings).
fn as_text(t: &Tree) -> Option<String> {
    match t {
        Tree::Str(s) => Some(s.clone()),
        Tree::Num(x) => Num::parse(&serde_json::Value::from(*x)).and_then(|n| serde_json::to_string(&n).ok()),
        Tree::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn own(v: V) -> Tree {
    match v {
        V::Node(t) => t.clone(),
        V::Num(x) => Tree::Num(x),
        V::List(items, _) => Tree::Arr(Arr::whole(items.into_iter().map(own).collect())),
    }
}

/// The first cut array inside `items`, as no value.
fn exceeds_inside(items: &[Tree]) -> Miss {
    fn find(t: &Tree) -> Option<(usize, usize)> {
        match t {
            Tree::Arr(a) if a.is_cut() => Some((a.len, a.items.len())),
            Tree::Arr(a) => a.items.iter().find_map(find),
            Tree::Obj(o) => o.values().find_map(find),
            _ => None,
        }
    }
    let (len, read) = items.iter().find_map(find).unwrap_or((0, 0));
    Miss::Exceeds { len, read }
}
