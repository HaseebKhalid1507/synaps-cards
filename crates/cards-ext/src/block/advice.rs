//! Every advice the parser can give, followed (#16's review, rounds 2 and 3).
//!
//! **Which advice:** what a refusal says after `"; "` (or `"); "`, as
//! [`advice`] reads it). [`sources`] reads them from the parser's source
//! (`limits::parser_source`), not from the corpus: the text after `"; "` in
//! each string literal, and each teach line given to `known`, which gives
//! `"unknown key; {teach}"`. A `{name}` in one is the `&str` or number the
//! source names so, where it spells one out, and any text where not (a
//! collapse's keys to leave out).
//!
//! **Followed:** each refused call in `fixtures/blocks/limits.json` and
//! `invalid.json` that gives advice is followed as the advice says
//! ([`advised`]), and every call that follows it must be taken (for an
//! advice that lists choices, one of them). The test runs the calls; it
//! doesn't read the advice's words. Every advice in the source must be
//! given by at least one such call, and every advice a call is given must be
//! one of the source's, so a new advice with no case that gives it, followed
//! and taken, fails.
//!
//! **What that doesn't cover:** it reads strings. Advice the source doesn't
//! write after `"; "` in a literal isn't seen, except a parameter put there
//! (`"; {teach}"`), which fails until it's read where it's given, as
//! `known`'s is. Nor does it cover a refusal with no advice, or calls no case
//! tries: a case shows the advice works there, not for every call that gets
//! it (a call with two faults is refused again for the other).
//!
//! A metric series' "an append rolls off the oldest", read as a remedy,
//! sent a put's 33 numbers into an append of the same 33, refused the same
//! way. That advice, and the label's old "put the rest in its note" (B5a's
//! chain), are kept here as traps: followed, they're refused, and no refusal
//! may give them.

use cards_spec::block::{
    CALL_MAX_BYTES, GROUP_MAX, HUNKS_MAX, IDS_MAX, METRIC_VALUE_MAX, NOTE_LINES_MAX, NOTE_TEXT_MAX, OPS_MAX, PLAN_STEPS_MAX, SERIES_MAX,
    STATUS_DETAIL_MAX, STATUS_TEXT_MAX, STEP_LABEL_MAX, STEP_NOTE_MAX, parse_call,
};
use serde_json::{Value, json};

use super::limits::{cases, parser_source};

/// A refusal's advice after "; ", if it has one.
pub(super) fn advice(error: &str) -> Option<&str> {
    error.split_once("); ").or_else(|| error.split_once("; ")).map(|(_, a)| a)
}

/// Where an advice sends what didn't fit (`block::limits` checks it): back
/// into the same place (shorter, fewer, or split over more of the same), or
/// into another field, whose limit it must name.
pub(super) enum Sends {
    Same,
    Field { field: &'static str, limit: usize },
}

/// A refusal's path, in steps: `ops[0].append."hunks.h1.lines"` is `ops`,
/// 0, `append`, `hunks.h1.lines`.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Seg {
    Key(String),
    At(usize),
}

fn segs(path: &str) -> Vec<Seg> {
    let mut out = Vec::new();
    let mut rest = path;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('.') {
            rest = r;
        } else if let Some(r) = rest.strip_prefix('[') {
            let (n, r) = r.split_once(']').unwrap();
            out.push(Seg::At(n.parse().unwrap()));
            rest = r;
        } else if let Some(r) = rest.strip_prefix('"') {
            let (k, r) = r.split_once('"').unwrap();
            out.push(Seg::Key(k.to_string()));
            rest = r;
        } else {
            let end = rest.find(['.', '[']).unwrap_or(rest.len());
            out.push(Seg::Key(rest[..end].to_string()));
            rest = &rest[end..];
        }
    }
    out
}

fn get<'a>(v: &'a mut Value, at: &[Seg]) -> &'a mut Value {
    at.iter().fold(v, |v, s| match s {
        Seg::Key(k) => &mut v[k.as_str()],
        Seg::At(i) => &mut v[*i],
    })
}

/// The op a path is in: `ops[i]`.
fn op_of(at: &[Seg]) -> usize {
    match at {
        [Seg::Key(k), Seg::At(i), ..] if k == "ops" => *i,
        _ => panic!("not in an op: {at:?}"),
    }
}

fn op_path(at: &[Seg]) -> Vec<Seg> {
    vec![Seg::Key("ops".into()), Seg::At(op_of(at))]
}

fn key(at: &[Seg]) -> &str {
    match at.last() {
        Some(Seg::Key(k)) => k,
        other => panic!("not a key: {other:?}"),
    }
}

/// The call with what `at` names left out.
fn without(call: &Value, at: &[Seg]) -> Value {
    let mut c = call.clone();
    let (k, parent) = (key(at).to_string(), &at[..at.len() - 1]);
    get(&mut c, parent).as_object_mut().unwrap().remove(&k);
    c
}

/// The call with `v` at `at`.
fn with(call: &Value, at: &[Seg], v: Value) -> Value {
    let mut c = call.clone();
    *get(&mut c, at) = v;
    c
}

fn ops(call: &Value) -> Vec<Value> {
    call["ops"].as_array().unwrap().clone()
}

/// The call with its op `i` replaced by `new`.
fn spliced(call: &Value, i: usize, new: Vec<Value>) -> Value {
    let mut ops = ops(call);
    ops.splice(i..=i, new);
    json!({ "ops": ops })
}

fn text(v: &Value) -> Vec<char> {
    v.as_str().unwrap().chars().collect()
}

type Follow = Box<dyn Fn(&Value, &[Seg]) -> Vec<Value>>;

/// A follow given the keys the advice names.
type FollowNamed = Box<dyn Fn(&Value, &[Seg], &[&str]) -> Vec<Value>>;

/// What following an advice must give.
enum Then {
    /// Every call it makes is taken.
    Taken(Follow),
    /// One of them is (the advice lists choices).
    OneOf(Follow),
    /// Every call it makes is taken, the keys the advice names (its
    /// `{named}`: "id or open") left out, and only those.
    Named(FollowNamed),
    /// A trap: followed, a call is refused. No refusal may give it.
    Trap(Follow),
}

pub(super) struct Advice {
    pub(super) text: String,
    pub(super) into: Sends,
    then: Then,
}

fn taken(text: &str, f: impl Fn(&Value, &[Seg]) -> Vec<Value> + 'static) -> Advice {
    Advice { text: text.into(), into: Sends::Same, then: Then::Taken(Box::new(f)) }
}

/// "shorten it (`field` holds up to `room`)": the text at its `max`, and up
/// to `room` more of it in `field`.
fn shorten_into(field: &'static str, max: usize, room: usize) -> impl Fn(&Value, &[Seg]) -> Vec<Value> {
    move |call, at| {
        let t = text(get(&mut call.clone(), at));
        let mut c = with(call, at, json!(t[..max].iter().collect::<String>()));
        *get(&mut c, &[&at[..at.len() - 1], &[Seg::Key(field.into())]].concat()) = json!(t[max..].iter().take(room).collect::<String>());
        vec![c]
    }
}

/// The last `n` of the list at `at`.
fn last(n: usize) -> impl Fn(&Value, &[Seg]) -> Vec<Value> {
    move |call, at| {
        let list = get(&mut call.clone(), at).as_array().unwrap().clone();
        vec![with(call, at, json!(list[list.len().saturating_sub(n)..]))]
    }
}

/// The first `n` of the list at `at`.
fn first(n: usize) -> impl Fn(&Value, &[Seg]) -> Vec<Value> {
    move |call, at| {
        let list = get(&mut call.clone(), at).as_array().unwrap().clone();
        vec![with(call, at, json!(list[..n.min(list.len())]))]
    }
}

/// "shorten it or split it over blocks": both. Shortened, the body's longest
/// text cut by a quarter until the call is taken; split, a plan's steps, a
/// diff's hunks or its one hunk's lines in two blocks.
fn body_fit(call: &Value, at: &[Seg]) -> Vec<Value> {
    fn longest(v: &mut Value) -> Option<&mut Value> {
        match v {
            Value::String(_) => Some(v),
            Value::Array(a) => a.iter_mut().filter_map(longest).max_by_key(|s| s.as_str().map_or(0, str::len)),
            Value::Object(o) => o
                .iter_mut()
                .filter(|(k, _)| !matches!(k.as_str(), "id" | "state" | "from"))
                .filter_map(|(_, v)| longest(v))
                .max_by_key(|s| s.as_str().map_or(0, str::len)),
            _ => None,
        }
    }
    let mut short = call.clone();
    for _ in 0..64 {
        if parse_call(&short).is_ok() {
            break;
        }
        let s = longest(get(&mut short, at)).unwrap();
        let t = text(s);
        *s = json!(t[..(t.len() * 3 / 4).max(1)].iter().collect::<String>());
    }
    let mut out = vec![short];
    let i = op_of(at);
    let op = &call["ops"][i];
    let halves = |at: &[&str]| {
        let list = at.iter().fold(op["body"].clone(), |v, k| match k.parse::<usize>() {
            Ok(n) => v[n].clone(),
            Err(_) => v[*k].clone(),
        });
        let list = list.as_array().filter(|l| l.len() > 1)?.clone();
        let (a, b) = list.split_at(list.len() / 2);
        let (mut one, mut two) = (op.clone(), op.clone());
        let ptr = format!("/body/{}", at.join("/"));
        *one.pointer_mut(&ptr).unwrap() = json!(a);
        *two.pointer_mut(&ptr).unwrap() = json!(b);
        two["id"] = json!(format!("{}2", op["id"].as_str().unwrap()));
        Some(spliced(call, i, vec![one, two]))
    };
    if let Some(split) = halves(&["steps"]).or_else(|| halves(&["hunks"])).or_else(|| halves(&["hunks", "0", "lines"])) {
        out.push(split);
    }
    out
}

/// "split it over notes": the text at `at` in pieces of at most 1500
/// characters and 30 lines, the first where it was, each other one a note.
fn note_split(call: &Value, at: &[Seg]) -> Vec<Value> {
    let mut pieces = vec![String::new()];
    let (mut n, mut lines) = (0, 1);
    for c in text(get(&mut call.clone(), at)) {
        if n == NOTE_TEXT_MAX || (c == '\n' && lines == NOTE_LINES_MAX) {
            pieces.push(String::new());
            (n, lines) = (0, 1);
            if c == '\n' {
                continue;
            }
        }
        lines += usize::from(c == '\n');
        n += 1;
        pieces.last_mut().unwrap().push(c);
    }
    let c = with(call, at, json!(pieces[0]));
    let mut all = ops(&c);
    for (k, p) in pieces[1..].iter().enumerate() {
        all.push(json!({ "op": "put", "id": format!("note{}", k + 2), "kind": "note", "body": { "text": p } }));
    }
    vec![json!({ "ops": all })]
}

/// "remove the hunk to withdraw it": the user's decision left out, and the
/// hunk removed by an op of its own.
fn withdraw_hunk(call: &Value, at: &[Seg]) -> Vec<Value> {
    let hunk = match &at[2..] {
        [Seg::Key(part), Seg::Key(h)] if part == "state" => h.clone(),
        [Seg::Key(part), Seg::Key(p)] if part == "set" => p.split('.').nth(1).unwrap().to_string(),
        other => panic!("not a hunk's state: {other:?}"),
    };
    let i = op_of(at);
    let mut c = without(call, at);
    let part = &at[..3];
    if get(&mut c, part).as_object().is_some_and(serde_json::Map::is_empty) {
        c = without(&c, part);
    }
    let op = c["ops"][i].clone();
    let id = op["id"].clone();
    let keep = ["set", "append", "remove", "order", "state"].iter().any(|k| op.get(*k).is_some());
    let mut all = ops(&c);
    if !keep {
        all.remove(i);
    }
    all.push(json!({ "op": "patch", "id": id, "remove": [format!("hunks.{hunk}")] }));
    vec![json!({ "ops": all })]
}

/// `key` in the op `at` is in.
fn in_op(at: &[Seg], key: &str) -> Vec<Seg> {
    [op_path(at), vec![Seg::Key(key.into())]].concat()
}

/// The call with its op's `keys` left out, those it has.
fn leave_out(call: &Value, at: &[Seg], keys: &[&str]) -> Value {
    keys.iter().fold(call.clone(), |c, k| without(&c, &in_op(at, k)))
}

fn named(text: &str, f: impl Fn(&Value, &[Seg], &[&str]) -> Vec<Value> + 'static) -> Advice {
    Advice { text: text.into(), into: Sends::Same, then: Then::Named(Box::new(f)) }
}

/// "x takes a, b and c": the key it's given for, left out.
fn takes(teach: &str) -> Advice {
    taken(teach, |call, at| vec![without(call, at)])
}

/// Every advice a refusal gives, and how it is followed. A `{name}` in one
/// is any text, as in [`sources`].
pub(super) fn advised() -> Vec<Advice> {
    let field = |text: &str, field: &'static str, limit: usize, f: Follow| Advice {
        text: text.into(),
        into: Sends::Field { field, limit },
        then: Then::Taken(f),
    };
    let trap = |text: &str, f: Follow| Advice { text: text.into(), into: Sends::Same, then: Then::Trap(f) };
    vec![
        // The length refusals (limits.json).
        taken("split them over calls", |call, _| ops(call).chunks(OPS_MAX).map(|c| json!({ "ops": c })).collect()),
        taken("split the ops over calls or patch less", |call, _| {
            let mut calls = vec![];
            let mut now: Vec<Value> = vec![];
            for op in ops(call) {
                now.push(op);
                if now.len() > 1 && serde_json::to_vec(&json!({ "ops": now })).unwrap().len() > CALL_MAX_BYTES {
                    let next = now.pop().unwrap();
                    calls.push(json!({ "ops": std::mem::take(&mut now) }));
                    now.push(next);
                }
            }
            calls.push(json!({ "ops": now }));
            calls
        }),
        taken("use another op for the rest", |call, at| {
            let (i, op) = (op_of(at), &call["ops"][op_of(at)]);
            let parts = op["ids"].as_array().unwrap().chunks(IDS_MAX).map(|ids| {
                let mut o = op.clone();
                o["ids"] = json!(ids);
                o
            });
            vec![spliced(call, i, parts.collect())]
        }),
        taken("a group holds at most 8", first(GROUP_MAX)),
        taken("split the plan or remove done steps", |call, at| {
            let (i, op) = (op_of(at), &call["ops"][op_of(at)]);
            let parts = op["body"]["steps"].as_array().unwrap().chunks(PLAN_STEPS_MAX).enumerate().map(|(n, steps)| {
                let mut o = op.clone();
                o["body"]["steps"] = json!(steps);
                if n > 0 {
                    o["id"] = json!(format!("{}{}", op["id"].as_str().unwrap(), n + 1));
                }
                o
            });
            vec![spliced(call, i, parts.collect())]
        }),
        field(
            &format!("shorten it (its note holds up to {STEP_NOTE_MAX})"),
            "note",
            STEP_NOTE_MAX,
            Box::new(shorten_into("note", STEP_LABEL_MAX, STEP_NOTE_MAX)),
        ),
        taken("shorten it or split it over blocks", body_fit),
        field(
            &format!("shorten it (detail holds up to {STATUS_DETAIL_MAX})"),
            "detail",
            STATUS_DETAIL_MAX,
            Box::new(shorten_into("detail", STATUS_TEXT_MAX, STATUS_DETAIL_MAX)),
        ),
        taken("propose fewer at once", first(HUNKS_MAX)),
        taken("split it over notes", note_split),
        taken("format it shorter", |call, at| {
            let t = text(get(&mut call.clone(), at));
            vec![with(call, at, json!(t[..METRIC_VALUE_MAX].iter().collect::<String>()))]
        }),
        taken(&format!("keep the last {SERIES_MAX}"), last(SERIES_MAX)),
        taken(&format!("append the last {SERIES_MAX} (the series keeps its last {SERIES_MAX})"), last(SERIES_MAX)),
        // The traps.
        trap(
            "put the rest in its note",
            Box::new(|call, at| {
                let t = text(get(&mut call.clone(), at));
                let mut c = with(call, at, json!(t[..STEP_LABEL_MAX].iter().collect::<String>()));
                *get(&mut c, &[&at[..at.len() - 1], &[Seg::Key("note".into())]].concat()) =
                    json!(t[STEP_LABEL_MAX..].iter().collect::<String>());
                vec![c]
            }),
        ),
        trap(
            "an append rolls off the oldest",
            Box::new(|call, at| {
                if !at.contains(&Seg::Key("body".into())) {
                    return vec![call.clone()]; // an append's: appended again
                }
                // A put's: put without the series, then append it.
                let i = op_of(at);
                let series = get(&mut call.clone(), at).clone();
                let put = without(call, at);
                let id = call["ops"][i]["id"].clone();
                let mut all = ops(&put);
                all.insert(i + 1, json!({ "op": "patch", "id": id, "append": { "series": series } }));
                vec![json!({ "ops": all })]
            }),
        ),
        // The other refusals (invalid.json).
        taken("leave it out, or use target rail", |call, at| {
            vec![without(call, at), with(call, &[op_path(at), vec![Seg::Key("target".into())]].concat(), json!("rail"))]
        }),
        taken("name another, or leave at out", |call, at| vec![with(call, at, json!("other")), without(call, &at[..3])]),
        taken("use {\"after\":\"<id>\"}, or leave at out to place it here", |call, at| {
            vec![with(call, at, json!({ "after": "other" })), without(call, at)]
        }),
        taken("a group can't be its own member", |call, at| {
            let (Seg::At(n), ids) = (at.last().unwrap().clone(), &at[..at.len() - 1]) else { panic!("{at:?}") };
            let mut c = call.clone();
            get(&mut c, ids).as_array_mut().unwrap().remove(n);
            vec![c]
        }),
        taken("pick another id", |call, at| vec![with(call, at, json!("s1"))]),
        taken("an agent can't set it (remove the hunk to withdraw it)", withdraw_hunk),
        taken("a call takes ops only", |call, at| vec![without(call, at)]),
        Advice {
            text: "use put, patch, replace, collapse, merge, move or remove".into(),
            into: Sends::Same,
            then: Then::OneOf(Box::new(|call, at| {
                ["put", "patch", "replace", "collapse", "merge", "move", "remove"].map(|op| with(call, at, json!(op))).to_vec()
            })),
        },
        taken("replace a finished card instead", |call, at| {
            vec![with(call, &[op_path(at), vec![Seg::Key("op".into())]].concat(), json!("replace"))]
        }),
        taken("a put takes id, kind, title, target, slot, at and body", |call, at| vec![without(call, at)]),
        taken("remove it", |call, at| {
            let bidi = |c: char| matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
            let t: String = text(get(&mut call.clone(), at)).into_iter().filter(|&c| !c.is_control() && !bidi(c)).collect();
            vec![with(call, at, json!(t))]
        }),
        taken("use transcript or rail", |call, at| vec![with(call, at, json!("transcript")), with(call, at, json!("rail"))]),
        taken("use upper or end", |call, at| vec![with(call, at, json!("upper")), with(call, at, json!("end"))]),
        taken("at takes after", |call, at| vec![without(call, at)]),
        taken("a replace takes id, kind, title, body and why", |call, at| vec![without(call, at)]),
        // A collapse's run and its blocks (#16's review, round 3): each way
        // the advice offers is taken, the keys it names left out.
        taken("give it with run:true", |call, at| vec![with(call, &in_op(at, "run"), json!(true))]),
        taken("give it with run:true and without open", |call, at| {
            vec![leave_out(&with(call, &in_op(at, "run"), json!(true)), at, &["open"])]
        }),
        named("leave it out, or give it with run:true and without {named}", |call, at, keys| {
            vec![without(call, at), leave_out(&with(call, &in_op(at, "run"), json!(true)), at, keys)]
        }),
        named("give it without {named}, or leave run and summary out", |call, at, keys| {
            vec![leave_out(call, at, keys), leave_out(call, at, &["run", "summary"])]
        }),
        named("give it a summary and no {named}, or leave run out", |call, at, keys| {
            vec![leave_out(&with(call, &in_op(at, "summary"), json!("Explored the relay")), at, keys), without(call, at)]
        }),
        taken("leave it out", |call, at| vec![without(call, at)]),
        taken("leave it out and give the run a summary", |call, at| {
            vec![with(&without(call, at), &in_op(at, "summary"), json!("Explored the relay"))]
        }),
        taken("only a block can be here", |call, at| vec![with(call, at, json!("group"))]),
        // "a plan takes steps": what was given, in steps.
        taken("a plan takes steps", |call, at| {
            let v = get(&mut call.clone(), at).clone();
            vec![with(&without(call, at), &[&at[..at.len() - 1], &[Seg::Key("steps".into())]].concat(), v)]
        }),
        taken("item ids are unique in their list", |call, at| vec![with(call, at, json!("fresh"))]),
        taken("give hunks or from, not both", |call, at| {
            vec![without(call, at), without(call, &[&at[..at.len() - 1], &[Seg::Key("from".into())]].concat())]
        }),
        taken("from takes \"edits\"", |call, at| vec![with(call, at, json!("edits"))]),
        taken("an agent's hunk is open, so leave state out", |call, at| vec![without(call, at)]),
        taken("a note takes text", |call, at| vec![without(call, at)]),
        // The rest of the source's advice (#16's review, round 3).
        takes("a step takes id, label, state and note"),
        takes("a status takes text, detail, progress and state"),
        takes("progress takes n and of"),
        takes("a diff takes file, state, from and hunks"),
        takes("a hunk takes id, at, lines and state"),
        takes("a metric takes label, value, was, unit, series and state"),
        takes("a file takes path, line, note and state"),
        takes("a patch takes id, set, append, remove, order and state"),
        takes("a collapse takes id, ids, open, run and summary"),
        takes("a merge takes into, title and ids"),
        takes("a move takes id, target, slot and at"),
        takes("a remove takes id, ids and why"),
        Advice {
            text: "use plan, status, diff, note, metric or file".into(),
            into: Sends::Same,
            then: Then::OneOf(Box::new(|call, at| {
                ["plan", "status", "diff", "note", "metric", "file"].map(|k| with(call, at, json!(k))).to_vec()
            })),
        },
        // An item's path where a list's goes: its list (a hunk's, its lines).
        taken("append to its list (steps) or to its lines (hunks.h1.lines)", |call, at| {
            let k = key(at);
            let list = if k.starts_with("hunks.") { format!("{k}.lines") } else { k.split('.').next().unwrap().to_string() };
            let v = get(&mut call.clone(), at).clone();
            vec![with(&without(call, at), &[&at[..at.len() - 1], &[Seg::Key(list)]].concat(), v)]
        }),
        // An item's path where a field's goes: each field it was given, by its path.
        taken("set one of its fields, like steps.fix.label", |call, at| {
            let k = key(at).to_string();
            let mut c = without(call, at);
            for (f, v) in get(&mut call.clone(), at).as_object().unwrap() {
                c = with(&c, &[&at[..at.len() - 1], &[Seg::Key(format!("{k}.{f}"))]].concat(), v.clone());
            }
            vec![c]
        }),
    ]
}

/// A string literal in the parser's source: where it starts (a byte
/// offset), its line, and its text, unescaped.
struct Literal {
    at: usize,
    line: usize,
    text: String,
}

/// The string literals in `text`, and `text` with every comment and literal
/// blanked, so the code alone can be searched. A lexer only as deep as the
/// parser's source needs: `//` and `/* */` comments, `"…"` and its escapes,
/// `r"…"` and `r#"…"#`, char literals and lifetimes.
fn lex(text: &str) -> (Vec<Literal>, String) {
    let b = text.as_bytes();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let (mut code, mut lits, mut i) = (Vec::with_capacity(b.len()), Vec::new(), 0);
    while i < b.len() {
        let rest = &b[i..];
        let raw = rest[0] == b'r' && matches!(rest.get(1), Some(b'"' | b'#')) && (i == 0 || !ident(b[i - 1]));
        let end = if rest.starts_with(b"//") {
            i + rest.iter().position(|&c| c == b'\n').unwrap_or(rest.len())
        } else if rest.starts_with(b"/*") {
            i + rest.windows(2).position(|w| w == b"*/").unwrap() + 2
        } else if rest[0] == b'"' || raw {
            let hashes = if raw { rest[1..].iter().take_while(|&&c| c == b'#').count() } else { 0 };
            let open = if raw { hashes + 2 } else { 1 };
            let close = format!("\"{}", "#".repeat(hashes));
            let mut j = open;
            while !rest[j..].starts_with(close.as_bytes()) {
                j += if !raw && rest[j] == b'\\' { 2 } else { 1 };
            }
            let body = &text[i + open..i + j];
            let line = text[..i].matches('\n').count() + 1;
            lits.push(Literal { at: i, line, text: if raw { body.to_string() } else { unescape(body) } });
            i + j + close.len()
        } else if rest[0] == b'\'' {
            let n = text[i + 1..].chars().next().map_or(1, char::len_utf8);
            if rest.get(1) == Some(&b'\\') {
                i + 2 + rest[2..].iter().position(|&c| c == b'\'').unwrap() + 1
            } else if rest.get(1 + n) == Some(&b'\'') {
                i + n + 2
            } else {
                i + 1 // a lifetime
            }
        } else {
            code.push(rest[0]);
            i += 1;
            continue;
        };
        let blank = rest[0] != b'\'' || end > i + 1;
        code.extend(b[i..end].iter().map(|&c| if c == b'\n' || !blank { c } else { b' ' }));
        i = end;
    }
    (lits, String::from_utf8(code).unwrap())
}

/// A Rust string literal's text: `\"`, `\\`, `\n`, `\t`, `\0`, `\u{…}`, and
/// a line continued with `\`.
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('0') => out.push('\0'),
            Some('u') => {
                let hex: String = it.by_ref().skip(1).take_while(|&c| c != '}').collect();
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap());
            }
            Some('\n') => while it.next_if(|c| c.is_whitespace()).is_some() {},
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

/// An advice's text: words, and `{name}` where a value goes that the
/// source doesn't spell out (any text, at least one character).
#[derive(Clone, Debug, PartialEq)]
enum Part {
    Text(String),
    Any(String),
}

/// `text` in [`Part`]s: each `{name}` (or `{}`, `{:…}`) a value, put in by
/// `value` where it knows it; `{{`, `}}` and any other brace as it is.
fn parts(text: &str, value: &dyn Fn(&str) -> Option<String>) -> Vec<Part> {
    let mut out = Vec::new();
    let mut words = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(['{', '}']) {
        words.push_str(&rest[..i]);
        rest = &rest[i..];
        let name_end = rest[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).map(|n| n + 1);
        match name_end {
            _ if rest.starts_with("{{") || rest.starts_with("}}") => {
                words.push(rest.as_bytes()[0] as char);
                rest = &rest[2..];
            }
            Some(n) if rest.starts_with('{') && (rest[n..].starts_with('}') || rest[n..].starts_with(':')) => {
                let name = &rest[1..n];
                let close = rest.find('}').unwrap();
                match value(name).filter(|_| close == n) {
                    Some(v) => words.push_str(&v),
                    None => {
                        if !words.is_empty() {
                            out.push(Part::Text(std::mem::take(&mut words)));
                        }
                        out.push(Part::Any(name.to_string()));
                    }
                }
                rest = &rest[close + 1..];
            }
            _ => {
                words.push(rest.as_bytes()[0] as char);
                rest = &rest[1..];
            }
        }
    }
    words.push_str(rest);
    if !words.is_empty() {
        out.push(Part::Text(words));
    }
    out
}

/// Whether `s` is an advice `t` can give.
fn matches(t: &[Part], s: &str) -> bool {
    filled(t, s).is_some()
}

/// What each `{name}` of `t` is in `s`, if `t` can give `s`.
fn filled<'a>(t: &[Part], s: &'a str) -> Option<Vec<&'a str>> {
    match t.split_first() {
        None => s.is_empty().then(Vec::new),
        Some((Part::Text(w), rest)) => filled(rest, s.strip_prefix(w.as_str())?),
        Some((Part::Any(_), rest)) => (1..=s.len()).filter(|&k| s.is_char_boundary(k)).find_map(|k| {
            let mut v = filled(rest, &s[k..])?;
            v.insert(0, &s[..k]);
            Some(v)
        }),
    }
}

fn shown(t: &[Part]) -> String {
    t.iter()
        .map(|p| match p {
            Part::Text(w) => w.clone(),
            Part::Any(n) => format!("{{{n}}}"),
        })
        .collect()
}

/// One advice the parser's source can give: where, and its text.
pub(super) struct Source {
    file: &'static str,
    line: usize,
    text: Vec<Part>,
}

/// Every advice in the parser's source (module docs), and the advice given
/// as a parameter: a literal's whole advice a `{name}` alone. Of those,
/// `known`'s `{teach}` is read where `known` is called; any other fails.
pub(super) fn sources() -> (Vec<Source>, Vec<Source>) {
    let src: Vec<_> = parser_source()
        .into_iter()
        .map(|(file, text, first)| {
            let (lits, code) = lex(&text);
            (file, text, first, lits, code)
        })
        .collect();
    // A `{name}` the source spells out: a `&str` or a number, `const` or `let`.
    let value = |name: &str| {
        src.iter().find_map(|(_, text, _, lits, _)| {
            let named = [format!("const {name}: &str = "), format!("let {name} = ")];
            let lit = named.iter().find_map(|pre| {
                let at = text.find(pre.as_str())? + pre.len();
                lits.iter().find(|l| l.at == at).map(|l| l.text.clone())
            });
            lit.or_else(|| {
                let pre = format!("const {name}: usize = ");
                let n: String = text[text.find(&pre)? + pre.len()..].chars().take_while(char::is_ascii_digit).collect();
                (!n.is_empty()).then_some(n)
            })
        })
    };
    let (mut given, mut passed) = (Vec::new(), Vec::new());
    for (file, _, first, lits, code) in &src {
        let at = |l: &Literal| (*file, first + l.line - 1);
        for l in lits {
            let Some(a) = advice(&l.text) else { continue };
            let text = parts(a, &value);
            let (file, line) = at(l);
            let source = Source { file, line, text };
            if matches!(source.text.as_slice(), [Part::Any(_)]) { passed.push(source) } else { given.push(source) }
        }
        for (i, _) in code.match_indices("known(") {
            let before = code[..i].trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
            if before.len() != i || before.ends_with("fn ") {
                continue;
            }
            let open = i + "known".len();
            let mut depth = 0;
            let close = open
                + code[open..]
                    .char_indices()
                    .find(|&(_, c)| {
                        depth += match c {
                            '(' => 1,
                            ')' => -1,
                            _ => 0,
                        };
                        depth == 0
                    })
                    .unwrap()
                    .0;
            let teach = lits.iter().rfind(|l| l.at > open && l.at < close).expect("known( without a teach line");
            let (file, line) = at(teach);
            given.push(Source { file, line, text: parts(&teach.text, &value) });
        }
    }
    (given, passed)
}

/// Advice the source has that no call can be given, and why.
const NO_CALL_GIVES: [(&str, &str, &str); 1] =
    [("body.rs", "a user's step takes id, label and state", "the user's edit's (message.rs): a call's steps are the agent's")];

/// Every advice the parser's source can give is given by a refused call in
/// the corpus, and followed there, every call it makes is taken (for an
/// advice that lists choices, one of them). No refusal gives a trap, and
/// every advice a refusal gives is one of the source's.
#[test]
fn every_advice_the_parser_can_give_is_followed() {
    let table = advised();
    let (given, passed) = sources();
    let passed: Vec<(&str, String)> = passed.iter().map(|s| (s.file, shown(&s.text))).collect();
    assert_eq!(passed, [("block.rs", "{teach}".to_string())], "advice from a parameter: read where it's called");
    // The source's advice, each text once, with where it is.
    let mut texts: Vec<(Vec<Part>, Vec<String>)> = Vec::new();
    for s in &given {
        let at = format!("{}:{}", s.file, s.line);
        match texts.iter_mut().find(|(t, _)| *t == s.text) {
            Some((_, ats)) => ats.push(at),
            None => texts.push((s.text.clone(), vec![at])),
        }
    }
    let pattern = |a: &Advice| parts(&a.text, &|_| None);
    let mut followed = vec![0; texts.len()];
    let mut used = vec![false; table.len()];
    let mut wrong = Vec::new();
    for case in cases("limits").into_iter().chain(cases("invalid")) {
        if case.get("error").is_none() {
            continue;
        }
        let call = &case["input"];
        let error = parse_call(call).expect_err("a refused case").to_string();
        let Some(a) = advice(&error) else { continue };
        let from: Vec<usize> = (0..texts.len()).filter(|&i| matches(&texts[i].0, a)).collect();
        let [from] = from[..] else {
            wrong.push(format!("{error}: the advice of {} of the source's", from.len()));
            continue;
        };
        let rows: Vec<usize> = (0..table.len()).filter(|&i| matches(&pattern(&table[i]), a)).collect();
        let [i] = rows[..] else {
            wrong.push(format!("{error}: {} rows follow it", rows.len()));
            continue;
        };
        used[i] = true;
        let at = segs(error.split_once(": ").unwrap().0);
        let refusals = |calls: &[Value]| -> Vec<String> {
            assert!(!calls.is_empty(), "{error}: followed, no call");
            calls.iter().filter_map(|c| parse_call(c).err().map(|e| e.to_string())).collect()
        };
        let refused = match &table[i].then {
            Then::Trap(_) => Some("a trap".to_string()),
            Then::Taken(f) => {
                let r = refusals(&f(call, &at));
                (!r.is_empty()).then(|| format!("followed, refused: {r:?}"))
            }
            Then::OneOf(f) => {
                let calls = f(call, &at);
                (refusals(&calls).len() == calls.len()).then(|| "followed, every choice refused".to_string())
            }
            Then::Named(f) => {
                let keys: Vec<&str> = filled(&pattern(&table[i]), a).unwrap()[0].split(" or ").collect();
                let r = refusals(&f(call, &at, &keys));
                (!r.is_empty()).then(|| format!("followed (leaving out {keys:?}), refused: {r:?}"))
            }
        };
        match refused {
            Some(why) => wrong.push(format!("{error}: {why}")),
            None => followed[from] += 1,
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    for (file, text, why) in NO_CALL_GIVES {
        assert!(given.iter().any(|s| s.file == file && shown(&s.text) == text), "{text}: not in {file} ({why})");
    }
    let never: Vec<String> = texts
        .iter()
        .zip(&followed)
        .filter(|((t, _), n)| **n == 0 && !NO_CALL_GIVES.iter().any(|(_, x, _)| shown(t) == *x))
        .map(|((t, ats), _)| format!("{} ({})", shown(t), ats.join(", ")))
        .collect();
    assert!(never.is_empty(), "advice the parser can give that no refused case gives, followed and taken: {never:#?}");
    let unseen: Vec<&str> =
        table.iter().zip(&used).filter(|(t, u)| !**u && !matches!(t.then, Then::Trap(_))).map(|(t, _)| t.text.as_str()).collect();
    assert!(unseen.is_empty(), "advice no refusal gives: {unseen:?}");
    // Counted, so a lexer that misses a literal fails here: a new advice is
    // followed in a case, then counted.
    assert_eq!((given.len(), texts.len()), (59, 58), "the source's advice: lines, texts");
}

/// The traps are traps: followed where they were given, a call is refused
/// at a limit again. B5a's label (past its 100 and the note's 80 together)
/// sent its rest into the note's 80; a series' 33, put or appended, went
/// into an append's 32.
#[test]
fn the_old_advice_was_a_trap() {
    let table = advised();
    let limits = cases("limits");
    let past = |about: &str| limits.iter().find(|c| c["about"] == format!("{about}: one past it")).unwrap()["input"].clone();
    let label = "x".repeat(STEP_LABEL_MAX + STEP_NOTE_MAX + 1);
    let b5a = json!({ "ops": [{ "op": "put", "id": "plan", "kind": "plan", "body": { "steps": [{ "id": "fix", "label": label }] } }] });
    for (trap, call, at) in [
        ("put the rest in its note", b5a, "ops[0].body.steps[0].label"),
        ("an append rolls off the oldest", past("a metric's series (32)"), "ops[0].body.series"),
        ("an append rolls off the oldest", past("numbers one append adds to a series (32)"), "ops[0].append.series"),
    ] {
        let Some(Then::Trap(f)) = table.iter().find(|t| t.text == trap).map(|t| &t.then) else { panic!("{trap}: not a trap") };
        let refused: Vec<String> = f(&call, &segs(at)).iter().filter_map(|c| parse_call(c).err().map(|e| e.to_string())).collect();
        assert!(refused.iter().any(|e| e.contains("at most")), "{trap}, at {at}: followed, taken: {refused:?}");
    }
}
