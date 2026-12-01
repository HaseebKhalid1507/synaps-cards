"""The eval's own daemon, isolated as scripts/smoke.py isolates its one
(its module docs; `main` 348-445, `Daemon` 264-345), and its sessions:

- everything runs in a throwaway Synaps home under the run's work
  directory: `HOME`, `SYNAPS_BASE_DIR`, and a short `SYNAPS_RUNTIME_DIR` of
  its own, so nothing of the user's is read or written and no running
  daemon is touched;
- the harness talks only to the socket it saw appear in its own runtime
  directory while the daemon it started is alive, sends nothing on a
  connection to it unless that connection's listener is that daemon
  (`connect`: `peer_pid`, the kernel's word, on the connection itself),
  and nothing past `hello` unless the daemon's `welcome` names that
  daemon's pid. Its sessions and its control frames alike (**the
  control**, review #14 round 9, R9-1): the reload and the stop are frames
  the harness sends itself (`control`), as the engine's own client sends
  them, never the engine's CLI, which would connect to the path again,
  unchecked, so a listener the agent put there could answer for the
  daemon;
- the daemon carries that runtime directory and
  `SYNAPS_DAEMON_AUTOSPAWN=0`, so nothing in it can find or start another
  daemon;
- its sessions are owned: they end when the harness's connection does.

The plugin is installed as a user installs it: this checkout cloned into
`<home>/plugins/cards` at its HEAD, then `scripts/setup.sh`. The harness's
helper, `cards-eval`, is built in the same clone and copied out of it
before the daemon starts ("The harness's own steps"). Blocks go on and off as
§1.1 says: `extension.cards.blocks` in the home's config, then the
extension's reload, as `synaps daemon reload-extension cards` asks for it
(its `reload_extension` frame, on the harness's checked connection: "the
control"). That the provider was offered the arm's tools is checked on
every request (`turns.arm_offered`, in report.py's eligibility), not
taken from the reload's answer.

**Single-agent** (turns.py's "Single-agent"; review #14 round 4, R4-1):
the home's config, before the daemon starts, has `disabled_tools` list
the engine's delegation tools (`single_agent`). The engine reads it at
boot (SynapsCLI `0a71ea0d`, `core/config.rs` 2414-2416, a comma list
trimmed, 1773-1778) and removes them from the shared registry before any
plugin or MCP server registers (`host.rs` 176-180), and from every
worker's (440-465), so no session is offered them. Every arm's config
keeps the line. A config that has a `disabled_tools` already is refused,
not merged. That they're not offered is checked on every request the
provider gets (run.py's `run_all`), not taken from the config.

**The tools' environment** (review #14 round 6, R6-1): every session's
`hello` carries the environment its tools spawn with (`tool_env`), never
`null`. With none, the engine's tools inherit the daemon's own
(SynapsCLI `0a71ea0d`: `daemon/conn.rs` 463-465 takes the hello's,
`session/actor.rs` 790-810 hands it to the runtime, `runtime/mod.rs`
1634-1638 reads `None` as the process's, and `tools/bash.rs` 527-529 and
`process_scope.rs` 163-165 spawn with all of it), and the daemon's holds
the provider's credential: the key, or the broker's address and the
run's token. Given one, a shell starts from it alone (`bash.rs` 560:
`env_clear`, then the snapshot), as the PTY shell and the Unix tools do
(`shell/pty.rs` 196-199, `unix_programs.rs` 33-34). It is the daemon's
own variables, by name (`TOOL_ENV`: the throwaway home, `PATH`, the
runtime directory, ...), none of `env`'s: the provider's address and
credential stay the daemon's. The session's journal keeps it (`actor.rs`
805-808), so it holds nothing secret.

**The sandbox** (review #14 round 7, R7-1). A clean environment isn't a
boundary: a process of the same user can read another's starting
environment (`/proc/<pid>/environ`) and its files. So the daemon runs in a
bubblewrap sandbox (`bwrap`, `sandbox_argv`), and with it everything it
starts: a shell, the PTY shell, an extension, and the engine's own file
tools, which run in its process. In it:
- a PID namespace of its own (`--unshare-pid`, a `/proc` of its own): no
  process outside it is there to read, the harness and its relay
  included, nor any other of the user's;
- a filesystem of its own (a fresh root): the system's directories
  (`/usr`, `/etc`, and `/bin`, `/lib` and the like as the host has them),
  read-only; the daemon's binary, read-only; and, writable, the run's own
  home (its config, plugin and journals), its cwd, its workspaces (`runs`)
  and its runtime directory, each at its own path, so the socket the
  harness talks to is the one inside. Nothing else of the user's exists in
  it: not the home's dotfiles, not `~/.synaps-cli` (the user's config,
  provider logins and broker files), not the machine token's file, and a
  `/tmp` of its own. A mount that would show one is refused, the
  read-only ones as the writable (`mount_plan`; review #14 round 8, R8-2):
  one whose source is, holds or lies in `~/.synaps-cli` or a file `hide`
  names, or holds the home. So a machine token's file may be anywhere
  but in `/usr`, `/etc` (and `/bin`, `/lib` and the like where the host
  has directories there, not links), the run's own directories or the
  daemon's binary; anywhere else, the home included, it isn't in the
  sandbox. The plan is checked when the daemon is made, before anything
  is installed, and again when it starts;
- `--die-with-parent`, and the namespace's end: once the daemon exits,
  bwrap does, and every process left in the sandbox is killed, so nothing
  the agent started outlives the daemon (nor the harness).
The network stays the machine's: the daemon reaches the harness's tap and
relay at the loopback addresses it is given, and nothing else needs one.
The daemon names itself by its namespace's pid, so the harness checks the
`welcome` against that (`inner_pid`). With no bwrap, or none that can make
a sandbox, the daemon isn't started.

**The harness's own steps** (review #14 round 8, R8-1). Everything in the
sandbox's writable directories is the agent's to change, a file into a
link to anywhere, an executable into another, the workspace's modules
into code that runs as they're imported. So nothing the harness does
there runs out here once the daemon has started; each step runs in a
sandbox of its own (`contain`), whose view is the daemon's: the run's
workspace (made from a copy the harness seeds in a directory of its own,
harness.py's `workspace`), the judge's tests (taskset.py's `judge`, the
check put in place and the workspace's tests run in it), the home's
config for each arm (`write_config`, replacing whatever is there) and
nothing else: the reload and the stop are frames, not commands (the
control). Its
writable directories are the daemon's own, never a path in one (a link
could lead anywhere); a link inside resolves in the sandbox, where
nothing of the user's is; it has a PID namespace of its own, so
whatever its step starts ends with it, and no network. The harness's
`cards-eval` is a copy made before the daemon starts, in `trusted`,
which is in no sandbox, so the agent can't replace what the harness
runs (the clone's own is the sandbox's). The harness reads, out here,
only what the daemon sends on the socket (whose listener is checked)
and what a contained step prints. A work directory a sandbox has had is
never used again: its plugin would be built, and its hooks run, out
here. Before the daemon starts nothing of the agent's has run, so the
install's clone, build and reads (run.py's `_block_tools`) are of the
checkout's own bytes.

**The teardown** (review #14 round 9, R9-3), `stop`: whatever any step
of it does, every step is taken. The sessions are closed; the stop is
asked for (the control's `shutdown`), and what it got recorded; the
daemon's sandbox is waited for, a bounded time, then sent SIGTERM, then
SIGKILL (bwrap's end is its sandbox's: everything in it is killed with
it); the log is closed; the runtime directory removed. Each step that
fails is named in the record's `teardown_failed`, never taken for success,
and a run whose teardown failed isn't eligible (report.py). A daemon only
partly started is torn down the same way.

**What a tool can still reach** (the accepted residual): the daemon's own,
as in any Synaps session. Its environment holds the provider's address and
the run's credential (the relay's token on the broker, which fetches an
access token of the pinned account while the relay lives; a key
otherwise: on a key, then, a tool can read the key itself, which is as
long-lived as the operator made it), and the run's home holds the
session's journals. On the broker, nothing long-lived of the user's is in
the sandbox.
"""

import contextlib
import hashlib
import json
import os
import queue
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from pathlib import Path

from .turns import DELEGATION_TOOLS

# The tools' environment (module docs): the daemon's own variables, by name.
TOOL_ENV = ("HOME", "PATH", "USER", "LANG", "TERM", "SYNAPS_BASE_DIR", "SYNAPS_RUNTIME_DIR", "SYNAPS_DAEMON_AUTOSPAWN", "RUST_LOG",
            "PYTHONDONTWRITEBYTECODE")

ROOT = Path(__file__).resolve().parents[2]
# The sandbox (module docs): the system's directories, read-only, and these, as the host has them (a link or a directory).
SYSTEM_DIRS = ("/usr", "/etc")
SYSTEM_LINKS = ("/bin", "/sbin", "/lib", "/lib64", "/lib32", "/libx32")
PROTOCOL = 3  # the daemon's session wire (SynapsCLI `session/wire.rs`, PROTOCOL_VERSION)


def lines_of(stream):
    q = queue.Queue()

    def pump():
        try:
            for line in stream:
                q.put(line)
        except (OSError, ValueError):
            pass
        q.put(None)

    threading.Thread(target=pump, daemon=True).start()
    return q



def single_agent(config):
    """A home's config with the delegation tools disabled (module docs)."""
    if any(line.split("=", 1)[0].strip() == "disabled_tools" for line in config.splitlines()):
        raise RuntimeError("the eval's home config already has disabled_tools: B5's own is the delegation tools, not merged")
    return config + ("\n" if config and not config.endswith("\n") else "") + f"disabled_tools = {', '.join(DELEGATION_TOOLS)}\n"


def binary_digest(path):
    """A file's identity for the run's record: its path and the SHA-256 of
    its bytes."""
    return {"path": str(path), "sha256": hashlib.sha256(Path(path).read_bytes()).hexdigest()}


def binary(path):
    """A binary's identity for the run's record: its path, `--version` and
    the SHA-256 of its bytes (a version names a release, not a build)."""
    v = subprocess.run([str(path), "--version"], capture_output=True, text=True)
    return {**binary_digest(path), "version": v.stdout.strip()}

def refuse_binds(binds, hidden):
    """Refuse a mount that would show the sandbox what it hides (module
    docs, "The sandbox"): one whose source, as the host resolves it, is,
    holds or lies in a path of `hidden`, or holds the user's home."""
    home = Path.home().resolve()
    for b in map(lambda x: Path(x).resolve(), binds):
        if home.is_relative_to(b):
            raise RuntimeError(f"the sandbox can't bind {b}: it holds the home, {home}")
        for h in map(lambda x: Path(x).resolve(), hidden):
            if h.is_relative_to(b) or b.is_relative_to(h):
                raise RuntimeError(f"the sandbox can't bind {b}: it would show {h}")


def mount_plan(binds, hidden, ro=()):
    """Every mount of a sandbox (module docs, "The sandbox"), in order, as
    `(flag, source[, target])`: the system's directories and links,
    read-only; `ro`, read-only; `binds`, writable; each at its own path.
    The whole plan is checked (`refuse_binds`), the read-only mounts as the
    writable ones: read-only stops a write, not a read (review #14 round 8,
    R8-2). A link is made, not mounted: it shows what the plan's mounts
    show, and nothing else."""
    plan = [("--ro-bind", d) for d in SYSTEM_DIRS if os.path.isdir(d)]
    for d in SYSTEM_LINKS:
        if os.path.islink(d):
            plan.append(("--symlink", os.readlink(d), d))
        elif os.path.isdir(d):
            plan.append(("--ro-bind", d))
    plan += [("--ro-bind", str(r)) for r in ro] + [("--bind", str(b)) for b in binds]
    refuse_binds([m[1] for m in plan if m[0] != "--symlink"], hidden)
    return plan


def sandbox_argv(binds, cwd, hidden, ro=(), net=True):
    """bwrap's arguments for a sandbox of `mount_plan(binds, hidden, ro)`,
    in `cwd` (module docs, "The sandbox"); without `net`, a network
    namespace of its own, only loopback (the harness's own steps). The
    command goes after them, past a `--`."""
    argv = ["--unshare-pid", "--unshare-ipc", *([] if net else ["--unshare-net"]), "--die-with-parent", "--new-session",
            "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"]
    for m in mount_plan(binds, hidden, ro):
        argv += [m[0], *m[1:]] if m[0] == "--symlink" else [m[0], m[1], m[1]]
    return argv + ["--chdir", str(cwd)]


def python_mounts():
    """What a sandbox needs, read-only, to run this Python
    (`sys.executable`): nothing when it is the system's; else its
    installation and its environment's."""
    roots = [d for d in (*SYSTEM_DIRS, *SYSTEM_LINKS) if os.path.isdir(d)]
    if any(Path(sys.executable).absolute().is_relative_to(r) for r in roots):
        return []
    return sorted({str(Path(p).resolve()) for p in (sys.base_prefix, sys.prefix)})


def sandbox_works():
    """Whether bwrap is here and can make the daemon's sandbox and the
    harness's own (a network namespace of its own)."""
    tool = shutil.which("bwrap")
    if tool is None:
        return False
    sh = os.path.realpath(shutil.which("sh") or "/bin/sh")  # a binary's real path: inside, /bin may be a link
    with tempfile.TemporaryDirectory(prefix="b5-sb-") as tmp:
        try:
            return all(subprocess.run([tool, *sandbox_argv([tmp], tmp, [], ro=[sh], net=net), "--", sh, "-c", "true"], capture_output=True,
                                      timeout=30).returncode == 0 for net in (True, False))
        except (OSError, subprocess.TimeoutExpired):
            return False


def peer_pid(sock):
    """The pid of the process at the other end of a connected Unix socket,
    as this process's namespace sees it (`SO_PEERCRED`: the listener's,
    taken by the kernel when it listened)."""
    return struct.unpack("3i", sock.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("3i")))[0]


def connect(sock, host_pid, timeout=None):
    """A connection to the Unix socket at `sock` whose listener is the
    daemon started here, `host_pid` its pid out here: checked on this
    connection, the one the caller sends on, before anything is sent
    (module docs). The path is in the sandbox's runtime directory, so the
    agent could have put its own listener there, or a link to another's;
    then a RuntimeError, and nothing was sent (so too with no `host_pid`:
    no listener is None). With `timeout`, each wait on the connection is
    bounded."""
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    try:
        s.settimeout(timeout)
        s.connect(str(sock))
        peer = peer_pid(s)
    except BaseException:
        s.close()
        raise
    if peer != host_pid:
        s.close()
        raise RuntimeError(f"the socket at {sock} isn't the daemon's started here: its listener is pid {peer}, the daemon {host_pid}; "
                           "nothing was sent")
    return s


def hello(cwd, version, env, name):
    """A connection's first frame (SynapsCLI `session/wire.rs`, `Hello`): an attaching client's, with the tools' environment."""
    return {"type": "hello", "protocol_version": PROTOCOL, "cwd": str(cwd), "client_version": version, "env": env,
            "client": {"kind": "attach", "terminal": None, "instance": str(uuid.uuid4()), "name": name}}


def frame(f):
    return (json.dumps(f, ensure_ascii=False) + "\n").encode()


def running(pid, exe):
    """Whether process `pid` (out here) is still `exe`'s daemon."""
    try:
        return Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")[:2] == [exe.encode(), b"daemon"]
    except OSError:
        return False


# The harness's own steps in a sandbox (`Isolated.contain`) are this Python's, isolated (`-I`: no environment variable,
# user site or working directory on its path), so nothing the agent left in a workspace is imported by them.
WRITE = "import os, sys\np = sys.argv[1]\nwith open(p + '.b5-new', 'w') as f:\n    f.write(sys.stdin.read())\nos.replace(p + '.b5-new', p)\n"


def inner_pid(outer, exe):
    """The pid the sandbox's daemon names itself by, its namespace's, and
    its pid out here: the descendant of bwrap's `outer` running `exe`,
    read from /proc (its `NSpid`). None if there's none."""
    todo = [outer]
    while todo:
        p = todo.pop()
        try:
            kids = [int(k) for k in Path(f"/proc/{p}/task/{p}/children").read_text().split()]
        except (OSError, ValueError):
            kids = []
        for k in kids:
            try:
                argv = Path(f"/proc/{k}/cmdline").read_bytes().split(b"\0")
                status = Path(f"/proc/{k}/status").read_text()
            except OSError:
                continue
            if argv[:2] == [exe.encode(), b"daemon"]:
                ns = next((ln.split()[1:] for ln in status.splitlines() if ln.startswith("NSpid:")), None)
                return (int(ns[-1]), k) if ns else None
            todo.append(k)
    return None


class Isolated:
    """The daemon (module docs). `env` adds the provider's variables;
    `hide`, more paths the sandbox must not show (a broker run's machine
    token's file), beside the user's ~/.synaps-cli. The sandbox's mounts
    are checked as it is made, before anything is installed (`mount_plan`;
    review #14 round 8, R8-2), and again with the runtime directory when
    the daemon starts."""

    CONTROL_TIMEOUT = 60  # seconds for a control frame's each wait (the engine's own client gives a reload 60: `RELOAD_EXTENSION_TIMEOUT`)
    STOP_WAITS = (20, 10, 10)  # seconds the daemon's sandbox is given to end: after its stop, after SIGTERM, after SIGKILL
    MAX_FRAME = 1 << 20

    def __init__(self, synaps, work, env=None, hide=()):
        self.synaps = str(Path(synaps).resolve())
        self.work = Path(work)
        self.home = self.work / "home"
        self.base = self.home / ".synaps-cli"
        self.cwd = self.work / "cwd"
        self.runs = self.work / "runs"  # every run's workspace (harness.py), under it
        self.trusted = self.work / "trusted"  # the harness's own copy of `cards-eval`: in no sandbox (module docs)
        self.extra = dict(env or {})
        self.hide = (Path.home() / ".synaps-cli", *map(Path, hide))
        self.daemon, self.sock, self.sessions, self.pid, self.host_pid, self.run_dir = None, None, [], None, None, None
        self.record = {"synaps": self.synaps}
        mount_plan([self.home, self.cwd, self.runs], self.hide, ro=[self.synaps])

    def install(self, extension=True):
        """The home, its runtime directory and its config; with `extension`
        (every run's), the plugin and `cards-eval` too. Only in a work
        directory no sandbox has had (module docs, "The harness's own
        steps")."""
        used = [d.name for d in (self.home, self.cwd, self.runs, self.trusted) if os.path.lexists(d)]
        if used:
            raise RuntimeError(f"{self.work} has a sandbox's directories already ({', '.join(used)}): what ran in one is never "
                               "trusted again, its plugin built or its files read (review #14 round 8, R8-1); give the run a new --work")
        for d in (self.base, self.cwd, self.runs):
            d.mkdir(parents=True, exist_ok=True)
        self.run_dir = Path(tempfile.mkdtemp(prefix="b5-", dir="/tmp"))  # the socket path must stay short
        ident = binary(self.synaps)
        self.record["synaps_version"], self.record["synaps_sha256"] = ident["version"], ident["sha256"]
        self.version = self.record["synaps_version"].split()[-1] if self.record["synaps_version"] else "?"
        if extension:
            self._plugin()
        self.config = self.base / "config"
        self.config_was = self.config.read_text() if self.config.exists() else ""
        self.config_base = single_agent(self.config_was)  # every arm's (module docs, "Single-agent")
        self.config.write_text(self.config_base)
        self.record["disabled_tools"] = list(DELEGATION_TOOLS)
        return self

    def _plugin(self):
        plugin = self.base / "plugins" / "cards"
        head = subprocess.run(["git", "-C", str(ROOT), "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()
        if not plugin.exists():
            subprocess.run(["git", "clone", "-q", str(ROOT), str(plugin)], check=True)
        subprocess.run(["git", "-C", str(plugin), "checkout", "-q", head], check=True)
        self.record["head"] = head
        self.record["head_dirty"] = bool(subprocess.run(["git", "-C", str(ROOT), "status", "--porcelain"], capture_output=True,
                                                        text=True, check=True).stdout.strip())
        setup = subprocess.run(["bash", "scripts/setup.sh"], cwd=plugin, capture_output=True, text=True)
        if setup.returncode != 0:
            raise RuntimeError(f"scripts/setup.sh failed: {(setup.stdout + setup.stderr)[-1500:]}")
        build = subprocess.run(["cargo", "build", "--release", "--locked", "-q", "--target-dir", "target", "-p", "cards-eval"], cwd=plugin,
                               capture_output=True, text=True)
        if build.returncode != 0:
            raise RuntimeError(f"building cards-eval failed: {build.stderr[-1500:]}")
        # The clone is the sandbox's, so the harness runs a copy of its own, made before the daemon starts (module docs).
        self.trusted.mkdir(mode=0o700)
        helper = self.trusted / "cards-eval"
        shutil.copyfile(plugin / "target" / "release" / "cards-eval", helper)
        helper.chmod(0o500)
        self.cards_eval = str(helper)
        self.record["cards_eval"] = binary_digest(helper)

    def own_env(self):
        """The daemon's own variables (module docs), without the provider's."""
        return {"HOME": str(self.home), "PATH": os.environ["PATH"], "USER": os.environ.get("USER", "b5"), "LANG": "C.UTF-8",
                "TERM": "dumb", "SYNAPS_BASE_DIR": str(self.base), "SYNAPS_RUNTIME_DIR": str(self.run_dir),
                "SYNAPS_DAEMON_AUTOSPAWN": "0", "RUST_LOG": "warn",
                # The agent's Python writes no bytecode: a stale .pyc (trusted by
                # its source's whole-second mtime and size) would make a fast
                # same-length edit invisible to the next test run, by chance.
                "PYTHONDONTWRITEBYTECODE": "1"}

    def env(self):
        return {**self.own_env(), **self.extra}

    def tool_env(self):
        """What every session's tools spawn with (module docs, "The tools'
        environment"): `TOOL_ENV` of the daemon's own variables, as the
        hello's `[name, value]` pairs."""
        own = self.own_env()
        return [[k, own[k]] for k in TOOL_ENV if k in own]

    def binds(self):
        """The sandbox's writable directories: the run's home, cwd, workspaces and runtime directory."""
        return [self.home, self.cwd, self.runs, self.run_dir]

    def sandbox_argv(self):
        """The daemon's sandbox (module docs): its own home, cwd, workspaces
        and runtime directory, writable; nothing of `hide`."""
        return sandbox_argv(self.binds(), self.cwd, self.hide, ro=[self.synaps])

    def contain(self, argv, cwd, writable, readable=(), env=None, input=None, timeout=120, net=False):
        """`argv` run in a sandbox of its own (module docs, "The harness's
        own steps"): the daemon's mounts, checked as its are, but writable
        only `writable`, each one of the daemon's own directories (never a
        path in one: a link the agent made there could lead anywhere), with
        `readable` read-only, a PID namespace of its own (everything in it
        ends with `argv`) and, without `net`, no network. Its
        subprocess.CompletedProcess, text; a timeout raises."""
        own = [Path(b) for b in self.binds() if b is not None]
        if not writable or any(Path(w) not in own for w in writable):
            raise ValueError(f"a contained step writes only the sandbox's own directories, not {[str(w) for w in writable]}")
        sb = sandbox_argv(list(writable), cwd, self.hide, ro=[*readable, *python_mounts()], net=net)
        tool = shutil.which("bwrap")
        if tool is None:
            raise RuntimeError("the harness's steps on the sandbox's files run in a sandbox (daemon.py's \"The harness's own steps\"), "
                               "and there's no bwrap here")
        return subprocess.run([tool, *sb, "--", *map(str, argv)], cwd="/", env={"PATH": "/usr/bin:/bin"} if env is None else env,
                              input=input, capture_output=True, text=True, timeout=timeout)

    def control(self, f, timeout=None):
        """One control frame, `f`, to the daemon started here, and its one
        answer (module docs, "the control"), as the engine's own client
        sends one (SynapsCLI `0a71ea0d`, `socket_transport.rs`:
        `Connected::connect` 204-238, then the frame and one reply, 247-252,
        310-316, 390-401): on a connection of its own, its listener checked
        on it first (`connect`), `hello`, a `welcome` naming the daemon's
        pid, then `f`. A RuntimeError if the listener isn't the daemon, it
        doesn't welcome as it, or an answer doesn't come in `timeout`
        (`CONTROL_TIMEOUT`) or isn't a frame."""
        timeout = self.CONTROL_TIMEOUT if timeout is None else timeout
        if self.sock is None:
            raise RuntimeError("the daemon made no socket: nothing was sent")
        s = connect(self.sock, self.host_pid, timeout)
        try:
            r = s.makefile("rb")

            def answer(what):
                try:
                    line = r.readline(self.MAX_FRAME)
                except (TimeoutError, socket.timeout):
                    raise RuntimeError(f"the daemon didn't answer {what} in {timeout}s") from None
                if not line.endswith(b"\n"):
                    raise RuntimeError(f"the daemon's answer to {what} {'was cut short' if line else 'never came: it hung up'}")
                try:
                    v = json.loads(line)
                except (ValueError, RecursionError):
                    v = None
                if not isinstance(v, dict):
                    raise RuntimeError(f"the daemon's answer to {what} isn't a frame")
                return v

            s.sendall(frame(hello(self.cwd, self.version, self.tool_env(), "b5-control")))
            w = answer("hello")
            if w.get("type") != "welcome" or w.get("pid") != self.pid:
                raise RuntimeError(f"not the daemon started here (pid {self.pid}): {json.dumps(w)[:400]}")
            s.sendall(frame(f))
            out = answer(f.get("type"))
            with contextlib.suppress(OSError):  # a stopped daemon has hung up already
                s.sendall(frame({"type": "bye"}))
            return out
        finally:
            s.close()

    def write_config(self, text):
        """The home's config, as `text`, written from inside a sandbox
        (`contain`): the file there may be anything the agent left, a link
        too, and is replaced, never followed out."""
        r = self.contain([sys.executable, "-I", "-c", WRITE, str(self.config)], self.home, [self.home], input=text, timeout=60)
        if r.returncode != 0:
            raise RuntimeError(f"the sandbox's config can't be written: {r.stderr[-400:]}")

    def start(self):
        """The daemon, in its sandbox (module docs), or not at all."""
        tool = shutil.which("bwrap")
        if tool is None:
            raise RuntimeError("the daemon runs in a sandbox (daemon.py's \"The sandbox\"), and there's no bwrap here")
        argv = self.sandbox_argv()
        self.dlog = open(self.work / "daemon.log", "w")
        self.daemon = subprocess.Popen([tool, *argv, "--", self.synaps, "daemon", "--foreground", "--idle-exit", "900"], env=self.env(),
                                       cwd=self.cwd, stdin=subprocess.DEVNULL, stdout=self.dlog, stderr=subprocess.STDOUT)
        for _ in range(300):
            if any(self.run_dir.glob("*.sock")) or self.daemon.poll() is not None:
                break
            time.sleep(0.1)
        sock = self.run_dir / "daemon.sock"
        if not (sock.exists() and self.daemon.poll() is None):
            self.dlog.flush()
            raise RuntimeError(f"the daemon made no socket in its own runtime dir: {sorted(map(str, self.run_dir.glob('*')))}; "
                               f"its log: {(self.work / 'daemon.log').read_text()[-600:]!r}")
        found = inner_pid(self.daemon.pid, self.synaps)
        if found is None:
            raise RuntimeError("the sandbox's daemon can't be found under bwrap")
        self.pid, self.host_pid = found
        self.sock = sock
        v = subprocess.run([tool, "--version"], capture_output=True, text=True)
        self.record.update({"daemon_pid": self.pid, "daemon_host_pid": self.host_pid,
                            "sandbox": {"tool": v.stdout.strip() or "bwrap", "binds": [str(b) for b in (self.home, self.cwd, self.runs, self.run_dir)],
                                        "namespaces": ["pid", "ipc", "mount"], "hidden": [str(h) for h in self.hide]}})
        return self

    def blocks(self, on):
        """Turn blocks on or off (§1.1): the config, then the extension's
        reload (the control's `reload_extension`; `daemon.rs`
        `reload_extension` 198-210 sends it). The extension's tools as the
        daemon's answer, `extension_reloaded`, reports them; any other
        answer refuses."""
        self.write_config(self.config_base + ("\nextension.cards.blocks = true\n" if on else ""))
        out = self.control({"type": "reload_extension", "extension": "cards"})
        report = out.get("report") if isinstance(out.get("report"), dict) else {}
        tools = report.get("tools")
        want = ["cards:block", "cards:ui"] if on else ["cards:ui"]
        if out.get("type") != "extension_reloaded" or not (isinstance(tools, list) and all(isinstance(x, str) for x in tools)
                                                          and sorted(tools) == want):
            raise RuntimeError(f"reload-extension, blocks {'on' if on else 'off'}: {json.dumps(out)[:800]}")
        return sorted(tools)

    def session(self, cwd, model, name):
        if self.daemon.poll() is not None:
            raise RuntimeError("the daemon started here has exited")
        s = Session(self.sock, cwd, name, self.version, self.pid, model, self.tool_env(), host_pid=self.host_pid)
        self.sessions.append(s)
        return s

    def stop(self):
        """The teardown (module docs, "The teardown"), every step whatever
        another did, a daemon only partly started too. The record, with
        `daemon_stop` the stop's answer (`bye`) or why there was none,
        `daemon_ended` how its sandbox ended, and `teardown_failed` every
        step that failed, by name. It never raises for one."""
        failed = []
        for s in self.sessions:
            try:
                s.close()
            except Exception as e:
                failed.append(f"a session's close: {type(e).__name__}")
        stop = ended = None
        if self.daemon is not None and self.daemon.poll() is None:
            try:
                out = self.control({"type": "shutdown", "force": False})
                stop = "bye" if out.get("type") == "bye" else f"answered {json.dumps(out.get('type'))[:60]}, not bye"
            except Exception as e:  # a listener that isn't the daemon's, no answer, ...: recorded, then the sandbox is ended
                stop = f"{type(e).__name__}: {str(e)[:300]}"
            if stop != "bye":
                failed.append(f"the stop: {stop}")
            ended = self._end(self.STOP_WAITS[0] if stop == "bye" else 0)  # told nothing, it won't exit: SIGTERM next
            if ended != "exited":
                failed.append(f"the daemon's sandbox didn't end after its stop: {ended}")
        elif self.daemon is not None:
            ended = "before the stop"
        if self.host_pid is not None and running(self.host_pid, self.synaps):
            failed.append(f"the sandbox's daemon, pid {self.host_pid}, outlived its sandbox")
        dlog = getattr(self, "dlog", None)
        if dlog is not None:
            try:
                dlog.close()
            except Exception as e:
                failed.append(f"the daemon's log: {type(e).__name__}")
        left = False
        if self.run_dir is not None:  # nothing is left in the sandbox to race: rmtree never follows a link
            shutil.rmtree(self.run_dir, ignore_errors=True)
            left = os.path.lexists(self.run_dir)
            if left:
                failed.append(f"the runtime directory is left: {self.run_dir}")
        self.record.update({"daemon_stop": stop, "daemon_ended": ended, "daemon_exit": self.daemon.returncode if self.daemon is not None else None,
                            "runtime_dir_left": left, "teardown_failed": failed})
        return self.record

    def _end(self, grace):
        """The daemon's sandbox ended (`stop`): `grace` seconds to exit,
        then SIGTERM, then SIGKILL, each waited for (`STOP_WAITS`). How it
        ended: `exited`, `SIGTERM`, `SIGKILL`, or `alive` if it didn't."""
        for how, wait in (("exited", grace), ("SIGTERM", self.STOP_WAITS[1]), ("SIGKILL", self.STOP_WAITS[2])):
            try:
                if how == "SIGTERM":
                    self.daemon.terminate()
                elif how == "SIGKILL":
                    self.daemon.kill()
                self.daemon.wait(timeout=wait)
                return how
            except subprocess.TimeoutExpired:
                continue
            except OSError:  # gone already
                if self.daemon.poll() is not None:
                    return how
        return "alive"


class Session:
    """One owned scratch session of the eval's daemon, on its session wire.
    `events` is this session's `(t, ev)` pairs, in wire order; `prompts`
    every prompt the daemon raised, each denied. `on_usage`, when set, is
    called with each `session: usage` event once, as it is recorded,
    whatever read it (a turn's loop, a history query, a drain): the one
    place a paid response is charged (spend.py's guard)."""

    on_usage = None

    def __init__(self, sock, cwd, name, version, pid, model, env, host_pid=None):
        if not env:
            raise ValueError("a session's tools take an environment (Isolated.tool_env), never null: "
                             "with none they inherit the daemon's, its provider's credential too")
        # Nothing is sent unless the listener is the daemon started here, checked on this connection (module docs).
        self.sock = connect(sock, host_pid)
        self.q = lines_of(self.sock.makefile("r", encoding="utf-8"))
        self.frames, self.events, self.prompts, self.qid, self.t0 = [], [], [], 0, time.monotonic()
        self.send(hello(cwd, version, env, name))
        self.welcome = self.next(30)
        if self.welcome.get("type") != "welcome" or self.welcome.get("pid") != pid:
            self.close()
            raise RuntimeError(f"not the daemon started here (pid {pid}): {json.dumps(self.welcome)[:400]}")
        if "owned_sessions" not in self.welcome.get("features", []):
            self.close()
            raise RuntimeError(f"the daemon has no owned sessions: {self.welcome.get('features')}")
        self.send({"type": "attach", "attach": "create", "mode": "mirror", "owned": {},
                   "config": {"cwd": str(cwd), "model_override": model}})
        f = self.until(lambda f: f.get("type") in ("attached", "error", "refused", "bye"), 120)
        if f.get("type") != "attached":
            raise RuntimeError(f"create: {json.dumps(f)[:600]}")
        self.meta = f["meta"]
        self.id = self.meta["id"]

    def send(self, f):
        self.sock.sendall(frame(f))

    def cmd(self, cmd):
        self.send({"type": "cmd", "session_id": self.id, "cmd": cmd})

    def submit(self, text):
        self.cmd({"cmd": "submit", "text": text, "attachments": []})

    def steer(self, text):
        self.cmd({"cmd": "steer", "text": text})

    def cancel(self):
        self.cmd({"cmd": "cancel"})

    def next(self, timeout):
        """The next frame, recorded; this session's events kept as `(t, ev)`.
        None on a timeout."""
        try:
            line = self.q.get(timeout=timeout)
        except queue.Empty:
            return None
        if line is None:
            raise RuntimeError("the daemon's stream closed")
        try:
            f = json.loads(line)
        except json.JSONDecodeError:
            return {}
        self.frames.append(f)
        if f.get("type") == "event" and f.get("session_id") == getattr(self, "id", None):
            ev = f.get("event") or {}
            self.events.append((round(time.monotonic() - self.t0, 3), ev))
            if self.on_usage is not None and ev.get("ev") == "stream" and (ev.get("event") or {}).get("session") == "usage":
                self.on_usage(ev["event"])
            if ev.get("ev") == "prompt":  # nothing here asks: record it, deny it
                self.prompts.append(ev)
                self.cmd({"cmd": "answer", "prompt_id": ev.get("request", {}).get("id"), "value": None})
        return f

    def until(self, pred, timeout):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            f = self.next(max(0.05, end - time.monotonic()))
            if f is not None and pred(f):
                return f
        raise RuntimeError(f"timed out after {timeout}s; last frames: {json.dumps(self.frames[-3:])[:1500]}")

    def messages(self):
        """The session's history as the daemon holds it (`SessionQuery::Messages`)."""
        self.qid += 1
        qid = self.qid
        self.cmd({"cmd": "query", "id": qid, "query": {"query": "messages"}})
        f = self.until(lambda f: f.get("type") == "event" and f.get("session_id") == self.id
                       and (f.get("event") or {}).get("ev") == "query_result" and f["event"].get("id") == qid, 60)
        return f["event"].get("value")

    def close(self):
        try:
            self.send({"type": "bye"})
        except OSError:
            pass
        self.sock.close()
