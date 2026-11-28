//! `blocks/2` (B7, docs/blocks.md §1.1, §6.4): `blocks/1` and `at:"top"`,
//! the pinned top strip, against `cards_spec`'s public API:
//! - the catalogs, their grammars and their results (`fixtures/blocks/top.json`,
//!   whose goldens `scripts/oracle_blocks.py` writes), and `blocks/1` read the
//!   same as before under `blocks/2`;
//! - the binding: a result names the lowest catalog its call is in, and a
//!   reader binds only the catalogs it reads, so a `blocks/1` reader reads a
//!   `blocks/2` call as a plain row, none of its ops applied (§1.6);
//! - the fold's strip: one note or status, its cap of 1, and what every op
//!   does to it, in the history, the overlay and a re-fold, over seeded
//!   streams too.

use std::path::PathBuf;

use cards_spec::block::{self, CATALOG, CATALOG_MAX, CATALOG_TOP, Generation, Kind, Receipt, Ref, parse_call, parse_call_in};
use cards_spec::board::{Board, Did, Event, Outcome, Place, Pos, Refold, State, Why};
use cards_spec::sanitize::{Lines, refused_char, ui_sanitize};
use cards_spec::{ERROR_MESSAGE_MAX, ERROR_PATH_MAX};
use serde_json::{Value, json};

fn cases(name: &str) -> Vec<Value> {
    let p = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/blocks")).join(name);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let v: Value = serde_json::from_str(&text).unwrap();
    v["cases"].as_array().unwrap().clone()
}

fn about(c: &Value) -> &str {
    c["about"].as_str().unwrap()
}

fn one_safe_line(e: &str) -> bool {
    e.chars().count() <= ERROR_PATH_MAX + 2 + ERROR_MESSAGE_MAX && ui_sanitize(e, Lines::Single) == e && refused_char(e).is_none()
}

/// `blocks/1`'s refusal of `at:"top"`, as 5e1f872 words it.
fn not_in_blocks_1(op: usize) -> String {
    format!("ops[{op}].at: \"top\" is not in blocks/1; use {{\"after\":\"<id>\"}}, or leave at out to place it here")
}

fn status_on_top(id: &str) -> Value {
    json!({"op":"put","id":id,"kind":"status","title":"Close the refresh race","at":"top","body":{"text":"Bisecting the cutoff"}})
}

fn note(id: &str) -> Value {
    json!({"op":"put","id":id,"kind":"note","body":{"text":"Two refreshes read one token"}})
}

fn r(id: &str) -> Ref {
    Ref::parse(id).unwrap()
}

// ── The catalogs ─────────────────────────────────────────────────────────

#[test]
fn the_catalogs() {
    assert_eq!((CATALOG, CATALOG_TOP, CATALOG_MAX), (1, 2, 2));
    let call = json!({ "ops": [status_on_top("mission")] });
    // `blocks/1` is the default grammar, and refuses the strip as 5e1f872 did.
    assert_eq!(parse_call(&call).map(|_| ()).unwrap_err().to_string(), not_in_blocks_1(0));
    assert_eq!(parse_call_in(&call, CATALOG).map(|_| ()).unwrap_err().to_string(), not_in_blocks_1(0));
    let b = parse_call_in(&call, CATALOG_TOP);
    assert!(b.is_ok(), "{b:?}");
    let b = b.unwrap();
    assert_eq!(b.catalog(), CATALOG_TOP);
    assert!(b.receipt().to_string().starts_with("ok 1 ops (blocks/2 #"), "{}", b.receipt());
    // A catalog past this build's is read as its newest.
    assert_eq!(parse_call_in(&call, 7), Ok(b));
}

/// `top.json`: every case under `blocks/2` against the oracle's goldens (a
/// fixed point, too), and under `blocks/1` against its refusal.
#[test]
fn top_calls() {
    let all = cases("top.json");
    let (mut valid, mut refused, mut top) = (0, 0, 0);
    for c in &all {
        let about = about(c);
        let two = parse_call_in(&c["input"], CATALOG_TOP);
        match c.get("error") {
            Some(error) => {
                let e = two.as_ref().map(|_| ()).expect_err(about).to_string();
                assert_eq!(e, *error, "{about}");
                assert!(one_safe_line(&e), "{about}: {e}");
                refused += 1;
            }
            None => {
                assert!(two.is_ok(), "{about}: {two:?}");
                let b = two.as_ref().unwrap();
                let v = serde_json::to_value(b).unwrap();
                assert_eq!(v, c["normalized"], "{about}");
                assert_eq!(b.digest().to_string(), c["digest"], "{about}");
                let receipt = b.receipt();
                assert_eq!(receipt.to_string(), c["result"], "{about}");
                assert!(receipt.to_string().len() <= block::RESULT_MAX_BYTES, "{about}");
                let parsed = Receipt::parse(c["result"].as_str().unwrap()).unwrap();
                assert!(parsed.binds_in(b, CATALOG_TOP), "{about}");
                assert_eq!(parsed.binds(b), b.catalog() == CATALOG, "{about}: a blocks/1 reader binds only blocks/1");
                assert_eq!(parse_call_in(&v, CATALOG_TOP).as_ref(), Ok(b), "{about}: a fixed point");
                let tops = v["ops"].as_array().unwrap().iter().any(|o| o["at"] == "top");
                assert_eq!(b.catalog(), if tops { CATALOG_TOP } else { CATALOG }, "{about}");
                top += usize::from(tops);
                valid += 1;
            }
        }
        let one = parse_call(&c["input"]).map_err(|e| e.to_string());
        match c.get("blocks_1") {
            Some(line) => {
                assert_eq!(one.as_ref().map(|_| ()), Err(&line.as_str().unwrap().to_string()), "{about}");
                assert!(one_safe_line(line.as_str().unwrap()), "{about}");
            }
            None => assert_eq!(one, two.map_err(|e| e.to_string()), "{about}: the same in both catalogs"),
        }
    }
    assert_eq!((valid, top, refused), (5, 4, 9), "{} cases", all.len());
}

/// Every case of `blocks/1`'s corpus reads the same under `blocks/2`: the
/// same batch, digest and `blocks/1` result, or the same refusal. The one
/// exception is the note put on top, which `blocks/2` takes.
#[test]
fn the_blocks_1_corpus_reads_the_same_under_blocks_2() {
    let mut all = cases("valid.json");
    all.extend(cases("invalid.json"));
    all.extend(cases("limits.json"));
    let mut differ = Vec::new();
    for c in &all {
        let one = parse_call(&c["input"]);
        let two = parse_call_in(&c["input"], CATALOG_TOP);
        if one == two {
            if let Ok(b) = &one {
                assert_eq!(b.receipt().to_string(), c["result"], "{}", about(c));
                assert_eq!(b.catalog(), CATALOG, "{}", about(c));
            }
            continue;
        }
        differ.push(about(c).to_string());
        assert!(two.as_ref().is_ok_and(|b| b.catalog() == CATALOG_TOP && b.receipt().to_string().contains("(blocks/2 #")), "{two:?}");
    }
    assert_eq!(differ, ["§1.1: at:\"top\" is blocks/2's"]);
    assert!(all.len() >= 180, "{}", all.len());
}

/// A result names the lowest catalog its call is in (§1.6), and binds only
/// for a reader of that catalog, with exactly that catalog: never a
/// catalog the reader doesn't read, nor a `blocks/2` stamp on a call that
/// `blocks/1` holds, nor `blocks/1` on a top call.
#[test]
fn a_result_binds_only_where_its_catalog_is_read() {
    let one = parse_call(&json!({ "ops": [note("cause")] })).unwrap();
    let two = parse_call_in(&json!({ "ops": [note("cause"), status_on_top("mission")] }), CATALOG_TOP);
    assert!(two.is_ok(), "{two:?}");
    let two = two.unwrap();
    assert_eq!((one.catalog(), two.catalog()), (CATALOG, CATALOG_TOP));
    let stamp = |b: &block::Batch, catalog: u32| Receipt { catalog, ..b.receipt() };
    for (what, batch, receipt, reads_1, reads_2) in [
        ("blocks/1, as stamped", &one, one.receipt(), true, true),
        ("blocks/2, as stamped", &two, two.receipt(), false, true),
        ("a blocks/1 call stamped blocks/2", &one, stamp(&one, 2), false, false),
        ("a top call stamped blocks/1", &two, stamp(&two, 1), false, false),
        ("a catalog no build knows", &one, stamp(&one, 3), false, false),
        ("blocks/3 on a top call", &two, stamp(&two, 3), false, false),
    ] {
        assert_eq!(receipt.binds_in(batch, CATALOG), reads_1, "{what}");
        assert_eq!(receipt.binds(batch), reads_1, "{what}: binds is the blocks/1 reader's");
        assert_eq!(receipt.binds_in(batch, CATALOG_TOP), reads_2, "{what}");
        // Read back from its line, the same.
        let line = Receipt::parse(&receipt.to_string()).unwrap();
        assert_eq!(line.binds_in(batch, CATALOG_TOP), reads_2, "{what}");
    }
    assert_eq!(two.receipt().to_string(), format!("ok 2 ops (blocks/2 #{})", two.digest()));
    assert_eq!(one.receipt().to_string(), format!("ok 1 ops (blocks/1 #{})", one.digest()));
}

/// The schema: `blocks/1`'s is `schema-blocks.json` as 5e1f872 has it (B5's
/// baseline, frozen in `fixtures/blocks/b5-baseline/`); `blocks/2`'s differs
/// only in `at`, which takes `"top"` as well.
#[test]
fn the_schemas() {
    let p = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/blocks/b5-baseline/schema-blocks.json"));
    let one: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    assert_eq!(serde_json::from_str::<Value>(block::SCHEMA).unwrap(), one);
    assert_eq!(block::schema(CATALOG), one);
    let mut two = block::schema(CATALOG_TOP);
    let at = &mut two["properties"]["ops"]["items"]["properties"]["at"];
    let was = one["properties"]["ops"]["items"]["properties"]["at"].clone();
    assert_eq!(*at, json!({ "oneOf": [was.clone(), { "enum": ["top"] }] }));
    *at = was;
    assert_eq!(two, one, "nothing else differs");
}

// ── The board ────────────────────────────────────────────────────────────

fn generation() -> Generation {
    Generation::of(&json!({"role":"user","content":"start"}))
}

/// A history the board reads: block calls, each alone in its message with
/// its result as a `blocks/2` extension writes it, and user messages.
#[derive(Clone, Default)]
struct History {
    events: Vec<Event>,
    tools: usize,
}

impl History {
    /// One call of `ops`, its result and the results' end: the call's
    /// position.
    fn call(&mut self, ops: Value) -> usize {
        let at = self.pending(ops);
        let Event::Call { tool_id, input, .. } = self.events[at].clone() else { unreachable!() };
        let text = match parse_call_in(&input, CATALOG_TOP) {
            Ok(b) => b.receipt().to_string(),
            Err(e) => format!("cards_block: {e}"),
        };
        self.events.push(Event::Result { tool_id, text });
        self.events.push(Event::ResultsEnd);
        at
    }

    /// One call of `ops`, no result yet: its position.
    fn pending(&mut self, ops: Value) -> usize {
        self.tools += 1;
        let at = self.events.len();
        self.events.push(Event::Call {
            tool_id: format!("toolu_{:03}", self.tools),
            name: "cards_block".into(),
            input: json!({ "ops": ops }),
        });
        at
    }

    fn user(&mut self, text: &str) {
        self.events.push(Event::User { text: text.into() });
    }

    fn board(&self, catalog: u32) -> Board {
        let mut b = Board::new(generation()).reading(catalog);
        b.read(&self.events);
        b
    }

    fn state(&self, catalog: u32) -> State {
        self.board(catalog).view(&self.events)
    }
}

/// The last log line about `id`'s op at `call`.
fn outcome(s: &State, call: usize, id: &str) -> Option<Outcome> {
    s.log().filter(|l| l.at.event == call && l.id == Some(r(id))).last().map(|l| l.outcome.clone())
}

fn top_id(s: &State) -> Option<String> {
    s.top().map(|b| b.id.to_string())
}

fn place(s: &State, id: &str) -> Option<Place> {
    s.block(&r(id)).map(|b| b.place)
}

#[test]
fn a_put_on_top_takes_the_strip() {
    let mut h = History::default();
    let c = h.call(json!([status_on_top("mission")]));
    let s = h.state(CATALOG_TOP);
    assert_eq!(top_id(&s), Some("mission".into()));
    assert_eq!(place(&s, "mission"), Some(Place::Top(c)), "anchored at its op, where an unpinned strip draws");
    assert_eq!(s.list(Place::Top(c)), [r("mission")]);
    assert_eq!(outcome(&s, c, "mission"), Some(Outcome::Applied));
    assert_eq!(s.block(&r("mission")).unwrap().place.target(), block::Target::Top);
    assert_eq!(s.lists().map(|(p, _)| p).collect::<Vec<_>>(), [Place::Top(c)]);
    // A note goes on top too.
    let mut h = History::default();
    let c = h.call(json!([{"op":"put","id":"goal","kind":"note","at":"top","body":{"text":"Ship the fix"}}]));
    assert_eq!(place(&h.state(CATALOG_TOP), "goal"), Some(Place::Top(c)));
}

/// The cap of 1 (§6.4): while a block holds the strip, a put on top goes
/// here, marked, and a move to the top is skipped, marked. Once it leaves,
/// the next one takes it.
#[test]
fn the_strip_holds_one() {
    let mut h = History::default();
    h.call(json!([status_on_top("mission")]));
    let c2 = h.call(json!([status_on_top("second")]));
    let s = h.state(CATALOG_TOP);
    assert_eq!(top_id(&s), Some("mission".into()));
    assert_eq!(place(&s, "second"), Some(Place::Transcript(c2)), "here, at its own call");
    assert_eq!(outcome(&s, c2, "second"), Some(Outcome::Here));
    assert_eq!(s.block(&r("second")).unwrap().skipped, Some(Pos { event: c2, op: Some(0) }), "marked");
    let c3 = h.call(json!([{"op":"move","id":"second","at":"top"}]));
    let s = h.state(CATALOG_TOP);
    assert_eq!(outcome(&s, c3, "second"), Some(Outcome::Skipped(Why::TopTaken)));
    assert_eq!((top_id(&s), place(&s, "second")), (Some("mission".into()), Some(Place::Transcript(c2))));
    // The top block moved to the top again: re-anchored, still alone.
    let c4 = h.call(json!([{"op":"move","id":"mission","at":"top"}]));
    let s = h.state(CATALOG_TOP);
    assert_eq!((place(&s, "mission"), outcome(&s, c4, "mission")), (Some(Place::Top(c4)), Some(Outcome::Applied)));
    // It leaves (here, in the transcript), and the other takes the strip.
    let c5 = h.call(json!([{"op":"move","id":"mission"}, {"op":"move","id":"second","at":"top"}]));
    let s = h.state(CATALOG_TOP);
    assert_eq!((place(&s, "mission"), place(&s, "second")), (Some(Place::Transcript(c5)), Some(Place::Top(c5))));
    assert_eq!(top_id(&s), Some("second".into()));
    // Removed, the strip is free; to the rail, too.
    h.call(json!([{"op":"remove","id":"second"}, status_on_top("third")]));
    let s = h.state(CATALOG_TOP);
    assert_eq!((top_id(&s), place(&s, "second")), (Some("third".into()), None));
    h.call(json!([{"op":"move","id":"third","target":"rail"}, {"op":"move","id":"mission","at":"top"}]));
    let s = h.state(CATALOG_TOP);
    assert_eq!((place(&s, "third"), top_id(&s)), (Some(Place::Rail(block::Slot::Upper)), Some("mission".into())));
    assert_eq!(s.lists().filter(|(p, _)| matches!(p, Place::Top(_))).map(|(_, l)| l.len()).collect::<Vec<_>>(), [1]);
}

/// One note or status: a move of another kind to the top is skipped, and a
/// replace of the top block keeps it there only as a note or a status.
#[test]
fn the_strip_takes_a_note_or_a_status() {
    let mut h = History::default();
    let c1 = h.call(json!([
        {"op":"put","id":"plan","kind":"plan","body":{"steps":[{"id":"fix","label":"Fix"}]}},
        {"op":"put","id":"metric","kind":"metric","slot":"end","body":{"label":"L","value":"1"}},
        {"op":"move","id":"plan","at":"top"},
        {"op":"move","id":"metric","at":"top"}
    ]));
    let s = h.state(CATALOG_TOP);
    assert_eq!(top_id(&s), None);
    assert_eq!(outcome(&s, c1, "plan"), Some(Outcome::Skipped(Why::TopKind)));
    assert_eq!(outcome(&s, c1, "metric"), Some(Outcome::Skipped(Why::TopKind)));
    assert_eq!((place(&s, "plan"), place(&s, "metric")), (Some(Place::Transcript(c1)), Some(Place::Rail(block::Slot::End))));
    let c2 = h.call(json!([status_on_top("mission")]));
    let tag = h.state(CATALOG_TOP).block(&r("mission")).unwrap().tag;
    let c3 = h.call(json!([{"op":"replace","id":"mission","kind":"plan","body":{"steps":[{"id":"a","label":"A"}]},"why":"a plan now"}]));
    let s = h.state(CATALOG_TOP);
    assert_eq!(outcome(&s, c3, "mission"), Some(Outcome::Skipped(Why::TopKind)));
    let m = s.block(&r("mission")).unwrap();
    assert_eq!((m.kind, m.tag, m.place), (Kind::Status, tag, Place::Top(c2)), "unchanged");
    let c4 = h.call(json!([{"op":"replace","id":"mission","kind":"note","body":{"text":"The race is fixed"},"why":"done"}]));
    let s = h.state(CATALOG_TOP);
    let m = s.block(&r("mission")).unwrap();
    assert_eq!(outcome(&s, c4, "mission"), Some(Outcome::Applied));
    assert_eq!((m.kind, m.place, m.rev), (Kind::Note, Place::Top(c2), 1), "a new incarnation, in its place");
    assert_ne!(m.tag, tag);
    // A group doesn't go on top.
    let c5 = h.call(json!([note("a"), note("b"), {"op":"merge","into":"grp","ids":["a","b"]}, {"op":"move","id":"grp","at":"top"}]));
    let s = h.state(CATALOG_TOP);
    assert_eq!(outcome(&s, c5, "grp"), Some(Outcome::Skipped(Why::TopKind)));
    assert_eq!(top_id(&s), Some("mission".into()));
}

/// Nothing goes after the top block, and it joins no group; the other ops
/// act on it as on any block.
#[test]
fn the_top_block_among_the_other_ops() {
    let mut h = History::default();
    let c1 = h.call(json!([status_on_top("mission"), note("a"), note("b")]));
    // at.after the top block: a put goes here, marked; a move is skipped.
    let c2 = h.call(json!([
        {"op":"put","id":"c","kind":"note","at":{"after":"mission"},"body":{"text":"c"}},
        {"op":"move","id":"a","at":{"after":"mission"}}
    ]));
    let s = h.state(CATALOG_TOP);
    assert_eq!((place(&s, "c"), outcome(&s, c2, "c")), (Some(Place::Transcript(c2)), Some(Outcome::Here)));
    assert_eq!((place(&s, "a"), outcome(&s, c2, "a")), (Some(Place::Transcript(c1)), Some(Outcome::Skipped(Why::After))));
    assert_eq!(s.list(Place::Top(c1)), [r("mission")]);
    // A merge skips it as a member, wherever it is named, and groups the rest.
    for ids in [json!(["mission", "a", "b"]), json!(["a", "mission", "b"])] {
        let mut h = h.clone();
        let c = h.call(json!([{"op":"merge","into":"grp","ids":ids}]));
        let s = h.state(CATALOG_TOP);
        assert_eq!(outcome(&s, c, "mission"), Some(Outcome::Skipped(Why::OnTop)), "{ids}");
        let g = s.block(&r("grp"));
        assert!(g.is_some(), "{ids}: the others are grouped");
        assert_eq!(g.unwrap().members().iter().map(|m| m.as_str()).collect::<Vec<_>>(), ["a", "b"], "{ids}");
        assert_eq!((top_id(&s), s.block(&r("mission")).unwrap().group.clone()), (Some("mission".into()), None));
    }
    // Patch, collapse: in place. Dismissed, it still holds the strip, and
    // can't be moved; removed, the strip is free.
    let c3 = h.call(json!([{"op":"patch","id":"mission","set":{"text":"Halfway"}}, {"op":"collapse","id":"mission"}]));
    let s = h.state(CATALOG_TOP);
    let m = s.block(&r("mission")).unwrap();
    assert_eq!((m.place, m.rev, m.collapsed), (Place::Top(c1), 2, true));
    assert_eq!(outcome(&s, c3, "mission"), Some(Outcome::Applied));
    h.user("thanks\n[block mission v1 dismissed]");
    let c4 = h.call(json!([{"op":"move","id":"mission"}, status_on_top("second")]));
    let s = h.state(CATALOG_TOP);
    assert!(s.visibility().dismissed(r("mission").block().unwrap()));
    assert_eq!(outcome(&s, c4, "mission"), Some(Outcome::Skipped(Why::Dismissed)));
    assert_eq!((top_id(&s), place(&s, "second")), (Some("mission".into()), Some(Place::Transcript(c4))));
    let c5 = h.call(json!([{"op":"remove","id":"mission"}, {"op":"move","id":"second","at":"top"}]));
    let s = h.state(CATALOG_TOP);
    assert_eq!((top_id(&s), place(&s, "second")), (Some("second".into()), Some(Place::Top(c5))));
}

/// The top block counts toward the 32 live blocks (§1.7).
#[test]
fn the_top_block_counts_toward_the_32() {
    let mut h = History::default();
    h.call(json!([status_on_top("mission")]));
    for k in 0..2 {
        let ops: Vec<Value> = (0..16).map(|i| note(&format!("n{}", 16 * k + i))).collect();
        h.call(json!(ops));
    }
    let s = h.state(CATALOG_TOP);
    assert_eq!((s.live(), top_id(&s)), (block::LIVE_MAX, Some("mission".into())));
    assert!(s.block(&r("n30")).is_some() && s.block(&r("n31")).is_none(), "the 33rd put is skipped");
}

/// §1.6: a `blocks/1` reader, the default `Board` as 5e1f872's, reads a
/// `blocks/2` call as a plain row: none of its ops apply, its other ops
/// included, as if it had been refused. The `blocks/1` calls around it bind.
#[test]
fn a_blocks_1_reader_reads_a_blocks_2_call_as_a_plain_row() {
    let mut h = History::default();
    let c1 = h.call(json!([note("cause")]));
    let c2 = h.call(json!([status_on_top("mission"), note("other")]));
    let c3 = h.call(json!([{"op":"patch","id":"mission","set":{"text":"Halfway"}}, {"op":"patch","id":"cause","set":{"text":"Found it"}}]));
    let two = h.state(CATALOG_TOP);
    assert_eq!((top_id(&two), place(&two, "other")), (Some("mission".into()), Some(Place::Transcript(c2))));
    assert_eq!(two.block(&r("mission")).unwrap().rev, 2);

    let one = h.state(CATALOG);
    assert_eq!(one, h.board(CATALOG).bound(&h.events));
    assert_eq!(one, Board::fold(generation(), &h.events).view(&h.events), "the default board reads blocks/1");
    assert_eq!(Board::new(generation()).catalog(), CATALOG);
    assert_eq!(h.board(CATALOG_TOP).catalog(), CATALOG_TOP);
    assert_eq!((top_id(&one), place(&one, "mission"), place(&one, "other")), (None, None, None));
    assert_eq!(place(&one, "cause"), Some(Place::Transcript(c1)));
    assert_eq!(one.block(&r("cause")).unwrap().rev, 2, "the next blocks/1 call binds");
    let plain: Vec<_> = one.log().filter(|l| l.at.event == c2).collect();
    assert_eq!(plain.len(), 1, "one line for the call");
    assert_eq!((plain[0].did, &plain[0].outcome, &plain[0].id), (Did::Call, &Outcome::Unbound, &None));
    assert_eq!(outcome(&one, c3, "mission"), Some(Outcome::Skipped(Why::NotThere)));
    // The same as the history with that call refused.
    let mut refused = h.clone();
    if let Event::Result { text, .. } = &mut refused.events[c2 + 1] {
        *text = format!("cards_block: {}", not_in_blocks_1(0));
    }
    assert_eq!(one, refused.state(CATALOG));
    // And a catalog past this build's reads what this build knows.
    assert_eq!(h.state(CATALOG_MAX + 5), two);
}

/// The overlay (§1.7): a top call without its result yet draws, pending,
/// only for a reader of `blocks/2`; the bound prefix stops before it.
#[test]
fn a_pending_top_call_draws_only_where_blocks_2_is_read() {
    let mut h = History::default();
    h.call(json!([note("cause")]));
    let c = h.pending(json!([status_on_top("mission")]));
    let two = h.board(CATALOG_TOP);
    let view = two.view(&h.events);
    let m = view.top();
    assert!(m.is_some_and(|m| m.pending && m.place == Place::Top(c)), "{m:?}");
    assert_eq!(two.bound(&h.events).top(), None);
    let one = h.board(CATALOG);
    assert_eq!(one.view(&h.events).top(), None);
    assert!(one.view(&h.events).log().any(|l| l.at.event == c && l.outcome == Outcome::Unbound));
    // Its result lands: the history's fold is the overlay, settled.
    let tool_id = match &h.events[c] {
        Event::Call { tool_id, .. } => tool_id.clone(),
        _ => unreachable!(),
    };
    let receipt = parse_call_in(&json!({ "ops": [status_on_top("mission")] }), CATALOG_TOP).unwrap().receipt();
    h.events.push(Event::Result { tool_id, text: receipt.to_string() });
    h.events.push(Event::ResultsEnd);
    let s = h.state(CATALOG_TOP);
    assert!(s.top().is_some_and(|m| !m.pending && m.place == Place::Top(c)));
}

/// A re-fold reads what its board reads: a top op's revision is there for
/// a `blocks/2` reader, and never bound for a `blocks/1` one.
#[test]
fn a_refold_reads_what_its_board_reads() {
    let mut h = History::default();
    h.call(json!([note("cause")]));
    let c = h.call(json!([status_on_top("mission"), {"op":"patch","id":"mission","set":{"text":"Halfway"}}]));
    h.call(json!([{"op":"patch","id":"mission","set":{"text":"Done"}}]));
    let target = cards_spec::board::Target::Revision(Pos { event: c, op: Some(0) });
    let run = |catalog: u32| {
        let mut rf = Refold::to(generation(), &h.events, target).unwrap().reading(catalog);
        while !rf.step(64).unwrap() {}
        rf.state().map(|s| (top_id(s), s.block(&r("mission")).map(|b| (b.rev, b.place))))
    };
    assert_eq!(run(CATALOG_TOP), Some((Some("mission".into()), Some((1, Place::Top(c))))));
    assert_eq!(run(CATALOG), None, "its call never bound");
    // Every record of a blocks/2 history re-folds to its revision.
    let s = h.board(CATALOG_TOP).bound(&h.events);
    let records: Vec<_> = s.records_of(s.block(&r("mission")).unwrap().tag).map(|rec| (rec.at, rec.rev)).collect();
    assert_eq!(records.len(), 3);
    for (at, rev) in records {
        let mut rf = Refold::to(generation(), &h.events, cards_spec::board::Target::Revision(at)).unwrap().reading(CATALOG_TOP);
        while !rf.step(64).unwrap() {}
        assert_eq!(rf.state().and_then(|s| s.block(&r("mission"))).map(|b| b.rev), Some(rev), "{at:?}");
    }
}

// ── Seeded streams ───────────────────────────────────────────────────────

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
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

const IDS: [&str; 6] = ["m", "n", "p", "q", "s", "g"];

fn body(kind: &str, r: &mut Rng) -> Value {
    match kind {
        "note" => json!({"text": format!("note {}", r.below(9))}),
        "status" => json!({"text": format!("status {}", r.below(9))}),
        _ => json!({"steps":[{"id":"fix","label":"Fix"}]}),
    }
}

/// One op, often a top one, valid or not.
fn op(r: &mut Rng) -> Value {
    let id = *r.pick(&IDS);
    let kind = *r.pick(&["note", "status", "plan"]);
    match r.below(8) {
        0 | 1 => {
            let mut v = json!({"op":"put","id":id,"kind":kind,"body":body(kind, r)});
            match r.below(5) {
                0 | 1 => v["at"] = json!("top"),
                2 => v["at"] = json!({"after": *r.pick(&IDS)}),
                3 => v["slot"] = json!("end"),
                _ => {}
            }
            v
        }
        2 | 3 => {
            let mut v = json!({"op":"move","id":id});
            match r.below(5) {
                0 | 1 => v["at"] = json!("top"),
                2 => v["at"] = json!({"after": *r.pick(&IDS)}),
                3 => v["target"] = json!("rail"),
                _ => {}
            }
            v
        }
        4 => json!({"op":"replace","id":id,"kind":kind,"body":body(kind, r)}),
        5 => json!({"op":"patch","id":id,"set":{"text":"t"}}),
        6 => json!({"op":"merge","into":"g","ids":[*r.pick(&IDS[..5]), *r.pick(&IDS[..5])]}),
        _ => json!({"op":"remove","id":id}),
    }
}

/// A seeded history of top-heavy calls (some refused), now and then a
/// dismissal.
fn stream(r: &mut Rng, calls: usize) -> History {
    let mut h = History::default();
    for _ in 0..calls {
        let ops: Vec<Value> = (0..1 + r.below(3)).map(|_| op(r)).collect();
        h.call(json!(ops));
        if r.chance(10) {
            h.user(&format!("ok\n[block {} v{} dismissed]", r.pick(&IDS), 1 + r.below(4)));
        }
    }
    h
}

/// The strip's invariant: at most one block on top, a note or a status,
/// listed once, in no group, and [`State::top`] is it.
fn check_strip(s: &State, what: &str) {
    let tops: Vec<(Place, &[Ref])> = s.lists().filter(|(p, _)| matches!(p, Place::Top(_))).collect();
    assert!(tops.len() <= 1 && tops.iter().all(|(_, l)| l.len() == 1), "{what}: {tops:?}");
    let on: Vec<&cards_spec::board::Block> = s.blocks().filter(|b| matches!(b.place, Place::Top(_))).collect();
    assert_eq!(on.len(), tops.len(), "{what}");
    for b in &on {
        assert!(matches!(b.kind, Kind::Note | Kind::Status) && b.group.is_none() && b.id.block().is_some(), "{what}: {b:?}");
        assert_eq!(tops[0], (b.place, std::slice::from_ref(&b.id)), "{what}");
    }
    assert_eq!(s.top().map(|b| &b.id), on.first().map(|b| &b.id), "{what}");
    assert!(s.live() <= block::LIVE_MAX, "{what}");
}

#[test]
fn seeded_streams_keep_one_block_on_top() {
    let mut r = Rng(0xb770_9a11);
    let mut seen = [0usize; 4];
    for case in 0..60 {
        let h = stream(&mut r, 30);
        // At every event, for a blocks/2 reader.
        let mut b = Board::new(generation()).reading(CATALOG_TOP);
        for i in 0..h.events.len() {
            b.read(&h.events[..=i]);
            check_strip(&b.view(&h.events[..=i]), &format!("case {case} event {i}"));
        }
        let s = b.view(&h.events);
        seen[0] += usize::from(s.top().is_some());
        seen[1] += s.log().filter(|l| l.outcome == Outcome::Skipped(Why::TopTaken)).count();
        seen[2] += s.log().filter(|l| l.outcome == Outcome::Skipped(Why::TopKind)).count();
        seen[3] += s.log().filter(|l| l.outcome == Outcome::Skipped(Why::OnTop)).count();
        // Any split folds to the whole.
        for k in [0, h.events.len() / 3, h.events.len() / 2, h.events.len()] {
            let mut part = Board::new(generation()).reading(CATALOG_TOP);
            part.read(&h.events[..k]);
            part.read(&h.events);
            assert_eq!(part.view(&h.events), s, "case {case} split at {k}");
        }
        // A blocks/1 reader: no strip, and the history read as if every
        // top call had been refused.
        let one = h.state(CATALOG);
        assert!(one.top().is_none() && one.blocks().all(|b| !matches!(b.place, Place::Top(_))), "case {case}");
        let mut refused = h.clone();
        for e in &mut refused.events {
            if let Event::Result { text, .. } = e
                && text.contains("(blocks/2 #")
            {
                *text = "cards_block: refused".into();
            }
        }
        assert_eq!(one, refused.state(CATALOG), "case {case}");
    }
    assert!(seen.iter().all(|&n| n > 0), "{seen:?}: on top, taken, kind, member");
}
