//! The daemon host's clocks, as the request id reads them (`docs/control.md`
//! §3.6): its boot tag, and its boot clock in ms, which counts sleep. The
//! CLI mints with these and the relay checks with these, so a genuine id is
//! never from the future.
//!
//! - Linux: `/proc/sys/kernel/random/boot_id`, and `CLOCK_BOOTTIME`.
//! - macOS: `kern.boottime`, and `CLOCK_MONOTONIC`, which Apple's
//!   `clock_gettime(3)` documents as continuing while asleep.
#![allow(unused, clippy::all)]
// Red: every body is `todo!()` until the next commit.

use std::io;

use cards_spec::control::rid::{BootTag, Clock};

#[cfg(any(target_os = "linux", target_os = "android"))]
pub const BOOT_CLOCK: (libc::clockid_t, &str) = (libc::CLOCK_BOOTTIME, "CLOCK_BOOTTIME");
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub const BOOT_CLOCK: (libc::clockid_t, &str) = (libc::CLOCK_MONOTONIC, "CLOCK_MONOTONIC");

/// The boot clock, in ms.
pub fn boot_ms() -> u64 {
    todo!()
}

/// This boot's tag.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn boot_tag() -> io::Result<BootTag> {
    todo!()
}

/// This boot's tag.
#[cfg(target_vendor = "apple")]
pub fn boot_tag() -> io::Result<BootTag> {
    todo!()
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
pub fn boot_tag() -> io::Result<BootTag> {
    todo!()
}

/// Now, on this host: its boot tag (read once) and its boot clock.
pub fn now() -> io::Result<Clock> {
    todo!()
}
