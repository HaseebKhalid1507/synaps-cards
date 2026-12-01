//! Every refusal's advice, followed (#16's review, round 2): each refusal in
//! `fixtures/blocks/limits.json` and `invalid.json` that gives advice is
//! followed as the advice says, and the call that follows it is taken. The
//! test runs the calls; it doesn't read the advice's words. A metric
//! series' "an append rolls off the oldest", read as a remedy, sent a put's
//! 33 numbers into an append of the same 33, refused the same way. That
//! advice, and the label's old "put the rest in its note" (B5a's chain), are
//! kept here as traps: followed, they're refused, and no refusal may give
//! them.

use cards_spec::block::{
    CALL_MAX_BYTES, GROUP_MAX, HUNKS_MAX, IDS_MAX, METRIC_VALUE_MAX, NOTE_LINES_MAX, NOTE_TEXT_MAX, OPS_MAX, PLAN_STEPS_MAX, SERIES_MAX,
    STATUS_DETAIL_MAX, STATUS_TEXT_MAX, STEP_LABEL_MAX, STEP_NOTE_MAX, parse_call,
};
use serde_json::{Value, json};

use super::limits::cases;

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

/// What following an advice must give.
enum Then {
    /// Every call it makes is taken.
    Taken(Follow),
    /// One of them is (the advice lists choices).
    OneOf(Follow),
    /// None is refused for the same reason (the advice names what a field
    /// takes, not a value for it).
    NotAgain(Follow),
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

/// Every advice a refusal gives, and how it is followed.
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
        taken("give it without id or ids", |call, at| {
            let op = op_path(at);
            let c = without(call, &[op.clone(), vec![Seg::Key("id".into())]].concat());
            vec![without(&c, &[op, vec![Seg::Key("ids".into())]].concat())]
        }),
        taken("only a block can be here", |call, at| vec![with(call, at, json!("group"))]),
        Advice { text: "a plan takes steps".into(), into: Sends::Same, then: Then::NotAgain(Box::new(|call, at| vec![without(call, at)])) },
        taken("item ids are unique in their list", |call, at| vec![with(call, at, json!("fresh"))]),
        taken("give hunks or from, not both", |call, at| {
            vec![without(call, at), without(call, &[&at[..at.len() - 1], &[Seg::Key("from".into())]].concat())]
        }),
        taken("from takes \"edits\"", |call, at| vec![with(call, at, json!("edits"))]),
        taken("an agent's hunk is open, so leave state out", |call, at| vec![without(call, at)]),
        taken("a note takes text", |call, at| vec![without(call, at)]),
    ]
}

/// Every refusal that gives advice, followed: the calls that follow it are
/// taken (or, for an advice that only names what a field takes, not refused
/// again for the same reason), and no refusal gives a trap.
#[test]
fn every_refusal_s_advice_followed_is_taken() {
    let table = advised();
    let mut seen = vec![false; table.len()];
    let mut wrong = Vec::new();
    for case in cases("limits").into_iter().chain(cases("invalid")) {
        if case.get("error").is_none() {
            continue;
        }
        let call = &case["input"];
        let error = parse_call(call).expect_err("a refused case").to_string();
        let Some(a) = advice(&error) else { continue };
        let i = table.iter().position(|t| t.text == a).unwrap_or_else(|| panic!("an advice no one follows here: {a:?} ({error})"));
        seen[i] = true;
        let at = segs(error.split_once(": ").unwrap().0);
        let refusals = |calls: &[Value]| -> Vec<String> {
            assert!(!calls.is_empty(), "{error}: followed, no call");
            calls.iter().filter_map(|c| parse_call(c).err().map(|e| e.to_string())).collect()
        };
        match &table[i].then {
            Then::Trap(_) => wrong.push(format!("{error}: a trap")),
            Then::Taken(f) => {
                let r = refusals(&f(call, &at));
                if !r.is_empty() {
                    wrong.push(format!("{error}: followed, refused: {r:?}"));
                }
            }
            Then::OneOf(f) => {
                let calls = f(call, &at);
                if refusals(&calls).len() == calls.len() {
                    wrong.push(format!("{error}: followed, every choice refused"));
                }
            }
            Then::NotAgain(f) => {
                if refusals(&f(call, &at)).contains(&error) {
                    wrong.push(format!("{error}: followed, refused again"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let unseen: Vec<&str> =
        table.iter().zip(&seen).filter(|(t, s)| !**s && !matches!(t.then, Then::Trap(_))).map(|(t, _)| t.text.as_str()).collect();
    assert!(unseen.is_empty(), "advice no refusal gives: {unseen:?}");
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
