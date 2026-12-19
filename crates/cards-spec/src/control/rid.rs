//! The request id (§3.6): `r1-<boot>-<ms>-<rand>`. `<boot>` is 8 hex of
//! the daemon host's boot id, `<ms>` that host's boot clock in ms, in
//! decimal, and `<rand>` 16 to 32 hex of randomness (32 when minted). The
//! CLI mints it and the relay checks it against the same system-wide clock,
//! so a genuine id is never from the future. The desk never compares it with
//! its own clock.

use serde::{Serialize, Serializer};

use super::HORIZON_MS;
use super::code::{Code, Fault, Why};
use crate::block::{hex, unhex};

/// Its version tag, first.
pub const PREFIX: &str = "r1-";
/// The random part: at least 64 bits, at most 128.
pub const RAND_MIN_HEX: usize = 16;
pub const RAND_MAX_HEX: usize = 32;
/// `<ms>` in decimal, at most `u64::MAX`'s 20 digits.
const MS_MAX_DIGITS: usize = 20;
/// The longest id: `r1-`, 8 hex, `-`, 20 digits, `-`, 32 hex.
pub const MAX_LEN: usize = PREFIX.len() + 8 + 1 + MS_MAX_DIGITS + 1 + RAND_MAX_HEX;

/// 8 hex of a host's boot id (§3.6). The same on every reading within one
/// boot of the host, and (almost surely) another after a reboot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BootTag([u8; 4]);

impl BootTag {
    /// Linux: `/proc/sys/kernel/random/boot_id`, a UUID, read whole (a
    /// trailing newline is dropped). Its first 8 hex digits, lowercased.
    /// `None` unless it is a UUID: 8-4-4-4-12 hex digits.
    pub fn linux(boot_id: &str) -> Option<Self> {
        let s = boot_id.strip_suffix('\n').unwrap_or(boot_id);
        let groups: Vec<&str> = s.split('-').collect();
        let shape =
            groups.len() == 5 && groups.iter().zip([8, 4, 4, 4, 12]).all(|(g, n)| g.len() == n && g.bytes().all(|b| b.is_ascii_hexdigit()));
        if !shape {
            return None;
        }
        unhex::<4>(&groups[0].to_ascii_lowercase()).map(BootTag)
    }

    /// macOS: `kern.boottime`, a `timeval`, rounded to whole seconds (half
    /// up, so a reading 1 µs either side of a half second can't split one
    /// boot in two), as the low 32 bits of that second, big-endian. `None`
    /// for a time before the epoch or a `usec` outside a second.
    pub fn macos(sec: i64, usec: i64) -> Option<Self> {
        if sec < 0 || !(0..1_000_000).contains(&usec) {
            return None;
        }
        let rounded = sec as u64 + u64::from(usec >= 500_000);
        Some(BootTag((rounded as u32).to_be_bytes()))
    }

    /// Exactly 8 lowercase hex digits.
    pub fn parse(s: &str) -> Option<Self> {
        unhex::<4>(s).map(BootTag)
    }
}

impl std::fmt::Display for BootTag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&hex(&self.0))
    }
}

/// A reading of the host's clocks: its boot tag and its boot clock in ms
/// (`CLOCK_BOOTTIME` on Linux, `CLOCK_MONOTONIC` on macOS, which counts
/// sleep).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub boot: BootTag,
    pub ms: u64,
}

/// One request id. Two are the same id exactly when their text is.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RequestId {
    boot: BootTag,
    ms: u64,
    text: String,
}

impl RequestId {
    /// A fresh id at `now`, with 128 random bits from the caller.
    pub fn mint(now: Clock, random: [u8; 16]) -> Self {
        let text = format!("{PREFIX}{}-{}-{}", now.boot, now.ms, hex(&random));
        RequestId { boot: now.boot, ms: now.ms, text }
    }

    /// The grammar alone: `r1-`, 8 lowercase hex, `-`, the ms in decimal
    /// with no leading zero (`0` alone is zero) and at most `u64::MAX`, `-`,
    /// then lowercase hex. A random part under [`RAND_MIN_HEX`] digits is
    /// `bad_request` too (§3.6), and so is one over [`RAND_MAX_HEX`].
    pub fn parse(s: &str) -> Result<Self, Fault> {
        let bad = Fault::plain(Code::BadRequest);
        if s.len() > MAX_LEN {
            return Err(bad);
        }
        let rest = s.strip_prefix(PREFIX).ok_or(bad)?;
        let (boot, rest) = rest.split_once('-').ok_or(bad)?;
        let (ms, rand) = rest.split_once('-').ok_or(bad)?;
        let boot = BootTag::parse(boot).ok_or(bad)?;
        let digits = !ms.is_empty() && ms.len() <= MS_MAX_DIGITS && ms.bytes().all(|b| b.is_ascii_digit());
        if !digits || (ms.len() > 1 && ms.starts_with('0')) {
            return Err(bad);
        }
        let ms: u64 = ms.parse().map_err(|_| bad)?;
        let hexits = rand.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !hexits || !(RAND_MIN_HEX..=RAND_MAX_HEX).contains(&rand.len()) {
            return Err(bad);
        }
        Ok(RequestId { boot, ms, text: s.to_string() })
    }

    pub fn boot(&self) -> BootTag {
        self.boot
    }

    /// When it was minted, on its host's boot clock.
    pub fn ms(&self) -> u64 {
        self.ms
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The relay's first check of every id (§3.6), at `now`. From another
    /// boot, or `now` at or past its mint plus H: `unknown_outcome:
    /// expired`. From the future at all: `bad_request`. An id is accepted
    /// from its mint until just before mint + H, which is when the routing
    /// log lets it go.
    pub fn check(&self, now: Clock) -> Result<(), Fault> {
        if self.boot != now.boot {
            return Err(Fault::with(Code::UnknownOutcome, Why::Expired));
        }
        let Some(age) = now.ms.checked_sub(self.ms) else {
            return Err(Fault::plain(Code::BadRequest));
        };
        if age >= HORIZON_MS {
            return Err(Fault::with(Code::UnknownOutcome, Why::Expired));
        }
        Ok(())
    }

    /// When it expires, on its host's boot clock: mint + H (saturating).
    pub fn expires_ms(&self) -> u64 {
        self.ms.saturating_add(HORIZON_MS)
    }
}

impl std::fmt::Display for RequestId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl Serialize for RequestId {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.text)
    }
}

impl<'de> serde::Deserialize<'de> for RequestId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = <std::borrow::Cow<'de, str>>::deserialize(d)?;
        RequestId::parse(&s).map_err(|_| serde::de::Error::custom("not a request id (r1-<8 hex>-<ms>-<16 to 32 hex>)"))
    }
}
