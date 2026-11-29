"""The eval's own daemon, isolated as scripts/smoke.py isolates its one
(its module docs; `main` 348-445, `Daemon` 264-345), and its sessions:

- everything runs in a throwaway Synaps home under the run's work
  directory: `HOME`, `SYNAPS_BASE_DIR`, and a short `SYNAPS_RUNTIME_DIR` of
  its own, so nothing of the user's is read or written and no running
  daemon is touched;
- the harness talks only to the socket it saw appear in its own runtime
  directory while the daemon it started is alive, and over it sends nothing
  past `hello` unless the daemon's `welcome` names that daemon's pid;
- every daemon client command carries that runtime directory and
  `SYNAPS_DAEMON_AUTOSPAWN=0`, so none can find or start another daemon;
- its sessions are owned: they end when the harness's connection does.

The plugin is installed as a user installs it: this checkout cloned into
`<home>/plugins/cards` at its HEAD, then `scripts/setup.sh`. The harness's
helper, `cards-eval`, is built in the same clone. Blocks go on and off as
§1.1 says: `extension.cards.blocks` in the home's config, then
`synaps daemon reload-extension cards`.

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
  `/tmp` of its own. A bind that would show one is refused
  (`refuse_binds`): one that is, holds or lies in `~/.synaps-cli` or a
  file `hide` names, or holds the home;
- `--die-with-parent`, and the namespace's end: once the daemon exits,
  bwrap does, and every process left in the sandbox is killed, so nothing
  the agent started outlives the daemon (nor the harness).
The network stays the machine's: the daemon reaches the harness's tap and
relay at the loopback addresses it is given, and nothing else needs one.
The daemon names itself by its namespace's pid, so the harness checks the
`welcome` against that (`inner_pid`). With no bwrap, or none that can make
a sandbox, the daemon isn't started.

**What a tool can still reach** (the accepted residual): the daemon's own,
as in any Synaps session. Its environment holds the provider's address and
the run's credential (the relay's token on the broker, which fetches an
access token of the pinned account while the relay lives; a key
otherwise), and the run's home holds the session's journals. Nothing
long-lived of the user's is in the sandbox.
"""

import hashlib
import json
import os
import queue
import shutil
import socket
import subprocess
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
    """Refuse a bind that would show the sandbox what it hides (module
    docs, "The sandbox"): one that is, holds or lies in a path of `hidden`,
    or holds the user's home."""
    home = Path.home().resolve()
    for b in map(lambda x: Path(x).resolve(), binds):
        if home.is_relative_to(b):
            raise RuntimeError(f"the sandbox can't bind {b}: it holds the home, {home}")
        for h in map(lambda x: Path(x).resolve(), hidden):
            if h.is_relative_to(b) or b.is_relative_to(h):
                raise RuntimeError(f"the sandbox can't bind {b}: it would show {h}")


def sandbox_argv(synaps, binds, cwd, hidden):
    """bwrap's arguments for the daemon `synaps`, writable `binds`, in
    `cwd` (module docs, "The sandbox"). The command goes after them, past
    a `--`."""
    refuse_binds(binds, hidden)
    argv = ["--unshare-pid", "--unshare-ipc", "--die-with-parent", "--new-session", "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"]
    for d in SYSTEM_DIRS:
        if os.path.isdir(d):
            argv += ["--ro-bind", d, d]
    for d in SYSTEM_LINKS:
        if os.path.islink(d):
            argv += ["--symlink", os.readlink(d), d]
        elif os.path.isdir(d):
            argv += ["--ro-bind", d, d]
    argv += ["--ro-bind", str(synaps), str(synaps)]
    for b in binds:
        argv += ["--bind", str(b), str(b)]
    return argv + ["--chdir", str(cwd)]


def sandbox_works():
    """Whether bwrap is here and can make the daemon's sandbox."""
    tool = shutil.which("bwrap")
    if tool is None:
        return False
    sh = os.path.realpath(shutil.which("sh") or "/bin/sh")  # a binary's real path: inside, /bin may be a link
    with tempfile.TemporaryDirectory(prefix="b5-sb-") as tmp:
        argv = sandbox_argv(sh, [tmp], tmp, [])
        try:
            return subprocess.run([tool, *argv, "--", sh, "-c", "true"], capture_output=True, timeout=30).returncode == 0
        except (OSError, subprocess.TimeoutExpired):
            return False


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
    token's file), beside the user's ~/.synaps-cli."""

    def __init__(self, synaps, work, env=None, hide=()):
        self.synaps = str(Path(synaps).resolve())
        self.work = Path(work)
        self.home = self.work / "home"
        self.base = self.home / ".synaps-cli"
        self.cwd = self.work / "cwd"
        self.runs = self.work / "runs"  # every run's workspace (harness.py), under it
        self.extra = dict(env or {})
        self.hide = (Path.home() / ".synaps-cli", *map(Path, hide))
        self.daemon, self.sock, self.sessions, self.pid, self.host_pid = None, None, [], None, None
        self.record = {"synaps": self.synaps}

    def install(self, extension=True):
        """The home, its runtime directory and its config; with `extension`
        (every run's), the plugin and `cards-eval` too."""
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
        self.cards_eval = str(plugin / "target" / "release" / "cards-eval")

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

    def sandbox_argv(self):
        """The daemon's sandbox (module docs): its own home, cwd, workspaces
        and runtime directory, writable; nothing of `hide`."""
        return sandbox_argv(self.synaps, [self.home, self.cwd, self.runs, self.run_dir], self.cwd, self.hide)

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
        """Turn blocks on or off (§1.1): the config, then the reload. The
        extension's tools as the reload reports them."""
        self.config.write_text(self.config_base + ("\nextension.cards.blocks = true\n" if on else ""))
        r = subprocess.run([self.synaps, "daemon", "reload-extension", "cards", "--json"], env=self.env(), cwd=self.cwd,
                           capture_output=True, text=True, timeout=120)
        try:
            out = json.loads(r.stdout)
        except json.JSONDecodeError:
            raise RuntimeError(f"reload-extension: {r.stdout[-400:]} {r.stderr[-400:]}") from None
        tools = sorted((out.get("report") or {}).get("tools") or [])
        want = ["cards:block", "cards:ui"] if on else ["cards:ui"]
        if r.returncode != 0 or out.get("ok") is not True or tools != want:
            raise RuntimeError(f"reload-extension, blocks {'on' if on else 'off'}: {json.dumps(out)[:800]}")
        return tools

    def session(self, cwd, model, name):
        if self.daemon.poll() is not None:
            raise RuntimeError("the daemon started here has exited")
        s = Session(self.sock, cwd, name, self.version, self.pid, model, self.tool_env())
        self.sessions.append(s)
        return s

    def stop(self):
        for s in self.sessions:
            s.close()
        stop = None
        if self.daemon and self.daemon.poll() is None:
            stop = subprocess.run([self.synaps, "daemon", "stop"], env=self.env(), cwd=self.cwd, capture_output=True, text=True, timeout=60).returncode
        if self.daemon:
            try:
                self.daemon.wait(timeout=20)
            except subprocess.TimeoutExpired:
                self.daemon.terminate()
                self.daemon.wait(timeout=10)
            self.dlog.close()
        self.config.write_text(self.config_was)
        shutil.rmtree(self.run_dir, ignore_errors=True)
        self.record.update({"daemon_stop": stop, "daemon_exit": self.daemon.returncode if self.daemon else None,
                            "runtime_dir_left": self.run_dir.exists()})
        return self.record


class Session:
    """One owned scratch session of the eval's daemon, on its session wire.
    `events` is this session's `(t, ev)` pairs, in wire order; `prompts`
    every prompt the daemon raised, each denied. `on_usage`, when set, is
    called with each `session: usage` event once, as it is recorded,
    whatever read it (a turn's loop, a history query, a drain): the one
    place a paid response is charged (spend.py's guard)."""

    on_usage = None

    def __init__(self, sock, cwd, name, version, pid, model, env):
        if not env:
            raise ValueError("a session's tools take an environment (Isolated.tool_env), never null: "
                             "with none they inherit the daemon's, its provider's credential too")
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.connect(str(sock))
        self.q = lines_of(self.sock.makefile("r", encoding="utf-8"))
        self.frames, self.events, self.prompts, self.qid, self.t0 = [], [], [], 0, time.monotonic()
        self.send({"type": "hello", "protocol_version": PROTOCOL, "cwd": str(cwd), "client_version": version, "env": env,
                   "client": {"kind": "attach", "terminal": None, "instance": str(uuid.uuid4()), "name": name}})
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

    def send(self, frame):
        self.sock.sendall((json.dumps(frame, ensure_ascii=False) + "\n").encode())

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
