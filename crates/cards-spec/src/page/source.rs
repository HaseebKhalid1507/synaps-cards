//! A page's sources (§3.2): up to 8 names, each a `daemon`, `telemetry` or
//! `file` source. `saved` is reserved (§2.5). `pages/1` has no `cmd`.
//!
//! **Normal form:** `from` first, then its fields in the order below, with
//! the defaults filled (`read:"json"`, `every`, a `jsonl` or `tail`'s
//! `lines`), so a definition spelled two ways is one [`Def`]. `by` is the
//! extension's, kept beside the source on the page, and never in its `def`.
//!
//! **Readings:**
//! - `every` is at most [`EVERY_MAX`] seconds, `fresh` 1 to [`FRESH_MAX`];
//! - a telemetry source's `params` is at most [`PARAMS_MAX`] keys
//!   (`[a-z_]{1,16}`), each a string of 1 to [`PARAM_MAX`] characters, a
//!   whole number or a boolean; `from` and `to` are milliseconds or
//!   `-<N>d` / `-<N>h` (§3.2's rolling spans); the dash checks the rest;
//! - a file's `path` is at most 512 bytes with no NUL, no `..` and no empty
//!   component (§3.3); it may be `data/…`, another relative path, absolute,
//!   or `~/…`, and which it is decides its root and whether it asks
//!   ([`PathKind`]).

use super::{key_at, known};
use std::collections::BTreeMap;

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use super::ids::Def;
use super::select::{SAVED, source_name};
use super::small;
use crate::Error;
use crate::block::{join, object};
use crate::doc::{json_quote, quote};
use crate::sanitize::refused_char;

/// Telemetry's methods a page may read (§3.2). Never `config.*`.
pub const METHODS: [&str; 9] = [
    "telemetry.summary",
    "telemetry.spend",
    "telemetry.agents",
    "telemetry.cache",
    "telemetry.latency",
    "telemetry.sessions",
    "telemetry.heatmap",
    "telemetry.health",
    "telemetry.session",
];
/// The `from`s of `pages/1`.
pub const FROMS: [&str; 3] = ["daemon", "telemetry", "file"];

pub const FILE_EVERY: (u32, u32) = (5, 2);
pub const TELEMETRY_EVERY: (u32, u32) = (60, 30);
pub const EVERY_MAX: u32 = 86_400;
pub const FRESH_MAX: u32 = 7 * 86_400;
pub const LINES_DEFAULT: u32 = 200;
pub const LINES_MAX: u32 = 500;
pub const PATH_MAX_BYTES: usize = 512;
pub const PARAMS_MAX: usize = 8;
pub const PARAM_MAX: usize = 64;

/// What a daemon source reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum What {
    Sessions,
    Session,
    Workers,
}

impl What {
    pub fn as_str(self) -> &'static str {
        match self {
            What::Sessions => "sessions",
            What::Session => "session",
            What::Workers => "workers",
        }
    }
}

/// How a file is read (§3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Read {
    Json,
    Jsonl,
    Text,
    Tail,
}

impl Read {
    pub fn as_str(self) -> &'static str {
        match self {
            Read::Json => "json",
            Read::Jsonl => "jsonl",
            Read::Text => "text",
            Read::Tail => "tail",
        }
    }

    /// Whether it reads the last lines (and takes `lines`).
    pub fn is_lines(self) -> bool {
        matches!(self, Read::Jsonl | Read::Tail)
    }
}

/// Where a file's path is rooted (§3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathKind {
    /// `data/…`: the page's own folder; no grant.
    Data,
    /// Another relative path: under the page's canonical folder; no grant,
    /// and refused in a wide folder.
    Folder,
    /// Absolute, or `~/…`: the user's grant, for its canonical destination.
    Outside,
}

/// A telemetry parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Param {
    Text(String),
    Whole(u64),
    Flag(bool),
}

impl Serialize for Param {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Param::Text(t) => s.serialize_str(t),
            Param::Whole(n) => s.serialize_u64(*n),
            Param::Flag(b) => s.serialize_bool(*b),
        }
    }
}

/// A source, normalized.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Daemon {
        what: What,
        /// `"cwd":"."`: the page's folder's sessions only.
        here: bool,
    },
    Telemetry {
        method: String,
        params: BTreeMap<String, Param>,
        every: u32,
    },
    File {
        path: String,
        read: Read,
        lines: Option<u32>,
        every: u32,
        fresh: Option<u32>,
    },
}

impl Serialize for Source {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        self.entries(&mut m)?;
        m.end()
    }
}

impl Source {
    /// Its keys, in normal form, into a map being written.
    pub(crate) fn entries<M: SerializeMap>(&self, m: &mut M) -> Result<(), M::Error> {
        match self {
            Source::Daemon { what, here } => {
                m.serialize_entry("from", "daemon")?;
                m.serialize_entry("what", what.as_str())?;
                if matches!(what, What::Session | What::Workers) {
                    m.serialize_entry("session", "self")?;
                }
                if *here {
                    m.serialize_entry("cwd", ".")?;
                }
            }
            Source::Telemetry { method, params, every } => {
                m.serialize_entry("from", "telemetry")?;
                m.serialize_entry("method", method)?;
                if !params.is_empty() {
                    m.serialize_entry("params", params)?;
                }
                m.serialize_entry("every", every)?;
            }
            Source::File { path, read, lines, every, fresh } => {
                m.serialize_entry("from", "file")?;
                m.serialize_entry("path", path)?;
                m.serialize_entry("read", read.as_str())?;
                if let Some(n) = lines {
                    m.serialize_entry("lines", n)?;
                }
                m.serialize_entry("every", every)?;
                if let Some(f) = fresh {
                    m.serialize_entry("fresh", f)?;
                }
            }
        }
        Ok(())
    }

    pub fn from(&self) -> &'static str {
        match self {
            Source::Daemon { .. } => "daemon",
            Source::Telemetry { .. } => "telemetry",
            Source::File { .. } => "file",
        }
    }

    /// Its definition (§1.1), under `name`.
    pub fn def(&self, name: &str) -> Def {
        Def::of(name, &serde_json::to_vec(self).expect("a source serializes"))
    }

    /// Its cadence in seconds: `None` for the daemon, which has none.
    pub fn every(&self) -> Option<u32> {
        match self {
            Source::Daemon { .. } => None,
            Source::Telemetry { every, .. } | Source::File { every, .. } => Some(*every),
        }
    }

    /// A file's path kind.
    pub fn path_kind(&self) -> Option<PathKind> {
        match self {
            Source::File { path, .. } => Some(if path.starts_with('/') || path.starts_with("~/") {
                PathKind::Outside
            } else if path.starts_with("data/") {
                PathKind::Data
            } else {
                PathKind::Folder
            }),
            _ => None,
        }
    }

    /// Validate and normalize the source `name`, given at `path`. `froms`
    /// are the `from`s this build reads (§7.4).
    pub fn parse(name: &str, v: &Value, path: &str, froms: &[&str]) -> Result<Source, Error> {
        let o = object(v, path, "{from, …}")?;
        let fp = join(path, "from");
        let from = match o.get("from").and_then(Value::as_str) {
            Some(f) => f,
            None => return Err(Error::new(fp, "required: daemon, telemetry or file")),
        };
        if from == "cmd" {
            return Err(Error::new(
                fp,
                format!(
                    "pages/1 has no \"cmd\" (a page reads files, telemetry and the daemon). Write the command's output to data/{name}.json from your own turn or a script, and bind the file"
                ),
            ));
        }
        if !FROMS.contains(&from) {
            return Err(Error::new(fp, format!("{} is not a source (daemon, telemetry, file)", quote(from))));
        }
        if !froms.contains(&from) {
            let reads = super::listed(froms.iter().copied());
            return Err(Error::new(fp, format!("this cards doesn't read {} yet (it reads: {reads})", quote(from))));
        }
        match from {
            "daemon" => daemon(o, path),
            "telemetry" => telemetry(o, path),
            _ => file(o, path),
        }
    }
}

fn daemon(o: &Map<String, Value>, path: &str) -> Result<Source, Error> {
    known(o, &["from", "what", "session", "cwd"], path, "a daemon source takes what, session and cwd")?;
    let wp = join(path, "what");
    let what = match o.get("what").and_then(Value::as_str) {
        Some("sessions") => What::Sessions,
        Some("session") => What::Session,
        Some("workers") => What::Workers,
        Some(w) => return Err(Error::new(wp, format!("{} is not a daemon's (sessions, session, workers)", quote(w)))),
        None => return Err(Error::new(wp, "required: sessions, session or workers")),
    };
    let sp = join(path, "session");
    match (o.get("session"), what) {
        (None, What::Session | What::Workers) => return Err(Error::new(sp, "required: \"self\", the page's chat")),
        (Some(v), What::Session | What::Workers) if v != "self" => {
            return Err(Error::new(sp, format!("{} isn't one; a page reads its own chat: \"self\"", json_quote(v))));
        }
        (Some(_), What::Sessions) => return Err(Error::new(sp, "sessions reads the daemon's list; leave session out")),
        _ => {}
    }
    let here = match o.get("cwd") {
        None => false,
        Some(v) if v == "." && what == What::Sessions => true,
        Some(v) if v == "." => return Err(Error::new(join(path, "cwd"), "cwd is for sessions; leave it out")),
        Some(v) => return Err(Error::new(join(path, "cwd"), format!("{} isn't one; \".\" is the page's folder", json_quote(v)))),
    };
    Ok(Source::Daemon { what, here })
}

fn every(o: &Map<String, Value>, path: &str, (default, floor): (u32, u32), whose: &str) -> Result<u32, Error> {
    let p = join(path, "every");
    match o.get("every") {
        None => Ok(default),
        Some(v) => match v.as_u64() {
            Some(n) if n < u64::from(floor) => Err(Error::new(p, format!("{n} is under {whose} {floor} s"))),
            Some(n) if n <= u64::from(EVERY_MAX) => Ok(n as u32),
            _ => Err(Error::new(p, format!("must be whole seconds from {floor} to {EVERY_MAX} (got {})", json_quote(v)))),
        },
    }
}

fn telemetry(o: &Map<String, Value>, path: &str) -> Result<Source, Error> {
    known(o, &["from", "method", "params", "every"], path, "a telemetry source takes method, params and every")?;
    let mp = join(path, "method");
    let method = match o.get("method").and_then(Value::as_str) {
        Some(m) if METHODS.contains(&m) => m.to_string(),
        Some(m) if m.starts_with("config.") || m.starts_with("telemetry.config") => {
            return Err(Error::new(mp, "telemetry's config is never a source; read a telemetry.* method"));
        }
        Some(m) => {
            let names = METHODS.join(", ");
            return Err(Error::new(mp, format!("{} is not a method a page reads ({names})", quote(m))));
        }
        None => return Err(Error::new(mp, "required: a telemetry method, e.g. telemetry.summary")),
    };
    let mut params = BTreeMap::new();
    if let Some(v) = o.get("params") {
        let pp = join(path, "params");
        let po = object(v, &pp, "{name: value}")?;
        if po.len() > PARAMS_MAX {
            return Err(Error::new(pp, format!("at most {PARAMS_MAX} params (got {})", po.len())));
        }
        let mut keys: Vec<&String> = po.keys().collect();
        keys.sort();
        for k in keys {
            let kp = key_at(&pp, k);
            let ok = !k.is_empty() && k.len() <= 16 && k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
            if !ok {
                return Err(Error::new(kp, "a param's name is [a-z_]{1,16}"));
            }
            params.insert(k.clone(), param(k, &po[k], &kp)?);
        }
    }
    Ok(Source::Telemetry { method, params, every: every(o, path, crate::page::source::TELEMETRY_EVERY, "telemetry's")? })
}

fn param(k: &str, v: &Value, path: &str) -> Result<Param, Error> {
    let p = match v {
        Value::Bool(b) => Param::Flag(*b),
        Value::Number(n) => match n.as_u64() {
            Some(n) => Param::Whole(n),
            None => return Err(Error::new(path, format!("must be a whole number, text or true/false (got {})", json_quote(v)))),
        },
        Value::String(s) => {
            if let Some((c, why)) = refused_char(s) {
                return Err(Error::new(path, format!("holds U+{:04X} ({why}); remove it", c as u32)));
            }
            let n = s.chars().count();
            if n == 0 || n > PARAM_MAX {
                return Err(Error::new(path, format!("1 to {PARAM_MAX} characters (got {n})")));
            }
            Param::Text(s.clone())
        }
        _ => return Err(Error::new(path, format!("must be a whole number, text or true/false (got {})", json_quote(v)))),
    };
    if matches!(k, "from" | "to")
        && let Param::Text(s) = &p
        && !span(s)
    {
        return Err(Error::new(path, format!("{} isn't a time: milliseconds, or -<N>d or -<N>h back from now", quote(s))));
    }
    Ok(p)
}

/// `-<N>d` or `-<N>h`: a rolling span (§3.2).
fn span(s: &str) -> bool {
    let Some(rest) = s.strip_prefix('-') else { return false };
    let Some(n) = rest.strip_suffix('d').or_else(|| rest.strip_suffix('h')) else { return false };
    matches!(crate::block::decimal(n), Some((_, "")))
}

fn file(o: &Map<String, Value>, path: &str) -> Result<Source, Error> {
    known(o, &["from", "path", "read", "lines", "every", "fresh"], path, "a file source takes path, read, lines, every and fresh")?;
    let pp = join(path, "path");
    let p = match o.get("path").and_then(Value::as_str) {
        Some(p) => p,
        None => return Err(Error::new(pp, "required: data/<file>, a path in the page's folder, or an absolute one")),
    };
    file_path(p, &pp)?;
    let rp = join(path, "read");
    let read = match o.get("read").map(|v| v.as_str()) {
        None => Read::Json,
        Some(Some("json")) => Read::Json,
        Some(Some("jsonl")) => Read::Jsonl,
        Some(Some("text")) => Read::Text,
        Some(Some("tail")) => Read::Tail,
        Some(_) => return Err(Error::new(rp, format!("{} is not a read (json, jsonl, text, tail)", json_quote(&o["read"])))),
    };
    let lines = match (o.get("lines"), read.is_lines()) {
        (Some(_), false) => return Err(Error::new(join(path, "lines"), "lines is for jsonl and tail; leave it out")),
        (Some(v), true) => Some(small(v, &join(path, "lines"), 1, LINES_MAX)?),
        (None, true) => Some(LINES_DEFAULT),
        (None, false) => None,
    };
    let every = every(o, path, FILE_EVERY, "a file's")?;
    let fresh = o.get("fresh").map(|v| small(v, &join(path, "fresh"), 1, FRESH_MAX)).transpose()?;
    Ok(Source::File { path: p.to_string(), read, lines, every, fresh })
}

/// §3.3's rules for any path: at most 512 bytes; no NUL, `..` or empty
/// component.
fn file_path(p: &str, path: &str) -> Result<(), Error> {
    if p.is_empty() {
        return Err(Error::new(path, "must not be empty"));
    }
    if p.len() > PATH_MAX_BYTES {
        return Err(Error::new(path, format!("at most {PATH_MAX_BYTES} bytes (got {})", p.len())));
    }
    if let Some((c, why)) = refused_char(p) {
        return Err(Error::new(path, format!("holds U+{:04X} ({why}); remove it", c as u32)));
    }
    let body = p.strip_prefix('/').or_else(|| p.strip_prefix("~/")).unwrap_or(p);
    for seg in body.split('/') {
        if seg.is_empty() {
            return Err(Error::new(path, format!("{} has an empty component; write each folder once", quote(p))));
        }
        if seg == ".." {
            return Err(Error::new(path, format!("{} climbs with ..; name the file by its absolute path, which asks the user", quote(p))));
        }
    }
    Ok(())
}

/// A call's or a page's `sources`: names to a source, or (in a call) to
/// null, which removes it.
pub(crate) fn parse_map(v: &Value, path: &str, froms: &[&str], nulls: bool) -> Result<BTreeMap<String, Option<Source>>, Error> {
    let o = object(v, path, "{name: source}")?;
    let mut keys: Vec<&String> = o.keys().collect();
    keys.sort();
    let mut out = BTreeMap::new();
    for k in keys {
        let p = key_at(path, k);
        if k == SAVED {
            return Err(Error::new(p, "saved is reserved: it is the page's kept form values; pick another name"));
        }
        if !source_name(k) {
            return Err(Error::new(p, "a source's name must match ^[a-z][a-z0-9_]{0,15}$"));
        }
        let s = match &o[k] {
            Value::Null if nulls => None,
            v => Some(Source::parse(k, v, &p, froms)?),
        };
        out.insert(k.clone(), s);
    }
    Ok(out)
}
