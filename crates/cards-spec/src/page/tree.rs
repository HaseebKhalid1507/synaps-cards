//! A source's value, decoded under its caps (§3.4, §8.4): what every
//! selector runs on.
//!
//! - **An array is built up to its first [`Caps::elements`] elements.** The
//!   rest are read, counted and never built, so the array is **cut** and
//!   knows its true length ([`Arr::len`]).
//! - **The whole value is at most [`Caps::nodes`] built nodes,
//!   [`Caps::depth`] deep and [`Caps::charge`] charged**, and its text at
//!   most [`Caps::bytes`]. Past any of those the decode fails and no part of
//!   it is used.
//!
//! **The charge** ([`charge`]) of a decoded value is the bytes of every
//! string in it, object keys included, plus [`NODE_CHARGE`] for every node:
//! each object, array, string, number, boolean and null. A key is a string,
//! not a node. The decode charges as it builds and stops at its cap. The
//! keys it holds while it skips an object are charged too, until the object
//! ends ([`HELD_KEY_CHARGE`]).
//!
//! **Readings:** depth counts scalars as a level (as cards count it), and
//! applies to the elements that aren't built too; a repeated key is refused,
//! as at the crate's ingress ([`crate::decode_json`]), in the elements that
//! aren't built too, so where the cut lands never decides whether a value
//! reads; a number is an `f64`.

use std::collections::BTreeMap;

use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};

use super::{HELD_KEY_CHARGE, NODE_CHARGE};

/// A decoded value. Objects are maps (order is never meaning here).
#[derive(Clone, Debug, PartialEq)]
pub enum Tree {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Arr),
    Obj(BTreeMap<String, Tree>),
}

/// An array as decoded: its first elements, and its true length.
#[derive(Clone, Debug, PartialEq)]
pub struct Arr {
    pub items: Vec<Tree>,
    /// The true length, counted by the decoder: `items.len()` unless cut.
    pub len: usize,
}

impl Arr {
    pub fn whole(items: Vec<Tree>) -> Self {
        Arr { len: items.len(), items }
    }

    pub fn is_cut(&self) -> bool {
        self.items.len() < self.len
    }
}

/// The caps a decode runs under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    /// The text, in bytes.
    pub bytes: usize,
    /// Elements built of one array.
    pub elements: usize,
    /// Nodes built in all.
    pub nodes: usize,
    /// Nesting, scalars counted.
    pub depth: usize,
    /// The charge of what is built.
    pub charge: usize,
}

impl Caps {
    /// A source's value (§3.4, §8.4): 256 KiB on the wire, an array's
    /// first 5,000 elements, 16,000 nodes, 16 deep, 1 MiB charged.
    pub const SOURCE: Caps = Caps { bytes: 256 * 1024, elements: 5_000, nodes: 16_000, depth: 16, charge: 1024 * 1024 };

    /// No cap at all but JSON's: for a test's whole input.
    // A source inside its caps is inside its charge, as a page is.
    const _INSIDE: () = assert!(Self::SOURCE.bytes + Self::SOURCE.nodes * super::NODE_CHARGE <= Self::SOURCE.charge);

    pub const NONE: Caps = Caps { bytes: usize::MAX, elements: usize::MAX, nodes: usize::MAX, depth: 127, charge: usize::MAX };
}

/// Why a decode failed: the source's read fails, and its last good value
/// stays (§3.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// Not JSON, or a key given twice.
    NotJson(String),
    /// Over a cap: which, and the cap.
    TooLarge(&'static str, usize),
    TooDeep(usize),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::NotJson(e) => write!(f, "not JSON: {e}"),
            DecodeError::TooLarge(what, cap) => write!(f, "too large to fit: more than {} {what}", group(*cap)),
            DecodeError::TooDeep(cap) => write!(f, "too large to fit: nested deeper than {cap}"),
        }
    }
}

/// `16000` as `16,000`.
pub(crate) fn group(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A decoded value, with its count of nodes and its charge.
#[derive(Clone, Debug, PartialEq)]
pub struct Decoded {
    pub tree: Tree,
    pub nodes: usize,
    pub charge: usize,
}

/// Decode `text` under `caps`.
pub fn decode(text: &str, caps: &Caps) -> Result<Decoded, DecodeError> {
    if text.len() > caps.bytes {
        return Err(DecodeError::TooLarge("bytes", caps.bytes));
    }
    let mut st = St { caps: *caps, nodes: 0, charge: 0, err: None, keys: Vec::new(), names: String::new() };
    // serde_json stops at 128 levels on its own; every cap here is below.
    let mut de = serde_json::Deserializer::from_str(text);
    let r = Seed { st: &mut st, depth: 1 }.deserialize(&mut de).and_then(|t| de.end().map(|()| t));
    match (r, st.err) {
        (_, Some(e)) => Err(e),
        (Ok(tree), None) => Ok(Decoded { tree, nodes: st.nodes, charge: st.charge }),
        (Err(e), None) => Err(DecodeError::NotJson(e.to_string())),
    }
}

/// A whole value as a tree: nothing cut (a test's whole input, a typed
/// value).
pub fn from_value(v: &serde_json::Value) -> Tree {
    use serde_json::Value;
    match v {
        Value::Null => Tree::Null,
        Value::Bool(b) => Tree::Bool(*b),
        Value::Number(n) => Tree::Num(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => Tree::Str(s.clone()),
        Value::Array(a) => Tree::Arr(Arr::whole(a.iter().map(from_value).collect())),
        Value::Object(o) => Tree::Obj(o.iter().map(|(k, v)| (k.clone(), from_value(v))).collect()),
    }
}

/// The charge of a JSON value (§8.4): its strings' bytes, keys included,
/// and [`NODE_CHARGE`] a node. The page's caps are checked with it.
pub fn charge(v: &serde_json::Value) -> usize {
    use serde_json::Value;
    NODE_CHARGE
        + match v {
            Value::String(s) => s.len(),
            Value::Array(a) => a.iter().map(charge).sum(),
            Value::Object(o) => o.iter().map(|(k, v)| k.len() + charge(v)).sum(),
            _ => 0,
        }
}

impl Tree {
    /// Its charge, as [`charge`] counts a JSON value.
    pub fn charge(&self) -> usize {
        NODE_CHARGE
            + match self {
                Tree::Str(s) => s.len(),
                Tree::Arr(a) => a.items.iter().map(Tree::charge).sum(),
                Tree::Obj(o) => o.iter().map(|(k, v)| k.len() + v.charge()).sum(),
                _ => 0,
            }
    }

    /// Its nodes.
    pub fn nodes(&self) -> usize {
        1 + match self {
            Tree::Arr(a) => a.items.iter().map(Tree::nodes).sum(),
            Tree::Obj(o) => o.values().map(Tree::nodes).sum(),
            _ => 0,
        }
    }

    /// Whether an array anywhere in it is cut.
    pub fn has_cut(&self) -> bool {
        match self {
            Tree::Arr(a) => a.is_cut() || a.items.iter().any(Tree::has_cut),
            Tree::Obj(o) => o.values().any(Tree::has_cut),
            _ => false,
        }
    }

    /// As JSON, with each cut array's built elements only.
    pub fn to_value(&self) -> serde_json::Value {
        use serde_json::Value;
        match self {
            Tree::Null => Value::Null,
            Tree::Bool(b) => Value::Bool(*b),
            // An integer as an integer (`1.0` is `1`), as the crate's
            // canonical numbers are; any other as it reads.
            Tree::Num(n) if n.fract() == 0.0 && n.abs() < 1e16 => Value::from(*n as i64),
            Tree::Num(n) => serde_json::Number::from_f64(*n).map_or(Value::Null, Value::Number),
            Tree::Str(s) => Value::String(s.clone()),
            Tree::Arr(a) => Value::Array(a.items.iter().map(Tree::to_value).collect()),
            Tree::Obj(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), v.to_value())).collect()),
        }
    }
}

struct St {
    caps: Caps,
    nodes: usize,
    charge: usize,
    err: Option<DecodeError>,
    /// The keys of the skipped objects still open, innermost last: each a
    /// span of `names`, which holds them decoded (`"\u0061"` is `a`).
    keys: Vec<(usize, usize)>,
    names: String,
}

impl St {
    /// Charge one built node and `bytes` of string; the first cap passed is
    /// the decode's error.
    fn take<E: serde::de::Error>(&mut self, bytes: usize, node: bool) -> Result<(), E> {
        if node {
            self.nodes += 1;
            self.charge = self.charge.saturating_add(NODE_CHARGE);
        }
        self.charge = self.charge.saturating_add(bytes);
        if self.nodes > self.caps.nodes {
            return self.fail(DecodeError::TooLarge("values", self.caps.nodes));
        }
        if self.charge > self.caps.charge {
            return self.fail(DecodeError::TooLarge("bytes charged", self.caps.charge));
        }
        Ok(())
    }

    fn deep<E: serde::de::Error>(&mut self, depth: usize) -> Result<(), E> {
        if depth > self.caps.depth { self.fail(DecodeError::TooDeep(self.caps.depth)) } else { Ok(()) }
    }

    /// A key given twice among the skipped keys from `from` on, if one is.
    fn repeated(&mut self, from: usize) -> Option<String> {
        let St { keys, names, .. } = self;
        let name = |&(at, len): &(usize, usize)| &names[at..at + len];
        let open = &mut keys[from..];
        open.sort_unstable_by(|a, b| name(a).cmp(name(b)));
        open.windows(2).find(|w| name(&w[0]) == name(&w[1])).map(|w| name(&w[0]).to_string())
    }

    fn fail<E: serde::de::Error>(&mut self, e: DecodeError) -> Result<(), E> {
        let text = e.to_string();
        self.err.get_or_insert(e);
        Err(E::custom(text))
    }
}

/// Builds one value at `depth`.
struct Seed<'s> {
    st: &'s mut St,
    depth: usize,
}

impl<'de> DeserializeSeed<'de> for Seed<'_> {
    type Value = Tree;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Tree, D::Error> {
        self.st.deep(self.depth)?;
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Seed<'_> {
    type Value = Tree;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("JSON")
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<Tree, E> {
        self.st.take(0, true)?;
        Ok(Tree::Null)
    }
    fn visit_bool<E: serde::de::Error>(self, b: bool) -> Result<Tree, E> {
        self.st.take(0, true)?;
        Ok(Tree::Bool(b))
    }
    fn visit_i64<E: serde::de::Error>(self, n: i64) -> Result<Tree, E> {
        self.st.take(0, true)?;
        Ok(Tree::Num(n as f64))
    }
    fn visit_u64<E: serde::de::Error>(self, n: u64) -> Result<Tree, E> {
        self.st.take(0, true)?;
        Ok(Tree::Num(n as f64))
    }
    fn visit_f64<E: serde::de::Error>(self, n: f64) -> Result<Tree, E> {
        if !n.is_finite() {
            return Err(E::custom("number out of range"));
        }
        self.st.take(0, true)?;
        Ok(Tree::Num(n))
    }
    fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<Tree, E> {
        self.st.take(s.len(), true)?;
        Ok(Tree::Str(s.to_string()))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Tree, A::Error> {
        self.st.take(0, true)?;
        let mut items = Vec::new();
        let mut len = 0usize;
        loop {
            let more = if items.len() < self.st.caps.elements {
                match seq.next_element_seed(Seed { st: &mut *self.st, depth: self.depth + 1 })? {
                    Some(t) => {
                        items.push(t);
                        true
                    }
                    None => false,
                }
            } else {
                seq.next_element_seed(Skip { st: &mut *self.st, depth: self.depth + 1 })?.is_some()
            };
            if !more {
                break;
            }
            len += 1;
        }
        Ok(Tree::Arr(Arr { items, len }))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Tree, A::Error> {
        self.st.take(0, true)?;
        let mut out = BTreeMap::new();
        while let Some(k) = map.next_key::<String>()? {
            if out.contains_key(&k) {
                return Err(twice(&k));
            }
            self.st.take(k.len(), false)?;
            let v = map.next_value_seed(Seed { st: &mut *self.st, depth: self.depth + 1 })?;
            out.insert(k, v);
        }
        Ok(Tree::Obj(out))
    }
}

/// Reads one value and builds nothing, holding it to the depth cap.
struct Skip<'s> {
    st: &'s mut St,
    depth: usize,
}

impl<'de> DeserializeSeed<'de> for Skip<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        self.st.deep(self.depth)?;
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Skip<'_> {
    type Value = ();

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("JSON")
    }
    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    // serde_json refuses a number out of f64's range itself (`1e999`).
    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while seq.next_element_seed(Skip { st: &mut *self.st, depth: self.depth + 1 })?.is_some() {}
        Ok(())
    }
    /// Its keys are held until it ends, so a repeated one is refused here
    /// as where it is built. A held key is charged [`HELD_KEY_CHARGE`] and
    /// its bytes, and released when its object ends: what the decode holds
    /// stays inside its charge cap, skipped objects included.
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let (k0, n0) = (self.st.keys.len(), self.st.names.len());
        while map.next_key_seed(Name { st: &mut *self.st })?.is_some() {
            map.next_value_seed(Skip { st: &mut *self.st, depth: self.depth + 1 })?;
        }
        let repeated = self.st.repeated(k0);
        let held = (self.st.keys.len() - k0) * HELD_KEY_CHARGE + (self.st.names.len() - n0);
        self.st.keys.truncate(k0);
        self.st.names.truncate(n0);
        self.st.charge -= held;
        repeated.map_or(Ok(()), |k| Err(twice(&k)))
    }
}

/// A skipped object's key: held, decoded, until its object ends.
struct Name<'s> {
    st: &'s mut St,
}

impl<'de> DeserializeSeed<'de> for Name<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_str(self)
    }
}

impl<'de> Visitor<'de> for Name<'_> {
    type Value = ();

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a key")
    }
    fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<(), E> {
        self.st.take(HELD_KEY_CHARGE + s.len(), false)?;
        self.st.keys.push((self.st.names.len(), s.len()));
        self.st.names.push_str(s);
        Ok(())
    }
}

fn twice<E: serde::de::Error>(k: &str) -> E {
    E::custom(format!("the key {} is given twice", crate::key_path(k)))
}
