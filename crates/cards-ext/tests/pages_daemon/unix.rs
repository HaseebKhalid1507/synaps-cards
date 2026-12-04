//! The cases, the parent they run under, and the listener process.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const EXE: &str = env!("CARGO_BIN_EXE_cards-ext");
const SESSION: &str = "20261204-102700-a06f";

fn root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn fixture(rel: &str) -> String {
    fs::read_to_string(root().join("fixtures/pages").join(rel)).unwrap()
}

pub fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("daemon") => return daemon(Path::new(&args[2])),
        Some("listener") => return listener(Path::new(&args[2]), &args[3]),
        Some("hold") => return std::thread::sleep(Duration::from_secs(20)),
        _ => {}
    }
    let filters: Vec<&String> = args.iter().skip(1).filter(|a| !a.starts_with('-')).collect();
    let wanted = |n: &&str| filters.is_empty() || filters.iter().any(|f| n.contains(f.as_str()));
    let mut cases: Vec<(&str, fn())> = CASES.iter().copied().filter(|(n, _)| wanted(n)).collect();
    let heavy: Vec<(&str, fn())> = HEAVY.iter().copied().filter(|(n, _)| wanted(n)).collect();
    // A case that can't run here is said to be skipped, and isn't counted
    // as run (Shady, Round 2, P2-9).
    let mut skipped = Vec::new();
    if std::env::var_os("CARDS_PINNED_DAEMON").is_none() && cases.iter().any(|(n, _)| *n == "pinned_daemon") {
        cases.retain(|(n, _)| *n != "pinned_daemon");
        skipped.push(("pinned_daemon", "CARDS_PINNED_DAEMON names no binary"));
    }
    println!("running {} cases together, then {} alone; {} skipped", cases.len(), heavy.len(), skipped.len());
    for (name, why) in &skipped {
        println!("case {name} ... skipped ({why})");
    }
    // Each case's time is its own, measured in its thread.
    let timed = |f: fn()| {
        move || {
            let t = Instant::now();
            let ok = std::panic::catch_unwind(f).is_ok();
            (ok, t.elapsed())
        }
    };
    let handles: Vec<_> =
        cases.into_iter().map(|(name, f)| (name, std::thread::Builder::new().name(name.into()).spawn(timed(f)).unwrap())).collect();
    let mut failed = Vec::new();
    let mut done = |name: &'static str, (ok, took): (bool, Duration)| {
        println!("case {name} ... {} ({:.1} s)", if ok { "ok" } else { "FAILED" }, took.as_secs_f64());
        if !ok {
            failed.push(name);
        }
    };
    for (name, h) in handles {
        done(name, h.join().unwrap_or((false, Duration::ZERO)));
    }
    // The ones that read many megabytes in the attempt's 2 s, alone.
    for (name, f) in heavy {
        done(name, std::thread::spawn(timed(f)).join().unwrap_or((false, Duration::ZERO)));
    }
    if !failed.is_empty() {
        println!("failed: {failed:?}");
        std::process::exit(101);
    }
    println!("test result: ok");
}

// ── The setups ────────────────────────────────────────────────────────────

/// A home of its own, with `<base>/plugins/cards` the plugin's folder.
struct Home {
    dir: PathBuf,
}

impl Home {
    fn new(name: &str) -> Home {
        let dir = std::env::temp_dir().join(format!("cards-pages-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dir = fs::canonicalize(&dir).unwrap();
        let h = Home { dir };
        for d in [h.base(), h.run(), h.base().join("plugins/cards"), h.project()] {
            fs::create_dir_all(&d).unwrap();
        }
        fs::set_permissions(h.run(), fs::Permissions::from_mode(0o700)).unwrap();
        h
    }

    fn base(&self) -> PathBuf {
        self.dir.join(".synaps-cli")
    }

    fn run(&self) -> PathBuf {
        self.base().join("run")
    }

    fn plugin(&self) -> String {
        self.base().join("plugins/cards").to_string_lossy().into_owned()
    }

    fn project(&self) -> PathBuf {
        self.dir.join("Projects/x")
    }

    fn cwd(&self) -> String {
        self.project().to_string_lossy().into_owned()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

/// A record the parent writes: `pid: None` is the parent's own pid.
fn record(dir: &Path, stem: &str, profile: Option<&str>, answer: &str) -> Value {
    json!({ "dir": dir, "stem": stem, "profile": profile, "answer": answer, "generation": 1, "protocol": 3, "at_ms": 0 })
}

fn plan(home: &Home, records: Vec<Value>, steps: Vec<Value>) -> Value {
    json!({ "home": home.dir, "plugin_root": home.plugin(), "records": records, "steps": steps, "out": home.dir.join("events.jsonl") })
}

fn call(input: Value, cwd: &str) -> Value {
    json!({ "call": 0, "input": input, "cwd": cwd })
}

fn make(id: &str) -> Value {
    json!({ "page": id, "title": "Notes", "ops": [{ "op": "put", "id": "m", "kind": "markdown", "body": { "text": "hi" } }] })
}

/// Run the parent on a plan to its end: the events it logged.
fn run(plan: &Value) -> Vec<Value> {
    let path = PathBuf::from(plan["home"].as_str().unwrap()).join("plan.json");
    fs::write(&path, plan.to_string()).unwrap();
    let _ = fs::remove_file(plan["out"].as_str().unwrap());
    let me = std::env::current_exe().unwrap();
    let mut child = Command::new(me).arg("daemon").arg(&path).stdin(Stdio::null()).spawn().unwrap();
    let start = Instant::now();
    loop {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(150), "the parent didn't finish");
        std::thread::sleep(Duration::from_millis(20));
    }
    events(plan)
}

fn events(plan: &Value) -> Vec<Value> {
    let out = fs::read_to_string(plan["out"].as_str().unwrap()).unwrap_or_default();
    // A line a listener thread was writing as the parent exited is cut: it
    // is the last, and only a hello's.
    out.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

fn calls(ev: &[Value]) -> Vec<&Value> {
    ev.iter().filter(|e| e["ev"] == "call").collect()
}

fn text(e: &Value) -> &str {
    e["text"].as_str().unwrap()
}

fn ok(e: &Value) -> bool {
    e["ok"] == true
}

/// Everything under a folder: path, inode, size, mode, mtime and bytes.
/// A file's inode, size, mode, mtime (s, ns) and bytes.
type Seen = BTreeMap<String, (u64, u64, u32, i64, i64, Vec<u8>)>;

fn snapshot(dir: &Path) -> Seen {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            let m = fs::symlink_metadata(&p).unwrap();
            let bytes = if m.is_file() { fs::read(&p).unwrap() } else { Vec::new() };
            out.insert(
                p.strip_prefix(dir).unwrap().to_string_lossy().into_owned(),
                (m.ino(), m.size(), m.mode(), m.mtime(), m.mtime_nsec(), bytes),
            );
            if m.is_dir() {
                stack.push(p);
            }
        }
    }
    out
}

/// A profile's store as a stale daemon's would be: a page, a lock.
fn stale_store(home: &Home, profile: &str) -> PathBuf {
    let pages = home.base().join(profile).join("pages");
    fs::create_dir_all(pages.join("old-page/data")).unwrap();
    for d in [home.base().join(profile), pages.clone(), pages.join("old-page"), pages.join("old-page/data")] {
        fs::set_permissions(&d, fs::Permissions::from_mode(0o700)).unwrap();
    }
    fs::write(
        pages.join("store.json"),
        json!({ "format": 1, "store": "st-00112233445566778899aabbccddeeff", "profile": profile, "created_ms": 1 }).to_string(),
    )
    .unwrap();
    fs::write(pages.join(".lock"), "").unwrap();
    fs::write(pages.join("old-page/page.json"), "{\"not\":\"read\"}").unwrap();
    pages
}

/// The stale store is byte for byte and inode for inode as it was, and
/// its lock can be taken.
fn untouched(pages: &Path, before: &Seen) {
    assert_eq!(&snapshot(pages), before, "the stale profile's store changed");
    let lock = File::open(pages.join(".lock")).unwrap();
    lock.try_lock().expect("the stale store's lock is free");
}

fn closed(e: &Value, why: &str) {
    assert!(!ok(e), "{e}");
    let t = text(e);
    assert!(t.starts_with("cards_page: pages need"), "{t}");
    assert!(t.contains(why), "{t:?} doesn't say {why:?}");
    assert!(t.ends_with("Nothing was made"), "{t}");
}

// ── The cases ─────────────────────────────────────────────────────────────

const CASES: &[(&str, fn())] = &[
    ("off_is_todays_initialize_byte_for_byte", off_is_todays_initialize_byte_for_byte),
    ("no_home_no_tool", no_home_no_tool),
    ("default_profile", default_profile),
    ("named_profile", named_profile),
    ("moved_base", moved_base),
    ("moved_run_folder", moved_run_folder),
    ("moved_base_and_run_folder", moved_base_and_run_folder),
    ("moved_base_default_run_folder", moved_base_default_run_folder),
    ("project_copy_without_users", project_copy_without_users),
    ("project_copy_beside_users", project_copy_beside_users),
    ("users_copy_through_a_link", users_copy_through_a_link),
    ("no_record_at_all", no_record_at_all),
    ("two_cards_processes_one_store", two_cards_processes_one_store),
    ("the_lane_after_the_proof_and_the_store", the_lane_after_the_proof_and_the_store),
    ("a_profiles_lane", a_profiles_lane),
    ("a_second_cards_process_and_a_cold_restart", a_second_cards_process_and_a_cold_restart),
    ("two_cards_processes_discover_together", two_cards_processes_discover_together),
    ("reused_pid_alone", reused_pid_alone),
    ("reused_pid_beside_the_parents", reused_pid_beside_the_parents),
    ("parents_record_late_8s", parents_record_late_8s),
    ("parents_record_late_70s", parents_record_late_70s),
    ("late_proof_then_the_parent_gone", late_proof_then_the_parent_gone),
    ("late_proof_then_the_lock_freed", late_proof_then_the_lock_freed),
    ("the_owner_takes_the_store_at_the_proof", the_owner_takes_the_store_at_the_proof),
    ("moved_run_folder_dead_record_closed_for_good", moved_run_folder_dead_record_closed_for_good),
    ("another_daemon_answers", another_daemon_answers),
    ("welcome_a_generation_on_then_next_attempt", welcome_a_generation_on_then_next_attempt),
    ("listener_not_the_parent", listener_not_the_parent),
    ("unknown_protocol", unknown_protocol),
    ("initialize_never_waits", initialize_never_waits),
    ("parent_gone_after_the_proof", parent_gone_after_the_proof),
    ("in_process", in_process),
    ("hello_is_the_fixture", hello_is_the_fixture),
    ("pinned_daemon", pinned_daemon),
];

const HEAVY: &[(&str, fn())] = &[
    ("welcome_of_5000_sessions_in_bounded_memory", welcome_of_5000_sessions_in_bounded_memory),
    ("welcome_over_the_frame_limit", welcome_over_the_frame_limit),
];

/// With `pages` off, `initialize` is main's (7a63f79), byte for byte:
/// absent, false or "off", with blocks on or off.
fn off_is_todays_initialize_byte_for_byte() {
    let want: Value = serde_json::from_str(&fixture("initialize-off.json")).unwrap();
    let home = Home::new("off");
    for (name, config) in
        [("default", json!({})), ("default", json!({ "pages": false })), ("blocks", json!({ "blocks": true, "pages": "off" }))]
    {
        let mut c = Ext::spawn(&home, Some(&home.dir));
        let raw = c.request_raw("initialize", init_params(&home.plugin(), config));
        assert_eq!(raw, want[name].as_str().unwrap(), "{name}");
    }
    assert!(!home.base().join("pages").exists());
}

/// No `HOME`: the tool isn't declared (check 1).
fn no_home_no_tool() {
    let home = Home::new("nohome");
    let mut c = Ext::spawn(&home, None);
    let raw = c.request_raw("initialize", init_params(&home.plugin(), json!({ "pages": true })));
    let v: Value = serde_json::from_str(&raw).unwrap();
    let names: Vec<&str> = v["result"]["capabilities"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["ui"]);
}

fn default_profile() {
    let home = Home::new("default");
    let cwd = home.cwd();
    let ev = run(&plan(&home, vec![record(&home.run(), "daemon", None, "welcome")], vec![json!({ "init": 0 }), call(make("notes"), &cwd)]));
    let c = calls(&ev);
    assert!(ok(c[0]), "{}", c[0]);
    assert!(text(c[0]).starts_with("ok notes r1 base="), "{}", text(c[0]));
    assert!(home.base().join("pages/notes/page.json").is_file());
    let m = fs::metadata(home.base().join("pages")).unwrap();
    assert_eq!(m.mode() & 0o777, 0o700);
    assert_eq!(fs::metadata(home.base().join("pages/notes/page.json")).unwrap().mode() & 0o777, 0o600);
}

fn named_profile() {
    let home = Home::new("named");
    let cwd = home.cwd();
    let ev = run(&plan(
        &home,
        vec![record(&home.run(), "daemon-work", Some("work"), "welcome")],
        vec![json!({ "init": 0 }), call(make("notes"), &cwd)],
    ));
    assert!(ok(calls(&ev)[0]), "{}", calls(&ev)[0]);
    assert!(home.base().join("work/pages/notes/page.json").is_file());
    assert!(!home.base().join("pages").exists());
}

fn check2_moved(home: &Home) -> Value {
    let moved = home.dir.join("data/synaps/plugins/cards");
    fs::create_dir_all(&moved).unwrap();
    json!(moved)
}

fn moved_base() {
    let home = Home::new("movedbase");
    let mut p = plan(&home, vec![], vec![json!({ "init": 0 }), call(make("notes"), &home.cwd())]);
    let moved_run = home.dir.join("data/synaps/run");
    fs::create_dir_all(&moved_run).unwrap();
    fs::set_permissions(&moved_run, fs::Permissions::from_mode(0o700)).unwrap();
    p["records"] = json!([record(&moved_run, "daemon", None, "welcome")]);
    p["plugin_root"] = check2_moved(&home);
    let ev = run(&p);
    closed(calls(&ev)[0], "This one loads its plugins from ~/data/synaps/plugins, not ~/.synaps-cli/plugins");
    assert!(!home.base().join("pages").exists());
}

fn moved_run_folder() {
    let home = Home::new("movedrun");
    let moved_run = home.dir.join("xdg/synaps");
    fs::create_dir_all(&moved_run).unwrap();
    fs::set_permissions(&moved_run, fs::Permissions::from_mode(0o700)).unwrap();
    let ev = run(&plan(
        &home,
        vec![record(&moved_run, "daemon", None, "welcome")],
        vec![json!({ "init": 0 }), call(make("notes"), &home.cwd())],
    ));
    closed(calls(&ev)[0], "no record in ~/.synaps-cli/run names this one");
    assert!(!home.base().join("pages").exists());
}

fn moved_base_and_run_folder() {
    let home = Home::new("movedboth");
    let moved_run = home.dir.join("data/synaps/run");
    fs::create_dir_all(&moved_run).unwrap();
    fs::set_permissions(&moved_run, fs::Permissions::from_mode(0o700)).unwrap();
    let mut p =
        plan(&home, vec![record(&moved_run, "daemon", None, "welcome")], vec![json!({ "init": 0 }), call(make("notes"), &home.cwd())]);
    p["plugin_root"] = check2_moved(&home);
    let ev = run(&p);
    closed(calls(&ev)[0], "loads its plugins from ~/data/synaps/plugins");
    assert!(!home.base().join("pages").exists());
}

/// A moved base, its run folder pointed back at the default one: the right
/// daemon and the wrong folder for its profiles. Check 2 refuses.
fn moved_base_default_run_folder() {
    let home = Home::new("movedbasedefrun");
    let mut p =
        plan(&home, vec![record(&home.run(), "daemon", None, "welcome")], vec![json!({ "init": 0 }), call(make("notes"), &home.cwd())]);
    p["plugin_root"] = check2_moved(&home);
    let ev = run(&p);
    closed(calls(&ev)[0], "loads its plugins from ~/data/synaps/plugins");
    assert!(!home.base().join("pages").exists());
}

fn project_copy(beside: bool) {
    let home = Home::new(if beside { "projbeside" } else { "projalone" });
    let copy = home.project().join(".synaps/plugins/cards");
    fs::create_dir_all(&copy).unwrap();
    if !beside {
        fs::remove_dir_all(home.base().join("plugins/cards")).unwrap();
    }
    let mut p =
        plan(&home, vec![record(&home.run(), "daemon", None, "welcome")], vec![json!({ "init": 0 }), call(make("notes"), &home.cwd())]);
    p["plugin_root"] = json!(copy);
    let ev = run(&p);
    let e = calls(&ev)[0];
    assert!(!ok(e));
    assert_eq!(
        text(e),
        "cards_page: pages need the cards installed for the user (~/.synaps-cli/plugins/cards). This chat runs a project's copy, \
         ~/Projects/x/.synaps/plugins/cards, and that copy takes the user's place while it is there. Nothing was made"
    );
    assert!(!home.base().join("pages").exists());
}

fn project_copy_without_users() {
    project_copy(false)
}

fn project_copy_beside_users() {
    project_copy(true)
}

/// `<base>/plugins/cards` a link to a checkout: the text is compared, not
/// where it leads.
fn users_copy_through_a_link() {
    let home = Home::new("link");
    let checkout = home.dir.join("src/synaps-cards");
    fs::create_dir_all(&checkout).unwrap();
    fs::remove_dir_all(home.base().join("plugins/cards")).unwrap();
    std::os::unix::fs::symlink(&checkout, home.base().join("plugins/cards")).unwrap();
    let ev = run(&plan(
        &home,
        vec![record(&home.run(), "daemon", None, "welcome")],
        vec![json!({ "init": 0 }), call(make("notes"), &home.cwd())],
    ));
    assert!(ok(calls(&ev)[0]), "{}", calls(&ev)[0]);
    // And the resolved path, given as the plugin root, isn't the base's.
    let mut p =
        plan(&home, vec![record(&home.run(), "daemon", None, "welcome")], vec![json!({ "init": 0 }), call(make("other"), &home.cwd())]);
    p["plugin_root"] = json!(checkout);
    let ev = run(&p);
    closed(calls(&ev)[0], "loads its plugins from ~/src");
}

fn no_record_at_all() {
    let home = Home::new("norecord");
    let ev = run(&plan(&home, vec![], vec![json!({ "init": 0 }), call(make("notes"), &home.cwd())]));
    closed(calls(&ev)[0], "no record in ~/.synaps-cli/run names this one");
    assert!(!home.base().join("pages").exists());
}

/// Two cards processes on one store: the second writes nothing and says
/// who owns it. Once the first is killed, the second's keeper takes the
/// lock with no call to prompt it, and its next call makes the page at
/// r1. The first owns the store before the second starts (its call made
/// it), so which owns it isn't a race of two discoveries (CI at 352271b:
/// the second's won). That race's interleavings are forced by the store's
/// first-open tests; `two_cards_processes_discover_together` only checks,
/// end to end, that two discoveries close together leave one owner.
///
/// The timing, as it is (Shady, Round 3): the lock is read 5.6 s after the
/// kill, a keeper round (5 s) and 0.6 s. That bounds the takeover by
/// 5.6 s, not by exactly 5 s.
fn two_cards_processes_one_store() {
    let home = Home::new("two");
    let cwd = home.cwd();
    let lock = home.base().join("pages/.lock");
    let ev = run(&plan(
        &home,
        vec![record(&home.run(), "daemon", None, "welcome")],
        vec![
            json!({ "spawn": 1 }),
            json!({ "init": 0 }),
            call(make("one"), &cwd),
            json!({ "init": 1 }),
            json!({ "call": 1, "input": make("two"), "cwd": cwd }),
            json!({ "kill": 0 }),
            json!({ "sleep": 5600 }),
            json!({ "read": lock }),
            json!({ "call": 1, "input": make("two"), "cwd": cwd }),
        ],
    ));
    let c = calls(&ev);
    let pid = |k: u64| ev.iter().find(|e| e["ev"] == "pid" && e["child"] == k).unwrap()["pid"].as_u64().unwrap();
    let first_pid = pid(0);
    assert!(ok(c[0]), "{}", c[0]);
    assert_eq!(text(c[1]), format!("cards_page: another cards process owns this profile's pages (pid {first_pid})"));
    // The keeper's takeover, before any call of the second's after the kill.
    let read = ev.iter().find(|e| e["ev"] == "read").unwrap()["text"].as_str().unwrap().trim().to_string();
    assert_eq!(read, pid(1).to_string(), "the second didn't take the lock within 5.6 s of the kill");
    // Nothing was written then: the takeover's call makes it, at r1.
    assert!(ok(c[2]), "{}", c[2]);
    assert!(text(c[2]).starts_with("ok two r1 base="), "{}", text(c[2]));
    assert!(!text(c[2]).contains("already applied"), "{}", text(c[2]));
}

fn lanes(ev: &[Value]) -> Vec<&Value> {
    ev.iter().filter(|e| e["ev"] == "lane").collect()
}

fn exists(ev: &[Value]) -> Vec<bool> {
    ev.iter().filter(|e| e["ev"] == "exists").map(|e| e["is"].as_bool().unwrap()).collect()
}

/// R2a (§7.2, §1.3): nothing is bound before the parent is proven; once it
/// is, the lane is served, after the store's lock is held and the check
/// has run, and `info` names the proven daemon, its profile, this host and
/// the store. Under a cleared environment, as every case here.
fn the_lane_after_the_proof_and_the_store() {
    let home = Home::new("laneproof");
    let sock = home.run().join("synaps-pages.sock");
    let mut own = record(&home.run(), "daemon", None, "welcome");
    own["at_ms"] = json!(4000);
    let ask = json!([{ "method": "info" }, { "method": "pages.index" }]);
    let ev = run(&plan(
        &home,
        vec![own],
        vec![
            json!({ "init": 0 }),
            json!({ "at": 2500 }),
            json!({ "exists": sock }),
            json!({ "exists": home.base().join("pages") }),
            json!({ "at": 7500 }),
            json!({ "exists": sock }),
            json!({ "read": home.base().join("pages/.lock") }),
            json!({ "lane": sock, "ask": ask }),
            call(make("notes"), &home.cwd()),
            json!({ "lane": sock, "ask": [{ "method": "pages.index" }] }),
            json!({ "exit": true }),
        ],
    ));
    assert_eq!(exists(&ev), [false, false, true], "bound before the proof, or not after it");
    let parent = ev.iter().find(|e| e["ev"] == "parent").unwrap()["pid"].as_u64().unwrap();
    let kid = ev.iter().find(|e| e["ev"] == "pid").unwrap()["pid"].as_u64().unwrap();
    let lock = ev.iter().find(|e| e["ev"] == "read").unwrap()["text"].as_str().unwrap().trim().to_string();
    assert_eq!(lock, kid.to_string(), "served before the store's lock was held");
    let l = lanes(&ev);
    let info = &l[0]["replies"][0]["result"];
    assert_eq!(info["service"], "synaps-pages", "{}", l[0]);
    assert_eq!(info["daemon"]["pid"], json!(parent));
    assert_eq!(info["profile"], Value::Null);
    let host = fs::read_to_string("/proc/sys/kernel/hostname").map(|h| h.trim().to_string()).unwrap_or_default();
    if !host.is_empty() {
        assert_eq!(info["host"], json!(host));
    }
    let store: Value = serde_json::from_str(&fs::read_to_string(home.base().join("pages/store.json")).unwrap()).unwrap();
    assert_eq!(info["store"], store["store"]);
    assert_eq!(l[0]["replies"][1]["result"]["pages"], json!([]));
    let rows = &l[1]["replies"][0]["result"]["pages"];
    assert_eq!(rows[0]["id"], "notes", "{}", l[1]);
    // The parent gone: the owner stops, and takes its socket with it.
    let start = Instant::now();
    while fs::symlink_metadata(&sock).is_ok() {
        assert!(start.elapsed() < Duration::from_secs(8), "the socket outlived its daemon");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A profile's daemon: its own socket's name, and `info` says the profile.
/// (A desk attached to another profile's daemon sees the mismatch.)
fn a_profiles_lane() {
    let home = Home::new("laneprofile");
    let sock = home.run().join("synaps-pages-work.sock");
    let ev = run(&plan(
        &home,
        vec![record(&home.run(), "daemon-work", Some("work"), "welcome")],
        vec![json!({ "init": 0 }), call(make("notes"), &home.cwd()), json!({ "lane": sock, "ask": [{ "method": "info" }] })],
    ));
    let l = lanes(&ev);
    assert_eq!(l[0]["replies"][0]["result"]["profile"], "work", "{}", l[0]);
    assert!(!home.run().join("synaps-pages.sock").exists());
}

/// §9.8: a second cards process on the same store binds nothing (it
/// doesn't own the store); a cold restart: the owner killed (its socket
/// left behind), the second takes the store and serves under a new
/// `boot`, the stale socket replaced, and a `wait` from the old boot
/// answers `reset` at once.
fn a_second_cards_process_and_a_cold_restart() {
    let home = Home::new("lanetwo");
    let cwd = home.cwd();
    let sock = home.run().join("synaps-pages.sock");
    let ev = run(&plan(
        &home,
        vec![record(&home.run(), "daemon", None, "welcome")],
        vec![
            json!({ "spawn": 1 }),
            json!({ "init": 0 }),
            call(make("one"), &cwd),
            json!({ "init": 1 }),
            json!({ "sleep": 1500 }),
            json!({ "lane": sock, "ask": [{ "method": "info" }, { "method": "pages.index" }] }),
            json!({ "read": home.run().join("synaps-pages.sock.lock") }),
            json!({ "kill": 0 }),
            json!({ "exists": sock }),
            json!({ "sleep": 5600 }),
            json!({ "lane": sock, "ask": [{ "method": "info" }, { "method": "pages.index" }] }),
        ],
    ));
    let l = lanes(&ev);
    let (b0, b1) = (&l[0]["replies"][0]["result"]["boot"], &l[1]["replies"][0]["result"]["boot"]);
    assert!(b0.is_string() && b1.is_string(), "{} / {}", l[0], l[1]);
    assert_ne!(b0, b1, "a cold restart kept its boot");
    assert_eq!(l[0]["replies"][0]["result"]["store"], l[1]["replies"][0]["result"]["store"]);
    assert_eq!(exists(&ev), [true], "the killed owner's socket wasn't left to replace");
    let rows = &l[1]["replies"][1]["result"]["pages"];
    assert_eq!(rows[0]["id"], "one");
    // From the old boot: reset, at once.
    let seq = &l[0]["replies"][1]["result"]["seq"];
    let ev2 = run(&plan(
        &home,
        vec![record(&home.run(), "daemon", None, "welcome")],
        vec![
            json!({ "init": 0 }),
            json!({ "sleep": 1500 }),
            json!({ "lane": sock, "ask": [{ "method": "pages.wait", "params": { "since": { "boot": b0, "seq": seq }, "timeout_ms": 20_000 } }] }),
        ],
    ));
    let w = &lanes(&ev2)[0]["replies"][0]["result"];
    assert_eq!(w["reset"], true, "{w}");
}

/// Two cards processes on a profile with no store, both running before
/// either is initialized. They're initialized one after the other, with
/// no barrier: the first's `initialize` is answered, and its discovery
/// begun in the background, before the second's is sent. So the two first
/// opens may overlap, but nothing makes them, and the first has a head
/// start. This isn't deterministic concurrent-start coverage (Shady, on
/// #20): the store's first-open tests force each interleaving
/// (`a_competing_creation_after_each_absence_...`). What this checks, end
/// to end, is that whichever wins, exactly one owns the store: one call
/// makes its page, the other's is refused naming the winner's pid, the
/// lock names it, and there is one store with that one page.
fn two_cards_processes_discover_together() {
    let home = Home::new("together");
    let cwd = home.cwd();
    let pages = home.base().join("pages");
    let ev = run(&plan(
        &home,
        vec![record(&home.run(), "daemon", None, "welcome")],
        vec![
            json!({ "spawn": 1 }),
            json!({ "init": 0 }),
            json!({ "init": 1 }),
            call(make("one"), &cwd),
            json!({ "call": 1, "input": make("two"), "cwd": cwd }),
            json!({ "read": pages.join(".lock") }),
        ],
    ));
    let c = calls(&ev);
    let pid = |k: u64| ev.iter().find(|e| e["ev"] == "pid" && e["child"] == k).unwrap()["pid"].as_u64().unwrap();
    let busy = |p: u64| format!("cards_page: another cards process owns this profile's pages (pid {p})");
    let (owner, made) = match (ok(c[0]), ok(c[1])) {
        (true, false) => {
            assert_eq!(text(c[1]), busy(pid(0)));
            (pid(0), "one")
        }
        (false, true) => {
            assert_eq!(text(c[0]), busy(pid(1)));
            (pid(1), "two")
        }
        _ => panic!("not exactly one owner: {} / {}", c[0], c[1]),
    };
    println!("two_cards_processes_discover_together: the {} child owns the store", if made == "one" { "first" } else { "second" });
    let read = ev.iter().find(|e| e["ev"] == "read").unwrap()["text"].as_str().unwrap().trim().to_string();
    assert_eq!(read, owner.to_string());
    let mut names: Vec<String> = fs::read_dir(&pages).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert!(names.contains(&"store.json".to_string()) && names.contains(&made.to_string()), "{names:?}");
    assert!(!names.iter().any(|n| n == if made == "one" { "two" } else { "one" } || n.contains(".tmp.")), "{names:?}");
}

/// Proof case 1, alone: a dead daemon's record of another profile names
/// the parent's pid. Closed, and nothing of that profile's store touched.
fn reused_pid_alone() {
    let home = Home::new("reusedalone");
    let stale = stale_store(&home, "old");
    let before = snapshot(&stale);
    let ev = run(&plan(
        &home,
        vec![record(&home.run(), "daemon-old", Some("old"), "none")],
        vec![json!({ "init": 0 }), call(make("notes"), &home.cwd())],
    ));
    closed(calls(&ev)[0], "daemon-old.json names this process, but nothing answers on daemon-old.sock. That record is a dead daemon's");
    untouched(&stale, &before);
    assert!(!home.base().join("pages").exists());
}

/// Proof case 1, beside the parent's own: the parent's is proven, and its
/// store is the one opened.
fn reused_pid_beside_the_parents() {
    let home = Home::new("reusedbeside");
    let stale = stale_store(&home, "old");
    let before = snapshot(&stale);
    let ev = run(&plan(
        &home,
        vec![record(&home.run(), "daemon-old", Some("old"), "none"), record(&home.run(), "daemon", None, "welcome")],
        vec![json!({ "init": 0 }), call(make("notes"), &home.cwd())],
    ));
    assert!(ok(calls(&ev)[0]), "{}", calls(&ev)[0]);
    assert!(home.base().join("pages/notes").is_dir());
    untouched(&stale, &before);
}

/// Proof case 2: that dead record, and the parent's own only after `at`.
fn late(name: &str, at_ms: u64) {
    let home = Home::new(name);
    let stale = stale_store(&home, "old");
    let before = snapshot(&stale);
    let mut own = record(&home.run(), "daemon", None, "welcome");
    own["at_ms"] = json!(at_ms);
    let cwd = home.cwd();
    let ev = run(&plan(
        &home,
        vec![record(&home.run(), "daemon-old", Some("old"), "none"), own],
        vec![
            json!({ "init": 0 }),
            json!({ "at": 1000 }),
            call(make("early"), &cwd),
            json!({ "at": at_ms + 1500 }),
            call(make("late"), &cwd),
        ],
    ));
    let c = calls(&ev);
    closed(c[0], "daemon-old.json names this process");
    untouched(&stale, &before);
    assert!(ok(c[1]), "{}", c[1]);
    assert!(home.base().join("pages/late").is_dir());
    assert!(!home.base().join("pages/early").exists());
    untouched(&stale, &before);
}

fn parents_record_late_8s() {
    late("late8", 8000)
}

/// Past discovery's minute: proven at the next call.
fn parents_record_late_70s() {
    late("late70", 70_000)
}

/// P2-5: proven by a call past discovery's minute, then the parent gone.
/// The keeper started with that proof: the owner stops, frees the lock and
/// exits within its 5 s, as it does when discovery proves it.
fn late_proof_then_the_parent_gone() {
    let home = Home::new("lateorphan");
    let mut own = record(&home.run(), "daemon", None, "welcome");
    own["at_ms"] = json!(70_000);
    let cwd = home.cwd();
    let ev = run(&plan(
        &home,
        vec![own],
        vec![json!({ "init": 0 }), json!({ "at": 71_500 }), call(make("late"), &cwd), json!({ "exit": true })],
    ));
    assert!(ok(calls(&ev)[0]), "{}", calls(&ev)[0]);
    let pid = ev.iter().find(|e| e["ev"] == "pid").unwrap()["pid"].as_u64().unwrap();
    let start = Instant::now();
    let alive = || Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().unwrap().success();
    while alive() {
        assert!(start.elapsed() < Duration::from_secs(8), "cards-ext {pid}, proven late, still runs after its parent left");
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("late_proof_then_the_parent_gone: cards-ext exited {:.1} s after its parent", start.elapsed().as_secs_f64());
    let lock = File::open(home.base().join("pages/.lock")).unwrap();
    lock.try_lock().expect("the lock is free once the owner exits");
}

/// P2-5: proven by a call past discovery's minute while another process
/// holds the store's lock, which it then frees. The keeper takes the store
/// within its 5 s, with no call to prompt it.
fn late_proof_then_the_lock_freed() {
    let home = Home::new("latelock");
    let pages = home.base().join("pages");
    fs::create_dir_all(&pages).unwrap();
    fs::set_permissions(&pages, fs::Permissions::from_mode(0o700)).unwrap();
    let lock = pages.join(".lock");
    let mut own = record(&home.run(), "daemon", None, "welcome");
    own["at_ms"] = json!(70_000);
    let cwd = home.cwd();
    let ev = run(&plan(
        &home,
        vec![own],
        vec![
            json!({ "lock": lock }),
            json!({ "init": 0 }),
            json!({ "at": 71_500 }),
            call(make("late"), &cwd),
            json!({ "unlock": true }),
            json!({ "sleep": 5600 }),
            json!({ "read": lock }),
        ],
    ));
    let parent = ev.iter().find(|e| e["ev"] == "parent").unwrap()["pid"].as_u64().unwrap();
    let c = calls(&ev);
    assert_eq!(text(c[0]), format!("cards_page: another cards process owns this profile's pages (pid {parent})"));
    let pid = ev.iter().find(|e| e["ev"] == "pid").unwrap()["pid"].as_u64().unwrap();
    let read = ev.iter().find(|e| e["ev"] == "read").unwrap()["text"].as_str().unwrap().trim().to_string();
    assert_eq!(read, pid.to_string(), "the store's lock wasn't taken once it was free");
}

/// The proof held, the store is this process's at once (§1.3), with no
/// call to prompt it and before the keeper's first round.
fn the_owner_takes_the_store_at_the_proof() {
    let home = Home::new("ownsatproof");
    let lock = home.base().join("pages/.lock");
    let ev = run(&plan(
        &home,
        vec![record(&home.run(), "daemon", None, "welcome")],
        vec![json!({ "init": 0 }), json!({ "sleep": 1500 }), json!({ "read": lock })],
    ));
    let pid = ev.iter().find(|e| e["ev"] == "pid").unwrap()["pid"].as_u64().unwrap();
    let read = ev.iter().find(|e| e["ev"] == "read").unwrap()["text"].as_str().unwrap().trim().to_string();
    assert_eq!(read, pid.to_string(), "the store wasn't taken at the proof");
}

/// Proof case 3: the parent keeps its record elsewhere; only the dead one
/// is under the default folder. Closed for good, and says why.
fn moved_run_folder_dead_record_closed_for_good() {
    let home = Home::new("movedrundead");
    let stale = stale_store(&home, "old");
    let before = snapshot(&stale);
    let elsewhere = home.dir.join("xdg/synaps");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::set_permissions(&elsewhere, fs::Permissions::from_mode(0o700)).unwrap();
    let cwd = home.cwd();
    let ev = run(&plan(
        &home,
        vec![record(&home.run(), "daemon-old", Some("old"), "none"), record(&elsewhere, "daemon", None, "welcome")],
        vec![json!({ "init": 0 }), call(make("a"), &cwd), json!({ "sleep": 2500 }), call(make("b"), &cwd)],
    ));
    for e in calls(&ev) {
        closed(e, "daemon-old.json names this process, but nothing answers on daemon-old.sock");
    }
    untouched(&stale, &before);
    assert!(!home.base().join("pages").exists());
}

fn another_daemon_answers() {
    let home = Home::new("another");
    let ev =
        run(&plan(&home, vec![record(&home.run(), "daemon", None, "other")], vec![json!({ "init": 0 }), call(make("notes"), &home.cwd())]));
    let parent = ev.iter().find(|e| e["ev"] == "parent").unwrap()["pid"].as_u64().unwrap();
    let e = calls(&ev)[0];
    closed(e, &format!("which isn't this chat's daemon (pid {parent})"));
    assert!(text(e).contains("daemon.sock answers as pid "), "{}", text(e));
    assert!(!home.base().join("pages").exists());
}

fn welcome_a_generation_on_then_next_attempt() {
    let home = Home::new("generation");
    let mut r = record(&home.run(), "daemon", None, "welcome");
    r["welcome_generation"] = json!(2);
    let mut fixed = r.clone();
    fixed["generation"] = json!(2);
    let cwd = home.cwd();
    let ev = run(&plan(
        &home,
        vec![r],
        vec![json!({ "init": 0 }), call(make("a"), &cwd), json!({ "record": fixed }), json!({ "sleep": 2200 }), call(make("b"), &cwd)],
    ));
    let c = calls(&ev);
    closed(c[0], "this one is restarting (its record says generation 1, and it answers 2). Try again in a moment");
    assert!(ok(c[1]), "{}", c[1]);
}

/// A listener that claims the parent's pid in its `welcome`, from another
/// process: the peer's pid, where the platform gives it, refuses it.
fn listener_not_the_parent() {
    let home = Home::new("forged");
    let ev = run(&plan(
        &home,
        vec![record(&home.run(), "daemon", None, "forged")],
        vec![json!({ "init": 0 }), call(make("notes"), &home.cwd())],
    ));
    let e = calls(&ev)[0];
    if cfg!(any(target_os = "linux", target_os = "android", target_vendor = "apple")) {
        closed(e, "which isn't this chat's daemon");
        assert!(!home.base().join("pages").exists());
    }
}

fn unknown_protocol() {
    let home = Home::new("protocol");
    let mut r = record(&home.run(), "daemon", None, "welcome");
    r["protocol"] = json!(4);
    let ev = run(&plan(&home, vec![r], vec![json!({ "init": 0 }), call(make("notes"), &home.cwd())]));
    closed(calls(&ev)[0], "this cards doesn't know daemon protocol 4");
    assert!(ev.iter().all(|e| e["ev"] != "hello"), "a hello was sent at an unknown protocol");
}

/// 5,000 sessions, and then 8 MiB of them: proven, and the process's peak
/// memory doesn't grow with the frame. (A debug build reads 8 MiB inside
/// the attempt's 2 s; the frame limit itself is `page::proof`'s test.)
fn welcome_of_5000_sessions_in_bounded_memory() {
    let mut peaks = Vec::new();
    for (name, sessions) in [("s5000", 5000), ("s8m", 28_000)] {
        let home = Home::new(name);
        let mut r = record(&home.run(), "daemon", None, "welcome");
        r["sessions"] = json!(sessions);
        let ev = run(&plan(
            &home,
            vec![r],
            vec![json!({ "init": 0 }), json!({ "sleep": 2500 }), call(make("notes"), &home.cwd()), json!({ "mem": 0 })],
        ));
        assert!(ok(calls(&ev)[0]), "{}", calls(&ev)[0]);
        let sent = ev.iter().filter(|e| e["ev"] == "welcome").map(|e| e["bytes"].as_u64().unwrap()).max().unwrap();
        let hwm = ev.iter().find(|e| e["ev"] == "mem").unwrap()["hwm_kb"].as_u64().unwrap();
        println!("welcome_of_{sessions}_sessions: {sent} bytes sent, peak {hwm} KiB");
        peaks.push((sent, hwm));
    }
    let ((small, p0), (big, p1)) = (peaks[0], peaks[1]);
    assert!(big > 7 << 20 && small < 2 << 20, "{peaks:?}");
    if cfg!(target_os = "linux") {
        assert!(p1 <= p0 + 1024, "the peak grew from {p0} KiB to {p1} KiB with a welcome {} KiB larger", (big - small) / 1024);
    }
}

fn welcome_over_the_frame_limit() {
    let home = Home::new("overframe");
    let mut r = record(&home.run(), "daemon", None, "welcome");
    r["sessions"] = json!(240_000);
    let ev = run(&plan(&home, vec![r], vec![json!({ "init": 0 }), json!({ "sleep": 2500 }), call(make("notes"), &home.cwd())]));
    let sent = ev.iter().find(|e| e["ev"] == "welcome").map(|e| e["bytes"].as_u64().unwrap());
    let e = calls(&ev)[0];
    assert!(!ok(e), "{e} (sent {sent:?})");
    // Past 64 MiB, or past the 2 s it has to get there: either fails it.
    // (`page::proof`'s tests read past a smaller limit at once.)
    assert!(
        text(e).contains("answered a frame over 67108864 bytes, not a welcome") || text(e).contains("didn't answer with a welcome in 2 s"),
        "{}",
        text(e)
    );
}

/// `initialize` is answered in its usual time with no daemon socket at all.
fn initialize_never_waits() {
    let home = Home::new("nowait");
    let ev = run(&plan(&home, vec![record(&home.run(), "daemon", None, "silent")], vec![json!({ "init": 0 })]));
    let ms = ev.iter().find(|e| e["ev"] == "init").unwrap()["ms"].as_u64().unwrap();
    assert!(ms < 500, "initialize took {ms} ms");
    let ev = run(&plan(&home, vec![], vec![json!({ "init": 0 })]));
    let ms = ev.iter().find(|e| e["ev"] == "init").unwrap()["ms"].as_u64().unwrap();
    assert!(ms < 500, "initialize took {ms} ms");
}

/// The parent gone after the proof: the owner stops, frees the lock, exits.
fn parent_gone_after_the_proof() {
    let home = Home::new("orphan");
    let ev = run(&plan(
        &home,
        vec![record(&home.run(), "daemon", None, "welcome")],
        vec![json!({ "init": 0 }), call(make("notes"), &home.cwd()), json!({ "exit": true })],
    ));
    assert!(ok(calls(&ev)[0]));
    let pid = ev.iter().find(|e| e["ev"] == "pid").unwrap()["pid"].as_u64().unwrap();
    let start = Instant::now();
    let alive = || Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().unwrap().success();
    while alive() {
        assert!(start.elapsed() < Duration::from_secs(8), "cards-ext {pid} still runs after its parent left");
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("parent_gone_after_the_proof: cards-ext exited {:.1} s after its parent", start.elapsed().as_secs_f64());
    let lock = File::open(home.base().join("pages/.lock")).unwrap();
    lock.try_lock().expect("the lock is free once the owner exits");
}

/// Started straight under this test, whose argv says no `daemon`: on Linux
/// the refusal says in-process.
fn in_process() {
    let home = Home::new("inproc");
    let mut c = Ext::spawn(&home, Some(&home.dir));
    c.request_raw("initialize", init_params(&home.plugin(), json!({ "pages": true })));
    let (ok, t) = c.call(&make("notes"), &home.cwd());
    assert!(!ok);
    if cfg!(target_os = "linux") {
        assert_eq!(t, "cards_page: pages need the Synaps daemon, and this chat runs in-process. Nothing was made");
    } else {
        assert!(t.starts_with("cards_page: pages need"), "{t}");
    }
}

/// The `hello` cards sends is the fixture's, but for its uuid and version.
fn hello_is_the_fixture() {
    let home = Home::new("hello");
    let ev = run(&plan(
        &home,
        vec![record(&home.run(), "daemon", None, "welcome")],
        vec![json!({ "init": 0 }), call(make("notes"), &home.cwd())],
    ));
    let line = ev.iter().find(|e| e["ev"] == "hello").unwrap()["line"].as_str().unwrap().to_string();
    assert!(line.ends_with('\n'));
    let mut v: Value = serde_json::from_str(&line).unwrap();
    let uuid = v["client"]["instance"].as_str().unwrap().to_string();
    assert_eq!(uuid.len(), 36);
    assert_eq!(&uuid[14..15], "4");
    v["client"]["instance"] = json!("00000000-0000-4000-8000-000000000000");
    v["client_version"] = json!("cards VERSION");
    let want: Value = serde_json::from_str(&fixture("daemon/hello.json")).unwrap();
    assert_eq!(v, want);
    assert_eq!(line.matches('\n').count(), 1);
}

/// One run under the pinned daemon itself (`CARDS_PINNED_DAEMON`): this
/// plugin installed in a home of its own, the daemon started there, and
/// the store made by the proof.
fn pinned_daemon() {
    let Some(bin) = std::env::var_os("CARDS_PINNED_DAEMON") else { return };
    let home = Home::new("pinned");
    let plugin = home.base().join("plugins/cards");
    fs::remove_dir_all(&plugin).unwrap();
    fs::create_dir_all(plugin.join(".synaps-plugin")).unwrap();
    let manifest: Value = serde_json::from_str(&fs::read_to_string(root().join(".synaps-plugin/plugin.json")).unwrap()).unwrap();
    let mut manifest = manifest;
    manifest["extension"]["command"] = json!(EXE);
    manifest["extension"]["args"] = json!([]);
    fs::write(plugin.join(".synaps-plugin/plugin.json"), manifest.to_string()).unwrap();
    let mut daemon = Command::new(&bin)
        .args(["daemon", "start", "--foreground", "--idle-exit", "20"])
        .env_clear()
        .env("HOME", &home.dir)
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("SYNAPS_EXTENSION_CARDS_PAGES", "true")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(File::create(home.dir.join("daemon.log")).unwrap())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let store = home.base().join("pages/store.json");
    while !store.exists() && start.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(100));
    }
    let made = store.exists();
    let took = start.elapsed();
    let lock_held = File::open(home.base().join("pages/.lock")).map(|f| f.try_lock().is_err()).unwrap_or(false);
    // The pin's own welcome to the `hello` cards sends (the fixture's, its
    // uuid and version as written there): its fields and their order are
    // the fixture's, and `daemon_build` says which build answered.
    let welcome = {
        let mut s = std::os::unix::net::UnixStream::connect(home.run().join("daemon.sock")).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(fixture("daemon/hello.json").as_bytes()).unwrap();
        let mut line = String::new();
        BufReader::new(&s).read_line(&mut line).unwrap();
        line
    };
    let _ = Command::new(&bin).args(["daemon", "stop"]).env("HOME", &home.dir).status();
    let _ = daemon.wait();
    let log = fs::read_to_string(home.dir.join("daemon.log")).unwrap_or_default();
    assert!(made, "the proof under the pinned daemon made no store; its log:\n{log}");
    assert!(lock_held, "the owner didn't hold the store's lock");
    if let Some(out) = std::env::var_os("CARDS_PINNED_WELCOME_OUT") {
        fs::write(out, &welcome).unwrap();
    }
    let got: Value = serde_json::from_str(&welcome).unwrap();
    let want: Value = serde_json::from_str(&fixture("daemon/welcome.json")).unwrap();
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&got), keys(&want), "the pin's welcome isn't the fixture's shape:\n{welcome}");
    let mut same = got.clone();
    for k in ["pid", "boot_id"] {
        same[k] = want[k].clone();
    }
    assert_eq!(same, want, "the pin's welcome isn't the fixture's, pid and boot_id aside:\n{welcome}");
    let run = |cmd: &str, args: &[&str]| {
        Command::new(cmd).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
    };
    let bin_s = Path::new(&bin).display().to_string();
    let sha = run("sha256sum", &[&bin_s]);
    let version = run(&bin_s, &["--version"]);
    let cards = run("git", &["-C", env!("CARGO_MANIFEST_DIR"), "rev-parse", "HEAD"]);
    println!(
        "pinned_daemon: proven under {bin_s} ({version}, daemon_build {}, sha256 {}), cards {cards}; store made in {:.1} s",
        got["daemon_build"],
        sha.split_whitespace().next().unwrap_or("?"),
        took.as_secs_f64()
    );
}

// ── The extension, as the host starts it ──────────────────────────────────

struct Ext {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next: u64,
}

fn init_params(plugin_root: &str, config: Value) -> Value {
    json!({ "synaps_version": "0.13.0", "extension_protocol_version": 1, "plugin_id": "cards", "plugin_root": plugin_root, "config": config, "features": [] })
}

impl Ext {
    /// In a cleared environment with the host's five variables (§1.3).
    fn spawn(home: &Home, home_var: Option<&Path>) -> Ext {
        let mut cmd = Command::new(EXE);
        cmd.env_clear().env("PATH", std::env::var_os("PATH").unwrap_or_default()).env("LANG", "C.UTF-8").env("TERM", "dumb");
        cmd.env("XDG_RUNTIME_DIR", home.dir.join("xdg"));
        if let Some(h) = home_var {
            cmd.env("HOME", h);
        }
        let mut child = cmd.current_dir(&home.dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Ext { child, stdin, stdout, next: 1 }
    }

    fn request_raw(&mut self, method: &str, params: Value) -> String {
        let id = self.next;
        self.next += 1;
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string();
        write!(self.stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        self.stdin.flush().unwrap();
        let mut len = 0;
        loop {
            let mut line = String::new();
            assert!(self.stdout.read_line(&mut line).unwrap() > 0, "cards-ext closed its output");
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            if let Some(n) = line.strip_prefix("Content-Length: ") {
                len = n.parse().unwrap();
            }
        }
        let mut body = vec![0; len];
        self.stdout.read_exact(&mut body).unwrap();
        String::from_utf8(body).unwrap()
    }

    fn call(&mut self, input: &Value, cwd: &str) -> (bool, String) {
        let raw = self.request_raw("tool.call", json!({ "name": "page", "input": input, "session_id": SESSION, "cwd": cwd }));
        let v: Value = serde_json::from_str(&raw).unwrap();
        match v.get("result") {
            Some(r) => (true, r["content"].as_str().unwrap().to_string()),
            None => (false, v["error"]["message"].as_str().unwrap().to_string()),
        }
    }
}

impl Drop for Ext {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ── The parent ────────────────────────────────────────────────────────────

struct Log {
    out: Mutex<File>,
    start: Instant,
}

impl Log {
    fn ev(&self, mut v: Value) {
        v["t"] = json!(self.start.elapsed().as_millis() as u64);
        let line = format!("{v}\n");
        let mut f = self.out.lock().unwrap();
        f.write_all(line.as_bytes()).unwrap();
    }
}

/// The pinned daemon's `welcome`, as this parent says it.
fn welcome(pid: u32, profile: Option<&str>, generation: u64, sessions: u64) -> String {
    let raw = fixture("daemon/welcome.json");
    let mut s = raw.trim_end().to_string();
    let theirs = serde_json::from_str::<Value>(&raw).unwrap()["pid"].as_u64().unwrap();
    s = s.replacen(&format!("\"pid\":{theirs}"), &format!("\"pid\":{pid}"), 1);
    s = s.replacen("\"profile\":null", &format!("\"profile\":{}", json!(profile)), 1);
    s = s.replacen("\"generation\":1", &format!("\"generation\":{generation}"), 1);
    if sessions > 0 {
        let one = |i: u64| {
            json!({ "id": format!("20261204-1027{:02}-{:04x}", i % 60, i % 65536), "name": null, "cwd": "/home/u/Projects/a-rather-long-project-name/and/a/subfolder", "model": "claude-opus-4", "clients": 0, "state": "idle", "created_at": "2026-12-04T15:27:42.518409509Z", "pinned": false, "title": "Some session title that runs a little long, as titles do" })
                .to_string()
        };
        let list: Vec<String> = (0..sessions).map(one).collect();
        s = s.replacen("\"sessions\":[]", &format!("\"sessions\":[{}]", list.join(",")), 1);
    }
    s.push('\n');
    s
}

fn write_record(r: &Value, parent: u32) {
    let dir = PathBuf::from(r["dir"].as_str().unwrap());
    let stem = r["stem"].as_str().unwrap();
    let pid = r["pid"].as_u64().map_or(parent, |p| p as u32);
    let rec = json!({
        "pid": pid, "protocol_version": r["protocol"], "daemon_version": "0.13.0", "profile": r["profile"],
        "started_at": "2026-12-04T15:27:42.518409509Z", "socket": dir.join(format!("{stem}.sock")), "exe": "/usr/bin/synaps",
        "generation": r["generation"],
    });
    let tmp = dir.join(format!(".{stem}.json.tmp"));
    fs::write(&tmp, serde_json::to_string_pretty(&rec).unwrap()).unwrap();
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).unwrap();
    fs::rename(&tmp, dir.join(format!("{stem}.json"))).unwrap();
}

/// Serve a record's socket as its `answer` says.
fn serve(r: &Value, parent: u32, log: &Arc<Log>, held: &mut Vec<Child>) {
    let dir = PathBuf::from(r["dir"].as_str().unwrap());
    let stem = r["stem"].as_str().unwrap();
    let sock = dir.join(format!("{stem}.sock"));
    let profile = r["profile"].as_str().map(str::to_string);
    let generation = r["welcome_generation"].as_u64().unwrap_or(r["generation"].as_u64().unwrap());
    let sessions = r["sessions"].as_u64().unwrap_or(0);
    match r["answer"].as_str().unwrap() {
        "none" => {}
        "welcome" | "silent" => {
            let _ = fs::remove_file(&sock);
            let l = UnixListener::bind(&sock).unwrap();
            let silent = r["answer"] == "silent";
            let w = welcome(parent, profile.as_deref(), generation, sessions);
            let log = log.clone();
            std::thread::spawn(move || {
                for s in l.incoming() {
                    let Ok(mut s) = s else { continue };
                    let log = log.clone();
                    let w = w.clone();
                    std::thread::spawn(move || {
                        let mut line = String::new();
                        let _ = BufReader::new(&s).read_line(&mut line);
                        log.ev(json!({ "ev": "hello", "line": line }));
                        if silent {
                            std::thread::sleep(Duration::from_secs(5));
                            return;
                        }
                        let n = s.write_all(w.as_bytes()).map(|()| w.len()).unwrap_or(0);
                        log.ev(json!({ "ev": "welcome", "bytes": n }));
                    });
                }
            });
        }
        "other" | "forged" => {
            // Another process: it says its own pid ("other") or the
            // parent's ("forged").
            let _ = fs::remove_file(&sock);
            let wfile = dir.join(format!(".{stem}.welcome"));
            let pid = if r["answer"] == "forged" { parent } else { 0 };
            fs::write(&wfile, welcome(pid, profile.as_deref(), generation, sessions)).unwrap();
            let me = std::env::current_exe().unwrap();
            let child = Command::new(me).arg("listener").arg(&sock).arg(&wfile).spawn().unwrap();
            let start = Instant::now();
            while !sock.exists() && start.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(10));
            }
            held.push(child);
        }
        other => panic!("answer {other}"),
    }
}

/// `listener <sock> <welcome>`: answer every `hello` with that welcome,
/// `"pid":0` made this process's own.
fn listener(sock: &Path, wfile: &str) {
    let w = fs::read_to_string(wfile).unwrap().replacen("\"pid\":0,", &format!("\"pid\":{},", std::process::id()), 1);
    let l = UnixListener::bind(sock).unwrap();
    for s in l.incoming() {
        let Ok(mut s) = s else { continue };
        let mut line = String::new();
        let _ = BufReader::new(&s).read_line(&mut line);
        let _ = s.write_all(w.as_bytes());
    }
}

struct Kid {
    child: Child,
    ext_in: ChildStdin,
    ext_out: BufReader<ChildStdout>,
    next: u64,
}

/// `daemon <plan>`: the parent.
fn daemon(plan_path: &Path) {
    let plan: Value = serde_json::from_str(&fs::read_to_string(plan_path).unwrap()).unwrap();
    let home = PathBuf::from(plan["home"].as_str().unwrap());
    let out = OpenOptions::new().create(true).append(true).open(plan["out"].as_str().unwrap()).unwrap();
    let log = Arc::new(Log { out: Mutex::new(out), start: Instant::now() });
    let me = std::process::id();
    log.ev(json!({ "ev": "parent", "pid": me }));
    let mut held = Vec::new();
    let mut later = Vec::new();
    for r in plan["records"].as_array().unwrap() {
        if r["at_ms"].as_u64().unwrap() == 0 {
            write_record(r, me);
            serve(r, me, &log, &mut held);
        } else {
            later.push(r.clone());
        }
    }
    {
        let log = log.clone();
        std::thread::spawn(move || {
            let mut held = Vec::new();
            for r in later {
                let at = Duration::from_millis(r["at_ms"].as_u64().unwrap());
                if let Some(w) = at.checked_sub(log.start.elapsed()) {
                    std::thread::sleep(w);
                }
                write_record(&r, me);
                serve(&r, me, &log, &mut held);
                log.ev(json!({ "ev": "record", "stem": r["stem"] }));
            }
            std::mem::forget(held);
        });
    }
    let spawn = |log: &Log| -> Kid {
        let mut cmd = Command::new(EXE);
        cmd.env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", &home)
            .env("LANG", "C.UTF-8")
            .env("TERM", "dumb")
            .env("XDG_RUNTIME_DIR", home.join("xdg"));
        let mut child = cmd.current_dir(&home).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().unwrap();
        let _ = log;
        Kid { ext_in: child.stdin.take().unwrap(), ext_out: BufReader::new(child.stdout.take().unwrap()), child, next: 1 }
    };
    let mut kids: Vec<Option<Kid>> = vec![Some(spawn(&log))];
    let mut locks: Vec<File> = Vec::new();
    log.ev(json!({ "ev": "pid", "child": 0, "pid": kids[0].as_ref().unwrap().child.id() }));
    let request = |k: &mut Kid, method: &str, params: Value| -> Option<Value> {
        let id = k.next;
        k.next += 1;
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string();
        write!(k.ext_in, "Content-Length: {}\r\n\r\n{body}", body.len()).ok()?;
        k.ext_in.flush().ok()?;
        let mut len = 0;
        loop {
            let mut line = String::new();
            if k.ext_out.read_line(&mut line).ok()? == 0 {
                return None;
            }
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            if let Some(n) = line.strip_prefix("Content-Length: ") {
                len = n.parse().ok()?;
            }
        }
        let mut body = vec![0; len];
        k.ext_out.read_exact(&mut body).ok()?;
        serde_json::from_slice(&body).ok()
    };
    for step in plan["steps"].as_array().unwrap() {
        if let Some(k) = step.get("spawn").and_then(Value::as_u64) {
            let kid = spawn(&log);
            log.ev(json!({ "ev": "pid", "child": k, "pid": kid.child.id() }));
            kids.push(Some(kid));
        } else if let Some(k) = step.get("init").and_then(Value::as_u64) {
            let t = Instant::now();
            let r = request(
                kids[k as usize].as_mut().unwrap(),
                "initialize",
                init_params(plan["plugin_root"].as_str().unwrap(), json!({ "pages": true })),
            );
            log.ev(json!({ "ev": "init", "child": k, "ms": t.elapsed().as_millis() as u64, "result": r }));
        } else if let Some(k) = step.get("call").and_then(Value::as_u64) {
            let params = json!({ "name": "page", "input": step["input"], "session_id": SESSION, "cwd": step["cwd"] });
            let r = request(kids[k as usize].as_mut().unwrap(), "tool.call", params);
            let (ok, text) = match &r {
                Some(v) if v.get("result").is_some() => (true, v["result"]["content"].clone()),
                Some(v) => (false, v["error"]["message"].clone()),
                None => (false, json!("(no answer)")),
            };
            log.ev(json!({ "ev": "call", "child": k, "ok": ok, "text": text }));
        } else if let Some(ms) = step.get("sleep").and_then(Value::as_u64) {
            std::thread::sleep(Duration::from_millis(ms));
        } else if let Some(ms) = step.get("at").and_then(Value::as_u64) {
            if let Some(w) = Duration::from_millis(ms).checked_sub(log.start.elapsed()) {
                std::thread::sleep(w);
            }
        } else if let Some(r) = step.get("record") {
            write_record(r, me);
        } else if let Some(k) = step.get("kill").and_then(Value::as_u64) {
            if let Some(mut kid) = kids[k as usize].take() {
                let _ = kid.child.kill();
                let _ = kid.child.wait();
            }
        } else if let Some(p) = step.get("lock").and_then(Value::as_str) {
            // Hold a store's lock as another owner would, its pid written.
            let mut f = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(p).unwrap();
            f.try_lock().expect("the lock is free");
            f.set_len(0).unwrap();
            writeln!(f, "{me}").unwrap();
            locks.push(f);
        } else if step.get("unlock").is_some() {
            locks.clear();
        } else if let Some(p) = step.get("read").and_then(Value::as_str) {
            log.ev(json!({ "ev": "read", "path": p, "text": fs::read_to_string(p).unwrap_or_default() }));
        } else if let Some(p) = step.get("exists").and_then(Value::as_str) {
            log.ev(json!({ "ev": "exists", "path": p, "is": fs::symlink_metadata(p).is_ok() }));
        } else if let Some(p) = step.get("lane").and_then(Value::as_str) {
            // The pages lane, as a desk asks it: one request a line, one
            // reply a line, in order.
            let replies = (|| -> std::io::Result<Vec<Value>> {
                let s = std::os::unix::net::UnixStream::connect(p)?;
                s.set_read_timeout(Some(Duration::from_secs(10)))?;
                let mut r = BufReader::new(s.try_clone()?);
                let mut out = Vec::new();
                for (i, q) in step["ask"].as_array().unwrap().iter().enumerate() {
                    let mut q = q.clone();
                    q["id"] = json!(i);
                    writeln!(&s, "{q}")?;
                    let mut line = String::new();
                    r.read_line(&mut line)?;
                    out.push(serde_json::from_str(&line).unwrap_or(Value::Null));
                }
                Ok(out)
            })();
            match replies {
                Ok(v) => log.ev(json!({ "ev": "lane", "path": p, "replies": v })),
                Err(e) => log.ev(json!({ "ev": "lane", "path": p, "error": e.to_string() })),
            }
        } else if let Some(k) = step.get("mem").and_then(Value::as_u64) {
            let pid = kids[k as usize].as_ref().unwrap().child.id();
            let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
            let hwm = status
                .lines()
                .find_map(|l| l.strip_prefix("VmHWM:"))
                .and_then(|v| v.trim().trim_end_matches(" kB").trim().parse::<u64>().ok());
            // Elsewhere, no figure: the case says what it can.
            log.ev(json!({ "ev": "mem", "child": k, "hwm_kb": hwm.unwrap_or(0) }));
        } else if step.get("exit").is_some() {
            // Leave the children, their input held open by another process,
            // so only their parent's going can stop them.
            for k in kids.into_iter().flatten() {
                let fd = std::os::fd::OwnedFd::from(k.ext_in);
                let me = std::env::current_exe().unwrap();
                let _ = Command::new(me).arg("hold").stdin(Stdio::from(fd)).stdout(Stdio::null()).spawn();
                std::mem::forget(k.child);
                std::mem::forget(k.ext_out);
            }
            for mut h in held {
                let _ = h.kill();
            }
            std::process::exit(0);
        }
    }
    for kid in kids.iter_mut().flatten() {
        let _ = kid.child.kill();
        let _ = kid.child.wait();
    }
    for mut h in held {
        let _ = h.kill();
        let _ = h.wait();
    }
}
