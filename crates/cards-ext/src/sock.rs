//! The rules every socket this process serves is bound by (`docs/pages.md`
//! §7.2, `docs/control.md` §1.3): the pages lane's and the control lane's,
//! through this one module.
//!
//! The run folder must be a real folder of this user's with no group or
//! other bits. An instance serves only while it holds `<socket>.lock`,
//! opened with no link followed. A stale socket is replaced only if the path
//! still names it; another live listener, or anything that isn't a socket,
//! is left alone and nothing is bound. The socket is bound in a private
//! folder (0700) made for it, set to 0600, then moved into place, so it never
//! exists with a wider mode. On stop the path is removed only if it is still
//! this instance's. Each lane reads its peers' credentials on accept and
//! closes another user's before reading a byte ([`sys::peer`]).

use std::fs::File;
use std::io;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::page::sys;

/// A socket bound and in place, with the lock that keeps it this
/// instance's.
pub struct Bound {
    pub listener: UnixListener,
    pub path: PathBuf,
    ours: (u64, u64),
    _lock: File,
}

/// Why nothing was bound: said in the extension's log, and to a test.
#[derive(Debug, PartialEq, Eq)]
pub struct Dormant(pub String);

/// `<sock>.lock`.
pub fn lock_path(sock: &Path) -> PathBuf {
    let mut s = sock.as_os_str().to_owned();
    s.push(".lock");
    PathBuf::from(s)
}

fn same(m: &std::fs::Metadata) -> (u64, u64) {
    (m.dev(), m.ino())
}

/// Bind `sock` (in `run`, as `me`) under the rules above. `service` names
/// the lane in what is said; `look` is the stat of the path, not followed
/// (a test can fail it).
pub fn bind(
    run: &Path,
    sock: &Path,
    me: u32,
    service: &str,
    look: impl Fn(&Path) -> io::Result<std::fs::Metadata>,
) -> Result<Bound, Dormant> {
    let shown = sock.display().to_string();
    let dormant = |why: String| Dormant(why);
    // The run folder: a real folder of this user's, private.
    let m = std::fs::symlink_metadata(run).map_err(|e| dormant(format!("{e} on {}", run.display())))?;
    if !m.is_dir() || m.uid() != me || m.mode() & 0o077 != 0 {
        return Err(dormant(format!(
            "{} isn't a private folder of this user's (uid {}, mode {:o}); {service} isn't served",
            run.display(),
            m.uid(),
            m.mode() & 0o777
        )));
    }
    // The lock, from before the path is looked at until the lane stops.
    let lock = sys::open_lock(&lock_path(sock)).map_err(|e| dormant(format!("{e} on {shown}.lock")))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Err(dormant(format!("another instance holds {shown}.lock"))),
        Err(std::fs::TryLockError::Error(e)) => return Err(dormant(format!("{e} on {shown}.lock"))),
    }
    // What is at the path: nothing, a stale socket, or something left alone.
    // A look that fails is never taken for nothing there: nothing is bound.
    let stale = match look(sock) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(dormant(format!("{e} on {shown}"))),
        Ok(m) if m.file_type().is_socket() => match sys::connect(sock, Duration::from_secs(1)) {
            Ok(_) => return Err(dormant(format!("another live process answers on {shown}; left alone"))),
            Err(e) if e.raw_os_error() == Some(libc::ECONNREFUSED) => Some(same(&m)),
            Err(e) => return Err(dormant(format!("{e} on {shown}; left alone"))),
        },
        Ok(_) => return Err(dormant(format!("{shown} isn't a socket; left alone"))),
    };
    // Bound at a private name, set to 0600, then moved into place.
    let mut r = [0u8; 8];
    sys::random(&mut r);
    let tmp = run.join(format!(".{service}-{}-{}.tmp", sys::pid(), r.iter().map(|b| format!("{b:02x}")).collect::<String>()));
    sys::mkdir(&tmp).map_err(|e| dormant(format!("{e} on {}", tmp.display())))?;
    let at = tmp.join("s");
    let placed = (|| -> io::Result<UnixListener> {
        let l = UnixListener::bind(&at)?;
        std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o600))?;
        match stale {
            None => sys::rename_noreplace(&at, sock)?,
            Some(id) => {
                // Replaced only if the path still names that same socket.
                let now = std::fs::symlink_metadata(sock)?;
                if same(&now) != id {
                    return Err(io::Error::other("the path changed while it was looked at; left alone"));
                }
                std::fs::rename(&at, sock)?;
            }
        }
        Ok(l)
    })();
    let _ = std::fs::remove_file(&at);
    let _ = std::fs::remove_dir(&tmp);
    let listener = placed.map_err(|e| dormant(format!("{e} on {shown}")))?;
    let ours = std::fs::symlink_metadata(sock).map(|m| same(&m)).map_err(|e| dormant(format!("{e} on {shown}")))?;
    Ok(Bound { listener, path: sock.to_path_buf(), ours, _lock: lock })
}

/// What a lane keeps of its [`Bound`] once its listener is handed to the
/// accept loop: the path, its identity, and the lock.
pub struct Placed {
    pub path: PathBuf,
    ours: (u64, u64),
    _lock: File,
}

impl Bound {
    /// The listener, for the accept loop, and what the lane keeps.
    pub fn split(self) -> (UnixListener, Placed) {
        (self.listener, Placed { path: self.path, ours: self.ours, _lock: self._lock })
    }
}

impl Placed {
    /// Remove the path, only if it is still this instance's socket. The
    /// lock file stays; the lock goes with this.
    pub fn remove(&self) {
        if std::fs::symlink_metadata(&self.path).is_ok_and(|m| same(&m) == self.ours) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
