//! The `block` tool: results against the oracle's goldens, every refusal
//! (the corpus's, the worker's, the rate's), the rate windows, the gate,
//! and the description and manifest the design fixes.

use std::path::PathBuf;

use cards_spec::block::{CATALOG, NAMES, OPS_MAX, Receipt};
use serde_json::json;

use super::*;
use crate::tool::{Cards, INVALID_PARAMS, REFUSED, initialize};

const ACTOR: &str = "actor-0f1e2d3c4b5a69788796a5b4c3d2e1f0";
const GROUP: &str = "group-00112233445566778899aabbccddeeff";
const PARENT: &str = "actor-ffeeddccbbaa99887766554433221100";

fn root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn cases(name: &str) -> Vec<Value> {
    let path = root().join("fixtures/blocks").join(format!("{name}.json"));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    v["cases"].as_array().unwrap().clone()
}

/// A chat's `tool.call` params as `dev` writes them (`tool_call_params`).
fn chat(input: &Value) -> Value {
    json!({ "name": "block", "input": input, "session_id": "20261126-161500-b3b3", "cwd": "/home/u/project",
            "caller": { "actor": ACTOR, "group": GROUP } })
}

fn in_chat(session: &str, input: &Value) -> Value {
    json!({ "name": "block", "input": input, "session_id": session, "cwd": null })
}

/// A call of `n` ops, each a valid no-op on a block that needn't exist.
fn ops(n: usize) -> Value {
    json!({ "ops": vec![json!({ "op": "remove", "id": "x" }); n] })
}

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn refused(message: impl Into<String>) -> Refusal {
    Refusal { code: REFUSED, message: message.into() }
}

/// Every valid call in the corpus (`valid.json`, and `limits.json` at each
/// bound) gets `scripts/oracle_blocks.py`'s result, byte for byte: one line
/// of at most 64 bytes that binds the batch the desk reads back (§1.6).
#[test]
fn results_are_the_oracles() {
    let mut n = 0;
    for case in cases("valid").iter().chain(cases("limits").iter()).filter(|c| c.get("result").is_some()) {
        let what = case["about"].as_str().unwrap();
        let got = Blocks::default().call(&chat(&case["input"]), Instant::now()).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        assert_eq!(got, case["result"].as_str().unwrap(), "{what}");
        assert!(got.len() <= RESULT_MAX_BYTES && !got.contains('\n'), "{what}: {got:?}");
        let receipt = Receipt::parse(&got).unwrap();
        assert!(receipt.binds(&parse_call(&case["input"]).unwrap()), "{what}");
        assert_eq!(receipt.catalog, CATALOG);
        n += 1;
    }
    assert_eq!(n, 29 + 43, "every valid case and every accepted bound");
    // The longest result: 16 ops, the most a call carries.
    let got = Blocks::default().call(&chat(&ops(OPS_MAX)), Instant::now()).unwrap();
    assert_eq!(got.len(), "ok 16 ops (blocks/1 #0123456789abcdef)".len());
    assert!(got.starts_with("ok 16 ops (blocks/1 #") && got.ends_with(')'), "{got}");
    // Two spellings of one batch are one digest: the receipt names the
    // normalized batch, not the bytes sent.
    let a = Blocks::default().call(&chat(&json!({ "ops": [{ "op": "remove", "id": "x", "why": "" }] })), Instant::now());
    let b = Blocks::default().call(&chat(&json!({ "ops": [{ "id": "x", "op": "remove" }] })), Instant::now());
    assert_eq!(a.unwrap(), b.unwrap());
}

/// Every refusal in the corpus (`invalid.json`, and `limits.json` past each
/// bound) is a JSON-RPC invalid-params error with its teaching line, after
/// `cards_block: ` (§1.6): no receipt, so the desk draws a plain row.
#[test]
fn the_invalid_corpus_is_refused_line_for_line() {
    let mut n = 0;
    for case in cases("invalid").iter().chain(cases("limits").iter()).filter(|c| c.get("error").is_some()) {
        let what = case["about"].as_str().unwrap();
        let got = Blocks::default().call(&chat(&case["input"]), Instant::now()).unwrap_err();
        let want = format!("cards_block: {}", case["error"].as_str().unwrap());
        assert_eq!(got, Refusal { code: INVALID_PARAMS, message: want }, "{what}");
        assert!(Receipt::parse(&got.message).is_none(), "{what}");
        n += 1;
    }
    assert_eq!(n, 78 + 45);
    // §1.6's first refusal, as the design prints it.
    let first = cases("invalid").into_iter().find(|c| c["about"] == "§1.6's first refusal").unwrap();
    assert_eq!(
        Blocks::default().call(&chat(&first["input"]), Instant::now()).unwrap_err().message,
        r#"cards_block: ops[0].body.steps[2].state: "finished" is not a plan state (todo, doing, done, failed, skipped)"#
    );
    let no_input = json!({ "name": "block", "session_id": "s", "cwd": null });
    assert_eq!(
        Blocks::default().call(&no_input, Instant::now()).unwrap_err(),
        Refusal { code: INVALID_PARAMS, message: r#"cards_block: input: must be a JSON object {"ops":[…]}"#.into() }
    );
}

/// Who may keep blocks: the callers `chat_of` reads (§1.1). A worker is
/// refused before its input is read, so it can't validate its way in, and
/// its calls use none of a chat's rate.
#[test]
fn workers_are_refused() {
    let input = ops(1);
    let worker_caller = json!({ "actor": ACTOR, "group": GROUP, "parent": PARENT });
    let mut blocks = Blocks::default();
    let now = Instant::now();
    for params in [
        json!({ "name": "block", "input": input, "session_id": null, "cwd": "/p", "caller": worker_caller }),
        json!({ "name": "block", "input": input, "session_id": "s1", "cwd": "/p", "caller": worker_caller }),
        json!({ "name": "block", "input": input, "session_id": null, "cwd": "/p" }),
        json!({ "name": "block", "input": input }),
        json!({ "name": "block", "input": { "ops": [] }, "session_id": null, "caller": worker_caller }),
        json!({ "name": "block", "session_id": null, "caller": worker_caller }),
    ] {
        for _ in 0..CALLS_PER_MINUTE {
            assert_eq!(blocks.call(&params, now).unwrap_err(), refused(WORKER), "{params}");
        }
    }
    assert_eq!(WORKER, "cards_block: only the main chat has blocks");
    assert_eq!(blocks.rate.len(), 0, "a worker's call isn't counted");
    // A chat under `SYNAPS_HOOK_SESSION_ID=0`: no session, a caller without
    // a parent, keyed by its group.
    let by_group = json!({ "name": "block", "input": input, "session_id": null, "caller": { "actor": ACTOR, "group": GROUP } });
    assert!(blocks.call(&by_group, now).unwrap().starts_with("ok 1 ops"));
    assert!(blocks.rate.window(&format!("group {GROUP}")).is_some());
}

/// §7: 30 calls a minute. The 31st is refused with §1.6's line, isn't
/// counted, and the next is admitted once the first is a minute old.
#[test]
fn thirty_calls_a_minute() {
    let t0 = Instant::now();
    let mut rate = Rate::default();
    for i in 0..CALLS_PER_MINUTE as u64 {
        rate.admit("a", 1, t0 + Duration::from_millis(1000 * i)).unwrap();
    }
    for t in [29_500, 59_999] {
        assert_eq!(
            rate.admit("a", 1, t0 + Duration::from_millis(t)).unwrap_err(),
            "cards_block: 31 calls in the last minute; batch your ops or patch less"
        );
    }
    rate.admit("b", 1, t0 + secs(30)).unwrap();
    // At 60 s the call of 0 s is a minute old: one more fits, then none.
    rate.admit("a", 1, t0 + secs(60)).unwrap();
    assert!(rate.admit("a", 1, t0 + secs(60)).is_err());
    rate.admit("a", 1, t0 + secs(61)).unwrap();
    assert_eq!(rate.window("a").unwrap().len(), CALLS_PER_MINUTE + 2, "refused calls aren't counted");
}

/// §7: 120 ops a minute, counted with the call's own: a call that would
/// pass it is refused whole, and a smaller one may still fit.
#[test]
fn a_hundred_and_twenty_ops_a_minute() {
    let t0 = Instant::now();
    let mut rate = Rate::default();
    for i in 0..7 {
        rate.admit("a", OPS_MAX, t0 + secs(i)).unwrap();
    }
    assert_eq!(rate.admit("a", OPS_MAX, t0 + secs(10)).unwrap_err(), "cards_block: 128 ops in the last minute, over 120; patch less");
    assert_eq!(rate.admit("a", 9, t0 + secs(10)).unwrap_err(), "cards_block: 121 ops in the last minute, over 120; patch less");
    rate.admit("a", 8, t0 + secs(10)).unwrap();
    assert_eq!(rate.admit("a", 1, t0 + secs(59)).unwrap_err(), "cards_block: 121 ops in the last minute, over 120; patch less");
    rate.admit("b", OPS_MAX, t0 + secs(59)).unwrap();
    // At 60 s the first call's 16 ops have left.
    rate.admit("a", OPS_MAX, t0 + secs(60)).unwrap();
    assert!(rate.admit("a", 1, t0 + secs(60)).is_err());
    assert_eq!(OPS_PER_MINUTE, 120);
}

/// §7: 200 calls per 10 minutes, at a pace the minute allows (20 a minute).
#[test]
fn two_hundred_calls_in_ten_minutes() {
    let t0 = Instant::now();
    let at = |i: u64| t0 + Duration::from_millis(2_950 * i);
    let mut rate = Rate::default();
    for i in 0..CALLS_PER_TEN_MINUTES as u64 {
        rate.admit("a", 1, at(i)).unwrap_or_else(|e| panic!("call {i}: {e}"));
    }
    // The 200th was at 587.05 s; the first leaves at 600 s.
    for t in [588_000, 599_999] {
        assert_eq!(
            rate.admit("a", 1, t0 + Duration::from_millis(t)).unwrap_err(),
            "cards_block: 201 calls in the last 10 minutes; batch your ops or patch less"
        );
    }
    rate.admit("b", 1, t0 + secs(599)).unwrap();
    rate.admit("a", 1, t0 + secs(600)).unwrap();
    assert!(rate.admit("a", 1, t0 + secs(600)).is_err());
    assert_eq!(rate.window("a").unwrap().len(), CALLS_PER_TEN_MINUTES);
    // At 1190 s only a's call of 600 s is in its window: the other 199
    // have left, and so has the memory they took.
    rate.admit("b", 1, t0 + secs(1190)).unwrap();
    assert_eq!(rate.window("a").unwrap().len(), 1);
    assert!(rate.window("a").unwrap().capacity() <= 16, "{}", rate.window("a").unwrap().capacity());
    // Ten quiet minutes later both chats are forgotten, and a third starts.
    rate.admit("c", 1, t0 + secs(1800)).unwrap();
    assert_eq!(rate.len(), 1);
    assert!(rate.window("c").is_some());
}

fn busy(s: u64) -> String {
    format!("cards_block: {CHATS_MAX} other chats used blocks in the last 10 minutes; try again in {s} s")
}

/// Many chats: at most [`CHATS_MAX`], each with a call in its window. One
/// more is refused, and not kept, until the chat idle longest has been
/// quiet ten minutes; the chats kept go on as before, and one that calls
/// again keeps its place. Quiet, they all leave, and the table gives back
/// the memory the crowd took.
#[test]
fn at_most_chats_max_chats() {
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    let name = |i: u64| format!("session chat-{i}");
    let mut rate = Rate::default();
    // Chat i calls at i × 100 ms: the last of them at 25.5 s.
    for i in 0..CHATS_MAX as u64 {
        rate.admit(&name(i), 1, at(100 * i)).unwrap();
    }
    assert_eq!(rate.len(), CHATS_MAX);
    let crowd = rate.capacity();
    assert!(crowd >= CHATS_MAX);
    // One more, at 30 s: chat-0's call is 30 s old, so its place frees in 570 s.
    for t in [30_000, 30_001] {
        assert_eq!(rate.admit("session one-more", 1, at(t)).unwrap_err(), busy(570));
    }
    assert_eq!(rate.admit("session one-more", 1, at(599_999)).unwrap_err(), busy(1));
    assert_eq!(rate.len(), CHATS_MAX, "a refused chat isn't kept");
    assert!(rate.window("session one-more").is_none());
    // At 600 s chat-0's call is ten minutes old: it leaves, and one-more takes its place.
    rate.admit("session one-more", 1, at(600_000)).unwrap();
    assert!(rate.window(&name(0)).is_none());
    assert_eq!(rate.admit("session two-more", 1, at(600_000)).unwrap_err(), busy(1));
    // chat-1, idle longest now, calls again just before its call of 100 ms
    // leaves: it keeps its place, and chat-2 is the one to leave.
    rate.admit(&name(1), 1, at(600_050)).unwrap();
    assert_eq!(rate.admit("session two-more", 1, at(600_100)).unwrap_err(), busy(1));
    assert_eq!(rate.window(&name(1)).unwrap().len(), 1);
    rate.admit("session two-more", 1, at(600_200)).unwrap();
    assert!(rate.window(&name(2)).is_none());
    assert_eq!(rate.len(), CHATS_MAX);
    // Every chat kept goes on: its next call is counted beside its first.
    for i in 3..CHATS_MAX as u64 {
        rate.admit(&name(i), 1, at(600_200)).unwrap();
        assert_eq!(rate.window(&name(i)).unwrap().len(), 2);
    }
    assert_eq!(rate.len(), CHATS_MAX);
    // Ten quiet minutes after the last call, a new chat finds the table
    // empty, and its memory given back.
    rate.admit("session later", 1, at(1_200_200)).unwrap();
    assert_eq!(rate.len(), 1);
    assert!(rate.capacity() <= 16, "{} after {crowd}", rate.capacity());
}

/// Chats that come and go: four tables of chats, a call each, at the pace
/// that keeps [`CHATS_MAX`] in ten minutes. Each is admitted, the table never
/// holds more, and a chat that comes back after ten quiet minutes starts
/// over, its own limits as before.
#[test]
fn chats_come_and_go() {
    let t0 = Instant::now();
    let step = TEN_MINUTES / CHATS_MAX as u32;
    let mut rate = Rate::default();
    let mut most = 0;
    for i in 0..4 * CHATS_MAX as u32 {
        rate.admit(&format!("session chat-{i}"), 1, t0 + step * i).unwrap_or_else(|e| panic!("chat {i}: {e}"));
        most = most.max(rate.len());
    }
    assert_eq!(most, CHATS_MAX);
    let mut t = t0 + step * (4 * CHATS_MAX as u32) + TEN_MINUTES;
    for round in 0..3 {
        for _ in 0..CALLS_PER_MINUTE {
            rate.admit("session chat-0", 1, t).unwrap_or_else(|e| panic!("round {round}: {e}"));
        }
        assert!(rate.admit("session chat-0", 1, t).is_err(), "round {round}");
        assert_eq!(rate.len(), 1);
        assert!(rate.capacity() <= 16, "round {round}: {}", rate.capacity());
        t += TEN_MINUTES;
    }
}

/// No chat escapes its limit through eviction: one that spent its minute
/// is still refused while every other place fills and more chats knock,
/// whether it keeps trying or stays quiet, though it is the chat idle
/// longest. Only its own window lets it call again.
#[test]
fn no_chat_escapes_its_limit_through_eviction() {
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    let hot = "session hot";
    let spent = "cards_block: 31 calls in the last minute; batch your ops or patch less";
    let mut rate = Rate::default();
    for _ in 0..CALLS_PER_MINUTE {
        rate.admit(hot, 1, at(0)).unwrap();
    }
    for i in 1..CHATS_MAX as u64 {
        rate.admit(&format!("session other-{i}"), 1, at(100 * i)).unwrap();
        if i % 16 == 0 {
            assert_eq!(rate.admit(hot, 1, at(100 * i)).unwrap_err(), spent);
        }
    }
    assert_eq!(rate.len(), CHATS_MAX);
    // More chats knock, many times over: each is refused, and hot stays.
    for i in 0..4 * CHATS_MAX as u64 {
        assert_eq!(rate.admit(&format!("session knock-{i}"), 1, at(30_000)).unwrap_err(), busy(570));
    }
    assert_eq!(rate.window(hot).unwrap().len(), CALLS_PER_MINUTE);
    assert_eq!(rate.admit(hot, 1, at(59_999)).unwrap_err(), spent);
    rate.admit(hot, 1, at(60_000)).unwrap();
    // It comes back to its own count: its ten minutes hold all 31 calls.
    assert_eq!(rate.window(hot).unwrap().len(), CALLS_PER_MINUTE + 1);
    assert_eq!(rate.len(), CHATS_MAX);
}

/// Through the tool: a rate refusal is a JSON-RPC error with its own code;
/// a call the rate would refuse but the validator refuses first gets the
/// validation line, uncounted; chats and the two tools count apart.
#[test]
fn the_rate_through_the_tool() {
    let t0 = Instant::now();
    let mut blocks = Blocks::default();
    for i in 0..CALLS_PER_MINUTE as u32 {
        blocks.call(&chat(&ops(1)), t0 + Duration::from_millis(100) * i).unwrap();
    }
    let full = blocks.call(&chat(&ops(1)), t0 + secs(30)).unwrap_err();
    assert_eq!(full, refused("cards_block: 31 calls in the last minute; batch your ops or patch less"));
    let invalid = blocks.call(&chat(&json!({ "ops": [] })), t0 + secs(30)).unwrap_err();
    assert_eq!(invalid, Refusal { code: INVALID_PARAMS, message: "cards_block: ops: at least 1 op".into() });
    assert!(blocks.call(&in_chat("another", &ops(1)), t0 + secs(30)).is_ok());

    let mut cards = Cards::default();
    cards.initialize(&json!({ "config": { "blocks": true } }));
    let card = json!({ "name": "ui", "input": { "question": "Ship it?", "options": ["Yes", "No"] }, "session_id": "s", "cwd": null });
    for _ in 0..crate::tool::PER_MINUTE {
        cards.call(&card, t0).unwrap();
    }
    assert!(cards.call(&card, t0).is_err(), "the cards are spent");
    for _ in 0..CALLS_PER_MINUTE {
        assert!(cards.call(&in_chat("s", &ops(4)), t0).is_ok(), "blocks count apart from cards");
    }
    assert_eq!(
        cards.call(&in_chat("s", &ops(1)), t0).unwrap_err().message,
        "cards_block: 31 calls in the last minute; batch your ops or patch less"
    );
}

/// The gate (§1.1): the host passes the manifest's default as JSON, and an
/// environment or config value as a string.
#[test]
fn the_gate_reads_what_the_host_resolves() {
    for (config, on) in [
        (json!({}), false),
        (json!({ "blocks": null }), false),
        (json!({ "blocks": false }), false),
        (json!({ "blocks": true }), true),
        (json!({ "blocks": "true" }), true),
        (json!({ "blocks": " TRUE " }), true),
        (json!({ "blocks": "1" }), true),
        (json!({ "blocks": "yes" }), true),
        (json!({ "blocks": "On" }), true),
        (json!({ "blocks": "false" }), false),
        (json!({ "blocks": "0" }), false),
        (json!({ "blocks": "no" }), false),
        (json!({ "blocks": "off" }), false),
        (json!({ "blocks": "" }), false),
        (json!({ "blocks": "enabled" }), false),
        (json!({ "blocks": 1 }), false),
        (json!({ "blocks": ["true"] }), false),
        (json!({ "Blocks": true }), false),
        (json!({ "block": true }), false),
        (json!("blocks"), false),
        (Value::Null, false),
    ] {
        assert_eq!(gate(Some(&config)), on, "{config}");
    }
    assert!(!gate(None));
}

/// `initialize` with the gate on and off: off, one tool, and a `block`
/// call is no tool; on, `block` too, with §2.6's description and
/// `schema-blocks.json`, in a shape the host accepts. Off again (a new
/// `initialize`), it's gone.
#[test]
fn initialize_declares_block_only_when_on() {
    let mut cards = Cards::default();
    let call = in_chat("s", &ops(1));
    let off_line = "cards: no tool \"block\"; blocks are off (extension.cards.blocks)";
    assert_eq!(cards.call(&call, Instant::now()).unwrap_err(), Refusal { code: INVALID_PARAMS, message: off_line.into() });
    for config in [json!({}), json!({ "blocks": false }), json!({ "blocks": "off" })] {
        let init = cards.initialize(&json!({ "synaps_version": "0.12.0", "extension_protocol_version": 1, "config": config }));
        assert_eq!(init, initialize(false), "{config}");
        let tools = init["capabilities"]["tools"].as_array().unwrap();
        assert_eq!(tools.iter().map(|t| &t["name"]).collect::<Vec<_>>(), ["ui"], "{config}");
        assert_eq!(cards.call(&call, Instant::now()).unwrap_err().message, off_line);
        let other = cards.call(&json!({ "name": "blocks", "input": {} }), Instant::now()).unwrap_err();
        assert_eq!(other.message, "cards: no tool \"blocks\"; this extension has one, `ui`");
    }
    assert_eq!(cards.initialize(&json!({})), initialize(false), "no config at all");

    let init = cards.initialize(&json!({ "config": { "blocks": "true" } }));
    assert_eq!(init, initialize(true));
    assert_eq!(init["protocol_version"], 1);
    let tools = init["capabilities"]["tools"].as_array().unwrap();
    assert_eq!(tools.iter().map(|t| &t["name"]).collect::<Vec<_>>(), ["ui", "block"]);
    assert_eq!(tools[0], initialize(false)["capabilities"]["tools"][0], "ui is unchanged");
    let block = &tools[1];
    // The host's checks (`validate_registered_tool_specs`), and its names.
    let name = block["name"].as_str().unwrap();
    assert!(!name.contains(':') && !name.chars().any(|c| c.is_whitespace() || c.is_control()) && name.len() <= 64);
    assert_eq!(NAMES, [format!("cards_{name}"), format!("cards:{name}")]);
    assert_eq!(block["description"], DESCRIPTION.trim_end());
    assert_eq!(block["input_schema"], serde_json::from_str::<Value>(cards_spec::block::SCHEMA).unwrap());
    assert_eq!(block["input_schema"]["type"], "object");
    assert_eq!(block.as_object().unwrap().len(), 3);
    assert_eq!(cards.call(&call, Instant::now()).unwrap(), parse_call(&ops(1)).unwrap().receipt().to_string());
    let other = cards.call(&json!({ "name": "blocks", "input": {} }), Instant::now()).unwrap_err();
    assert_eq!(other.message, "cards: no tool \"blocks\"; this extension has two, `ui` and `block`");

    cards.initialize(&json!({ "config": { "blocks": false } }));
    assert_eq!(cards.call(&call, Instant::now()).unwrap_err().message, off_line);
}

/// The description is §2.6's quote, word for word: B3 ships it, and B5
/// changes the design and this file together.
#[test]
fn the_description_is_section_2_6() {
    let doc = std::fs::read_to_string(root().join("docs/blocks.md")).unwrap();
    let mut lines = doc.lines().skip_while(|l| !l.starts_with("### 2.6 ")).skip(1);
    let quote: Vec<&str> =
        lines.by_ref().skip_while(|l| !l.starts_with("> ")).take_while(|l| l.starts_with("> ")).map(|l| &l[2..]).collect();
    assert_eq!(quote.len(), 4);
    assert_eq!(DESCRIPTION, format!("{}\n", quote.join("\n")));
    for must in ["never retry for lack of a sign", "at most one closing call per turn", "[block <id> v<N> dismissed]", "use cards_ui"] {
        assert!(DESCRIPTION.contains(must), "{must}");
    }
}

/// The manifest declares the gate (§1.1): `blocks`, a switch, off.
#[test]
fn the_manifest_declares_the_gate_off() {
    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(root().join(".synaps-plugin/plugin.json")).unwrap()).unwrap();
    let ext = &manifest["extension"];
    assert_eq!(ext["permissions"], json!(["tools.register"]));
    assert_eq!(ext["hooks"], json!([]));
    let config = ext["config"].as_array().unwrap();
    assert_eq!(config.len(), 2, "blocks, then blocks_catalog (B7)");
    let entry = &config[0];
    assert_eq!(entry["key"], GATE);
    assert_eq!(entry["type"], "bool");
    assert_eq!(entry["default"], false);
    assert!(entry.get("required").is_none_or(|r| r == false));
    assert!(entry.get("secret_env").is_none());
    assert!(!gate(Some(&json!({ GATE: entry["default"] }))));
}

// ── blocks/2 (B7, docs/blocks.md §1.1, §2.6, §6.4) ──────────────────────

/// `blocks/2`'s line, the one quoted under "`blocks/2`'s line (B7)" in §2.6.
fn top_line() -> String {
    let doc = std::fs::read_to_string(root().join("docs/blocks.md")).unwrap();
    let mut lines = doc.lines().skip_while(|l| !l.starts_with("**`blocks/2`'s line (B7).**")).skip(1);
    let quote: Vec<&str> =
        lines.by_ref().skip_while(|l| !l.starts_with("> ")).take_while(|l| l.starts_with("> ")).map(|l| &l[2..]).collect();
    assert_eq!(quote.len(), 1, "one line");
    quote[0].to_string()
}

/// B5's baseline, frozen at 5e1f872 (`fixtures/blocks/b5-baseline/`).
fn baseline(name: &str) -> String {
    std::fs::read_to_string(root().join("fixtures/blocks/b5-baseline").join(name)).unwrap()
}

fn baseline_json(name: &str) -> Value {
    serde_json::from_str(&baseline(name)).unwrap()
}

fn declare(cards: &mut Cards, config: Value) -> Value {
    cards.initialize(&json!({ "synaps_version": "0.12.0", "extension_protocol_version": 1, "config": config }))
}

fn invalid(message: String) -> Refusal {
    Refusal { code: INVALID_PARAMS, message }
}

/// B5's constraint: unless `blocks_catalog` offers `blocks/2`, the agent
/// sees what it saw at 5e1f872, byte for byte: the declaration frozen there
/// (`b5-baseline/initialize.json`), not today's; a top call gets
/// `blocks/1`'s refusal, and every other call its old result.
/// (`tests/baseline.rs` checks the same on the wire, every call included.)
#[test]
fn the_agent_sees_blocks_1_unless_blocks_2_is_offered() {
    let before = baseline_json("initialize.json")["blocks_on"].clone();
    assert_eq!(before["capabilities"]["tools"][1]["description"], baseline("description-block.md").trim_end());
    assert_eq!(before["capabilities"]["tools"][1]["input_schema"], baseline_json("schema-blocks.json"));
    assert_eq!(initialize(true), before);
    let top = cases("top");
    for catalog in [
        None,
        Some(json!(null)),
        Some(json!(1)),
        Some(json!("1")),
        Some(json!(" 1 ")),
        Some(json!("blocks/1")),
        Some(json!("")),
        Some(json!(3)),
        Some(json!("3")),
        Some(json!("blocks/3")),
        Some(json!(0)),
        Some(json!(-2)),
        Some(json!(2.0)),
        Some(json!("2.0")),
        Some(json!("two")),
        Some(json!("blocks/02")),
        Some(json!(true)),
        Some(json!([2])),
    ] {
        let mut config = json!({ "blocks": true });
        if let Some(c) = &catalog {
            config["blocks_catalog"] = c.clone();
        }
        let mut cards = Cards::default();
        assert_eq!(declare(&mut cards, config), before, "{catalog:?}");
        for (i, case) in top.iter().enumerate() {
            let got = cards.call(&in_chat(&format!("s{i}"), &case["input"]), Instant::now());
            let want = match (case.get("blocks_1"), case.get("error")) {
                (Some(line), _) | (None, Some(line)) => Err(invalid(format!("{PREFIX}{}", line.as_str().unwrap()))),
                (None, None) => Ok(case["result"].as_str().unwrap().to_string()),
            };
            assert_eq!(got, want, "{catalog:?}: {}", case["about"]);
        }
    }
}

/// `blocks_catalog` at 2 offers `blocks/2`: §2.6's four lines and `blocks/2`'s
/// one, `blocks/2`'s schema, and `top.json`'s results and refusals. Blocks
/// off, it offers nothing.
#[test]
fn blocks_catalog_2_offers_the_top_strip() {
    for catalog in [json!(2), json!("2"), json!(" 2\n"), json!("blocks/2"), json!("BLOCKS/2")] {
        let mut cards = Cards::default();
        let init = declare(&mut cards, json!({ "blocks": "true", "blocks_catalog": catalog }));
        assert_eq!(init["protocol_version"], 1);
        let tools = init["capabilities"]["tools"].as_array().unwrap();
        assert_eq!(tools.iter().map(|t| &t["name"]).collect::<Vec<_>>(), ["ui", "block"], "{catalog}");
        assert_eq!(tools[0], baseline_json("initialize.json")["blocks_off"]["capabilities"]["tools"][0], "ui is unchanged");
        let block = &tools[1];
        // 5e1f872's description and schema, plus exactly blocks/2's line and
        // `at`'s "top".
        assert_eq!(block["description"], format!("{}\n{}", baseline("description-block.md").trim_end(), top_line()), "{catalog}");
        let mut schema = baseline_json("schema-blocks.json");
        let at = &mut schema["properties"]["ops"]["items"]["properties"]["at"];
        *at = json!({ "oneOf": [at.clone(), { "enum": ["top"] }] });
        assert_eq!(block["input_schema"], schema, "{catalog}");
        assert_eq!(block["input_schema"], cards_spec::block::schema(cards_spec::block::CATALOG_TOP), "{catalog}");
        assert_eq!(block.as_object().unwrap().len(), 3);
        for (i, case) in cases("top").iter().enumerate() {
            let got = cards.call(&in_chat(&format!("s{i}"), &case["input"]), Instant::now());
            let want = match case.get("error") {
                Some(line) => Err(invalid(format!("{PREFIX}{}", line.as_str().unwrap()))),
                None => Ok(case["result"].as_str().unwrap().to_string()),
            };
            assert_eq!(got, want, "{catalog}: {}", case["about"]);
        }
    }
    let mut cards = Cards::default();
    assert_eq!(declare(&mut cards, json!({ "blocks": false, "blocks_catalog": 2 })), initialize(false));
    let top = cases("top")[0]["input"].clone();
    let off = "cards: no tool \"block\"; blocks are off (extension.cards.blocks)";
    assert_eq!(cards.call(&in_chat("s", &top), Instant::now()).unwrap_err().message, off);
    // Initialized again, at 1: back to blocks/1, the rate kept.
    declare(&mut cards, json!({ "blocks": true, "blocks_catalog": 2 }));
    for _ in 0..CALLS_PER_MINUTE {
        cards.call(&in_chat("s", &top), Instant::now()).unwrap();
    }
    assert_eq!(declare(&mut cards, json!({ "blocks": true })), initialize(true));
    let line = format!("{PREFIX}{}", cases("top")[0]["blocks_1"].as_str().unwrap());
    assert_eq!(cards.call(&in_chat("s", &top), Instant::now()), Err(invalid(line)));
    let rate = cards.call(&in_chat("s", &ops(1)), Instant::now()).unwrap_err();
    assert_eq!(rate, refused(format!("{PREFIX}31 calls in the last minute; batch your ops or patch less")));
}

/// Under `blocks/2`, every `blocks/1` call of the corpus gets the result it
/// gets under `blocks/1`, `blocks/1` included (the lowest catalog it is in),
/// and every refusal is the same, but the one top call `blocks/2` takes.
#[test]
fn blocks_2_answers_every_blocks_1_call_as_blocks_1_does() {
    let mut one = Cards::default();
    declare(&mut one, json!({ "blocks": true }));
    let mut two = Cards::default();
    declare(&mut two, json!({ "blocks": true, "blocks_catalog": "2" }));
    let mut differ = Vec::new();
    for (i, case) in cases("valid").iter().chain(cases("invalid").iter()).chain(cases("limits").iter()).enumerate() {
        let chat = format!("chat-{i}");
        let a = one.call(&in_chat(&chat, &case["input"]), Instant::now());
        let b = two.call(&in_chat(&chat, &case["input"]), Instant::now());
        if a != b {
            differ.push(case["about"].as_str().unwrap().to_string());
            assert!(b.as_ref().is_ok_and(|r| r.contains("(blocks/2 #")), "{b:?}");
        } else if let Ok(r) = &a {
            assert_eq!(r, case["result"].as_str().unwrap());
            assert_eq!(Receipt::parse(r).unwrap().catalog, CATALOG);
        }
    }
    assert_eq!(differ, ["§1.1: at:\"top\" is blocks/2's"]);
}

/// The manifest declares `blocks_catalog` (B7): a number, 1 by default.
#[test]
fn the_manifest_declares_blocks_catalog_1() {
    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(root().join(".synaps-plugin/plugin.json")).unwrap()).unwrap();
    let entry = &manifest["extension"]["config"][1];
    assert_eq!(entry["key"], "blocks_catalog");
    assert_eq!(entry["type"], "number");
    assert_eq!(entry["default"], 1);
    assert!(entry["description"].as_str().unwrap().contains("blocks/2"));
    assert!(entry.get("required").is_none_or(|r| r == false));
    assert!(entry.get("secret_env").is_none());
    let mut cards = Cards::default();
    assert_eq!(declare(&mut cards, json!({ "blocks": true, "blocks_catalog": entry["default"] })), initialize(true));
}
