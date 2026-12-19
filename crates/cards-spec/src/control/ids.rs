//! The ids of §2.1. Desks and grants are random and never reused; windows,
//! panes and tabs are counters the desk never reuses within its process.
//! Random bytes come from the caller.

use serde::{Serialize, Serializer};

use crate::block::{hex, unhex};

macro_rules! token {
    ($(#[$m:meta])* $name:ident, $prefix:literal, $n:literal) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name([u8; $n]);

        impl $name {
            /// Its prefix and its hex digits' count.
            pub const PREFIX: &'static str = $prefix;
            pub const HEX: usize = 2 * $n;

            /// From the OS's random source (the caller's).
            pub fn mint(random: [u8; $n]) -> Self {
                $name(random)
            }

            /// The prefix, then exactly [`Self::HEX`] lowercase hex digits.
            pub fn parse(s: &str) -> Option<Self> {
                unhex::<$n>(s.strip_prefix($prefix)?).map($name)
            }

            /// The hex digits alone.
            pub fn hex(&self) -> String {
                hex(&self.0)
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}{}", $prefix, self.hex())
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = <std::borrow::Cow<'de, str>>::deserialize(d)?;
                $name::parse(&s).ok_or_else(|| {
                    serde::de::Error::custom(format_args!("not a {} ({}<{} hex>)", stringify!($name), $prefix, 2 * $n))
                })
            }
        }
    };
}

token!(
    /// A desk: its instance, `desktop-` and 32 hex (F18).
    DeskId,
    "desktop-",
    16
);
token!(
    /// A grant: one switch of Any on, for one window (§4.2). `g` and 16 hex.
    GrantId,
    "g",
    8
);
token!(
    /// One bind of the relay's socket (§2.1): 32 hex, no prefix.
    RelayBoot,
    "",
    16
);

/// How many hex digits a desk's short name shows (§2.1), and the fewest a
/// prefix that names a desk may have.
pub const SHORT_HEX: usize = 6;

impl DeskId {
    /// As the chip and `--human` show it: the first 6 hex after the prefix.
    pub fn short(&self) -> String {
        self.hex()[..SHORT_HEX].to_string()
    }
}

macro_rules! counter {
    ($(#[$m:meta])* $name:ident, $prefix:literal) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(u64);

        impl $name {
            pub const PREFIX: char = $prefix;

            /// `None` for 0: counters start at 1.
            pub fn new(n: u64) -> Option<Self> {
                (n > 0).then_some($name(n))
            }

            pub fn get(self) -> u64 {
                self.0
            }

            /// The prefix, then a number from 1 in decimal with no leading
            /// zero, at most `u64::MAX`.
            pub fn parse(s: &str) -> Option<Self> {
                $name::new(super::target::positive(s.strip_prefix($prefix)?)?)
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}{}", $prefix, self.0)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = <std::borrow::Cow<'de, str>>::deserialize(d)?;
                $name::parse(&s).ok_or_else(|| serde::de::Error::custom(format_args!("not a {} ({}<n>)", stringify!($name), $prefix)))
            }
        }
    };
}

counter!(
    /// A window of a desk process: `w1`, `w2`, …
    WindowId,
    'w'
);
counter!(
    /// One incarnation of a pane: `p1`, `p2`, … never reused in the
    /// process, though the pane's slot is (F2).
    PaneId,
    'p'
);
counter!(
    /// One open incarnation of a tab: `t1`, `t2`, … A reopened tab gets a
    /// new one (F3).
    TabId,
    't'
);
