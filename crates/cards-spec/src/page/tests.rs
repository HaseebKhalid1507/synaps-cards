//! Unit tests of `cards_spec::page`: identities, records, health and
//! provenance, the page model's moves. The corpus is in
//! `tests/pages_corpus.rs`, the properties in `tests/pages.rs`.

use serde_json::{Value, json};

use super::call::{Call, Offer, parse_call};
use super::health::{self, Drawn, Gens, Reason, Renewal, State};
use super::ids::{BindId, Conv, Def, Inc, StoreId, Tgt, Ver};
use super::model::{Actor, Owner, Page};
use super::record::{self, By, Created, Gone, GoneContent, GoneState, Ident, Saved, StoreRecord};
use super::*;

const CONV: &str = "20261203-212004-9f3a";
const CWD: &str = "/home/haseeb/Projects/synaps-desk";

fn conv() -> Conv {
    Conv::parse(CONV).unwrap()
}

fn owner() -> Owner {
    Owner { conv: conv(), cwd: CWD.into(), cwd_given: "~/Projects/synaps-desk".into() }
}

fn inc() -> Inc {
    Inc::parse("pg-5b1e0c9a77d24f08a3c61e2d").unwrap()
}

fn actor(c: &str, at_ms: u64) -> Actor {
    Actor { conv: Conv::parse(c).unwrap(), cwd_given: CWD.into(), at_ms, random: [9; 8] }
}

fn create(input: Value) -> Page {
    let Ok(Call::Change(ch)) = parse_call(&input, &Offer::ALL) else { panic!("{input}") };
    let d = Call::Change(ch.clone()).digest();
    Page::create(ch.page.clone(), inc(), owner(), &ch, d, &actor(CONV, 1_000)).unwrap()
}

fn change(page: &Page, mut input: Value, by: &str, at_ms: u64) -> Result<super::model::Applied, Error> {
    input["page"] = json!(page.id.as_str());
    input["base"] = json!(page.ver().to_string());
    let Ok(Call::Change(ch)) = parse_call(&input, &Offer::ALL) else { panic!("{input}") };
    let d = Call::Change(ch.clone()).digest();
    page.apply(&ch, d, &actor(by, at_ms))
}

// ── Identities ────────────────────────────────────────────────────────────

#[test]
fn identities_are_exact_tokens() {
    let i = inc();
    assert_eq!(i.to_string(), "pg-5b1e0c9a77d24f08a3c61e2d");
    assert_eq!(Inc::mint([0xab; 12]).to_string(), format!("pg-{}", "ab".repeat(12)));
    for bad in [
        "pg-5B1E0C9A77D24F08A3C61E2D",
        "pg-5b1e0c9a77d24f08a3c61e2",
        "5b1e0c9a77d24f08a3c61e2d",
        "pg-5b1e0c9a77d24f08a3c61e2dd",
        "pg-5b1e0c9a77d24f08a3c61e2g",
    ] {
        assert!(Inc::parse(bad).is_none(), "{bad}");
    }
    assert!(StoreId::parse(&format!("st-{}", "0".repeat(32))).is_some());
    assert!(StoreId::parse(&format!("st-{}", "0".repeat(31))).is_none());
    assert_eq!(BindId::mint([1; 8]).to_string(), "cb-0101010101010101");
    assert!(BindId::parse("cb-010101010101010").is_none());
    // A version is the incarnation's hex, a dot and a revision from 1.
    let v = Ver { inc: i, rev: 14 };
    assert_eq!(v.to_string(), "5b1e0c9a77d24f08a3c61e2d.14");
    assert_eq!(Ver::parse("5b1e0c9a77d24f08a3c61e2d.14"), Some(v));
    for bad in [
        "5b1e0c9a77d24f08a3c61e2d.0",
        "5b1e0c9a77d24f08a3c61e2d.014",
        "5b1e0c9a77d24f08a3c61e2d.",
        "5b1e0c9a77d24f08a3c61e2d",
        "14",
        "pg-5b1e0c9a77d24f08a3c61e2d.14",
        "5b1e0c9a77d24f08a3c61e2d.14 ",
        "5b1e0c9a77d24f08a3c61e2d.4294967296",
    ] {
        assert_eq!(Ver::parse(bad), None, "{bad}");
    }
    assert!(Conv::parse("").is_none() && Conv::parse("a b").is_none() && Conv::parse(&"a".repeat(65)).is_none());
    assert!(Conv::parse(&"a".repeat(64)).is_some());
}

#[test]
fn a_definition_is_its_name_and_its_normal_form() {
    let a = Def::of("checks", br#"{"from":"file","path":"out/checks.json","read":"json","every":10}"#);
    assert_eq!(a, Def::of("checks", br#"{"from":"file","path":"out/checks.json","read":"json","every":10}"#));
    assert_ne!(a, Def::of("checkz", br#"{"from":"file","path":"out/checks.json","read":"json","every":10}"#));
    assert_ne!(a, Def::of("checks", br#"{"from":"file","path":"out/checks.json","read":"json","every":11}"#));
    // The name and the bytes are NUL-separated: no two pairs share bytes.
    assert_ne!(Def::of("ab", b"c"), Def::of("a", b"bc"));
    assert_eq!(a.to_string().len(), 16);
    assert_eq!(Tgt::of(b"/etc/x").to_string().len(), 16);
}

#[test]
fn key_paths_are_the_designs() {
    assert_eq!(key_at("ops[2].bind", "tiles.cost.value"), "ops[2].bind[\"tiles.cost.value\"]");
    assert_eq!(key_at("ops[2].bind", "text"), "ops[2].bind.text");
    assert_eq!(key_at("", "color"), "color");
}

// ── The model's moves ─────────────────────────────────────────────────────

#[test]
fn a_change_moves_rev_once_and_only_when_it_changes_something() {
    let p = create(json!({"page":"p","title":"P","ops":[{"op":"put","id":"a","kind":"markdown","body":{"text":"x"}}]}));
    assert_eq!((p.rev, p.blocks[0].rev, p.receipts.len()), (1, 1, 0));
    // The same put again: nothing moves, no receipt.
    let same = change(&p, json!({"ops":[{"op":"put","id":"a","kind":"markdown","body":{"text":"x"}}]}), "other-conv", 2_000).unwrap();
    assert!(!same.changed);
    assert_eq!(same.page, p);
    // Two ops on one block: the page moves once, the block once a call.
    let two =
        change(&p, json!({"ops":[{"op":"patch","id":"a","set":{"text":"y"}},{"op":"patch","id":"a","title":"A"}]}), "other-conv", 3_000)
            .unwrap();
    assert!(two.changed);
    let q = two.page;
    assert_eq!((q.rev, q.blocks[0].rev, q.blocks[0].by.as_str(), q.updated_ms), (2, 2, "other-conv", 3_000));
    assert_eq!((q.receipts.len(), q.receipts[0].base, q.receipts[0].rev), (1, 1, 2));
    assert!(matches!(&q.writer.who, super::model::Who::Conv(c) if c.as_str() == "other-conv"));
}

#[test]
fn receipts_keep_the_last_eight() {
    let mut p = create(json!({"page":"p","title":"P"}));
    for i in 0..11 {
        p = change(&p, json!({"title": format!("P{i}")}), CONV, 2_000 + i).unwrap().page;
    }
    assert_eq!(p.rev, 12);
    assert_eq!(p.receipts.len(), RECEIPTS_MAX);
    assert_eq!(p.receipts.first().unwrap().rev, 5);
    assert_eq!(p.receipts.last().unwrap().rev, 12);
}

#[test]
fn a_chat_binds_its_conversation_and_a_re_point_makes_a_new_binding() {
    let chat = json!({"op":"put","id":"chat","kind":"chat","body":{"session":"self"}});
    let p = create(json!({"page":"p","title":"P","ops":[chat]}));
    let b = p.chat.clone().unwrap();
    assert_eq!((b.conv.as_str(), b.bind.to_string().as_str()), (CONV, "cb-0909090909090909"));
    // The same conversation puts it again: the binding stays.
    let same = change(&p, json!({"ops":[chat]}), CONV, 2_000).unwrap();
    assert!(!same.changed);
    // Another conversation puts it: a new binding, to that conversation.
    let moved = change(&p, json!({"ops":[chat]}), "another-conv", 3_000).unwrap().page;
    assert_eq!(moved.chat.as_ref().unwrap().conv.as_str(), "another-conv");
    // Removing the chat drops the binding; a page with a tell can't lose it.
    let gone = change(&moved, json!({"ops":[{"op":"remove","id":"chat"}]}), CONV, 4_000).unwrap().page;
    assert!(gone.chat.is_none());
    let tells = change(
        &moved,
        json!({"ops":[{"op":"put","id":"acts","kind":"actions","body":{"buttons":[{"id":"go","label":"Go","do":{"tell":"Go."}}]}}]}),
        CONV,
        5_000,
    )
    .unwrap()
    .page;
    let e = change(&tells, json!({"ops":[{"op":"remove","id":"chat"}]}), CONV, 6_000).unwrap_err();
    assert_eq!(e.to_string(), "ops[0]: add a chat block: a button tells the page's chat");
    // A chat replaced by another kind drops the binding too.
    let md = change(&moved, json!({"ops":[{"op":"put","id":"chat","kind":"markdown","body":{"text":"x"}}]}), CONV, 7_000).unwrap().page;
    assert!(md.chat.is_none());
}

#[test]
fn a_patch_applies_in_its_phases() {
    let p = create(json!({"page":"p","title":"P","sources":{"a":{"from":"file","path":"data/a.json"}},"ops":[
        {"op":"put","id":"l","kind":"list","body":{"items":[{"id":"i1","label":"One"},{"id":"i2","label":"Two"},{"id":"i3","label":"Three"}]}},
        {"op":"put","id":"g","kind":"log","body":{"lines":["l1"]}},
        {"op":"put","id":"s","kind":"stats","body":{"tiles":[{"id":"t","label":"T","value":"1"}]}}]}));
    // Order: named first, the rest after in their order; ids not there ignored.
    let q = change(&p, json!({"ops":[{"op":"patch","id":"l","order":{"items":["i3","nope","i1"]}}]}), CONV, 2).unwrap().page;
    let ids: Vec<String> =
        q.to_value()["blocks"][0]["body"]["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids, ["i3", "i1", "i2"]);
    // A list that rolls keeps its newest.
    let lines: Vec<String> = (0..120).map(|i| format!("n{i}")).collect();
    let q = change(&p, json!({"ops":[{"op":"patch","id":"g","append":{"lines":lines}}]}), CONV, 3).unwrap().page;
    let got = q.to_value()["blocks"][1]["body"]["lines"].clone();
    assert_eq!((got.as_array().unwrap().len(), got[0].as_str().unwrap(), got[99].as_str().unwrap()), (100, "n20", "n119"));
    // Binding a path drops what was typed there; unbinding it with null
    // and setting it types it again.
    let q = change(&p, json!({"ops":[{"op":"patch","id":"s","bind":{"tiles.t.value":"a.k"}}]}), CONV, 4).unwrap().page;
    assert!(q.to_value()["blocks"][2]["body"]["tiles"][0].get("value").is_none());
    let r = change(&q, json!({"ops":[{"op":"patch","id":"s","bind":{"tiles.t.value":null},"set":{"tiles.t.value":"2"}}]}), CONV, 5)
        .unwrap()
        .page;
    assert_eq!(r.to_value()["blocks"][2]["body"]["tiles"][0]["value"], "2");
    assert!(r.blocks[2].bind.is_empty());
    // null removes.
    let q = change(
        &p,
        json!({"ops":[{"op":"patch","id":"l","set":{"items.i1.note":"n"}},{"op":"patch","id":"l","set":{"items.i1.note":null}}]}),
        CONV,
        6,
    )
    .unwrap();
    assert!(!q.changed, "set and removed again is no change");
}

#[test]
fn a_call_is_all_or_nothing() {
    let p = create(json!({"page":"p","title":"P","ops":[{"op":"put","id":"a","kind":"markdown","body":{"text":"x"}}]}));
    let e = change(
        &p,
        json!({"title":"Q","ops":[{"op":"patch","id":"a","set":{"text":"y"}},{"op":"patch","id":"zz","set":{"text":"y"}}]}),
        CONV,
        2,
    )
    .unwrap_err();
    assert_eq!(e.to_string(), "ops[1]: no block \"zz\" on p (it has: a)");
    assert_eq!(p.title, "P");
}

#[test]
fn moves_and_places() {
    let p = create(json!({"page":"p","title":"P","ops":[
        {"op":"put","id":"a","kind":"markdown","body":{"text":"x"}},
        {"op":"put","id":"b","kind":"markdown","body":{"text":"x"}},
        {"op":"put","id":"c","kind":"markdown","body":{"text":"x"},"after":""}]}));
    let ids = |p: &Page| p.blocks.iter().map(|b| b.id.to_string()).collect::<Vec<_>>();
    assert_eq!(ids(&p), ["c", "a", "b"]);
    let q = change(&p, json!({"ops":[{"op":"move","id":"c","after":"b"}]}), CONV, 2).unwrap().page;
    assert_eq!(ids(&q), ["a", "b", "c"]);
    assert_eq!(q.rev, 2, "an order is something a page says");
    let e = change(&p, json!({"ops":[{"op":"move","id":"c","after":"c"}]}), CONV, 2).unwrap_err();
    assert_eq!(e.to_string(), "ops[0].after: a block can't go after itself");
}

// ── Records ───────────────────────────────────────────────────────────────

fn receipt(rev: u32) -> super::model::Receipt {
    super::model::Receipt {
        digest: crate::digest::Digest::parse("0123456789abcdef").unwrap(),
        conv: conv(),
        base: rev - 1,
        rev,
        did: super::model::Did::Change,
        at_ms: 7,
    }
}

#[test]
fn records_read_back_in_normal_form() {
    let id = PageId::parse("pr-150").unwrap();
    let ident = Ident {
        id: id.clone(),
        inc: inc(),
        created_ms: 5,
        owner: owner(),
        created: Created::Kept { digest: crate::digest::Digest::parse("0123456789abcdef").unwrap(), conv: conv(), at_ms: 5 },
        recovered: false,
    };
    let v = serde_json::to_value(&ident).unwrap();
    assert_eq!(Ident::parse(&v).unwrap(), ident);
    assert_eq!(
        serde_json::to_string(&ident).unwrap(),
        format!(
            r#"{{"format":1,"id":"pr-150","inc":"pg-5b1e0c9a77d24f08a3c61e2d","created_ms":5,"owner":{{"conv":"{CONV}","cwd":"{CWD}","cwd_given":"~/Projects/synaps-desk"}},"created":{{"digest":"0123456789abcdef","conv":"{CONV}","at_ms":5}}}}"#
        )
    );
    let lost = Ident { created: Created::Lost, recovered: true, ..ident.clone() };
    let v = serde_json::to_value(&lost).unwrap();
    assert_eq!((v["created"].clone(), v["recovered"].clone()), (json!({"lost": true}), json!(true)));
    assert_eq!(Ident::parse(&v).unwrap(), lost);
    let mut bad = v.clone();
    bad["recovered"] = json!(false);
    assert_eq!(Ident::parse(&bad).unwrap_err().to_string(), "recovered: is written only as true");
    let mut rel = serde_json::to_value(&ident).unwrap();
    rel["owner"]["cwd"] = json!("Projects/x");
    assert!(Ident::parse(&rel).unwrap_err().to_string().starts_with("owner.cwd: must be an absolute folder"));

    let store = StoreRecord { format: 1, store: StoreId::parse(&format!("st-{}", "a".repeat(32))).unwrap(), profile: None, created_ms: 1 };
    let v = serde_json::to_value(&store).unwrap();
    assert_eq!(v["profile"], Value::Null);
    assert_eq!(StoreRecord::parse(&v).unwrap(), store);
    for bad in [json!(""), json!("a/b"), json!(3)] {
        let mut b = v.clone();
        b["profile"] = bad;
        assert!(StoreRecord::parse(&b).is_err());
    }

    let mut values = std::collections::BTreeMap::new();
    values.insert("usd".to_string(), json!("2400"));
    values.insert("hard".to_string(), json!(true));
    let saved = Saved {
        inc: inc(),
        sgen: 3,
        forms: [(
            "limit".to_string(),
            record::Kept { schema: crate::digest::Digest::parse("00000000000000ff").unwrap(), n: 2, values, at_ms: 9 },
        )]
        .into(),
    };
    let v = serde_json::to_value(&saved).unwrap();
    assert_eq!(Saved::parse(&v).unwrap(), saved);
    let mut big = v.clone();
    for k in ["a", "b", "c"] {
        big["forms"]["limit"]["values"][k] = json!("x".repeat(1400));
    }
    assert!(Saved::parse(&big).unwrap_err().to_string().starts_with("forms: over 4096 bytes of kept values"));
    let mut num = v.clone();
    num["forms"]["limit"]["values"]["usd"] = json!(2400);
    assert_eq!(Saved::parse(&num).unwrap_err().to_string(), "forms.limit.values.usd: must be a field's text or true/false");
}

#[test]
fn a_marker_keeps_what_answers_a_retry_and_no_content() {
    let gone = Gone {
        id: PageId::parse("pr-150").unwrap(),
        inc: inc(),
        by: By::Agent,
        state: GoneState::Gone,
        at_ms: 10,
        cwd: CWD.into(),
        created: Created::Lost,
        receipts: (2..=10).map(receipt).collect(),
        content: Some(GoneContent { hold: true, until_ms: 99, rev: 9, title: "T".repeat(80) }),
    };
    assert_eq!(gone.receipts.len(), record::GONE_RECEIPTS_MAX);
    let v = serde_json::to_value(&gone).unwrap();
    assert_eq!(Gone::parse(&v).unwrap(), gone);
    let marker = gone.marker();
    let m = serde_json::to_value(&marker).unwrap();
    assert_eq!(m["state"], "purged");
    for k in ["hold", "until_ms", "rev", "title"] {
        assert!(m.get(k).is_none(), "{k}");
    }
    assert_eq!(Gone::parse(&m).unwrap(), marker);
    let (rec, mark) = (serde_json::to_vec(&gone).unwrap().len(), serde_json::to_vec(&marker).unwrap().len());
    assert!(mark < rec);
    // Beside its folder, a marker of the most receipts fits its bound
    // (§1.10): with the longest conversation ids.
    let long = Conv::parse(&"c".repeat(ids::CONV_MAX)).unwrap();
    let worst = Gone {
        receipts: (2..=10)
            .map(|r| super::model::Receipt { conv: long.clone(), base: u32::MAX - 1, rev: u32::MAX, at_ms: u64::MAX, ..receipt(r) })
            .collect(),
        created: Created::Kept { digest: crate::digest::Digest::parse("0123456789abcdef").unwrap(), conv: long.clone(), at_ms: u64::MAX },
        id: PageId::parse(&"p".repeat(PAGE_ID_MAX)).unwrap(),
        at_ms: u64::MAX,
        ..marker.clone()
    };
    let n = serde_json::to_vec(&worst).unwrap().len() - CWD.len();
    assert!(n <= record::MARKER_MAX_BESIDE_CWD, "{n}");
    // A marker with content, or content missing from a record, is refused.
    let mut bad = m.clone();
    bad["title"] = json!("T");
    assert_eq!(Gone::parse(&bad).unwrap_err().to_string(), "title: a marker keeps nothing of the page's content");
    let mut bad = v.clone();
    bad.as_object_mut().unwrap().remove("hold");
    assert!(Gone::parse(&bad).is_err());
}

#[test]
fn a_newer_record_is_unsupported_not_damaged() {
    let n = record::newer(&json!({"format": 2, "id": "pr-150", "inc": "pg-5b1e0c9a77d24f08a3c61e2d", "whatever": [1]})).unwrap();
    assert_eq!((n.format, n.id.unwrap().as_str(), n.inc.unwrap()), (2, "pr-150", inc()));
    assert!(record::newer(&json!({"format": 1})).is_none());
    assert!(record::newer(&json!({"format": "2"})).is_none());
    let odd = record::newer(&json!({"format": 7, "id": 3})).unwrap();
    assert!(odd.id.is_none() && odd.inc.is_none());
}

#[test]
fn a_page_record_holds_its_identity() {
    let p = create(json!({"page":"p","title":"P"}));
    let ident = Ident { id: p.id.clone(), inc: p.inc, created_ms: 1, owner: p.owner.clone(), created: Created::Lost, recovered: false };
    assert!(ident.holds(&p));
    let other = Ident { inc: Inc::mint([1; 12]), ..ident.clone() };
    assert!(!other.holds(&p));
    let moved = Ident { owner: Owner { cwd: "/elsewhere".into(), ..p.owner.clone() }, ..ident };
    assert!(!moved.holds(&p));
}

// ── Health ────────────────────────────────────────────────────────────────

#[test]
fn stale_backoff_and_drawn() {
    assert_eq!(health::stale_after_ms(Renewal::Every(10)), Some(55_000), "every + 45 s");
    assert_eq!(health::stale_after_ms(Renewal::Every(60)), Some(180_000), "3 × every");
    assert_eq!(health::stale_after_ms(Renewal::Every(22)), Some(67_000));
    assert_eq!(health::stale_after_ms(Renewal::Every(23)), Some(69_000));
    assert_eq!(health::stale_after_ms(Renewal::List), Some(15_000));
    assert_eq!(health::stale_after_ms(Renewal::Attached), None);
    assert_eq!(
        (health::backoff_s(10, 0), health::backoff_s(10, 1), health::backoff_s(10, 4), health::backoff_s(10, 5), health::backoff_s(10, 60)),
        (10, 20, 160, 300, 300)
    );
    assert_eq!(health::backoff_s(600, 3), 600, "never under every");
    let r = Renewal::Every(10);
    assert_eq!(health::drawn(State::Ok, Some(55_000), r, true), Drawn::Live);
    assert_eq!(health::drawn(State::Ok, Some(55_001), r, true), Drawn::Stale);
    assert_eq!(health::drawn(State::Quiet, Some(1), r, true), Drawn::Quiet);
    assert_eq!(health::drawn(State::Quiet, Some(60_000), r, true), Drawn::Stale);
    assert_eq!(health::drawn(State::Ok, None, r, true), Drawn::Stale);
    assert_eq!(health::drawn(State::Ok, None, Renewal::Attached, true), Drawn::Live);
    assert_eq!(health::drawn(State::Failed, Some(1), r, true), Drawn::Failed);
    assert_eq!(health::drawn(State::Off, Some(1), r, true), Drawn::Off);
    assert_eq!(health::drawn(State::Reading, None, r, true), Drawn::Reading);
    assert_eq!(health::drawn(State::Ok, Some(1), r, false), Drawn::Held);
}

#[test]
fn a_failure_and_a_recovery_move_hgen_twice_and_vgen_never() {
    let mut g = Gens::default();
    assert!(g.value(b"[1,2]") && g.say(State::Ok, None, 0));
    assert_eq!((g.vgen, g.hgen), (1, 1));
    assert!(!g.value(b"[1,2]") && !g.say(State::Ok, None, 0));
    let why = Reason { code: "read".into(), text: "no such file".into() };
    assert!(g.say(State::Failed, Some(why.clone()), 0));
    assert!(!g.say(State::Failed, Some(why), 0));
    assert!(!g.value(b"[1,2]") && g.say(State::Ok, None, 0));
    assert_eq!((g.vgen, g.hgen), (1, 3));
    assert!(g.value(b"[1,3]"));
    assert_eq!(g.vgen, 2);
    assert!(g.say(State::Ok, None, 1), "a skipped read is something the reader says");
}

#[test]
fn health_crosses_the_wire_as_spans() {
    let h = health::Health {
        def: Def::of("a", b"{}"),
        tgt: None,
        vgen: 1,
        hgen: 2,
        state: State::Failed,
        reason: Some(Reason { code: "read".into(), text: "gone".into() }),
        checked_ago_ms: Some(10),
        ok_ago_ms: None,
        produced_ago_ms: None,
        skipped: 0,
        next_in_ms: Some(20_000),
    };
    let v = serde_json::to_value(&h).unwrap();
    assert_eq!(v["state"], "failed");
    assert!(v.get("ok_ago_ms").is_none() && v.get("tgt").is_none());
    assert!(
        v.as_object()
            .unwrap()
            .keys()
            .all(|k| !k.ends_with("_at") && !k.ends_with("_ms") || k.ends_with("_ago_ms") || k.ends_with("_in_ms"))
    );
}

#[test]
fn a_bound_slot_never_draws_an_old_value_beside_a_live_source() {
    use super::eval::{Answer, Extent, Got, Miss};
    use super::fit::Fitted;
    use super::kind::Shape;
    use super::tree::Tree;
    use health::Slot;
    let got = Answer::Got(Got { value: Tree::Num(3.0), extent: Extent::Whole, omitted: None });
    let fit = super::fit::fit(&got, &Shape::Number);
    let old = Fitted::Num(1.0);
    assert_eq!(health::slot(Drawn::Live, Some(&fit), Some(&old)), Slot::Value(Fitted::Num(3.0), None));
    let none = super::fit::fit(&Answer::Miss(Miss::Empty), &Shape::Number);
    assert!(matches!(health::slot(Drawn::Live, Some(&none), Some(&old)), Slot::NoFit(_)));
    assert_eq!(health::slot(Drawn::Stale, Some(&fit), Some(&old)), Slot::LastGood(old.clone()));
    assert_eq!(health::slot(Drawn::Failed, None, None), Slot::Dash);
    assert_eq!(health::slot(Drawn::Reading, Some(&fit), Some(&old)), Slot::Dash);
}

#[test]
fn headers_say_each_origin() {
    let p = create(
        json!({"page":"p","title":"P","sources":{"a":{"from":"file","path":"data/a.json","every":10},"b":{"from":"daemon","what":"sessions"}},"ops":[
        {"op":"put","id":"t","kind":"stats","body":{"tiles":[{"id":"x","label":"X","value":"1"}]}},
        {"op":"put","id":"r","kind":"stats","body":{"tiles":[{"id":"x","label":"X"}]},"bind":{"tiles.x.value":"a.k"}},
        {"op":"put","id":"d","kind":"stats","body":{"tiles":[{"id":"x","label":"X"}]},"bind":{"tiles.x.value":"b|count"}},
        {"op":"put","id":"two","kind":"stats","body":{"tiles":[{"id":"x","label":"X"},{"id":"y","label":"Y"}]},"bind":{"tiles.x.value":"a.k","tiles.y.value":"b|count"}},
        {"op":"put","id":"y","kind":"stats","body":{"tiles":[{"id":"x","label":"X"}]},"bind":{"tiles.x.value":"saved.f.usd"}},
        {"op":"put","id":"m","kind":"stats","body":{"tiles":[{"id":"x","label":"X","was":"3"},{"id":"y","label":"Y"},{"id":"z","label":"Z","value":"1"}]},"bind":{"tiles.x.value":"a.k","tiles.y.value":"saved.f.n"}}]}),
    );
    let h: Vec<String> = p.blocks.iter().map(|b| health::header(&p, b)).collect();
    assert_eq!(h, ["typed · r1", "a · file · 10 s", "b · daemon", "2 sources", "yours", "mixed · 1 read · 2 typed · 1 yours"]);
}
