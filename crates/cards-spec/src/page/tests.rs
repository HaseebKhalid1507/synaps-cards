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
    // Its bound beside its folder at its widest: in
    // a_marker_is_inside_its_bound_whatever_its_ids_and_folder.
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
    let old = (Fitted::Num(1.0), Some(super::eval::Omitted { n: 1, m: 2 }));
    assert_eq!(health::slot(Drawn::Live, Some(&fit), Some(&old)), Slot::Value(Fitted::Num(3.0), None));
    let none = super::fit::fit(&Answer::Miss(Miss::Empty), &Shape::Number);
    assert!(matches!(health::slot(Drawn::Live, Some(&none), Some(&old)), Slot::NoFit(_)));
    assert_eq!(health::slot(Drawn::Stale, Some(&fit), Some(&old)), Slot::LastGood(old.0.clone(), old.1));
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

// ── The other calls: read, list, delete ───────────────────────────────────

fn call(v: Value) -> Result<Call, String> {
    parse_call(&v, &Offer::ALL).map_err(|e| e.to_string())
}

#[test]
fn the_read_list_and_delete_calls() {
    use super::call::ReadWhat;
    let read = |r: Value| match call(json!({"page": "p", "read": r})) {
        Ok(Call::Read { page, what }) => {
            assert_eq!(page.as_str(), "p");
            Ok(what)
        }
        Ok(other) => panic!("{other:?}"),
        Err(e) => Err(e),
    };
    assert_eq!(read(json!(true)), Ok(ReadWhat::Outline));
    assert_eq!(read(json!("sources")), Ok(ReadWhat::Sources));
    let ids = |n: usize| Value::Array((0..n).map(|i| json!(format!("b{i}"))).collect());
    assert!(matches!(read(ids(1)), Ok(ReadWhat::Blocks(b)) if b.len() == 1));
    assert!(matches!(read(ids(BLOCKS_MAX)), Ok(ReadWhat::Blocks(b)) if b.len() == BLOCKS_MAX));
    assert_eq!(read(ids(BLOCKS_MAX + 1)), Err("read: names 1 to 24 blocks".into()));
    assert_eq!(read(json!([])), Err("read: names 1 to 24 blocks".into()));
    assert_eq!(read(json!(["a", "b", "a"])), Err("read[2]: \"a\" is listed twice".into()));
    assert!(read(json!(["A"])).unwrap_err().starts_with("read[0]"));
    let part = read(json!({"block": "log", "after": "l40"})).unwrap();
    assert_eq!(part, ReadWhat::Part { block: crate::block::BlockId::parse("log").unwrap(), after: "l40".into() });
    assert!(read(json!({"block": "log", "after": "x".repeat(24)})).is_ok());
    for bad in [
        json!({"block": "log"}),
        json!({"block": "log", "after": ""}),
        json!({"block": "log", "after": "x".repeat(25)}),
        json!({"block": "log", "after": 3}),
    ] {
        assert_eq!(read(bad), Err("read.after: required: the item or line the last part ended at (its more: says)".into()));
    }
    assert_eq!(read(json!({"block": "log", "after": "l", "n": 1})), Err("read.n: unknown key; a part takes block and after".into()));
    for bad in [json!(false), json!("outline"), json!(3), Value::Null] {
        assert_eq!(read(bad), Err("read: must be true, [block ids], \"sources\" or {block, after}".into()));
    }

    assert!(matches!(call(json!({"list": true})), Ok(Call::List { after: None })));
    assert!(matches!(call(json!({"list": {"after": "pr-150"}})), Ok(Call::List { after: Some(p) }) if p.as_str() == "pr-150"));
    assert_eq!(call(json!({"list": {"after": "pr-150", "n": 2}})).unwrap_err(), "list.n: unknown key; list takes after");
    for bad in [json!(false), json!("all"), json!({})] {
        assert!(call(json!({"list": bad})).unwrap_err().starts_with("list"), "{bad}");
    }

    let ver = "5b1e0c9a77d24f08a3c61e2d.3";
    assert!(matches!(call(json!({"page": "p", "base": ver, "delete": true})), Ok(Call::Delete { base, .. }) if base.to_string() == ver));
    assert_eq!(
        call(json!({"page": "p", "delete": true})),
        Err("base: required to delete: the base= token of the last result for this page, or read it".into())
    );
    assert_eq!(call(json!({"page": "p", "base": ver, "delete": false})), Err("delete: must be true".into()));
    assert_eq!(call(json!({"page": "p", "base": ver, "delete": 1})), Err("delete: must be true".into()));
}

#[test]
fn a_path_is_one_to_three_ids() {
    use super::call::path_ok;
    for ok in ["text", "tiles.t1.value", "series.s-1.points", "items.1a", &"a".repeat(24), "rows_shown"] {
        assert!(path_ok(ok), "{ok}");
    }
    for bad in ["", "a.b.c.d", "a..b", ".a", "a.", "Text", "a b", "-a", "_a", &"a".repeat(25), "tiles.t1.value.x"] {
        assert!(!path_ok(bad), "{bad}");
    }
    // A put's bind takes no null: there is nothing to unbind yet.
    let e =
        call(json!({"page":"p","title":"P","ops":[{"op":"put","id":"m","kind":"markdown","body":{},"bind":{"text":null}}]})).unwrap_err();
    assert_eq!(e, "ops[0].bind.text: must be a selector (got null)");
    let e = call(json!({"page":"p","base":"5b1e0c9a77d24f08a3c61e2d.1","ops":[{"op":"patch","id":"m","bind":{"text":3}}]})).unwrap_err();
    assert_eq!(e, "ops[0].bind.text: must be a selector, or null to unbind (got 3)");
}

// ── The result's envelope (§5.3, §7.1) ────────────────────────────────────

#[test]
fn the_envelope_reads_the_designs_lines() {
    use super::call::{Envelope, Note};
    let d = |s: &str| crate::digest::Digest::parse(s).unwrap();
    let ver = |s: &str| Ver::parse(s).unwrap();
    let pr = PageId::parse("pr-150").unwrap();
    let cases = [
        (
            "ok pr-150 r15 base=5b1e0c9a77d24f08a3c61e2d.15 (pages/1 #3f9a1c2e4b5d6f70)",
            Envelope::Page {
                page: pr.clone(),
                note: Note::Applied,
                ver: ver("5b1e0c9a77d24f08a3c61e2d.15"),
                catalog: 1,
                digest: d("3f9a1c2e4b5d6f70"),
            },
        ),
        (
            "ok pr-150 r14 no change base=5b1e0c9a77d24f08a3c61e2d.14 (pages/1 #3f9a1c2e4b5d6f70)",
            Envelope::Page {
                page: pr.clone(),
                note: Note::NoChange,
                ver: ver("5b1e0c9a77d24f08a3c61e2d.14"),
                catalog: 1,
                digest: d("3f9a1c2e4b5d6f70"),
            },
        ),
        (
            "ok pr-150 r15 already applied base=5b1e0c9a77d24f08a3c61e2d.15 (pages/1 #3f9a1c2e4b5d6f70)",
            Envelope::Page {
                page: pr.clone(),
                note: Note::AlreadyApplied,
                ver: ver("5b1e0c9a77d24f08a3c61e2d.15"),
                catalog: 1,
                digest: d("3f9a1c2e4b5d6f70"),
            },
        ),
        (
            "ok pr-150 deleted (pages/1 #3f9a1c2e4b5d6f70)",
            Envelope::Deleted { page: pr.clone(), catalog: 1, digest: d("3f9a1c2e4b5d6f70") },
        ),
        ("ok 3 pages (pages/1 #3f9a1c2e4b5d6f70)", Envelope::Listed { n: 3, catalog: 1, digest: d("3f9a1c2e4b5d6f70") }),
        ("ok 1 page (pages/1 #3f9a1c2e4b5d6f70)", Envelope::Listed { n: 1, catalog: 1, digest: d("3f9a1c2e4b5d6f70") }),
        ("ok 0 pages (pages/2 #3f9a1c2e4b5d6f70)", Envelope::Listed { n: 0, catalog: 2, digest: d("3f9a1c2e4b5d6f70") }),
    ];
    for (line, env) in &cases {
        assert_eq!(Envelope::parse(line).as_ref(), Some(env), "{line}");
        assert_eq!(&env.to_string(), line);
        // Only the first line is read.
        assert_eq!(Envelope::parse(&format!("{line}\nNew page. Files its sources may read: …")).as_ref(), Some(env));
    }
    for bad in [
        "ok pr-150 r14 base=5b1e0c9a77d24f08a3c61e2d.15 (pages/1 #3f9a1c2e4b5d6f70)",
        "ok 1 pages (pages/1 #3f9a1c2e4b5d6f70)",
        "ok 3 page (pages/1 #3f9a1c2e4b5d6f70)",
        "ok pr-150 r15 base=5b1e0c9a77d24f08a3c61e2d.15 (pages/1 #3f9a1c2e4b5d6f7)",
        "ok pr-150 r15 base=5b1e0c9a77d24f08a3c61e2d.15 (pages/1 #3f9a1c2e4b5d6f70",
        "ok pr-150 r15 base=5b1e0c9a77d24f08a3c61e2d.15 (pages/1 #3f9a1c2e4b5d6f70) x",
        "ok pr-150 r15 maybe base=5b1e0c9a77d24f08a3c61e2d.15 (pages/1 #3f9a1c2e4b5d6f70)",
        "ok pr-150 15 base=5b1e0c9a77d24f08a3c61e2d.15 (pages/1 #3f9a1c2e4b5d6f70)",
        "ok PR deleted (pages/1 #3f9a1c2e4b5d6f70)",
        "ok pr-150 r15 base=5b1e0c9a77d24f08a3c61e2d.15 (cards/1 #3f9a1c2e4b5d6f70)",
        "fine pr-150 deleted (pages/1 #3f9a1c2e4b5d6f70)",
        "cards_page: ops[1]: no block \"tests\" on pr-150",
    ] {
        assert_eq!(Envelope::parse(bad), None, "{bad}");
    }
    // At most 160 bytes: the longest page id's line fits; one byte more
    // is no envelope.
    let long = PageId::parse(&"p".repeat(PAGE_ID_MAX)).unwrap();
    let max = Envelope::Page {
        page: long,
        note: Note::AlreadyApplied,
        ver: Ver { inc: inc(), rev: ids::REV_MAX },
        catalog: 1,
        digest: d("3f9a1c2e4b5d6f70"),
    };
    let line = max.to_string();
    assert!(line.len() <= RESULT_MAX_BYTES, "{}", line.len());
    assert_eq!(Envelope::parse(&line), Some(max));
    let over = format!("ok {} deleted (pages/1 #3f9a1c2e4b5d6f70)", "p".repeat(RESULT_MAX_BYTES));
    assert_eq!(Envelope::parse(&over), None);
    for bad in ["ok 0 page (pages/1 #3f9a1c2e4b5d6f70)", "ok 01 pages (pages/1 #3f9a1c2e4b5d6f70)"] {
        assert_eq!(Envelope::parse(bad), None, "{bad}");
    }
}

#[test]
fn a_version_names_every_revision_a_page_reaches() {
    let last = Ver { inc: inc(), rev: ids::REV_MAX };
    assert_eq!(Ver::parse(&last.to_string()), Some(last));
    // A page at the last revision takes no change; a record past it is
    // refused.
    let mut v = create(json!({"page":"p","title":"P"})).to_value();
    v["rev"] = json!(ids::REV_MAX);
    let p = Page::parse(&v).unwrap();
    let e = change(&p, json!({"title":"Q"}), CONV, 2).unwrap_err();
    assert_eq!(e.to_string(), "base: p is at r999999999, the last a version can name: make a new page");
    assert!(!change(&p, json!({"title":"P"}), CONV, 2).unwrap().changed, "no change is still no change");
    v["rev"] = json!(ids::REV_MAX + 1);
    assert_eq!(Page::parse(&v).unwrap_err().to_string(), "rev: must be a whole number from 1 to 999999999 (got 1000000000)");
}

#[test]
fn an_envelope_binds_its_own_call() {
    use super::call::{Envelope, Note};
    let Ok(c) = parse_call(&json!({"page":"p","title":"P"}), &Offer::ALL) else { panic!() };
    let other = parse_call(&json!({"page":"p","title":"Q"}), &Offer::ALL).unwrap();
    let env = Envelope::Page {
        page: PageId::parse("p").unwrap(),
        note: Note::Applied,
        ver: Ver { inc: inc(), rev: 1 },
        catalog: CATALOG,
        digest: c.digest(),
    };
    assert!(env.binds(&c));
    assert!(!env.binds(&other));
    let later = Envelope::Listed { n: 1, catalog: CATALOG + 1, digest: c.digest() };
    assert!(!later.binds(&c));
    assert!(Envelope::Deleted { page: PageId::parse("p").unwrap(), catalog: CATALOG, digest: c.digest() }.binds(&c));
}

#[test]
fn a_remove_names_items_and_not_what_it_changes() {
    let p = "5b1e0c9a77d24f08a3c61e2d.1";
    let e = call(json!({"page":"p","base":p,"ops":[{"op":"patch","id":"l","remove":["items"]}]})).unwrap_err();
    assert_eq!(e, "ops[0].remove[0]: \"items\" isn't an item's path (list.item)");
    let e = call(json!({"page":"p","base":p,"ops":[{"op":"patch","id":"l","remove":["items.i1.label"]}]})).unwrap_err();
    assert_eq!(e, "ops[0].remove[0]: \"items.i1.label\" isn't an item's path (list.item)");
    let e =
        call(json!({"page":"p","base":p,"ops":[{"op":"patch","id":"l","remove":["items.i1"],"set":{"items.i1":{"id":"i1","label":"x"}}}]}))
            .unwrap_err();
    assert_eq!(e, "ops[0].remove: items.i1 is removed, and this patch also changes items.i1; do one");
    assert!(call(json!({"page":"p","base":p,"ops":[{"op":"patch","id":"l","remove":["items.i1"],"set":{"items.i10.label":"x"}}]})).is_ok());
}

#[test]
fn an_evaluation_counts_what_it_visits() {
    use super::eval::{Ctx, eval};
    use super::select::Selector;
    use super::tree::{Caps, decode};
    let run = |sel: &str, v: Value| {
        let t = decode(&v.to_string(), &Caps::SOURCE).unwrap().tree;
        eval(&Selector::parse(sel, "b").unwrap(), &t, &Ctx::default()).visited
    };
    assert_eq!(run("s.a.b", json!({"a": {"b": 1}})), 2, "a visit a key step");
    assert_eq!(run("s.a.1", json!({"a": [5, 6, 7]})), 2);
    assert_eq!(run("s|count", json!([1, 2, 3])), 1, "count reads the length");
    assert_eq!(run("s|sum", json!([1, 2, 3])), 4, "an aggregate reads each element");
    assert_eq!(run("s|pick:k|sum", json!([{"k": 1}, {"k": 2}])), 6);
    assert_eq!(run("s|where:k=a", json!([{"k": "a"}, {"k": "b"}, {"k": "a"}])), 4);
    assert_eq!(run("s|where:k=a|count", json!([{"k": "a"}, {"k": "b"}, {"k": "a"}])), 5);
    assert_eq!(run("s|acc", json!([1, 2, 3])), 4);
    assert_eq!(run("s|avg", json!([1, 2, 3, 4])), 5);
}

#[test]
fn the_evaluator_at_its_edges() {
    use super::eval::{Answer, Ctx, Extent, Got, Miss, Omitted, eval};
    use super::select::Selector;
    use super::tree::{Caps, Tree, decode, from_value};
    let folder = vec![CWD.to_string()];
    let run = |sel: &str, v: Value| {
        let t = decode(&v.to_string(), &Caps::SOURCE).unwrap().tree;
        eval(&Selector::parse(sel, "b").unwrap(), &t, &Ctx { folder: &folder }).answer
    };
    let got = |v: Value| Answer::Got(Got { value: from_value(&v), extent: Extent::Whole, omitted: None });
    // An index at the length is no element.
    assert_eq!(run("s.3", json!([1, 2, 3])), Answer::Miss(Miss::NoIndex(3)));
    assert_eq!(run("s.2", json!([1, 2, 3])), got(json!(3)));
    // A pair's index the decoder cut is no value; past its length, a gap.
    let long: Vec<i64> = (0..6_000).collect();
    let pairs = json!([long.clone(), [1, 2]]);
    assert_eq!(run("s|pick:5500", pairs.clone()), Answer::Miss(Miss::Exceeds { len: 6_000, read: 5_000 }));
    assert_eq!(run("s|pick:1", pairs.clone()), got(json!([1, 2])));
    assert_eq!(run("s|pick:6000", pairs), Answer::Miss(Miss::NoElementHas("6000".into())));
    // An index into a cut array: read, cut, or past its true length.
    assert_eq!(run("s.4999", json!(long.clone())), got(json!(4999)));
    assert_eq!(run("s.5999", json!(long.clone())), Answer::Miss(Miss::Exceeds { len: 6_000, read: 5_000 }));
    assert_eq!(run("s.6000", json!(long.clone())), Answer::Miss(Miss::NoIndex(6_000)));
    assert_eq!(run("s.7000", json!(long.clone())), Answer::Miss(Miss::NoIndex(7_000)));
    // A cut array inside an answer is no value, and says which.
    let inside = run("s", json!({"a": long}));
    assert_eq!(inside, Answer::Miss(Miss::Exceeds { len: 6_000, read: 5_000 }));
    assert_eq!(Miss::Exceeds { len: 6_000, read: 5_000 }.to_string(), "input exceeds limit (6,000 elements, 5,000 read)");
    assert_eq!(run("s|first", json!([[1, long]])), Answer::Miss(Miss::Exceeds { len: 6_000, read: 5_000 }));
    // where compares a member as text: numbers in their normal form,
    // booleans as true and false, the page's folder for ".".
    let rows = json!([{"n": 3, "ok": true, "cwd": CWD}, {"n": 3.0, "ok": false, "cwd": "/tmp"}, {"n": "3", "ok": "true"}, {"n": 3.5}, {"n": null}]);
    assert_eq!(run("s|where:n=3|count", rows.clone()), got(json!(3)));
    assert_eq!(run("s|where:n=3.5|count", rows.clone()), got(json!(1)));
    assert_eq!(run("s|where:ok=true|count", rows.clone()), got(json!(2)));
    assert_eq!(run("s|where:cwd=.|count", rows.clone()), got(json!(1)));
    assert_eq!(run("s|where:n=null|count", rows), got(json!(0)));
    // acc: a running total over the numbers; none at all is no value.
    assert_eq!(run("s|acc", json!([])), got(json!([])));
    assert_eq!(run("s|acc", json!(["a", null])), Answer::Miss(Miss::NoNumber));
    assert_eq!(
        run("s|acc", json!([1, "a", 2])),
        Answer::Got(Got {
            value: Tree::Arr(super::tree::Arr::whole(vec![Tree::Num(1.0), Tree::Num(1.0), Tree::Num(3.0)])),
            extent: Extent::Whole,
            omitted: Some(Omitted { n: 2, m: 3 })
        })
    );
    assert_eq!(run("s|acc", json!([1e308, 1e308])), Answer::Miss(Miss::NotFinite));
}

// ── Fitting (§3.4): what each shape draws ─────────────────────────────────

#[test]
fn fitting_draws_each_shape() {
    use super::eval::{Answer, Extent, Got, Miss, Omitted};
    use super::fit::{Cell, Fitted, More, NoFit, fit};
    use super::kind::{Elem, RowShape, Shape};
    use super::tree::{Arr, Tree, from_value};
    use crate::sanitize::Lines;
    let whole = |v: Value| Answer::Got(Got { value: from_value(&v), extent: Extent::Whole, omitted: None });
    let ok = |a: &Answer, s: &Shape| fit(a, s).map(|(f, _)| f);
    let wrong = |w: &'static str| Err(NoFit::Wrong(w));

    let t = Shape::Text { max: 5, lines: Lines::Single };
    assert_eq!(ok(&whole(json!("hello world")), &t), Ok(Fitted::Text("hell…".into())));
    assert_eq!(ok(&whole(json!(3.5)), &t), Ok(Fitted::Text("3.5".into())));
    assert_eq!(ok(&whole(json!(2.0)), &t), Ok(Fitted::Text("2".into())));
    assert_eq!(ok(&whole(json!(true)), &t), Ok(Fitted::Text("true".into())));
    assert_eq!(ok(&whole(json!(null)), &t), wrong("null"));
    assert_eq!(ok(&whole(json!([1])), &t), wrong("not text"));
    assert_eq!(ok(&whole(json!({})), &t), wrong("not text"));
    let multi = Shape::Text { max: 9, lines: Lines::Multi };
    assert_eq!(ok(&whole(json!("a\nb")), &multi), Ok(Fitted::Text("a\nb".into())));
    assert_ne!(ok(&whole(json!("a\nb")), &t), Ok(Fitted::Text("a\nb".into())), "one line where the field is one");

    let v = Shape::Value { max: 4 };
    assert_eq!(ok(&whole(json!(41.2)), &v), Ok(Fitted::Cell(Cell::Num(41.2))));
    assert_eq!(ok(&whole(json!("41.20$")), &v), Ok(Fitted::Cell(Cell::Text("41.…".into()))));
    assert_eq!(ok(&whole(json!(false)), &v), Ok(Fitted::Cell(Cell::Text("fal…".into()))));
    assert_eq!(ok(&whole(json!(null)), &v), wrong("null"));
    assert_eq!(ok(&whole(json!({"a": 1})), &v), wrong("not text"));

    assert_eq!(ok(&whole(json!(3)), &Shape::Number), Ok(Fitted::Num(3.0)));
    assert_eq!(ok(&whole(json!(null)), &Shape::Number), wrong("null"));
    assert_eq!(ok(&whole(json!("3")), &Shape::Number), wrong("not a number"));

    let map: std::collections::BTreeMap<String, String> = [("SUCCESS".to_string(), "ok".to_string())].into();
    let st = Shape::State { words: &["ok", "bad", "neutral"], neutral: "neutral", map };
    assert_eq!(ok(&whole(json!("bad")), &st), Ok(Fitted::Word("bad")));
    assert_eq!(ok(&whole(json!("SUCCESS")), &st), Ok(Fitted::Word("ok")));
    assert_eq!(ok(&whole(json!("weird")), &st), Ok(Fitted::Word("neutral")));
    assert_eq!(ok(&whole(json!(null)), &st), wrong("null"));
    assert_eq!(ok(&whole(json!(1)), &st), wrong("not a state's word"));

    let row = RowShape {
        fields: vec![("label".into(), "name".into(), 4), ("n".into(), "n".into(), 10)],
        state: Some(("s".into(), &["ok", "bad", "neutral"], "neutral", [("FAILURE".to_string(), "bad".to_string())].into())),
    };
    let start = |cap| Shape::Start { cap, row: row.clone() };
    let rows = json!([{"name": "build-all", "n": 3, "s": "FAILURE"}, {"name": true, "n": null, "s": 4}, 7, {"name": {"x": 1}, "s": "odd"}]);
    let cell = |k: &str, c: Cell| (k.to_string(), c);
    let want: Vec<std::collections::BTreeMap<String, Cell>> = vec![
        [cell("label", Cell::Text("bui…".into())), cell("n", Cell::Num(3.0)), cell("state", Cell::Text("bad".into()))].into(),
        [cell("label", Cell::Text("true".into()))].into(),
        std::collections::BTreeMap::new(),
        [cell("state", Cell::Text("neutral".into()))].into(),
    ];
    assert_eq!(ok(&whole(rows.clone()), &start(4)), Ok(Fitted::Rows { rows: want.clone(), more: More::None }));
    assert_eq!(ok(&whole(rows.clone()), &start(9)), Ok(Fitted::Rows { rows: want.clone(), more: More::None }));
    assert_eq!(ok(&whole(rows.clone()), &start(3)), Ok(Fitted::Rows { rows: want[..3].to_vec(), more: More::Known(1) }));
    assert_eq!(ok(&whole(json!("x")), &start(3)), wrong("not a list"));
    // A cut array: its start, with the true count after; never fewer rows
    // than the whole would show.
    let items = || (0..3).map(|i| from_value(&json!({"n": i}))).collect::<Vec<_>>();
    let cut = |len| Answer::Got(Got { value: Tree::Arr(Arr::whole(items())), extent: Extent::Cut { len }, omitted: None });
    assert!(matches!(ok(&cut(10), &start(3)), Ok(Fitted::Rows { ref rows, more: More::Known(7) }) if rows.len() == 3));
    assert!(matches!(ok(&cut(10), &start(2)), Ok(Fitted::Rows { ref rows, more: More::Known(8) }) if rows.len() == 2));
    assert_eq!(ok(&cut(10), &start(4)), Err(NoFit::Miss(Miss::Exceeds { len: 10, read: 3 })));
    let prefix = Answer::Got(Got { value: Tree::Arr(Arr::whole(items())), extent: Extent::Prefix { len: 10, read: 5 }, omitted: None });
    assert!(matches!(ok(&prefix, &start(2)), Ok(Fitted::Rows { ref rows, more: More::Unknown }) if rows.len() == 2));
    assert!(matches!(ok(&prefix, &start(9)), Ok(Fitted::Rows { ref rows, more: More::Unknown }) if rows.len() == 3));

    let end = |elem| Shape::End { cap: 3, elem };
    assert_eq!(
        ok(&whole(json!([9, 1, "x", null, 4.5])), &end(Elem::Number)),
        Ok(Fitted::Numbers { xs: vec![None, None, Some(4.5)], earlier: 2 })
    );
    assert_eq!(ok(&whole(json!([2])), &end(Elem::Number)), Ok(Fitted::Numbers { xs: vec![Some(2.0)], earlier: 0 }));
    assert_eq!(
        ok(&whole(json!(["abc", 5, null])), &end(Elem::Label { max: 2 })),
        Ok(Fitted::Texts { xs: vec!["a…".into(), "5".into(), String::new()], earlier: 0 })
    );
    assert_eq!(
        ok(&whole(json!(["line", {"a": [1, true]}, 2])), &end(Elem::Line { max: 10 })),
        Ok(Fitted::Texts { xs: vec!["line".into(), "{\"a\":[1,t…".into(), "2".into()], earlier: 0 })
    );
    assert_eq!(ok(&whole(json!({})), &end(Elem::Number)), wrong("not a list"));
    assert_eq!(ok(&cut(10), &end(Elem::Number)), Err(NoFit::Miss(Miss::Exceeds { len: 10, read: 3 })));
    assert_eq!(ok(&prefix, &end(Elem::Number)), Err(NoFit::Miss(Miss::Exceeds { len: 10, read: 5 })));

    // n of m travels; a miss is the slot's reason.
    let om = Answer::Got(Got { value: Tree::Num(3.5), extent: Extent::Whole, omitted: Some(Omitted { n: 2, m: 5 }) });
    assert_eq!(fit(&om, &Shape::Number), Ok((Fitted::Num(3.5), Some(Omitted { n: 2, m: 5 }))));
    assert_eq!(fit(&Answer::Miss(Miss::Empty), &Shape::Number), Err(NoFit::Miss(Miss::Empty)));
    assert_eq!(NoFit::Miss(Miss::Empty).to_string(), Miss::Empty.to_string());
    assert_eq!(NoFit::Wrong("not a list").to_string(), "not a list");
}

#[test]
fn a_fitted_value_is_charged_its_strings_and_elements() {
    use super::fit::{Cell, Fitted, More};
    assert_eq!(Fitted::Text("abc".into()).charge(), NODE_CHARGE + 3);
    assert_eq!(Fitted::Num(1.0).charge(), NODE_CHARGE);
    assert_eq!(Fitted::Word("ok").charge(), NODE_CHARGE);
    assert_eq!(Fitted::Cell(Cell::Text("ab".into())).charge(), NODE_CHARGE + 2);
    assert_eq!(Fitted::Cell(Cell::Num(2.0)).charge(), NODE_CHARGE);
    assert_eq!(Fitted::Numbers { xs: vec![None, Some(1.0), Some(2.0)], earlier: 9 }.charge(), NODE_CHARGE + 3 * FIT_ELEMENT_CHARGE);
    assert_eq!(Fitted::Texts { xs: vec!["ab".into(), "c".into()], earlier: 9 }.charge(), NODE_CHARGE + 3 + 2 * FIT_ELEMENT_CHARGE);
    let row: std::collections::BTreeMap<String, Cell> =
        [("label".to_string(), Cell::Text("xy".into())), ("n".to_string(), Cell::Num(1.0))].into();
    let rows = Fitted::Rows { rows: vec![row.clone(), row], more: More::None };
    // Each row: an element, and each cell its field's name, its text and an element.
    let one = FIT_ELEMENT_CHARGE + (5 + 2 + FIT_ELEMENT_CHARGE) + (1 + FIT_ELEMENT_CHARGE);
    assert_eq!(rows.charge(), NODE_CHARGE + 2 * one);
}

#[test]
fn each_bindable_path_has_its_shape() {
    use super::kind::{Elem, Shape};
    use crate::sanitize::Lines;
    let p = create(json!({"page":"p","title":"P","ops":[
        {"op":"put","id":"m","kind":"markdown","body":{"text":"x"}},
        {"op":"put","id":"s","kind":"stats","body":{"tiles":[{"id":"t","label":"T","value":"1"}]}},
        {"op":"put","id":"u","kind":"status","body":{"text":"x"}},
        {"op":"put","id":"c","kind":"chart","body":{"plot":"line","series":[{"id":"a","label":"A","points":[1]}],"marks":[{"id":"k","y":1,"label":"K"}]}},
        {"op":"put","id":"g","kind":"log","body":{"lines":["x"]}}]}));
    let shape = |b: usize, path: &str| p.blocks[b].body.shape(path);
    assert_eq!(shape(0, "text"), Some(Shape::Markdown { bytes: 64 * 1024 }));
    assert_eq!(shape(1, "tiles.t.value"), Some(Shape::Value { max: 24 }));
    assert_eq!(shape(1, "tiles.t.was"), Some(Shape::Value { max: 24 }));
    assert!(matches!(shape(1, "tiles.t.state"), Some(Shape::State { neutral: "neutral", .. })));
    assert_eq!(shape(1, "tiles.t.series"), Some(Shape::End { cap: 32, elem: Elem::Number }));
    assert_eq!(shape(1, "tiles.t.label"), None);
    assert_eq!(shape(1, "tiles.zz.value"), None);
    assert_eq!(shape(2, "text"), Some(Shape::Text { max: 80, lines: Lines::Single }));
    assert_eq!(shape(2, "detail"), Some(Shape::Text { max: 120, lines: Lines::Single }));
    assert_eq!(shape(2, "progress.n"), Some(Shape::Number));
    assert_eq!(shape(2, "progress.of"), Some(Shape::Number));
    assert!(matches!(shape(2, "state"), Some(Shape::State { neutral: "working", .. })));
    assert_eq!(shape(3, "x"), Some(Shape::End { cap: 240, elem: Elem::Label { max: 16 } }));
    assert_eq!(shape(3, "series.a.points"), Some(Shape::End { cap: 240, elem: Elem::Number }));
    assert_eq!(shape(3, "series.b.points"), None);
    assert_eq!(shape(3, "marks.k.y"), Some(Shape::Number));
    assert_eq!(shape(3, "marks.q.y"), None);
    assert_eq!(shape(4, "lines"), Some(Shape::End { cap: 500, elem: Elem::Line { max: 240 } }));
    assert_eq!(shape(4, "rows"), None);
}

#[test]
fn a_rolling_list_keeps_its_newest() {
    let pts: Vec<u32> = (0..239).collect();
    let series: Vec<u32> = (0..31).collect();
    let p = create(json!({"page":"p","title":"P","ops":[
        {"op":"put","id":"c","kind":"chart","body":{"plot":"line","series":[{"id":"a","label":"A","points":pts}]}},
        {"op":"put","id":"s","kind":"stats","body":{"tiles":[{"id":"t","label":"T","value":"1","series":series}]}}]}));
    let q = change(
        &p,
        json!({"ops":[
        {"op":"patch","id":"c","append":{"series.a.points":[1000, 1001, 1002]}},
        {"op":"patch","id":"s","append":{"tiles.t.series":[2000, 2001]}}]}),
        CONV,
        2,
    )
    .unwrap()
    .page;
    let v = q.to_value();
    let points = v["blocks"][0]["body"]["series"][0]["points"].as_array().unwrap().clone();
    assert_eq!((points.len(), points[0].clone(), points[239].clone()), (240, json!(2), json!(1002)));
    let s = v["blocks"][1]["body"]["tiles"][0]["series"].as_array().unwrap().clone();
    assert_eq!((s.len(), s[0].clone(), s[31].clone()), (32, json!(1), json!(2001)));
    // A list that doesn't roll is refused past its cap.
    let items: Vec<Value> = (0..100).map(|i| json!({"id": format!("i{i}"), "label": "I"})).collect();
    let l = create(json!({"page":"p","title":"P","ops":[{"op":"put","id":"l","kind":"list","body":{"items":items}}]}));
    let e = change(&l, json!({"ops":[{"op":"patch","id":"l","append":{"items":[{"id":"x","label":"X"}]}}]}), CONV, 2).unwrap_err();
    assert!(e.to_string().starts_with("ops[0].body.items: at most 100 items (got 101)"), "{e}");
}

#[test]
fn every_kind_takes_its_fullest_body() {
    let fields: Vec<Value> = (0..5)
        .map(|i| json!({"id": format!("f{i}"), "label": "L".repeat(40), "type": "choice", "options": (0..6).map(|o| format!("{o}{}", "o".repeat(50))).collect::<Vec<_>>()}))
        .collect();
    let p = create(json!({"page":"p","title":"P","ops":[
        {"op":"put","id":"chat","kind":"chat","body":{"session":"self"}},
        {"op":"put","id":"f","kind":"form","body":{"fields":fields,"submit":{"label":"Send","tell":"t".repeat(500)}}},
        {"op":"put","id":"pl","kind":"plan","body":{"steps":[{"id":"a","label":"Port","state":"done"},{"id":"b","label":"Test"}]}}]}));
    assert!(p.blocks[1].body.bytes() > 2_048, "a form over 2 KiB is taken: {}", p.blocks[1].body.bytes());
    assert_eq!(p.blocks[2].kind, super::kind::Kind::Plan);
    let back = Page::parse(&p.to_value()).unwrap();
    assert_eq!(back, p);
}

#[test]
fn caps_hold_at_their_bounds() {
    use super::kind::{Body, Bound, Kind};
    let none = std::collections::BTreeMap::new();
    let parse = |kind: Kind, v: Value| Body::parse(kind, &v, "body", Bound { map: &none, at: "op" }).map_err(|e| e.to_string());
    // A body at its cap is taken; a byte more is not. A markdown's body is
    // its text and 11 bytes, so the text's own cap is never what refuses.
    assert!(parse(Kind::Markdown, json!({"text": "x".repeat(16_373)})).is_ok());
    assert_eq!(
        parse(Kind::Markdown, json!({"text": "x".repeat(16_374)})).unwrap_err(),
        "body: over 16384 bytes for a markdown (got 16385, normalized); shorten it or split it over blocks"
    );
    assert_eq!(
        parse(Kind::Markdown, json!({"text": "x".repeat(16_384)})).unwrap_err(),
        "body: over 16384 bytes for a markdown (got 16395, normalized); shorten it or split it over blocks"
    );
    assert_eq!(
        parse(Kind::Markdown, json!({"text": "x".repeat(16_385)})).unwrap_err(),
        "body.text: at most 16384 bytes (got 16385); split it over blocks"
    );
    // Keys and state words.
    let list = |extra: Value| {
        let mut b = json!({"items": [{"id": "a", "label": "A"}]});
        b.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        parse(Kind::List, b)
    };
    assert!(list(json!({"keys": {"label": "Name_1-x"}})).is_ok());
    assert_eq!(list(json!({"keys": {"label": "a key"}})).unwrap_err(), "body.keys.label: \"a key\" isn't a key ([A-Za-z0-9_-]{1,40})");
    assert_eq!(list(json!({"keys": {"label": 3}})).unwrap_err(), "body.keys.label: must be a key");
    assert!(list(json!({"states": {"w".repeat(40): "ok"}})).is_ok());
    assert_eq!(
        list(json!({"states": {"w".repeat(41): "ok"}})).unwrap_err(),
        format!("body.states[\"{}…\"]: a word is 1 to 40 characters (got 41)", "w".repeat(24))
    );
    assert_eq!(list(json!({"states": {"": "ok"}})).unwrap_err(), "body.states[\"\"]: a word is 1 to 40 characters (got 0)");
    assert!(list(json!({"states": (0..12).map(|i| (format!("w{i}"), json!("ok"))).collect::<serde_json::Map<_, _>>()})).is_ok());
}

#[test]
fn forms_progress_columns_and_refreshes_at_their_edges() {
    use super::kind::{Body, Bound, Kind, placeholders};
    use super::select::Selector;
    let none = std::collections::BTreeMap::new();
    let parse = |kind: Kind, v: Value| Body::parse(kind, &v, "body", Bound { map: &none, at: "op" }).map_err(|e| e.to_string());
    let form = |field: Value| parse(Kind::Form, json!({"fields": [field], "submit": {"save": true}}));
    let value = |b: Result<Body, String>| serde_json::to_value(b.unwrap()).unwrap()["fields"][0].get("value").cloned();

    // Numbers: min and max, and a value between them, given as a number or as text.
    let num = |extra: Value| {
        let mut f = json!({"id": "n", "label": "N", "type": "number"});
        f.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        form(f)
    };
    assert_eq!(num(json!({"min": 3, "max": 2})).unwrap_err(), "body.fields[0].min: is more than max");
    assert!(num(json!({"min": 2, "max": 2, "value": 2})).is_ok());
    assert_eq!(value(num(json!({"min": 1, "max": 9, "value": "4.50"}))), Some(json!("4.5")));
    assert_eq!(value(num(json!({"value": 7}))), Some(json!("7")));
    assert_eq!(num(json!({"min": 1, "max": 9, "value": 0})).unwrap_err(), "body.fields[0].value: is outside its min and max");
    assert_eq!(num(json!({"min": 1, "max": 9, "value": 10})).unwrap_err(), "body.fields[0].value: is outside its min and max");
    assert!(num(json!({"min": 1, "max": 9, "value": 1})).is_ok() && num(json!({"min": 1, "max": 9, "value": 9})).is_ok());
    assert_eq!(num(json!({"value": "abc"})).unwrap_err(), "body.fields[0].value: must be a number (got \"abc\")");
    assert_eq!(num(json!({"value": true})).unwrap_err(), "body.fields[0].value: must be a number (got true)");
    // Checks, choices, long text.
    assert_eq!(value(form(json!({"id": "c", "label": "C", "type": "check", "value": true}))), Some(json!(true)));
    assert_eq!(
        form(json!({"id": "c", "label": "C", "type": "check", "value": "yes"})).unwrap_err(),
        "body.fields[0].value: a check's value is true or false"
    );
    let choice = |v: Value| form(json!({"id": "c", "label": "C", "type": "choice", "options": ["a", "b"], "value": v}));
    assert_eq!(value(choice(json!("b"))), Some(json!("b")));
    assert_eq!(choice(json!("z")).unwrap_err(), "body.fields[0].value: \"z\" isn't one of its options");
    assert_eq!(value(form(json!({"id": "l", "label": "L", "type": "long", "value": "a\nb"}))), Some(json!("a\nb")));
    assert_eq!(value(form(json!({"id": "l", "label": "L", "type": "long", "value": ""}))), None);
    // A submit: save is only true; a tell names fields that are there.
    assert_eq!(
        parse(Kind::Form, json!({"fields": [{"id": "f", "label": "F", "type": "text"}], "submit": {"save": 1}})).unwrap_err(),
        "body.submit.save: must be true"
    );
    assert_eq!(
        parse(Kind::Form, json!({"fields": [{"id": "f", "label": "F", "type": "text"}], "submit": {"label": "Go", "tell": "{f} and {g}"}}))
            .unwrap_err(),
        "body.submit.tell: {g} names no field (fields: f)"
    );
    assert!(
        parse(
            Kind::Form,
            json!({"fields": [{"id": "f", "label": "F", "type": "text"}], "submit": {"label": "Go", "tell": "{f} {F} {1} {} {a-b}"}})
        )
        .is_ok()
    );
    assert_eq!(placeholders("{a} {A} {1a} {a-b} {} {a_1} {b9"), ["a", "a_1"]);

    // Progress: n and of together, typed or bound, n at most of.
    assert_eq!(
        parse(Kind::Status, json!({"text": "x", "progress": {"n": 8, "of": 7}})).unwrap_err(),
        "body.progress.n: 8 is more than of (7)"
    );
    assert!(parse(Kind::Status, json!({"text": "x", "progress": {"n": 7, "of": 7}})).is_ok());
    let bind_n: std::collections::BTreeMap<String, Selector> =
        [("progress.n".to_string(), Selector::parse("a|count", "b").unwrap())].into();
    let bound = Body::parse(Kind::Status, &json!({"text": "x"}), "body", Bound { map: &bind_n, at: "op" }).map_err(|e| e.to_string());
    assert_eq!(bound.unwrap_err(), "body.progress.of: required while progress.n is bound; type it or bind it");
    let both: std::collections::BTreeMap<String, Selector> = [
        ("progress.n".to_string(), Selector::parse("a|count", "b").unwrap()),
        ("progress.of".to_string(), Selector::parse("a|count", "b").unwrap()),
    ]
    .into();
    assert!(Body::parse(Kind::Status, &json!({"text": "x"}), "body", Bound { map: &both, at: "op" }).is_ok());

    // A column whose key is its id leaves the key out.
    let t =
        parse(Kind::Table, json!({"columns": [{"id": "a", "label": "A", "key": "a"}, {"id": "b", "label": "B", "key": "bee"}]})).unwrap();
    let v = serde_json::to_value(&t).unwrap();
    assert!(v["columns"][0].get("key").is_none());
    assert_eq!(v["columns"][1]["key"], "bee");

    // A refresh names sources, each once.
    let refresh = |r: Value| parse(Kind::Actions, json!({"buttons": [{"id": "r", "label": "R", "do": {"refresh": r}}]}));
    assert!(refresh(json!(["a", "b"])).is_ok());
    assert_eq!(refresh(json!(["a", "a"])).unwrap_err(), "body.buttons[0].do.refresh[1]: \"a\" is listed twice");
    assert!(refresh(json!(["Not A Name"])).unwrap_err().starts_with("body.buttons[0].do.refresh[0]: "));
}

#[test]
fn a_form_that_tells_needs_a_chat() {
    let form = json!({"op":"put","id":"f","kind":"form","body":{"fields":[{"id":"n","label":"N","type":"text"}],"submit":{"label":"Go","tell":"Go {n}."}}});
    let e = parse_call(&json!({"page":"p","title":"P","ops":[form]}), &Offer::ALL).map(|c| match c {
        Call::Change(ch) => {
            Page::create(ch.page.clone(), inc(), owner(), &ch, Call::Change(ch.clone()).digest(), &actor(CONV, 1)).map(|_| ())
        }
        _ => Ok(()),
    });
    assert_eq!(e.unwrap().unwrap_err().to_string(), "ops[0]: add a chat block: a button tells the page's chat");
    let saves = json!({"op":"put","id":"f","kind":"form","body":{"fields":[{"id":"n","label":"N","type":"text"}],"submit":{"save":true}}});
    create(json!({"page":"p","title":"P","ops":[saves]}));
}

#[test]
fn a_patch_sets_and_clears_title_and_span() {
    let p = create(json!({"page":"p","title":"P","ops":[
        {"op":"put","id":"a","kind":"markdown","title":"Old","span":6,"body":{"text":"x"}},
        {"op":"put","id":"chat","kind":"chat","body":{"session":"self"}}]}));
    let q = change(&p, json!({"ops":[{"op":"patch","id":"a","title":"New","span":12}]}), CONV, 2).unwrap().page;
    assert_eq!((q.blocks[0].title.as_deref(), q.blocks[0].span, q.blocks[0].rev), (Some("New"), Some(12), 2));
    let r = change(&q, json!({"ops":[{"op":"patch","id":"a","title":""}]}), CONV, 3).unwrap().page;
    assert_eq!((r.blocks[0].title.as_deref(), r.blocks[0].span), (None, Some(12)));
    let e = change(&p, json!({"ops":[{"op":"patch","id":"chat","span":6}]}), CONV, 2).unwrap_err();
    assert_eq!(e.to_string(), "ops[0].span: a chat docks beside the grid; leave span out");
    // Its folder's texts: the owner's two spellings and the chat's, once each.
    assert_eq!(p.folder_texts(), vec![CWD.to_string(), "~/Projects/synaps-desk".to_string()]);
    let mut other = Actor { cwd_given: "/srv/desk".into(), ..actor("another-conv", 4) };
    other.random = [3; 8];
    let Ok(Call::Change(ch)) = parse_call(
        &json!({"page":"p","base":p.ver().to_string(),"ops":[{"op":"put","id":"chat","kind":"chat","body":{"session":"self"}}]}),
        &Offer::ALL,
    ) else {
        panic!()
    };
    let s = p.apply(&ch, Call::Change(ch.clone()).digest(), &other).unwrap().page;
    assert_eq!(s.folder_texts(), vec![CWD.to_string(), "/srv/desk".to_string(), "~/Projects/synaps-desk".to_string()]);
}

#[test]
fn a_lost_source_is_named_where_the_call_lost_it() {
    let p = create(json!({"page":"p","title":"P","sources":{"a":{"from":"file","path":"data/a.json"}},"ops":[
        {"op":"put","id":"s","kind":"stats","body":{"tiles":[{"id":"t","label":"T"}]},"bind":{"tiles.t.value":"a.k"}}]}));
    // The call took the source and left the block: the source is named.
    let e = change(&p, json!({"sources":{"a":null}}), CONV, 2).unwrap_err();
    assert!(e.to_string().starts_with("sources.a: s.tiles.t.value is bound to a"), "{e}");
    // An op on the block checks its binds itself, and names them.
    let e = change(&p, json!({"sources":{"a":null},"ops":[{"op":"patch","id":"s","title":"S"}]}), CONV, 2).unwrap_err();
    assert_eq!(e.to_string(), "ops[0].bind[\"tiles.t.value\"]: no source \"a\" (sources: none)");
    // Another op in the call (here, the chat's removal) takes no blame.
    let c = change(&p, json!({"ops":[{"op":"put","id":"chat","kind":"chat","body":{"session":"self"}}]}), CONV, 2).unwrap().page;
    let e = change(&c, json!({"sources":{"a":null},"ops":[{"op":"remove","id":"chat"}]}), CONV, 3).unwrap_err();
    assert!(e.to_string().starts_with("sources.a: s.tiles.t.value is bound to a"), "{e}");
}

#[test]
fn a_patch_counts_its_binds_and_finds_its_items() {
    let tiles: Vec<Value> = (0..3).map(|i| json!({"id": format!("t{i}"), "label": "T"})).collect();
    let mut bind = serde_json::Map::new();
    for (i, f) in [(0, "value"), (0, "was"), (0, "state"), (0, "series"), (1, "value"), (1, "was"), (1, "state")] {
        bind.insert(format!("tiles.t{i}.{f}"), json!("a.k"));
    }
    bind.insert("tiles.t2.value".into(), json!("a.k"));
    let p = create(json!({"page":"p","title":"P","sources":{"a":{"from":"file","path":"data/a.json"}},"ops":[
        {"op":"put","id":"s","kind":"stats","body":{"tiles":tiles},"bind":bind},
        {"op":"put","id":"l","kind":"list","body":{"items":[{"id":"i1","label":"I"}]}}]}));
    assert_eq!(p.blocks[0].bind.len(), 8);
    let e = change(&p, json!({"ops":[{"op":"patch","id":"s","bind":{"tiles.t1.series":"a.k"}}]}), CONV, 2).unwrap_err();
    assert_eq!(e.to_string(), "ops[0].bind: at most 8 paths a block (it would have 9)");
    assert!(change(&p, json!({"ops":[{"op":"patch","id":"s","bind":{"tiles.t1.series":"a.k","tiles.t0.was":null}}]}), CONV, 2).is_ok());
    let e = change(&p, json!({"ops":[{"op":"patch","id":"l","remove":["items.zz"]}]}), CONV, 2).unwrap_err();
    assert_eq!(e.to_string(), "ops[0].remove[0]: no item \"zz\" in items");
    let e = change(&p, json!({"ops":[{"op":"patch","id":"l","remove":["rows.i1"]}]}), CONV, 2).unwrap_err();
    assert_eq!(e.to_string(), "ops[0].remove[0]: a list has no list of items called rows");
}

#[test]
fn records_refuse_what_they_never_hold() {
    let p = create(json!({"page":"p","title":"P","ops":[{"op":"put","id":"chat","kind":"chat","body":{"session":"self"}}]}));
    let v = p.to_value();
    let edit = |f: &dyn Fn(&mut Value)| {
        let mut w = v.clone();
        f(&mut w);
        Page::parse(&w).map(|_| ()).map_err(|e| e.to_string())
    };
    // Folders: 1 to 4,096 bytes, no NUL; the canonical one absolute.
    let ident = |cwd: Value| {
        let mut i = serde_json::to_value(Ident {
            id: p.id.clone(),
            inc: p.inc,
            created_ms: 1,
            owner: p.owner.clone(),
            created: Created::Lost,
            recovered: false,
        })
        .unwrap();
        i["owner"]["cwd"] = cwd;
        Ident::parse(&i).map(|_| ()).map_err(|e| e.to_string())
    };
    assert!(ident(json!(format!("/{}", "d".repeat(4095)))).is_ok());
    assert_eq!(ident(json!(format!("/{}", "d".repeat(4096)))).unwrap_err(), "owner.cwd: must be an absolute folder of 1 to 4096 bytes");
    assert_eq!(ident(json!("")).unwrap_err(), "owner.cwd: must be an absolute folder of 1 to 4096 bytes");
    assert_eq!(ident(json!("/a\u{0}b")).unwrap_err(), "owner.cwd: must be an absolute folder of 1 to 4096 bytes");
    assert_eq!(ident(json!("rel")).unwrap_err(), "owner.cwd: must be an absolute folder of 1 to 4096 bytes");
    // The writer: a conversation, or the user.
    assert!(edit(&|w| w["writer"] = json!({"user": true, "at_ms": 3})).is_ok());
    assert_eq!(edit(&|w| w["writer"] = json!({"user": false, "at_ms": 3})).unwrap_err(), "writer: names a conv, or user:true");
    assert_eq!(edit(&|w| w["writer"] = json!({"conv": CONV, "user": true, "at_ms": 3})).unwrap_err(), "writer: names a conv, or user:true");
    // Sources by name; blocks at most 24; a binding's was at most 16.
    assert_eq!(
        edit(&|w| w["sources"] = json!({"saved": {"from": "file", "path": "a.json", "read": "json", "every": 5, "by": CONV}})).unwrap_err(),
        "sources.saved: a source's name must match ^[a-z][a-z0-9_]{0,15}$, and isn't saved"
    );
    assert!(edit(&|w| w["sources"] = json!({"Bad": {"from": "file", "path": "a.json", "read": "json", "every": 5, "by": CONV}})).is_err());
    assert!(edit(&|w| w["sources"] = json!({"ok": {"from": "file", "path": "a.json", "read": "json", "every": 5, "by": CONV}})).is_ok());
    let block = |i: usize| json!({"id": format!("b{i}"), "kind": "markdown", "span": 6, "rev": 1, "by": CONV, "body": {"text": "x"}});
    let chat = v["blocks"][0].clone();
    assert!(edit(&|w| w["blocks"] = Value::Array((0..23).map(block).chain([chat.clone()]).collect())).is_ok());
    assert_eq!(
        edit(&|w| w["blocks"] = Value::Array((0..24).map(block).chain([chat.clone()]).collect())).unwrap_err(),
        "blocks: at most 24 (got 25)"
    );
    let was = |n: usize| Value::Array((0..n).map(|i| json!(format!("c{i}"))).collect());
    assert!(edit(&|w| w["chat"]["was"] = was(16)).is_ok());
    assert_eq!(edit(&|w| w["chat"]["was"] = was(17)).unwrap_err(), "chat.was: must be a list of at most 16 conversations");
    // A lost create receipt is exactly {"lost":true}; a delete's receipt reads.
    let gone = Gone {
        id: p.id.clone(),
        inc: p.inc,
        by: By::User,
        state: GoneState::Deleting,
        at_ms: 1,
        cwd: CWD.into(),
        created: Created::Lost,
        receipts: vec![super::model::Receipt { did: super::model::Did::Delete, ..receipt(2) }],
        content: Some(GoneContent { hold: false, until_ms: 2, rev: 1, title: "P".into() }),
    };
    let g = serde_json::to_value(&gone).unwrap();
    assert_eq!(g["receipts"][0]["did"], "delete");
    assert_eq!(g["by"], "user");
    assert_eq!(Gone::parse(&g).unwrap(), gone);
    let mut odd = g.clone();
    odd["created"] = json!({"lost": true, "conv": CONV});
    assert_eq!(Gone::parse(&odd).unwrap_err().to_string(), "created.lost: unknown key; a create receipt is digest, conv and at_ms");
}

#[test]
fn names_keys_and_indexes_at_their_edges() {
    use super::select::{Selector, index, key, source_name};
    for ok in ["a", "a_1", "z9", "abcdefghijklmnop"] {
        assert!(source_name(ok), "{ok}");
    }
    for bad in ["", "A", "1a", "_a", "a-b", "aB", "a.b", "abcdefghijklmnopq", "é"] {
        assert!(!source_name(bad), "{bad}");
    }
    assert!(key("A-z_0") && key(&"k".repeat(40)));
    assert!(!key("") && !key(&"k".repeat(41)) && !key("a.b") && !key("a b"));
    assert_eq!([index("0"), index("7"), index("10"), index("123")], [Some(0), Some(7), Some(10), Some(123)]);
    for bad in ["", "01", "00", "1a", "a1", "-1", "+1", " 1"] {
        assert_eq!(index(bad), None, "{bad}");
    }
    // saved is a head of its own: saved.<form>.<field>, and nothing else.
    let s = Selector::parse("saved.f.x", "b").unwrap();
    assert_eq!((s.source.as_str(), s.saved()), ("saved", Some(("f", "x"))));
    assert_eq!(Selector::parse("saved.f", "b").unwrap().saved(), None);
    assert_eq!(Selector::parse("saved.f.x.y", "b").unwrap().saved(), None);
    assert_eq!(Selector::parse("ci.f.x", "b").unwrap().saved(), None);
    assert_eq!(Selector::parse("ci", "b").unwrap().saved(), None);
    for bad in ["Saved.f.x", "1ci.a", "ci-x.a", "abcdefghijklmnopq.a"] {
        let e = Selector::parse(bad, "b").unwrap_err().to_string();
        assert!(e.ends_with("must start with a source's name (^[a-z][a-z0-9_]{0,15}$, or saved)"), "{bad}: {e}");
    }
}

#[test]
fn a_file_is_fresh_for_at_most_a_week() {
    use super::source::{FROMS, Source};
    let src = |fresh: Value| {
        Source::parse("a", &json!({"from": "file", "path": "data/a.json", "fresh": fresh}), "sources.a", &FROMS).map_err(|e| e.to_string())
    };
    assert!(src(json!(1)).is_ok());
    assert!(src(json!(604_800)).is_ok());
    assert_eq!(src(json!(604_801)).unwrap_err(), "sources.a.fresh: must be a whole number from 1 to 604800 (got 604801)");
    assert!(src(json!(0)).is_err());
}

#[test]
fn sources_at_their_edges() {
    use super::source::{FROMS, PathKind, Source};
    let src = |v: Value| Source::parse("a", &v, "sources.a", &FROMS).map_err(|e| e.to_string());
    // A file's path kind decides its root and whether it asks.
    let kind = |p: &str| src(json!({"from": "file", "path": p})).unwrap().path_kind();
    assert_eq!(kind("data/a.json"), Some(PathKind::Data));
    assert_eq!(kind("a.json"), Some(PathKind::Folder));
    assert_eq!(kind("out/data/a.json"), Some(PathKind::Folder));
    assert_eq!(kind("/var/a.json"), Some(PathKind::Outside));
    assert_eq!(kind("~/a.json"), Some(PathKind::Outside));
    assert_eq!(src(json!({"from": "daemon", "what": "sessions"})).unwrap().path_kind(), None);
    let p = format!("data/{}", "p".repeat(507));
    assert!(src(json!({"from": "file", "path": p})).is_ok());
    assert_eq!(src(json!({"from": "file", "path": format!("{p}p")})).unwrap_err(), "sources.a.path: at most 512 bytes (got 513)");
    // A daemon's session and workers read the page's own chat.
    for what in ["session", "workers"] {
        assert_eq!(src(json!({"from": "daemon", "what": what})).unwrap_err(), "sources.a.session: required: \"self\", the page's chat");
        assert!(src(json!({"from": "daemon", "what": what, "session": "self"})).is_ok());
    }
    // every: from the floor to a day.
    assert!(src(json!({"from": "file", "path": "a.json", "every": 86_400})).is_ok());
    assert_eq!(
        src(json!({"from": "file", "path": "a.json", "every": 86_401})).unwrap_err(),
        "sources.a.every: must be whole seconds from 2 to 86400 (got 86401)"
    );
    // Telemetry: its methods, never its config; params by name and kind.
    let tel = |m: &str, params: Value| src(json!({"from": "telemetry", "method": m, "params": params}));
    for m in ["config.get", "telemetry.config", "telemetry.config.set"] {
        assert_eq!(
            tel(m, json!({})).unwrap_err(),
            "sources.a.method: telemetry's config is never a source; read a telemetry.* method",
            "{m}"
        );
    }
    assert!(
        tel("telemetry.nope", json!({})).unwrap_err().starts_with("sources.a.method: \"telemetry.nope\" is not a method a page reads (")
    );
    let eight: serde_json::Map<String, Value> = (0..8).map(|i| (format!("p{}", "x".repeat(i)), json!(true))).collect();
    let ok = tel("telemetry.summary", Value::Object(eight.clone())).unwrap();
    assert_eq!(serde_json::to_value(&ok).unwrap()["params"]["p"], json!(true));
    let mut nine = eight;
    nine.insert("q".into(), json!(1));
    assert_eq!(tel("telemetry.summary", Value::Object(nine)).unwrap_err(), "sources.a.params: at most 8 params (got 9)");
    assert!(tel("telemetry.summary", json!({"a_b": 1, &"k".repeat(16): "x"})).is_ok());
    for bad in ["", "A", "a-b", "a1", &"k".repeat(17)] {
        assert_eq!(
            tel("telemetry.summary", json!({bad: 1})).unwrap_err(),
            format!("{}: a param's name is [a-z_]{{1,16}}", super::key_at("sources.a.params", bad)),
            "{bad}"
        );
    }
    assert!(tel("telemetry.summary", json!({"k": "v".repeat(64)})).is_ok());
    assert_eq!(tel("telemetry.summary", json!({"k": "v".repeat(65)})).unwrap_err(), "sources.a.params.k: 1 to 64 characters (got 65)");
    assert_eq!(tel("telemetry.summary", json!({"k": ""})).unwrap_err(), "sources.a.params.k: 1 to 64 characters (got 0)");
    assert!(tel("telemetry.summary", json!({"k": 1.5})).is_err() && tel("telemetry.summary", json!({"k": null})).is_err());
    // from and to: milliseconds, or a span back from now.
    for ok in [json!(1_700_000_000_000u64), json!("-7d"), json!("-12h"), json!("-1d")] {
        assert!(tel("telemetry.spend", json!({"from": ok.clone(), "to": ok.clone()})).is_ok(), "{ok}");
    }
    for bad in ["7d", "-d", "-7x", "-07d", "-7", "yesterday", "-7dd"] {
        assert_eq!(
            tel("telemetry.spend", json!({"from": bad})).unwrap_err(),
            format!("sources.a.params.from: \"{bad}\" isn't a time: milliseconds, or -<N>d or -<N>h back from now"),
        );
    }
    assert!(tel("telemetry.spend", json!({"since": "7d"})).is_ok(), "only from and to are times");
}

#[test]
fn kept_values_and_profiles_at_their_edges() {
    use super::record::{Saved, StoreRecord};
    let store = |profile: Value| {
        StoreRecord::parse(&json!({"format": 1, "store": format!("st-{}", "0".repeat(32)), "profile": profile, "created_ms": 1}))
            .map(|s| s.profile)
            .map_err(|e| e.to_string())
    };
    assert_eq!(store(json!(null)), Ok(None));
    assert_eq!(store(json!("work")), Ok(Some("work".into())));
    assert_eq!(store(json!("p".repeat(64))), Ok(Some("p".repeat(64))));
    for bad in [json!(""), json!("p".repeat(65)), json!("a/b"), json!("a b"), json!("é"), json!(3)] {
        assert_eq!(store(bad.clone()), Err("profile: must be a profile's name, or null for the default".into()), "{bad}");
    }
    let saved = |values: Value| {
        Saved::parse(&json!({"format": 1, "inc": "pg-5b1e0c9a77d24f08a3c61e2d", "sgen": 1,
            "forms": {"f": {"schema": "3f9a1c2e4b5d6f70", "n": 1, "values": values, "at_ms": 1}}}))
        .map_err(|e| e.to_string())
    };
    assert!(saved(json!({"a": "x".repeat(2000), "b": true})).is_ok());
    assert_eq!(saved(json!({"a": "x".repeat(2001)})).unwrap_err(), "forms.f.values.a: must be a field's text or true/false");
    assert_eq!(saved(json!({"a": 3})).unwrap_err(), "forms.f.values.a: must be a field's text or true/false");
    // The kept values are at most 4 KiB: exactly at it is taken.
    let fill = |n: usize| json!({"a": "x".repeat(2000), "b": "y".repeat(1000), "c": "z".repeat(n)});
    let base = serde_json::to_vec(&json!({"f": {"schema": "3f9a1c2e4b5d6f70", "n": 1, "values": fill(0), "at_ms": 1}})).unwrap().len();
    let at = 4096 - base;
    assert!(saved(fill(at)).is_ok(), "{base}: {:?}", saved(fill(at)));
    assert!(at > 0 && at < 2000);
    assert_eq!(saved(fill(at + 1)).unwrap_err(), "forms: over 4096 bytes of kept values (got 4097)");
}

#[test]
fn counts_group_by_thousands_and_a_cap_is_inclusive() {
    use super::tree::{Caps, DecodeError, decode, group};
    assert_eq!([0, 7, 123, 1_234, 123_456, 1_234_567].map(group), ["0", "7", "123", "1,234", "123,456", "1,234,567"]);
    let caps = Caps { bytes: 7, ..Caps::SOURCE };
    assert!(decode("[1,2,3]", &caps).is_ok());
    assert_eq!(decode("[1,2,34]", &caps).unwrap_err(), DecodeError::TooLarge("bytes", 7));
}

#[test]
fn the_decoder_at_each_cap() {
    use super::tree::{Caps, DecodeError, Tree, decode};
    let none = Caps::NONE;
    let with = |f: &dyn Fn(&mut Caps)| {
        let mut c = none;
        f(&mut c);
        c
    };
    // Nodes: [1,2,3] is four.
    assert_eq!(decode("[1,2,3]", &none).unwrap().nodes, 4);
    assert!(decode("[1,2,3]", &with(&|c| c.nodes = 4)).is_ok());
    assert_eq!(decode("[1,2,3]", &with(&|c| c.nodes = 3)).unwrap_err(), DecodeError::TooLarge("values", 3));
    // The charge: a node each and a string's or a key's bytes.
    let two = 2 * NODE_CHARGE + 2;
    for text in [r#"["ab"]"#, r#"{"ab":1}"#] {
        assert_eq!(decode(text, &none).unwrap().charge, two, "{text}");
        assert!(decode(text, &with(&|c| c.charge = two)).is_ok());
        assert_eq!(decode(text, &with(&|c| c.charge = two - 1)).unwrap_err(), DecodeError::TooLarge("bytes charged", two - 1));
    }
    // Depth, scalars counted, through arrays and objects alike.
    for (text, d) in [("1", 1), ("[1]", 2), ("[[1]]", 3), (r#"{"a":{"b":1}}"#, 3), (r#"[{"a":[1]}]"#, 4)] {
        assert!(decode(text, &with(&|c| c.depth = d)).is_ok(), "{text}");
        assert_eq!(decode(text, &with(&|c| c.depth = d - 1)).unwrap_err(), DecodeError::TooDeep(d - 1), "{text}");
    }
    // Past an array's element cap nothing is built, and the depth still holds.
    let cut = with(&|c| {
        c.elements = 1;
        c.depth = 3
    });
    assert!(matches!(decode("[0,[1],{\"a\":1}]", &cut).unwrap().tree, Tree::Arr(ref a) if a.items.len() == 1 && a.len == 3));
    assert_eq!(decode("[0,[[1]]]", &cut).unwrap_err(), DecodeError::TooDeep(3));
    assert_eq!(decode("[0,{\"a\":{\"b\":1}}]", &cut).unwrap_err(), DecodeError::TooDeep(3));
    assert_eq!(decode("[0,[1],[2]]", &cut).unwrap().nodes, 2, "a skipped element is no node");
    // A number out of range is not JSON, built or skipped.
    for text in ["1e999", "[0,1e999]", "[0,[-1e999]]"] {
        assert!(matches!(decode(text, &cut), Err(DecodeError::NotJson(_))), "{text}");
    }
    // An integer reads back as an integer below 10^16, and as a float from it.
    assert!(Tree::Num(9_999_999_999_999_998.0).to_value().is_i64());
    assert!(Tree::Num(1e16).to_value().is_f64());
    assert!(Tree::Num(-3.0).to_value().is_i64() && Tree::Num(2.5).to_value().is_f64());
}

// ── Round 2 (Shady's review of R1a) ───────────────────────────────────────

/// A page record with `n` file sources, each with its `by`.
fn with_sources(v: &Value, n: usize) -> Value {
    let mut w = v.clone();
    w["sources"] = Value::Object(
        (0..n).map(|i| (format!("a{i}"), json!({"from": "file", "path": "a.json", "read": "json", "every": 5, "by": CONV}))).collect(),
    );
    w
}

#[test]
fn a_record_holds_at_most_eight_sources() {
    // R1a-P2-4: the record path checked no count.
    let v = create(json!({"page":"p","title":"P"})).to_value();
    assert!(Page::parse(&with_sources(&v, SOURCES_MAX)).is_ok());
    let nine = with_sources(&v, SOURCES_MAX + 1);
    assert_eq!(Page::parse(&nine).unwrap_err().to_string(), "sources: at most 8 a page (got 9); remove one");
    // Followed: the ninth removed, it reads.
    let mut fixed = nine.clone();
    fixed["sources"].as_object_mut().unwrap().remove("a8");
    assert!(Page::parse(&fixed).is_ok());
    // The shared check says it too, whoever built the page.
    let mut p = Page::parse(&with_sources(&v, SOURCES_MAX)).unwrap();
    let extra = p.sources["a0"].clone();
    p.sources.insert("z".into(), extra);
    assert_eq!(p.check().unwrap_err().to_string(), "sources: at most 8 a page (got 9); remove one");
}

#[test]
fn revisions_stay_inside_what_a_version_names() {
    // R1a-P2-5: a block's rev and a receipt's took any u32.
    let p = create(json!({"page":"p","title":"P","ops":[{"op":"put","id":"m","kind":"markdown","body":{"text":"x"}}]}));
    let v = p.to_value();
    let parse = |f: &dyn Fn(&mut Value)| {
        let mut w = v.clone();
        f(&mut w);
        Page::parse(&w).map_err(|e| e.to_string())
    };
    // Shady's reproduction: a block at u32::MAX on an r1 page is refused,
    // past its page's or past what a version names; a block at its page's
    // revision reads.
    assert_eq!(
        parse(&|w| w["blocks"][0]["rev"] = json!(u32::MAX)).unwrap_err(),
        "blocks[0].rev: must be a whole number from 1 to 999999999 (got 4294967295)"
    );
    assert_eq!(
        parse(&|w| w["blocks"][0]["rev"] = json!(2)).unwrap_err(),
        "blocks.m.rev: r2 is past the page's r1; a block's revision is at most its page's"
    );
    let top = parse(&|w| {
        w["rev"] = json!(ids::REV_MAX);
        w["blocks"][0]["rev"] = json!(ids::REV_MAX);
    })
    .unwrap();
    assert_eq!(top.blocks[0].rev, ids::REV_MAX);
    // A page whose block is past it, however it was built, takes an
    // ordinary change as a refusal: never a trap, never a wrap.
    let mut bad = p.clone();
    bad.blocks[0].rev = u32::MAX;
    let past = |b: u32, r: u32| format!("blocks.m.rev: r{b} is past the page's r{r}; a block's revision is at most its page's");
    assert_eq!(bad.check().unwrap_err().to_string(), past(u32::MAX, 1));
    let e = change(&bad, json!({"ops":[{"op":"patch","id":"m","set":{"text":"y"}}]}), CONV, 2).unwrap_err();
    assert_eq!(e.to_string(), past(u32::MAX, 2));
    bad.blocks[0].rev = 0;
    assert_eq!(bad.check().unwrap_err().to_string(), "blocks.m.rev: must be 1 to the page's r1");
    bad.blocks[0].rev = 1;
    bad.rev = 0;
    assert_eq!(bad.check().unwrap_err().to_string(), "rev: must be a whole number from 1 to 999999999 (got 0)");
    bad.rev = ids::REV_MAX + 1;
    assert_eq!(bad.check().unwrap_err().to_string(), "rev: must be a whole number from 1 to 999999999 (got 1000000000)");
    // One below the last, a change moves both to the last, and no further.
    let mut near = p.clone();
    near.rev = ids::REV_MAX - 1;
    near.blocks[0].rev = ids::REV_MAX - 1;
    let last = change(&near, json!({"ops":[{"op":"patch","id":"m","set":{"text":"y"}}]}), CONV, 2).unwrap().page;
    assert_eq!((last.rev, last.blocks[0].rev), (ids::REV_MAX, ids::REV_MAX));
    assert!(change(&last, json!({"ops":[{"op":"patch","id":"m","set":{"text":"z"}}]}), CONV, 3).is_err());
    // A receipt's base and rev, in a page and in a deletion record.
    let mut q = change(&p, json!({"title":"Q"}), CONV, 2).unwrap().page.to_value();
    for (k, last) in [("base", ids::REV_MAX - 1), ("rev", ids::REV_MAX)] {
        q["receipts"][0][k] = json!(last);
        assert!(Page::parse(&q).is_ok(), "{k}");
    }
    for k in ["base", "rev"] {
        let mut r = q.clone();
        r["receipts"][0][k] = json!(ids::REV_MAX + 1);
        let want = format!("receipts[0].{k}: must be a whole number from 1 to 999999999 (got 1000000000)");
        assert_eq!(Page::parse(&r).unwrap_err().to_string(), want);
    }
    let gone = Gone {
        id: p.id.clone(),
        inc: p.inc,
        by: By::Agent,
        state: GoneState::Gone,
        at_ms: 1,
        cwd: CWD.into(),
        created: Created::Lost,
        receipts: vec![super::model::Receipt { did: super::model::Did::Delete, ..receipt(ids::REV_MAX) }],
        content: Some(GoneContent { hold: false, until_ms: 2, rev: ids::REV_MAX, title: "P".into() }),
    };
    let g = serde_json::to_value(&gone).unwrap();
    assert_eq!(Gone::parse(&g).unwrap(), gone);
    for at in ["/rev", "/receipts/0/rev", "/receipts/0/base"] {
        let mut b = g.clone();
        *b.pointer_mut(at).unwrap() = json!(ids::REV_MAX + 1);
        let want = format!("{}: must be a whole number from 1 to 999999999 (got 1000000000)", at[1..].replace("/0/", "[0]."));
        assert_eq!(Gone::parse(&b).unwrap_err().to_string(), want);
    }
}

#[test]
fn a_marker_is_inside_its_bound_whatever_its_ids_and_folder() {
    // R1a-P2-6: a conversation id of quotes or backslashes doubled in JSON.
    for c in ["\"", "\\", "a\"b", "a\\b"] {
        assert_eq!(Conv::parse(c), None, "{c}");
    }
    // Every id that reads is written as it is: JSON escapes nothing in it.
    for b in 0u8..=127 {
        let s = (b as char).to_string().repeat(ids::CONV_MAX);
        if let Some(c) = Conv::parse(&s) {
            assert_eq!(serde_json::to_string(&c).unwrap(), format!("\"{s}\""), "{b}");
        }
    }
    // The widest marker: every id and number at its longest, with any byte
    // a conversation may hold; its folder escaped as widely as JSON does.
    let wide_cwd = format!("/{}", "\u{1}\"\\".repeat(1365));
    assert!(wide_cwd.len() <= record::CWD_MAX);
    for b in 0u8..=127 {
        let Some(long) = Conv::parse(&(b as char).to_string().repeat(ids::CONV_MAX)) else { continue };
        for cwd in [CWD.to_string(), wide_cwd.clone()] {
            let worst = Gone {
                id: PageId::parse(&"p".repeat(PAGE_ID_MAX)).unwrap(),
                inc: inc(),
                by: By::Agent,
                state: GoneState::Purged,
                at_ms: u64::MAX,
                cwd: cwd.clone(),
                created: Created::Kept {
                    digest: crate::digest::Digest::parse("0123456789abcdef").unwrap(),
                    conv: long.clone(),
                    at_ms: u64::MAX,
                },
                receipts: (0..record::GONE_RECEIPTS_MAX)
                    .map(|_| super::model::Receipt {
                        conv: long.clone(),
                        base: ids::REV_MAX - 1,
                        rev: ids::REV_MAX,
                        at_ms: u64::MAX,
                        ..receipt(ids::REV_MAX)
                    })
                    .collect(),
                content: None,
            };
            let v = serde_json::to_value(&worst).unwrap();
            assert_eq!(Gone::parse(&v).unwrap(), worst, "a legal marker");
            let n = serde_json::to_vec(&worst).unwrap().len() - serde_json::to_string(&cwd).unwrap().len();
            assert!(n <= record::MARKER_MAX_BESIDE_CWD, "byte {b}: {n}");
        }
    }
}

// ── The fingerprint (§1.4) ────────────────────────────────────────────────

/// The fingerprint covers each record's presence, length and bytes, in
/// order: a record moved from one file to the next, split elsewhere, empty
/// or absent, or one byte changed, is another fingerprint; the same bytes
/// are the same one.
#[test]
fn a_fingerprint_is_presence_length_and_bytes_in_order() {
    let f = record::fingerprint;
    let base = f([Some(b"ab"), Some(b"c"), None]);
    assert_eq!(base, f([Some(b"ab"), Some(b"c"), None]));
    for other in [
        f([Some(b"a"), Some(b"bc"), None]),
        f([Some(b"abc"), None, None]),
        f([Some(b"ab"), Some(b"c"), Some(b"")]),
        f([Some(b"ab"), None, Some(b"c")]),
        f([Some(b"c"), Some(b"ab"), None]),
        f([Some(b"ab"), Some(b"d"), None]),
        f([None, Some(b"ab"), Some(b"c")]),
    ] {
        assert_ne!(other, base);
    }
    assert_ne!(f([None, None, None]), f([Some(b""), None, None]));
    // SHA-256 of the framing itself: three absences are three zero bytes.
    assert_eq!(f([None, None, None]), crate::digest::sha256(&[0, 0, 0]));
}
