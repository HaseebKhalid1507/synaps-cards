//! The tool against a proven store (§5): what a call does and says, and
//! §5.4's list, each with the reply lost and the call sent again.

use std::sync::Arc;
use std::time::{Duration, Instant};

use cards_spec::page::REPLAY_HORIZON_MS;
use cards_spec::page::record::By;
use serde_json::{Value, json};

use super::clock::Hand;
use super::store::tests::Tmp;
use super::store::{Purged, Step};
use super::*;

const WALL0: u64 = 1_796_396_534_218;
const MIN: u64 = 60_000;

struct T {
    tmp: Tmp,
    pages: Option<Pages>,
    clock: Hand,
    cwd: String,
    at: Instant,
    n: u32,
}

fn t() -> T {
    let tmp = Tmp::new("tool");
    let cwd = tmp.0.join("Projects/x");
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::create_dir_all(tmp.0.join("Projects/y")).unwrap();
    let clock = Hand::new(50_000, WALL0);
    let mut t = T { cwd: cwd.to_string_lossy().into_owned(), tmp, pages: None, clock, at: Instant::now(), n: 0 };
    t.restart();
    t
}

impl T {
    fn env(&self) -> Env {
        Env { clock: Arc::new(self.clock.clone()), ppid: Arc::new(|| 1), version: "test", exit_when_orphaned: false, lane: false }
    }

    fn roots(&self) -> Roots {
        Roots::from_home(Some(self.tmp.0.clone().into_os_string())).unwrap()
    }

    /// The owner stops and another starts on the same store.
    fn restart(&mut self) {
        self.pages = None;
        std::fs::create_dir_all(self.tmp.0.join(".synaps-cli")).unwrap();
        self.pages = Some(Pages::proven(self.roots(), None, self.env(), None).unwrap());
    }

    fn restart_with(&mut self, hook: store::Hook) {
        self.pages = None;
        self.pages = Some(Pages::proven(self.roots(), None, self.env(), Some(hook)).unwrap());
    }

    fn pages(&mut self) -> &mut Pages {
        self.pages.as_mut().unwrap()
    }

    /// A call from `conv` in `cwd`; each call 7 s after the last, inside
    /// the rate.
    fn call_as(&mut self, conv: &str, cwd: &str, input: Value) -> Result<String, String> {
        self.n += 1;
        self.clock.pass(1000);
        let now = self.at + Duration::from_secs(7 * u64::from(self.n));
        let params = json!({ "name": "page", "input": input, "session_id": conv, "cwd": cwd });
        self.pages().call(&params, now).map_err(|r| r.message)
    }

    fn call(&mut self, input: Value) -> Result<String, String> {
        let cwd = self.cwd.clone();
        self.call_as("s1", &cwd, input)
    }

    fn ok(&mut self, input: Value) -> String {
        self.call(input.clone()).unwrap_or_else(|e| panic!("{input}: {e}"))
    }

    fn store<R>(&mut self, f: impl FnOnce(&mut Store) -> R) -> R {
        self.pages().with_store(f).unwrap()
    }

    fn page(&mut self, id: &str) -> Option<Page> {
        self.store(|s| s.read_page(&PageId::parse(id).unwrap()).unwrap())
    }

    fn inc(&mut self, id: &str) -> Inc {
        self.store(|s| s.entry(&PageId::parse(id).unwrap()).unwrap().inc.unwrap())
    }
}

fn base(result: &str) -> String {
    let line = result.lines().next().unwrap();
    line.split(" base=").nth(1).unwrap().split(' ').next().unwrap().to_string()
}

fn make(id: &str, title: &str) -> Value {
    json!({ "page": id, "title": title, "ops": [{ "op": "put", "id": "m", "kind": "markdown", "body": { "text": "hi" } }] })
}

fn retitle(id: &str, base: &str, title: &str) -> Value {
    json!({ "page": id, "base": base, "title": title })
}

fn delete(id: &str, base: &str) -> Value {
    json!({ "page": id, "base": base, "delete": true })
}

fn line2(r: &str) -> &str {
    r.lines().nth(1).unwrap_or_default()
}

// ── The tool ──────────────────────────────────────────────────────────────

/// The manifest declares the gate (§5.1): `pages`, a switch, off.
#[test]
fn the_manifest_declares_the_gate_off() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.synaps-plugin/plugin.json");
    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let entry = manifest["extension"]["config"].as_array().unwrap().iter().find(|e| e["key"] == GATE).unwrap().clone();
    assert_eq!((entry["type"].as_str(), entry["default"].as_bool()), (Some("bool"), Some(false)));
    assert!(!gate(Some(&json!({ GATE: entry["default"] }))));
    for on in [json!(true), json!("true"), json!(" ON "), json!("1")] {
        assert!(gate(Some(&json!({ GATE: on }))), "{on}");
    }
    for off in [json!(false), json!("off"), json!("0"), json!("maybe"), json!(1)] {
        assert!(!gate(Some(&json!({ GATE: off }))), "{off}");
    }
}

/// R1b's definition names only what it makes (§5.6, §10): three kinds, no
/// source, no bind; the catalog line is one sentence under 100 characters.
#[test]
fn the_definition_says_only_what_this_build_makes() {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    assert_eq!(schema["properties"]["ops"]["items"]["properties"]["kind"]["enum"], json!(["markdown", "stats", "status"]));
    for gone in ["sources", "bind"] {
        assert!(!SCHEMA.contains(&format!("\"{gone}\"")), "{gone}");
    }
    let first = DESCRIPTION.split(". ").next().unwrap();
    assert!(first.len() < 100, "{first}");
    assert!(DESCRIPTION.contains("markdown, stats and status"));
    for gone in ["source", "bind", "chart", "chat block", "form", "telemetry", "button"] {
        assert!(!DESCRIPTION.to_lowercase().contains(gone), "{gone}");
    }
    // A budget of 1,500 input tokens for the whole definition (§5.6): at
    // about 4 bytes a token, far inside.
    let bytes = DESCRIPTION.len() + SCHEMA.split_whitespace().map(str::len).sum::<usize>();
    println!("the definition: {bytes} bytes");
    assert!(bytes < 4 * 1500 / 2, "{bytes}");
}

#[test]
fn a_create_a_change_no_change_and_a_conflict() {
    let mut t = t();
    let r = t.ok(make("notes", "Notes"));
    assert!(r.starts_with("ok notes r1 base="), "{r}");
    assert_eq!(r.lines().skip(1).collect::<Vec<_>>(), ["New page.", "No desk is showing pages now."]);
    assert!(r.lines().next().unwrap().len() <= cards_spec::page::RESULT_MAX_BYTES);
    let v1 = base(&r);
    let r = t.ok(retitle("notes", &v1, "Notes 2"));
    assert!(r.starts_with("ok notes r2 base="), "{r}");
    let v2 = base(&r);
    let r = t.ok(retitle("notes", &v2, "Notes 2"));
    assert!(r.starts_with("ok notes r2 no change base="), "{r}");
    // Another chat in the folder changed it: the conflict.
    let cwd = t.cwd.clone();
    t.call_as("s2", &cwd, retitle("notes", &v2, "Theirs")).unwrap();
    let e = t.call(retitle("notes", &v2, "Mine")).unwrap_err();
    assert_eq!(
        e,
        "cards_page: notes is at r3, not r2 (changed 15:02 UTC by another chat in this folder). read it, then send your change with its base"
    );
    // A base that isn't a version of this page.
    let e = t.call(retitle("notes", "5b1e0c9a77d24f08a3c61e2d.3", "x")).unwrap_err();
    assert_eq!(e, "cards_page: base isn't a version of any page here; read notes");
    let e = t.call(make("notes", "Again")).unwrap_err();
    assert_eq!(e, "cards_page: page notes exists. read it, then change it with its base");
}

#[test]
fn it_makes_three_kinds_and_reads_no_source() {
    let mut t = t();
    let e = t.call(json!({ "page": "p", "title": "P", "ops": [{ "op": "put", "id": "c", "kind": "chart", "body": { "plot": "bars", "series": [] } }] })).unwrap_err();
    assert!(e.starts_with("cards_page: ops[0].kind: this cards doesn't make \"chart\" yet (it makes: markdown, stats, status)"), "{e}");
    let e = t.call(json!({ "page": "p", "title": "P", "sources": { "s": { "from": "file", "path": "data/a.json" } } })).unwrap_err();
    assert!(e.starts_with("cards_page: sources.s"), "{e}");
    let r = t.ok(json!({ "page": "p", "title": "Three", "ops": [
        { "op": "put", "id": "m", "kind": "markdown", "body": { "text": "# hi" } },
        { "op": "put", "id": "s", "kind": "stats", "body": { "tiles": [{ "id": "cost", "label": "Cost", "value": "$3" }] } },
        { "op": "put", "id": "st", "kind": "status", "body": { "text": "Building" } },
    ] }));
    assert!(r.starts_with("ok p r1 "), "{r}");
}

#[test]
fn who_may_call() {
    let mut t = t();
    let params = |input: Value, session: Value, caller: Option<Value>, cwd: Value| {
        let mut p = json!({ "name": "page", "input": input, "session_id": session, "cwd": cwd });
        if let Some(c) = caller {
            p["caller"] = c;
        }
        p
    };
    let cwd = json!(t.cwd.clone());
    let now = Instant::now();
    let worker = params(make("a", "A"), json!(null), Some(json!({ "actor": "a", "group": "g", "parent": "p" })), cwd.clone());
    assert_eq!(t.pages().call(&worker, now).unwrap_err().message, WORKER);
    let none = params(make("a", "A"), json!(null), Some(json!({ "actor": "a", "group": "g" })), cwd.clone());
    assert_eq!(t.pages().call(&none, now).unwrap_err().message, NO_CHAT);
    for (cwd, why) in [
        (json!(null), "the host gave none"),
        (json!("Projects/x"), "\"Projects/x\" isn't absolute"),
        (json!("/no/such/folder"), "/no/such/folder doesn't exist"),
    ] {
        let p = params(make("a", "A"), json!("s1"), None, cwd);
        let e = t.pages().call(&p, now).unwrap_err().message;
        assert_eq!(e, format!("cards_page: this chat's folder can't be resolved ({why}); a page needs one"));
    }
    // Another folder: nothing, the page named as the owner's.
    t.ok(make("a", "A"));
    let other = t.tmp.0.join("Projects/y").to_string_lossy().into_owned();
    let e = t.call_as("s1", &other, json!({ "page": "a", "read": true })).unwrap_err();
    assert_eq!(e, "cards_page: page a belongs to ~/Projects/x; use another id");
    let r = t.call_as("s1", &other, json!({ "list": true })).unwrap();
    assert!(r.starts_with("ok 0 pages "), "{r}");
    // A link to the folder is the folder: resolved, not compared as text.
    let link = t.tmp.0.join("link");
    std::os::unix::fs::symlink(&t.cwd, &link).unwrap();
    let r = t.call_as("s1", &link.to_string_lossy(), json!({ "page": "a", "read": true })).unwrap();
    assert!(r.starts_with("ok a r1 base="), "{r}");
}

#[test]
fn read_outlines_and_gives_blocks_in_parts() {
    let mut t = t();
    let text: String = (0..200).map(|i| format!("line {i} of a long note, which runs on for a while\n")).collect();
    let r = t.ok(json!({ "page": "p", "title": "Long", "ops": [
        { "op": "put", "id": "long", "kind": "markdown", "body": { "text": text } },
        { "op": "put", "id": "s", "kind": "stats", "body": { "tiles": [{ "id": "a", "label": "A", "value": "1" }, { "id": "b", "label": "B", "value": "2" }] } },
    ] }));
    let v = base(&r);
    let r = t.ok(json!({ "page": "p", "read": true }));
    assert_eq!(r.lines().next().unwrap().split(" base=").nth(1).unwrap().split(' ').next().unwrap(), v);
    assert_eq!(r.lines().skip(1).collect::<Vec<_>>(), ["\"Long\"", "long markdown · r1", "s stats 2 · r1"]);
    // The stats block alone; the long one, named: it doesn't fit beside.
    let r = t.ok(json!({ "page": "p", "read": ["s", "long"] }));
    let lines: Vec<&str> = r.lines().collect();
    assert!(lines[1].starts_with("{\"id\":\"s\",\"kind\":\"stats\""), "{}", lines[1]);
    assert_eq!(lines[2], "long not shown (11 KiB): read [\"long\"] alone");
    // Alone, in parts that end with the call for the next, to the end.
    let mut r = t.ok(json!({ "page": "p", "read": ["long"] }));
    let mut got = String::new();
    let mut parts = 0;
    loop {
        parts += 1;
        let lines: Vec<&str> = r.lines().collect();
        assert!(r.len() < text::BLOCKS_MAX + 400, "{}", r.len());
        let block: Value = serde_json::from_str(lines[1]).unwrap();
        got.push_str(block["body"]["text"].as_str().unwrap());
        match lines.iter().find_map(|l| l.strip_prefix("more: ")) {
            Some(next) => {
                let mut next: Value = serde_json::from_str(next).unwrap();
                next["page"] = json!("p");
                r = t.ok(next);
            }
            None => break,
        }
    }
    assert_eq!(got, text);
    assert!(parts >= 2, "{parts}");
    let e = t.call(json!({ "page": "p", "read": ["nope"] })).unwrap_err();
    assert_eq!(e, "cards_page: read: no block \"nope\" on p (it has: long, s)");
}

#[test]
fn list_pages_by_sixteen() {
    let mut t = t();
    for n in 0..20 {
        t.ok(make(&format!("p{n:02}"), "P"));
    }
    let r = t.ok(json!({ "list": true }));
    let lines: Vec<&str> = r.lines().collect();
    assert!(lines[0].starts_with("ok 20 pages (pages/1 #"), "{}", lines[0]);
    assert_eq!(lines.len(), 1 + 16 + 1);
    assert!(lines[1].starts_with("p00 base="), "{}", lines[1]);
    assert_eq!(lines[17], "more: {\"list\":{\"after\":\"p15\"}}");
    let r = t.ok(json!({ "list": { "after": "p15" } }));
    let lines: Vec<&str> = r.lines().collect();
    assert_eq!(lines.len(), 1 + 4);
    assert!(lines[4].starts_with("p19 base="));
    // Exactly sixteen left is a whole page, with no `more` after it (a
    // mutant of R2a.1b's wider pass: `>=` sent the caller to an empty one).
    let r = t.ok(json!({ "list": { "after": "p03" } }));
    let lines: Vec<&str> = r.lines().collect();
    assert_eq!(lines.len(), 1 + 16, "{r}");
    assert!(lines[16].starts_with("p19 base="), "{r}");
}

#[test]
fn sixty_four_pages_and_no_more() {
    let mut t = t();
    for n in 0..64 {
        t.ok(make(&format!("p{n:02}"), "P"));
        t.clock.pass(1000);
    }
    let e = t.call(make("one-more", "P")).unwrap_err();
    assert_eq!(e, "cards_page: 64 pages already; delete one first (untouched longest: p00, p01, p02)");
    let other = t.tmp.0.join("Projects/y").to_string_lossy().into_owned();
    let e = t.call_as("s1", &other, make("one-more", "P")).unwrap_err();
    assert_eq!(e, "cards_page: 64 pages already, none of them this folder's; ask the user to delete some");
}

#[test]
fn the_rate() {
    let mut t = t();
    let cwd = t.cwd.clone();
    let now = Instant::now();
    let p = |n: u32| json!({ "name": "page", "input": { "list": true }, "session_id": "s1", "cwd": cwd.clone(), "n": n });
    for n in 0..20 {
        t.pages().call(&p(n), now).unwrap();
    }
    assert_eq!(
        t.pages().call(&p(20), now).unwrap_err().message,
        "cards_page: 21 calls in the last minute; put more in one call (up to 16 ops)"
    );
    // Another chat has its own.
    let q = json!({ "name": "page", "input": { "list": true }, "session_id": "s2", "cwd": cwd });
    t.pages().call(&q, now).unwrap();
    let mut at = now + Duration::from_secs(60);
    for n in 0..100 {
        at += Duration::from_secs(4);
        t.pages().call(&p(n), at).unwrap();
    }
    assert_eq!(
        t.pages().call(&p(0), at + Duration::from_secs(4)).unwrap_err().message,
        "cards_page: 121 calls in the last 10 minutes; put more in one call (up to 16 ops)"
    );
}

#[test]
fn a_newer_or_damaged_page_is_refused_by_name() {
    let mut t = t();
    t.ok(make("a", "A"));
    t.ok(make("b", "B"));
    let root = t.tmp.0.join(".synaps-cli/pages");
    std::fs::write(root.join("a/page.json"), json!({ "format": 2, "id": "a" }).to_string()).unwrap();
    std::fs::write(root.join("b/page.json"), b"{").unwrap();
    t.store(|s| s.check().unwrap());
    let e = t.call(json!({ "page": "a", "read": true })).unwrap_err();
    assert_eq!(e, "cards_page: page a was written by a newer cards (format 2); this one can't read it");
    let e = t.call(make("a", "A")).unwrap_err();
    assert_eq!(e, "cards_page: page a was written by a newer cards (format 2); this one can't change it");
    let e = t.call(make("b", "B")).unwrap_err();
    assert_eq!(e, "cards_page: b's file is damaged (kept beside it); use another id, or ask the user to delete it");
    let r = t.ok(json!({ "list": true }));
    assert!(r.contains("\na made by a newer cards (format 2)"), "{r}");
    assert!(r.contains("\nb damaged"), "{r}");
}

/// §1.4: the folder's sync failing after the rename: `ok` with its warning,
/// the retry `already applied`, and the next check syncs.
#[test]
fn the_folders_sync_failing_after_the_rename() {
    let mut t = t();
    let v = base(&t.ok(make("a", "A")));
    let fail_once = std::sync::atomic::AtomicBool::new(false);
    t.restart_with(Box::new(move |step, p| {
        (step == Step::SyncDir && p.ends_with("pages/a") && !fail_once.swap(true, std::sync::atomic::Ordering::SeqCst))
            .then_some(store::Fault::Errno(5))
    }));
    let r = t.ok(retitle("a", &v, "A2"));
    assert!(r.starts_with("ok a r2 base="), "{r}");
    assert_eq!(line2(&r), "Stored, but the disk didn't confirm it (Input/output error (os error 5)): a power loss now could undo it");
    assert!(t.store(|s| s.unsynced()));
    let r = t.ok(retitle("a", &v, "A2"));
    assert!(r.starts_with("ok a r2 already applied base="), "{r}");
    assert!(!t.store(|s| s.unsynced()), "the check before that write synced it");
}

#[test]
fn a_failure_before_the_commit_is_refused() {
    let mut t = t();
    t.restart_with(Box::new(|step, _| (step == Step::Write).then_some(store::Fault::Errno(28))));
    let e = t.call(make("a", "A")).unwrap_err();
    assert!(e.starts_with("cards_page: couldn't store the page (No space left on device (os error 28) on /"), "{e}");
    assert!(e.ends_with("); nothing changed"), "{e}");
    t.restart();
    assert!(t.page("a").is_none());
}

// ── §5.4, each with the reply lost and the call sent again ────────────────

#[test]
fn a_change_then_another_chats_write() {
    let mut t = t();
    let v1 = base(&t.ok(make("a", "A")));
    let x = retitle("a", &v1, "Mine");
    t.ok(x.clone());
    let v2 = base(&t.ok(json!({ "page": "a", "read": true })));
    let cwd = t.cwd.clone();
    t.call_as("s2", &cwd, retitle("a", &v2, "Theirs")).unwrap();
    let r = t.ok(x);
    assert!(r.starts_with("ok a r3 already applied base="), "{r}");
    assert_eq!(t.page("a").unwrap().title, "Theirs");
}

#[test]
fn a_change_then_the_page_deleted_and_the_id_made_again() {
    let mut t = t();
    let v1 = base(&t.ok(make("a", "A")));
    let x = retitle("a", &v1, "Mine");
    let v2 = base(&t.ok(x.clone()));
    t.ok(delete("a", &v2));
    t.ok(make("a", "Another"));
    let r = t.ok(x);
    assert!(r.starts_with("ok a r2 already applied base="), "{r}");
    assert!(line2(&r).starts_with("already applied · that page was deleted "), "{r}");
    let p = t.page("a").unwrap();
    assert_eq!((p.title.as_str(), p.rev), ("Another", 1));
}

#[test]
fn a_delete_then_the_id_made_again() {
    let mut t = t();
    let v1 = base(&t.ok(make("a", "A")));
    let d = delete("a", &v1);
    t.ok(d.clone());
    t.ok(make("a", "B"));
    let r = t.ok(d);
    assert!(r.starts_with("ok a deleted (pages/1 #"), "{r}");
    assert_eq!(line2(&r), "already applied");
    assert_eq!(t.page("a").unwrap().title, "B");
}

#[test]
fn a_create_then_an_agents_delete() {
    let mut t = t();
    let c = make("a", "A");
    let v1 = base(&t.ok(c.clone()));
    t.ok(delete("a", &v1));
    let r = t.ok(c);
    assert_eq!(r.lines().next().unwrap().split(" (").next().unwrap(), format!("ok a r1 already applied base={v1}"));
    assert_eq!(line2(&r), "already applied · that page was deleted 15:02 UTC");
    assert!(t.page("a").is_none());
}

#[test]
fn a_create_replayed_at_14_and_at_16_minutes() {
    let mut t = t();
    let c = make("a", "A");
    let v1 = base(&t.ok(c.clone()));
    t.clock.pass(14 * MIN);
    let r = t.ok(c.clone());
    assert!(r.starts_with(&format!("ok a r1 already applied base={v1}")), "{r}");
    t.clock.pass(2 * MIN);
    assert_eq!(t.call(c.clone()).unwrap_err(), "cards_page: page a exists. read it, then change it with its base");
    // Deleted, and past the horizon: the same input is a new create.
    t.ok(delete("a", &v1));
    let r = t.ok(c);
    assert!(r.starts_with("ok a r1 base="), "{r}");
    assert_ne!(base(&r), v1);
}

#[test]
fn a_delete_then_the_users_restore_then_a_late_retry() {
    let mut t = t();
    let v1 = base(&t.ok(make("a", "A")));
    let v2 = base(&t.ok(retitle("a", &v1, "A2")));
    let d = delete("a", &v2);
    t.ok(d.clone());
    let inc = t.store(|s| s.gone().next().unwrap().inc);
    t.store(|s| s.restore(&inc).unwrap());
    let p = t.page("a").unwrap();
    assert_eq!(p.rev, 3);
    let r = t.ok(d.clone());
    assert!(r.starts_with("ok a r3 already applied base="), "{r}");
    assert_eq!(line2(&r), "already applied · restored since");
    // Changed since by another chat: still not deleted again.
    let cwd = t.cwd.clone();
    t.call_as("s2", &cwd, retitle("a", &p.ver().to_string(), "Theirs")).unwrap();
    let r = t.ok(d);
    assert_eq!(line2(&r), "already applied · restored since");
    assert_eq!(t.page("a").unwrap().title, "Theirs");
}

#[test]
fn a_call_from_another_folder_that_would_match_a_receipt() {
    let mut t = t();
    let c = make("a", "A");
    let v1 = base(&t.ok(c.clone()));
    let x = retitle("a", &v1, "A2");
    t.ok(x.clone());
    let other = t.tmp.0.join("Projects/y").to_string_lossy().into_owned();
    for input in [c, x, delete("a", &v1)] {
        let e = t.call_as("s1", &other, input).unwrap_err();
        assert_eq!(e, "cards_page: page a belongs to ~/Projects/x; use another id");
    }
}

#[test]
fn a_create_then_the_users_trash_and_purge() {
    let mut t = t();
    let c = make("a", "A");
    t.ok(c.clone());
    let inc = t.inc("a");
    t.store(|s| {
        s.delete(&PageId::parse("a").unwrap(), By::User, None).unwrap();
        assert_eq!(s.purge(&inc).unwrap(), Purged::Removed { marker: true, warning: None });
    });
    let r = t.ok(c);
    assert!(r.starts_with("ok a r1 already applied base="), "{r}");
    assert_eq!(line2(&r), "already applied · that page was deleted 15:02 UTC and removed for good");
    assert!(t.page("a").is_none());
}

/// The same, the user's delete at the cap doing the removing.
#[test]
fn a_create_then_the_users_delete_at_the_cap_removes_it() {
    let mut t = t();
    let c = make("a", "A");
    t.ok(c.clone());
    let a = PageId::parse("a").unwrap();
    t.store(|s| s.delete(&a, By::User, None).unwrap());
    for n in 0..cards_spec::page::GONE_MAX {
        let id = format!("f{n}");
        t.ok(make(&id, "F"));
        t.store(|s| s.delete(&PageId::parse(&id).unwrap(), By::User, None).unwrap());
    }
    // The 257th made room: the oldest, `a`, is removed for good.
    assert!(t.store(|s| s.gone().any(|g| g.id == a && g.state == cards_spec::page::record::GoneState::Purged)));
    let r = t.ok(c);
    assert_eq!(line2(&r), "already applied · that page was deleted 15:02 UTC and removed for good");
    assert!(t.page("a").is_none());
}

#[test]
fn the_owner_restarted_inside_the_horizon() {
    let mut t = t();
    let c = make("a", "A");
    let v1 = base(&t.ok(c.clone()));
    t.ok(delete("a", &v1));
    t.clock.pass(14 * MIN);
    t.restart();
    t.clock.pass(14 * MIN);
    let r = t.ok(c.clone());
    assert_eq!(line2(&r), "already applied · that page was deleted 15:02 UTC");
    assert!(t.page("a").is_none());
    t.clock.pass(2 * MIN);
    assert!(t.ok(c).starts_with("ok a r1 base="));
}

#[test]
fn the_wall_clock_an_hour_forward_and_back() {
    for jump in [3_600_000i64, -3_600_000] {
        let mut t = t();
        let c = make("a", "A");
        let v1 = base(&t.ok(c.clone()));
        t.ok(delete("a", &v1));
        t.clock.pass(MIN);
        t.clock.set_wall((WALL0 as i64 + jump) as u64);
        let r = t.ok(c);
        assert!(line2(&r).starts_with("already applied · that page was deleted"), "{jump}: {r}");
        assert!(t.page("a").is_none());
    }
}

/// A suspend: the wall moves an hour and the horizon's clock doesn't.
#[test]
fn a_suspend_shaped_jump() {
    let mut t = t();
    let c = make("a", "A");
    let v1 = base(&t.ok(c.clone()));
    t.ok(delete("a", &v1));
    t.clock.pass(14 * MIN);
    t.clock.set_wall(WALL0 + 14 * MIN + 3_600_000);
    let r = t.ok(c);
    assert!(line2(&r).starts_with("already applied · that page was deleted"), "{r}");
    assert!(t.page("a").is_none());
}

/// Three restarts in a row inside one horizon, the page removed for good:
/// the retry is answered each time, and the page never comes back.
#[test]
fn three_restarts_in_a_row() {
    let mut t = t();
    let c = make("a", "A");
    let v1 = base(&t.ok(c.clone()));
    t.ok(delete("a", &v1));
    let inc = t.store(|s| s.gone().next().unwrap().inc);
    t.store(|s| assert_eq!(s.purge(&inc).unwrap(), Purged::Removed { marker: true, warning: None }));
    for boot in 1..=3u64 {
        t.clock.pass(10 * MIN);
        t.clock.reboot(boot * 7);
        t.restart();
        let r = t.ok(c.clone());
        assert_eq!(line2(&r), "already applied · that page was deleted 15:02 UTC and removed for good", "boot {boot}");
        assert!(t.page("a").is_none());
    }
    t.clock.pass(REPLAY_HORIZON_MS);
    t.store(|s| s.check().unwrap());
    assert!(t.store(|s| s.gone_of(&inc).is_none()), "the marker goes when its horizon ends");
}

/// A crash after `purging` is committed, a start with every place taken,
/// then the retry: the record answers, and the count stays 256.
#[test]
fn a_crash_after_purging_then_a_full_start_then_the_retry() {
    let mut t = t();
    let c = make("a", "A");
    t.ok(c.clone());
    let a = t.inc("a");
    t.store(|s| s.delete(&PageId::parse("a").unwrap(), By::User, None).unwrap());
    for n in 0..cards_spec::page::MARKERS_MAX - 1 {
        let id = format!("f{n}");
        t.ok(make(&id, "F"));
        let inc = t.inc(&id);
        t.store(|s| {
            s.delete(&PageId::parse(&id).unwrap(), By::User, None).unwrap();
            assert_eq!(s.purge(&inc).unwrap(), Purged::Removed { marker: true, warning: None });
        });
    }
    t.restart_with(Box::new(|step, p| (step == Step::Remove && p.to_string_lossy().contains(".trash")).then_some(store::Fault::Crash)));
    assert!(t.store(|s| s.purge(&a)).is_err());
    t.clock.reboot(3);
    t.restart();
    assert_eq!(t.store(|s| s.places()), cards_spec::page::MARKERS_MAX);
    let r = t.ok(c);
    assert_eq!(line2(&r), "already applied · that page was deleted 15:02 UTC and removed for good");
    assert_eq!(t.store(|s| s.places()), cards_spec::page::MARKERS_MAX);
    assert!(t.page("a").is_none());
}

#[test]
fn a_users_hold() {
    let mut t = t();
    t.ok(make("a", "A"));
    t.store(|s| s.delete(&PageId::parse("a").unwrap(), By::User, None).unwrap());
    let e = t.call(make("a", "Again")).unwrap_err();
    assert_eq!(e, "cards_page: the user deleted page a. Don't make it again unless they ask; a new page needs another id");
}

// ── Round 2 (Shady, review of #19) ────────────────────────────────────────

/// P2-1: a delete, then the user's restore, then the delete's late retry,
/// at the last revision but one and at the last (§1.10, §5.4). One below,
/// the restore moves to the last and the retry is `restored since`. At the
/// last, the restore is refused, so the retry finds the page still deleted
/// and answers from its record; it never deletes the page again.
#[test]
fn a_restore_at_the_last_revision_then_the_deletes_late_retry() {
    use cards_spec::page::ids::REV_MAX;
    for (id, rev) in [("below", REV_MAX - 1), ("last", REV_MAX)] {
        let mut t = t();
        t.ok(make(id, "A"));
        let pid = PageId::parse(id).unwrap();
        let ver = t.store(|s| {
            let mut p = s.read_page(&pid).unwrap().unwrap();
            p.rev = rev;
            s.write_page(&p).unwrap();
            p.ver()
        });
        let d = delete(id, &ver.to_string());
        assert!(t.ok(d.clone()).starts_with(&format!("ok {id} deleted")));
        let inc = ver.inc;
        let restored = t.store(|s| s.restore(&inc));
        let r = t.ok(d);
        if rev < REV_MAX {
            restored.unwrap();
            assert_eq!(t.page(id).unwrap().rev, REV_MAX);
            assert_eq!(line2(&r), "already applied · restored since", "{r}");
            assert!(t.page(id).is_some());
        } else {
            assert!(restored.is_err(), "a restore with no revision to move to");
            assert!(r.starts_with(&format!("ok {id} deleted")), "{r}");
            assert_eq!(line2(&r), "already applied", "{r}");
            assert!(t.page(id).is_none());
            assert_eq!(t.store(|s| s.gone_of(&inc).map(|g| g.receipts.len())), Some(1), "deleted once");
        }
    }
}

/// P2-4: a create, then an agent's delete, then `.gone/` can't be listed,
/// then the retry (§5.4). The write is refused and nothing is made: an
/// unlistable folder isn't an empty one. Once it lists again, the retry is
/// answered from the deletion record.
#[test]
fn a_create_retried_while_the_deletion_records_cant_be_listed() {
    use std::os::unix::fs::PermissionsExt;
    if sys::uid() == 0 {
        return;
    }
    let mut t = t();
    let c = make("a", "A");
    let v = base(&t.ok(c.clone()));
    t.ok(delete("a", &v));
    let gone = t.tmp.0.join(".synaps-cli/pages/.gone");
    std::fs::set_permissions(&gone, std::fs::Permissions::from_mode(0o300)).unwrap();
    let r = t.call(c.clone());
    std::fs::set_permissions(&gone, std::fs::Permissions::from_mode(0o700)).unwrap();
    let e = r.expect_err("a create made while the deletion records couldn't be listed");
    // The create's admission failed (§1.4, §1.10 A3): it did nothing, and
    // says so, never `nothing changed`.
    assert!(e.starts_with("cards_page: the store couldn't be checked before this write (Permission denied"), "{e}");
    assert!(e.ends_with("). This call did nothing. Send it again later"), "{e}");
    assert!(t.page("a").is_none());
    let r = t.ok(c);
    assert!(r.starts_with(&format!("ok a r1 already applied base={v}")), "{r}");
    assert!(line2(&r).starts_with("already applied · that page was deleted "), "{r}");
    assert!(t.page("a").is_none());
}

/// P2-6: a create, then its delete, then the id made again by another
/// create, then the first create's retry (§5.4). It answers what became of
/// the page it made, with that page's version, from the deletion record and
/// from a marker; the new page is untouched.
#[test]
fn a_create_then_its_delete_then_the_id_made_again_then_the_retry() {
    for purge in [false, true] {
        let mut t = t();
        let c = make("a", "A");
        let v = base(&t.ok(c.clone()));
        t.ok(delete("a", &v));
        if purge {
            let inc = t.store(|s| s.gone().next().unwrap().inc);
            assert!(matches!(t.store(|s| s.purge(&inc)).unwrap(), Purged::Removed { .. }));
        }
        let vb = base(&t.ok(make("a", "B")));
        let b_before = t.page("a").unwrap();
        let r = t.call(c.clone()).unwrap_or_else(|e| panic!("purged: {purge}: {e}"));
        assert!(r.starts_with(&format!("ok a r1 already applied base={v}")), "purged: {purge}: {r}");
        assert!(line2(&r).starts_with("already applied · that page was deleted "), "{r}");
        assert_eq!(line2(&r).ends_with(" and removed for good"), purge, "{r}");
        assert_eq!(t.page("a").unwrap(), b_before, "the new page was touched");
        assert_eq!(t.page("a").unwrap().ver().to_string(), vb);
    }
}

/// P2-6, with the new page in another folder: the retry from the first
/// page's folder and conversation answers its fate and never names the new
/// one; from the new page's folder, or from another conversation, the
/// receipt isn't theirs.
#[test]
fn a_create_retried_after_the_id_went_to_another_folder() {
    let mut t = t();
    let c = make("a", "A");
    let v = base(&t.ok(c.clone()));
    t.ok(delete("a", &v));
    let y = t.tmp.0.join("Projects/y").to_string_lossy().into_owned();
    t.call_as("s2", &y, make("a", "B")).unwrap();
    let b_before = t.page("a").unwrap();
    let r = t.call(c.clone()).unwrap();
    assert!(r.starts_with(&format!("ok a r1 already applied base={v}")), "{r}");
    assert!(!r.contains("Projects/y"), "{r}");
    let e = t.call_as("s1", &y, c.clone()).unwrap_err();
    assert_eq!(e, "cards_page: page a exists. read it, then change it with its base");
    let x = t.cwd.clone();
    let e = t.call_as("s3", &x, c).unwrap_err();
    assert_eq!(e, "cards_page: page a belongs to ~/Projects/y; use another id");
    assert_eq!(t.page("a").unwrap(), b_before);
}

/// Each part a read gives, its lines after the first, is inside 6 KiB.
fn inside(r: &str) {
    let body = r.split_once('\n').map_or("", |(_, b)| b);
    assert!(body.len() <= text::BLOCKS_MAX, "{} bytes", body.len());
}

/// Read a block alone, part by part, to the end: its text, and the parts.
fn read_all(t: &mut T, page: &str, block: &str) -> (String, usize) {
    let mut r = t.ok(json!({ "page": page, "read": [block] }));
    let mut got = String::new();
    let mut parts = 0;
    loop {
        parts += 1;
        assert!(parts < 100, "no end");
        inside(&r);
        let lines: Vec<&str> = r.lines().collect();
        let b: Value = serde_json::from_str(lines[1]).unwrap();
        got.push_str(b["body"]["text"].as_str().unwrap());
        match lines.iter().find_map(|l| l.strip_prefix("more: ")) {
            Some(next) => {
                let mut next: Value = serde_json::from_str(next).unwrap();
                next["page"] = json!(page);
                r = t.ok(next);
            }
            None => return (got, parts),
        }
    }
}

/// P2-7: one long line (§5.3). A markdown block of one 8 KiB line, of
/// characters JSON escapes, of multi-byte ones, and a long line among short
/// ones: each comes in parts inside 6 KiB that give back every byte.
#[test]
fn a_long_line_comes_in_parts_inside_the_bound() {
    let mut t = t();
    let texts = [
        "x".repeat(8192),
        "\"\\".repeat(3000),
        "é".repeat(5000),
        "日本".repeat(2500),
        format!("short\n{}\nend\n", "y".repeat(9000)),
        format!("{}\n{}", "z".repeat(5000), "w".repeat(5000)),
    ];
    for (n, text) in texts.iter().enumerate() {
        let id = format!("t{n}");
        t.ok(json!({ "page": id, "title": "Long", "ops": [{ "op": "put", "id": "m", "kind": "markdown", "body": { "text": text } }] }));
        let (got, parts) = read_all(&mut t, &id, "m");
        assert_eq!(&got, text, "text {n}");
        assert!(parts >= 2, "text {n}: {parts}");
    }
}

/// P2-7: an oversized block among others. None is dropped: each is given,
/// or named with the call that reads it; the whole is inside 6 KiB.
#[test]
fn an_oversized_block_among_others_drops_none() {
    let mut t = t();
    let text: String = (0..200).map(|i| format!("line {i} of a long note, which runs on for a while\n")).collect();
    let mut ops = vec![json!({ "op": "put", "id": "long", "kind": "markdown", "body": { "text": text } })];
    for k in 0..10 {
        ops.push(json!({ "op": "put", "id": format!("s{k}"), "kind": "stats", "body": { "tiles": [{ "id": "a", "label": "A", "value": "1" }] } }));
    }
    t.ok(json!({ "page": "p", "title": "Many", "ops": ops }));
    let ids: Vec<String> = std::iter::once("long".to_string()).chain((0..10).map(|k| format!("s{k}"))).collect();
    let r = t.ok(json!({ "page": "p", "read": ids }));
    inside(&r);
    for id in &ids {
        let given = r.lines().any(|l| l.starts_with(&format!("{{\"id\":\"{id}\"")));
        let named = r.lines().any(|l| l.starts_with(&format!("{id} not shown (")) && l.ends_with(&format!("read [\"{id}\"] alone")));
        assert!(given ^ named, "{id}: given {given}, named {named}\n{r}");
    }
    assert!(r.lines().any(|l| l.starts_with("long not shown (11 KiB)")), "{r}");
}

/// P2-4, by an injected I/O error: `.gone/` fails to list while a create's
/// retry comes. Refused, nothing made; then answered.
#[test]
fn a_create_retried_while_listing_the_deletion_records_fails() {
    let mut t = t();
    let c = make("a", "A");
    let v = base(&t.ok(c.clone()));
    t.ok(delete("a", &v));
    let armed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let on = armed.clone();
    t.restart_with(Box::new(move |step, p| {
        (on.load(std::sync::atomic::Ordering::SeqCst) && step == Step::List && p.ends_with(".gone")).then_some(store::Fault::Errno(5))
    }));
    armed.store(true, std::sync::atomic::Ordering::SeqCst);
    let e = t.call(c.clone()).unwrap_err();
    assert!(e.starts_with("cards_page: the store couldn't be checked before this write (Input/output error"), "{e}");
    assert!(t.page("a").is_none());
    armed.store(false, std::sync::atomic::Ordering::SeqCst);
    let r = t.ok(c);
    assert!(line2(&r).starts_with("already applied · that page was deleted "), "{r}");
    assert!(t.page("a").is_none());
}

/// P2-5: the keeper starts with the first proof, whoever obtains it, and
/// never twice.
#[test]
fn the_keeper_starts_once_with_the_first_proof() {
    let p = Proven { pid: 7, profile: None, generation: 1, boot_id: String::new(), record: "test".into() };
    let mut d = Disc::default();
    assert!(d.prove(p.clone()), "the first proof starts the keeper");
    assert!(!d.prove(p.clone()), "a second keeper");
    assert!(d.proven.is_some() && d.last.is_none());
    let mut d = Disc { last: Some(proof::Found::Pending), ..Disc::default() };
    assert!(d.prove(p));
    assert!(d.last.is_none());
}

/// P2-5: one round of the keeper. A lock another process held is taken
/// once it is free; records past their 30 days go when expiry is due; the
/// parent gone closes the store and frees its lock.
#[test]
fn the_keepers_round() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let mut t = t();
    let parent = Arc::new(AtomicU32::new(1));
    let pp = parent.clone();
    let env = Env {
        clock: Arc::new(t.clock.clone()),
        ppid: Arc::new(move || pp.load(Ordering::SeqCst)),
        version: "test",
        exit_when_orphaned: false,
        lane: false,
    };
    t.pages = None;
    let pages = Pages::proven(t.roots(), None, env, None).unwrap();
    let s = pages.shared.clone();
    t.pages = Some(pages);
    let v = base(&t.ok(make("a", "A")));
    t.ok(delete("a", &v));
    let inc = t.store(|s| s.gone().next().unwrap().inc);
    // Another process holds the lock: not taken; then free: taken.
    let dir = t.tmp.0.join(".synaps-cli");
    s.own.lock().unwrap().store = None;
    let holder = Store::open(&dir, None, Arc::new(t.clock.clone()), None).unwrap();
    assert!(keep_once(&s, Some(1)));
    assert!(s.own.lock().unwrap().store.is_none());
    assert!(s.own.lock().unwrap().busy.as_deref().is_some_and(|b| b.contains("another cards process owns")));
    drop(holder);
    assert!(keep_once(&s, Some(1)));
    assert!(s.own.lock().unwrap().store.is_some(), "a freed lock wasn't taken");
    // Past 30 days, and past the owner's first 15 minutes: removed.
    t.clock.pass(31 * 24 * 60 * MIN);
    assert!(keep_once(&s, Some(1)));
    assert!(t.store(|s| s.gone_of(&inc).is_none()), "expiry didn't run");
    // The parent gone: closed, and the lock free.
    parent.store(2, Ordering::SeqCst);
    assert!(!keep_once(&s, Some(1)));
    assert!(s.own.lock().unwrap().gone);
    assert!(Store::open(&dir, None, Arc::new(t.clock.clone()), None).is_ok());
}

// ── Round 3 (Shady, Round 2 of #19) ───────────────────────────────────────

/// R2-P2-1, Shady's witness: a chat's delete, then the user's restore with
/// the trashed page record unreadable (its mode), or its read failing
/// (EIO). The deletion record keeps the delete's receipt until the
/// revision moves. Once the record reads, the late retry of that delete
/// answers `already applied · restored since`, and the page stays, at r2.
#[test]
fn a_restore_read_failure_keeps_the_delete_fence_until_the_revision_moves() {
    use std::os::unix::fs::PermissionsExt;
    for how in ["mode", "eio"] {
        if how == "mode" && sys::uid() == 0 {
            continue; // Modes must bind, as in the other EACCES tests.
        }
        let mut t = t();
        let root = t.tmp.0.join(".synaps-cli/pages");
        let live = root.join("a/page.json");
        let on = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (o, at) = (on.clone(), live.clone());
        t.restart_with(Box::new(move |step, p| {
            (o.load(std::sync::atomic::Ordering::SeqCst) && step == Step::Read && p == at).then_some(store::Fault::Errno(5))
        }));
        let v = base(&t.ok(make("a", "A")));
        let inc = t.inc("a");
        let d = delete("a", &v);
        t.ok(d.clone());
        let trashed = root.join(".trash").join(inc.to_string()).join("page.json");
        match how {
            "mode" => std::fs::set_permissions(&trashed, std::fs::Permissions::from_mode(0o000)).unwrap(),
            _ => on.store(true, std::sync::atomic::Ordering::SeqCst),
        }
        let restored = t.store(|s| s.restore(&inc));
        assert!(restored.is_ok(), "{how}: committed: {restored:?}");
        let kept = t.store(|s| s.gone_of(&inc).map(|g| (g.state, g.receipts.iter().any(|r| r.did == Did::Delete))));
        assert_eq!(kept, Some((GoneState::Restoring, true)), "{how}: a failed observation discarded the deletion record");
        // While it can't be read, the retry is refused, and deletes nothing.
        let e = t.call(d.clone()).expect_err("a delete while the restore couldn't finish");
        assert!(e.starts_with("cards_page: the store couldn't be checked before this write ("), "{how}: {e}");
        assert!(!e.contains("nothing changed"), "{how}: {e}");
        match how {
            "mode" => std::fs::set_permissions(&live, std::fs::Permissions::from_mode(0o600)).unwrap(),
            _ => on.store(false, std::sync::atomic::Ordering::SeqCst),
        }
        let reply = t.ok(d);
        assert_eq!(line2(&reply), "already applied · restored since", "{how}: {reply}");
        let p = t.page("a").unwrap_or_else(|| panic!("{how}: the late retry deleted the restored page: {reply}"));
        assert_eq!(p.rev, 2, "{how}");
        assert!(t.store(|s| s.gone_of(&inc).is_none()), "{how}");
    }
}

/// R2-P2-1's audit, at the tool: a page whose record can't be read now (an
/// I/O error) isn't called damaged. A change, a delete and a read are each
/// refused with the error, and nothing changes; once it reads, the same
/// change applies.
#[test]
fn a_page_that_cant_be_read_now_isnt_called_damaged() {
    let mut t = t();
    let root = t.tmp.0.join(".synaps-cli/pages");
    let on = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (o, at) = (on.clone(), root.join("a/page.json"));
    t.restart_with(Box::new(move |step, p| {
        (o.load(std::sync::atomic::Ordering::SeqCst) && step == Step::Read && p == at).then_some(store::Fault::Errno(5))
    }));
    let v = base(&t.ok(make("a", "A")));
    on.store(true, std::sync::atomic::Ordering::SeqCst);
    for call in [retitle("a", &v, "A2"), delete("a", &v)] {
        let e = t.call(call.clone()).expect_err("a call on a record that couldn't be read");
        assert!(e.starts_with("cards_page: couldn't read page a (Input/output error (os error 5) on /"), "{call}: {e}");
        assert!(e.ends_with("); nothing changed"), "{call}: {e}");
    }
    // The read is the one every reader shares, in §1.4's words (R2a.1b).
    let e = t.call(json!({ "page": "a", "read": true })).expect_err("a read of a record that couldn't be read");
    assert!(e.starts_with("cards_page: couldn't read a (Input/output error (os error 5) on /"), "{e}");
    assert!(e.ends_with("); nothing was read. The store tries again within a few seconds; read it again then"), "{e}");
    on.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(t.page("a").map(|p| (p.rev, p.title)), Some((1, "A".to_string())));
    assert!(t.ok(retitle("a", &v, "A2")).starts_with("ok a r2 base="));
}

/// R2-P3-1: an attempt publishes its proof under `disc`, lets it go, and
/// only then takes `own`, so a call can come between. Paused there: a call
/// sees the proof and opens the store; then, in the second schedule,
/// another finds the parent gone and closes pages for good. Let go, the
/// attempt opens nothing: no second open beside the store held, and no
/// store after the closing. (`&&` in `publish`; `||` would do both.)
#[test]
fn a_call_between_a_proof_and_its_store_is_left_as_it_left_it() {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc;
    for close in [false, true] {
        let mut t = t();
        t.pages = None;
        let parent = Arc::new(AtomicU32::new(1));
        let pp = parent.clone();
        let env = Env {
            clock: Arc::new(t.clock.clone()),
            ppid: Arc::new(move || pp.load(Ordering::SeqCst)),
            version: "test",
            exit_when_orphaned: false,
            lane: false,
        };
        let shared = Arc::new(Shared::new(t.roots(), env, Disc { running: true, ..Disc::default() }, Own::default()));
        t.pages = Some(Pages { shared: shared.clone(), closed: None, started: true, rate: Rate::default() });
        let (paused, at_pause) = mpsc::channel();
        let (go, wait) = mpsc::channel::<()>();
        *shared.probe.between.lock().unwrap() = Some(Box::new(move || {
            paused.send(()).unwrap();
            wait.recv().unwrap();
        }));
        let s = shared.clone();
        let proven = Proven { pid: 1, profile: None, generation: 1, boot_id: String::new(), record: "test".into() };
        let attempt = std::thread::spawn(move || publish(&s, Ok(proven)));
        at_pause.recv_timeout(Duration::from_secs(10)).expect("the attempt reached its pause");
        // Between: a call sees the proof and opens the store.
        let v = base(&t.ok(make("a", "A")));
        assert_eq!(shared.probe.opens.load(Ordering::SeqCst), 1, "close {close}");
        if close {
            // Then the parent goes: the next call closes pages for good.
            parent.store(2, Ordering::SeqCst);
            assert_eq!(t.call(retitle("a", &v, "A2")).unwrap_err(), GONE_PARENT);
            let own = shared.own.lock().unwrap();
            assert!(own.gone && own.store.is_none());
        }
        go.send(()).unwrap();
        assert!(attempt.join().unwrap(), "close {close}: the first proof starts the keeper");
        {
            let own = shared.own.lock().unwrap();
            assert_eq!(shared.probe.opens.load(Ordering::SeqCst), 1, "close {close}: the attempt opened the store again");
            assert_eq!((own.store.is_some(), own.gone), (!close, close), "close {close}");
            assert!(own.busy.is_none(), "close {close}: {:?}", own.busy);
        }
        if close {
            assert_eq!(t.call(json!({ "list": true })).unwrap_err(), GONE_PARENT);
            let dir = t.tmp.0.join(".synaps-cli");
            assert!(Store::open(&dir, None, Arc::new(t.clock.clone()), None).is_ok(), "the lock is free");
        } else {
            assert!(t.ok(retitle("a", &v, "A2")).starts_with("ok a r2 base="), "the store the call opened serves");
        }
    }
}

/// R2-P2-1's read of the kept values: the outline says them (`saved:
/// <form>.<field>=<value>`), from `saved.json` read as the page record is.
#[test]
fn the_outline_says_the_kept_values() {
    use cards_spec::page::record::{Kept, Saved};
    let mut t = t();
    t.ok(make("a", "A"));
    let inc = t.inc("a");
    let kept = Kept {
        schema: cards_spec::digest::Digest::parse("0123456789abcdef").unwrap(),
        n: 1,
        values: [("limit".to_string(), json!("7"))].into(),
        at_ms: WALL0,
    };
    let saved = Saved { inc, sgen: 1, forms: [("f".to_string(), kept)].into() };
    t.store(|s| s.save(&PageId::parse("a").unwrap(), &saved).unwrap());
    let r = t.ok(json!({ "page": "a", "read": true }));
    assert!(r.lines().any(|l| l == "saved: f.limit=\"7\""), "{r}");
}

/// `removed for good` is said from a marker only (§1.10): a record left
/// `purging` (its files may still be there) has its own words, should a
/// path ever meet it without the check that finishes it first. Here the
/// helpers are called as no admitted call can: on the store as F left it.
#[test]
fn a_record_purging_is_never_said_removed() {
    let mut t = t();
    let c = make("a", "A");
    let v = base(&t.ok(c.clone()));
    let d = delete("a", &v);
    t.ok(d.clone());
    let inc = t.store(|s| s.gone().next().unwrap().inc);
    let r = t.store(|s| {
        s.set_hook(Box::new(|step, p| {
            (step == Step::Remove && p.to_string_lossy().contains("/.trash/")).then_some(store::Fault::Errno(5))
        }));
        s.purge(&inc)
    });
    assert!(matches!(r, Ok(Purged::Unfinished { .. })), "{r:?}");
    let (roots, env) = (t.roots(), t.env());
    let at =
        Caller { conv: Conv::parse("s1").unwrap(), cwd: t.cwd.clone(), cwd_given: t.cwd.clone(), roots: &roots, env: &env, parent: None };
    let page = |id: &PageId, note: Note, ver: Ver| {
        Envelope::Page {
            page: id.clone(),
            note,
            ver,
            catalog: CATALOG,
            digest: cards_spec::digest::Digest::parse("0123456789abcdef").unwrap(),
        }
        .to_string()
    };
    let (created, retried) = t.store(|s| {
        let call = parse_call(&c, &OFFER).unwrap();
        let Call::Change(ch) = &call else { panic!() };
        let created = at.create(s, ch, &call, page).unwrap();
        let call = parse_call(&d, &OFFER).unwrap();
        let Call::Delete { page: id, base } = &call else { panic!() };
        let retried = match at.incarnation(s, id, *base, call.digest(), true, &page) {
            Ok(Found2::Answer(a)) => a,
            _ => panic!("no answer"),
        };
        (created, retried)
    });
    for r in [&created, &retried] {
        assert_eq!(line2(r), "already applied · that page was deleted 15:02 UTC; its removal for good isn't finished", "{r}");
    }
}

/// §1.3's schedule, which app control's relay shares: at once, at 250 ms,
/// 500 ms and 1 s, then every 2 s to a minute; and the wait for each.
#[test]
fn discovery_times_pages_and_control_share() {
    let t = discovery_times();
    assert_eq!(&t[..6], &[0, 250, 500, 1000, 2000, 4000]);
    assert_eq!((t.len(), t.last()), (34, Some(&60_000)));
    let start = Instant::now();
    sleep_until(start, 60);
    assert!(start.elapsed() >= Duration::from_millis(60));
    let before = Instant::now();
    sleep_until(start, 0);
    assert!(before.elapsed() < Duration::from_millis(30), "a time past is no wait");
}
