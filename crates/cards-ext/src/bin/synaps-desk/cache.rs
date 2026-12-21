//! The CLI's cache of the desk's listing (`docs/control.md` §3.5 "Help",
//! C1d): the last live `commands`, without `off`, shown when no desk is
//! there to ask.
//!
//! **Where:** `$XDG_CACHE_HOME/synaps-desk/commands.json` when that is set
//! and absolute, else `~/.cache/synaps-desk/commands.json`. One file: the
//! last write wins, and it says which desk it came from.
//!
//! **Written** beside and renamed over, its folder 0700 and the file 0600,
//! at most a frame; a write that fails says nothing. **Read** only as a
//! file of at most a frame, version 1, of its shape; anything else is no
//! cache. `off` is one window's, now: taken out as it is written, and again
//! as it is read.

use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use cards_spec::control::FRAME_MAX;
use serde_json::{Value, json};

use super::Env;

/// What this CLI writes and reads.
const VERSION: u64 = 1;

/// The last live listing, as kept.
#[derive(Clone, Debug, PartialEq)]
pub struct Cached {
    /// When it was read, in unix ms.
    pub at: u64,
    /// The desk it came from, if the answer named one.
    pub desk: Option<String>,
    /// It holds the user's Specs too (`commands --all`).
    pub all: bool,
    /// Its Specs, each without `off`.
    pub specs: Vec<Value>,
}

/// Where the cache is, if anywhere.
pub fn path(env: Env) -> Option<PathBuf> {
    let absolute = |k: &str| env(k).map(PathBuf::from).filter(|p| p.is_absolute());
    let base = absolute("XDG_CACHE_HOME").or_else(|| absolute("HOME").map(|h| h.join(".cache")))?;
    Some(base.join("synaps-desk").join("commands.json"))
}

/// A Spec as the cache keeps it: an object with a string `id`, `off`
/// taken out. Anything else isn't one.
fn spec(v: &Value) -> Option<Value> {
    let mut o = v.as_object()?.clone();
    o.get("id")?.as_str()?;
    o.remove("off");
    Some(Value::Object(o))
}

impl Cached {
    /// A live listing's, read at `at`: none unless every Spec is one.
    pub fn of(listing: &Value, at: u64, desk: Option<&str>, all: bool) -> Option<Cached> {
        let specs = listing.as_array()?.iter().map(spec).collect::<Option<Vec<_>>>()?;
        Some(Cached { at, desk: desk.map(String::from), all, specs })
    }

    fn json(&self) -> Value {
        json!({ "version": VERSION, "at": self.at, "desk": self.desk, "all": self.all, "specs": self.specs })
    }

    fn parse(bytes: &[u8]) -> Option<Cached> {
        let v: Value = serde_json::from_slice(bytes).ok()?;
        let o = v.as_object()?;
        if o.get("version")?.as_u64()? != VERSION {
            return None;
        }
        let at = o.get("at")?.as_u64()?;
        let desk = match o.get("desk")? {
            Value::Null => None,
            Value::String(d) => Some(d.as_str()),
            _ => return None,
        };
        let all = o.get("all")?.as_bool()?;
        Cached::of(o.get("specs")?, at, desk, all)
    }

    /// `cached`'s value beside a failure: the listing (the agent's Specs,
    /// unless `all` was asked and the cache holds the user's too), or
    /// `help <cmd>`'s one Spec, null if it isn't held.
    pub fn shown(&self, all: bool, one: Option<&str>) -> Value {
        let result = match one {
            Some(cmd) => self.specs.iter().find(|s| s["id"] == cmd).cloned().unwrap_or(Value::Null),
            None => Value::Array(self.specs.iter().filter(|s| all || !s["agent"].is_null()).cloned().collect()),
        };
        json!({ "at": self.at, "desk": self.desk, "all": all && self.all, "result": result })
    }
}

/// Keep `c` at `path`. A failure says nothing: the live answer stands.
pub fn write(path: &Path, c: &Cached) {
    let _ = try_write(path, c);
}

fn try_write(path: &Path, c: &Cached) -> std::io::Result<()> {
    let bytes = c.json().to_string().into_bytes();
    if bytes.len() > FRAME_MAX {
        return Err(std::io::Error::other("past a frame"));
    }
    let dir = path.parent().ok_or_else(|| std::io::Error::other("no folder"))?;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    // Its own name: a write beside never meets another's.
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    let tmp = dir.join(format!(".commands.json.{}.{nanos}", std::process::id()));
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    let done = f.write_all(&bytes).and_then(|()| std::fs::rename(&tmp, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

/// The cache at `path`, if there is one.
pub fn read(path: &Path) -> Option<Cached> {
    // A file, not a folder or a pipe a read would wait on.
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(FRAME_MAX as u64 + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() > FRAME_MAX {
        return None;
    }
    Cached::parse(&bytes)
}

/// Now, in unix ms.
pub fn now_ms() -> u64 {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}
