//! The definition names every length limit a call can be refused for, and
//! no refusal's advice sends the model into a limit the advice doesn't name
//! (B5a's full run, `eval/evidence/b5a-result.md` on synaps-cards #14: every
//! turn over the closing-call limit came from a refused put over a cap the
//! definition never declared, and twice a label's advice, "put the rest in
//! its note", led straight into the note's 80).
//!
//! **The definition** is what `initialize` declares for `block`: the
//! description and `schema-blocks.json`.
//!
//! **Every limit** is checked two ways: a lexical inventory of the parser's
//! source lines, and executed boundary cases (#16's review, rounds 2 and 3).
//! - **The inventory** is a source-change detector, not a proof. Every line
//!   of `cards-spec`'s call parser ([`PARSER`]: `block.rs`, `block/op.rs`,
//!   `block/body.rs`, `block/patch.rs`, and `doc.rs`'s `string`, the check
//!   every text goes through) that has one of [`MEASURES`]' words or calls
//!   one of [`CHECKS`] is in [`SITES`], with the rows it enforces, or why it
//!   is no limit of a call's. A new or changed such line fails until it is
//!   read and listed again. The test matches strings: it doesn't parse Rust
//!   or follow a check into a helper it calls, and it can't tell whether a
//!   line's rows are the right ones. Review does that.
//! - **The rows** a line names must be declared, each refused one with its
//!   cases in `fixtures/blocks/limits.json` (at the bound, and one past it),
//!   which run. The minimums are rows too (an empty required text or list),
//!   and what the definition lets be empty is accepted empty.
//!
//! **What that doesn't cover:**
//! - A comparison spelled with none of the words (`if n > limit`), or a bound
//!   in a helper outside [`PARSER`]. Of comparisons, only ` > max` and
//!   ` < min` are words: a changed one spelled otherwise is caught only by a
//!   boundary case, if one runs at it.
//! - Number ranges (a status's progress, a file's line) and two guards no
//!   allowed shape reaches, each exempt with its reason.
//! - The fold's limits, which need the board (a status's 80 on a `set` of
//!   `text`: the parse can't tell it from a note's 1500, so it takes the
//!   wider).
//!
//! Moving a line, as rustfmt may, fails until it's re-read; it never passes.

use std::path::PathBuf;

use cards_spec::block::{
    Author, BLOCK_ID_MAX, BlockId, CALL_MAX_BYTES, DIFF_FILE_MAX, DIFF_LINE_MAX, DIFF_LINES_MAX, DIFF_MAX_BYTES, FILE_MAX_BYTES,
    FILE_NOTE_MAX, FILE_PATH_MAX, GROUP_MAX, HUNK_AT_MAX, HUNKS_MAX, HUNKS_MIN, IDS_MAX, ITEM_ID_MAX, ItemId, Kind, METRIC_LABEL_MAX,
    METRIC_MAX_BYTES, METRIC_VALUE_MAX, NOTE_LINES_MAX, NOTE_MAX_BYTES, NOTE_TEXT_MAX, OPS_MAX, OPS_MIN, PLAN_MAX_BYTES, PLAN_STEPS_MAX,
    PLAN_STEPS_MIN, Path, SERIES_MAX, STATUS_DETAIL_MAX, STATUS_MAX_BYTES, STATUS_TEXT_MAX, STEP_LABEL_MAX, STEP_NOTE_MAX, SUMMARY_MAX,
    Spec, TITLE_MAX, WHY_MAX, parse_call, set_spec,
};
use serde_json::{Value, json};

use super::advice::{Sends, advice, advised};
use crate::tool::initialize;

/// `fixtures/blocks/<name>.json`'s cases, as `tests.rs` reads them.
pub(super) fn cases(name: &str) -> Vec<Value> {
    let path = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/blocks")).join(format!("{name}.json"));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    v["cases"].as_array().unwrap().clone()
}

// What the definition says, word for word, where a row needs it.

/// The `body` sketch's rule, before the kinds: what can't be empty, and what can.
const NOTHING_EMPTY: &str = "Nothing is empty but a ? text, a diff line or a put's series.";
/// The `id` description, after the block id's pattern: an item's grammar, as
/// the block's with a digit allowed first, and the user's prefix.
const ITEM_IDS: &str = "(items' may start with a digit; a new one can't start u-)";
/// The description's patch: one with no part is refused.
const PATCH_PARTS: &str = "patch (not empty): set, append, remove, order";

const PROPS: &str = "/properties/ops/items/properties";

/// Where the definition names a bound.
enum Named {
    /// A keyword on a schema property: its JSON pointer, the keyword, the number.
    Schema(&'static str, &'static str, usize),
    /// A schema property with no `minLength`: "" is taken (and leaves it out).
    NoMinimum(&'static str),
    /// In a schema property's description.
    SchemaSays(&'static str, &'static str),
    /// In the `body` property's sketch, within the kind's part (`plan {…}<=4096B`).
    Body(&'static str, String),
    /// The sketch's [`NOTHING_EMPTY`], and the field in the kind's part, not marked `?`.
    NotEmpty(&'static str, &'static str),
    /// The sketch's [`NOTHING_EMPTY`], and the field in the kind's part, marked `?`.
    MayBeEmpty(&'static str, &'static str),
    /// In the sketch's [`NOTHING_EMPTY`] itself.
    Rule(&'static str),
    /// In the schema's `id` description.
    Id(String),
    /// In the description.
    Description(String),
    /// Not a length a shape the definition allows can reach, and why.
    Exempt(&'static str),
}

/// A row: the bound as `limits.json` names it (its `about`, less ": at the
/// bound" or ": one past it"), what its refusal says (`None`: nothing is
/// refused, the definition lets it be empty, and [`empty_calls`] has its
/// call), and where the definition names it.
struct Row {
    about: String,
    refusal_says: Option<String>,
    named: Named,
}

fn row(about: impl ToString, refusal_says: impl ToString, named: Named) -> Row {
    Row { about: about.to_string(), refusal_says: Some(refusal_says.to_string()), named }
}

fn empty(about: impl ToString, named: Named) -> Row {
    Row { about: about.to_string(), refusal_says: None, named }
}

fn chars(n: usize) -> String {
    format!("at most {n} characters")
}

fn bytes(n: usize, kind: &str) -> String {
    format!("over {n} bytes for a {kind}")
}

const EMPTY: &str = "must not be empty";

/// The texts a patch's `set` takes (oracle_blocks.py's `SET_TEXTS`): its
/// path, its name, its cap, where the definition names the cap, and where it
/// says whether "" is taken ([`Named::NotEmpty`] if it isn't).
fn set_texts() -> Vec<(&'static str, &'static str, usize, Named, Named)> {
    use Named::*;
    let metric_each = || Body("metric", format!("value,was?,unit?<={METRIC_VALUE_MAX} each"));
    vec![
        ("title", "a title", TITLE_MAX, Schema("/properties/ops/items/properties/title", "maxLength", TITLE_MAX), NoMinimum("title")),
        (
            "steps.a.label",
            "a step's label",
            STEP_LABEL_MAX,
            Body("plan", format!("label<={STEP_LABEL_MAX},")),
            NotEmpty("plan", ",label<="),
        ),
        ("steps.a.note", "a step's note", STEP_NOTE_MAX, Body("plan", format!("note?<={STEP_NOTE_MAX}}}")), MayBeEmpty("plan", "note?<=")),
        (
            "detail",
            "a status's detail",
            STATUS_DETAIL_MAX,
            Body("status", format!("detail?<={STATUS_DETAIL_MAX},")),
            MayBeEmpty("status", "detail?<="),
        ),
        ("file", "a diff's file", DIFF_FILE_MAX, Body("diff", format!("file<={DIFF_FILE_MAX},")), NotEmpty("diff", "{file<=")),
        ("hunks.h.at", "a hunk's at", HUNK_AT_MAX, Body("diff", format!("at?<={HUNK_AT_MAX},")), MayBeEmpty("diff", "at?<=")),
        (
            "text",
            "a status's or a note's text",
            NOTE_TEXT_MAX,
            Body("note", format!("text<={NOTE_TEXT_MAX},")),
            NotEmpty("note", "{text<="),
        ),
        (
            "label",
            "a metric's label",
            METRIC_LABEL_MAX,
            Body("metric", format!("label<={METRIC_LABEL_MAX},")),
            NotEmpty("metric", "{label<="),
        ),
        ("value", "a metric's value", METRIC_VALUE_MAX, metric_each(), NotEmpty("metric", ",value,")),
        ("was", "a metric's was", METRIC_VALUE_MAX, metric_each(), MayBeEmpty("metric", ",was?,")),
        ("unit", "a metric's unit", METRIC_VALUE_MAX, metric_each(), MayBeEmpty("metric", ",unit?<=")),
        ("path", "a file's path", FILE_PATH_MAX, Body("file", format!("path<={FILE_PATH_MAX},")), NotEmpty("file", "{path<=")),
        ("note", "a file's note", FILE_NOTE_MAX, Body("file", format!("note?<={FILE_NOTE_MAX},")), MayBeEmpty("file", "note?<=")),
    ]
}

/// Each bound and its declaration, from the constants: a constant changed
/// without the definition fails here.
fn declared() -> Vec<Row> {
    use Named::*;
    let body = |kind: &'static str, token: String| Body(kind, token);
    let block_id = format!("^[a-z][a-z0-9_-]{{0,{}}}$", BLOCK_ID_MAX - 1);
    let ids = "/properties/ops/items/properties/ids";
    let mut rows = vec![
        row("ops in a call (16)", format!("at most {OPS_MAX} "), Schema("/properties/ops", "maxItems", OPS_MAX)),
        row("ops in a call (at least 1)", "at least 1 op", Schema("/properties/ops", "minItems", OPS_MIN)),
        row(
            "a call's bytes (8192)",
            format!("over {CALL_MAX_BYTES} bytes"),
            Description(format!("({} KiB at most)", CALL_MAX_BYTES / 1024)),
        ),
        row(
            "an op's depth (6, scalars counted)",
            "nests at most 6 levels",
            Exempt("the deepest shape the sketch allows, a hunk's line, is at the bound (its case in limits.json)"),
        ),
        row("a block id (24 characters)", format!("{{0,{}}}", BLOCK_ID_MAX - 1), Id(block_id.clone())),
        row("a block id (at least 1 character)", "\"\" must match ^[a-z]", Id(block_id)),
        row("an item id (24 characters)", format!("{{0,{}}}", ITEM_ID_MAX - 1), Id(ITEM_IDS.into())),
        row("an item id (at least 1 character)", "\"\" must match ^[a-z0-9]", Id(ITEM_IDS.into())),
        row(
            "a path's field name (16 characters; no kind has one this long)",
            "not a",
            Exempt("no kind has a field this long: a name past it is refused as no field at all"),
        ),
        row("a title (80 characters)", chars(TITLE_MAX), Schema("/properties/ops/items/properties/title", "maxLength", TITLE_MAX)),
        empty("a title may be \"\"", NoMinimum("title")),
        row("a why (80 characters)", chars(WHY_MAX), Schema("/properties/ops/items/properties/why", "maxLength", WHY_MAX)),
        empty("a why may be \"\"", NoMinimum("why")),
        row(
            "a run's summary (80 characters)",
            chars(SUMMARY_MAX),
            Schema("/properties/ops/items/properties/summary", "maxLength", SUMMARY_MAX),
        ),
        row("a run's summary (not empty)", EMPTY, Schema("/properties/ops/items/properties/summary", "minLength", 1)),
        row("ids a collapse names (8)", format!("at most {IDS_MAX} "), Schema(ids, "maxItems", IDS_MAX)),
        row("ids a remove names (8)", format!("at most {IDS_MAX} "), Schema(ids, "maxItems", IDS_MAX)),
        row("ids a merge names (8)", format!("at most {IDS_MAX} "), Schema(ids, "maxItems", IDS_MAX)),
        row("ids a collapse names (at least 1)", "at least 1 id", Schema(ids, "minItems", 1)),
        row("ids a remove names (at least 1)", "at least 1 id", Schema(ids, "minItems", 1)),
        row("ids a merge names (at least 1)", "at least 1 id", Schema(ids, "minItems", 1)),
        row("a patch's parts (at least 1)", "a patch needs", Description(PATCH_PARTS.into())),
        row(
            "an order's ids (at least 1)",
            "must be a list of item ids",
            SchemaSays("/properties/ops/items/properties/order", "1 or more item ids"),
        ),
        // plan
        row("a plan's steps (20)", format!("at most {PLAN_STEPS_MAX} steps"), body("plan", format!("]<={PLAN_STEPS_MAX}}}"))),
        row("a plan's steps (at least 1)", format!("at least {PLAN_STEPS_MIN} steps"), NotEmpty("plan", "{steps:[")),
        row("steps one append adds (20)", format!("at most {PLAN_STEPS_MAX} steps"), body("plan", format!("]<={PLAN_STEPS_MAX}}}"))),
        row("steps one append adds (at least 1)", "at least 1 steps", SchemaSays("/properties/ops/items/properties/append", "1 or more")),
        row("a step's label (100 characters)", chars(STEP_LABEL_MAX), body("plan", format!("label<={STEP_LABEL_MAX},"))),
        row("a step's label (not empty)", EMPTY, NotEmpty("plan", ",label<=")),
        row("a step's note (80 characters)", chars(STEP_NOTE_MAX), body("plan", format!("note?<={STEP_NOTE_MAX}}}"))),
        empty("a step's note may be \"\"", MayBeEmpty("plan", "note?<=")),
        row("a plan's body (4096 bytes, normalized)", bytes(PLAN_MAX_BYTES, "plan"), body("plan", format!("}}<={PLAN_MAX_BYTES}B"))),
        // status
        row("a status's text (80 characters)", chars(STATUS_TEXT_MAX), body("status", format!("text<={STATUS_TEXT_MAX},"))),
        row("a status's text (not empty)", EMPTY, NotEmpty("status", "{text<=")),
        row("a status's detail (120 characters)", chars(STATUS_DETAIL_MAX), body("status", format!("detail?<={STATUS_DETAIL_MAX},"))),
        empty("a status's detail may be \"\"", MayBeEmpty("status", "detail?<=")),
        row("a status's progress (of 10^6)", "from 1 to 1000000", Exempt("a number's range, not a length")),
        row("a status's progress (n at most of)", "is more than of", Exempt("a number's range, not a length")),
        row(
            "a status's body (512 bytes, normalized)",
            bytes(STATUS_MAX_BYTES, "status"),
            body("status", format!("}}<={STATUS_MAX_BYTES}B")),
        ),
        // diff
        row("a diff's file (200 characters)", chars(DIFF_FILE_MAX), body("diff", format!("file<={DIFF_FILE_MAX},"))),
        row("a diff's file (not empty)", EMPTY, NotEmpty("diff", "{file<=")),
        row("a diff's hunks (6)", format!("at most {HUNKS_MAX} hunks"), body("diff", format!("]<={HUNKS_MAX},"))),
        row("a diff's hunks, given (at least 1)", format!("at least {HUNKS_MIN} hunks"), NotEmpty("diff", "hunks?:[")),
        row("hunks one append adds (6)", format!("at most {HUNKS_MAX} hunks"), body("diff", format!("]<={HUNKS_MAX},"))),
        row("hunks one append adds (at least 1)", "at least 1 hunks", SchemaSays("/properties/ops/items/properties/append", "1 or more")),
        row(
            "a diff's lines in all (120)",
            format!("at most {DIFF_LINES_MAX} lines"),
            body("diff", format!("<={DIFF_LINES_MAX} lines in all")),
        ),
        row(
            "lines in all one append of hunks adds (120)",
            format!("at most {DIFF_LINES_MAX} lines in all"),
            body("diff", format!("<={DIFF_LINES_MAX} lines in all")),
        ),
        row("a hunk's lines (120)", format!("at most {DIFF_LINES_MAX} lines"), body("diff", format!("<={DIFF_LINES_MAX} lines in all"))),
        row("a hunk's lines (at least 1)", "at least 1 lines", NotEmpty("diff", "lines:[")),
        row(
            "lines one append adds to a hunk (120)",
            format!("at most {DIFF_LINES_MAX} lines"),
            body("diff", format!("<={DIFF_LINES_MAX} lines in all")),
        ),
        row(
            "lines one append adds to a hunk (at least 1)",
            "at least 1 lines",
            SchemaSays("/properties/ops/items/properties/append", "1 or more"),
        ),
        row("a diff line (160 characters)", chars(DIFF_LINE_MAX), body("diff", format!("lines:[<={DIFF_LINE_MAX}]"))),
        empty("a diff line may be \"\"", Rule("a diff line")),
        row("a hunk's at (80 characters)", chars(HUNK_AT_MAX), body("diff", format!("at?<={HUNK_AT_MAX},"))),
        empty("a hunk's at may be \"\"", MayBeEmpty("diff", "at?<=")),
        row("a diff's body (6144 bytes, normalized)", bytes(DIFF_MAX_BYTES, "diff"), body("diff", format!("}}<={DIFF_MAX_BYTES}B"))),
        // note
        row("a note's text (1500 characters)", chars(NOTE_TEXT_MAX), body("note", format!("text<={NOTE_TEXT_MAX},"))),
        row("a note's text (not empty)", EMPTY, NotEmpty("note", "{text<=")),
        row("a note's lines (30)", format!("at most {NOTE_LINES_MAX} lines"), body("note", format!("<={NOTE_LINES_MAX} lines}}"))),
        row("a note's body (2048 bytes, normalized)", bytes(NOTE_MAX_BYTES, "note"), body("note", format!("}}<={NOTE_MAX_BYTES}B"))),
        // metric
        row("a metric's label (60 characters)", chars(METRIC_LABEL_MAX), body("metric", format!("label<={METRIC_LABEL_MAX},"))),
        row("a metric's label (not empty)", EMPTY, NotEmpty("metric", "{label<=")),
        row(
            "a metric's value (16 characters)",
            chars(METRIC_VALUE_MAX),
            body("metric", format!("value,was?,unit?<={METRIC_VALUE_MAX} each")),
        ),
        row("a metric's value (not empty)", EMPTY, NotEmpty("metric", ",value,")),
        row(
            "a metric's was (16 characters)",
            chars(METRIC_VALUE_MAX),
            body("metric", format!("value,was?,unit?<={METRIC_VALUE_MAX} each")),
        ),
        empty("a metric's was may be \"\"", MayBeEmpty("metric", ",was?,")),
        row(
            "a metric's unit (16 characters)",
            chars(METRIC_VALUE_MAX),
            body("metric", format!("value,was?,unit?<={METRIC_VALUE_MAX} each")),
        ),
        empty("a metric's unit may be \"\"", MayBeEmpty("metric", ",unit?<=")),
        row("a metric's series (32)", format!("at most {SERIES_MAX} numbers"), body("metric", format!("series?<={SERIES_MAX},"))),
        empty("a put's series may be []", Rule("a put's series")),
        row(
            "numbers one append adds to a series (32)",
            format!("at most {SERIES_MAX} numbers"),
            body("metric", format!("series?<={SERIES_MAX},")),
        ),
        row(
            "numbers one append adds to a series (at least 1)",
            "at least 1 numbers",
            SchemaSays("/properties/ops/items/properties/append", "1 or more"),
        ),
        row(
            "a metric's body (1024 bytes, normalized)",
            bytes(METRIC_MAX_BYTES, "metric"),
            body("metric", format!("}}<={METRIC_MAX_BYTES}B")),
        ),
        // file
        row("a file's path (200 characters)", chars(FILE_PATH_MAX), body("file", format!("path<={FILE_PATH_MAX},"))),
        row("a file's path (not empty)", EMPTY, NotEmpty("file", "{path<=")),
        row("a file's note (80 characters)", chars(FILE_NOTE_MAX), body("file", format!("note?<={FILE_NOTE_MAX},"))),
        empty("a file's note may be \"\"", MayBeEmpty("file", "note?<=")),
        row(
            "a file's line: no ceiling, what 64 bits hold (2^64 - 1; 2^64 reads as a float)",
            "fits 64 bits",
            Exempt("a number's range, not a length"),
        ),
        row("a file's body (512 bytes, normalized)", bytes(FILE_MAX_BYTES, "file"), body("file", format!("}}<={FILE_MAX_BYTES}B"))),
    ];
    for (_, name, most, cap, least) in set_texts() {
        rows.push(row(format!("{name}, set by a patch ({most} characters)"), chars(most), cap));
        rows.push(match least {
            NotEmpty(..) => row(format!("{name}, set by a patch (not empty)"), EMPTY, least),
            _ => empty(format!("{name}, set by a patch, may be \"\""), least),
        });
    }
    rows
}

/// The definition `initialize` declares for `block`: its description, and
/// its input schema.
pub(super) fn definition() -> (String, Value) {
    let init = initialize(true);
    let tool = &init["capabilities"]["tools"][1];
    assert_eq!(tool["name"], "block");
    (tool["description"].as_str().unwrap().to_string(), tool["input_schema"].clone())
}

fn says<'a>(schema: &'a Value, property: &str) -> &'a str {
    schema.pointer(&format!("{PROPS}/{property}/description")).and_then(Value::as_str).unwrap_or("")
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

/// Every bound in `limits.json` has a row, every refused row a bound, and
/// each refused case's refusal names the row's number.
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
        let says = rows[i].refusal_says.as_deref().unwrap_or_else(|| panic!("{a}: a row that nothing refuses has a refused case"));
        assert!(got.contains(says), "{a}: {got:?} doesn't say {says:?}");
    }
    let stale: Vec<&str> =
        rows.iter().zip(&used).filter(|(r, u)| r.refusal_says.is_some() && !**u).map(|(r, _)| r.about.as_str()).collect();
    assert!(stale.is_empty(), "rows with no bound in limits.json: {stale:?}");
}

/// The definition names every bound a shape it allows can reach: each row
/// not exempt is in the schema, the body sketch, the id description or the
/// description, as its number, its rule or its `?`.
#[test]
fn the_definition_names_every_limit_a_call_can_be_refused_for() {
    let (description, schema) = definition();
    assert_eq!(CALL_MAX_BYTES % 1024, 0, "the description gives a call's bytes in KiB");
    let sketch = says(&schema, "body").to_string();
    let rule = &sketch[..sketch.find("plan {").unwrap_or(0)];
    let id = says(&schema, "id");
    let mut missing = Vec::new();
    for r in declared() {
        let marked = |kind: &str, token: &str| rule.contains(NOTHING_EMPTY) && kind_part(&sketch, kind).contains(token);
        let ok = match &r.named {
            Named::Schema(at, keyword, n) => schema.pointer(at).map(|p| &p[*keyword]) == Some(&json!(n)),
            Named::NoMinimum(property) => {
                schema.pointer(&format!("{PROPS}/{property}")).is_some_and(|p| p["type"] == "string" && p.get("minLength").is_none())
            }
            Named::SchemaSays(at, token) => {
                schema.pointer(&format!("{at}/description")).and_then(Value::as_str).is_some_and(|d| d.contains(token))
            }
            Named::Body(kind, token) => kind_part(&sketch, kind).contains(token.as_str()),
            // A `?` list (a diff's hunks) can't be empty either: only a `?` text can.
            Named::NotEmpty(kind, token) => marked(kind, token) && (token.ends_with(":[") || !token.contains('?')),
            Named::MayBeEmpty(kind, token) => marked(kind, token) && token.contains('?') && !token.ends_with(":["),
            Named::Rule(token) => rule.contains(NOTHING_EMPTY) && NOTHING_EMPTY.contains(token),
            Named::Id(token) => id.contains(token.as_str()),
            Named::Description(token) => description.contains(token.as_str()),
            Named::Exempt(why) => !why.is_empty(),
        };
        if !ok {
            missing.push(r.about);
        }
    }
    assert!(missing.is_empty(), "the definition doesn't name: {missing:#?}\nbody sketch: {sketch}\nid: {id}");
}

/// A call that is empty where the definition lets it be, for each row that
/// nothing refuses.
fn empty_calls() -> Vec<(String, Value)> {
    let put = |kind: &str, body: Value| json!({ "ops": [{ "op": "put", "id": "b", "kind": kind, "body": body }] });
    let diff = |hunk: Value| put("diff", json!({ "file": "f", "state": "proposed", "hunks": [hunk] }));
    let metric = |k: &str, v: Value| put("metric", json!({ "label": "L", "value": "1", k: v }));
    let mut out = vec![
        (
            "a title may be \"\"".to_string(),
            json!({ "ops": [{ "op": "put", "id": "b", "kind": "note", "title": "", "body": { "text": "x" } }] }),
        ),
        ("a why may be \"\"".into(), json!({ "ops": [{ "op": "remove", "id": "b", "why": "" }] })),
        ("a step's note may be \"\"".into(), put("plan", json!({ "steps": [{ "id": "a", "label": "L", "note": "" }] }))),
        ("a status's detail may be \"\"".into(), put("status", json!({ "text": "T", "detail": "" }))),
        ("a diff line may be \"\"".into(), diff(json!({ "id": "h", "lines": [""] }))),
        ("a hunk's at may be \"\"".into(), diff(json!({ "id": "h", "at": "", "lines": ["+x"] }))),
        ("a metric's was may be \"\"".into(), metric("was", json!(""))),
        ("a metric's unit may be \"\"".into(), metric("unit", json!(""))),
        ("a put's series may be []".into(), metric("series", json!([]))),
        ("a file's note may be \"\"".into(), put("file", json!({ "path": "p", "state": "reading", "note": "" }))),
    ];
    for (path, name, ..) in set_texts() {
        out.push((format!("{name}, set by a patch, may be \"\""), json!({ "ops": [{ "op": "patch", "id": "b", "set": { path: "" } }] })));
    }
    out
}

/// What the definition lets be empty is taken empty: each row nothing
/// refuses has a call that is, and every `?` field of the sketch is one of
/// them, or isn't a text.
#[test]
fn the_definition_s_empties_are_taken() {
    let calls = empty_calls();
    for r in declared().iter().filter(|r| r.refusal_says.is_none()) {
        let call = calls.iter().find(|(a, _)| *a == r.about).map(|(_, c)| c).unwrap_or_else(|| panic!("no call for {:?}", r.about));
        if let Err(e) = parse_call(call) {
            panic!("{}: refused: {e}", r.about);
        }
    }
    // Every `?` field in the sketch: a text "" leaves out, or not a text.
    let optional: [(&str, &str, Option<&str>); 14] = [
        ("plan", "state", None),
        ("plan", "note", Some("a step's note may be \"\"")),
        ("status", "detail", Some("a status's detail may be \"\"")),
        ("status", "progress", None),
        ("status", "state", None),
        ("diff", "from", None),
        ("diff", "hunks", None),
        ("diff", "at", Some("a hunk's at may be \"\"")),
        ("metric", "was", Some("a metric's was may be \"\"")),
        ("metric", "unit", Some("a metric's unit may be \"\"")),
        ("metric", "series", Some("a put's series may be []")),
        ("metric", "state", None),
        ("file", "line", None),
        ("file", "note", Some("a file's note may be \"\"")),
    ];
    let (_, schema) = definition();
    let sketch = says(&schema, "body").to_string();
    let mut found = Vec::new();
    for kind in Kind::AGENT.map(Kind::as_str) {
        let part = kind_part(&sketch, kind);
        for (i, _) in part.match_indices('?') {
            let name: String = part[..i].chars().rev().take_while(char::is_ascii_lowercase).collect::<Vec<_>>().into_iter().rev().collect();
            found.push((kind, name));
        }
    }
    let listed: Vec<(&str, String)> = optional.iter().map(|(k, n, _)| (*k, n.to_string())).collect();
    assert_eq!(found, listed, "the sketch's ? fields");
    let rows = declared();
    for (kind, name, row) in optional {
        if let Some(a) = row {
            assert!(rows.iter().any(|r| r.about == a && r.refusal_says.is_none()), "{kind}'s {name}: no row {a:?}");
        }
    }
}

/// The texts `SET_TEXTS` lists are `set_spec`'s: each path's widest cap of
/// the kinds that take it, and its minimum.
#[test]
fn the_set_texts_are_set_spec_s() {
    for (path, name, most, _, least) in set_texts() {
        let p = Path::parse(path).unwrap();
        let takes: Vec<(usize, usize)> = Kind::AGENT
            .iter()
            .filter_map(|&k| match set_spec(k, Author::Agent, &p)? {
                Spec::Text { min, max, .. } => Some((min, max)),
                Spec::NoteText => Some((1, NOTE_TEXT_MAX)),
                other => panic!("{name}: {other:?}"),
            })
            .collect();
        assert!(!takes.is_empty(), "{name}: no kind takes {path}");
        assert_eq!(takes.iter().map(|t| t.1).max(), Some(most), "{name}");
        let min = usize::from(matches!(least, Named::NotEmpty(..)));
        assert!(takes.iter().all(|t| t.0 == min), "{name}: {takes:?}");
    }
}

/// The words a line that measures a length or a count has. ` > max` and
/// ` < min` are comparisons with a bound by its name: one spelled otherwise
/// isn't selected (module docs).
const MEASURES: [&str; 13] = [
    ".len()",
    ".count()",
    "is_empty()",
    "_MAX",
    "_MIN",
    "at least",
    "at most",
    "more than",
    "must not be empty",
    "over {",
    "too deep",
    " > max",
    " < min",
];

/// The checks that take a bound.
const CHECKS: [&str; 9] = ["string(", "list(", "optional(", "one_line(", "id_list(", "diff_lines(", "series(", "note_text(", "whole("];

/// `cards-spec`'s call parser: what `parse_call` runs, file by file, and of
/// a file the parser shares, the one function it calls there.
const PARSER: [(&str, Option<&str>); 5] = [
    ("block.rs", None),
    ("block/op.rs", None),
    ("block/body.rs", None),
    ("block/patch.rs", None),
    ("doc.rs", Some("pub(crate) fn string(")),
];

/// The parser's source: each file's name, its text (of a shared file, the
/// function's, from its first line through the `}` that ends it) and the
/// line that text starts on.
pub(super) fn parser_source() -> Vec<(&'static str, String, usize)> {
    let src = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../cards-spec/src"));
    PARSER
        .iter()
        .map(|&(f, only)| {
            let text = std::fs::read_to_string(src.join(f)).unwrap();
            let (text, line) = match only {
                None => (text, 1),
                Some(start) => {
                    let from = text.find(&format!("\n{start}")).unwrap_or_else(|| panic!("{f}: no `{start}`")) + 1;
                    let end = from + text[from..].find("\n}\n").unwrap() + 2;
                    (text[from..end].to_string(), text[..from].matches('\n').count() + 1)
                }
            };
            (f.rsplit('/').next().unwrap(), text, line)
        })
        .collect()
}

/// Every line of the parser that measures: its file and its text, trimmed.
fn measuring_lines() -> Vec<(String, String)> {
    let ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = Vec::new();
    for (file, text, _) in parser_source() {
        for line in text.lines().map(str::trim) {
            if line.starts_with("//") || line.starts_with("pub const") || line.starts_with('#') {
                continue;
            }
            let check = CHECKS.iter().any(|c| line.match_indices(c).any(|(i, _)| i == 0 || !ident(line.as_bytes()[i - 1])));
            if check || MEASURES.iter().any(|m| line.contains(m)) {
                out.push((file.to_string(), line.to_string()));
            }
        }
    }
    out
}

/// A measuring line: the rows it enforces, or why it is no limit of a call's.
enum Site {
    Rows(&'static [&'static str]),
    Not(&'static str),
}

/// Every line of the parser that measures a length or a count (its file, its
/// text), and what it is. A line is listed once for each time it occurs.
#[test]
fn every_length_the_parser_measures_is_a_row() {
    let rows = declared();
    let mut found = measuring_lines();
    let mut listed: Vec<(String, String)> = SITES.iter().map(|(f, l, _)| (f.to_string(), l.to_string())).collect();
    found.sort();
    listed.sort();
    let new: Vec<&(String, String)> = found.iter().filter(|l| !listed.contains(l)).collect();
    let gone: Vec<&(String, String)> = listed.iter().filter(|l| !found.contains(l)).collect();
    assert!(new.is_empty() && gone.is_empty(), "lines that measure, not in SITES: {new:#?}\nin SITES, no longer in the parser: {gone:#?}");
    assert_eq!(found, listed, "a line is in SITES as often as in the parser");
    let mut named = vec![false; rows.len()];
    for (file, line, site) in SITES {
        match site {
            Rows(abouts) => {
                for a in *abouts {
                    let i = rows
                        .iter()
                        .position(|r| r.about == *a)
                        .unwrap_or_else(|| panic!("{file}: `{line}` enforces {a:?}, which isn't a row"));
                    named[i] = true;
                }
            }
            Not(why) => assert!(!why.is_empty()),
        }
    }
    let orphans: Vec<&str> = rows.iter().zip(&named).filter(|(_, n)| !**n).map(|(r, _)| r.about.as_str()).collect();
    assert!(orphans.is_empty(), "rows no line of the parser enforces: {orphans:#?}");
}

/// A pattern of the definition's shape, `^[…][…]{0,N}$`: the first
/// character's class, the rest's, and N.
struct Grammar {
    first: Vec<u8>,
    rest: Vec<u8>,
    most: usize,
}

impl Grammar {
    fn parse(p: &str) -> Self {
        let class = |c: &str| {
            let b = c.as_bytes();
            let mut out = Vec::new();
            let mut i = 0;
            while i < b.len() {
                if i + 2 < b.len() && b[i + 1] == b'-' {
                    out.extend(b[i]..=b[i + 2]);
                    i += 3;
                } else {
                    out.push(b[i]);
                    i += 1;
                }
            }
            out
        };
        let p = p.strip_prefix("^[").unwrap_or_else(|| panic!("not a pattern: {p}"));
        let (first, p) = p.split_once("][").unwrap();
        let (rest, p) = p.split_once("]{0,").unwrap();
        let most = p.strip_suffix("}$").unwrap().parse().unwrap();
        Grammar { first: class(first), rest: class(rest), most }
    }

    fn matches(&self, s: &str) -> bool {
        let b = s.as_bytes();
        !b.is_empty() && self.first.contains(&b[0]) && b.len() - 1 <= self.most && b[1..].iter().all(|c| self.rest.contains(c))
    }
}

/// The definition's two id grammars: a block's, the `id` pattern; an item's,
/// the same with a digit allowed first, as [`ITEM_IDS`] says.
fn grammars() -> (Grammar, Grammar) {
    let (_, schema) = definition();
    let id = says(&schema, "id");
    assert!(id.contains(ITEM_IDS), "the id description doesn't give an item's grammar: {id}");
    let block = Grammar::parse(id.split(' ').next().unwrap());
    let mut item = Grammar::parse(id.split(' ').next().unwrap());
    item.first.extend(b'0'..=b'9');
    (block, item)
}

/// Ids to try: every one or two of `az09_-uA.`, the edges of 24, and some by name.
fn probes() -> Vec<String> {
    let alphabet = "az09_-uA.";
    let mut out: Vec<String> = alphabet.chars().map(String::from).collect();
    for a in alphabet.chars() {
        for b in alphabet.chars() {
            out.push(format!("{a}{b}"));
        }
    }
    out.extend(["", "u-fix", "u-k3x7qa", "1fix", "u_fix", "fix-2"].map(String::from));
    for n in [24, 25] {
        out.push(format!("a{}", "b".repeat(n - 1)));
        out.push("0".repeat(n));
    }
    out
}

/// The definition's id grammars are the parser's (#16's review, round 2: it
/// gave the block's pattern for items too, which refuses `1fix` the parser
/// takes): a block id and an item id each match their grammar exactly when
/// the parser takes them.
#[test]
fn the_definition_s_id_grammars_are_the_parser_s() {
    let (block, item) = grammars();
    for s in probes() {
        assert_eq!(BlockId::parse(&s).is_some(), block.matches(&s), "a block id {s:?}");
        assert_eq!(ItemId::parse(&s).is_some(), item.matches(&s), "an item id {s:?}");
    }
}

/// An item the agent adds (a put's or an append's step or hunk) can't start
/// `u-`, the user's prefix, and the definition says so; but the agent may
/// name a user's item, or one with a leading digit, to set, tick, remove or
/// order it.
#[test]
fn a_new_item_can_t_start_u_and_any_item_can_be_named() {
    let (_, item) = grammars();
    let adding = |id: &str| {
        let step = json!({ "id": id, "label": "L" });
        let hunk = json!({ "id": id, "lines": ["+x"] });
        [
            json!({ "ops": [{ "op": "put", "id": "p", "kind": "plan", "body": { "steps": [step] } }] }),
            json!({ "ops": [{ "op": "put", "id": "d", "kind": "diff", "body": { "file": "f", "state": "proposed", "hunks": [hunk] } }] }),
            json!({ "ops": [{ "op": "patch", "id": "p", "append": { "steps": [step] } }] }),
            json!({ "ops": [{ "op": "patch", "id": "d", "append": { "hunks": [hunk] } }] }),
        ]
    };
    let mut users = 0;
    for s in probes().iter().filter(|s| item.matches(s)) {
        users += usize::from(s.starts_with("u-"));
        for call in adding(s) {
            match parse_call(&call) {
                Ok(_) => assert!(!s.starts_with("u-"), "{s:?} added: {call}"),
                Err(e) => assert!(s.starts_with("u-") && e.to_string().contains("starts with u-, which is the user's"), "{s:?}: {e}"),
            }
        }
    }
    assert!(users >= 3, "the probes have u- ids");
    for id in ["u-k3x7qa", "1fix"] {
        let patch = |part: &str, v: Value| json!({ "ops": [{ "op": "patch", "id": "p", part: v }] });
        for call in [
            patch("set", json!({ format!("steps.{id}.label"): "L" })),
            patch("state", json!({ id: "done" })),
            patch("remove", json!([format!("steps.{id}")])),
            patch("order", json!({ "steps": [id] })),
        ] {
            if let Err(e) = parse_call(&call) {
                panic!("naming {id}: {call}: {e}");
            }
        }
    }
}

/// No length refusal's advice sends the model into another field without
/// naming that field's limit, and the definition names it too.
#[test]
fn no_advice_leads_into_a_limit_it_does_not_name() {
    let table = advised();
    let (_, schema) = definition();
    let sketch = says(&schema, "body").to_string();
    for case in cases("limits") {
        if case.get("error").is_none() {
            continue;
        }
        // The refusal the code gives, not the golden: the advice under test is cards-spec's.
        let error = parse_call(&case["input"]).expect_err("a refused case").to_string();
        let error = error.as_str();
        let Some(a) = advice(error) else { continue };
        let i = table.iter().position(|t| t.text == a).unwrap_or_else(|| panic!("an advice not looked at: {a:?} ({error})"));
        if let Sends::Field { field, limit } = table[i].into {
            assert!(a.contains(field) && a.contains(&format!("up to {limit}")), "{error}: sends to {field} without its {limit}");
            assert!(sketch.contains(&format!("{field}?<={limit}")), "the definition doesn't name {field}'s {limit}");
        }
    }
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

use Site::{Not, Rows};

/// Every line of `cards-spec`'s call parser that measures a length or a
/// count ([`MEASURES`], [`CHECKS`]), as [`measuring_lines`] reads it, and what
/// it is: the rows it enforces, or why it is no limit of a call's.
const SITES: &[(&str, &str, Site)] = &[
    (
        "block.rs",
        r#"let ok = !b.is_empty() && b.len() <= BLOCK_ID_MAX && b[0].is_ascii_lowercase() && b[1..].iter().all(|&c| id_char(c));"#,
        Rows(&[r#"a block id (24 characters)"#, r#"a block id (at least 1 character)"#]),
    ),
    ("block.rs", r#"let ok = !b.is_empty()"#, Rows(&[r#"an item id (at least 1 character)"#])),
    ("block.rs", r#"&& b.len() <= ITEM_ID_MAX"#, Rows(&[r#"an item id (24 characters)"#])),
    (
        "block.rs",
        r#"self.0.strip_prefix("u-").is_some_and(|r| r.len() == USER_ID_CHARS && r.bytes().all(|c| USER_ID_ALPHABET.contains(&c)))"#,
        Not(r#"a user's id as the desk mints it (u- and 6 of a-z2-7); a call's u- id is refused before it is measured"#),
    ),
    ("block.rs", r#"Kind::Plan => PLAN_MAX_BYTES,"#, Rows(&[r#"a plan's body (4096 bytes, normalized)"#])),
    ("block.rs", r#"Kind::Status => STATUS_MAX_BYTES,"#, Rows(&[r#"a status's body (512 bytes, normalized)"#])),
    ("block.rs", r#"Kind::Diff => DIFF_MAX_BYTES,"#, Rows(&[r#"a diff's body (6144 bytes, normalized)"#])),
    ("block.rs", r#"Kind::Note => NOTE_MAX_BYTES,"#, Rows(&[r#"a note's body (2048 bytes, normalized)"#])),
    ("block.rs", r#"Kind::Metric => METRIC_MAX_BYTES,"#, Rows(&[r#"a metric's body (1024 bytes, normalized)"#])),
    ("block.rs", r#"Kind::File => FILE_MAX_BYTES,"#, Rows(&[r#"a file's body (512 bytes, normalized)"#])),
    ("block.rs", r#"Kind::Group => GROUP_MAX_BYTES,"#, Not(r#"a group's body: merge makes it on the board, never a call"#)),
    (
        "block.rs",
        r#"Receipt { ops: self.ops.len(), catalog: CATALOG, digest: self.digest() }"#,
        Not(r#"the receipt counts the ops a call carried"#),
    ),
    ("block.rs", r#"if deeper_than(input, CALL_MAX_DEPTH) {"#, Rows(&[r#"an op's depth (6, scalars counted)"#])),
    (
        "block.rs",
        r#"return Err(Error::new("input", format!("nested too deep: an op nests at most {OP_MAX_DEPTH} levels")));"#,
        Rows(&[r#"an op's depth (6, scalars counted)"#]),
    ),
    ("block.rs", r#"if json_len_within(input, CALL_MAX_BYTES).is_none() {"#, Rows(&[r#"a call's bytes (8192)"#])),
    (
        "block.rs",
        r#"return Err(Error::new("input", format!("over {CALL_MAX_BYTES} bytes; split the ops over calls or patch less")));"#,
        Rows(&[r#"a call's bytes (8192)"#]),
    ),
    (
        "block.rs",
        r#"return Err(Error::new("ops", format!("required: a list of {OPS_MIN} to {OPS_MAX} ops")));"#,
        Not(r#"the refusal of a list left out or not a list: it quotes the bounds the rows hold"#),
    ),
    (
        "block.rs",
        r#"return Err(Error::new("ops", format!("must be a list of {OPS_MIN} to {OPS_MAX} ops")));"#,
        Not(r#"the refusal of a list left out or not a list: it quotes the bounds the rows hold"#),
    ),
    ("block.rs", r#"let n = items.len();"#, Rows(&[r#"ops in a call (16)"#, r#"ops in a call (at least 1)"#])),
    ("block.rs", r#"if n < OPS_MIN {"#, Rows(&[r#"ops in a call (at least 1)"#])),
    ("block.rs", r#"return Err(Error::new("ops", "at least 1 op"));"#, Rows(&[r#"ops in a call (at least 1)"#])),
    ("block.rs", r#"if n > OPS_MAX {"#, Rows(&[r#"ops in a call (16)"#])),
    (
        "block.rs",
        r#"return Err(Error::new("ops", format!("at most {OPS_MAX} (got {n}); split them over calls")));"#,
        Rows(&[r#"ops in a call (16)"#]),
    ),
    ("block.rs", r#"if line.len() > RESULT_MAX_BYTES {"#, Not(r#"a receipt's 64 bytes: the line the extension writes, never a call's"#)),
    (
        "block.rs",
        r#"self.catalog == CATALOG && self.ops == batch.ops.len() && self.digest == batch.digest()"#,
        Not(r#"a receipt matched to its batch"#),
    ),
    (
        "block.rs",
        r#"let n = s.bytes().take_while(u8::is_ascii_digit).count();"#,
        Not(r#"a number in a receipt or a desk's line (r<N>, v<N>), never in a call"#),
    ),
    (
        "block.rs",
        r#"if digits.is_empty() || digits.len() > 9 || digits.starts_with('0') {"#,
        Not(r#"a number in a receipt or a desk's line (r<N>, v<N>), never in a call"#),
    ),
    ("block.rs", r#"if path.is_empty() { seg.to_string() } else { format!("{path}.{seg}") }"#, Not(r#"a refusal's path, built"#)),
    (
        "block.rs",
        r#"pub(crate) fn optional(o: &Map<String, Value>, key: &str, path: &str, max: usize) -> Result<Option<String>, Error> {"#,
        Not(r#"optional itself: its callers' rows hold each cap, and "" leaves the text out"#),
    ),
    (
        "block.rs",
        r#"Some(v) => Ok(Some(string(v, &join(path, key), Lines::Single, 0, max, "")?).filter(|s| !s.is_empty())),"#,
        Not(r#"optional itself: its callers' rows hold each cap, and "" leaves the text out"#),
    ),
    (
        "block.rs",
        r#"pub(crate) fn whole(v: &Value, path: &str, min: u64, max: u64) -> Result<u64, Error> {"#,
        Not(r#"whole itself: its callers' rows hold each range"#),
    ),
    (
        "block.rs",
        r#"Err(Error::new(path, format!("must be a whole number of at least {min} that fits 64 bits (got {})", crate::doc::json_quote(v))))"#,
        Not(r#"whole itself: its callers' rows hold each range"#),
    ),
    (
        "block.rs",
        r#"return Err(Error::new(path, format!("must be a list of 1 to {IDS_MAX} ids")));"#,
        Not(r#"the refusal of a list left out or not a list: it quotes the bounds the rows hold"#),
    ),
    (
        "block.rs",
        r#"if items.is_empty() {"#,
        Rows(&[r#"ids a collapse names (at least 1)"#, r#"ids a remove names (at least 1)"#, r#"ids a merge names (at least 1)"#]),
    ),
    (
        "block.rs",
        r#"return Err(Error::new(path, "at least 1 id"));"#,
        Rows(&[r#"ids a collapse names (at least 1)"#, r#"ids a remove names (at least 1)"#, r#"ids a merge names (at least 1)"#]),
    ),
    (
        "block.rs",
        r#"if items.len() > IDS_MAX {"#,
        Rows(&[r#"ids a collapse names (8)"#, r#"ids a remove names (8)"#, r#"ids a merge names (8)"#]),
    ),
    (
        "block.rs",
        r#"return Err(Error::new(path, format!("at most {IDS_MAX} (got {}){advice}", items.len())));"#,
        Rows(&[r#"ids a collapse names (8)"#, r#"ids a remove names (8)"#, r#"ids a merge names (8)"#]),
    ),
    ("block.rs", r#"let mut out: Vec<T> = Vec::with_capacity(items.len());"#, Not(r#"a vector's capacity"#)),
    (
        "block.rs",
        r#"if b.len() != 2 * N || !b.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {"#,
        Not(r#"a tag's hex digits: the desk's, never a call's"#),
    ),
    ("op.rs", r#"optional(o, "title", path, TITLE_MAX)"#, Rows(&[r#"a title (80 characters)"#, r#"a title may be """#])),
    ("op.rs", r#"let why = optional(o, "why", path, WHY_MAX)?;"#, Rows(&[r#"a why (80 characters)"#, r#"a why may be """#])),
    (
        "op.rs",
        r#"(None, Some(ids)) => Ok((None, id_list(ids, &join(path, "ids"), reference, "; use another op for the rest")?)),"#,
        Rows(&[r#"ids a collapse names (8)"#, r#"ids a remove names (8)"#]),
    ),
    (
        "op.rs",
        r#"let summary = string(summary, &p, Lines::Single, 1, SUMMARY_MAX, "")?;"#,
        Rows(&[r#"a run's summary (80 characters)"#, r#"a run's summary (not empty)"#]),
    ),
    (
        "op.rs",
        r#"return Err(Error::new(p, format!("required: the 1 to {IDS_MAX} blocks to group")));"#,
        Not(r#"the refusal of a list left out or not a list: it quotes the bounds the rows hold"#),
    ),
    (
        "op.rs",
        r#"let ids = id_list(v, &p, reference, &format!("; a group holds at most {GROUP_MAX}"))?;"#,
        Rows(&[r#"ids a merge names (8)"#]),
    ),
    ("op.rs", r#"let why = optional(o, "why", path, WHY_MAX)?;"#, Rows(&[r#"a why (80 characters)"#, r#"a why may be """#])),
    (
        "body.rs",
        r#"serde_json::to_vec(self).map_or(usize::MAX, |v| v.len())"#,
        Not(r#"a body's measure: Body::parse holds it to its kind's cap"#),
    ),
    (
        "body.rs",
        r#"format!("over {max} bytes for a {kind} (got {n}, normalized); shorten it or split it over blocks"),"#,
        Rows(&[
            r#"a plan's body (4096 bytes, normalized)"#,
            r#"a status's body (512 bytes, normalized)"#,
            r#"a diff's body (6144 bytes, normalized)"#,
            r#"a note's body (2048 bytes, normalized)"#,
            r#"a metric's body (1024 bytes, normalized)"#,
            r#"a file's body (512 bytes, normalized)"#,
        ]),
    ),
    ("body.rs", r#"if items.len() < min {"#, Not(r#"list itself: its callers' rows hold each bound"#)),
    (
        "body.rs",
        r#"return Err(Error::new(path, format!("at least {min} {what}")));"#,
        Not(r#"list itself: its callers' rows hold each bound"#),
    ),
    ("body.rs", r#"if items.len() > max {"#, Not(r#"list itself: its callers' rows hold each bound"#)),
    (
        "body.rs",
        r#"if n > max {"#,
        Rows(&[
            r#"a plan's body (4096 bytes, normalized)"#,
            r#"a status's body (512 bytes, normalized)"#,
            r#"a diff's body (6144 bytes, normalized)"#,
            r#"a note's body (2048 bytes, normalized)"#,
            r#"a metric's body (1024 bytes, normalized)"#,
            r#"a file's body (512 bytes, normalized)"#,
        ]),
    ),
    (
        "body.rs",
        r#"return Err(Error::new(path, format!("at most {max} {what} (got {}){advice}", items.len())));"#,
        Not(r#"list itself: its callers' rows hold each bound"#),
    ),
    (
        "body.rs",
        r#"return Err(Error::new(p, format!("required: {PLAN_STEPS_MIN} to {PLAN_STEPS_MAX} steps")));"#,
        Not(r#"the refusal of a list left out or not a list: it quotes the bounds the rows hold"#),
    ),
    (
        "body.rs",
        r#"let items = list(v, &p, PLAN_STEPS_MIN, PLAN_STEPS_MAX, "steps", "; split the plan or remove done steps")?;"#,
        Rows(&[r#"a plan's steps (20)"#, r#"a plan's steps (at least 1)"#]),
    ),
    (
        "body.rs",
        r#"let advice = format!("; shorten it (its note holds up to {STEP_NOTE_MAX})");"#,
        Rows(&[r#"a step's label (100 characters)"#]),
    ),
    (
        "body.rs",
        r#"let label = string(label, &join(path, "label"), Lines::Single, 1, STEP_LABEL_MAX, &advice)?;"#,
        Rows(&[r#"a step's label (100 characters)"#, r#"a step's label (not empty)"#]),
    ),
    (
        "body.rs",
        r#"let note = optional(o, "note", path, STEP_NOTE_MAX)?;"#,
        Rows(&[r#"a step's note (80 characters)"#, r#"a step's note may be """#]),
    ),
    (
        "body.rs",
        r#"let advice = format!("; shorten it (detail holds up to {STATUS_DETAIL_MAX})");"#,
        Rows(&[r#"a status's text (80 characters)"#]),
    ),
    (
        "body.rs",
        r#"let text = string(text, &join(path, "text"), Lines::Single, 1, STATUS_TEXT_MAX, &advice)?;"#,
        Rows(&[r#"a status's text (80 characters)"#, r#"a status's text (not empty)"#]),
    ),
    (
        "body.rs",
        r#"let detail = optional(o, "detail", path, STATUS_DETAIL_MAX)?;"#,
        Rows(&[r#"a status's detail (120 characters)"#, r#"a status's detail may be """#]),
    ),
    ("body.rs", r#"let n = whole(n, &join(path, "n"), 0, PROGRESS_MAX.into())? as u32;"#, Rows(&[r#"a status's progress (of 10^6)"#])),
    ("body.rs", r#"let of = whole(of, &join(path, "of"), 1, PROGRESS_MAX.into())? as u32;"#, Rows(&[r#"a status's progress (of 10^6)"#])),
    (
        "body.rs",
        r#"return Err(Error::new(join(path, "n"), format!("{n} is more than of ({of})")));"#,
        Rows(&[r#"a status's progress (n at most of)"#]),
    ),
    (
        "body.rs",
        r#"let file = string(file, &join(path, "file"), Lines::Single, 1, DIFF_FILE_MAX, "")?;"#,
        Rows(&[r#"a diff's file (200 characters)"#, r#"a diff's file (not empty)"#]),
    ),
    (
        "body.rs",
        r#"let items = list(v, &p, HUNKS_MIN, HUNKS_MAX, "hunks", "; propose fewer at once")?;"#,
        Rows(&[r#"a diff's hunks (6)"#, r#"a diff's hunks, given (at least 1)"#]),
    ),
    ("body.rs", r#"let lines: usize = hunks.iter().map(|h| h.lines.len()).sum();"#, Rows(&[r#"a diff's lines in all (120)"#])),
    ("body.rs", r#"if lines > DIFF_LINES_MAX {"#, Rows(&[r#"a diff's lines in all (120)"#])),
    (
        "body.rs",
        r#"return Err(Error::new(p, format!("at most {DIFF_LINES_MAX} lines in all (got {lines})")));"#,
        Rows(&[r#"a diff's lines in all (120)"#]),
    ),
    (
        "body.rs",
        r#"let at = optional(o, "at", path, HUNK_AT_MAX)?;"#,
        Rows(&[r#"a hunk's at (80 characters)"#, r#"a hunk's at may be """#]),
    ),
    ("body.rs", r#"let lines = diff_lines(v, &p, 1)?;"#, Rows(&[r#"a hunk's lines (at least 1)"#])),
    (
        "body.rs",
        r#"pub(crate) fn diff_lines(v: &Value, path: &str, min: usize) -> Result<Vec<String>, Error> {"#,
        Not(r#"diff_lines itself: its callers give the minimum, its own lines the rows"#),
    ),
    (
        "body.rs",
        r#"let items = list(v, path, min, DIFF_LINES_MAX, "lines", "")?;"#,
        Rows(&[r#"a hunk's lines (120)"#, r#"lines one append adds to a hunk (120)"#]),
    ),
    (
        "body.rs",
        r#"items.iter().enumerate().map(|(i, l)| string(l, &format!("{path}[{i}]"), Lines::Single, 0, DIFF_LINE_MAX, "")).collect()"#,
        Rows(&[r#"a diff line (160 characters)"#, r#"a diff line may be """#]),
    ),
    (
        "body.rs",
        r#"pub(crate) fn note_text(v: &Value, path: &str) -> Result<String, Error> {"#,
        Not(r#"note_text itself: its own lines hold the rows"#),
    ),
    (
        "body.rs",
        r#"let text = string(v, path, Lines::Multi, 1, NOTE_TEXT_MAX, "; split it over notes")?;"#,
        Rows(&[
            r#"a note's text (1500 characters)"#,
            r#"a note's text (not empty)"#,
            r#"a status's or a note's text, set by a patch (1500 characters)"#,
            r#"a status's or a note's text, set by a patch (not empty)"#,
        ]),
    ),
    ("body.rs", r#"let lines = text.split('\n').count();"#, Rows(&[r#"a note's lines (30)"#])),
    ("body.rs", r#"if lines > NOTE_LINES_MAX {"#, Rows(&[r#"a note's lines (30)"#])),
    (
        "body.rs",
        r#"return Err(Error::new(path, format!("at most {NOTE_LINES_MAX} lines (got {lines})")));"#,
        Rows(&[r#"a note's lines (30)"#]),
    ),
    ("body.rs", r#"Ok(NoteBody { text: note_text(text, &join(path, "text"))? })"#, Not(r#"note_text's call: its own lines hold the rows"#)),
    (
        "body.rs",
        r#"let label = string(label, &join(path, "label"), Lines::Single, 1, METRIC_LABEL_MAX, "")?;"#,
        Rows(&[r#"a metric's label (60 characters)"#, r#"a metric's label (not empty)"#]),
    ),
    (
        "body.rs",
        r#"let value = string(value, &join(path, "value"), Lines::Single, 1, METRIC_VALUE_MAX, "; format it shorter")?;"#,
        Rows(&[r#"a metric's value (16 characters)"#, r#"a metric's value (not empty)"#]),
    ),
    (
        "body.rs",
        r#"let was = optional(o, "was", path, METRIC_VALUE_MAX)?;"#,
        Rows(&[r#"a metric's was (16 characters)"#, r#"a metric's was may be """#]),
    ),
    (
        "body.rs",
        r#"let unit = optional(o, "unit", path, METRIC_VALUE_MAX)?;"#,
        Rows(&[r#"a metric's unit (16 characters)"#, r#"a metric's unit may be """#]),
    ),
    ("body.rs", r#"Some(v) => series(v, &join(path, "series"), SeriesIn::Put)?,"#, Rows(&[r#"a put's series may be []"#])),
    (
        "body.rs",
        r#"pub(crate) fn series(v: &Value, path: &str, at: SeriesIn) -> Result<Vec<Num>, Error> {"#,
        Not(r#"series itself: SeriesIn's lines give each place's minimum and advice, its list the rows"#),
    ),
    (
        "body.rs",
        r#"SeriesIn::Put => (0, format!("; keep the last {SERIES_MAX}")),"#,
        Rows(&[r#"a put's series may be []"#, r#"a metric's series (32)"#]),
    ),
    (
        "body.rs",
        r#"SeriesIn::Append => (1, format!("; append the last {SERIES_MAX} (the series keeps its last {SERIES_MAX})")),"#,
        Rows(&[r#"numbers one append adds to a series (at least 1)"#, r#"numbers one append adds to a series (32)"#]),
    ),
    (
        "body.rs",
        r#"let items = list(v, path, min, SERIES_MAX, "numbers", &advice)?;"#,
        Rows(&[r#"a metric's series (32)"#, r#"numbers one append adds to a series (32)"#]),
    ),
    (
        "body.rs",
        r#"let file_path = string(p, &join(path, "path"), Lines::Single, 1, FILE_PATH_MAX, "")?;"#,
        Rows(&[r#"a file's path (200 characters)"#, r#"a file's path (not empty)"#]),
    ),
    (
        "body.rs",
        r#"let line = o.get("line").map(|v| whole(v, &join(path, "line"), 1, u64::MAX)).transpose()?;"#,
        Rows(&[r#"a file's line: no ceiling, what 64 bits hold (2^64 - 1; 2^64 reads as a float)"#]),
    ),
    (
        "body.rs",
        r#"let note = optional(o, "note", path, FILE_NOTE_MAX)?;"#,
        Rows(&[r#"a file's note (80 characters)"#, r#"a file's note may be """#]),
    ),
    (
        "patch.rs",
        r#"!s.is_empty() && s.len() <= FIELD_NAME_MAX && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')"#,
        Rows(&[r#"a path's field name (16 characters; no kind has one this long)"#]),
    ),
    (
        "patch.rs",
        r#"const fn one_line(min: usize, max: usize) -> Spec {"#,
        Not(r#"one_line itself: set_spec's lines hold each text's bounds"#),
    ),
    (
        "patch.rs",
        r#"(_, "title", false, None) => one_line(0, TITLE_MAX),"#,
        Rows(&[r#"a title, set by a patch (80 characters)"#, r#"a title, set by a patch, may be """#]),
    ),
    (
        "patch.rs",
        r#"(Plan, "steps", true, Some("label")) => one_line(1, STEP_LABEL_MAX),"#,
        Rows(&[r#"a step's label, set by a patch (100 characters)"#, r#"a step's label, set by a patch (not empty)"#]),
    ),
    (
        "patch.rs",
        r#"(Plan, "steps", true, Some("note")) => one_line(0, STEP_NOTE_MAX),"#,
        Rows(&[r#"a step's note, set by a patch (80 characters)"#, r#"a step's note, set by a patch, may be """#]),
    ),
    (
        "patch.rs",
        r#"(Status, "text", false, None) => one_line(1, STATUS_TEXT_MAX),"#,
        Rows(&[r#"a status's text (80 characters)"#, r#"a status's or a note's text, set by a patch (not empty)"#]),
    ),
    (
        "patch.rs",
        r#"(Status, "detail", false, None) => one_line(0, STATUS_DETAIL_MAX),"#,
        Rows(&[r#"a status's detail, set by a patch (120 characters)"#, r#"a status's detail, set by a patch, may be """#]),
    ),
    (
        "patch.rs",
        r#"(Diff, "file", false, None) => one_line(1, DIFF_FILE_MAX),"#,
        Rows(&[r#"a diff's file, set by a patch (200 characters)"#, r#"a diff's file, set by a patch (not empty)"#]),
    ),
    (
        "patch.rs",
        r#"(Diff, "hunks", true, Some("at")) => one_line(0, HUNK_AT_MAX),"#,
        Rows(&[r#"a hunk's at, set by a patch (80 characters)"#, r#"a hunk's at, set by a patch, may be """#]),
    ),
    (
        "patch.rs",
        r#"(Metric, "label", false, None) => one_line(1, METRIC_LABEL_MAX),"#,
        Rows(&[r#"a metric's label, set by a patch (60 characters)"#, r#"a metric's label, set by a patch (not empty)"#]),
    ),
    (
        "patch.rs",
        r#"(Metric, "value", false, None) => one_line(1, METRIC_VALUE_MAX),"#,
        Rows(&[r#"a metric's value, set by a patch (16 characters)"#, r#"a metric's value, set by a patch (not empty)"#]),
    ),
    (
        "patch.rs",
        r#"(Metric, "was" | "unit", false, None) => one_line(0, METRIC_VALUE_MAX),"#,
        Rows(&[
            r#"a metric's was, set by a patch (16 characters)"#,
            r#"a metric's unit, set by a patch (16 characters)"#,
            r#"a metric's was, set by a patch, may be """#,
            r#"a metric's unit, set by a patch, may be """#,
        ]),
    ),
    (
        "patch.rs",
        r#"(File, "path", false, None) => one_line(1, FILE_PATH_MAX),"#,
        Rows(&[r#"a file's path, set by a patch (200 characters)"#, r#"a file's path, set by a patch (not empty)"#]),
    ),
    (
        "patch.rs",
        r#"(File, "note", false, None) => one_line(0, FILE_NOTE_MAX),"#,
        Rows(&[r#"a file's note, set by a patch (80 characters)"#, r#"a file's note, set by a patch, may be """#]),
    ),
    (
        "patch.rs",
        r#"(Plan, "steps", true, Some("label")) => one_line(1, STEP_LABEL_MAX),"#,
        Rows(&[r#"a step's label, set by a patch (100 characters)"#, r#"a step's label, set by a patch (not empty)"#]),
    ),
    (
        "patch.rs",
        r#"(Note, "title", false, None) => one_line(0, TITLE_MAX),"#,
        Not(r#"the user's edit (a note's title, §3.4): the desk writes it, never a call"#),
    ),
    (
        "patch.rs",
        r#"SetValue::Text(string(v, path, lines, min, max, "")?)"#,
        Not(r#"Spec::Text's check: set_spec's lines hold each text's bounds"#),
    ),
    (
        "patch.rs",
        r#"Spec::NoteText => SetValue::Text(note_text(v, path)?),"#,
        Rows(&[
            r#"a status's or a note's text, set by a patch (1500 characters)"#,
            r#"a status's or a note's text, set by a patch (not empty)"#,
        ]),
    ),
    (
        "patch.rs",
        r#"Spec::Whole { min, max } => SetValue::Whole(whole(v, path, min, max)?),"#,
        Rows(&[r#"a file's line: no ceiling, what 64 bits hold (2^64 - 1; 2^64 reads as a float)"#]),
    ),
    (
        "patch.rs",
        r#"let items = list(v, path, 1, PLAN_STEPS_MAX, "steps", "")?;"#,
        Rows(&[r#"steps one append adds (20)"#, r#"steps one append adds (at least 1)"#]),
    ),
    (
        "patch.rs",
        r#"let items = list(v, path, 1, HUNKS_MAX, "hunks", "")?;"#,
        Rows(&[r#"hunks one append adds (6)"#, r#"hunks one append adds (at least 1)"#]),
    ),
    (
        "patch.rs",
        r#"let lines: usize = hunks.iter().map(|h| h.lines.len()).sum();"#,
        Rows(&[r#"lines in all one append of hunks adds (120)"#]),
    ),
    ("patch.rs", r#"if lines > DIFF_LINES_MAX {"#, Rows(&[r#"lines in all one append of hunks adds (120)"#])),
    (
        "patch.rs",
        r#"return Err(Error::new(path, format!("at most {DIFF_LINES_MAX} lines in all (got {lines})")));"#,
        Rows(&[r#"lines in all one append of hunks adds (120)"#]),
    ),
    (
        "patch.rs",
        r#"ListSpec::Lines => Appended::Lines(diff_lines(v, path, 1)?),"#,
        Rows(&[r#"lines one append adds to a hunk (at least 1)"#]),
    ),
    (
        "patch.rs",
        r#"ListSpec::Series => Appended::Series(series(v, path, SeriesIn::Append)?),"#,
        Rows(&[r#"numbers one append adds to a series (at least 1)"#]),
    ),
    (
        "patch.rs",
        r#"self.append.is_empty() && self.order.is_empty() && self.remove.is_empty() && self.set.is_empty()"#,
        Not(r#"Parts::is_empty, the desk's (an edit's); a call's empty patch is refused where entries are counted"#),
    ),
    ("patch.rs", r#"if !self.append.is_empty() {"#, Not(r#"a patch's parts, written in order"#)),
    ("patch.rs", r#"if !self.order.is_empty() {"#, Not(r#"a patch's parts, written in order"#)),
    ("patch.rs", r#"if !self.remove.is_empty() {"#, Not(r#"a patch's parts, written in order"#)),
    ("patch.rs", r#"if !self.set.is_empty() {"#, Not(r#"a patch's parts, written in order"#)),
    ("patch.rs", r#"usize::from(!self.append.is_empty())"#, Not(r#"a patch's parts, counted for its line"#)),
    ("patch.rs", r#"+ usize::from(!self.order.is_empty())"#, Not(r#"a patch's parts, counted for its line"#)),
    ("patch.rs", r#"+ usize::from(!self.remove.is_empty())"#, Not(r#"a patch's parts, counted for its line"#)),
    ("patch.rs", r#"+ usize::from(!self.set.is_empty())"#, Not(r#"a patch's parts, counted for its line"#)),
    ("patch.rs", r#"let Some(ids) = v.as_array().filter(|a| !a.is_empty()) else {"#, Rows(&[r#"an order's ids (at least 1)"#])),
    ("patch.rs", r#"let mut seen: Vec<ItemId> = Vec::with_capacity(ids.len());"#, Not(r#"a vector's capacity"#)),
    ("patch.rs", r#"if entries.is_empty() {"#, Rows(&[r#"a patch's parts (at least 1)"#])),
    ("patch.rs", r#"let mut shapes: Vec<Vec<Kind>> = Vec::with_capacity(entries.len());"#, Not(r#"a vector's capacity"#)),
    ("patch.rs", r#"if has.is_empty() {"#, Not(r#"which kinds take a path: no length"#)),
    ("patch.rs", r#"if takes.is_empty() {"#, Not(r#"which kinds take a path: no length"#)),
    ("patch.rs", r#"if next.is_empty() {"#, Not(r#"which kinds take a path: no length"#)),
    ("patch.rs", r#"if let (Raw::Set(p, Value::String(s)), true) = (&e.raw, has.len() > 1)"#, Not(r#"which kinds take a path: no length"#)),
    // doc.rs's `string`: every text's check. Each call of it is a site of its
    // own, with the rows its bounds are.
    (
        "doc.rs",
        r#"pub(crate) fn string(v: &Value, path: &str, lines: Lines, min: usize, max: usize, advice: &str) -> Result<String, Error> {"#,
        Not(r#"string itself: each call's line holds its rows"#),
    ),
    ("doc.rs", r#"if n > max {"#, Not(r#"string itself: each call's line holds its rows"#)),
    (
        "doc.rs",
        r#"return Err(Error::new(path, format!("at most {max} characters (got {n}){advice}")));"#,
        Not(r#"string itself: each call's line holds its rows"#),
    ),
    ("doc.rs", r#"if char_len(&clean) < min {"#, Not(r#"string itself: each call's line holds its rows"#)),
    (
        "doc.rs",
        r#"let msg = if s.is_empty() { "must not be empty" } else { "must not be empty (it holds only invisible characters)" };"#,
        Not(r#"string itself: each call's line holds its rows"#),
    ),
];
