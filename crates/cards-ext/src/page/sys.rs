//! The system calls pages need, on a Unix (`docs/pages.md` §1.3, §1.4,
//! §5.4): who this process is and who its parent is, files opened with no
//! link followed and made private from the start, a rename that refuses to
//! replace, a folder's sync, a socket's peer, and the horizon's clock.

use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

/// The horizon's clock (§5.4): one that stands still while the machine is
/// suspended, as the host's own timers do. Checked for R1b (Shady, Round
/// 3.2), not taken from the design:
/// - Linux: `CLOCK_MONOTONIC` "does not count time that the system is
///   suspended" (`clock_gettime(2)`); `CLOCK_BOOTTIME` is the one that does.
/// - macOS: `CLOCK_UPTIME_RAW` "does not increment while the system is
///   asleep" (`clock_gettime(3)`, quoted in std).
/// - Rust 1.100.0's `Instant` reads the same two
///   (`library/std/src/sys/time/unix.rs:54-74`: `CLOCK_UPTIME_RAW` where
///   `target_vendor = "apple"`, else `CLOCK_MONOTONIC`), so the host's 120 s
///   and this horizon count the same time.
///
/// This reads its clock by name, so a change in std changes nothing here,
/// and a test pins the id.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub const HORIZON_CLOCK: (libc::clockid_t, &str) = (libc::CLOCK_MONOTONIC, "CLOCK_MONOTONIC");
#[cfg(target_vendor = "apple")]
pub const HORIZON_CLOCK: (libc::clockid_t, &str) = (libc::CLOCK_UPTIME_RAW, "CLOCK_UPTIME_RAW");
#[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
pub const HORIZON_CLOCK: (libc::clockid_t, &str) = (libc::CLOCK_MONOTONIC, "CLOCK_MONOTONIC");

/// The horizon's clock, in milliseconds from an arbitrary start.
pub fn mono_ms() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is a valid timespec to write into, and the clock id is
    // one this platform has.
    let r = unsafe { libc::clock_gettime(HORIZON_CLOCK.0, &mut ts) };
    assert_eq!(r, 0, "{} can't be read", HORIZON_CLOCK.1);
    (ts.tv_sec as u64).saturating_mul(1000).saturating_add(ts.tv_nsec as u64 / 1_000_000)
}

pub fn uid() -> u32 {
    // SAFETY: getuid can't fail.
    unsafe { libc::getuid() }
}

pub fn pid() -> u32 {
    std::process::id()
}

/// `getppid()`.
pub fn ppid() -> u32 {
    std::os::unix::process::parent_id()
}

/// Whether a process with this pid exists (one of another user's counts).
pub fn alive(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else { return false };
    if pid <= 0 {
        return false;
    }
    // SAFETY: signal 0 sends nothing; it only asks whether the pid exists.
    let r = unsafe { libc::kill(pid, 0) };
    r == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

const NOFOLLOW: i32 = libc::O_NOFOLLOW | libc::O_CLOEXEC;

/// A new private file (0600 from its creation), never through a link.
pub fn create_new(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(NOFOLLOW).open(path)
}

/// A file to read, never through a link.
pub fn open_read(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).custom_flags(NOFOLLOW).open(path)
}

/// The store's lock file: made once, 0600, never through a link.
pub fn open_lock(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).custom_flags(NOFOLLOW).open(path)
}

/// Read a whole file of at most `max` bytes, never through a link.
pub fn read_max(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    let mut f = open_read(path)?;
    let mut out = Vec::new();
    (&mut f).take(max as u64 + 1).read_to_end(&mut out)?;
    if out.len() > max {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("over {max} bytes")));
    }
    Ok(out)
}

/// A private folder (0700 from its creation).
pub fn mkdir(path: &Path) -> io::Result<()> {
    DirBuilder::new().mode(0o700).create(path)
}

/// Sync a folder, so a rename in it survives a power loss.
pub fn sync_dir(path: &Path) -> io::Result<()> {
    OpenOptions::new().read(true).custom_flags(NOFOLLOW | libc::O_DIRECTORY).open(path)?.sync_all()
}

fn c_path(p: &Path) -> io::Result<std::ffi::CString> {
    std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a path with a NUL"))
}

/// Rename `from` to `to`, refusing to replace anything there (§1.4):
/// `renameat2(RENAME_NOREPLACE)` on Linux, `renamex_np(RENAME_EXCL)` on
/// macOS. Where neither is there (an old kernel, a file system without
/// it), the target is looked for first: the caller holds the store's lock,
/// which is the guard then.
pub fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    let (f, t) = (c_path(from)?, c_path(to)?);
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        // SAFETY: both are NUL-terminated paths that outlive the call.
        let r =
            unsafe { libc::syscall(libc::SYS_renameat2, libc::AT_FDCWD, f.as_ptr(), libc::AT_FDCWD, t.as_ptr(), libc::RENAME_NOREPLACE) };
        if r == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if !matches!(e.raw_os_error(), Some(libc::ENOSYS) | Some(libc::EINVAL)) {
            return Err(e);
        }
    }
    #[cfg(target_vendor = "apple")]
    {
        // SAFETY: both are NUL-terminated paths that outlive the call.
        let r = unsafe { libc::renamex_np(f.as_ptr(), t.as_ptr(), libc::RENAME_EXCL) };
        if r == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if !matches!(e.raw_os_error(), Some(libc::ENOTSUP) | Some(libc::EINVAL)) {
            return Err(e);
        }
    }
    let _ = (&f, &t);
    match std::fs::symlink_metadata(to) {
        Ok(_) => Err(io::Error::from_raw_os_error(libc::EEXIST)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => std::fs::rename(from, to),
        Err(e) => Err(e),
    }
}

/// Who is on the far end of a Unix socket, where the platform says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Peer {
    pub uid: u32,
    /// `None` where the platform doesn't say.
    pub pid: Option<u32>,
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn peer(s: &UnixStream) -> io::Result<Peer> {
    let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `cred` is a ucred of `len` bytes to write into.
    let r = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut cred).cast(), &mut len) };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Peer { uid: cred.uid, pid: u32::try_from(cred.pid).ok().filter(|p| *p > 0) })
}

#[cfg(target_vendor = "apple")]
pub fn peer(s: &UnixStream) -> io::Result<Peer> {
    let (mut uid, mut gid) = (0, 0);
    // SAFETY: both are written by the call.
    if unsafe { libc::getpeereid(s.as_raw_fd(), &mut uid, &mut gid) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut pid: libc::pid_t = 0;
    let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: `pid` is a pid_t of `len` bytes to write into.
    let r = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &mut len) };
    let pid = if r == 0 { u32::try_from(pid).ok().filter(|p| *p > 0) } else { None };
    Ok(Peer { uid, pid })
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
pub fn peer(s: &UnixStream) -> io::Result<Peer> {
    let (mut uid, mut gid) = (0, 0);
    // SAFETY: both are written by the call.
    if unsafe { libc::getpeereid(s.as_raw_fd(), &mut uid, &mut gid) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Peer { uid, pid: None })
}

/// Connect to a Unix socket within `limit`: a listener whose queue is full
/// is no answer, rather than a wait. The stream is blocking after.
pub fn connect(path: &Path, limit: Duration) -> io::Result<UnixStream> {
    let start = Instant::now();
    let bytes = path.as_os_str().as_bytes();
    // SAFETY: an all-zero sockaddr_un is a valid one to fill.
    let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    if bytes.len() >= addr.sun_path.len() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "a socket path too long for sun_path"));
    }
    addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
    for (d, s) in addr.sun_path.iter_mut().zip(bytes) {
        *d = *s as libc::c_char;
    }
    // SAFETY: a new socket; its fd is owned below.
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is a socket this function just made and owns.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    set_flag(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC)?;
    set_nonblocking(fd.as_raw_fd(), true)?;
    let len = std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t;
    // SAFETY: `addr` is a sockaddr_un of `len` bytes.
    let r = unsafe { libc::connect(fd.as_raw_fd(), (&raw const addr).cast(), len) };
    if r != 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::EINPROGRESS) {
            return Err(e);
        }
        let left = limit.saturating_sub(start.elapsed());
        let mut p = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLOUT, revents: 0 };
        // SAFETY: one pollfd.
        let n = unsafe { libc::poll(&mut p, 1, left.as_millis().min(i32::MAX as u128) as i32) };
        if n <= 0 {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "no answer in time"));
        }
        let mut err: libc::c_int = 0;
        let mut l = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
        // SAFETY: `err` is a c_int of `l` bytes.
        unsafe { libc::getsockopt(fd.as_raw_fd(), libc::SOL_SOCKET, libc::SO_ERROR, (&raw mut err).cast(), &mut l) };
        if err != 0 {
            return Err(io::Error::from_raw_os_error(err));
        }
    }
    set_nonblocking(fd.as_raw_fd(), false)?;
    Ok(UnixStream::from(fd))
}

fn set_nonblocking(fd: i32, on: bool) -> io::Result<()> {
    // SAFETY: fcntl on an fd this module owns.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    let flags = if on { flags | libc::O_NONBLOCK } else { flags & !libc::O_NONBLOCK };
    set_flag(fd, libc::F_SETFL, flags)
}

fn set_flag(fd: i32, cmd: i32, value: i32) -> io::Result<()> {
    // SAFETY: fcntl on an fd this module owns.
    if unsafe { libc::fcntl(fd, cmd, value) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// This host's name, as the lane's `info` says it.
pub fn hostname() -> String {
    let mut b = [0u8; 256];
    // SAFETY: `b` is 256 bytes to write into.
    if unsafe { libc::gethostname(b.as_mut_ptr().cast(), b.len()) } != 0 {
        return String::new();
    }
    let n = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..n]).into_owned()
}

/// Random bytes, from the kernel.
pub fn random(buf: &mut [u8]) {
    let mut f = File::open("/dev/urandom").expect("/dev/urandom");
    f.read_exact(buf).expect("random bytes");
}
