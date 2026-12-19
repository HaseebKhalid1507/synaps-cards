//! App control's relay (`docs/control.md` v4.1, C1b): the lane through
//! which the `synaps-desk` CLI reaches a desk that lets agents drive one of
//! its windows. The relay relays; the desk decides and acts.
//!
//! **When:** only while the manifest's `control` config is on
//! (`extension.cards.control`, default off) and the parent has proven itself
//! the daemon of the default run folder (`page::proof`, as pages do it, on
//! its own thread with pages' schedule, `page::discovery_times`). Otherwise nothing is bound and no
//! thread runs. cards gains no permission, hook or tool for it: one config
//! key. The lane stops when the parent does.
//!
//! - [`route`]: the routing core, pure: desks, grant stamps and the birth
//!   rule, the routing log, `desk.seen`, §2.5's target.
//! - [`lane`]: the socket and its threads, under [`crate::sock`]'s rules.
//! - [`clock`]: the boot tag and boot clock request ids are read against.
//!
//! Windows gets the lane in its own phase (§1.6, D6): there the setting is
//! read and nothing is served.

#[cfg(unix)]
pub mod clock;
#[cfg(unix)]
pub mod lane;
#[cfg(unix)]
pub mod route;

use serde_json::Value;

/// The manifest's config key (`extension.cards.control`), default `false`.
pub const GATE: &str = "control";

/// Whether `initialize`'s `params.config` turns the relay on.
pub fn gate(config: Option<&Value>) -> bool {
    crate::block::gate_of(config, GATE, "app control")
}

/// The lane being served, so that the end of input stops it too.
#[cfg(unix)]
static SERVED: std::sync::Mutex<Option<lane::Lane>> = std::sync::Mutex::new(None);

/// Stop the lane, if one is served, its path removed: when the parent
/// changes, and at the end of input or `shutdown` (a reload), so that a
/// relay the gate no longer serves leaves no socket behind.
pub fn stop() {
    #[cfg(unix)]
    if let Some(l) = SERVED.lock().map(|mut s| s.take()).unwrap_or(None) {
        l.stop();
    }
}

/// Start the relay: prove the parent on pages' schedule, then bind the lane,
/// and stop it when the parent changes. Says why in the log when it can't.
#[cfg(unix)]
pub fn start(home: Option<std::ffi::OsString>) {
    use std::time::Instant;

    use cards_spec::control::frame::Daemon;

    use crate::page::{self, proof, roots::Roots, sys};

    let Some(roots) = Roots::from_home(home) else {
        eprintln!("cards: app control isn't served: HOME names no Synaps folders");
        return;
    };
    let start = Instant::now();
    let _ = std::thread::Builder::new().name("control-proof".into()).spawn(move || {
        let shown = roots.shown(&roots.run);
        let mut last = None;
        for at in page::discovery_times() {
            page::sleep_until(start, at);
            match proof::attempt(&roots.run, &shown, &sys::ppid, env!("CARGO_PKG_VERSION")) {
                Ok(p) => {
                    serve(&roots.run, p);
                    return;
                }
                Err(f) => last = Some(f),
            }
        }
        if let Some(f) = last {
            eprintln!("cards: app control isn't served: {f}");
        }
    });

    fn serve(run: &std::path::Path, p: proof::Proven) {
        let daemon = Daemon { pid: p.pid, generation: p.generation, boot_id: p.boot_id.clone(), profile: p.profile.clone() };
        if let Err(e) = cards_spec::control::frame::params::<cards_spec::control::frame::DaemonLife>(
            serde_json::to_value(daemon.life()).expect("a life").as_object().expect("an object"),
        ) {
            eprintln!("cards: app control isn't served: the daemon's welcome gave {e}");
            return;
        }
        if let Err(e) = clock::now() {
            eprintln!("cards: app control isn't served: this host's boot clock can't be read ({e})");
            return;
        }
        let clock = std::sync::Arc::new(|| clock::now().expect("read once already"));
        let cfg = lane::Cfg {
            limits: lane::LIMITS,
            me: sys::uid(),
            daemon,
            clock,
            #[cfg(test)]
            peers_as: None,
        };
        let lane = match lane::bind(run, p.profile.as_deref(), cfg) {
            Ok(l) => l,
            Err(crate::sock::Dormant(why)) => {
                eprintln!("cards: app control isn't served: {why}");
                return;
            }
        };
        *SERVED.lock().expect("served") = Some(lane);
        while sys::ppid() == p.pid {
            std::thread::sleep(page::KEEPER_EVERY);
        }
        stop();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// §1.3: one config key, off by default; no permission, hook or tool.
    #[test]
    fn the_manifest_declares_one_key_off_and_nothing_else() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.synaps-plugin/plugin.json");
        let manifest: Value = serde_json::from_str(&std::fs::read_to_string(root).unwrap()).unwrap();
        let ext = &manifest["extension"];
        assert_eq!(ext["permissions"], json!(["tools.register"]));
        assert_eq!(ext["hooks"], json!([]));
        let entry = ext["config"].as_array().unwrap().iter().find(|c| c["key"] == GATE).expect("the control key");
        assert_eq!((entry["type"].clone(), entry["default"].clone()), (json!("bool"), json!(false)));
        assert!(!gate(Some(&json!({ GATE: entry["default"] }))));
        assert!(gate(Some(&json!({ GATE: true }))));
        assert!(gate(Some(&json!({ GATE: "on" }))));
        assert!(!gate(Some(&json!({ "pages": true }))));
        assert!(!gate(None));
    }

    /// The clock canary (§3.6, §6), on the deployed API: the boot clock is
    /// the one std doesn't read (it counts sleep), it runs ahead of the
    /// horizon's never behind, an id minted now checks fresh, and the boot
    /// tag is this boot's, read twice the same.
    #[cfg(unix)]
    #[test]
    fn the_clock_canary() {
        use cards_spec::control::rid::RequestId;

        #[cfg(any(target_os = "linux", target_os = "android"))]
        assert_eq!(clock::BOOT_CLOCK, (libc::CLOCK_BOOTTIME, "CLOCK_BOOTTIME"));
        #[cfg(target_vendor = "apple")]
        assert_eq!(clock::BOOT_CLOCK, (libc::CLOCK_MONOTONIC, "CLOCK_MONOTONIC"));
        let a = clock::boot_ms();
        // Linux's CLOCK_BOOTTIME is CLOCK_MONOTONIC plus the time asleep.
        // macOS's CLOCK_MONOTONIC and CLOCK_UPTIME_RAW have no such tie (a
        // runner read the first 548 ms behind the second): ids are only
        // ever compared on the one clock.
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            let mono = crate::page::sys::mono_ms();
            assert!(a + 5 >= mono, "the boot clock ({a}) counts at least what the horizon's ({mono}) does");
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
        let b = clock::boot_ms();
        assert!((25..5_000).contains(&(b - a)), "{a} then {b}");
        let now = clock::now().unwrap();
        assert_eq!(now.boot, clock::boot_tag().unwrap());
        let id = RequestId::mint(now, [9; 16]);
        assert!(id.check(clock::now().unwrap()).is_ok());
        assert!(id.check(cards_spec::control::rid::Clock { boot: now.boot, ms: now.ms - 1 }).is_err(), "from the future");
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            let text = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
            assert_eq!(now.boot.to_string(), text.trim().replace('-', "")[..8]);
        }
    }
}
