//! The daemon host's clocks, as the request id reads them (`docs/control.md`
//! §3.6): its boot tag, and its boot clock in ms, which counts sleep. The
//! CLI mints with these and the relay checks with these, so a genuine id is
//! never from the future.
//!
//! - Linux: `/proc/sys/kernel/random/boot_id`, and `CLOCK_BOOTTIME`.
//! - macOS: `kern.boottime`, and `CLOCK_MONOTONIC`, which Apple's
//!   `clock_gettime(3)` documents as continuing while asleep.

use std::io;

use cards_spec::control::rid::{BootTag, Clock};

#[cfg(any(target_os = "linux", target_os = "android"))]
pub const BOOT_CLOCK: (libc::clockid_t, &str) = (libc::CLOCK_BOOTTIME, "CLOCK_BOOTTIME");
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub const BOOT_CLOCK: (libc::clockid_t, &str) = (libc::CLOCK_MONOTONIC, "CLOCK_MONOTONIC");

/// The boot clock, in ms.
pub fn boot_ms() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is a valid timespec to write into, and the clock id is
    // one this platform has.
    let r = unsafe { libc::clock_gettime(BOOT_CLOCK.0, &mut ts) };
    assert_eq!(r, 0, "{} can't be read", BOOT_CLOCK.1);
    (ts.tv_sec as u64).saturating_mul(1000).saturating_add(ts.tv_nsec as u64 / 1_000_000)
}

/// This boot's tag.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn boot_tag() -> io::Result<BootTag> {
    let text = std::fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    BootTag::linux(&text).ok_or_else(|| io::Error::other(format!("boot_id {text:?} isn't a uuid")))
}

/// This boot's tag.
#[cfg(target_vendor = "apple")]
pub fn boot_tag() -> io::Result<BootTag> {
    let mut tv = libc::timeval { tv_sec: 0, tv_usec: 0 };
    let mut len = std::mem::size_of::<libc::timeval>();
    let name = c"kern.boottime";
    // SAFETY: `tv` is a timeval of `len` bytes to write into; no new value.
    let r = unsafe { libc::sysctlbyname(name.as_ptr(), (&raw mut tv).cast(), &mut len, std::ptr::null_mut(), 0) };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    BootTag::macos(i64::from(tv.tv_sec), i64::from(tv.tv_usec)).ok_or_else(|| io::Error::other("kern.boottime out of range"))
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
pub fn boot_tag() -> io::Result<BootTag> {
    Err(io::Error::other("no boot id on this platform"))
}

/// Now, on this host: its boot tag (read once) and its boot clock.
pub fn now() -> io::Result<Clock> {
    Ok(Clock { boot: boot_tag()?, ms: boot_ms() })
}
