//! The owner's two clocks (§5.4): the horizon's, which stands still while
//! the machine sleeps and can't be set ([`super::sys::HORIZON_CLOCK`]), and
//! the wall's, which is only ever shown. No horizon is worked out from a
//! wall time.

#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub trait Clock: Send + Sync {
    /// The horizon's clock, in milliseconds from an arbitrary start.
    fn mono_ms(&self) -> u64;
    /// The wall's, in milliseconds since 1970: kept to be shown.
    fn wall_ms(&self) -> u64;
}

/// The machine's clocks.
#[derive(Clone, Copy, Debug, Default)]
pub struct System;

impl Clock for System {
    fn mono_ms(&self) -> u64 {
        super::sys::mono_ms()
    }

    fn wall_ms(&self) -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
    }
}

#[cfg(test)]
/// Clocks a test moves by hand: a suspend moves the wall and not the
/// horizon's; a clock set forward or back moves only the wall.
#[derive(Clone, Debug, Default)]
pub struct Hand {
    mono: Arc<AtomicU64>,
    wall: Arc<AtomicU64>,
}

#[cfg(test)]
impl Hand {
    pub fn new(mono: u64, wall: u64) -> Self {
        Hand { mono: Arc::new(AtomicU64::new(mono)), wall: Arc::new(AtomicU64::new(wall)) }
    }

    /// Time passes: both move.
    pub fn pass(&self, ms: u64) {
        self.mono.fetch_add(ms, Ordering::SeqCst);
        self.wall.fetch_add(ms, Ordering::SeqCst);
    }

    /// The wall is set (or a suspend ends): only it moves.
    pub fn set_wall(&self, wall: u64) {
        self.wall.store(wall, Ordering::SeqCst);
    }

    /// Another boot of the machine: the horizon's clock starts again.
    pub fn reboot(&self, mono: u64) {
        self.mono.store(mono, Ordering::SeqCst);
    }
}

#[cfg(test)]
impl Clock for Hand {
    fn mono_ms(&self) -> u64 {
        self.mono.load(Ordering::SeqCst)
    }

    fn wall_ms(&self) -> u64 {
        self.wall.load(Ordering::SeqCst)
    }
}

/// A wall time as it is shown: `01:02 UTC` (an extension isn't told the
/// user's time zone: the host passes no `TZ`), or `3 Nov 01:02 UTC` when it
/// isn't today's.
pub fn shown(at_ms: u64, now_ms: u64) -> String {
    let (d, hm) = (at_ms / 86_400_000, at_ms % 86_400_000);
    let (h, m) = (hm / 3_600_000, hm % 3_600_000 / 60_000);
    if d == now_ms / 86_400_000 {
        return format!("{h:02}:{m:02} UTC");
    }
    let (_, month, day) = civil(d as i64);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{day} {} {h:02}:{m:02} UTC", MONTHS[month as usize - 1])
}

/// A day since 1970 as (year, month, day): Howard Hinnant's `civil_from_days`.
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}
