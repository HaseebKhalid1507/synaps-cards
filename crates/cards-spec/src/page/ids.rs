//! The identities of §1.1. Every approval, cached value and result in flight
//! is tied to these, and never to a name, a path, a pid or a title.
//!
//! Durable: [`StoreId`], [`Inc`], [`Def`], [`Tgt`], [`BindId`]. Transient:
//! [`Boot`], [`LeaseId`] (and the daemon's life, the actor and the
//! attachment, which are the desk's). Minted ids take their random bytes
//! from the caller (this crate does no I/O). A digest is a reference, not a
//! credential (§1.1).

use serde::{Serialize, Serializer};

use crate::block::{hex, unhex};
use crate::digest::sha256;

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
    };
}

token!(
    /// One page store: one profile's `pages/` on one machine. `st-` and 32
    /// hex, kept in `store.json`.
    StoreId,
    "st-",
    16
);
token!(
    /// One incarnation of a page: `pg-` and 24 hex. A restore keeps it; an
    /// id made again after a delete gets a new one.
    Inc,
    "pg-",
    12
);
token!(
    /// One lease: one connection's leave to read one outside file. `ls-`
    /// and 12 hex.
    LeaseId,
    "ls-",
    6
);
token!(
    /// One choice of the page's chat: `cb-` and 16 hex.
    BindId,
    "cb-",
    8
);
token!(
    /// One run of the process that owns a store: a fence on replies and
    /// cursors, never part of a drawn value's lineage. **Reading:** §1.1
    /// gives no form; this is `bt-` and 16 hex.
    Boot,
    "bt-",
    8
);

/// The last revision a version can name: a count in this crate's grammar
/// is at most 9 digits. A change a second would reach it in 31 years.
pub const REV_MAX: u32 = 999_999_999;

/// One revision of one incarnation (§1.1): the incarnation's 24 hex, a dot,
/// and `rev` (`5b1e0c9a77d24f08a3c61e2d.14`). The precondition of every
/// change and delete; to the model one opaque token.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ver {
    pub inc: Inc,
    pub rev: u32,
}

impl Ver {
    /// Exactly 24 lowercase hex, `.`, and a revision in decimal with no
    /// leading zero, from 1. Anything else is no version: the model copies
    /// it whole, and a miscopied one is refused (§5.6).
    pub fn parse(s: &str) -> Option<Self> {
        let (h, rev) = s.split_once('.')?;
        let inc = Inc(unhex::<12>(h)?);
        let (rev, rest) = crate::block::decimal(rev)?;
        rest.is_empty().then_some(Ver { inc, rev })
    }
}

impl std::fmt::Display for Ver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.inc.hex(), self.rev)
    }
}

impl Serialize for Ver {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

macro_rules! digest16 {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name([u8; 8]);

        impl $name {
            /// 16 lowercase hex digits.
            pub fn parse(s: &str) -> Option<Self> {
                unhex::<8>(s).map($name)
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&hex(&self.0))
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }
    };
}

digest16!(
    /// One source definition (§1.1): the first 16 hex of SHA-256 over
    /// `pages/1`, NUL, the source's name, NUL, its normalized JSON.
    Def
);
digest16!(
    /// The canonical destination of a file outside the page's folder, as
    /// the extension resolved it: the first 16 hex of SHA-256 over that
    /// path's bytes.
    Tgt
);

impl Def {
    /// A source's definition, from its name and its normalized compact
    /// JSON (`Source::def` gives both).
    pub fn of(name: &str, normalized: &[u8]) -> Self {
        let mut pre = Vec::with_capacity(9 + name.len() + normalized.len());
        pre.extend_from_slice(b"pages/1\0");
        pre.extend_from_slice(name.as_bytes());
        pre.push(0);
        pre.extend_from_slice(normalized);
        Def(first8(&pre))
    }
}

impl Tgt {
    pub fn of(path: &[u8]) -> Self {
        Tgt(first8(path))
    }
}

fn first8(data: &[u8]) -> [u8; 8] {
    let mut out = [0u8; 8];
    out.copy_from_slice(&sha256(data)[..8]);
    out
}

/// A conversation: the journal id the host gives in `tool.call` (§1.1). It
/// changes at a compaction. **Reading:** the host gives no grammar; this
/// takes 1 to [`CONV_MAX`] bytes of printable ASCII with no space, no `"`
/// and no `\`, which every journal id the daemon writes is
/// (`20261203-212004-9f3a`, 20 bytes). So JSON writes it as it is, byte for
/// byte, and 64 keeps §1.10's bound true: a marker with ten receipts, each
/// conversation at its longest, is at most 2 KiB beside its folder.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Conv(String);

pub const CONV_MAX: usize = 64;

impl Conv {
    pub fn parse(s: &str) -> Option<Self> {
        let ok = !s.is_empty() && s.len() <= CONV_MAX && s.bytes().all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\');
        ok.then(|| Conv(s.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Conv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for Conv {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}
