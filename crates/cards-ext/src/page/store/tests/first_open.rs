//! The first open, before the lock (§1.3; Shady R3-P3-1): a failed
//! observation at each of its steps, and a competing creation after each
//! absence it observes, by a folder made at that moment or by another
//! cards process that makes the whole store there.

use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::process::{Child, Command, Stdio};

use super::*;

fn rel(t: &Tmp, p: &Path) -> String {
    p.strip_prefix(&t.0).unwrap().to_string_lossy().into_owned()
}

fn dir_of(t: &Tmp, profile: Option<&str>) -> PathBuf {
    profile.map_or_else(|| t.0.clone(), |p| t.0.join(p))
}

/// Open with `at` shown each step before it runs, named as `Stat pages`;
/// and every step it was shown.
fn boot_open(
    t: &Tmp,
    profile: Option<&str>,
    h: &Hand,
    mut at: impl FnMut(Step, &str) -> Option<Fault>,
) -> (Result<Store, OpenError>, Vec<String>) {
    let mut seen = Vec::new();
    let r = Store::open_booting(&dir_of(t, profile), profile, Arc::new(h.clone()), None, &mut |step, p| {
        let s = format!("{step:?} {}", rel(t, p));
        seen.push(s.clone());
        at(step, &s)
    });
    (r, seen)
}

fn lock_pid(pages: &Path) -> String {
    std::fs::read_to_string(pages.join(LOCK)).unwrap().trim().to_string()
}

/// Every path under `t`, the lock's pid aside.
fn paths(t: &Tmp) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![t.0.clone()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            out.push(rel(t, &p));
            if p.is_dir() {
                stack.push(p);
            }
        }
    }
    out.sort();
    out
}

#[derive(Clone, Copy, Debug)]
enum Before {
    /// Nothing: the profile's folder (when named) and `pages/` are made.
    Nothing,
    /// A store, made and let go.
    AStore,
    /// `pages/` holding only `.lock`: a first open that stopped before its
    /// store.
    OnlyALock,
    /// `pages/` holding a file of the user's, and no store: not a store.
    AFile,
}

fn prepare(t: &Tmp, profile: Option<&str>, before: Before, h: &Hand) {
    let pages = dir_of(t, profile).join("pages");
    match before {
        Before::Nothing => {}
        Before::AStore => drop(Store::open(&dir_of(t, profile), profile, Arc::new(h.clone()), None).unwrap()),
        Before::OnlyALock | Before::AFile => {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&pages).unwrap();
            let name = if matches!(before, Before::AFile) { "notes.txt" } else { LOCK };
            std::fs::write(pages.join(name), "").unwrap();
        }
    }
}

/// A failed observation at each step of the first open is that open's
/// error, said as it is: no step after it runs (a stat that failed is
/// never taken for an absence, so nothing is made after it), the failed
/// step makes nothing, and no store or lock is made. The next open makes
/// or opens the one store, or says what it said unfaulted. An error at one
/// name in the listing is the listing's, and a failed second look at
/// `store.json` is never "not a store".
#[test]
fn a_failed_observation_at_each_step_of_the_first_open_is_its_error() {
    let h = hand();
    let cases: [(Option<&str>, Before, &[&str]); 5] = [
        (None, Before::Nothing, &["Stat pages", "Mkdir pages", "Stat pages/store.json", "List pages"]),
        (
            Some("work"),
            Before::Nothing,
            &["Stat work", "Mkdir work", "Stat work/pages", "Mkdir work/pages", "Stat work/pages/store.json", "List work/pages"],
        ),
        (None, Before::AStore, &["Stat pages", "Stat pages/store.json"]),
        (None, Before::OnlyALock, &["Stat pages", "Stat pages/store.json", "List pages", "List pages/.lock"]),
        (None, Before::AFile, &["Stat pages", "Stat pages/store.json", "List pages", "List pages/notes.txt", "Stat pages/store.json"]),
    ];
    let not_a_store = |t: &Tmp, r: Result<Store, OpenError>| match r {
        Err(OpenError::NotAStore(m)) => {
            assert_eq!(m, format!("{} isn't empty and has no store.json: it isn't a page store", t.0.join("pages").display()))
        }
        r => panic!("{:?}", r.map(|_| ())),
    };
    for (profile, before, steps) in cases {
        let t = Tmp::new("boot-steps");
        prepare(&t, profile, before, &h);
        let (r, seen) = boot_open(&t, profile, &h, |_, _| None);
        assert_eq!(seen, steps, "{before:?}");
        match before {
            Before::AFile => not_a_store(&t, r),
            _ => assert!(r.is_ok(), "{before:?}: {:?}", r.err()),
        }
        for (k, step) in steps.iter().enumerate() {
            let t = Tmp::new("boot-fault");
            prepare(&t, profile, before, &h);
            let pages = dir_of(&t, profile).join("pages");
            let had_store = pages.join(STORE).exists();
            let mut n = 0;
            let (r, seen) = boot_open(&t, profile, &h, |_, _| {
                n += 1;
                (n == k + 1).then_some(Fault::Errno(libc::EIO))
            });
            let want = format!("Input/output error (os error 5) on {}", pages.display());
            match r {
                Err(OpenError::Io(m)) => assert_eq!(m, want, "{before:?} at {step}"),
                Err(e) => panic!("{before:?} at {step}: {e:?}"),
                Ok(_) => panic!("{before:?} at {step}: opened"),
            }
            assert_eq!(seen, steps[..=k], "{before:?} at {step}: a step ran after the failed one");
            if let Some(made) = step.strip_prefix("Mkdir ") {
                assert!(!t.0.join(made).exists(), "{before:?} at {step}: the failed mkdir made it");
            }
            assert_eq!(pages.join(STORE).exists(), had_store, "{before:?} at {step}");
            if !matches!(before, Before::OnlyALock) {
                assert!(!pages.join(LOCK).exists() || had_store, "{before:?} at {step}: a lock was made");
            }
            let r = Store::open(&dir_of(&t, profile), profile, Arc::new(h.clone()), None);
            match before {
                Before::AFile => not_a_store(&t, r),
                _ => assert_eq!(r.unwrap().record.profile.as_deref(), profile),
            }
        }
    }
}

// ── Another process ───────────────────────────────────────────────────────

const OTHER_DIR: &str = "CARDS_TEST_OTHER_DIR";
const OTHER_PROFILE: &str = "CARDS_TEST_OTHER_PROFILE";
const OTHER_HOLDS: &str = "CARDS_TEST_OTHER_HOLDS";

/// Another cards process on the store: this test binary again, running
/// only [`the_other_process`]. It opens the store (the whole first open,
/// with its lock) and says so, then holds it until its stdin closes, or
/// lets it go at once.
struct Other {
    child: Child,
    out: BufReader<std::process::ChildStdout>,
    pid: u32,
    store: String,
}

impl Other {
    fn start(dir: &Path, profile: Option<&str>, holds: bool) -> Other {
        let name = format!("{}::the_other_process", module_path!().split_once("::").unwrap().1);
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", &name, "--nocapture", "--test-threads", "1"])
            .env(OTHER_DIR, dir)
            .env(OTHER_HOLDS, if holds { "1" } else { "0" })
            .env_remove(OTHER_PROFILE)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        if let Some(p) = profile {
            cmd.env(OTHER_PROFILE, p);
        }
        // Until the child runs its own code, its exec may not yet have
        // closed its copies of this process's descriptors, a store's lock
        // among them (`SPAWNING`): its first line is that proof.
        let mut spawning = Some(SPAWNING.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        let mut child = cmd.spawn().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let said = loop {
            let mut line = String::new();
            let n = out.read_line(&mut line).unwrap();
            spawning.take();
            if n == 0 {
                panic!("the other process ended saying nothing: {:?}", child.wait());
            }
            // After libtest's `test <name> ... `, on its line.
            if let Some((_, said)) = line.trim_end().split_once("other: ") {
                break said.to_string();
            }
        };
        let Some(store) = said.strip_prefix("store ") else { panic!("the other process: {said}") };
        let pid = child.id();
        let mut other = Other { child, out, pid, store: store.to_string() };
        if !holds {
            other.end();
        }
        other
    }

    /// Its store let go: its stdin closed, the rest it says read (so it
    /// never writes to a closed pipe), and it waited for.
    fn end(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.out.read_to_end(&mut Vec::new());
        let st = self.child.wait().unwrap();
        assert!(st.success(), "the other process: {st}");
    }
}

impl Drop for Other {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        if std::thread::panicking() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

/// The other process's side of [`Other`]; outside it, nothing to do.
#[test]
fn the_other_process() {
    let Some(dir) = std::env::var_os(OTHER_DIR) else { return };
    let profile = std::env::var(OTHER_PROFILE).ok();
    match Store::open(Path::new(&dir), profile.as_deref(), Arc::new(hand()), None) {
        Ok(s) => {
            println!("other: store {}", s.record.store);
            if std::env::var(OTHER_HOLDS).as_deref() == Ok("1") {
                let _ = std::io::stdin().read_to_end(&mut Vec::new());
            }
            drop(s);
        }
        Err(e) => println!("other: refused {e:?}"),
    }
}

#[derive(Clone, Copy, Debug)]
enum Rival {
    /// The folder the open was about to make, made with this mode.
    Folder(u32),
    /// Another cards process makes the whole store and holds it.
    Holds,
    /// Another cards process makes the whole store and lets it go.
    Made,
}

/// A competing creation after each absence the first open observes (the
/// profile's folder, `pages/`, `store.json`): the open goes on, to the one
/// store and exactly one owner. A folder made then is checked again as
/// `pages/` always is (not private: refused); a store another process
/// holds is that process's, said with its pid, and the open then takes it
/// once it's let go; a store another process made and let go is opened,
/// never made again. Two first opens at one moment are the same race from
/// the other side.
#[test]
fn a_competing_creation_after_each_absence_leaves_one_store_and_one_owner() {
    let h = hand();
    let me = std::process::id().to_string();
    let cases: [(Option<&str>, &str, Rival); 11] = [
        (Some("work"), "Mkdir work", Rival::Folder(0o700)),
        (Some("work"), "Mkdir work", Rival::Holds),
        (Some("work"), "Mkdir work/pages", Rival::Folder(0o700)),
        (Some("work"), "List work/pages", Rival::Holds),
        (None, "Mkdir pages", Rival::Folder(0o700)),
        (None, "Mkdir pages", Rival::Folder(0o755)),
        (None, "Mkdir pages", Rival::Holds),
        (None, "Mkdir pages", Rival::Made),
        (None, "List pages", Rival::Holds),
        (None, "List pages", Rival::Made),
        (None, "Stat pages/store.json", Rival::Holds),
    ];
    let mut failed = Vec::new();
    for (profile, at, rival) in cases {
        let case = match rival {
            Rival::Folder(mode) => format!("a folder of mode {mode:o} made at {at}"),
            _ => format!("{rival:?} at {at}"),
        };
        let run = std::panic::AssertUnwindSafe(|| rival_case(&h, &me, profile, at, rival, &case));
        if std::panic::catch_unwind(run).is_err() {
            failed.push(case);
        }
    }
    assert!(failed.is_empty(), "{} of {} cases failed: {failed:?}", failed.len(), cases.len());
}

fn rival_case(h: &Hand, me: &str, profile: Option<&str>, at: &str, rival: Rival, case: &str) {
    let t = Tmp::new("boot-rival");
    let dir = dir_of(&t, profile);
    let pages = dir.join("pages");
    let mut other = None;
    let mut fired = false;
    let (r, seen) = boot_open(&t, profile, h, |_, s| {
        if s == at && !fired {
            fired = true;
            match rival {
                Rival::Folder(mode) => {
                    let p = t.0.join(s.split_once(' ').unwrap().1);
                    std::fs::DirBuilder::new().mode(0o700).create(&p).unwrap();
                    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
                }
                Rival::Holds => other = Some(Other::start(&dir, profile, true)),
                Rival::Made => other = Some(Other::start(&dir, profile, false)),
            }
        }
        None
    });
    assert!(fired, "{case}: never reached; saw {seen:?}");
    let after = seen.iter().position(|s| s == at).unwrap() + 1;
    if at.starts_with("Mkdir") && at.ends_with("pages") {
        // The folder another made is checked again, as any `pages/` is.
        assert!(seen[after..].contains(&format!("Stat {}", rel(&t, &pages))), "{case}: not checked again; saw {seen:?}");
    }
    match (rival, r) {
        (Rival::Folder(0o755), Err(OpenError::NotPrivate(m))) => {
            assert!(m.ends_with("with mode 755; it must be this user's alone (0700)"), "{case}: {m}");
            assert_eq!(std::fs::read_dir(&pages).unwrap().count(), 0, "{case}: something made in it");
        }
        (Rival::Folder(0o700), Ok(s)) => {
            assert_eq!(lock_pid(&pages), me, "{case}");
            assert_eq!(s.record.profile.as_deref(), profile, "{case}");
            match Store::open(&dir, profile, Arc::new(h.clone()), None) {
                Err(OpenError::Busy(pid)) => assert_eq!(pid, Some(std::process::id()), "{case}"),
                r => panic!("{case}: a second owner: {:?}", r.map(|_| ())),
            }
        }
        (Rival::Holds, Err(OpenError::Busy(pid))) => {
            let mut o = other.take().unwrap();
            assert_eq!(pid, Some(o.pid), "{case}");
            assert_eq!(lock_pid(&pages), o.pid.to_string(), "{case}");
            o.end();
            let s = Store::open(&dir, profile, Arc::new(h.clone()), None).unwrap();
            assert_eq!(s.record.store.to_string(), o.store, "{case}: a second store");
            assert_eq!(lock_pid(&pages), me, "{case}");
        }
        (Rival::Made, Ok(s)) => {
            let o = other.take().unwrap();
            assert_eq!(s.record.store.to_string(), o.store, "{case}: a second store");
            assert_eq!(lock_pid(&pages), me, "{case}");
        }
        (_, r) => panic!("{case}: {:?}; saw {seen:?}", r.map(|_| ())),
    }
    // One store record, and no temporary left beside it.
    let names: Vec<String> = paths(&t).into_iter().filter(|p| p.contains("store.json")).collect();
    let store = rel(&t, &pages.join(STORE));
    if !matches!(rival, Rival::Folder(0o755)) {
        assert_eq!(names, [store], "{case}");
    }
}
