//! The pages corpus (`fixtures/pages`, `docs/pages.md`): every refusal with
//! its followed case, the design's examples, the selectors' and the page
//! message's cases. The properties are in `tests/pages.rs`.

use cards_spec::page::call::{Call, Offer, parse_call};
use cards_spec::page::ids::{Conv, Inc};
use cards_spec::page::kind::Kind;
use cards_spec::page::model::{Actor, Owner, Page};
use serde_json::{Value, json};

const CONV: &str = "20261203-212004-9f3a";
const CWD: &str = "/home/haseeb/Projects/synaps-desk";

fn fixture(name: &str) -> Value {
    let path = format!("{}/../../fixtures/pages/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    expand(serde_json::from_str(&text).unwrap())
}

/// `{"$repeat": x, "n": n}` is `x` n times: a string's text, or a list's
/// elements.
fn expand(v: Value) -> Value {
    match v {
        Value::Object(o) if o.len() == 2 && o.contains_key("$repeat") => {
            let n = o["n"].as_u64().unwrap() as usize;
            match &o["$repeat"] {
                Value::String(s) => Value::String(s.repeat(n)),
                Value::Array(a) => Value::Array(a.iter().cloned().map(expand).cycle().take(a.len() * n).collect()),
                other => panic!("$repeat of {other}"),
            }
        }
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, expand(v))).collect()),
        Value::Array(a) => Value::Array(a.into_iter().map(expand).collect()),
        other => other,
    }
}

fn actor() -> Actor {
    Actor { conv: Conv::parse(CONV).unwrap(), cwd_given: CWD.into(), at_ms: 1_796_350_000_000, random: [7; 8] }
}

fn owner() -> Owner {
    Owner { conv: Conv::parse(CONV).unwrap(), cwd: CWD.into(), cwd_given: CWD.into() }
}

fn inc() -> Inc {
    Inc::parse("pg-5b1e0c9a77d24f08a3c61e2d").unwrap()
}

/// The kinds a case's `offer` names.
fn offer(case: &Value) -> Offer {
    match case.get("offer").and_then(Value::as_array) {
        None => Offer::ALL,
        Some(names) => {
            let kinds: Vec<Kind> = names.iter().map(|n| Kind::parse(n.as_str().unwrap()).unwrap()).collect();
            Offer { kinds: Box::leak(kinds.into_boxed_slice()), ..Offer::ALL }
        }
    }
}

/// Send `input` to `page` (or make it): a call with no `page` goes to the
/// page there is, and "BASE" is its version.
fn send(page: Option<&Page>, input: &Value, offer: &Offer) -> Result<Option<Page>, String> {
    let mut input = input.clone();
    if let Some(p) = page {
        if input.get("page").is_none() {
            input["page"] = json!(p.id.as_str());
        }
        if input.get("base") == Some(&json!("BASE")) {
            input["base"] = json!(p.ver().to_string());
        }
    }
    let call = parse_call(&input, offer).map_err(|e| e.to_string())?;
    let digest = call.digest();
    match call {
        Call::Change(ch) if ch.base.is_none() => {
            Page::create(ch.page.clone(), inc(), owner(), &ch, digest, &actor()).map(Some).map_err(|e| e.to_string())
        }
        Call::Change(ch) => {
            let p = page.expect("a change goes to a page");
            assert_eq!(Some(p.ver()), ch.base, "the runner sends the page's version");
            p.apply(&ch, digest, &actor()).map(|a| Some(a.page)).map_err(|e| e.to_string())
        }
        _ => Ok(None),
    }
}

/// Set what `pointer` names, adding the last key if it isn't there.
fn set_pointer(v: &mut Value, pointer: &str, x: Value) {
    let (parent, last) = pointer.rsplit_once('/').unwrap();
    match v.pointer_mut(parent).unwrap_or_else(|| panic!("no {parent}")) {
        Value::Object(o) => {
            o.insert(last.to_string(), x);
        }
        Value::Array(a) => a[last.parse::<usize>().unwrap()] = x,
        other => panic!("{parent} is {other}"),
    }
}

/// What a case's refused call (or record) says, and whether its followed
/// call (or the record as it was) is taken.
fn run(case: &Value) -> (Result<(), String>, Result<(), String>) {
    let about = case["about"].as_str().unwrap();
    let offer = offer(case);
    let mut page: Option<Page> = None;
    for (i, s) in case.get("setup").and_then(Value::as_array).into_iter().flatten().enumerate() {
        match send(page.as_ref(), s, &Offer::ALL) {
            Ok(p) => page = p.or(page),
            Err(e) => panic!("{about}: setup[{i}] refused: {e}"),
        }
    }
    if let Some(edits) = case.get("record").and_then(Value::as_array) {
        let page = page.expect("a record case has a page");
        let mut v = page.to_value();
        for e in edits {
            set_pointer(&mut v, e[0].as_str().unwrap(), e[1].clone());
        }
        let refused = Page::parse(&v).map(|_| ()).map_err(|e| e.to_string());
        let followed = Page::parse(&page.to_value()).map(|back| assert_eq!(back, page, "{about}: reads back")).map_err(|e| e.to_string());
        return (refused, followed);
    }
    let refused = send(page.as_ref(), &case["refused"], &offer).map(|_| ());
    let followed = send(page.as_ref(), &case["followed"], &offer).map(|_| ());
    (refused, followed)
}

#[test]
fn every_refusal_has_its_followed_case() {
    let cases = fixture("refusals.json");
    let cases = cases["cases"].as_array().unwrap();
    let mut blessed = Vec::new();
    let mut failures = Vec::new();
    for case in cases {
        let about = case["about"].as_str().unwrap();
        let (refused, followed) = run(case);
        if let Err(e) = followed {
            failures.push(format!("{about}: the followed case is refused: {e}"));
        }
        let got = match refused {
            Ok(()) => {
                failures.push(format!("{about}: the refused case is taken"));
                continue;
            }
            Err(e) => e,
        };
        if let Some(design) = case.get("design").and_then(Value::as_str)
            && got != design
        {
            failures.push(format!("{about}: the design says\n  {design}\nthe code says\n  {got}"));
        }
        match case["error"].as_str() {
            Some(want) if want == got => {}
            Some(want) => failures.push(format!("{about}: pinned\n  {want}\nthe code says\n  {got}")),
            None => {
                blessed.push(json!({"about": about, "error": got}).to_string());
                failures.push(format!("{about}: no pinned refusal (the code says: {got})"));
            }
        }
    }
    if let Ok(path) = std::env::var("CARDS_BLESS") {
        std::fs::write(&path, blessed.join("\n") + "\n").unwrap();
        println!("{} texts for scripts/pages_refusals.py --bless {path}", blessed.len());
        failures.retain(|f| !f.contains(": no pinned refusal"));
    }
    assert!(failures.is_empty(), "{} of {} cases:\n{}", failures.len(), cases.len(), failures.join("\n"));
    println!("every_refusal_has_its_followed_case: {} cases", cases.len());
}

/// Every refusal with advice in the page module's sources: each string
/// literal that holds "; " (its advice after it), whole, its `{…}` holes
/// left open. **What it proves, and not:** each such literal has a case
/// whose refusal holds all of it, so two refusals sharing their advice each
/// need their own. A refusal written without "; " in one literal (advice in
/// a variable, or none) isn't found: the scan is a net, not a proof that no
/// refusal lands without its pair.
fn advice() -> Vec<(&'static str, String)> {
    let files: [(&str, &str); 6] = [
        ("call.rs", include_str!("../src/page/call.rs")),
        ("kind.rs", include_str!("../src/page/kind.rs")),
        ("model.rs", include_str!("../src/page/model.rs")),
        ("record.rs", include_str!("../src/page/record.rs")),
        ("select.rs", include_str!("../src/page/select.rs")),
        ("source.rs", include_str!("../src/page/source.rs")),
    ];
    let mut out = Vec::new();
    for (file, text) in files {
        for line in text.lines().map(str::trim) {
            if line.starts_with("//") || !line.contains("; ") {
                continue;
            }
            let mut rest = line;
            while let Some(i) = rest.find('"') {
                let lit = &rest[i + 1..];
                let mut end = 0;
                let b = lit.as_bytes();
                while end < b.len() && !(b[end] == b'"' && (end == 0 || b[end - 1] != b'\\')) {
                    end += 1;
                }
                let s = lit[..end].replace("\\\"", "\"").replace("{{", "\u{1}").replace("}}", "\u{2}");
                if s.contains("; ") {
                    out.push((file, s.replace('\u{1}', "{").replace('\u{2}', "}")));
                }
                rest = &lit[(end + 1).min(lit.len())..];
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Whether `text` holds `template`, its `{…}` holes matching anything.
fn holds(text: &str, template: &str) -> bool {
    let mut pieces = Vec::new();
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        match rest[i..].find('}') {
            Some(j) if !rest[i + 1..i + j].contains(['"', ' ']) => {
                pieces.push(&rest[..i]);
                rest = &rest[i + j + 1..];
            }
            _ => {
                pieces.push(&rest[..=i]);
                rest = &rest[i + 1..];
            }
        }
    }
    pieces.push(rest);
    let mut at = 0;
    pieces.iter().filter(|p| !p.is_empty()).all(|p| match text[at..].find(p) {
        Some(k) => {
            at += k + p.len();
            true
        }
        None => false,
    })
}

#[test]
fn every_advice_has_a_refused_and_a_followed_case() {
    let cases = fixture("refusals.json");
    let errors: Vec<&str> = cases["cases"].as_array().unwrap().iter().filter_map(|c| c["error"].as_str()).collect();
    let all = advice();
    let missing: Vec<String> = all.iter().filter(|(_, a)| !errors.iter().any(|e| holds(e, a))).map(|(f, a)| format!("{f}: {a}")).collect();
    assert!(missing.is_empty(), "advice with no case in fixtures/pages/refusals.json:\n{}", missing.join("\n"));
    println!("every_advice_has_a_refused_and_a_followed_case: {} pieces of advice, {} cases", all.len(), errors.len());
    assert!(all.len() > 60, "the scan finds the advice: {}", all.len());
}

// ── Goldens: the design's examples, its selectors and its messages ────────
//
// A golden that is null is written by `CARDS_BLESS=… cargo test`, which
// rewrites the file for review; otherwise it is held.

fn bless() -> bool {
    std::env::var_os("CARDS_BLESS").is_some()
}

fn write_fixture(name: &str, v: &Value) {
    let path = format!("{}/../../fixtures/pages/{name}", env!("CARGO_MANIFEST_DIR"));
    let mut out = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut out, serde_json::ser::PrettyFormatter::with_indent(b" "));
    serde::Serialize::serialize(v, &mut ser).unwrap();
    out.push(b'\n');
    std::fs::write(path, out).unwrap();
}

/// Hold `got` against the golden at `slot`, or fill a null one.
fn golden(slot: &mut Value, got: Value, what: &str, failures: &mut Vec<String>, filled: &mut usize) {
    if slot.is_null() {
        *slot = got;
        *filled += 1;
        if !bless() {
            failures.push(format!("{what}: no golden (the code says {})", slot));
        }
    } else if *slot != got {
        failures.push(format!("{what}: the golden is\n  {slot}\nthe code says\n  {got}"));
    }
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn the_design_examples() {
    let raw: Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{}/../../fixtures/pages/examples.json", env!("CARGO_MANIFEST_DIR"))).unwrap(),
    )
    .unwrap();
    let mut file = raw.clone();
    let (mut failures, mut filled) = (Vec::new(), 0);
    for case in file["cases"].as_array_mut().unwrap() {
        let about = case["about"].as_str().unwrap().to_string();
        let inc = case.get("inc").and_then(Value::as_str).map_or_else(inc, |s| Inc::parse(s).unwrap());
        let mut page: Option<Page> = None;
        let mut digests = Vec::new();
        for call in case["calls"].as_array().unwrap() {
            let c = parse_call(call, &Offer::ALL).unwrap_or_else(|e| panic!("{about}: {e}"));
            digests.push(json!(c.digest().to_string()));
            let Call::Change(ch) = &c else { panic!("{about}: not a change") };
            let next = match &page {
                None => Page::create(ch.page.clone(), inc, owner(), ch, c.digest(), &actor()),
                Some(p) => {
                    assert_eq!(Some(p.ver()), ch.base, "{about}: the design's base is the page's version");
                    p.apply(ch, c.digest(), &actor()).map(|a| a.page)
                }
            };
            page = Some(next.unwrap_or_else(|e| panic!("{about}: {e}")));
        }
        let page = page.unwrap();
        if let Some(then) = case.get("then") {
            assert!(matches!(parse_call(then, &Offer::ALL), Ok(Call::Delete { .. })), "{about}: the delete reads");
        }
        let back = Page::parse(&page.to_value()).unwrap_or_else(|e| panic!("{about}: {e}"));
        assert_eq!(back, page, "{about}: reads back from its record");
        assert_eq!(back.to_vec(), page.to_vec(), "{about}: its record is its normal form");
        let headers: serde_json::Map<String, Value> =
            page.blocks.iter().map(|b| (b.id.to_string(), json!(cards_spec::page::health::header(&page, b)))).collect();
        let bytes = page.to_vec();
        golden(&mut case["digests"], Value::Array(digests), &format!("{about}: digests"), &mut failures, &mut filled);
        golden(&mut case["record_sha256"], json!(sha256(&bytes)), &format!("{about}: record_sha256"), &mut failures, &mut filled);
        golden(&mut case["bytes"], json!(bytes.len()), &format!("{about}: bytes"), &mut failures, &mut filled);
        golden(&mut case["charge"], json!(cards_spec::page::model::charge(&page)), &format!("{about}: charge"), &mut failures, &mut filled);
        golden(&mut case["headers"], Value::Object(headers), &format!("{about}: headers"), &mut failures, &mut filled);
    }
    if bless() && filled > 0 {
        write_fixture("examples.json", &file);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn answer_json(a: &cards_spec::page::eval::Answer) -> Value {
    use cards_spec::page::eval::{Answer, Extent};
    match a {
        Answer::Miss(m) => json!({"miss": m.to_string()}),
        Answer::Got(g) => {
            let extent = match g.extent {
                Extent::Whole => json!("whole"),
                Extent::Cut { len } => json!({"cut": len}),
                Extent::Prefix { len, read } => json!({"prefix": [len, read]}),
            };
            let mut o = json!({"value": g.value.to_value(), "extent": extent});
            if let Some(om) = g.omitted {
                o["n_of_m"] = json!([om.n, om.m]);
            }
            o
        }
    }
}

#[test]
fn the_design_selectors() {
    use cards_spec::page::eval::{Ctx, eval};
    use cards_spec::page::select::Selector;
    use cards_spec::page::tree::{Caps, decode};
    let mut file = fixture("selectors.json");
    let folder: Vec<String> = file["folder"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_string()).collect();
    let sources = file["sources"].clone();
    let (mut failures, mut filled) = (Vec::new(), 0);
    for case in file["cases"].as_array_mut().unwrap() {
        let sel = Selector::parse(case["selector"].as_str().unwrap(), "bind").unwrap();
        assert_eq!(sel.source, case["source"].as_str().unwrap());
        let tree = decode(&sources[&sel.source].to_string(), &Caps::SOURCE).unwrap().tree;
        let got = answer_json(&eval(&sel, &tree, &Ctx { folder: &folder }).answer);
        let what = case["selector"].as_str().unwrap().to_string();
        golden(&mut case["answer"], got, &what, &mut failures, &mut filled);
    }
    if bless() && filled > 0 {
        write_fixture("selectors.json", &file);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_page_message() {
    use cards_spec::page::PageId;
    use cards_spec::page::kind::FieldValue;
    use cards_spec::page::message::{Press, Pressed, fill};
    let mut file = fixture("messages.json");
    let (mut failures, mut filled) = (Vec::new(), 0);
    let values = |v: &Value| -> std::collections::BTreeMap<String, FieldValue> {
        v.as_object()
            .unwrap()
            .iter()
            .map(|(k, x)| {
                (k.clone(), if let Some(b) = x.as_bool() { FieldValue::Check(b) } else { FieldValue::Text(x.as_str().unwrap().into()) })
            })
            .collect()
    };
    for case in file["presses"].as_array_mut().unwrap() {
        let p = &case["press"];
        let button = p["button"].as_str().unwrap();
        let press = Press {
            page: PageId::parse(p["page"].as_str().unwrap()).unwrap(),
            rev: p["rev"].as_u64().unwrap() as u32,
            block: cards_spec::block::BlockId::parse(p["block"].as_str().unwrap()).unwrap(),
            pressed: if button == "submit" { Pressed::Submit } else { Pressed::Button(cards_spec::block::ItemId::parse(button).unwrap()) },
            text: p["text"].as_str().unwrap().into(),
            fields: p.get("fields").map(values),
        };
        let text = press.build().unwrap();
        assert_eq!(Press::parse(&text), Some(press.clone()), "{}: reads back", case["about"]);
        let what = case["about"].as_str().unwrap().to_string();
        golden(&mut case["text"], json!(text), &what, &mut failures, &mut filled);
    }
    for case in file["look_alikes"].as_array().unwrap() {
        let got = Press::parse(case["text"].as_str().unwrap()).is_some();
        if got != case["press"].as_bool().unwrap() {
            failures.push(format!("{}: read as a press: {got}", case["about"]));
        }
    }
    for case in file["fills"].as_array_mut().unwrap() {
        let got = fill(case["tell"].as_str().unwrap(), &values(&case["values"]));
        let what = case["about"].as_str().unwrap().to_string();
        golden(&mut case["text"], json!(got), &what, &mut failures, &mut filled);
    }
    if bless() && filled > 0 {
        write_fixture("messages.json", &file);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Every unknown-key refusal teaches the keys its object takes: the teach
/// line of each `known(o, &[keys], path, teach)` names exactly those keys
/// (an `op` key, which the op is chosen by, is left out of it).
#[test]
fn every_unknown_key_teaches_exactly_the_keys_it_takes() {
    let files = [
        include_str!("../src/page/call.rs"),
        include_str!("../src/page/kind.rs"),
        include_str!("../src/page/record.rs"),
        include_str!("../src/page/source.rs"),
    ];
    let mut checked = 0;
    let mut wrong = Vec::new();
    for text in files {
        // Each call, its whitespace folded: `known(o, &[..], path, "teach")`.
        let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut rest = flat.as_str();
        while let Some(i) = rest.find("known(") {
            rest = &rest[i + 6..];
            let Some(a) = rest.find("&[") else { break };
            let Some(b) = rest[a..].find(']') else { break };
            let keys: std::collections::BTreeSet<String> = rest[a + 2..a + b]
                .split(',')
                .map(|k| k.trim().trim_matches('"').to_string())
                .filter(|k| !k.is_empty() && k != "op" && k != "from")
                .collect();
            let after = &rest[a + b..];
            let Some(q) = after.find('"') else { break };
            let Some(e) = after[q + 1..].find('"') else { break };
            let teach = &after[q + 1..q + 1 + e];
            if keys.is_empty() || !teach.contains(' ') {
                continue;
            }
            let list = [" takes ", " is ", " maps "].iter().find_map(|w| teach.split_once(w).map(|(_, l)| l)).unwrap_or(teach);
            let list = list.trim_end_matches(" alone").trim_end_matches(" to a row's keys");
            let said: std::collections::BTreeSet<String> = list
                .replace(", or ", ", ")
                .replace(" and ", ", ")
                .replace(" or ", ", ")
                .split(", ")
                .map(|w| w.trim().to_string())
                .filter(|w| !w.is_empty())
                .collect();
            checked += 1;
            if said != keys {
                wrong.push(format!("{teach:?} teaches {said:?}, takes {keys:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    println!("every_unknown_key_teaches_exactly_the_keys_it_takes: {checked} objects");
    assert!(checked > 30, "{checked}");
}

/// `docs/pages.md` is the design embedded byte for byte below its line
/// (R2a.1b (5)): the workspace spec's Revision 3.6, the one Shady approved
/// (`## Revision 3.6`, by this hash), so the two copies match.
#[test]
fn the_design_is_embedded_byte_for_byte() {
    let doc = std::fs::read(format!("{}/../../docs/pages.md", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let line = b"\n---\n\n";
    let at = doc.windows(line.len()).position(|w| w == line).expect("the line under the note") + line.len();
    assert_eq!(sha256(&doc[at..]), "fa58843f87b4c27a15a9dd24d77fbbd5af4f558226389ae95962a1d07bedd900", "below the line isn't Revision 3.6");
}
