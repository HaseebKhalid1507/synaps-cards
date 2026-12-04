//! Pages under a parent that answers as the daemon does (`docs/pages.md`
//! §1.3, R1b's gate): the root setups, the proof's three stale-record cases
//! and the rest of §1.3's tested list, each with `cards-ext` started as the
//! host starts it: in a cleared environment with `PATH`, `HOME`, `LANG`,
//! `TERM` and `XDG_RUNTIME_DIR`, and nothing else.
//!
//! The parent is this test binary run again as `daemon <plan>` (no harness:
//! [`main`] dispatches): it writes the registration records the plan names,
//! answers `hello` on their sockets with the pinned daemon's `welcome`
//! (`fixtures/pages/daemon/welcome.json`), plays the host's part on each
//! child's stdio, and logs every event as a JSON line. Run as
//! `listener <sock> <welcome>`, it is another process answering on a
//! socket. A run under the real daemon is `pinned_daemon`, when
//! `CARDS_PINNED_DAEMON` names its binary.
//!
//! Unix only: pages need one (§1.3). The cases run in parallel threads; the
//! two that wait for a late record take 10 s and 72 s.

#[cfg(unix)]
#[path = "pages_daemon/unix.rs"]
mod unix;

fn main() {
    #[cfg(unix)]
    unix::main();
    #[cfg(not(unix))]
    println!("pages_daemon: pages need a Unix; nothing to run");
}
