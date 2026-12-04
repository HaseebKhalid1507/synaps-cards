//! `cards_spec::page`'s gate (R1a, `docs/pages.md`): the properties, run
//! on seeded streams (SplitMix64, no dependency), and the two 10,000-element
//! fixtures of §3.4. The corpus is in `tests/pages_corpus.rs`.
//!
//! - **A selector is total and bounded:** every selector on every input
//!   answers (a value or a reason), visits at most (its steps + 1) × (the
//!   input's nodes + 2), and answers with at most the input's nodes.
//! - **A cut input gives the whole input's answer, or none,** over composed
//!   selectors of up to 6 ops: completeness (whole, cut, prefix) and `n of
//!   m` are compared with the value, and so are the fitted values, with a
//!   floor of values from cut inputs for each op and each shape. **What it
//!   proves:** that a cut is safe against the same evaluator on the whole
//!   input. It runs one evaluator twice, so it can't say the whole's answer
//!   is right; that is the next one's.
//! - **The evaluator agrees with a second reading of §3.4** for whole
//!   inputs: a model written apart from it, sharing only the parse, the
//!   readings and cards' number text. It can't catch a reading both took.
//! - **A cut never decides whether raw text reads:** generated as text, so
//!   it holds repeated and escaped keys, which a generated `Value` can't.
//! - **A bound path never holds a typed value,** over random calls on a
//!   page of each bindable kind: every accepted page has none, by the
//!   crate's check and by a walk of its record that doesn't use it, and
//!   reads back from its record.
//! - **A page inside its caps is inside its charge**, over random values,
//!   the worst shapes of §8.4, and random pages; a source too, with a floor
//!   of values that read.
//!
//! Then Round 2's regressions (Shady's review of R1a), each at the public
//! boundary it was found at.

use std::collections::BTreeMap;

use cards_spec::page::call::{Call, Offer, parse_call};
use cards_spec::page::eval::{Answer, Ctx, Extent, Got, Miss, Omitted, eval};
use cards_spec::page::fit::{Fitted, More, NoFit, fit};
use cards_spec::page::ids::{Conv, Inc};
use cards_spec::page::kind::{Elem, ListState, RowShape, Shape};
use cards_spec::page::model::{Actor, Owner, Page, charge, nodes, page_caps};
use cards_spec::page::select::{Op, Selector, index};
use cards_spec::page::tree::{Caps, Tree, charge as value_charge, decode, from_value};
use cards_spec::page::{NODE_CHARGE, PAGE_CHARGE_MAX, PAGE_MAX_BYTES, PAGE_MAX_DEPTH, PAGE_MAX_NODES};
use cards_spec::sanitize::Lines;
use serde_json::{Value, json};

/// SplitMix64: the same cases on every run and every platform.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
    fn chance(&mut self, in_: usize) -> bool {
        self.below(in_) == 0
    }
}

/// `CARDS_PAGES_QUICK=1` runs a tenth of each property's cases, with its
/// floors a tenth too: for a mutation run, which runs every test once a
/// mutant. CI runs them whole.
fn cases(n: usize) -> usize {
    if std::env::var_os("CARDS_PAGES_QUICK").is_some() { n / 10 } else { n }
}

// ── Inputs and selectors ──────────────────────────────────────────────────

const KEYS: [&str; 6] = ["k", "n", "t", "0", "1", "v"];
const WORDS: [&str; 4] = ["a", "b", "1", "/home/u/p"];

/// Finite numbers near f64's limit, both signs: two of them added are past
/// it. Arithmetic overflows, not parsing (R1a-R2-P2-1).
const BIG: [f64; 6] = [1e308, 1e308, f64::MAX, 9e307, -1e308, -f64::MAX];

/// Keys at an index's limits: usize's largest (64- and 32-bit), one below
/// and one above it, and 40 digits, the longest key (R1a-R2-P2-2).
const LIMIT_KEYS: [&str; 5] =
    ["18446744073709551615", "18446744073709551614", "18446744073709551616", "4294967295", "9999999999999999999999999999999999999999"];

fn a_big(r: &mut Rng) -> Value {
    json!(*r.pick(&BIG))
}

fn a_scalar(r: &mut Rng) -> Value {
    if r.chance(16) {
        return a_big(r);
    }
    match r.below(6) {
        0 => Value::Null,
        1 => json!(r.chance(2)),
        2 => json!(r.below(7) as i64 - 2),
        3 => json!((r.below(400) as f64) / 8.0 - 10.0),
        _ => json!(*r.pick(&WORDS)),
    }
}

/// A JSON value: two in three a source's usual shape (an array of
/// records, of numbers or of pairs, some longer than a test's element
/// cap), else arrays, objects of a few keys, pairs and scalars at random.
fn a_value(r: &mut Rng, depth: usize) -> Value {
    if !r.chance(3) {
        let n = if r.chance(2) { r.below(30) } else { r.below(8) };
        return Value::Array(
            (0..n)
                .map(|_| match r.below(4) {
                    0 => a_scalar(r),
                    1 => json!([*r.pick(&WORDS), r.below(50) as i64]),
                    _ => {
                        let mut o = serde_json::Map::new();
                        for k in KEYS {
                            if !r.chance(4) {
                                let v = match k {
                                    "v" if depth > 1 => a_value(r, depth - 1),
                                    // A record's n is a number half the time.
                                    "n" if r.chance(2) => {
                                        if r.chance(8) {
                                            a_big(r)
                                        } else {
                                            json!(r.below(100) as i64 - 20)
                                        }
                                    }
                                    _ => a_scalar(r),
                                };
                                o.insert(k.to_string(), v);
                            }
                        }
                        Value::Object(o)
                    }
                })
                .collect(),
        );
    }
    if r.chance(2) {
        // Numbers, some near f64's limit.
        let n = if r.chance(2) { r.below(30) } else { r.below(8) };
        return Value::Array((0..n).map(|_| if r.chance(3) { a_big(r) } else { json!(r.below(9) as i64 - 3) }).collect());
    }
    a_random(r, depth)
}

fn a_random(r: &mut Rng, depth: usize) -> Value {
    if depth == 0 {
        return a_scalar(r);
    }
    match r.below(7) {
        0..=2 => {
            let n = if r.chance(3) { r.below(30) } else { r.below(6) };
            Value::Array((0..n).map(|_| a_random(r, depth - 1)).collect())
        }
        3 | 4 => {
            let mut o = serde_json::Map::new();
            for _ in 0..r.below(4) {
                let k = if r.chance(10) { r.pick(&LIMIT_KEYS) } else { r.pick(&KEYS) };
                o.insert(k.to_string(), a_value(r, depth - 1));
            }
            Value::Object(o)
        }
        5 => json!([*r.pick(&WORDS), r.below(50) as i64]),
        _ => a_scalar(r),
    }
}

fn an_op(r: &mut Rng) -> String {
    let k = *r.pick(&KEYS);
    match r.below(16) {
        0 => format!("pick:{k}"),
        1 => format!("where:{}={}", r.pick(&["k", "t", "v"]), r.pick(&["a", "b", "1", "."])),
        2 => "count".into(),
        3 => "sum".into(),
        4 => "avg".into(),
        5 => "min".into(),
        6 => "max".into(),
        7 => "first".into(),
        8 => "last".into(),
        9 => format!("head:{}", 1 + r.below(5)),
        10 => format!("tail:{}", 1 + r.below(4)),
        11 => "acc".into(),
        12 => format!(".{}", r.pick(&["0", "1", "2", "k"])),
        13 => format!(".{}.{}", r.pick(&["0", "1"]), r.pick(&["0", "k", "n"])),
        14 => format!(".{}", r.pick(&LIMIT_KEYS)),
        _ => format!("pick:{}", r.pick(&["0", "1"])),
    }
}

/// A composed selector: up to 2 key steps and up to 6 ops. Half are a
/// source's usual chain (a filter, a pick, an aggregate) with random ops
/// after; one in eight running totals (an `acc`, maybe two, then a step
/// that keeps the first totals or reads them all) with random ops after;
/// the rest random ops alone.
fn a_selector(r: &mut Rng) -> Selector {
    let mut s = String::from("src");
    let mut ops: Vec<String> = Vec::new();
    if r.chance(2) {
        if r.chance(2) {
            ops.push(format!("where:{}={}", r.pick(&["k", "t"]), r.pick(&["a", "b", "1", "."])));
        }
        if !r.chance(4) {
            ops.push(format!("head:{}", 1 + r.below(4)));
        }
        if !r.chance(4) {
            ops.push(format!("pick:{}", r.pick(&["n", "n", "n", "k", "0", "1", "v"])));
            if r.chance(2) {
                ops.push(r.pick(&["sum", "avg", "min", "max", "acc", "count"]).to_string());
            }
        }
        while ops.len() < 6 && r.chance(3) {
            ops.push(an_op(r));
        }
    } else if r.chance(4) {
        if r.chance(3) {
            ops.push(format!("pick:{}", r.pick(&["n", "0"])));
        }
        ops.push("acc".into());
        if r.chance(4) {
            ops.push("acc".into());
        }
        ops.push(match r.below(8) {
            0..=2 => format!("head:{}", 1 + r.below(5)),
            3 => "first".into(),
            4 | 5 => format!(".{}", r.below(5)),
            6 => "last".into(),
            _ => r.pick(&["tail:2", "count", "sum", "max"]).to_string(),
        });
        while ops.len() < 6 && r.chance(3) {
            ops.push(an_op(r));
        }
    } else {
        for _ in 0..if r.chance(3) { 1 + r.below(2) } else { 0 } {
            s.push('.');
            s.push_str(r.pick(&KEYS));
        }
        for _ in 0..r.below(7) {
            ops.push(an_op(r));
        }
    }
    for op in &ops {
        s.push('|');
        s.push_str(op);
    }
    Selector::parse(&s, "bind").unwrap_or_else(|e| panic!("{s}: {e}"))
}

const OP_NAMES: [&str; 13] = ["key", "pick", "where", "count", "sum", "avg", "min", "max", "first", "last", "head", "tail", "acc"];

fn op_name(op: &Op) -> &'static str {
    match op {
        Op::Key(_) => "key",
        Op::Pick(_) => "pick",
        Op::Where(..) => "where",
        Op::Count => "count",
        Op::Sum => "sum",
        Op::Avg => "avg",
        Op::Min => "min",
        Op::Max => "max",
        Op::First => "first",
        Op::Last => "last",
        Op::Head(_) => "head",
        Op::Tail(_) => "tail",
        Op::Acc => "acc",
    }
}

fn small_caps(elements: usize) -> Caps {
    Caps { elements, ..Caps::NONE }
}

fn folder() -> Vec<String> {
    vec!["/home/u/p".to_string()]
}

// ── A selector is total and bounded ───────────────────────────────────────

#[test]
fn a_selector_is_total_and_bounded() {
    let mut r = Rng(0x5e1e_c701);
    let folder = folder();
    let ctx = Ctx { folder: &folder };
    let (mut got, mut miss, mut at_limits, mut too_large) = (0, 0, 0, 0);
    for _ in 0..cases(20_000) {
        let d = 1 + r.below(4);
        let v = a_value(&mut r, d);
        let caps = small_caps(1 + r.below(8));
        let tree = decode(&v.to_string(), &caps).expect("decodes").tree;
        let sel = a_selector(&mut r);
        let out = eval(&sel, &tree, &ctx);
        at_limits += usize::from(LIMIT_KEYS.iter().any(|k| sel.to_string().contains(k)));
        too_large += usize::from(out.answer == Answer::Miss(Miss::NotFinite));
        let steps = 1 + sel.keys.len() + sel.ops.len() * 2;
        assert!(out.visited <= steps * (tree.nodes() + 2), "{sel}: visited {} on {v}", out.visited);
        match &out.answer {
            Answer::Got(g) => {
                got += 1;
                assert!(g.value.nodes() <= tree.nodes(), "{sel} on {v}: {} nodes from {}", g.value.nodes(), tree.nodes());
                assert!(!g.value.has_cut(), "{sel}: an answer holds no cut array");
                assert!(finite(&g.value), "{sel} on {v}: an answer holds no number past f64");
            }
            Answer::Miss(m) => {
                miss += 1;
                assert!(!m.to_string().is_empty());
            }
        }
    }
    println!(
        "a_selector_is_total_and_bounded: {} cases, {got} values, {miss} with a reason \
         ({too_large} too large); {at_limits} selectors with a key at an index's limits",
        cases(20_000)
    );
    assert!(got > cases(3_000) && miss > cases(3_000), "both sides exercised: {got} {miss}");
    assert!(at_limits > cases(1_000), "keys at an index's limits: {at_limits}");
}

fn finite(t: &Tree) -> bool {
    match t {
        Tree::Num(x) => x.is_finite(),
        Tree::Arr(a) => a.items.iter().all(finite),
        Tree::Obj(o) => o.values().all(finite),
        _ => true,
    }
}

#[test]
fn selector_text_is_bounded() {
    let long = format!("ss{}x", ".k".repeat(79));
    assert_eq!(long.chars().count(), 161);
    assert!(Selector::parse(&long, "b").unwrap_err().to_string().contains("at most 160 characters"));
    assert!(Selector::parse(&long[..160], "b").is_ok());
    let seven = "src|count|count|count|count|count|count|count";
    assert!(Selector::parse(seven, "b").unwrap_err().to_string().contains("at most 6 ops"));
    assert!(Selector::parse(&seven[..seven.len() - 6], "b").is_ok());
    for bad in ["head:0", "head:501", "head:05", "tail:", "pick:", "where:k", "where:=a", "nope", "", "pick:a b"] {
        assert!(Selector::parse(&format!("src|{bad}"), "b").is_err(), "{bad}");
    }
    assert!(Selector::parse(&format!("src|where:k={}", "x".repeat(81)), "b").is_err());
    assert!(Selector::parse(&format!("src|where:k={}", "x".repeat(80)), "b").is_ok());
    // A selector's text is its normal form.
    let mut r = Rng(7);
    for _ in 0..2_000 {
        let s = a_selector(&mut r);
        assert_eq!(Selector::parse(&s.to_string(), "b").unwrap(), s);
    }
}

// ── A cut input gives the whole input's answer, or none ───────────────────

/// `cut` is the decoded input's answer and `whole` the whole input's: a
/// value only if the whole has one, the same `n of m`, and the same value
/// as far as its extent says it holds.
fn same_or_none(cut: &Answer, whole: &Answer, why: &dyn Fn() -> String) -> bool {
    let Answer::Got(g) = cut else { return false };
    let Answer::Got(w) = whole else { panic!("a value where the whole has none: {}", why()) };
    assert_eq!(g.omitted, w.omitted, "n of m: {}", why());
    assert_eq!(w.extent, Extent::Whole, "{}", why());
    let items = |t: &Tree| match t {
        Tree::Arr(a) => a.items.clone(),
        other => panic!("not an array: {other:?}: {}", why()),
    };
    match g.extent {
        Extent::Whole => assert_eq!(g.value, w.value, "{}", why()),
        Extent::Cut { len } => {
            let (gi, wi) = (items(&g.value), items(&w.value));
            assert_eq!(wi.len(), len, "the true length: {}", why());
            assert!(gi.len() < len && gi[..] == wi[..gi.len()], "a cut is the whole's start: {}", why());
        }
        Extent::Prefix { .. } => {
            let (gi, wi) = (items(&g.value), items(&w.value));
            assert!(gi.len() <= wi.len() && gi[..] == wi[..gi.len()], "a prefix is the whole's start: {}", why());
        }
    }
    true
}

fn shapes() -> Vec<Shape> {
    let row = RowShape {
        fields: vec![("a".into(), "k".into(), 10), ("b".into(), "n".into(), 10), ("c".into(), "0".into(), 10)],
        state: Some(("t".into(), ListState::ALL, "neutral", [("a".to_string(), "ok".to_string())].into())),
    };
    vec![
        Shape::Start { cap: 3, row },
        Shape::End { cap: 3, elem: Elem::Number },
        Shape::End { cap: 2, elem: Elem::Label { max: 4 } },
        Shape::End { cap: 4, elem: Elem::Line { max: 30 } },
        Shape::Number,
        Shape::Text { max: 20, lines: Lines::Single },
        Shape::Markdown { bytes: 20 },
        Shape::Value { max: 24 },
        Shape::State { words: ListState::ALL, neutral: "neutral", map: BTreeMap::new() },
    ]
}

/// Whether every number the whole holds past the cut is far from f64's
/// limit (under 1e300).
fn finite_past(cut: &Tree, whole: &Tree) -> bool {
    match (cut, whole) {
        (Tree::Arr(c), Tree::Arr(w)) => {
            c.items.iter().zip(&w.items).all(|(c, w)| finite_past(c, w)) && w.items[c.items.len()..].iter().all(small)
        }
        (Tree::Obj(c), Tree::Obj(w)) => c.values().zip(w.values()).all(|(c, w)| finite_past(c, w)),
        _ => true,
    }
}

fn small(t: &Tree) -> bool {
    match t {
        Tree::Num(x) => x.abs() < 1e300,
        Tree::Arr(a) => a.items.iter().all(small),
        Tree::Obj(o) => o.values().all(small),
        _ => true,
    }
}

/// A fit of the cut input's answer is the whole's, or says what it isn't.
fn fits_same_or_none(cut: &Answer, whole: &Answer, shape: &Shape, why: &dyn Fn() -> String) -> bool {
    let Ok((f, om)) = fit(cut, shape) else { return false };
    let Ok((w, wom)) = fit(whole, shape) else { panic!("a fitted value where the whole has none: {}", why()) };
    assert_eq!(om, wom, "n of m: {}", why());
    match (&f, &w) {
        (Fitted::Rows { rows, more }, Fitted::Rows { rows: wrows, more: wmore }) => match more {
            More::Unknown => assert!(rows.len() <= wrows.len() && rows[..] == wrows[..rows.len()], "{}", why()),
            known => {
                assert_eq!(rows, wrows, "{}", why());
                assert_eq!(known, wmore, "{}", why());
            }
        },
        _ => assert_eq!(f, w, "{}", why()),
    }
    true
}

#[test]
fn a_cut_input_gives_the_whole_answer_or_none() {
    let mut r = Rng(0xc07_1e55);
    let folder = folder();
    let ctx = Ctx { folder: &folder };
    let shapes = shapes();
    let (mut done, mut cut_inputs, mut values, mut from_cut, mut prefixes, mut omitted, mut fitted) = (0, 0, 0, 0, 0, 0, 0);
    // Per op and per shape: values a cut input gave (R1a-P3-2), so no op
    // or shape can become one that always refuses with the floors held.
    let mut by_op: BTreeMap<&str, usize> = OP_NAMES.iter().map(|n| (*n, 0)).collect();
    let mut by_shape = vec![0usize; shapes.len()];
    // Values from cut inputs whose whole holds a number near f64's limit
    // past the cut, after an acc; and the whole's answers too large.
    let (mut big_past_cut, mut too_large) = (0, 0);
    while done < cases(30_000) {
        let d = 1 + r.below(3);
        let v = a_value(&mut r, d);
        let text = v.to_string();
        let caps = small_caps(1 + r.below(6));
        let cut = decode(&text, &caps).expect("decodes").tree;
        if !cut.has_cut() && !r.chance(8) {
            continue;
        }
        done += 1;
        cut_inputs += usize::from(cut.has_cut());
        let whole = from_value(&v);
        let sel = a_selector(&mut r);
        let a = eval(&sel, &cut, &ctx).answer;
        let w = eval(&sel, &whole, &ctx).answer;
        let why = || format!("{sel} on {text} (elements {})", caps.elements);
        too_large += usize::from(w == Answer::Miss(Miss::NotFinite));
        if same_or_none(&a, &w, &why) {
            values += 1;
            let acc = sel.ops.contains(&Op::Acc);
            big_past_cut += usize::from(acc && cut.has_cut() && !finite_past(&cut, &whole));
            if cut.has_cut() {
                for op in &sel.ops {
                    *by_op.get_mut(op_name(op)).unwrap() += 1;
                }
            }
            if let Answer::Got(Got { extent, omitted: om, .. }) = &a {
                from_cut += usize::from(*extent != Extent::Whole);
                prefixes += usize::from(matches!(extent, Extent::Prefix { .. }));
                omitted += usize::from(om.is_some());
            }
        }
        for (i, s) in shapes.iter().enumerate() {
            let ok = fits_same_or_none(&a, &w, s, &|| format!("{} as {s:?}", why()));
            fitted += usize::from(ok);
            by_shape[i] += usize::from(ok && cut.has_cut());
        }
    }
    println!(
        "a_cut_input_gives_the_whole_answer_or_none: {done} cases ({cut_inputs} cut inputs), {values} values \
         ({from_cut} cut or prefix, {prefixes} prefixes, {omitted} with n of m), {fitted} fitted; \
         from cut inputs, by op {by_op:?}, by shape {by_shape:?}; {big_past_cut} after an acc with a \
         number near f64's limit past the cut, {too_large} too large"
    );
    assert!(big_past_cut > cases(50) && too_large > cases(80), "the overflow class: {big_past_cut} {too_large}");
    // An aggregate of a cut input is a value only where something before
    // it made the whole's answer known, so these floors are low; each is
    // above none.
    for (op, n) in &by_op {
        assert!(*n > cases(10), "{op}: {n} values from cut inputs");
    }
    for (s, n) in shapes.iter().zip(&by_shape) {
        assert!(*n > cases(10), "{s:?}: {n} fits from cut inputs");
    }
    assert!(
        cut_inputs > cases(25_000)
            && values > cases(4_000)
            && from_cut > cases(1_000)
            && prefixes > cases(250)
            && omitted > cases(200)
            && fitted > cases(10_000)
    );
}

// ── §3.4's two 10,000-element fixtures ────────────────────────────────────

fn answer(text: &str, sel: &str) -> Answer {
    let tree = decode(text, &Caps::SOURCE).expect("decodes").tree;
    eval(&Selector::parse(sel, "b").unwrap(), &tree, &Ctx::default()).answer
}

fn whole_answer(v: &Value, sel: &str) -> Answer {
    eval(&Selector::parse(sel, "b").unwrap(), &from_value(v), &Ctx::default()).answer
}

fn exceeds(a: &Answer) -> bool {
    matches!(a, Answer::Miss(Miss::Exceeds { .. }))
}

/// "A valid array of 10,000 numbers whose second half changes its sum."
#[test]
fn ten_thousand_numbers_whose_second_half_changes_the_sum() {
    let v = Value::Array((0..10_000).map(|i| json!(if i < 5_000 { 1 } else { 3 })).collect());
    let text = v.to_string();
    assert!(text.len() < 256 * 1024, "a valid source value");
    let d = decode(&text, &Caps::SOURCE).unwrap();
    let Tree::Arr(a) = &d.tree else { panic!() };
    assert_eq!((a.items.len(), a.len), (5_000, 10_000));
    assert!(d.charge <= Caps::SOURCE.charge && d.nodes == 5_001);
    // The sum over the half built is 5,000; the whole's is 20,000. Neither
    // is given: no value.
    assert_eq!(whole_answer(&v, "s|sum"), Answer::Got(Got { value: Tree::Num(20_000.0), extent: Extent::Whole, omitted: None }));
    for sel in ["s|sum", "s|avg", "s|min", "s|max", "s|last", "s|tail:3", "s|.5000", "s|.9999", "s|acc", "s|acc|last", "s|acc|.5000"] {
        assert!(exceeds(&answer(&text, sel)), "{sel}: {:?}", answer(&text, sel));
    }
    assert_eq!(
        answer(&text, "s|sum"),
        Answer::Miss(Miss::Exceeds { len: 10_000, read: 5_000 }),
        "and it says so: input exceeds limit (10,000 elements, 5,000 read)"
    );
    assert_eq!(Miss::Exceeds { len: 10_000, read: 5_000 }.to_string(), "input exceeds limit (10,000 elements, 5,000 read)");
    // What the start proves is given.
    let num = |x: f64| Answer::Got(Got { value: Tree::Num(x), extent: Extent::Whole, omitted: None });
    assert_eq!(answer(&text, "s|count"), num(10_000.0));
    assert_eq!(answer(&text, "s|first"), num(1.0));
    assert_eq!(answer(&text, "s|.4999"), num(1.0));
    assert_eq!(answer(&text, "s|head:3|sum"), num(3.0));
    // acc's first totals read only the start (R1a-P3-1).
    assert_eq!(answer(&text, "s|acc|first"), num(1.0));
    assert_eq!(answer(&text, "s|acc|.3"), num(4.0));
    assert_eq!(answer(&text, "s|acc|.4999"), num(5_000.0));
    assert_eq!(
        answer(&text, "s|acc|head:3"),
        Answer::Got(Got { value: from_value(&json!([1, 2, 3])), extent: Extent::Whole, omitted: None })
    );
}

/// "10,000 objects whose first 5,000 hold two matches and whose rest hold
/// many."
#[test]
fn ten_thousand_objects_with_two_matches_read_and_many_not() {
    let v = Value::Array(
        (0..10_000)
            .map(|i| {
                let k = if i == 7 || i == 4_000 || (i >= 5_000 && i % 3 == 0) { "v" } else { "w" };
                json!({"k": k, "n": i})
            })
            .collect(),
    );
    let text = v.to_string();
    assert!(text.len() < 256 * 1024 && decode(&text, &Caps::SOURCE).is_ok());
    // `where:k=v|head:10`, `…|count`, `…|.5` and `…|pick:n|sum` give no value.
    for sel in ["s|where:k=v|head:10", "s|where:k=v|count", "s|where:k=v|.5", "s|where:k=v|pick:n|sum"] {
        assert!(exceeds(&answer(&text, sel)), "{sel}: {:?}", answer(&text, sel));
        assert!(matches!(whole_answer(&v, sel), Answer::Got(_)), "the whole has one: {sel}");
    }
    // `…|first` and `…|head:2` give the true ones.
    let first = answer(&text, "s|where:k=v|first");
    assert_eq!(first, whole_answer(&v, "s|where:k=v|first"));
    assert_eq!(first, Answer::Got(Got { value: from_value(&json!({"k":"v","n":7})), extent: Extent::Whole, omitted: None }));
    let two = answer(&text, "s|where:k=v|head:2");
    assert_eq!(two, whole_answer(&v, "s|where:k=v|head:2"));
    assert_eq!(
        two,
        Answer::Got(Got { value: from_value(&json!([{"k":"v","n":7},{"k":"v","n":4000}])), extent: Extent::Whole, omitted: None })
    );
    assert_eq!(answer(&text, "s|where:k=v|.1"), whole_answer(&v, "s|where:k=v|.1"));
    // The filter alone is an incomplete prefix: drawn at a start path with
    // `+ more`, never at an end path.
    let prefix = answer(&text, "s|where:k=v");
    assert!(matches!(prefix, Answer::Got(Got { extent: Extent::Prefix { len: 10_000, read: 5_000 }, .. })), "{prefix:?}");
    let row = RowShape { fields: vec![("n".into(), "n".into(), 10)], state: None };
    match fit(&prefix, &Shape::Start { cap: 200, row }) {
        Ok((Fitted::Rows { rows, more: More::Unknown }, None)) => assert_eq!(rows.len(), 2),
        other => panic!("{other:?}"),
    }
    assert!(fit(&prefix, &Shape::End { cap: 240, elem: Elem::Number }).is_err());
}

#[test]
fn an_aggregate_says_what_it_left_out() {
    let v = json!([{"c": 1.5}, {"c": null}, {"c": 2}, {}, {"c": "x"}]);
    let a = whole_answer(&v, "s|pick:c|sum");
    assert_eq!(a, Answer::Got(Got { value: Tree::Num(3.5), extent: Extent::Whole, omitted: Some(Omitted { n: 2, m: 5 }) }));
    let (f, om) = fit(&a, &Shape::Value { max: 24 }).unwrap();
    assert_eq!(om, Some(Omitted { n: 2, m: 5 }));
    assert_eq!(f, Fitted::Cell(cards_spec::page::fit::Cell::Num(3.5)));
    // With no number at all, there is no value.
    assert_eq!(whole_answer(&json!([null, "x"]), "s|sum"), Answer::Miss(Miss::NoNumber));
    // It carries through later steps.
    assert!(matches!(whole_answer(&json!([1, null, 2]), "s|acc|last"), Answer::Got(Got { omitted: Some(Omitted { n: 2, m: 3 }), .. })));
    // A pick with gaps is not an aggregate; if none has the key, no value.
    assert_eq!(whole_answer(&json!([{"a":1}]), "s|pick:b"), Answer::Miss(Miss::NoElementHas("b".into())));
}

// ── A bound path never holds a typed value ────────────────────────────────

const CONV: &str = "20261203-212004-9f3a";
const CWD: &str = "/home/haseeb/Projects/synaps-desk";

fn actor() -> Actor {
    Actor { conv: Conv::parse(CONV).unwrap(), cwd_given: CWD.into(), at_ms: 1_796_350_000_000, random: [7; 8] }
}

fn owner() -> Owner {
    Owner { conv: Conv::parse(CONV).unwrap(), cwd: CWD.into(), cwd_given: CWD.into() }
}

fn inc() -> Inc {
    Inc::parse("pg-5b1e0c9a77d24f08a3c61e2d").unwrap()
}

fn create(input: &Value) -> Result<Page, String> {
    match parse_call(input, &Offer::ALL).map_err(|e| e.to_string())? {
        Call::Change(ch) => {
            let d = Call::Change(ch.clone()).digest();
            Page::create(ch.page.clone(), inc(), owner(), &ch, d, &actor()).map_err(|e| e.to_string())
        }
        other => panic!("not a change: {other:?}"),
    }
}

fn change(page: &Page, input: &Value) -> Result<Page, String> {
    let mut input = input.clone();
    input["page"] = json!(page.id.as_str());
    input["base"] = json!(page.ver().to_string());
    match parse_call(&input, &Offer::ALL).map_err(|e| e.to_string())? {
        Call::Change(ch) => {
            let d = Call::Change(ch.clone()).digest();
            page.apply(&ch, d, &actor()).map(|a| a.page).map_err(|e| e.to_string())
        }
        other => panic!("not a change: {other:?}"),
    }
}

/// Bindable paths of the blocks the generator makes, and a typed value and
/// a selector for each.
const PATHS: [(&str, &str, &str); 17] = [
    ("st", "tiles.t1.value", "\"41\""),
    ("st", "tiles.t1.was", "\"38\""),
    ("st", "tiles.t1.state", "\"ok\""),
    ("st", "tiles.t1.series", "[1,2]"),
    ("st", "tiles.t2.value", "\"7\""),
    ("su", "text", "\"Porting\""),
    ("su", "detail", "\"3 of 7\""),
    ("su", "progress.n", "3"),
    ("su", "progress.of", "7"),
    ("su", "state", "\"done\""),
    ("ch", "x", "[\"a\",\"b\"]"),
    ("ch", "series.s1.points", "[1,null]"),
    ("ch", "marks.m1.y", "48"),
    ("md", "text", "\"Notes\""),
    ("ls", "items", "[{\"id\":\"i1\",\"label\":\"L\"}]"),
    ("tb", "rows", "[{\"id\":\"r1\",\"c\":\"1\"}]"),
    ("lg", "lines", "[\"l1\"]"),
];

/// The blocks the generator makes.
const BLOCKS: [&str; 7] = ["st", "su", "ch", "md", "ls", "tb", "lg"];

/// The paths a block needs, typed or bound.
const REQUIRED: [&str; 3] = ["tiles.t1.value", "tiles.t2.value", "text"];

fn a_put(r: &mut Rng, block: &str) -> Value {
    let paths: Vec<_> = PATHS.iter().filter(|(b, ..)| *b == block).collect();
    let mut bind = serde_json::Map::new();
    let mut typed: Vec<(&str, Value)> = Vec::new();
    for (_, p, v) in &paths {
        let x: Value = serde_json::from_str(v).unwrap();
        match r.below(4) {
            0 => {
                bind.insert(p.to_string(), json!(r.pick(&["a.k", "a|count", "b|first", "saved.f.x"])));
            }
            1 if r.chance(5) => {
                bind.insert(p.to_string(), json!("a.k"));
                typed.push((p, x));
            }
            1 | 2 => typed.push((p, x)),
            // A required path is typed or bound; progress's n and of go
            // together.
            _ if REQUIRED.contains(p) || p.starts_with("progress.") => typed.push((p, x)),
            _ => {}
        }
    }
    let get = |p: &str| typed.iter().find(|(q, _)| *q == p).map(|(_, v)| v.clone());
    let body = match block {
        "st" => {
            let tile = |id: &str| {
                let mut t = json!({"id": id, "label": id});
                for f in ["value", "was", "state", "series"] {
                    if let Some(v) = get(&format!("tiles.{id}.{f}")) {
                        t[f] = v;
                    }
                }
                t
            };
            json!({"tiles": [tile("t1"), tile("t2")]})
        }
        "su" => {
            let mut b = json!({});
            for f in ["text", "detail", "state"] {
                if let Some(v) = get(f) {
                    b[f] = v;
                }
            }
            let mut p = json!({});
            for f in ["n", "of"] {
                if let Some(v) = get(&format!("progress.{f}")) {
                    p[f] = v;
                }
            }
            b["progress"] = p;
            b
        }
        "md" | "ls" | "tb" | "lg" => {
            let field = match block {
                "md" => "text",
                "ls" => "items",
                "tb" => "rows",
                _ => "lines",
            };
            let mut b = if block == "tb" { json!({"columns": [{"id": "c", "label": "C"}]}) } else { json!({}) };
            if let Some(v) = get(field) {
                b[field] = v;
            }
            b
        }
        _ => {
            let mut s = json!({"id": "s1", "label": "S"});
            if let Some(v) = get("series.s1.points") {
                s["points"] = v;
            }
            let mut m = json!({"id": "m1", "label": "M"});
            if let Some(v) = get("marks.m1.y") {
                m["y"] = v;
            }
            let mut b = json!({"plot": "line", "series": [s], "marks": [m]});
            if let Some(v) = get("x") {
                b["x"] = v;
            }
            b
        }
    };
    let kind = match block {
        "st" => "stats",
        "su" => "status",
        "md" => "markdown",
        "ls" => "list",
        "tb" => "table",
        "lg" => "log",
        _ => "chart",
    };
    json!({"op": "put", "id": block, "kind": kind, "body": body, "bind": bind})
}

fn a_patch(r: &mut Rng, block: &str) -> Value {
    let paths: Vec<_> = PATHS.iter().filter(|(b, ..)| *b == block).collect();
    let mut set = serde_json::Map::new();
    let mut bind = serde_json::Map::new();
    for _ in 0..1 + r.below(3) {
        let (_, p, v) = *r.pick(&paths);
        match r.below(3) {
            0 => {
                set.insert(p.to_string(), serde_json::from_str(v).unwrap());
            }
            1 => {
                bind.insert(p.to_string(), json!("a.k"));
            }
            _ => {
                bind.insert(p.to_string(), Value::Null);
            }
        }
    }
    let mut op = json!({"op": "patch", "id": block});
    if !set.is_empty() {
        op["set"] = Value::Object(set);
    }
    if !bind.is_empty() {
        op["bind"] = Value::Object(bind);
    }
    op
}

fn no_bound_path_is_typed(page: &Page) {
    for b in &page.blocks {
        for p in b.bind.keys() {
            assert!(!b.body.typed_at(p), "{}.{p} is bound and typed", b.id);
        }
    }
    // And in the record as written, read without the crate's lookup: a
    // body path is fields by name and list items by id (§2.3).
    fn at<'v>(v: &'v Value, p: &str) -> Option<&'v Value> {
        let mut v = v;
        for seg in p.split('.') {
            v = match v {
                Value::Object(o) => o.get(seg)?,
                Value::Array(a) => a.iter().find(|e| e["id"] == seg)?,
                _ => return None,
            };
        }
        Some(v)
    }
    for b in page.to_value()["blocks"].as_array().unwrap() {
        for p in b.get("bind").and_then(Value::as_object).into_iter().flat_map(|m| m.keys()) {
            assert_eq!(at(&b["body"], p), None, "{}.{p}: the record types a bound path", b["id"]);
        }
    }
}

#[test]
fn a_bound_path_never_holds_a_typed_value() {
    let mut r = Rng(0xb0_57ed);
    let start = json!({"page": "p", "title": "P", "sources": {
        "a": {"from": "file", "path": "data/a.json"}, "b": {"from": "daemon", "what": "sessions"}}});
    let (mut accepted, mut refused, mut overlapping, mut calls) = (0, 0, 0, 0);
    let mut bound: BTreeMap<&str, usize> = BLOCKS.iter().map(|b| (*b, 0)).collect();
    for _ in 0..cases(600) {
        let mut page = create(&start).unwrap();
        for _ in 0..12 {
            calls += 1;
            let block = *r.pick(&BLOCKS);
            let exists = page.blocks.iter().any(|b| b.id.as_str() == block);
            let op = if exists && r.chance(2) { a_patch(&mut r, block) } else { a_put(&mut r, block) };
            // A put that types a path it binds is always refused.
            let overlap = op["op"] == "put"
                && op["bind"].as_object().unwrap().keys().any(|p| {
                    let v = serde_json::to_value(&op["body"]).unwrap();
                    cards_spec::page::kind::lookup(&v, p).is_some()
                });
            match change(&page, &json!({"ops": [op]})) {
                Ok(next) => {
                    assert!(!overlap, "a put that types a bound path was taken: {op}");
                    no_bound_path_is_typed(&next);
                    for b in &next.blocks {
                        *bound.get_mut(b.id.as_str()).unwrap() += b.bind.len();
                    }
                    let back = Page::parse(&next.to_value()).unwrap_or_else(|e| panic!("{e}: {}", next.to_value()));
                    assert_eq!(back, next, "a page reads back from its record");
                    accepted += 1;
                    page = next;
                }
                Err(e) => {
                    if overlap {
                        overlapping += 1;
                        assert!(e.contains("drop the typed value"), "{e}");
                    }
                    refused += 1;
                }
            }
        }
    }
    println!(
        "a_bound_path_never_holds_a_typed_value: {calls} calls, {accepted} taken, {refused} refused ({overlapping} typed a bound path); \
         bound paths seen by block {bound:?}"
    );
    assert!(accepted > cases(2_000) && overlapping > cases(300));
    for (b, n) in &bound {
        assert!(*n > cases(300), "{b}: {n} bound paths seen");
    }
}

#[test]
fn a_record_with_a_typed_bound_path_is_refused() {
    let page = create(&json!({"page":"p","title":"P","sources":{"a":{"from":"file","path":"data/a.json"}},
        "ops":[{"op":"put","id":"st","kind":"stats","body":{"tiles":[{"id":"t1","label":"T"}]},"bind":{"tiles.t1.value":"a.k"}}]}))
    .unwrap();
    let mut v = page.to_value();
    v["blocks"][0]["body"]["tiles"][0]["value"] = json!("41");
    let e = Page::parse(&v).unwrap_err().to_string();
    assert_eq!(e, "blocks[0]: tiles.t1.value is bound to a; drop the typed value (a bound value shows — until it is read)");
}

// ── A page inside its caps is inside its charge ───────────────────────────

/// The caps' sum: what the charge can be at most inside them.
const CAPS_SUM: usize = PAGE_MAX_BYTES + PAGE_MAX_NODES * NODE_CHARGE;

fn inside_caps(v: &Value) -> bool {
    page_caps(v, v.to_string().len()).is_ok()
}

#[test]
fn a_page_inside_its_caps_is_inside_its_charge() {
    const { assert!(CAPS_SUM <= PAGE_CHARGE_MAX) };
    // The worst shapes of §8.4, each at its caps.
    let n = PAGE_MAX_NODES - 1;
    let key_len = (PAGE_MAX_BYTES - 2) / n - 6;
    let mut worst = vec![
        ("8,000 one-character strings", Value::Array((0..n).map(|_| json!("a")).collect())),
        ("8,000 numbers", Value::Array((0..n).map(|i| json!(i)).collect())),
        ("one string of 128 KiB", json!("x".repeat(PAGE_MAX_BYTES - 2))),
        ("objects of one short key each", Value::Array((0..n / 2).map(|i| json!({format!("{i:04}"): 0})).collect())),
        ("8,000 nodes of long keys", Value::Object((0..n).map(|i| (format!("{i:0width$}", width = key_len), json!(""))).collect())),
    ];
    let mut nested = json!("x");
    for _ in 0..PAGE_MAX_DEPTH - 1 {
        nested = json!([nested]);
    }
    worst.push(("nested 12 deep", nested));
    for (what, v) in &worst {
        let (b, n) = (v.to_string().len(), nodes(v));
        assert!(inside_caps(v), "{what}: {b} bytes, {n} nodes");
        let c = value_charge(v);
        println!("{what}: {b} bytes, {n} nodes, charge {c}");
        assert!(c <= b + n * NODE_CHARGE && c <= PAGE_CHARGE_MAX, "{what}: {c}");
    }
    // Random values: inside the caps is inside the charge, and the charge is
    // never more than the bytes and 48 a node.
    let mut r = Rng(0xca95);
    let mut inside = 0;
    for _ in 0..cases(1_500) {
        let d = 1 + r.below(PAGE_MAX_DEPTH);
        let v = a_big_value(&mut r, d);
        let (b, n, c) = (v.to_string().len(), nodes(&v), value_charge(&v));
        assert!(c <= b + n * NODE_CHARGE, "{c} > {b} + {n}×48");
        if inside_caps(&v) {
            inside += 1;
            assert!(c <= PAGE_CHARGE_MAX);
        }
    }
    println!("a_page_inside_its_caps_is_inside_its_charge: {} random values, {inside} inside the caps", cases(1_500));
    assert!(inside > cases(500));
}

/// A value of at most about 12,000 nodes, up to `depth` deep: wide
/// arrays, objects of long keys, long strings and numbers.
fn a_big_value(r: &mut Rng, depth: usize) -> Value {
    let mut budget = 1 + r.below(12_000);
    big(r, depth, &mut budget)
}

/// Each container takes its children from the budget before it makes
/// them: a value has at most its budget's nodes, and one more.
fn big(r: &mut Rng, depth: usize, budget: &mut usize) -> Value {
    if depth <= 1 || *budget == 0 || r.chance(5) {
        return match r.below(4) {
            0 => json!("é".repeat(r.below(40))),
            1 => json!(r.next() as f64 / 7.0),
            2 => Value::Null,
            _ => json!(r.chance(2)),
        };
    }
    let n = if r.chance(3) { r.below(900) } else { r.below(8) }.min(*budget);
    *budget -= n;
    if r.chance(2) {
        Value::Array((0..n).map(|_| big(r, depth - 1, budget)).collect())
    } else {
        Value::Object((0..n).map(|i| (format!("k{i}{}", "_".repeat(r.below(12))), big(r, depth - 1, budget))).collect())
    }
}

#[test]
fn a_source_inside_its_caps_is_inside_its_charge() {
    let mut r = Rng(0x50_42ce);
    let (mut read, mut most) = (0, 0);
    for _ in 0..cases(2_000) {
        let d = 1 + r.below(10);
        let v = a_big_value(&mut r, d);
        if let Ok(d) = decode(&v.to_string(), &Caps::SOURCE) {
            assert!(d.charge <= Caps::SOURCE.charge && d.nodes <= Caps::SOURCE.nodes);
            assert_eq!(d.charge, d.tree.charge());
            assert_eq!(d.nodes, d.tree.nodes());
            read += 1;
            most = most.max(d.charge);
        }
    }
    // Its own floor (R1a-P3-2): the property held over values that read.
    println!("a_source_inside_its_caps_is_inside_its_charge: {} values, {read} read, most charged {most}", cases(2_000));
    assert!(read > cases(1_500), "{read}");
    // The caps' sum: 16,000 nodes and 256 KiB of strings is under 1 MiB.
    const { assert!(Caps::SOURCE.nodes * NODE_CHARGE + Caps::SOURCE.bytes <= Caps::SOURCE.charge) };
    // Past a cap, the read fails whole.
    let deep = (0..17).fold(json!(1), |v, _| json!([v]));
    assert!(decode(&deep.to_string(), &Caps::SOURCE).unwrap_err().to_string().contains("nested deeper than 16"));
    let many = Value::Array((0..4).map(|_| Value::Array((0..4_100).map(|_| json!(0)).collect())).collect());
    assert_eq!(decode(&many.to_string(), &Caps::SOURCE).unwrap_err().to_string(), "too large to fit: more than 16,000 values");
    assert!(decode(&format!("\"{}\"", "x".repeat(256 * 1024)), &Caps::SOURCE).is_err());
}

#[test]
fn random_pages_inside_their_caps_are_inside_their_charge() {
    let mut r = Rng(0x9a9e);
    let mut checked = 0;
    for _ in 0..cases(60) {
        let mut page = create(&json!({"page":"p","title":"P","sources":{"a":{"from":"file","path":"data/a.json"}}})).unwrap();
        for i in 0..24 {
            let lines: Vec<String> = (0..1 + r.below(100)).map(|_| "é".repeat(r.below(120))).collect();
            let op = match r.below(3) {
                0 => json!({"op":"put","id":format!("b{i}"),"kind":"log","body":{"lines":lines}}),
                1 => json!({"op":"put","id":format!("b{i}"),"kind":"chart","body":{"plot":"bars",
                    "series":(0..4).map(|s| json!({"id":format!("s{s}"),"label":"S","points":(0..240).map(|p| p % 7).collect::<Vec<_>>()})).collect::<Vec<_>>()}}),
                _ => json!({"op":"put","id":format!("b{i}"),"kind":"markdown","body":{"text":"x".repeat(1 + r.below(15_000))}}),
            };
            match change(&page, &json!({"ops":[op]})) {
                Ok(p) => {
                    assert!(charge(&p) <= PAGE_CHARGE_MAX, "{}", charge(&p));
                    checked += 1;
                    page = p;
                }
                Err(e) => assert!(e.starts_with("page: would be"), "{e}"),
            }
        }
    }
    println!("random_pages_inside_their_caps_are_inside_their_charge: {checked} pages");
    assert!(checked > cases(1_000));
}

// ── Round 2: regressions at the public boundaries (Shady, R1a) ────────────

/// A page with one block of each kind a slot can be bound in, typed.
fn a_page_of_every_bindable_kind() -> Page {
    create(&json!({"page":"p","title":"P","sources":{"a":{"from":"file","path":"data/a.json"}},"ops":[
        {"op":"put","id":"md","kind":"markdown","body":{"text":"x"}},
        {"op":"put","id":"st","kind":"stats","body":{"tiles":[{"id":"t","label":"T","value":"1"}]}},
        {"op":"put","id":"ls","kind":"list","body":{"items":[]}},
        {"op":"put","id":"tb","kind":"table","body":{"columns":(0..8).map(|i| json!({"id":format!("c{i}"),"label":"C","key":"v"})).collect::<Vec<_>>(),"rows":[]}},
        {"op":"put","id":"ch","kind":"chart","body":{"plot":"line","series":[{"id":"s","label":"S","points":[]}]}},
        {"op":"put","id":"lg","kind":"log","body":{"lines":[]}}]}))
    .unwrap()
}

/// The shape of `path` on block `id`, as the page says it.
fn shape_of(page: &Page, id: &str, path: &str) -> Shape {
    page.blocks.iter().find(|b| b.id.as_str() == id).unwrap().body.shape(path).unwrap()
}

#[test]
fn bound_markdown_is_drawn_inside_64_kib_of_utf8() {
    // R1a-P2-3: the drawn cap counted characters.
    let page = a_page_of_every_bindable_kind();
    let shape = shape_of(&page, "md", "text");
    let drawn = |s: String| {
        let text = serde_json::to_string(&s).unwrap();
        match fit(&answer(&text, "s"), &shape) {
            Ok((Fitted::Text(t), None)) => t,
            other => panic!("{other:?}"),
        }
    };
    const MAX: usize = 64 * 1024;
    for c in ['a', 'é', '€', '😀'] {
        let at = MAX / c.len_utf8();
        let whole = c.to_string().repeat(at);
        assert_eq!(drawn(whole.clone()), whole, "{c} at the bound");
        let over = drawn(c.to_string().repeat(at + 1));
        assert!(over.len() <= MAX && over.ends_with('…'), "{c} past it: {} bytes", over.len());
        assert!(over.len() + c.len_utf8() + '…'.len_utf8() > MAX, "{c}: cut no shorter than it must be");
    }
    // Shady's: 40,000 é is a legal source, 80,000 bytes.
    assert!(drawn("é".repeat(40_000)).len() <= MAX);
    // Lines are kept; the cut is after sanitizing.
    assert_eq!(drawn("a\nb\u{0}c".into()), "a\nbc");
    // A scalar reads as text; null and containers don't fit.
    assert_eq!(fit(&answer("2.50", "s"), &shape), Ok((Fitted::Text("2.5".into()), None)));
    assert_eq!(fit(&answer("true", "s"), &shape), Ok((Fitted::Text("true".into()), None)));
    assert_eq!(fit(&answer("null", "s"), &shape), Err(NoFit::Wrong("null")));
    assert_eq!(fit(&answer("[1]", "s"), &shape), Err(NoFit::Wrong("not text")));
}

#[test]
fn a_last_good_value_keeps_what_it_left_out() {
    // R1a-P2-1: a last good value kept only what it drew.
    use cards_spec::page::health::{Drawn, Slot, slot};
    let two_of_three = Some(Omitted { n: 2, m: 3 });
    // Whole, and after a bounded selection from a cut input.
    let cut: Vec<Value> = [json!(1), Value::Null, json!(2)].into_iter().chain((0..6_000).map(|_| json!(5))).collect();
    for (text, sel) in [("[1,null,2]".to_string(), "s|sum"), (Value::Array(cut).to_string(), "s|head:3|sum")] {
        let live = fit(&answer(&text, sel), &Shape::Number);
        assert_eq!(live, Ok((Fitted::Num(3.0), two_of_three)), "{sel}");
        assert_eq!(slot(Drawn::Live, Some(&live), None), Slot::Value(Fitted::Num(3.0), two_of_three));
        // Live, then a failed read: each state that draws the last good
        // value draws it with its n of m.
        let good = live.clone().unwrap();
        let failed = fit(&answer("{}", sel), &Shape::Number);
        assert!(failed.is_err());
        for d in [Drawn::Failed, Drawn::Stale, Drawn::Off, Drawn::Held] {
            for now in [Some(&failed), None] {
                assert_eq!(slot(d, now, Some(&good)), Slot::LastGood(Fitted::Num(3.0), two_of_three), "{d:?}");
            }
        }
        // Recovered: the new read, with its own n of m (none).
        let next = fit(&answer("[4,5]", "s|sum"), &Shape::Number);
        assert_eq!(slot(Drawn::Live, Some(&next), Some(&good)), Slot::Value(Fitted::Num(9.0), None));
        assert_eq!(slot(Drawn::Live, Some(&failed), Some(&good)), Slot::NoFit(failed.clone().unwrap_err()));
    }
}

#[test]
fn a_repeated_key_is_refused_wherever_the_cut_lands() {
    // R1a-P2-7: an object past the element cap was read with its keys
    // unchecked.
    use cards_spec::page::tree::DecodeError;
    let one = Caps { elements: 1, ..Caps::NONE };
    let twice = |r: Result<_, DecodeError>| matches!(r, Err(DecodeError::NotJson(ref e)) if e.contains("is given twice"));
    for text in [
        r#"[0,{"a":1,"a":2}]"#,
        r#"[0,{"a":1,"\u0061":2}]"#,
        r#"[0,{"\u0061":1,"a":2}]"#,
        r#"[0,{"é":1,"\u00e9":2}]"#,
        r#"[0,[{"b":{"a":1,"a":2}}]]"#,
        r#"[0,{"x":{"a":1},"y":{"a":1,"b":[{"c":1,"d":2,"c":3}]}}]"#,
        r#"[0,{"a":{"b":1},"c":2,"a":3}]"#,
    ] {
        assert!(twice(decode(text, &Caps::NONE)), "{text}, whole");
        assert!(twice(decode(text, &one)), "{text}, cut");
    }
    // Keys that differ, or repeat only in different objects, read either
    // way.
    for text in [
        r#"[0,{"a":1,"b":2}]"#,
        r#"[0,{"a":1},{"a":2}]"#,
        r#"[0,{"a":{"a":1}}]"#,
        r#"[0,{"a":1,"\u0062":2,"":3}]"#,
        r#"[0,{"x":{"a":1},"y":{"a":1}}]"#,
    ] {
        assert!(decode(text, &one).is_ok(), "{text}, cut");
        assert!(decode(text, &Caps::NONE).is_ok(), "{text}, whole");
    }
    // The keys held are charged until their object ends: 16 bytes and
    // the key's own. A charge cap they pass refuses the decode; the value's
    // charge is what was built.
    let built = 2 * NODE_CHARGE;
    // At its most: the outer object's two keys, and the inner one's.
    let held = 2 * 16 + "ab".len() + "c".len() + 16 + "z".len();
    let text = r#"[0,{"ab":{"c":1},"\u0063":[{"z":0}]}]"#;
    assert_eq!(decode(text, &one).unwrap().charge, built);
    assert_eq!(decode(text, &Caps { charge: built + held, ..one }).unwrap().charge, built);
    assert_eq!(decode(text, &Caps { charge: built + held - 1, ..one }), Err(DecodeError::TooLarge("bytes charged", built + held - 1)));
    let deep = r#"[0,{"ab":{"cd":{"e":1}}}]"#;
    let nested = 3 * 16 + 5;
    assert!(decode(deep, &Caps { charge: built + nested, ..one }).is_ok());
    assert!(decode(deep, &Caps { charge: built + nested - 1, ..one }).is_err());
    let after = r#"[0,{"ab":1},{"cd":1}]"#;
    assert!(decode(after, &Caps { charge: built + 16 + 2, ..one }).is_ok(), "released at each object's end");
    // Under a source's caps: 5,000 zeroes, then the object. It is no
    // value, not a healthy count of 5,001.
    let text = format!("[{}{{\"a\":1,\"a\":2}}]", "0,".repeat(5_000));
    assert!(twice(decode(&text, &Caps::SOURCE)));
    let fine = format!("[{}{{\"a\":1,\"b\":2}}]", "0,".repeat(5_000));
    assert_eq!(answer(&fine, "s|count"), Answer::Got(Got { value: Tree::Num(5_001.0), extent: Extent::Whole, omitted: None }));
}

/// Each fit's charge, and the sum.
fn charges(goods: &[(Fitted, Option<Omitted>)]) -> (Vec<usize>, usize) {
    let each: Vec<usize> = goods.iter().map(|g| g.0.charge()).collect();
    let sum = each.iter().sum();
    (each, sum)
}

/// `budget` over a page's fits, as the desk holds them.
fn budgeted(goods: &mut [(Fitted, Option<Omitted>)]) -> usize {
    let mut refs: Vec<&mut Fitted> = goods.iter_mut().map(|g| &mut g.0).collect();
    cards_spec::page::fit::budget(&mut refs)
}

/// `cut` is `whole` trimmed by the budget: the same start (a start path)
/// or end (an end path, a text), what it says it left out counted, and its
/// n of m as it was.
fn trimmed_from(cut: &(Fitted, Option<Omitted>), whole: &(Fitted, Option<Omitted>)) {
    assert_eq!(cut.1, whole.1, "n of m kept");
    match (&cut.0, &whole.0) {
        (Fitted::Rows { rows: a, more: ma }, Fitted::Rows { rows: b, more: mb }) => {
            assert_eq!(a[..], b[..a.len()]);
            let gone = b.len() - a.len();
            let want = match mb {
                More::None if gone == 0 => More::None,
                More::None => More::Known(gone),
                More::Known(n) => More::Known(n + gone),
                More::Unknown => More::Unknown,
            };
            assert_eq!(*ma, want);
        }
        (Fitted::Numbers { xs: a, earlier: ea }, Fitted::Numbers { xs: b, earlier: eb }) => {
            assert_eq!(a[..], b[b.len() - a.len()..]);
            assert_eq!(*ea, eb + b.len() - a.len());
        }
        (Fitted::Texts { xs: a, earlier: ea }, Fitted::Texts { xs: b, earlier: eb }) => {
            assert_eq!(a[..], b[b.len() - a.len()..]);
            assert_eq!(*ea, eb + b.len() - a.len());
        }
        (Fitted::Text(a), Fitted::Text(b)) if a != b => {
            let kept = a.strip_suffix('…').expect("a cut text ends in …");
            assert!(b.starts_with(kept) && kept.len() < b.len());
        }
        (a, b) => assert_eq!(a, b, "untouched"),
    }
}

#[test]
fn a_pages_fitted_values_stay_inside_512_kib() {
    // R1a-P2-2: FITTED_MAX was a constant nothing held a page to.
    use cards_spec::page::FITTED_MAX;
    let page = a_page_of_every_bindable_kind();
    // Shady's: 500 objects of a 120-byte `v`, a table of 8 columns each
    // reading `v`. A source well inside its caps; one fit past the page's
    // budget alone.
    let rows: Vec<Value> = (0..500).map(|_| json!({"v": "x".repeat(120)})).collect();
    let text = Value::Array(rows).to_string();
    let d = decode(&text, &Caps::SOURCE).unwrap();
    assert_eq!((text.len(), d.nodes, d.charge), (64_501, 1_001, 108_548));
    let table = fit(&answer(&text, "s"), &shape_of(&page, "tb", "rows")).unwrap();
    assert_eq!(table.0.charge(), 560_048);
    let mut one = vec![table.clone()];
    let total = budgeted(&mut one);
    assert!(total <= FITTED_MAX && total == charges(&one).1, "{total}");
    trimmed_from(&one[0], &table);
    let Fitted::Rows { rows, more } = &one[0].0 else { panic!() };
    assert!(rows.len() >= 450 && *more == More::Known(500 - rows.len()), "{} {more:?}", rows.len());

    // One source under several names and slots (aliases): each slot is its
    // own fitted copy, and the page's sum is held.
    let lines: Vec<Value> = (0..600).map(|i| json!({"v": format!("{i:04}{}", "é".repeat(118)), "n": i})).collect();
    let text = Value::Array(lines).to_string();
    let slots = [
        ("tb", "rows", "s"),
        ("ls", "items", "s"),
        ("lg", "lines", "s|pick:v"),
        ("ch", "x", "s|pick:v"),
        ("ch", "series.s.points", "s|pick:n"),
        ("st", "tiles.t.series", "s|pick:n"),
        ("md", "text", "s.0.v"),
        ("st", "tiles.t.value", "s|pick:n|sum"),
    ];
    let whole: Vec<(Fitted, Option<Omitted>)> =
        slots.iter().map(|(b, p, sel)| fit(&answer(&text, sel), &shape_of(&page, b, p)).unwrap()).collect();
    for k in [1, 2, 3, 4] {
        let mut goods: Vec<_> = (0..k).flat_map(|_| whole.clone()).collect();
        let before = charges(&goods).1;
        let total = budgeted(&mut goods);
        assert!(total <= FITTED_MAX, "{k}: {total}");
        if before <= FITTED_MAX {
            assert_eq!(goods, (0..k).flat_map(|_| whole.clone()).collect::<Vec<_>>(), "inside, untouched");
        }
        for (i, g) in goods.iter().enumerate() {
            trimmed_from(g, &whole[i % whole.len()]);
        }
        // The same order or another, the same values; and once is enough.
        let mut again = goods.clone();
        assert_eq!(budgeted(&mut again), total);
        assert_eq!(again, goods, "idempotent");
        let mut rev: Vec<_> = (0..k).flat_map(|_| whole.clone()).rev().collect();
        budgeted(&mut rev);
        rev.reverse();
        assert_eq!(rev, goods, "order doesn't matter");
    }

    // Inside the budget, nothing changes.
    let small: Vec<_> = slots.iter().map(|(b, p, sel)| fit(&answer("[{\"v\":\"a\",\"n\":1}]", sel), &shape_of(&page, b, p))).collect();
    let mut small: Vec<_> = small.into_iter().map(Result::unwrap).collect();
    let was = small.clone();
    assert_eq!(budgeted(&mut small), charges(&was).1);
    assert_eq!(small, was);

    // Every slot a page can bind at its largest: 24 bound markdowns of
    // 64 KiB and 8 more paths, 32 in all.
    let big = fit(&answer(&serde_json::to_string(&"😀".repeat(20_000)).unwrap(), "s"), &shape_of(&page, "md", "text")).unwrap();
    let mut goods: Vec<_> = (0..24).map(|_| big.clone()).chain(whole.iter().cloned()).collect();
    assert_eq!(goods.len(), 32);
    let total = budgeted(&mut goods);
    assert!(total <= FITTED_MAX);
    for (i, g) in goods.iter().enumerate() {
        trimmed_from(g, if i < 24 { &big } else { &whole[i - 24] });
    }
    let Fitted::Text(t) = &goods[0].0 else { panic!() };
    println!(
        "a_pages_fitted_values_stay_inside_512_kib: 32 slots, {} bytes charged before, {total} after; each markdown {} bytes",
        charges(&(0..24).map(|_| big.clone()).chain(whole.iter().cloned()).collect::<Vec<_>>()).1,
        t.len()
    );
}

#[test]
fn acc_of_a_cut_input_gives_its_first_totals() {
    // R1a-P3-1: §3.4's table gives acc of a cut array "the same, still
    // cut". Its n of m is over the elements its totals read: a step that
    // keeps the first totals keeps theirs, known from the start.
    let v: Vec<Value> = [json!(1), Value::Null, json!(2), json!("x")].into_iter().chain((0..9_996).map(|i| json!(i % 5))).collect();
    let whole = Value::Array(v);
    let text = whole.to_string();
    assert!(text.len() < 256 * 1024);
    let got = |x: Value, om: Option<(usize, usize)>| {
        Answer::Got(Got { value: from_value(&x), extent: Extent::Whole, omitted: om.map(|(n, m)| Omitted { n, m }) })
    };
    for (sel, want) in [
        ("s|acc|first", got(json!(1), None)),
        ("s|acc|.0", got(json!(1), None)),
        ("s|acc|.1", got(json!(1), Some((1, 2)))),
        ("s|acc|.3", got(json!(3), Some((2, 4)))),
        ("s|acc|head:3", got(json!([1, 1, 3]), Some((2, 3)))),
        ("s|acc|acc|head:2", got(json!([1, 2]), Some((1, 2)))),
        ("s|acc|head:2|sum", got(json!(2), Some((1, 2)))),
        ("s|acc|head:4|last", got(json!(3), Some((2, 4)))),
        ("s|acc|head:4|tail:3|first", got(json!(1), Some((2, 4)))),
    ] {
        assert_eq!(answer(&text, sel), want, "{sel}, cut");
        assert_eq!(whole_answer(&whole, sel), want, "{sel}, whole");
    }
    // What needs the whole's n of m, or its end: no value from the cut.
    for sel in ["s|acc", "s|acc|last", "s|acc|count", "s|acc|.5000", "s|acc|tail:2", "s|acc|sum", "s|acc|where:k=v"] {
        assert!(exceeds(&answer(&text, sel)), "{sel}: {:?}", answer(&text, sel));
    }
    assert_eq!(whole_answer(&whole, "s|acc|last"), got(json!(19_993), Some((9_998, 10_000))));
    // A total that read no number is no value, as an aggregate's.
    assert_eq!(whole_answer(&json!([null, 1]), "s|acc|first"), Answer::Miss(Miss::NoNumber));
    assert_eq!(whole_answer(&json!([null, 1]), "s|acc|.1"), got(json!(1), Some((1, 2))));
    assert_eq!(whole_answer(&json!([]), "s|acc|head:2"), got(json!([]), None));
    // A step that moves the totals from their places takes all of theirs:
    // `tail:3|first` is the total at 1, and says what all four left out.
    assert_eq!(whole_answer(&json!([1, null, 2, 3]), "s|acc|tail:3|first"), got(json!(1), Some((3, 4))));
    assert_eq!(whole_answer(&json!([1, null, 2, 3]), "s|acc|tail:3|.2"), got(json!(6), Some((3, 4))));
    // Over an incomplete prefix: the matches it holds.
    let objs =
        Value::Array((0..10_000).map(|i| json!({"k": if i == 7 || i == 4_000 || i >= 6_000 { "v" } else { "w" }, "n": i})).collect());
    let text = objs.to_string();
    for (sel, want) in
        [("s|where:k=v|pick:n|acc|first", got(json!(7), None)), ("s|where:k=v|pick:n|acc|head:2", got(json!([7, 4_007]), None))]
    {
        assert_eq!(answer(&text, sel), want, "{sel}, cut");
        assert_eq!(whole_answer(&objs, sel), want, "{sel}, whole");
    }
    assert!(exceeds(&answer(&text, "s|where:k=v|pick:n|acc|head:3")));
}

// ── Round 2 (R1a-P3-2): a second reading, and the decoder on raw text ─────

/// §3.4 read a second time, for a whole input, apart from the evaluator:
/// what `sel` gives on `v` and its n of m, or `None` for no value. It
/// shares the parse, the readings (as text, gaps, n of m) and cards'
/// number text, and nothing else.
fn model(sel: &Selector, v: &Value, folder: &[String]) -> Option<(Value, Option<(usize, usize)>)> {
    fn key(v: &Value, k: &str) -> Option<Value> {
        match v {
            Value::Object(o) => o.get(k).cloned(),
            Value::Array(a) => a.get(index(k)?).cloned(),
            _ => None,
        }
    }
    // A running total past f64: too large in its place (R1a-R2-P2-1).
    // Moved by the steps that choose, counted as a number, and no value
    // where an answer holds it or an aggregate reads it.
    const TOO_LARGE: &str = "\u{0}too large";
    fn too_large(v: &Value) -> bool {
        v.as_str() == Some(TOO_LARGE)
    }
    fn number(v: &Value) -> Option<f64> {
        if too_large(v) { Some(f64::INFINITY) } else { v.as_f64() }
    }
    fn text(v: &Value) -> Option<String> {
        match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => {
                let n = cards_spec::block::Num::parse(&Value::from(n.as_f64()?))?;
                serde_json::to_string(&n).ok()
            }
            Value::Bool(b) => Some(b.to_string()),
            _ => None,
        }
    }
    // The n of m: none, counted, or acc's totals still in their places.
    enum Om {
        None,
        Of(usize, usize),
        Running(Vec<usize>),
    }
    fn all(had: &[usize]) -> Om {
        let (n, m) = (had.last().copied().unwrap_or(0), had.len());
        if n < m { Om::Of(n, m) } else { Om::None }
    }
    let mut x = v.clone();
    for k in &sel.keys {
        x = key(&x, k)?;
    }
    let mut om = Om::None;
    for op in &sel.ops {
        // After acc, how many of its first totals the step keeps where they
        // were: an index past them is no value below, so it keeps them all.
        let mut keeps = None;
        let had = match std::mem::replace(&mut om, Om::None) {
            Om::Running(had) => {
                keeps = match op {
                    Op::First => Some(1),
                    Op::Head(n) => Some(*n as usize),
                    Op::Key(ks) => index(&ks[0]).map(|i| had.len().min(i) + 1),
                    _ => None,
                };
                match op {
                    _ if keeps.is_some() => Some(had),
                    Op::Acc => {
                        om = Om::Running(had);
                        None
                    }
                    _ => {
                        om = all(&had);
                        None
                    }
                }
            }
            other => {
                om = other;
                None
            }
        };
        let arr = |x: &Value| x.as_array().cloned();
        x = match op {
            Op::Key(ks) => ks.iter().try_fold(x, |x, k| key(&x, k))?,
            Op::Pick(k) => match &x {
                Value::Object(o) => o.get(k).cloned()?,
                Value::Array(a) => {
                    let got: Vec<Option<Value>> = a.iter().map(|e| key(e, k)).collect();
                    if !a.is_empty() && got.iter().all(Option::is_none) {
                        return None;
                    }
                    Value::Array(got.into_iter().map(|g| g.unwrap_or(Value::Null)).collect())
                }
                _ => return None,
            },
            Op::Where(k, want) => Value::Array(
                arr(&x)?
                    .into_iter()
                    .filter(|e| {
                        e.as_object()
                            .and_then(|o| o.get(k))
                            .and_then(text)
                            .is_some_and(|t| if want == "." { folder.contains(&t) } else { *want == t })
                    })
                    .collect(),
            ),
            Op::Count => json!(arr(&x)?.len()),
            Op::Sum | Op::Avg | Op::Min | Op::Max => {
                let a = arr(&x)?;
                let xs: Vec<f64> = a.iter().filter_map(number).collect();
                if xs.is_empty() || a.iter().any(too_large) {
                    return None;
                }
                let y = match op {
                    Op::Sum => xs.iter().sum::<f64>(),
                    Op::Avg => xs.iter().sum::<f64>() / xs.len() as f64,
                    Op::Min => xs.iter().copied().fold(f64::INFINITY, f64::min),
                    _ => xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                };
                if !y.is_finite() {
                    return None;
                }
                if xs.len() < a.len() {
                    om = Om::Of(xs.len(), a.len());
                }
                Value::from(y)
            }
            Op::First => arr(&x)?.first().cloned()?,
            Op::Last => arr(&x)?.last().cloned()?,
            Op::Head(n) => Value::Array(arr(&x)?.into_iter().take(*n as usize).collect()),
            Op::Tail(n) => {
                let a = arr(&x)?;
                Value::Array(a[a.len().saturating_sub(*n as usize)..].to_vec())
            }
            Op::Acc => {
                let a = arr(&x)?;
                let (mut total, mut n, mut out, mut counts) = (0.0f64, 0, Vec::new(), Vec::new());
                // Once a total is too large, every later one is.
                let mut past = false;
                for e in &a {
                    if too_large(e) {
                        past = true;
                        n += 1;
                    } else if let Some(y) = e.as_f64() {
                        total += y;
                        past |= !total.is_finite();
                        n += 1;
                    }
                    out.push(if past { json!(TOO_LARGE) } else { Value::from(total) });
                    counts.push(n);
                }
                if n == 0 && !a.is_empty() {
                    return None;
                }
                if matches!(om, Om::None) {
                    om = Om::Running(counts);
                }
                Value::Array(out)
            }
        };
        if let (Some(had), Some(k)) = (had, keeps) {
            let k = k.min(had.len());
            let n = if k == 0 { 0 } else { had[k - 1] };
            if n == 0 && k > 0 {
                return None;
            }
            om = if n < k { Om::Of(n, k) } else { Om::None };
        }
    }
    let om = match om {
        Om::Running(had) => all(&had),
        other => other,
    };
    if too_large(&x) || x.as_array().is_some_and(|a| a.iter().any(too_large)) {
        return None;
    }
    Some((x, if let Om::Of(n, m) = om { Some((n, m)) } else { None }))
}

#[test]
fn the_evaluator_agrees_with_a_second_reading() {
    // The cut property runs one evaluator twice: it proves the cut safe,
    // not the whole's answer right. This one proves the whole's against
    // §3.4 read again.
    let mut r = Rng(0x2e_ad1e);
    let folder = folder();
    let ctx = Ctx { folder: &folder };
    let mut by_op: BTreeMap<&str, usize> = OP_NAMES.iter().map(|n| (*n, 0)).collect();
    let (mut values, mut omitted, mut none, mut big_values, mut too_large) = (0, 0, 0, 0, 0);
    for _ in 0..cases(30_000) {
        let d = 1 + r.below(3);
        let v = a_value(&mut r, d);
        let sel = a_selector(&mut r);
        let got = eval(&sel, &from_value(&v), &ctx).answer;
        let want = model(&sel, &v, &folder);
        too_large += usize::from(got == Answer::Miss(Miss::NotFinite));
        big_values += usize::from(matches!(got, Answer::Got(_)) && sel.ops.contains(&Op::Acc) && !small(&from_value(&v)));
        match (&got, &want) {
            (Answer::Got(g), Some((x, om))) => {
                assert_eq!(g.value, from_value(x), "{sel} on {v}");
                assert_eq!(g.omitted, om.map(|(n, m)| Omitted { n, m }), "{sel} on {v}");
                assert_eq!(g.extent, Extent::Whole);
                values += 1;
                omitted += usize::from(om.is_some());
                for op in &sel.ops {
                    *by_op.get_mut(op_name(op)).unwrap() += 1;
                }
            }
            (Answer::Miss(_), None) => none += 1,
            _ => panic!("{sel} on {v}: the evaluator says {got:?}, the second reading {want:?}"),
        }
    }
    println!(
        "the_evaluator_agrees_with_a_second_reading: {values} values ({omitted} with n of m), {none} none \
         ({too_large} too large); {big_values} values after an acc of an input near f64's limit; by op {by_op:?}"
    );
    assert!(values > cases(6_000) && omitted > cases(500) && none > cases(6_000));
    assert!(big_values > cases(200) && too_large > cases(75), "the overflow class: {big_values} {too_large}");
    for (op, n) in &by_op {
        assert!(*n > cases(80), "{op}: {n} values");
    }
}

/// Raw JSON text, keys repeated and escaped at random: what a generated
/// `Value` can't hold.
fn a_raw(r: &mut Rng, depth: usize) -> String {
    match r.below(6) {
        0 | 1 if depth > 0 => format!("[{}]", (0..r.below(5)).map(|_| a_raw(r, depth - 1)).collect::<Vec<_>>().join(",")),
        2 | 3 if depth > 0 => {
            let keys = (0..r.below(4)).map(|_| {
                format!("{}:{}", r.pick(&[r#""a""#, r#""\u0061""#, r#""b""#, r#""é""#, r#""\u00e9""#, r#""""#]), a_raw(r, depth - 1))
            });
            format!("{{{}}}", keys.collect::<Vec<_>>().join(","))
        }
        _ => r.pick(&["1", "null", r#""x""#, "true", "-2.5", r#""\u0041""#]).to_string(),
    }
}

/// `cut` is `whole` as the decoder cuts it: each array the start of the
/// whole's, with its true length.
fn a_cut_of(cut: &Tree, whole: &Tree) -> bool {
    match (cut, whole) {
        (Tree::Arr(c), Tree::Arr(w)) => {
            c.len == w.len && c.items.len() <= w.items.len() && c.items.iter().zip(&w.items).all(|(c, w)| a_cut_of(c, w))
        }
        (Tree::Obj(c), Tree::Obj(w)) => c.len() == w.len() && c.iter().all(|(k, v)| w.get(k).is_some_and(|x| a_cut_of(v, x))),
        _ => cut == whole,
    }
}

#[test]
fn a_cut_never_decides_whether_raw_text_reads() {
    use cards_spec::page::tree::DecodeError;
    let mut r = Rng(0x7a_3b17);
    let (mut read, mut refused, mut past_the_cut) = (0, 0, 0);
    for _ in 0..cases(20_000) {
        let text = format!("[{}]", (0..1 + r.below(6)).map(|_| a_raw(&mut r, 3)).collect::<Vec<_>>().join(","));
        let whole = decode(&text, &Caps::NONE);
        let strict = serde_json::from_str::<Value>(&text).is_ok() && cards_spec::decode_json(&text).is_ok();
        assert_eq!(whole.is_ok(), strict, "{text}: the crate's ingress says {strict}");
        for e in 1..=3 {
            let cut = decode(&text, &small_caps(e));
            match (&cut, &whole) {
                (Ok(c), Ok(w)) => {
                    assert!(a_cut_of(&c.tree, &w.tree), "{text} at {e}");
                    read += 1;
                }
                (Err(DecodeError::NotJson(_)), Err(DecodeError::NotJson(_))) => {
                    refused += 1;
                    // Built only to the cut, still refused.
                    let first = decode(&format!("[{}]", text[1..].split(',').next().unwrap_or("")), &Caps::NONE);
                    past_the_cut += usize::from(first.is_ok());
                }
                _ => panic!("{text} at {e}: cut {cut:?}, whole {whole:?}"),
            }
        }
    }
    println!("a_cut_never_decides_whether_raw_text_reads: {read} read, {refused} refused ({past_the_cut} with a sound start)");
    assert!(read > cases(10_000) && refused > cases(10_000) && past_the_cut > cases(1_000));
}

#[test]
fn any_pages_fitted_values_are_inside_their_budget() {
    // R1a-P2-2, as a property: up to 32 slots of a page, each fitted from
    // a random source by its own shape.
    use cards_spec::page::FITTED_MAX;
    let page = a_page_of_every_bindable_kind();
    let slots = [
        ("tb", "rows", "s"),
        ("ls", "items", "s"),
        ("lg", "lines", "s|pick:v"),
        ("ch", "x", "s|pick:v"),
        ("ch", "series.s.points", "s|pick:n"),
        ("st", "tiles.t.series", "s|pick:n"),
        ("md", "text", "s.0.v"),
        ("st", "tiles.t.value", "s|pick:n|sum"),
        ("st", "tiles.t.state", "s.0.v"),
    ];
    let mut r = Rng(0xb0_d9e7);
    let (mut over, mut inside) = (0, 0);
    for _ in 0..cases(400) {
        let n = 1 + r.below(600);
        let long = 1 + r.below(300);
        let rows: Vec<Value> = (0..n)
            .map(|i| json!({"id": format!("r{i}"), "v": r.pick(&["x", "é", "😀"]).repeat(r.below(long)), "n": if r.chance(5) { Value::Null } else { json!(i) }}))
            .collect();
        let text = Value::Array(rows).to_string();
        let Ok(d) = decode(&text, &Caps::SOURCE) else { continue };
        let tree = d.tree;
        let goods: Vec<(Fitted, Option<Omitted>)> = (0..1 + r.below(32))
            .filter_map(|_| {
                let (b, p, sel) = *r.pick(&slots);
                fit(&eval(&Selector::parse(sel, "b").unwrap(), &tree, &Ctx::default()).answer, &shape_of(&page, b, p)).ok()
            })
            .collect();
        let mut cut = goods.clone();
        let before = charges(&goods).1;
        let total = budgeted(&mut cut);
        assert!(total <= FITTED_MAX && total == charges(&cut).1, "{total}");
        for (c, g) in cut.iter().zip(&goods) {
            trimmed_from(c, g);
        }
        if before <= FITTED_MAX {
            assert_eq!(cut, goods);
            inside += 1;
        } else {
            over += 1;
        }
        let again = cut.clone();
        budgeted(&mut cut);
        assert_eq!(cut, again, "idempotent");
    }
    println!("any_pages_fitted_values_are_inside_their_budget: {over} pages over the budget, {inside} inside");
    assert!(over > cases(60) && inside > cases(60), "{over} {inside}");
}

#[test]
fn the_budget_cuts_no_more_than_it_must() {
    // At the boundary: a text and 16,386 numbers, sized so the page is
    // exactly full when each keeps 16,381 parts of 16 bytes. Synthetic
    // fits: no page's numbers are this long, so this is where an end path's
    // numbers are cut at all.
    use cards_spec::page::FITTED_MAX;
    let m = (FITTED_MAX - 2 * NODE_CHARGE) / 32;
    assert_eq!(m * 32, FITTED_MAX - 2 * NODE_CHARGE);
    let text = (Fitted::Text("t".repeat(16 * m + 1)), None);
    let nums = (Fitted::Numbers { xs: (0..m + 5).map(|i| Some(i as f64)).collect(), earlier: 7 }, Some(Omitted { n: 1, m: 2 }));
    let mut goods = vec![text.clone(), nums.clone()];
    assert_eq!(budgeted(&mut goods), FITTED_MAX, "full, and no further cut");
    let Fitted::Numbers { xs, earlier } = &goods[1].0 else { panic!() };
    assert_eq!((xs.len(), *earlier, xs[0]), (m, 12, Some(5.0)), "the newest kept, the earlier counted");
    let Fitted::Text(t) = &goods[0].0 else { panic!() };
    assert_eq!(t.len(), 16 * m);
    trimmed_from(&goods[0], &text);
    trimmed_from(&goods[1], &nums);
    // Texts, cut from their start too.
    let lines = (Fitted::Texts { xs: (0..40_000).map(|i| format!("{i:05}")).collect(), earlier: 3 }, None);
    let mut goods = vec![lines.clone()];
    let total = budgeted(&mut goods);
    assert!(total <= FITTED_MAX && total > FITTED_MAX - 21);
    let Fitted::Texts { xs, earlier } = &goods[0].0 else { panic!() };
    assert_eq!((xs.last().unwrap().as_str(), xs.len() + *earlier), ("39999", 40_003));
    trimmed_from(&goods[0], &lines);
}

// ── Round 3: numbers at their limits (Shady's Round 2 of R1a) ─────────────

/// R1a-R2-P2-2: an index at usize's limit is a key like any other. No
/// arithmetic on it panics, and an object's numeric key isn't an index.
#[test]
fn an_index_at_the_limit_of_usize_is_total() {
    let max = usize::MAX.to_string();
    let below = (usize::MAX - 1).to_string();
    let above = (usize::MAX as u128 + 1).to_string();
    let forty = "9".repeat(40);
    let num = |x: Value| Answer::Got(Got { value: from_value(&x), extent: Extent::Whole, omitted: None });
    let on = |v: &Value, sel: &str| {
        let sel = Selector::parse(sel, "b").unwrap_or_else(|e| panic!("{sel}: {e}"));
        let tree = decode(&v.to_string(), &Caps::SOURCE).expect("decodes").tree;
        let a = eval(&sel, &tree, &Ctx::default()).answer;
        assert_eq!(a, eval(&sel, &from_value(v), &Ctx::default()).answer, "{sel} on {v}: read as text and as a value");
        a
    };
    let cut = Value::Array((0..6_000).map(|i| json!(i % 3)).collect());
    for key in [&max, &below, &above, &forty] {
        let obj = Value::Object([(key.clone(), json!(7))].into_iter().collect());
        for sel in [format!("s.{key}"), format!("s|.{key}"), format!("s|pick:{key}")] {
            assert_eq!(on(&obj, &sel), num(json!(7)), "{sel}: an object's key");
        }
        // On an array: an index past it, or a key an array hasn't.
        let none = match index(key) {
            Some(i) => Miss::NoIndex(i),
            None => Miss::NoKey(key.clone()),
        };
        for v in [json!([]), json!([1, 2, 3])] {
            for sel in [format!("s.{key}"), format!("s|.{key}"), format!("s|acc|.{key}"), format!("s|acc|acc|.{key}.k")] {
                assert_eq!(on(&v, &sel), Answer::Miss(none.clone()), "{sel} on {v}");
            }
        }
        // A cut input's true length is 6,000: an index past it is past.
        for sel in [format!("s|.{key}"), format!("s|acc|.{key}"), format!("s|where:k=v|acc|.{key}")] {
            let a = answer(&cut.to_string(), &sel);
            match index(key) {
                Some(_) if sel.contains("where") => assert!(exceeds(&a), "{sel}: {a:?}"),
                _ => assert_eq!(a, Answer::Miss(none.clone()), "{sel}"),
            }
        }
    }
    assert_eq!(index(&max), Some(usize::MAX));
    assert_eq!(index(&above), None);
}

/// R1a-R2-P2-1: a running total past f64 is too large in its place. An
/// answer that holds one, or an aggregate that reads one, is no value; a
/// step that only keeps the first totals doesn't read the rest. So an
/// overflow past a cut can't make the cut's value differ from the whole's.
#[test]
fn an_overflow_past_the_cut_gives_the_whole_answer_or_none() {
    // Shady's: every number finite, 10,013 bytes, the cut at 5,000.
    let text = format!("[{}1e308,1e308]", "1,".repeat(5_000));
    assert_eq!(text.len(), 10_013);
    let cut = decode(&text, &Caps::SOURCE).unwrap().tree;
    let whole = decode(&text, &Caps::NONE).unwrap().tree;
    assert!(cut.has_cut() && !whole.has_cut());
    let on = |t: &Tree, sel: &str| eval(&Selector::parse(sel, "b").unwrap(), t, &Ctx::default()).answer;
    let num = |x: f64| Answer::Got(Got { value: Tree::Num(x), extent: Extent::Whole, omitted: None });
    let nums = |xs: &[f64]| Answer::Got(Got { value: from_value(&json!(xs)), extent: Extent::Whole, omitted: None });
    let too_large = Answer::Miss(Miss::NotFinite);
    // The first totals: the cut's and the whole's, the same.
    for (sel, want) in [
        ("s|acc|first", num(1.0)),
        ("s|acc|.0", num(1.0)),
        ("s|acc|head:1", nums(&[1.0])),
        ("s|acc|acc|head:1", nums(&[1.0])),
        ("s|acc|.4999", num(5_000.0)),
        ("s|acc|head:500|last", num(500.0)),
        ("s|acc|head:3|sum", num(6.0)),
    ] {
        assert_eq!(on(&cut, sel), want, "{sel}, cut");
        assert_eq!(on(&whole, sel), want, "{sel}, whole");
    }
    // The whole's own answers: a total that is too large is no value, in
    // the answer or read by an aggregate; one before it is a value.
    for (sel, want) in [
        ("s|acc|.5000", num(1e308 + 5_000.0)),
        ("s|acc|.5001", too_large.clone()),
        ("s|acc", too_large.clone()),
        ("s|acc|last", too_large.clone()),
        ("s|acc|tail:2|first", num(1e308 + 5_000.0)),
        ("s|acc|tail:2", too_large.clone()),
        ("s|acc|sum", too_large.clone()),
        ("s|acc|max", too_large.clone()),
        // min of the totals is 1, but it reads the one too large.
        ("s|acc|min", too_large.clone()),
        ("s|acc|avg", too_large.clone()),
        ("s|sum", too_large.clone()),
        // count reads how many, not what.
        ("s|acc|count", num(5_002.0)),
    ] {
        assert_eq!(on(&whole, sel), want, "{sel}, whole");
        let c = on(&cut, sel);
        assert!(same_or_none(&c, &on(&whole, sel), &|| sel.to_string()) || matches!(c, Answer::Miss(_)), "{sel}");
    }
    for sel in ["s|acc|.5000", "s|acc|tail:2|first", "s|acc|count", "s|acc|last", "s|acc"] {
        assert!(exceeds(&on(&cut, sel)), "{sel}: needs what the cut left");
    }
}

#[test]
fn overflows_before_and_after_a_kept_prefix() {
    // Small caps, both signs, f64's largest, the overflow before, inside
    // and after the totals kept, an acc of an acc, and a filter's prefix.
    // Each: the input, its element cap, the selector, the whole's value (or
    // `None`: too large), and whether the cut gives it too.
    let max = f64::MAX;
    let o = |k: &str, n: f64| json!({"k": k, "n": n});
    let filtered = json!([o("v", 1.0), o("w", 1.0), o("v", 1e308), o("v", 1e308)]);
    let cases: Vec<(Value, usize, &str, Option<Value>, bool)> = vec![
        (json!([1, 1, 1e308, 1e308]), 2, "s|acc|head:2", Some(json!([1, 2])), true),
        (json!([1, 1, 1e308, 1e308]), 2, "s|acc|.1", Some(json!(2)), true),
        (json!([-1, -1, -1e308, -1e308]), 2, "s|acc|first", Some(json!(-1)), true),
        (json!([-1, -1, -1e308, -1e308]), 2, "s|acc|.3", None, false),
        (json!([1, max, max]), 1, "s|acc|first", Some(json!(1)), true),
        (json!([1, max, max]), 1, "s|acc|.1", Some(json!(max)), false),
        (json!([1, max, max]), 1, "s|acc|.2", None, false),
        // Near the limit and finite all the way: a value.
        (json!([1, 1, max, -max]), 2, "s|acc|.3", Some(json!(max + 2.0 - max)), false),
        // Before or inside the kept totals: no value, from either.
        (json!([1e308, 1e308, 1, 1]), 2, "s|acc|head:2", None, false),
        (json!([1e308, 1e308, 1, 1]), 2, "s|acc|.1", None, false),
        (json!([1e308, 1e308, 1, 1]), 2, "s|acc|first", Some(json!(1e308)), true),
        (json!([1e308, -1e308, 1e308, 1e308]), 2, "s|acc|head:2", Some(json!([1e308, 0.0])), true),
        // Once too large, a total stays so: inf less 1e308 is not 1e308.
        (json!([1e308, 1e308, -1e308, 1]), 2, "s|acc|.2", None, false),
        // An acc of an acc: the second overflows first.
        (json!([1e308, 0, 0, 0]), 2, "s|acc|acc|first", Some(json!(1e308)), true),
        (json!([1e308, 0, 0, 0]), 2, "s|acc|acc|.1", None, false),
        (json!([1e308, 0, 0, 0]), 2, "s|acc|.1", Some(json!(1e308)), true),
        (json!([1e308, 0, 0, 0]), 2, "s|acc|acc|count", Some(json!(4)), false),
        // A filter's prefix, the overflow past what was read.
        (filtered.clone(), 2, "s|where:k=v|pick:n|acc|first", Some(json!(1)), true),
        (filtered.clone(), 2, "s|where:k=v|pick:n|acc|.2", None, false),
        (filtered, 2, "s|where:k=v|pick:n|acc|.1", Some(json!(1e308)), false),
        // An aggregate of the kept totals: they're all it reads.
        (json!([1, 2, 1e308, 1e308]), 2, "s|acc|head:2|max", Some(json!(3)), true),
        (json!([1e308, 1e308, 1e308]), 2, "s|acc|head:2|min", None, false),
        (json!([1e308, 1e308, 1e308]), 2, "s|acc|head:1|min", Some(json!(1e308)), true),
    ];
    for (v, elements, sel, want, cut_too) in cases {
        let text = v.to_string();
        let parsed = Selector::parse(sel, "b").unwrap();
        let cut = decode(&text, &small_caps(elements)).unwrap().tree;
        assert!(cut.has_cut(), "{text} at {elements}");
        let w = eval(&parsed, &from_value(&v), &Ctx::default()).answer;
        let c = eval(&parsed, &cut, &Ctx::default()).answer;
        let why = || format!("{sel} on {text} at {elements}");
        match &want {
            Some(x) => assert_eq!(w, Answer::Got(Got { value: from_value(x), extent: Extent::Whole, omitted: None }), "{}", why()),
            None => assert_eq!(w, Answer::Miss(Miss::NotFinite), "{}", why()),
        }
        assert_eq!(same_or_none(&c, &w, &why), cut_too, "{}: {c:?}", why());
    }
}
