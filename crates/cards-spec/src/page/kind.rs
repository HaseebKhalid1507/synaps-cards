//! The block kinds of `pages/1` (§2.3): their bodies, their bounds, and what
//! each bindable path takes ([`Shape`]).
//!
//! A body is checked against its block's `bind` ([`Bound`]): **a bound path
//! takes no typed value** (§2.2), and a field its kind requires may be
//! absent while it is bound. No default is filled at a bindable path: a
//! default is a typed value nobody typed.
//!
//! **Readings** (§2.3 sketches the bodies; these complete them):
//! - a tile's `value`, a status's `text`, a markdown's `text` and a
//!   progress's `n` and `of` are required unless bound; every other
//!   bindable path is optional;
//! - a markdown's `rows` is for a bound text only;
//! - a series' label is at most [`SERIES_LABEL_MAX`]; a table's cell a
//!   string of at most [`CELL_MAX`] or a number, keyed by a column's key or
//!   the `state_key`; a column's `key` that is its id is absent;
//! - a `states` map's word is 1 to [`STATE_WORD_MAX`] characters;
//! - a form field's `value` is the agent's suggestion: text for `text`,
//!   `long` and `choice` (one of its options), `true` or `false` for
//!   `check`, and a number for `number` (a JSON number or its text, kept as
//!   canonical text) within its `min` and `max`; `submit:{save:true}` takes
//!   no label (the desk's button says `SAVE`); a `tell`'s `{id}` names a
//!   field;
//! - a button's `style` is `plain` unless given; `refresh` names 1 to 8 of
//!   the page's sources, never `saved`;
//! - an empty optional list (`series`, `items`, `x`, `lines`, `points`,
//!   `marks`, `keys`, `states`, `options`) is absent, as an empty optional
//!   string is.

use super::{key_at, known};
use std::collections::{BTreeMap, BTreeSet};

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use super::select::{self, Selector};
use super::small;
use crate::Error;
use crate::block::{Author, ItemId, Num, PlanBody, item_id, join, list, num, object};
use crate::digest::Digest;
use crate::doc::{json_quote, quote, string};
use crate::sanitize::{Lines, char_len, refused_char};

// ── Bounds (§2.3) ─────────────────────────────────────────────────────────

pub const MARKDOWN_MAX_BYTES: usize = 16 * 1024;
pub const MARKDOWN_LINES_MAX: usize = 400;
/// A bound markdown's drawn text, in bytes of UTF-8 (§2.3).
pub const MARKDOWN_DRAWN_MAX: usize = 64 * 1024;
pub const MARKDOWN_ROWS: (u32, u32) = (4, 24);
pub const TILES_MIN: usize = 1;
pub const TILES_MAX: usize = 6;
pub const TILE_LABEL_MAX: usize = 60;
pub const TILE_VALUE_MAX: usize = 24;
pub const TILE_UNIT_MAX: usize = 16;
pub const TILE_SERIES_MAX: usize = 32;
pub const STATS_MAX_BYTES: usize = 2 * 1024;
pub const STATUS_TEXT_MAX: usize = 80;
pub const STATUS_DETAIL_MAX: usize = 120;
pub const PROGRESS_MAX: u32 = 1_000_000;
pub const STATUS_MAX_BYTES: usize = 512;
pub const PLAN_MAX_BYTES: usize = 4 * 1024;
pub const LIST_ITEMS_MAX: usize = 100;
pub const LIST_DRAWN_MAX: usize = 200;
pub const LIST_LABEL_MAX: usize = 120;
pub const LIST_NOTE_MAX: usize = 120;
pub const LIST_META_MAX: usize = 40;
pub const STATES_MAX: usize = 12;
pub const STATE_WORD_MAX: usize = 40;
pub const LIST_ROWS: (u32, u32) = (3, 20);
pub const LIST_MAX_BYTES: usize = 16 * 1024;
pub const COLUMNS_MIN: usize = 1;
pub const COLUMNS_MAX: usize = 8;
pub const COLUMN_LABEL_MAX: usize = 40;
pub const TABLE_ROWS_MAX: usize = 200;
pub const TABLE_DRAWN_MAX: usize = 500;
pub const CELL_MAX: usize = 120;
pub const TABLE_MAX_BYTES: usize = 32 * 1024;
pub const X_MAX: usize = 240;
pub const X_LABEL_MAX: usize = 16;
pub const SERIES_MIN: usize = 1;
pub const SERIES_MAX: usize = 4;
pub const SERIES_LABEL_MAX: usize = 40;
pub const POINTS_MAX: usize = 240;
pub const MARKS_MAX: usize = 2;
pub const MARK_LABEL_MAX: usize = 16;
pub const CHART_UNIT_MAX: usize = 16;
pub const CHART_MAX_BYTES: usize = 24 * 1024;
pub const LOG_LINES_MAX: usize = 100;
pub const LOG_DRAWN_MAX: usize = 500;
pub const LOG_LINE_MAX: usize = 240;
pub const LOG_ROWS: (u32, u32) = (6, 24);
pub const LOG_MAX_BYTES: usize = 24 * 1024;
pub const CHAT_MAX_BYTES: usize = 64;
pub const BUTTONS_MIN: usize = 1;
pub const BUTTONS_MAX: usize = 6;
pub const BUTTON_LABEL_MAX: usize = 40;
pub const BUTTON_NOTE_MAX: usize = 160;
pub const TELL_MAX: usize = 500;
pub const REFRESH_MAX: usize = 8;
pub const ACTIONS_MAX_BYTES: usize = 4 * 1024;
pub const FIELDS_MIN: usize = 1;
pub const FIELDS_MAX: usize = 5;
pub const FIELD_LABEL_MAX: usize = crate::FIELD_LABEL_MAX;
pub const CHOICES_MIN: usize = 2;
pub const CHOICES_MAX: usize = 6;
pub const CHOICE_MAX: usize = 60;
pub const SUBMIT_LABEL_MAX: usize = 40;
pub const FORM_MAX_BYTES: usize = 4 * 1024;

macro_rules! words {
    ($(#[$m:meta])* $name:ident, $what:literal, [$($v:ident = $s:literal),+ $(,)?]) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum $name { $($v),+ }

        impl $name {
            /// Its words, in the design's order.
            pub const ALL: &'static [&'static str] = &[$($s),+];
            /// What a refusal calls one.
            pub const WHAT: &'static str = $what;

            pub fn parse(s: &str) -> Option<Self> {
                match s {
                    $($s => Some(Self::$v),)+
                    _ => None,
                }
            }

            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$v => $s),+
                }
            }

            /// One of its words at `path`, or the refusal that lists them.
            #[allow(dead_code, reason = "a kind is read with its offer, in call.rs")]
            fn read(v: &Value, path: &str) -> Result<Self, Error> {
                word(v, path, Self::ALL, Self::WHAT).map(|w| Self::parse(w).expect("a listed word parses"))
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.as_str())
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

words!(
    /// A block's kind (§2.3).
    Kind,
    "a kind",
    [
        Markdown = "markdown",
        Stats = "stats",
        Status = "status",
        Plan = "plan",
        List = "list",
        Table = "table",
        Chart = "chart",
        Log = "log",
        Chat = "chat",
        Actions = "actions",
        Form = "form",
    ]
);
words!(TileState, "a tile state", [Ok = "ok", Warn = "warn", Bad = "bad", Neutral = "neutral"]);
words!(StatusState, "a status state", [Working = "working", Waiting = "waiting", Blocked = "blocked", Done = "done"]);
words!(ListState, "a list state", [Ok = "ok", Warn = "warn", Bad = "bad", Working = "working", Waiting = "waiting", Neutral = "neutral"]);
words!(
    /// How the desk formats a number when it draws (§3.4).
    Fmt,
    "a format",
    [
        Usd = "usd",
        Usd0 = "usd0",
        Pct = "pct",
        Int = "int",
        Num1 = "num1",
        Num2 = "num2",
        Tokens = "tokens",
        Bytes = "bytes",
        Ms = "ms",
        Dur = "dur",
        Time = "time",
        Date = "date",
    ]
);
words!(Plot, "a plot", [Bars = "bars", Stack = "stack", Line = "line"]);
words!(Height, "a height", [S = "s", M = "m", L = "l"]);
words!(Align, "an alignment", [L = "l", R = "r"]);
words!(Style, "a style", [Plain = "plain", Primary = "primary", Danger = "danger"]);
words!(FieldType, "a field type", [Text = "text", Long = "long", Check = "check", Choice = "choice", Number = "number"]);

impl Kind {
    /// The body's cap, its normalized compact JSON in bytes.
    pub fn max_bytes(self) -> usize {
        match self {
            Kind::Markdown => MARKDOWN_MAX_BYTES,
            Kind::Stats => STATS_MAX_BYTES,
            Kind::Status => STATUS_MAX_BYTES,
            Kind::Plan => PLAN_MAX_BYTES,
            Kind::List => LIST_MAX_BYTES,
            Kind::Table => TABLE_MAX_BYTES,
            Kind::Chart => CHART_MAX_BYTES,
            Kind::Log => LOG_MAX_BYTES,
            Kind::Chat => CHAT_MAX_BYTES,
            Kind::Actions => ACTIONS_MAX_BYTES,
            Kind::Form => FORM_MAX_BYTES,
        }
    }

    /// Its bindable paths, as a refusal lists them (§2.3).
    pub fn binds(self) -> &'static str {
        match self {
            Kind::Markdown => "text",
            Kind::Stats => "tiles.<id>.value, tiles.<id>.was, tiles.<id>.state, tiles.<id>.series",
            Kind::Status => "text, detail, progress.n, progress.of, state",
            Kind::List => "items",
            Kind::Table => "rows",
            Kind::Chart => "x, series.<id>.points, marks.<id>.y",
            Kind::Log => "lines",
            Kind::Plan | Kind::Chat | Kind::Actions | Kind::Form => "nothing",
        }
    }

    /// The lists whose items have ids, which a patch names by id (§2.3).
    pub fn item_lists(self) -> &'static [&'static str] {
        match self {
            Kind::Stats => &["tiles"],
            Kind::Plan => &["steps"],
            Kind::List => &["items"],
            Kind::Table => &["columns", "rows"],
            Kind::Chart => &["series", "marks"],
            Kind::Actions => &["buttons"],
            Kind::Form => &["fields"],
            Kind::Markdown | Kind::Status | Kind::Log | Kind::Chat => &[],
        }
    }

    /// The kind with its article, for a refusal: `a chart`, `an actions`.
    pub fn a(self) -> String {
        let article = if self.as_str().starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
        format!("{article} {self}")
    }

    /// A list that rolls (§2.3): an append past its cap keeps the newest.
    /// `field` is the list's last path segment: `lines`, a series' `points`,
    /// a tile's `series`.
    pub fn rolls(self, field: &str) -> Option<usize> {
        match (self, field) {
            (Kind::Log, "lines") => Some(LOG_LINES_MAX),
            (Kind::Chart, "points") => Some(POINTS_MAX),
            (Kind::Stats, "series") => Some(TILE_SERIES_MAX),
            _ => None,
        }
    }
}

/// One of a word list's words at `path`, or the refusal that lists them.
fn word(v: &Value, path: &str, all: &'static [&'static str], what: &str) -> Result<&'static str, Error> {
    let words = all.join(", ");
    match v.as_str() {
        Some(s) => all.iter().copied().find(|w| *w == s).ok_or_else(|| Error::new(path, format!("{} is not {what} ({words})", quote(s)))),
        None => Err(Error::new(path, format!("must be {what} ({words})"))),
    }
}

// ── What a block's bind says to its body ─────────────────────────────────

/// A block's bound paths, as its body is checked against them.
#[derive(Clone, Copy, Debug)]
pub struct Bound<'a> {
    pub map: &'a BTreeMap<String, Selector>,
    /// Where a refusal for a typed value at a bound path points: the op
    /// (§2.2's example is `ops[0]: …`).
    pub at: &'a str,
}

impl<'a> Bound<'a> {
    pub fn is(&self, p: &str) -> bool {
        self.map.contains_key(p)
    }

    /// `o[key]`, refused when `p` is bound.
    fn typed<'v>(&self, o: &'v Map<String, Value>, key: &str, p: &str) -> Result<Option<&'v Value>, Error> {
        match (o.get(key), self.map.get(p)) {
            (Some(_), Some(sel)) => Err(Error::new(
                self.at,
                format!("{p} is bound to {}; drop the typed value (a bound value shows — until it is read)", sel.source),
            )),
            (v, _) => Ok(v),
        }
    }

    /// `o[key]`, which is required unless `p` is bound.
    fn needed<'v>(&self, o: &'v Map<String, Value>, key: &str, p: &str, path: &str) -> Result<Option<&'v Value>, Error> {
        match self.typed(o, key, p)? {
            None if !self.is(p) => Err(Error::new(join(path, key), "required; type it, or bind it to a source")),
            v => Ok(v),
        }
    }
}

// ── What a bound path takes ───────────────────────────────────────────────

/// What a bindable path draws, for fitting (§3.4).
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Text, sanitized and cut to `max` characters.
    Text {
        max: usize,
        lines: Lines,
    },
    /// A markdown's text: sanitized, its lines kept, and cut on a
    /// character's boundary to `bytes` bytes of UTF-8, its `…` counted.
    /// Every other text is capped in characters.
    Markdown {
        bytes: usize,
    },
    /// A tile's value or `was`: a number, or text cut to `max`.
    Value {
        max: usize,
    },
    Number,
    /// A word of `words` (after `map`), else `neutral`.
    State {
        words: &'static [&'static str],
        neutral: &'static str,
        map: BTreeMap<String, String>,
    },
    /// The start of a list, up to `cap` drawn.
    Start {
        cap: usize,
        row: RowShape,
    },
    /// The end of a list, up to `cap` drawn.
    End {
        cap: usize,
        elem: Elem,
    },
}

/// An end path's element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elem {
    /// A number, else a gap.
    Number,
    Label {
        max: usize,
    },
    Line {
        max: usize,
    },
}

/// A row's state: the key it is read from, the words it may be, the
/// neutral word, and the block's own map of words.
pub type RowState = (String, &'static [&'static str], &'static str, BTreeMap<String, String>);

/// What a row of a start path reads: each field from its key, cut to its
/// cap, and the state's key, words and map.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RowShape {
    pub fields: Vec<(String, String, usize)>,
    pub state: Option<RowState>,
}

// ── Bodies ────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MarkdownBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Tile {
    pub id: ItemId,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fmt: Option<Fmt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<TileState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series: Option<Vec<Num>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StatsBody {
    pub tiles: Vec<Tile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Progress {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub n: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StatusBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<StatusState>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ListItem {
    pub id: ItemId,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<ListState>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ListBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<ListItem>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub keys: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub states: BTreeMap<String, ListState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Column {
    pub id: ItemId,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fmt: Option<Fmt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
}

impl Column {
    /// The row key it reads: its `key`, else its id.
    pub fn reads(&self) -> &str {
        self.key.as_deref().unwrap_or(self.id.as_str())
    }
}

/// A typed table cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cell {
    Text(String),
    Num(Num),
}

impl Serialize for Cell {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Cell::Text(t) => s.serialize_str(t),
            Cell::Num(n) => n.serialize(s),
        }
    }
}

/// A typed row: its id, then its cells by key in byte order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: ItemId,
    pub cells: BTreeMap<String, Cell>,
}

impl Serialize for Row {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("id", &self.id)?;
        for (k, v) in &self.cells {
            m.serialize_entry(k, v)?;
        }
        m.end()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TableBody {
    pub columns: Vec<Column>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<Vec<Row>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows_shown: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_key: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub states: BTreeMap<String, ListState>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Series {
    pub id: ItemId,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<Option<Num>>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Mark {
    pub id: ItemId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<Num>,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChartBody {
    pub plot: Plot,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<Vec<String>>,
    pub series: Vec<Series>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub h: Option<Height>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LogBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<u32>,
}

/// `{"session":"self"}`: the only chat of `pages/1` (§4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChatBody;

impl Serialize for ChatBody {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(1))?;
        m.serialize_entry("session", "self")?;
        m.end()
    }
}

/// What a button does (§2.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Do {
    Tell(String),
    Halt,
    /// Every source, or those named.
    Refresh(Option<Vec<String>>),
}

impl Serialize for Do {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(1))?;
        match self {
            Do::Tell(t) => m.serialize_entry("tell", t)?,
            Do::Halt => m.serialize_entry("halt", &true)?,
            Do::Refresh(None) => m.serialize_entry("refresh", &true)?,
            Do::Refresh(Some(names)) => m.serialize_entry("refresh", names)?,
        }
        m.end()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Button {
    pub id: ItemId,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub style: Style,
    #[serde(rename = "do")]
    pub act: Do,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ActionsBody {
    pub buttons: Vec<Button>,
}

/// A field's suggested value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldValue {
    Text(String),
    Check(bool),
}

impl Serialize for FieldValue {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            FieldValue::Text(t) => s.serialize_str(t),
            FieldValue::Check(b) => s.serialize_bool(*b),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Field {
    pub id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub ty: FieldType,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<FieldValue>,
}

/// A form's submit (§2.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Submit {
    Tell { label: String, tell: String },
    Save,
}

impl Serialize for Submit {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Submit::Tell { label, tell } => {
                let mut m = s.serialize_map(Some(2))?;
                m.serialize_entry("label", label)?;
                m.serialize_entry("tell", tell)?;
                m.end()
            }
            Submit::Save => {
                let mut m = s.serialize_map(Some(1))?;
                m.serialize_entry("save", &true)?;
                m.end()
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FormBody {
    pub fields: Vec<Field>,
    pub submit: Submit,
}

impl FormBody {
    /// The form's schema (§2.5): the first 16 hex of SHA-256 over its
    /// fields' ids, types, labels, options, `min` and `max`, compact, as
    /// normalized. A save is checked against it.
    pub fn schema(&self) -> Digest {
        #[derive(Serialize)]
        struct S<'a> {
            id: &'a str,
            #[serde(rename = "type")]
            ty: FieldType,
            label: &'a str,
            #[serde(skip_serializing_if = "<[String]>::is_empty")]
            options: &'a [String],
            #[serde(skip_serializing_if = "Option::is_none")]
            min: Option<Num>,
            #[serde(skip_serializing_if = "Option::is_none")]
            max: Option<Num>,
        }
        let fields: Vec<S> =
            self.fields.iter().map(|f| S { id: &f.id, ty: f.ty, label: &f.label, options: &f.options, min: f.min, max: f.max }).collect();
        Digest::of(&serde_json::to_vec(&fields).expect("fields serialize"))
    }
}

/// A block's body, normalized.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Body {
    Markdown(MarkdownBody),
    Stats(StatsBody),
    Status(StatusBody),
    Plan(PlanBody),
    List(ListBody),
    Table(TableBody),
    Chart(ChartBody),
    Log(LogBody),
    Chat(ChatBody),
    Actions(ActionsBody),
    Form(FormBody),
}

impl Body {
    pub fn kind(&self) -> Kind {
        match self {
            Body::Markdown(_) => Kind::Markdown,
            Body::Stats(_) => Kind::Stats,
            Body::Status(_) => Kind::Status,
            Body::Plan(_) => Kind::Plan,
            Body::List(_) => Kind::List,
            Body::Table(_) => Kind::Table,
            Body::Chart(_) => Kind::Chart,
            Body::Log(_) => Kind::Log,
            Body::Chat(_) => Kind::Chat,
            Body::Actions(_) => Kind::Actions,
            Body::Form(_) => Kind::Form,
        }
    }

    /// Its normalized compact JSON's length: what the kind's cap bounds.
    pub fn bytes(&self) -> usize {
        serde_json::to_vec(self).map_or(usize::MAX, |v| v.len())
    }

    /// Validate and normalize a body of `kind`, against its block's bound
    /// paths. `path` names it in a refusal.
    pub fn parse(kind: Kind, v: &Value, path: &str, b: Bound) -> Result<Body, Error> {
        let shape = match kind {
            Kind::Markdown => "{text, rows?}",
            Kind::Stats => "{tiles}",
            Kind::Status => "{text, detail?, progress?, state?}",
            Kind::Plan => "{steps}",
            Kind::List => "{items?, keys?, states?, rows?}",
            Kind::Table => "{columns, rows?, rows_shown?, state_key?, states?}",
            Kind::Chart => "{plot, x?, series, marks?, unit?, h?}",
            Kind::Log => "{lines?, rows?}",
            Kind::Chat => "{\"session\":\"self\"}",
            Kind::Actions => "{buttons}",
            Kind::Form => "{fields, submit}",
        };
        let o = object(v, path, shape)?;
        let body = match kind {
            Kind::Markdown => Body::Markdown(markdown(o, path, b)?),
            Kind::Stats => Body::Stats(stats(o, path, b)?),
            Kind::Status => Body::Status(status(o, path, b)?),
            Kind::Plan => match crate::block::Body::parse(crate::block::Kind::Plan, v, path)? {
                crate::block::Body::Plan(p) => Body::Plan(p),
                _ => unreachable!("a plan parses as a plan"),
            },
            Kind::List => Body::List(list_body(o, path, b)?),
            Kind::Table => Body::Table(table(o, path, b)?),
            Kind::Chart => Body::Chart(chart(o, path, b)?),
            Kind::Log => Body::Log(log(o, path, b)?),
            Kind::Chat => Body::Chat(chat(o, path)?),
            Kind::Actions => Body::Actions(actions(o, path)?),
            Kind::Form => Body::Form(form(o, path)?),
        };
        let n = body.bytes();
        let max = kind.max_bytes();
        if n > max {
            return Err(Error::new(
                path,
                format!("over {max} bytes for {} (got {n}, normalized); shorten it or split it over blocks", kind.a()),
            ));
        }
        Ok(body)
    }

    /// What the bindable path `p` takes in this body, if it is one: the
    /// kind binds it and its item exists.
    pub fn shape(&self, p: &str) -> Option<Shape> {
        let segs: Vec<&str> = p.split('.').collect();
        let text = |max| Some(Shape::Text { max, lines: Lines::Single });
        match (self, segs.as_slice()) {
            (Body::Markdown(_), ["text"]) => Some(Shape::Markdown { bytes: MARKDOWN_DRAWN_MAX }),
            (Body::Stats(s), ["tiles", id, field]) if s.tiles.iter().any(|t| t.id.as_str() == *id) => match *field {
                "value" | "was" => Some(Shape::Value { max: TILE_VALUE_MAX }),
                "state" => Some(Shape::State { words: TileState::ALL, neutral: "neutral", map: BTreeMap::new() }),
                "series" => Some(Shape::End { cap: TILE_SERIES_MAX, elem: Elem::Number }),
                _ => None,
            },
            (Body::Status(_), ["text"]) => text(STATUS_TEXT_MAX),
            (Body::Status(_), ["detail"]) => text(STATUS_DETAIL_MAX),
            (Body::Status(_), ["progress", "n" | "of"]) => Some(Shape::Number),
            (Body::Status(_), ["state"]) => Some(Shape::State { words: StatusState::ALL, neutral: "working", map: BTreeMap::new() }),
            (Body::List(l), ["items"]) => {
                let key = |f: &str| l.keys.get(f).cloned().unwrap_or_else(|| f.to_string());
                let fields =
                    [("id", crate::block::ITEM_ID_MAX), ("label", LIST_LABEL_MAX), ("note", LIST_NOTE_MAX), ("meta", LIST_META_MAX)]
                        .map(|(f, max)| (f.to_string(), key(f), max));
                let map = l.states.iter().map(|(k, v)| (k.clone(), v.as_str().to_string())).collect();
                Some(Shape::Start {
                    cap: LIST_DRAWN_MAX,
                    row: RowShape { fields: fields.to_vec(), state: Some((key("state"), ListState::ALL, "neutral", map)) },
                })
            }
            (Body::Table(t), ["rows"]) => {
                let fields = t.columns.iter().map(|c| (c.id.as_str().to_string(), c.reads().to_string(), CELL_MAX)).collect();
                let map = t.states.iter().map(|(k, v)| (k.clone(), v.as_str().to_string())).collect();
                let state = t.state_key.clone().map(|k| (k, ListState::ALL, "neutral", map));
                Some(Shape::Start { cap: TABLE_DRAWN_MAX, row: RowShape { fields, state } })
            }
            (Body::Chart(_), ["x"]) => Some(Shape::End { cap: X_MAX, elem: Elem::Label { max: X_LABEL_MAX } }),
            (Body::Chart(c), ["series", id, "points"]) if c.series.iter().any(|s| s.id.as_str() == *id) => {
                Some(Shape::End { cap: POINTS_MAX, elem: Elem::Number })
            }
            (Body::Chart(c), ["marks", id, "y"]) if c.marks.iter().any(|m| m.id.as_str() == *id) => Some(Shape::Number),
            (Body::Log(_), ["lines"]) => Some(Shape::End { cap: LOG_DRAWN_MAX, elem: Elem::Line { max: LOG_LINE_MAX } }),
            _ => None,
        }
    }

    /// Every bindable path of this body: its value slots (§2.2).
    pub fn slots(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut push = |s: String| out.push(s);
        match self {
            Body::Markdown(_) => push("text".into()),
            Body::Stats(s) => {
                for t in &s.tiles {
                    for f in ["value", "was", "state", "series"] {
                        push(format!("tiles.{}.{f}", t.id));
                    }
                }
            }
            Body::Status(_) => ["text", "detail", "progress.n", "progress.of", "state"].into_iter().for_each(|p| push(p.into())),
            Body::List(_) => push("items".into()),
            Body::Table(_) => push("rows".into()),
            Body::Chart(c) => {
                push("x".into());
                c.series.iter().for_each(|s| push(format!("series.{}.points", s.id)));
                c.marks.iter().for_each(|m| push(format!("marks.{}.y", m.id)));
            }
            Body::Log(_) => push("lines".into()),
            Body::Plan(_) | Body::Chat(_) | Body::Actions(_) | Body::Form(_) => {}
        }
        out
    }

    /// Whether the slot `p` holds a typed value.
    pub fn typed_at(&self, p: &str) -> bool {
        let v = serde_json::to_value(self).expect("a body serializes");
        lookup(&v, p).is_some()
    }
}

/// The value at a body path: fields by name, items by id.
pub fn lookup<'v>(v: &'v Value, p: &str) -> Option<&'v Value> {
    p.split('.').try_fold(v, |v, seg| match v {
        Value::Object(o) => o.get(seg),
        Value::Array(a) => a.iter().find(|e| e.get("id").and_then(Value::as_str) == Some(seg)),
        _ => None,
    })
}

// ── Helpers ───────────────────────────────────────────────────────────────

/// One line of `min..=max` characters.
fn line(v: &Value, path: &str, min: usize, max: usize, advice: &str) -> Result<String, Error> {
    string(v, path, Lines::Single, min, max, advice)
}

/// An optional one-line string; empty is absent.
fn opt_line(v: Option<&Value>, path: &str, max: usize) -> Result<Option<String>, Error> {
    v.map(|v| line(v, path, 0, max, "")).transpose().map(|s| s.filter(|s| !s.is_empty()))
}

/// A required one-line string.
fn req_line(o: &Map<String, Value>, key: &str, path: &str, max: usize, advice: &str) -> Result<String, Error> {
    match o.get(key) {
        Some(v) => line(v, &join(path, key), 1, max, advice),
        None => Err(Error::new(join(path, key), "required")),
    }
}

/// A list of items with ids, none twice.
fn ids_unique<'a>(ids: impl Iterator<Item = &'a str>, path: &str) -> Result<(), Error> {
    let mut seen = BTreeSet::new();
    for (i, id) in ids.enumerate() {
        if !seen.insert(id) {
            return Err(Error::new(format!("{path}[{i}].id"), format!("\"{id}\" is used twice; ids are unique in their list")));
        }
    }
    Ok(())
}

/// A row key or a list key: `[A-Za-z0-9_-]{1,40}`.
fn row_key(v: &Value, path: &str) -> Result<String, Error> {
    match v.as_str() {
        Some(s) if select::key(s) => Ok(s.to_string()),
        Some(s) => Err(Error::new(path, format!("{} isn't a key ([A-Za-z0-9_-]{{1,40}})", quote(s)))),
        None => Err(Error::new(path, "must be a key")),
    }
}

/// A `states` map: a source's words (1 to 40 characters) to the list's
/// states, at most 12.
fn states(v: &Value, path: &str) -> Result<BTreeMap<String, ListState>, Error> {
    let o = object(v, path, "{word: state}")?;
    if o.len() > STATES_MAX {
        return Err(Error::new(path, format!("at most {STATES_MAX} words (got {}); map the rest in the file", o.len())));
    }
    let mut out = BTreeMap::new();
    for (k, v) in o {
        let p = key_at(path, k);
        if let Some((c, why)) = refused_char(k) {
            return Err(Error::new(p, format!("holds U+{:04X} ({why}); remove it", c as u32)));
        }
        let n = char_len(k);
        if n == 0 || n > STATE_WORD_MAX {
            return Err(Error::new(p, format!("a word is 1 to {STATE_WORD_MAX} characters (got {n})")));
        }
        out.insert(k.clone(), ListState::read(v, &p)?);
    }
    Ok(out)
}

fn rows_of(o: &Map<String, Value>, key: &str, path: &str, (min, max): (u32, u32)) -> Result<Option<u32>, Error> {
    o.get(key).map(|v| small(v, &join(path, key), min, max)).transpose()
}

/// An optional list at a bindable path: refused when bound, empty absent.
fn opt_list<'v>(
    o: &'v Map<String, Value>,
    key: &str,
    p: &str,
    path: &str,
    max: usize,
    (what, advice): (&str, &str),
    b: Bound,
) -> Result<Option<&'v [Value]>, Error> {
    match b.typed(o, key, p)? {
        Some(v) => Ok(Some(list(v, &join(path, key), 0, max, what, advice)?).filter(|l| !l.is_empty())),
        None => Ok(None),
    }
}

// ── The kinds ─────────────────────────────────────────────────────────────

fn markdown(o: &Map<String, Value>, path: &str, b: Bound) -> Result<MarkdownBody, Error> {
    known(o, &["text", "rows"], path, "a markdown takes text and rows")?;
    let text = match b.needed(o, "text", "text", path)? {
        Some(v) => {
            let p = join(path, "text");
            // Stored at most 16 KiB: bytes, not characters.
            let s = string(v, &p, Lines::Multi, 1, usize::MAX, "")?;
            if s.len() > MARKDOWN_MAX_BYTES {
                return Err(Error::new(p, format!("at most {MARKDOWN_MAX_BYTES} bytes (got {}); split it over blocks", s.len())));
            }
            let lines = s.split('\n').count();
            if lines > MARKDOWN_LINES_MAX {
                return Err(Error::new(p, format!("at most {MARKDOWN_LINES_MAX} lines (got {lines}); split it over blocks")));
            }
            Some(s)
        }
        None => None,
    };
    if o.contains_key("rows") && !b.is("text") {
        return Err(Error::new(join(path, "rows"), "is for a bound text, which scrolls inside; leave rows out"));
    }
    Ok(MarkdownBody { text, rows: rows_of(o, "rows", path, MARKDOWN_ROWS)? })
}

fn stats(o: &Map<String, Value>, path: &str, b: Bound) -> Result<StatsBody, Error> {
    known(o, &["tiles"], path, "a stats takes tiles")?;
    let p = join(path, "tiles");
    let Some(v) = o.get("tiles") else {
        return Err(Error::new(p, format!("required: {TILES_MIN} to {TILES_MAX} tiles")));
    };
    let items = list(v, &p, TILES_MIN, TILES_MAX, "tiles", "; split them over two stats blocks")?;
    let tiles = items.iter().enumerate().map(|(i, t)| tile(t, &format!("{p}[{i}]"), b)).collect::<Result<Vec<_>, _>>()?;
    ids_unique(tiles.iter().map(|t| t.id.as_str()), &p)?;
    Ok(StatsBody { tiles })
}

fn tile(v: &Value, path: &str, b: Bound) -> Result<Tile, Error> {
    let o = object(v, path, "{id, label, value, was?, unit?, fmt?, state?, series?}")?;
    known(
        o,
        &["id", "label", "value", "was", "unit", "fmt", "state", "series"],
        path,
        "a tile takes id, label, value, was, unit, fmt, state and series",
    )?;
    let id = item_id(o.get("id"), &join(path, "id"), Author::Agent)?;
    let at = |f: &str| format!("tiles.{id}.{f}");
    let label = req_line(o, "label", path, TILE_LABEL_MAX, "; shorten it")?;
    let value = match b.needed(o, "value", &at("value"), path)? {
        Some(v) => Some(line(v, &join(path, "value"), 1, TILE_VALUE_MAX, "; shorten it")?),
        None => None,
    };
    let was = opt_line(b.typed(o, "was", &at("was"))?, &join(path, "was"), TILE_VALUE_MAX)?;
    let unit = opt_line(o.get("unit"), &join(path, "unit"), TILE_UNIT_MAX)?;
    let fmt = o.get("fmt").map(|v| Fmt::read(v, &join(path, "fmt"))).transpose()?;
    let state = b.typed(o, "state", &at("state"))?.map(|v| TileState::read(v, &join(path, "state"))).transpose()?;
    let series = match opt_list(o, "series", &at("series"), path, TILE_SERIES_MAX, ("numbers", "; keep the last 32"), b)? {
        Some(xs) => Some(xs.iter().enumerate().map(|(i, x)| num(x, &format!("{path}.series[{i}]"))).collect::<Result<Vec<_>, _>>()?),
        None => None,
    };
    Ok(Tile { id, label, value, was, unit, fmt, state, series })
}

fn status(o: &Map<String, Value>, path: &str, b: Bound) -> Result<StatusBody, Error> {
    known(o, &["text", "detail", "progress", "state"], path, "a status takes text, detail, progress and state")?;
    let text = match b.needed(o, "text", "text", path)? {
        Some(v) => {
            Some(line(v, &join(path, "text"), 1, STATUS_TEXT_MAX, &format!("; shorten it (detail holds up to {STATUS_DETAIL_MAX})"))?)
        }
        None => None,
    };
    let detail = opt_line(b.typed(o, "detail", "detail")?, &join(path, "detail"), STATUS_DETAIL_MAX)?;
    let progress = progress(o.get("progress"), &join(path, "progress"), b)?;
    let state = b.typed(o, "state", "state")?.map(|v| StatusState::read(v, &join(path, "state"))).transpose()?;
    Ok(StatusBody { text, detail, progress, state })
}

/// `{"n":3,"of":7}`, either bound: `0 ≤ n ≤ of`, `1 ≤ of ≤ 10⁶`.
fn progress(v: Option<&Value>, path: &str, b: Bound) -> Result<Option<Progress>, Error> {
    let (bn, bof) = (b.is("progress.n"), b.is("progress.of"));
    let empty = Map::new();
    let o = match v {
        Some(v) => object(v, path, "{n, of}")?,
        None if bn || bof => &empty,
        None => return Ok(None),
    };
    known(o, &["n", "of"], path, "progress takes n and of")?;
    let need = |key: &str, other: &str, bound: bool| -> Result<(), Error> {
        if !o.contains_key(key) && !bound {
            let why = if b.is(other) {
                format!("required while {other} is bound; type it or bind it")
            } else {
                "required: {\"n\":3,\"of\":7}".into()
            };
            return Err(Error::new(join(path, key), why));
        }
        Ok(())
    };
    need("n", "progress.of", bn)?;
    need("of", "progress.n", bof)?;
    let n = b.typed(o, "n", "progress.n")?.map(|v| small(v, &join(path, "n"), 0, PROGRESS_MAX)).transpose()?;
    let of = b.typed(o, "of", "progress.of")?.map(|v| small(v, &join(path, "of"), 1, PROGRESS_MAX)).transpose()?;
    if let (Some(n), Some(of)) = (n, of)
        && n > of
    {
        return Err(Error::new(join(path, "n"), format!("{n} is more than of ({of})")));
    }
    Ok((n.is_some() || of.is_some()).then_some(Progress { n, of }))
}

fn list_body(o: &Map<String, Value>, path: &str, b: Bound) -> Result<ListBody, Error> {
    known(o, &["items", "keys", "states", "rows"], path, "a list takes items, keys, states and rows")?;
    let p = join(path, "items");
    let items = match opt_list(o, "items", "items", path, LIST_ITEMS_MAX, ("items", "; split them over lists, or bind them"), b)? {
        Some(items) => {
            let items = items.iter().enumerate().map(|(i, v)| list_item(v, &format!("{p}[{i}]"))).collect::<Result<Vec<_>, _>>()?;
            ids_unique(items.iter().map(|t| t.id.as_str()), &p)?;
            Some(items)
        }
        None => None,
    };
    let mut keys = BTreeMap::new();
    if let Some(v) = o.get("keys") {
        let kp = join(path, "keys");
        let ko = object(v, &kp, "{field: key}")?;
        known(ko, &["id", "label", "note", "meta", "state"], &kp, "keys maps id, label, note, meta and state to a row's keys")?;
        for (f, k) in ko {
            keys.insert(f.clone(), row_key(k, &join(&kp, f))?);
        }
    }
    let states = o.get("states").map(|v| states(v, &join(path, "states"))).transpose()?.unwrap_or_default();
    Ok(ListBody { items, keys, states, rows: rows_of(o, "rows", path, LIST_ROWS)? })
}

fn list_item(v: &Value, path: &str) -> Result<ListItem, Error> {
    let o = object(v, path, "{id, label, note?, meta?, state?}")?;
    known(o, &["id", "label", "note", "meta", "state"], path, "an item takes id, label, note, meta and state")?;
    let id = item_id(o.get("id"), &join(path, "id"), Author::Agent)?;
    let label = req_line(o, "label", path, LIST_LABEL_MAX, &format!("; shorten it (its note holds up to {LIST_NOTE_MAX})"))?;
    let note = opt_line(o.get("note"), &join(path, "note"), LIST_NOTE_MAX)?;
    let meta = opt_line(o.get("meta"), &join(path, "meta"), LIST_META_MAX)?;
    let state = o.get("state").map(|v| ListState::read(v, &join(path, "state"))).transpose()?;
    Ok(ListItem { id, label, note, meta, state })
}

fn table(o: &Map<String, Value>, path: &str, b: Bound) -> Result<TableBody, Error> {
    known(
        o,
        &["columns", "rows", "rows_shown", "state_key", "states"],
        path,
        "a table takes columns, rows, rows_shown, state_key and states",
    )?;
    let cp = join(path, "columns");
    let Some(v) = o.get("columns") else {
        return Err(Error::new(cp, format!("required: {COLUMNS_MIN} to {COLUMNS_MAX} columns")));
    };
    let cols = list(v, &cp, COLUMNS_MIN, COLUMNS_MAX, "columns", "; split the table")?;
    let columns = cols.iter().enumerate().map(|(i, c)| column(c, &format!("{cp}[{i}]"))).collect::<Result<Vec<_>, _>>()?;
    ids_unique(columns.iter().map(|c| c.id.as_str()), &cp)?;
    let state_key = o.get("state_key").map(|v| row_key(v, &join(path, "state_key"))).transpose()?;
    let rp = join(path, "rows");
    let rows = match opt_list(o, "rows", "rows", path, TABLE_ROWS_MAX, ("rows", "; bind them, or keep the newest"), b)? {
        Some(rows) => {
            let reads: BTreeSet<&str> = columns.iter().map(Column::reads).chain(state_key.as_deref()).collect();
            let rows = rows.iter().enumerate().map(|(i, r)| row(r, &format!("{rp}[{i}]"), &reads)).collect::<Result<Vec<_>, _>>()?;
            ids_unique(rows.iter().map(|r| r.id.as_str()), &rp)?;
            Some(rows)
        }
        None => None,
    };
    let states = o.get("states").map(|v| states(v, &join(path, "states"))).transpose()?.unwrap_or_default();
    Ok(TableBody { columns, rows, rows_shown: rows_of(o, "rows_shown", path, LIST_ROWS)?, state_key, states })
}

fn column(v: &Value, path: &str) -> Result<Column, Error> {
    let o = object(v, path, "{id, label, key?, fmt?, align?}")?;
    known(o, &["id", "label", "key", "fmt", "align"], path, "a column takes id, label, key, fmt and align")?;
    let id = item_id(o.get("id"), &join(path, "id"), Author::Agent)?;
    let label = req_line(o, "label", path, COLUMN_LABEL_MAX, "; shorten it")?;
    let key = o.get("key").map(|v| row_key(v, &join(path, "key"))).transpose()?.filter(|k| k != id.as_str());
    let fmt = o.get("fmt").map(|v| Fmt::read(v, &join(path, "fmt"))).transpose()?;
    let align = o.get("align").map(|v| Align::read(v, &join(path, "align"))).transpose()?;
    Ok(Column { id, label, key, fmt, align })
}

fn row(v: &Value, path: &str, reads: &BTreeSet<&str>) -> Result<Row, Error> {
    let o = object(v, path, "{id, <column key>: text or number}")?;
    let id = item_id(o.get("id"), &join(path, "id"), Author::Agent)?;
    let mut cells = BTreeMap::new();
    let mut keys: Vec<&String> = o.keys().filter(|k| *k != "id").collect();
    keys.sort();
    for k in keys {
        let p = key_at(path, k);
        if !reads.contains(k.as_str()) {
            let names = super::listed(reads.iter().copied());
            return Err(Error::new(p, format!("no column reads this key; leave it out (columns read: {names})")));
        }
        let cell = match &o[k] {
            Value::Number(_) => Cell::Num(num(&o[k], &p)?),
            Value::String(_) => Cell::Text(line(&o[k], &p, 0, CELL_MAX, "; shorten it")?),
            other => return Err(Error::new(p, format!("must be text or a number (got {})", json_quote(other)))),
        };
        cells.insert(k.clone(), cell);
    }
    Ok(Row { id, cells })
}

fn chart(o: &Map<String, Value>, path: &str, b: Bound) -> Result<ChartBody, Error> {
    known(o, &["plot", "x", "series", "marks", "unit", "h"], path, "a chart takes plot, x, series, marks, unit and h")?;
    let plot = match o.get("plot") {
        Some(v) => Plot::read(v, &join(path, "plot"))?,
        None => return Err(Error::new(join(path, "plot"), "required: a plot (bars, stack, line)")),
    };
    let xp = join(path, "x");
    let x = match opt_list(o, "x", "x", path, X_MAX, ("labels", "; keep the last 240"), b)? {
        Some(xs) => Some(
            xs.iter().enumerate().map(|(i, s)| line(s, &format!("{xp}[{i}]"), 0, X_LABEL_MAX, "; shorten it")).collect::<Result<_, _>>()?,
        ),
        None => None,
    };
    let sp = join(path, "series");
    let Some(v) = o.get("series") else {
        return Err(Error::new(sp, format!("required: {SERIES_MIN} to {SERIES_MAX} series")));
    };
    let items = list(v, &sp, SERIES_MIN, SERIES_MAX, "series", "; split them over charts")?;
    let series = items.iter().enumerate().map(|(i, s)| one_series(s, &format!("{sp}[{i}]"), b)).collect::<Result<Vec<_>, _>>()?;
    ids_unique(series.iter().map(|s| s.id.as_str()), &sp)?;
    let mp = join(path, "marks");
    let marks = match o.get("marks") {
        Some(v) => {
            let items = list(v, &mp, 0, MARKS_MAX, "marks", "; draw the rest as a series")?;
            let marks = items.iter().enumerate().map(|(i, m)| mark(m, &format!("{mp}[{i}]"), b)).collect::<Result<Vec<_>, _>>()?;
            ids_unique(marks.iter().map(|m| m.id.as_str()), &mp)?;
            marks
        }
        None => Vec::new(),
    };
    let unit = opt_line(o.get("unit"), &join(path, "unit"), CHART_UNIT_MAX)?;
    let h = o.get("h").map(|v| Height::read(v, &join(path, "h"))).transpose()?;
    Ok(ChartBody { plot, x, series, marks, unit, h })
}

fn one_series(v: &Value, path: &str, b: Bound) -> Result<Series, Error> {
    let o = object(v, path, "{id, label, points?}")?;
    known(o, &["id", "label", "points"], path, "a series takes id, label and points")?;
    let id = item_id(o.get("id"), &join(path, "id"), Author::Agent)?;
    let label = req_line(o, "label", path, SERIES_LABEL_MAX, "; shorten it")?;
    let pp = join(path, "points");
    let points = match opt_list(o, "points", &format!("series.{id}.points"), path, POINTS_MAX, ("points", "; keep the last 240"), b)? {
        Some(xs) => Some(
            xs.iter()
                .enumerate()
                .map(|(i, x)| if x.is_null() { Ok(None) } else { num(x, &format!("{pp}[{i}]")).map(Some) })
                .collect::<Result<_, _>>()?,
        ),
        None => None,
    };
    Ok(Series { id, label, points })
}

fn mark(v: &Value, path: &str, b: Bound) -> Result<Mark, Error> {
    let o = object(v, path, "{id, y?, label}")?;
    known(o, &["id", "y", "label"], path, "a mark takes id, y and label")?;
    let id = item_id(o.get("id"), &join(path, "id"), Author::Agent)?;
    let y = b.typed(o, "y", &format!("marks.{id}.y"))?.map(|v| num(v, &join(path, "y"))).transpose()?;
    let label = req_line(o, "label", path, MARK_LABEL_MAX, "; shorten it")?;
    Ok(Mark { id, y, label })
}

fn log(o: &Map<String, Value>, path: &str, b: Bound) -> Result<LogBody, Error> {
    known(o, &["lines", "rows"], path, "a log takes lines and rows")?;
    let lp = join(path, "lines");
    let lines = match opt_list(o, "lines", "lines", path, LOG_LINES_MAX, ("lines", "; keep the last 100, or bind a file"), b)? {
        Some(xs) => Some(
            xs.iter()
                .enumerate()
                .map(|(i, s)| line(s, &format!("{lp}[{i}]"), 0, LOG_LINE_MAX, "; shorten it"))
                .collect::<Result<_, _>>()?,
        ),
        None => None,
    };
    Ok(LogBody { lines, rows: rows_of(o, "rows", path, LOG_ROWS)? })
}

fn chat(o: &Map<String, Value>, path: &str) -> Result<ChatBody, Error> {
    known(o, &["session"], path, "a chat takes session")?;
    match o.get("session") {
        Some(v) if v == "self" => Ok(ChatBody),
        Some(v) => Err(Error::new(
            join(path, "session"),
            format!("{} isn't one; a page's chat is this conversation: {{\"session\":\"self\"}}", json_quote(v)),
        )),
        None => Err(Error::new(join(path, "session"), "required: {\"session\":\"self\"}")),
    }
}

fn actions(o: &Map<String, Value>, path: &str) -> Result<ActionsBody, Error> {
    known(o, &["buttons"], path, "an actions takes buttons")?;
    let p = join(path, "buttons");
    let Some(v) = o.get("buttons") else {
        return Err(Error::new(p, format!("required: {BUTTONS_MIN} to {BUTTONS_MAX} buttons")));
    };
    let items = list(v, &p, BUTTONS_MIN, BUTTONS_MAX, "buttons", "; split them over two actions blocks")?;
    let buttons = items.iter().enumerate().map(|(i, b)| button(b, &format!("{p}[{i}]"))).collect::<Result<Vec<_>, _>>()?;
    ids_unique(buttons.iter().map(|b| b.id.as_str()), &p)?;
    Ok(ActionsBody { buttons })
}

fn button(v: &Value, path: &str) -> Result<Button, Error> {
    let o = object(v, path, "{id, label, note?, style?, do}")?;
    known(o, &["id", "label", "note", "style", "do"], path, "a button takes id, label, note, style and do")?;
    let id = item_id(o.get("id"), &join(path, "id"), Author::Agent)?;
    let label = req_line(o, "label", path, BUTTON_LABEL_MAX, &format!("; shorten it (its note holds up to {BUTTON_NOTE_MAX})"))?;
    let note = opt_line(o.get("note"), &join(path, "note"), BUTTON_NOTE_MAX)?;
    let style = o.get("style").map(|v| Style::read(v, &join(path, "style"))).transpose()?.unwrap_or(Style::Plain);
    let dp = join(path, "do");
    let Some(d) = o.get("do") else {
        return Err(Error::new(dp, "required: {\"tell\":\"…\"}, {\"halt\":true} or {\"refresh\":true}"));
    };
    Ok(Button { id, label, note, style, act: act(d, &dp)? })
}

const DOES: &str = "a button can tell, halt or refresh (pages/1 runs no command and opens no link)";

fn act(v: &Value, path: &str) -> Result<Do, Error> {
    let o = object(v, path, "{tell} or {halt:true} or {refresh}")?;
    if crate::first_key(o, |k, _| !["tell", "halt", "refresh"].contains(&k)).is_some() {
        return Err(Error::new(path, DOES));
    }
    if o.len() != 1 {
        return Err(Error::new(path, "give one of tell, halt or refresh"));
    }
    if let Some(t) = o.get("tell") {
        return Ok(Do::Tell(line(t, &join(path, "tell"), 1, TELL_MAX, "; shorten it")?));
    }
    if let Some(h) = o.get("halt") {
        return if h == true { Ok(Do::Halt) } else { Err(Error::new(join(path, "halt"), "must be true")) };
    }
    let p = join(path, "refresh");
    match &o["refresh"] {
        Value::Bool(true) => Ok(Do::Refresh(None)),
        Value::Array(_) => {
            let items = list(&o["refresh"], &p, 1, REFRESH_MAX, "sources", "; give true for every source")?;
            let mut names: Vec<String> = Vec::new();
            for (i, n) in items.iter().enumerate() {
                let ip = format!("{p}[{i}]");
                match n.as_str() {
                    Some(select::SAVED) => return Err(Error::new(ip, "saved is read with the page; name another source")),
                    Some(s) if select::source_name(s) => {
                        if names.iter().any(|x| x == s) {
                            return Err(Error::new(ip, format!("{} is listed twice", quote(s))));
                        }
                        names.push(s.to_string());
                    }
                    _ => return Err(Error::new(ip, format!("{} isn't a source's name", json_quote(n)))),
                }
            }
            Ok(Do::Refresh(Some(names)))
        }
        other => Err(Error::new(p, format!("must be true or a list of sources (got {})", json_quote(other)))),
    }
}

fn form(o: &Map<String, Value>, path: &str) -> Result<FormBody, Error> {
    known(o, &["fields", "submit"], path, "a form takes fields and submit")?;
    let p = join(path, "fields");
    let Some(v) = o.get("fields") else {
        return Err(Error::new(p, format!("required: {FIELDS_MIN} to {FIELDS_MAX} fields")));
    };
    let items = list(v, &p, FIELDS_MIN, FIELDS_MAX, "fields", "; split them over two forms")?;
    let fields = items.iter().enumerate().map(|(i, f)| field(f, &format!("{p}[{i}]"))).collect::<Result<Vec<_>, _>>()?;
    ids_unique(fields.iter().map(|f| f.id.as_str()), &p)?;
    let sp = join(path, "submit");
    let Some(s) = o.get("submit") else {
        return Err(Error::new(sp, "required: {\"label\":…,\"tell\":…} or {\"save\":true}"));
    };
    Ok(FormBody { submit: submit(s, &sp, &fields)?, fields })
}

fn field(v: &Value, path: &str) -> Result<Field, Error> {
    let o = object(v, path, "{id, label, type, options?, min?, max?, value?}")?;
    known(
        o,
        &["id", "label", "type", "options", "min", "max", "value"],
        path,
        "a field takes id, label, type, options, min, max and value",
    )?;
    let id = crate::doc::field_id(o.get("id"), &join(path, "id"))?;
    let label = req_line(o, "label", path, FIELD_LABEL_MAX, "; shorten it")?;
    let ty = match o.get("type") {
        Some(v) => FieldType::read(v, &join(path, "type"))?,
        None => return Err(Error::new(join(path, "type"), "required: a field type (text, long, check, choice, number)")),
    };
    let options = match (o.get("options"), ty) {
        (None, FieldType::Choice) => {
            return Err(Error::new(join(path, "options"), format!("required: {CHOICES_MIN} to {CHOICES_MAX} options")));
        }
        (Some(v), FieldType::Choice) => {
            let op = join(path, "options");
            let items = list(v, &op, CHOICES_MIN, CHOICES_MAX, "options", "; ask in plain text or narrow the choices")?;
            let opts = items
                .iter()
                .enumerate()
                .map(|(i, s)| line(s, &format!("{op}[{i}]"), 1, CHOICE_MAX, "; shorten it"))
                .collect::<Result<Vec<_>, _>>()?;
            for (i, s) in opts.iter().enumerate() {
                if opts[..i].contains(s) {
                    return Err(Error::new(format!("{op}[{i}]"), format!("{} is listed twice", quote(s))));
                }
            }
            opts
        }
        (Some(_), _) => return Err(Error::new(join(path, "options"), "options are for a choice; leave them out")),
        (None, _) => Vec::new(),
    };
    let bound = |k: &str| -> Result<Option<Num>, Error> {
        match o.get(k) {
            Some(_) if ty != FieldType::Number => Err(Error::new(join(path, k), format!("{k} is for a number; leave it out"))),
            Some(v) => num(v, &join(path, k)).map(Some),
            None => Ok(None),
        }
    };
    let (min, max) = (bound("min")?, bound("max")?);
    if let (Some(a), Some(b)) = (min, max)
        && a.get() > b.get()
    {
        return Err(Error::new(join(path, "min"), "is more than max"));
    }
    let vp = join(path, "value");
    let value = match (o.get("value"), ty) {
        (None, _) => None,
        (Some(v), FieldType::Text) => opt_line(Some(v), &vp, crate::TEXT_MAX)?.map(FieldValue::Text),
        (Some(v), FieldType::Long) => {
            Some(string(v, &vp, Lines::Multi, 0, crate::LONG_MAX, "")?).filter(|s| !s.is_empty()).map(FieldValue::Text)
        }
        (Some(Value::Bool(b)), FieldType::Check) => Some(FieldValue::Check(*b)),
        (Some(_), FieldType::Check) => return Err(Error::new(vp, "a check's value is true or false")),
        (Some(v), FieldType::Choice) => {
            let s = line(v, &vp, 1, CHOICE_MAX, "")?;
            if !options.contains(&s) {
                return Err(Error::new(vp, format!("{} isn't one of its options", quote(&s))));
            }
            Some(FieldValue::Text(s))
        }
        (Some(v), FieldType::Number) => {
            let n = match v {
                Value::Number(_) => Num::parse(v),
                Value::String(s) => crate::decode_json(s).ok().filter(Value::is_number).and_then(|n| Num::parse(&n)),
                _ => None,
            };
            let Some(n) = n else {
                return Err(Error::new(vp, format!("must be a number (got {})", json_quote(v))));
            };
            if min.is_some_and(|m| n.get() < m.get()) || max.is_some_and(|m| n.get() > m.get()) {
                return Err(Error::new(vp, "is outside its min and max"));
            }
            Some(FieldValue::Text(serde_json::to_string(&n).expect("a number serializes")))
        }
    };
    Ok(Field { id, label, ty, options, min, max, value })
}

fn submit(v: &Value, path: &str, fields: &[Field]) -> Result<Submit, Error> {
    let o = object(v, path, "{label, tell} or {save:true}")?;
    if let Some(s) = o.get("save") {
        if s != true {
            return Err(Error::new(join(path, "save"), "must be true"));
        }
        if o.contains_key("label") {
            return Err(Error::new(join(path, "label"), "a save's button is the desk's SAVE; leave label out"));
        }
        known(o, &["save"], path, "a save takes save alone")?;
        return Ok(Submit::Save);
    }
    known(o, &["label", "tell", "save"], path, "a submit takes label and tell, or save")?;
    let label = req_line(o, "label", path, SUBMIT_LABEL_MAX, "; shorten it")?;
    let tp = join(path, "tell");
    let Some(t) = o.get("tell") else {
        return Err(Error::new(tp, "required: what to tell the chat, with {id} for a field's value; or submit {\"save\":true}"));
    };
    let tell = line(t, &tp, 1, TELL_MAX, "; shorten it (the values go on the message's second line)")?;
    for name in placeholders(&tell) {
        if !fields.iter().any(|f| f.id == name) {
            let ids = super::listed(fields.iter().map(|f| f.id.as_str()));
            return Err(Error::new(tp, format!("{{{name}}} names no field (fields: {ids})")));
        }
    }
    Ok(Submit::Tell { label, tell })
}

/// The `{id}`s of a template: a brace, a field id, a brace.
pub fn placeholders(t: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = t;
    while let Some(i) = rest.find('{') {
        rest = &rest[i + 1..];
        if let Some(j) = rest.find('}') {
            let name = &rest[..j];
            let b = name.as_bytes();
            if !b.is_empty() && b[0].is_ascii_lowercase() && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_') {
                out.push(name);
            }
        }
    }
    out
}
