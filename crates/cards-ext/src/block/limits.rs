//! The definition names every length limit a call can be refused for, and
//! no refusal's advice sends the model into a limit the advice doesn't name
//! (B5a's full run, `eval/evidence/b5a-result.md` on synaps-cards #14: every
//! turn over the closing-call limit came from a refused put over a cap the
//! definition never declared, and twice a label's advice, "put the rest in
//! its note", led straight into the note's 80).
//!
//! **The definition** is what `initialize` declares for `block`: the
//! description and `schema-blocks.json`. **Every limit** is every bound of
//! `fixtures/blocks/limits.json`, the oracle's list of each numeric bound at N
//! and at N + 1 (`scripts/oracle_blocks.py`). A bound with no row in
//! [`DECLARED`] fails, so a new bound needs its declaration first.

use cards_spec::block::{
    BLOCK_ID_MAX, CALL_MAX_BYTES, DIFF_FILE_MAX, DIFF_LINE_MAX, DIFF_LINES_MAX, DIFF_MAX_BYTES, FILE_MAX_BYTES, FILE_NOTE_MAX,
    FILE_PATH_MAX, GROUP_MAX, HUNK_AT_MAX, HUNKS_MAX, IDS_MAX, ITEM_ID_MAX, METRIC_LABEL_MAX, METRIC_MAX_BYTES, METRIC_VALUE_MAX,
    NOTE_LINES_MAX, NOTE_MAX_BYTES, NOTE_TEXT_MAX, OPS_MAX, PLAN_MAX_BYTES, PLAN_STEPS_MAX, SERIES_MAX, STATUS_DETAIL_MAX,
    STATUS_MAX_BYTES, STATUS_TEXT_MAX, STEP_LABEL_MAX, STEP_NOTE_MAX, SUMMARY_MAX, TITLE_MAX, WHY_MAX, parse_call,
};
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::tool::initialize;

/// `fixtures/blocks/<name>.json`'s cases, as `tests.rs` reads them.
fn cases(name: &str) -> Vec<Value> {
    let path = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/blocks")).join(format!("{name}.json"));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    v["cases"].as_array().unwrap().clone()
}

/// Where the definition names a bound.
enum Named {
    /// A keyword on a schema property: its JSON pointer, the keyword, the number.
    Schema(&'static str, &'static str, usize),
    /// In the `body` property's sketch, within the kind's part (`plan {…}<=4096B`).
    Body(&'static str, String),
    /// In the schema's `id` property (the id pattern).
    Id(String),
    /// In the description.
    Description(String),
    /// Not a length a shape the definition allows can reach, and why.
    Exempt(&'static str),
}

/// A row: the bound as `limits.json` names it (its `about`, less ": at the
/// bound" or ": one past it"), what its refusal says, and where the
/// definition names it.
struct Row {
    about: &'static str,
    refusal_says: String,
    named: Named,
}

fn row(about: &'static str, refusal_says: String, named: Named) -> Row {
    Row { about, refusal_says, named }
}

fn chars(n: usize) -> String {
    format!("at most {n} characters")
}

fn bytes(n: usize, kind: &str) -> String {
    format!("over {n} bytes for a {kind}")
}

/// Each bound and its declaration, from the constants: a constant changed
/// without the definition fails here.
fn declared() -> Vec<Row> {
    use Named::*;
    let body = |kind: &'static str, token: String| Body(kind, token);
    vec![
        row("ops in a call (16)", format!("at most {OPS_MAX} "), Schema("/properties/ops", "maxItems", OPS_MAX)),
        row(
            "a call's bytes (8192)",
            format!("over {CALL_MAX_BYTES} bytes"),
            Description(format!("({} KiB at most)", CALL_MAX_BYTES / 1024)),
        ),
        row(
            "an op's depth (6, scalars counted)",
            "nests at most 6 levels".into(),
            Exempt("the deepest shape the sketch allows, a hunk's line, is at the bound (its case in limits.json)"),
        ),
        row("a block id (24 characters)", format!("{{0,{}}}", BLOCK_ID_MAX - 1), Id(format!("{{0,{}}}", BLOCK_ID_MAX - 1))),
        row("an item id (24 characters)", format!("{{0,{}}}", ITEM_ID_MAX - 1), Id(format!("{{0,{}}}$ (item ids too)", ITEM_ID_MAX - 1))),
        row(
            "a path's field name (16 characters; no kind has one this long)",
            "not a".into(),
            Exempt("no kind has a field this long: a name past it is refused as no field at all"),
        ),
        row("a title (80 characters)", chars(TITLE_MAX), Schema("/properties/ops/items/properties/title", "maxLength", TITLE_MAX)),
        row("a why (80 characters)", chars(WHY_MAX), Schema("/properties/ops/items/properties/why", "maxLength", WHY_MAX)),
        row(
            "a run's summary (80 characters)",
            chars(SUMMARY_MAX),
            Schema("/properties/ops/items/properties/summary", "maxLength", SUMMARY_MAX),
        ),
        row("ids a collapse names (8)", format!("at most {IDS_MAX} "), Schema("/properties/ops/items/properties/ids", "maxItems", IDS_MAX)),
        row("ids a remove names (8)", format!("at most {IDS_MAX} "), Schema("/properties/ops/items/properties/ids", "maxItems", IDS_MAX)),
        row("ids a merge names (8)", format!("at most {IDS_MAX} "), Schema("/properties/ops/items/properties/ids", "maxItems", IDS_MAX)),
        row("a plan's steps (20)", format!("at most {PLAN_STEPS_MAX} steps"), body("plan", format!("]<={PLAN_STEPS_MAX}}}"))),
        row("steps one append adds (20)", format!("at most {PLAN_STEPS_MAX} steps"), body("plan", format!("]<={PLAN_STEPS_MAX}}}"))),
        row("a step's label (100 characters)", chars(STEP_LABEL_MAX), body("plan", format!("label<={STEP_LABEL_MAX},"))),
        row("a step's note (80 characters)", chars(STEP_NOTE_MAX), body("plan", format!("note?<={STEP_NOTE_MAX}}}"))),
        row("a plan's body (4096 bytes, normalized)", bytes(PLAN_MAX_BYTES, "plan"), body("plan", format!("}}<={PLAN_MAX_BYTES}B"))),
        row("a status's text (80 characters)", chars(STATUS_TEXT_MAX), body("status", format!("text<={STATUS_TEXT_MAX},"))),
        row("a status's detail (120 characters)", chars(STATUS_DETAIL_MAX), body("status", format!("detail?<={STATUS_DETAIL_MAX},"))),
        row("a status's progress (of 10^6)", "from 1 to 1000000".into(), Exempt("a number's range, not a length")),
        row("a status's progress (n at most of)", "is more than of".into(), Exempt("a number's range, not a length")),
        row(
            "a status's body (512 bytes, normalized)",
            bytes(STATUS_MAX_BYTES, "status"),
            body("status", format!("}}<={STATUS_MAX_BYTES}B")),
        ),
        row("a diff's file (200 characters)", chars(DIFF_FILE_MAX), body("diff", format!("file<={DIFF_FILE_MAX},"))),
        row("a diff's hunks (6)", format!("at most {HUNKS_MAX} hunks"), body("diff", format!("]<={HUNKS_MAX},"))),
        row(
            "a diff's lines in all (120)",
            format!("at most {DIFF_LINES_MAX} lines"),
            body("diff", format!("<={DIFF_LINES_MAX} lines in all")),
        ),
        row("a hunk's lines (120)", format!("at most {DIFF_LINES_MAX} lines"), body("diff", format!("<={DIFF_LINES_MAX} lines in all"))),
        row(
            "lines one append adds to a hunk (120)",
            format!("at most {DIFF_LINES_MAX} lines"),
            body("diff", format!("<={DIFF_LINES_MAX} lines in all")),
        ),
        row("a diff line (160 characters)", chars(DIFF_LINE_MAX), body("diff", format!("lines:[<={DIFF_LINE_MAX}]"))),
        row("a hunk's at (80 characters)", chars(HUNK_AT_MAX), body("diff", format!("at?<={HUNK_AT_MAX},"))),
        row("a diff's body (6144 bytes, normalized)", bytes(DIFF_MAX_BYTES, "diff"), body("diff", format!("}}<={DIFF_MAX_BYTES}B"))),
        row("a note's text (1500 characters)", chars(NOTE_TEXT_MAX), body("note", format!("text<={NOTE_TEXT_MAX},"))),
        row("a note's lines (30)", format!("at most {NOTE_LINES_MAX} lines"), body("note", format!("<={NOTE_LINES_MAX} lines}}"))),
        row("a note's body (2048 bytes, normalized)", bytes(NOTE_MAX_BYTES, "note"), body("note", format!("}}<={NOTE_MAX_BYTES}B"))),
        row("a metric's label (60 characters)", chars(METRIC_LABEL_MAX), body("metric", format!("label<={METRIC_LABEL_MAX},"))),
        row(
            "a metric's value (16 characters)",
            chars(METRIC_VALUE_MAX),
            body("metric", format!("value,was?,unit?<={METRIC_VALUE_MAX} each")),
        ),
        row(
            "a metric's was (16 characters)",
            chars(METRIC_VALUE_MAX),
            body("metric", format!("value,was?,unit?<={METRIC_VALUE_MAX} each")),
        ),
        row(
            "a metric's unit (16 characters)",
            chars(METRIC_VALUE_MAX),
            body("metric", format!("value,was?,unit?<={METRIC_VALUE_MAX} each")),
        ),
        row("a metric's series (32)", format!("at most {SERIES_MAX} numbers"), body("metric", format!("series?<={SERIES_MAX},"))),
        row(
            "numbers one append adds to a series (32)",
            format!("at most {SERIES_MAX} numbers"),
            body("metric", format!("series?<={SERIES_MAX},")),
        ),
        row(
            "a metric's body (1024 bytes, normalized)",
            bytes(METRIC_MAX_BYTES, "metric"),
            body("metric", format!("}}<={METRIC_MAX_BYTES}B")),
        ),
        row("a file's path (200 characters)", chars(FILE_PATH_MAX), body("file", format!("path<={FILE_PATH_MAX},"))),
        row("a file's note (80 characters)", chars(FILE_NOTE_MAX), body("file", format!("note?<={FILE_NOTE_MAX},"))),
        row(
            "a file's line: no ceiling, what 64 bits hold (2^64 - 1; 2^64 reads as a float)",
            "fits 64 bits".into(),
            Exempt("a number's range, not a length"),
        ),
        row("a file's body (512 bytes, normalized)", bytes(FILE_MAX_BYTES, "file"), body("file", format!("}}<={FILE_MAX_BYTES}B"))),
    ]
}

/// The definition `initialize` declares for `block`: its description, and
/// its input schema.
fn definition() -> (String, Value) {
    let init = initialize(true);
    let tool = &init["capabilities"]["tools"][1];
    assert_eq!(tool["name"], "block");
    (tool["description"].as_str().unwrap().to_string(), tool["input_schema"].clone())
}

/// The body sketch's part for `kind`: from `kind {` to its `;` (or the end).
fn kind_part(sketch: &str, kind: &str) -> String {
    let start = sketch.find(&format!("{kind} {{")).unwrap_or_else(|| panic!("the body sketch has no {kind}: {sketch}"));
    let rest = &sketch[start..];
    rest[..rest.find("; ").unwrap_or(rest.len())].to_string()
}

fn about(case: &Value) -> &str {
    let a = case["about"].as_str().unwrap();
    a.strip_suffix(": one past it").or_else(|| a.strip_suffix(": at the bound")).unwrap_or(a)
}

/// Every bound in `limits.json` has a row, every row a bound, and each
/// refused case's refusal names the row's number.
#[test]
fn every_bound_has_a_row_and_its_refusal_names_it() {
    let rows = declared();
    let mut used = vec![false; rows.len()];
    for case in cases("limits") {
        let Some(want) = case.get("error") else { continue };
        let a = about(&case);
        let i = rows.iter().position(|r| r.about == a).unwrap_or_else(|| panic!("no row for the bound \"{a}\": declare it first"));
        used[i] = true;
        let got = parse_call(&case["input"]).expect_err(a).to_string();
        assert_eq!(&got, want, "{a}");
        assert!(got.contains(&rows[i].refusal_says), "{a}: {got:?} doesn't say {:?}", rows[i].refusal_says);
    }
    let stale: Vec<&str> = rows.iter().zip(&used).filter(|(_, u)| !**u).map(|(r, _)| r.about).collect();
    assert!(stale.is_empty(), "rows with no bound in limits.json: {stale:?}");
}

/// The definition names every bound a shape it allows can reach: each row
/// not exempt is in the schema, the body sketch, the id pattern or the
/// description, as its number.
#[test]
fn the_definition_names_every_limit_a_call_can_be_refused_for() {
    let (description, schema) = definition();
    assert_eq!(CALL_MAX_BYTES % 1024, 0, "the description gives a call's bytes in KiB");
    let props = "/properties/ops/items/properties";
    let sketch = schema.pointer(&format!("{props}/body/description")).and_then(Value::as_str).unwrap().to_string();
    let id = schema.pointer(&format!("{props}/id/description")).and_then(Value::as_str).unwrap().to_string();
    let mut missing = Vec::new();
    for r in declared() {
        let ok = match &r.named {
            Named::Schema(at, keyword, n) => schema.pointer(at).map(|p| &p[*keyword]) == Some(&json!(n)),
            Named::Body(kind, token) => kind_part(&sketch, kind).contains(token.as_str()),
            Named::Id(token) => id.contains(token.as_str()),
            Named::Description(token) => description.contains(token.as_str()),
            Named::Exempt(why) => {
                assert!(!why.is_empty());
                true
            }
        };
        if !ok {
            missing.push(r.about);
        }
    }
    assert!(missing.is_empty(), "the definition doesn't name: {missing:?}\nbody sketch: {sketch}");
}

/// A refusal's advice after "; ", if it has one.
fn advice(error: &str) -> Option<&str> {
    error.split_once("); ").or_else(|| error.split_once("; ")).map(|(_, a)| a)
}

/// Where an advice sends what didn't fit: back into the same place (shorter,
/// fewer, or split over more of the same), or into another field, whose
/// limit it must name.
enum Into {
    Same,
    Field { field: &'static str, limit: usize },
}

/// Every advice the length refusals give, and where it sends the model.
fn advised() -> Vec<(&'static str, Into)> {
    use Into::*;
    vec![
        ("split them over calls", Same),
        ("split the ops over calls or patch less", Same),
        ("use another op for the rest", Same),
        ("a group holds at most 8", Same),
        ("split the plan or remove done steps", Same),
        ("shorten it (its note holds up to 80)", Field { field: "note", limit: STEP_NOTE_MAX }),
        ("shorten it or split it over blocks", Same),
        ("shorten it (detail holds up to 120)", Field { field: "detail", limit: STATUS_DETAIL_MAX }),
        ("propose fewer at once", Same),
        ("split it over notes", Same),
        ("format it shorter", Same),
        ("an append rolls off the oldest", Same),
    ]
}

/// No length refusal's advice sends the model into another field without
/// naming that field's limit, and the definition names it too. Every advice
/// in `limits.json` is listed, so a new one is looked at.
#[test]
fn no_advice_leads_into_a_limit_it_does_not_name() {
    let table = advised();
    let (_, schema) = definition();
    let sketch = schema.pointer("/properties/ops/items/properties/body/description").and_then(Value::as_str).unwrap().to_string();
    let mut seen = vec![false; table.len()];
    for case in cases("limits") {
        if case.get("error").is_none() {
            continue;
        }
        // The refusal the code gives, not the golden: the advice under test is cards-spec's.
        let error = parse_call(&case["input"]).expect_err("a refused case").to_string();
        let error = error.as_str();
        let Some(a) = advice(error) else { continue };
        let i = table.iter().position(|(t, _)| *t == a).unwrap_or_else(|| panic!("an advice not looked at: {a:?} ({error})"));
        seen[i] = true;
        if let Into::Field { field, limit } = table[i].1 {
            assert!(a.contains(field) && a.contains(&format!("up to {limit}")), "{error}: sends to {field} without its {limit}");
            assert!(sketch.contains(&format!("{field}?<={limit}")), "the definition doesn't name {field}'s {limit}");
        }
    }
    let unseen: Vec<&str> = table.iter().zip(&seen).filter(|(_, s)| !**s).map(|((t, _), _)| *t).collect();
    assert!(unseen.is_empty(), "advice no refusal gives: {unseen:?}");
}

fn plan_with(step: Value) -> Value {
    json!({ "ops": [{ "op": "put", "id": "plan", "kind": "plan", "body": { "steps": [step] } }] })
}

/// B5a's chain, replayed: a label over its 100 is refused, and the advice is
/// one a put can follow. The old advice, "put the rest in its note", moved
/// 81 characters into an 80-character note and was refused again.
#[test]
fn a_long_label_s_advice_can_be_followed() {
    let text: String = (0..STEP_LABEL_MAX + STEP_NOTE_MAX + 1).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
    let e = parse_call(&plan_with(json!({ "id": "fix", "label": text }))).unwrap_err().to_string();
    assert!(e.starts_with(&format!("ops[0].body.steps[0].label: {} (got {})", chars(STEP_LABEL_MAX), text.len())), "{e}");
    assert!(e.ends_with(&format!("; shorten it (its note holds up to {STEP_NOTE_MAX})")), "{e}");
    // Followed: the label at its 100, and up to the note's 80 in the note.
    let (label, rest) = text.split_at(STEP_LABEL_MAX);
    let note: String = rest.chars().take(STEP_NOTE_MAX).collect();
    parse_call(&plan_with(json!({ "id": "fix", "label": label, "note": note }))).unwrap();
    // The rest whole, as "put the rest in its note" read: one past the note's limit.
    let e = parse_call(&plan_with(json!({ "id": "fix", "label": label, "note": rest }))).unwrap_err().to_string();
    assert!(e.contains(&chars(STEP_NOTE_MAX)), "{e}");
}

/// The same for a status's text and its detail.
#[test]
fn a_long_status_text_s_advice_can_be_followed() {
    let status = |body: Value| json!({ "ops": [{ "op": "put", "id": "s", "kind": "status", "body": body }] });
    let text = "x".repeat(STATUS_TEXT_MAX + STATUS_DETAIL_MAX + 1);
    let e = parse_call(&status(json!({ "text": text }))).unwrap_err().to_string();
    assert!(e.ends_with(&format!("; shorten it (detail holds up to {STATUS_DETAIL_MAX})")), "{e}");
    let (t, rest) = text.split_at(STATUS_TEXT_MAX);
    parse_call(&status(json!({ "text": t, "detail": &rest[..STATUS_DETAIL_MAX] }))).unwrap();
    assert!(parse_call(&status(json!({ "text": t, "detail": rest }))).is_err());
}

/// A merge of more ids than a group holds is told the group's size, not to
/// merge the rest with another op (the group would be full, and the fold
/// would skip it).
#[test]
fn a_merge_past_a_group_s_size_is_told_its_size() {
    let ids: Vec<String> = (0..=IDS_MAX).map(|i| format!("b{i}")).collect();
    let e = parse_call(&json!({ "ops": [{ "op": "merge", "into": "g", "ids": ids }] })).unwrap_err().to_string();
    assert_eq!(GROUP_MAX, IDS_MAX, "a merge names at most a group");
    assert!(e.ends_with(&format!("; a group holds at most {GROUP_MAX}")), "{e}");
    for op in [json!({ "op": "collapse", "ids": ids }), json!({ "op": "remove", "ids": ids })] {
        let e = parse_call(&json!({ "ops": [op] })).unwrap_err().to_string();
        assert!(e.ends_with("; use another op for the rest"), "{e}");
    }
}

/// The depth bound is exempt because only a shape the sketch doesn't allow
/// passes it: at the bound is a hunk's line, the deepest string the sketch
/// has; one past it is a list inside `lines`.
#[test]
fn only_a_shape_the_sketch_forbids_is_too_deep() {
    let depth: Vec<Value> = cases("limits").into_iter().filter(|c| about(c) == "an op's depth (6, scalars counted)").collect();
    assert_eq!(depth.len(), 2);
    for c in &depth {
        let line = &c["input"]["ops"][0]["body"]["hunks"][0]["lines"][0];
        assert_eq!(c.get("error").is_some(), !line.is_string(), "{c}");
    }
}
