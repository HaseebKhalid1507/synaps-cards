//! Selectors (§2.3): `--desk`, `--window`, `--pane`, `--tab`, or one path,
//! `--target 3fa91c/w1/p2/t7`; `--showing <chat>`; a tab's relative forms.
//! The CLI reads them into one [`Target`], which is what the wire carries
//! and what an attempt's `op` hashes, so `--target 3fa91c/w1` and `--desk
//! 3fa91c --window w1` are one target. The relay resolves the desk (§2.5);
//! the desk resolves the rest in the admission's UI turn.

use serde::{Deserialize, Serialize, Serializer};

use super::HOST_MAX;
use super::ids::{DeskId, PaneId, SHORT_HEX, TabId, WindowId};
use crate::Error;

/// A number from 1, in decimal with no leading zero, at most `u64::MAX`.
pub(crate) fn positive(s: &str) -> Option<u64> {
    unimplemented!("C1a")
}

pub(crate) fn host_label(s: &str) -> bool {
    unimplemented!("C1a")
}

/// How a desk is named (§2.1): by a hex prefix of its instance (6 to 32
/// digits after `desktop-`, with or without that prefix), or by its host.
/// The full instance is the prefix of 32.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum DeskSel {
    /// Lowercase hex, 6 to 32 digits.
    Prefix(String),
    /// A host label: 1 to [`HOST_MAX`] bytes of ASCII letters, digits, `.`,
    /// `_` and `-`, from a letter or digit.
    Host(String),
}

impl DeskSel {
    pub fn parse(s: &str) -> Option<Self> {
        unimplemented!("C1a")
    }

    /// Whether it names the desk `id` on `host`. A prefix also names a desk
    /// whose host is spelled the same: a host label can look like hex, and
    /// then both readings count. The relay takes the desk only when exactly
    /// one connected desk matches; otherwise `ambiguous`, with the list
    /// (§2.1). So a host names a desk only while it has exactly one.
    pub fn matches(&self, id: &DeskId, host: &str) -> bool {
        unimplemented!("C1a")
    }

    pub fn as_str(&self) -> &str {
        match self {
            DeskSel::Prefix(s) | DeskSel::Host(s) => s,
        }
    }
}

/// A tab, by id or relative to the pane's current tab (§2.3). On the wire,
/// `t7`, `next`, `prev`, `last` or `nth:3` (from 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TabSel {
    Id(TabId),
    Nth(u32),
    Next,
    Prev,
    Last,
}

impl TabSel {
    pub fn parse(s: &str) -> Option<Self> {
        unimplemented!("C1a")
    }
}

impl std::fmt::Display for TabSel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TabSel::Id(t) => write!(f, "{t}"),
            TabSel::Nth(n) => write!(f, "nth:{n}"),
            TabSel::Next => f.write_str("next"),
            TabSel::Prev => f.write_str("prev"),
            TabSel::Last => f.write_str("last"),
        }
    }
}

/// A chat, as `--showing` names it: its session id or its name. **Reading:**
/// §2.3 gives no grammar; this takes 1 to [`CHAT_MAX`] bytes of ASCII
/// letters, digits, `.`, `_`, `:` and `-`, which holds every session id and
/// every chat name (`[a-z0-9-]{1,40}`, §4.7).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Chat(String);

pub const CHAT_MAX: usize = 128;

impl Chat {
    pub fn parse(s: &str) -> Option<Self> {
        unimplemented!("C1a")
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

macro_rules! text_serde {
    ($name:ident, $what:literal) => {
        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = <std::borrow::Cow<'de, str>>::deserialize(d)?;
                $name::parse(&s).ok_or_else(|| serde::de::Error::custom(format_args!("not {}: {s:?}", $what)))
            }
        }
    };
}

impl std::fmt::Display for DeskSel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::fmt::Display for Chat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

text_serde!(DeskSel, "a desk (a hex prefix of 6 or more, or a host)");
text_serde!(TabSel, "a tab (t<n>, next, prev, last or nth:<n>)");
text_serde!(Chat, "a chat (a session id or name)");

/// A call's target as given (§2.3), every level optional. Its JSON is the
/// object the wire carries, its keys in this order, an absent level left
/// out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desk: Option<DeskSel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<PaneId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<TabSel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub showing: Option<Chat>,
}

/// The CLI's selector flags, as typed.
#[derive(Clone, Debug, Default)]
pub struct Flags<'a> {
    pub target: Option<&'a str>,
    pub desk: Option<&'a str>,
    pub window: Option<&'a str>,
    pub pane: Option<&'a str>,
    pub tab: Option<&'a str>,
    pub showing: Option<&'a str>,
}

impl Target {
    /// The flags as one target. `--target` is a path: a desk, then
    /// optionally `w<n>`, `p<n>` and `t<n>`, in that order, separated by
    /// `/`. Each level is named at most once, by the path or by its own
    /// flag. `--showing` picks the desk and window, so it takes neither.
    pub fn from_flags(f: &Flags) -> Result<Target, Error> {
        unimplemented!("C1a")
    }

    /// Whether a retry's selectors agree with the route its id is pinned to
    /// (§3.6): the desk, if named, names that desk, and the window, if
    /// named, is that window. Otherwise the relay answers `conflict`. Panes
    /// and tabs are the desk's to judge: they are in the `op`.
    pub fn agrees(&self, desk: &DeskId, host: &str, window: WindowId) -> bool {
        unimplemented!("C1a")
    }
}
