//! §1.3's first two checks, answered at `initialize` from its own params
//! and environment and nothing else: `HOME` names `<base>`, and the host
//! found this plugin at `<base>/plugins/cards`, compared as text, component
//! by component, never resolved. And Linux's courtesy: whether the parent's
//! argv says it is a daemon at all.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use super::folder::shown;

/// The plugin's folder name under `<base>/plugins/`.
pub const PLUGIN: &str = "cards";
/// What every refusal of checks 2 and 3 starts with.
pub const NEED_DAEMON: &str = "cards_page: pages need a Synaps daemon on its default folders";

/// `pages/1`'s roots (§1.3): `<base>` is `$HOME/.synaps-cli`, and its run
/// folder `<base>/run`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roots {
    pub home: PathBuf,
    pub base: PathBuf,
    pub run: PathBuf,
}

impl Roots {
    /// Check 1: `HOME` is set and absolute.
    pub fn from_home(home: Option<OsString>) -> Option<Roots> {
        let home = PathBuf::from(home?);
        if !home.is_absolute() {
            return None;
        }
        let base = home.join(".synaps-cli");
        let run = base.join("run");
        Some(Roots { home, base, run })
    }

    /// A profile's folder (`CLI:core/config.rs:132-138`): `<base>` for the
    /// default, `<base>/<profile>` for a named one.
    pub fn profile_dir(&self, profile: Option<&str>) -> PathBuf {
        match profile {
            None => self.base.clone(),
            Some(p) => self.base.join(p),
        }
    }

    /// A path as a refusal shows it.
    pub fn shown(&self, p: &Path) -> String {
        shown(&p.to_string_lossy(), &self.home)
    }

    /// Check 2: the host found this plugin at `<base>/plugins/cards`. Its
    /// path is compared as text, component by component, and never
    /// resolved: `<base>/plugins/cards` may be a link to a checkout. Else the
    /// refusal that says which: a project's copy, or another base.
    pub fn check_plugin_root(&self, plugin_root: Option<&str>) -> Result<(), String> {
        let want = self.base.join("plugins").join(PLUGIN);
        let Some(given) = plugin_root else {
            return Err(format!("{NEED_DAEMON}. This one names no plugin folder for cards. Nothing was made"));
        };
        let given = Path::new(given);
        if given.is_absolute() && given.components().eq(want.components()) {
            return Ok(());
        }
        let parts: Vec<Component> = given.components().collect();
        let project = parts.len() >= 3
            && parts[parts.len() - 2] == Component::Normal("plugins".as_ref())
            && parts[parts.len() - 3] == Component::Normal(".synaps".as_ref());
        if project {
            return Err(format!(
                "cards_page: pages need the cards installed for the user ({}). This chat runs a project's copy, {}, and that \
                 copy takes the user's place while it is there. Nothing was made",
                self.shown(&want),
                self.shown(given)
            ));
        }
        let from = given.parent().unwrap_or(given);
        Err(format!(
            "{NEED_DAEMON}. This one loads its plugins from {}, not {}. Nothing was made",
            self.shown(from),
            self.shown(&self.base.join("plugins"))
        ))
    }
}

/// Linux's courtesy (§1.3): `Some(false)` when the parent's argv can be read
/// and has no `daemon` in it (an in-process `synaps`), as synaps-dash reads
/// it (`DASH:main.ts:125-131`). `None` where it can't be told. It only
/// changes what a refusal says, and that a call doesn't wait on a proof
/// that can't come: check 3 is the rule.
pub fn parent_is_daemon(ppid: u32) -> Option<bool> {
    if !cfg!(any(target_os = "linux", target_os = "android")) {
        return None;
    }
    let argv = std::fs::read(format!("/proc/{ppid}/cmdline")).ok()?;
    Some(argv.split(|b| *b == 0).any(|a| a == b"daemon"))
}

/// The refusal for an in-process `synaps` (§1.3).
pub const IN_PROCESS: &str = "cards_page: pages need the Synaps daemon, and this chat runs in-process. Nothing was made";
