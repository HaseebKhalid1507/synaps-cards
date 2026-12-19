//! The proof's pieces (§1.3): the `hello` and the `welcome` as the pinned
//! daemon's bytes, the frame read in bounded time and memory, and the
//! refusals of §1.3's table, word for word.

use std::io::Cursor;
use std::time::{Duration, Instant};

use super::*;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/pages/daemon/").to_string() + name).unwrap()
}

/// Bytes, as a socket would give them.
struct Bytes(Cursor<Vec<u8>>);

impl io::Read for Bytes {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Stream for Bytes {
    fn set_timeout(&mut self, _: Duration) -> io::Result<()> {
        Ok(())
    }
}

fn read(bytes: &[u8], max: usize) -> Result<Lite, Read> {
    read_welcome(Bytes(Cursor::new(bytes.to_vec())), Instant::now() + ATTEMPT, max)
}

#[test]
fn the_hello_is_the_pinned_daemons() {
    let h = hello("00000000-0000-4000-8000-000000000000", "VERSION");
    assert_eq!(format!("{h}\n"), fixture("hello.json"));
    let u = uuid();
    assert_eq!((u.len(), &u[14..15]), (36, "4"));
    assert!(matches!(&u[19..20], "8" | "9" | "a" | "b"), "{u}");
}

#[test]
fn the_welcome_is_read_for_five_fields() {
    let w = read(fixture("welcome.json").as_bytes(), FRAME_MAX).unwrap();
    assert_eq!(w.ty.as_deref(), Some("welcome"));
    assert_eq!(w.pid, Some(2_179_184));
    assert_eq!(w.profile, Some(None));
    assert_eq!(w.generation, Some(1));
    assert_eq!(w.boot_id.as_deref(), Some("63abd944d0dc4b25"), "the daemon's lifetime, for the control lane");
    let older = fixture("welcome.json").replace(",\"boot_id\":\"63abd944d0dc4b25\"", "");
    assert_eq!(read(older.as_bytes(), FRAME_MAX).unwrap().boot_id, None, "an older daemon gives none");
    let named = fixture("welcome.json").replace("\"profile\":null", "\"profile\":\"work\"");
    assert_eq!(read(named.as_bytes(), FRAME_MAX).unwrap().profile, Some(Some("work".into())));
}

/// Past the frame limit the attempt fails; at it, it reads.
#[test]
fn a_frame_past_its_limit_fails() {
    let sessions: Vec<String> = (0..5000).map(|i| format!("{{\"id\":\"s{i}\",\"cwd\":\"/home/u/p\",\"title\":\"a title\"}}")).collect();
    let w = fixture("welcome.json").replace("\"sessions\":[]", &format!("\"sessions\":[{}]", sessions.join(",")));
    assert!(w.len() > 200_000);
    assert_eq!(read(w.as_bytes(), w.len() + 16 * 1024).unwrap().pid, Some(2_179_184));
    assert!(matches!(read(w.as_bytes(), 100_000), Err(Read::Over)));
}

#[test]
fn a_frame_late_short_or_wrong_fails() {
    let late = read_welcome(Bytes(Cursor::new(fixture("welcome.json").into_bytes())), Instant::now(), FRAME_MAX);
    assert!(matches!(late, Err(Read::Slow)), "{late:?}");
    assert!(matches!(read(b"", FRAME_MAX), Err(Read::Closed)));
    assert!(matches!(read(b"{\"type\":\"welc", FRAME_MAX), Err(Read::Closed)));
    assert!(matches!(read(b"[1,2]", FRAME_MAX), Err(Read::Bad(_))));
}

#[test]
fn a_records_stem_is_the_daemons() {
    assert_eq!(stem(None), "daemon");
    assert_eq!(stem(Some("work")), "daemon-work");
    assert_eq!(stem(Some("a.b/c")), "daemon-a_b_c");
    assert!(is_record_name("daemon.json") && is_record_name("daemon-work.json"));
    assert!(!is_record_name("daemon-.json") && !is_record_name("daemon.json.tmp") && !is_record_name("xdaemon.json"));
}

/// §1.3's table, word for word.
#[test]
fn the_refusals_say_what_the_last_attempt_found() {
    let head = "cards_page: pages need a Synaps daemon on its default folders, and ";
    for (f, want) in [
        (Found::NoCandidate { run: "~/.synaps-cli/run".into() }, "no record in ~/.synaps-cli/run names this one"),
        (
            Found::Dead { record: "daemon-old.json".into(), sock: "daemon-old.sock".into() },
            "daemon-old.json names this process, but nothing answers on daemon-old.sock. That record is a dead daemon's",
        ),
        (
            Found::Other { sock: "daemon-old.sock".into(), pid: 4410, parent: 5120 },
            "daemon-old.sock answers as pid 4410, which isn't this chat's daemon (pid 5120)",
        ),
        (
            Found::Restarting { record: 3, answered: 4 },
            "this one is restarting (its record says generation 3, and it answers 4). Try again in a moment",
        ),
        (Found::Protocol(4), "this cards doesn't know daemon protocol 4"),
    ] {
        assert_eq!(f.to_string(), format!("{head}{want}. Nothing was made"));
    }
}

/// The record read again after the welcome (§1.3; Shady, Round 2's
/// mutation pass): one that now names another pid, or another profile, is
/// not the record the welcome answered for, whichever of the two moved. One
/// unchanged holds.
#[test]
fn the_record_read_again_after_the_welcome() {
    use std::io::{BufRead, BufReader, Write as _};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    let me = std::process::id();
    for (n, (pid, profile)) in [(me, None), (me + 1, None), (me, Some("work"))].into_iter().enumerate() {
        let dir = std::env::temp_dir().join(format!("cards-proof-reread-{me}-{n}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let rec = |pid: u32, profile: Option<&str>| {
            serde_json::json!({ "pid": pid, "protocol_version": PROTOCOL, "profile": profile }).to_string()
        };
        let path = dir.join("daemon.json");
        std::fs::write(&path, rec(me, None)).unwrap();
        let mut w: Value = serde_json::from_str(&fixture("welcome.json")).unwrap();
        w["pid"] = serde_json::json!(me);
        let listener = UnixListener::bind(dir.join("daemon.sock")).unwrap();
        let answer = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&s).read_line(&mut line).unwrap();
            // Between the welcome's asking and its answer, the record moves.
            std::fs::write(&path, rec(pid, profile)).unwrap();
            (&s).write_all(format!("{w}\n").as_bytes()).unwrap();
        });
        let r = record(&dir.join("daemon.json")).unwrap();
        let got = try_one(&dir, "daemon.json", &r, me, &|| me, "test");
        answer.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        if n == 0 {
            assert!(matches!(&got, Ok(p) if p.pid == me && p.profile.is_none()), "{got:?}");
        } else {
            assert!(matches!(&got, Err(Found::Moved { .. })), "the record named pid {pid}, profile {profile:?}: {got:?}");
        }
    }
}
