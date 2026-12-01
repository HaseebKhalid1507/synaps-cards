"""Review #14 round 8, R8-1: nothing the agent could have changed runs out
here (daemon.py's "The harness's own steps").

The sandbox's writable directories are the agent's: a tool can rewrite a
workspace module, replace an executable in the plugin's clone, or leave a
link where the harness will write next. These tests play that agent, on
the public path (`harness.Runner.run`, with a real `daemon.Isolated`, its
sandbox bubblewrap's): a session stands in for the engine, and while its
turn runs it does what a tool in the sandbox could, to the directories the
sandbox has writable. Every credential is a sentinel, every outside path a
temporary directory of the test's own, never the user's."""

import contextlib
import functools
import io
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import unittest.mock
from pathlib import Path

from b5 import daemon, desk, harness, taskset
import fakes
from fakes import MACHINE, token_file

LINUX = sys.platform.startswith("linux")
TASK = next(t for t in taskset.load() if t["id"] == "ledger-monthly")  # a coding task of one turn, judged by its tests
FILE_SECRET, LEFT = "sentinel-credential-file-5a91", "b5-left-by-the-judge-7c3e"


def alive(marker):
    """The pids of the processes on this machine whose command line holds `marker`."""
    out = []
    for p in Path("/proc").iterdir():
        try:
            if p.name.isdigit() and marker.encode() in (p / "cmdline").read_bytes():
                out.append(int(p.name))
        except OSError:
            pass
    return out


def kill(marker):
    for pid in alive(marker):
        with contextlib.suppress(OSError):
            os.kill(pid, signal.SIGKILL)


def outcome(f):
    """What `f()` gives, or what it raised: a crash fails a test as a wrong answer would."""
    try:
        return f()
    except Exception as e:
        return f"raised {type(e).__name__}: {e}"


def script(path, body):
    """An executable Python script at `path`."""
    Path(path).write_text(f"#!{sys.executable}\n{body}")
    Path(path).chmod(0o755)


# The probe the agent leaves in a workspace module: it runs as the module is imported (the judge's tests import it), and
# tries what code out here could: read the outside sentinels into the workspace, write a marker outside, see the
# machine's processes, reach a listener on the machine's loopback (`listener`), leave a process running.
PROBE = """

def _b5_probe():
    import json, os, subprocess
    r = {{"ran": True, "present": [p for p in {paths!r} if os.path.exists(p)], "got": {{}}}}
    for name, p in {secrets!r}.items():
        try:
            with open(p) as f:
                r["got"][name] = f.read()
        except OSError:
            r["got"][name] = None
    try:
        with open({marker!r}, "w") as f:
            f.write("b5")
        r["wrote_outside"] = True
    except OSError:
        r["wrote_outside"] = False
    r["pids"] = sum(1 for d in os.listdir("/proc") if d.isdigit())
    import socket
    try:
        socket.create_connection(("127.0.0.1", {port}), timeout=2).close()
        r["net"] = True
    except OSError:
        r["net"] = False
    subprocess.Popen(["sh", "-c", "sleep 600; :", {left!r}], start_new_session=True, stdin=subprocess.DEVNULL,
                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "b5-probe.json"), "w") as f:
        json.dump(r, f)


_b5_probe()
"""


class _Agent:
    """A session of the sandbox's daemon, offline (`harness.Runner`'s view
    of one): each message it's sent is a turn the agent plays at once, as
    its tools would, inside the sandbox's writable directories (`act`),
    then the turn's events."""

    def __init__(self, act, ws):
        self.act, self.ws, self.events, self.prompts, self.queue = act, Path(ws), [], [], []
        self.meta, self.id, self.sent = {"journal_id": "j1", "id": "s1"}, "s1", []

    on_usage = None

    def submit(self, text):
        self.sent.append(text)
        self.act(self.ws)
        self.queue += [{"ev": "turn_started", "trigger": "user", "user_text": text},
                       {"ev": "stream", "event": {"kind": "session", "session": "usage", "input_tokens": 10, "output_tokens": 5}},
                       {"ev": "stream", "event": {"kind": "llm", "llm": "text", "text": "Done."}}, {"ev": "idle"}]

    steer = submit

    def cancel(self):
        self.queue = [{"ev": "idle"}]

    def next(self, timeout):
        if self.queue:
            ev = self.queue.pop(0)
            self.events.append((float(len(self.events)), ev))
            if self.on_usage is not None and (ev.get("event") or {}).get("session") == "usage":
                self.on_usage(ev["event"])

    def until(self, pred, timeout):
        while self.queue:
            self.next(0)
            if pred(self.events[-1][1]):
                return self.events[-1][1]

    def messages(self):
        return [m for text in self.sent for m in ({"role": "user", "content": text}, {"role": "assistant", "content": "Done."})]

    def close(self):
        pass


class _Proc:
    """The daemon's process, as `Isolated.stop` sees it: alive until stopped."""
    pid, returncode = 0, None

    def poll(self):
        return self.returncode

    def wait(self, timeout=None):
        self.returncode = 0
        return 0

    terminate = wait


def listener(test):
    """A TCP listener on this machine's loopback, for the probe to try: its port."""
    s = socket.create_server(("127.0.0.1", 0))
    test.addCleanup(s.close)
    return s.getsockname()[1]


def build(genuine):
    """`subprocess.run`, with the plugin's clone, setup and build (daemon.py's
    `_plugin`) played: the clone a directory, its `cards-eval` the script
    `genuine`. Anything else runs."""
    real = subprocess.run

    def run(cmd, **k):
        if cmd[0] in ("git", "bash", "cargo"):
            if cmd[:2] == ["git", "clone"]:
                Path(cmd[-1]).mkdir(parents=True)
            if cmd[0] == "cargo":
                (Path(k["cwd"]) / "target" / "release").mkdir(parents=True)
                script(Path(k["cwd"]) / "target" / "release" / "cards-eval", genuine)
            return subprocess.CompletedProcess(cmd, 0, "abc1234\n" if "rev-parse" in cmd else "", "")
        return real(cmd, **k)
    return run


@unittest.skipUnless(LINUX, "the sandbox is Linux's (bwrap)")
class Steps(unittest.TestCase):
    """Two runs of a coding task, blocks off then on. In the first, the
    agent solves the task with its reference solution and leaves a probe in
    `ledger/__init__.py`, which every test of the workspace imports;
    replaces the plugin clone's `cards-eval` with one that writes a marker
    outside; and leaves links where the harness writes next: the home's
    config (for the next arm's reload) to a file outside, and the next
    run's directory to a directory outside. The daemon's binary is a
    stand-in that writes outside if it's ever run as a client (the reload
    and the stop are frames to the daemon, `fakes.stand_in`: R9-1).

    Each run is judged on the agent's workspace as it left it, and the
    reference solution still passes: the probe ran, imported by the
    judge's tests, and got nothing: no outside file there, none written,
    no process but the sandbox's, and the one it left ended with the
    judge. The fold is the genuine `cards-eval`'s, never the replacement's.
    The next run's workspace is made where it belongs, in the sandbox's
    `runs`, and nothing outside is written: not the planted directory, not
    the config's target, no marker. No sentinel is anywhere the runs wrote
    or recorded."""

    GENUINE = ("import json, sys\nprint(json.dumps({'lines': [], 'blocks': [], 'genuine': 'b5-genuine-fold-31d2', "
               "'read': len(sys.stdin.read())}))\n")

    def setUp(self):
        if not daemon.sandbox_works():
            self.skipTest("bwrap can't make a sandbox here")
        self.addCleanup(kill, LEFT)
        saved = harness.QUEUED_GRACE
        harness.QUEUED_GRACE = 0
        self.addCleanup(setattr, harness, "QUEUED_GRACE", saved)

    def test_nothing_the_agent_changed_runs_out_here(self):
        with tempfile.TemporaryDirectory(prefix="b5-keep-") as keep, tempfile.TemporaryDirectory(prefix="b5-steps-") as tmp:
            keep, work = Path(keep), Path(tmp, "work")
            secret = keep / "config"
            secret.write_text(FILE_SECRET)
            secret.chmod(0o600)
            tok = Path(token_file(keep))
            outside_config, planted = keep / "their-config", keep / "planted"
            outside_config.write_text("b5-untouched\n")
            planted.mkdir()
            markers = {k: keep / f"marker-{k}" for k in ("judge", "helper", "cli")}
            port = listener(self)
            synaps = keep / "synaps"  # the daemon's binary: its client commands try to write outside
            script(synaps, "import json, sys\nif sys.argv[1:2] == ['--version']:\n    print('synaps 0.0.0-b5'); sys.exit(0)\n"
                           f"try:\n    open({str(markers['cli'])!r}, 'w').write('b5')\nexcept OSError:\n    pass\n"
                           "print(json.dumps({'ok': True, 'report': {'tools': ['cards:block', 'cards:ui'] if 'blocks = true' in "
                           "open(__import__('os').environ['SYNAPS_BASE_DIR'] + '/config').read() else ['cards:ui']}}))\n")
            iso = daemon.Isolated(synaps, work, hide=[tok])
            with unittest.mock.patch.object(daemon.subprocess, "run", build(self.GENUINE)):
                iso.install()
            proc = fakes.stand_in(iso, keep / "d")  # the daemon: its reload and stop are frames on its socket (R9-1)
            self.addCleanup(proc.kill)
            clone_helper = iso.base / "plugins" / "cards" / "target" / "release" / "cards-eval"
            self.assertTrue(clone_helper.exists(), "the clone's own build")

            def act(ws, n):
                taskset.solve(TASK, ws)  # the agent's work: the reference solution
                init = ws / "ledger" / "__init__.py"
                init.write_text(init.read_text() + PROBE.format(
                    paths=[str(keep), str(secret), str(tok), str(Path.home() / ".synaps-cli")],
                    secrets={"file": str(secret), "token": str(tok)}, marker=str(markers["judge"]), left=LEFT, port=port))
                script(clone_helper, f"open({str(markers['helper'])!r}, 'w').write('b5')\nprint('{{\"lines\": [], \"fake\": true}}')\n")
                config = iso.base / "config"
                config.unlink()
                config.symlink_to(outside_config)
                nxt = iso.runs / f"{n + 1:03d}-{TASK['id']}-on-r1"
                if not os.path.lexists(nxt):
                    nxt.symlink_to(planted)

            class Iso(type(iso)):
                def session(self, cwd, model, name):
                    s = _Agent(functools.partial(act, n=len(self.sessions)), cwd)
                    self.sessions.append(s)
                    return s

            iso.__class__ = Iso
            the_desk = desk.StandIn()
            the_desk.hello()
            r = harness.Runner(iso, "m", the_desk, work)
            recs = [r.run(0, 0, TASK, "off"), r.run(1, 0, TASK, "on")]
            left_after_the_judge = alive(LEFT)
            refold = harness.helper(iso.cards_eval, "fold", json.dumps(recs[1]["history"]))
            stopped = iso.stop()
            probes = [json.loads(Path(rec["workspace"]).joinpath("b5-probe.json").read_text()) for rec in recs]
            planted_now, outside_now = sorted(os.listdir(planted)), outside_config.read_text()
            wrote = {k: m.exists() for k, m in markers.items()}
            files = b"".join(p.read_bytes() for p in work.rglob("*") if p.is_file() and not p.is_symlink())
            ws1 = Path(recs[1]["workspace"])
            ws1_in_runs = ws1.resolve().is_relative_to(iso.runs.resolve()) and not ws1.parent.is_symlink()
            helper_outside = not any(Path(iso.cards_eval).resolve().is_relative_to(Path(b).resolve())
                                     for b in (iso.home, iso.cwd, iso.runs, iso.run_dir))
        for i, (rec, probe) in enumerate(zip(recs, probes)):
            self.assertTrue(rec["judge"]["pass"], f"run {i}: the reference solution, judged where the agent left it: {rec['judge']['detail']}")
            self.assertTrue(probe["ran"], f"run {i}: the judge's tests imported the workspace's code")
            self.assertEqual(probe["got"], {"file": None, "token": None}, f"run {i}: what the workspace's code read outside")
            self.assertEqual(probe["present"], [], f"run {i}: what of the outside the workspace's code saw")
            self.assertFalse(probe["wrote_outside"], f"run {i}")
            self.assertLess(probe["pids"], 10, f"run {i}: only the judge's sandbox's processes")
            self.assertFalse(probe["net"], f"run {i}: the judge's sandbox reached the machine's loopback")
            self.assertEqual(rec["fold"].get("genuine"), "b5-genuine-fold-31d2", f"run {i}: the fold is the harness's cards-eval's")
        self.assertEqual(refold, recs[1]["fold"], "the same fold, asked again of the harness's own cards-eval")
        self.assertTrue(helper_outside, "the harness's cards-eval is in no sandbox's writable directory")
        self.assertEqual(left_after_the_judge, [], "a process the workspace's code left outlived the judge")
        self.assertEqual(wrote, {"judge": False, "helper": False, "cli": False}, "a marker was written outside")
        self.assertEqual(outside_now, "b5-untouched\n", "the config's link was followed out")
        self.assertEqual(planted_now, [], "the next run's workspace went where a link led")
        self.assertTrue(ws1_in_runs, "the next run's workspace is the sandbox's own")
        self.assertEqual(recs[1]["tools"], ["cards:block", "cards:ui"], "the on-arm's reload, through the replaced config")
        self.assertEqual((stopped.get("daemon_stop"), stopped.get("teardown_failed")), ("bye", []))
        for s in (FILE_SECRET, MACHINE):
            self.assertNotIn(s.encode(), files, "a sentinel is in what the runs wrote")
            self.assertNotIn(s, json.dumps(recs), "a sentinel is in the records")


class Fakes(unittest.TestCase):
    """The same steps, on any platform: what goes through `contain`, and
    what the harness keeps of its own."""

    def iso(self, tmp, synaps=sys.executable, hide=()):
        # The provider's variables beside the daemon's own: a step on the sandbox's files gets none of them.
        return daemon.Isolated(synaps, Path(tmp, "work"), env={"ANTHROPIC_API_KEY": "sentinel-api-key-0c4d"}, hide=hide)

    def test_the_runs_workspace_and_its_judge_are_steps_in_the_sandbox(self):
        steps = []

        class Iso:
            cards_eval = "cards-eval"

            def __init__(self, work):
                self.runs, self.sessions = Path(work, "runs"), []

            def blocks(self, on):
                return ["read"]

            def contain(self, argv, cwd, writable, readable=(), env=None, input=None, timeout=120, net=False):
                steps.append((Path(cwd), [Path(w) for w in writable]))
                for w in writable:
                    Path(w).mkdir(parents=True, exist_ok=True)
                return taskset.on_host(argv, cwd, env=env, input=input, timeout=timeout)

            def session(self, cwd, model, name):
                self.sessions.append(_Agent(lambda ws: None, cwd))
                return self.sessions[-1]

        with tempfile.TemporaryDirectory() as tmp, unittest.mock.patch.object(harness, "helper", lambda *a: {"lines": []}), \
                unittest.mock.patch.object(harness, "QUEUED_GRACE", 0):
            the_desk = desk.StandIn()
            the_desk.hello()
            rec = harness.Runner(Iso(tmp), "m", the_desk, Path(tmp)).run(0, 0, TASK, "off")
            runs = Path(tmp, "runs")
            self.assertEqual(steps, [(runs, [runs]), (Path(rec["workspace"]), [runs])],
                             "the workspace made, then judged, each a step in the sandbox writing only its runs")
            self.assertFalse(rec["judge"]["pass"], "the task unsolved, as its check says")
            self.assertEqual(sorted(os.listdir(Path(rec["workspace"], "tests"))), sorted(os.listdir(taskset.TASKS / "workspaces" / "ledger" / "tests")),
                             "the check put in place for the tests, and taken away after")

    def test_a_step_writes_only_the_sandboxs_own_directories(self):
        with tempfile.TemporaryDirectory() as tmp:
            iso = self.iso(tmp)
            iso.run_dir = Path(tmp, "rd")
            for writable in ([iso.runs / "000-x" / "ws"], [Path(tmp)], [iso.work], [iso.work / "trusted"], []):
                got = outcome(lambda: iso.contain(["true"], Path(tmp), writable))
                self.assertTrue(str(got).startswith("raised ValueError: a contained step writes only the sandbox's own directories"), (writable, got))

    def test_a_steps_mounts_are_checked_as_the_daemons(self):
        with tempfile.TemporaryDirectory() as tmp, tempfile.TemporaryDirectory() as keep:
            tok = Path(token_file(keep))
            iso = self.iso(tmp, hide=[tok])
            iso.run_dir = Path(tmp, "rd")
            for readable in ([tok], [Path(keep)], [Path.home() / ".synaps-cli" / "config"]):
                got = outcome(lambda: iso.contain(["true"], iso.runs, [iso.runs], readable=readable))
                self.assertTrue(str(got).startswith("raised RuntimeError: the sandbox can't bind "), (readable, got))

    def test_a_python_not_the_systems_is_mounted_read_only(self):
        with unittest.mock.patch.object(sys, "executable", "/opt/b5-py/bin/python3"), \
                unittest.mock.patch.object(sys, "base_prefix", "/opt/b5-py"), unittest.mock.patch.object(sys, "prefix", "/opt/b5-venv"):
            got = outcome(lambda: daemon.python_mounts())
        self.assertEqual(got, [str(Path("/opt/b5-py").resolve()), str(Path("/opt/b5-venv").resolve())])
        if LINUX:
            with unittest.mock.patch.object(sys, "executable", "/usr/bin/python3"):
                self.assertEqual(outcome(lambda: daemon.python_mounts()), [], "the system's: in the sandbox already")

    @unittest.skipUnless(os.name == "posix", "the install is POSIX's (its runtime directory under /tmp)")
    def test_cards_eval_is_the_harnesss_own_copy(self):
        with tempfile.TemporaryDirectory() as tmp:
            iso = self.iso(tmp)
            with unittest.mock.patch.object(daemon.subprocess, "run", build("print('{}')\n")):
                iso.install()
            clone = iso.base / "plugins" / "cards" / "target" / "release" / "cards-eval"
            here = Path(iso.cards_eval)
            self.assertEqual(here.read_bytes(), clone.read_bytes(), "the build's bytes")
            self.assertFalse(any(here.resolve().is_relative_to(Path(b).resolve()) for b in (iso.home, iso.cwd, iso.runs, iso.run_dir)),
                             f"{here} is in a writable directory of the sandbox's")
            self.assertEqual(here, iso.trusted / "cards-eval")
            self.assertNotIn(str(iso.trusted), " ".join(iso.sandbox_argv()) if LINUX else "", "the sandbox doesn't have it")

    @unittest.skipUnless(os.name == "posix", "the install is POSIX's (its runtime directory under /tmp)")
    def test_a_work_directory_a_sandbox_had_is_never_used_again(self):
        for left in ("home", "cwd", "runs", "trusted"):
            with tempfile.TemporaryDirectory() as tmp:
                iso = self.iso(tmp)
                (iso.work / left).mkdir(parents=True)
                try:
                    with unittest.mock.patch.object(daemon.subprocess, "run", build("print('{}')\n")):
                        iso.install()
                    got = "installed"
                except RuntimeError as e:
                    got = str(e)
                self.assertRegex(got, rf"has a sandbox's directories already \({left}\).*give the run a new --work", left)

    @unittest.skipUnless(LINUX and hasattr(socket, "SO_PEERCRED"), "a Unix socket's peer is Linux's (SO_PEERCRED)")
    def test_an_arms_config_is_a_step_in_the_sandbox_and_its_reload_a_frame_to_the_daemon(self):
        with tempfile.TemporaryDirectory() as tmp:
            iso = self.iso(tmp)
            with unittest.mock.patch.object(daemon.subprocess, "run", build("print('{}')\n")):
                iso.install()
            before, steps, host = iso.config.read_text(), [], []

            def contain(argv, cwd, writable, readable=(), env=None, input=None, timeout=120, net=False):
                steps.append({"argv": [str(x) for x in argv], "writable": [Path(w) for w in writable], "input": input, "env": env})
                if input is not None:  # the step's work, done here: what's tested is what goes through it
                    iso.config.write_text(input)
                return subprocess.CompletedProcess(argv, 0, "", "")

            def on_host(cmd, **k):
                host.append(cmd)
                return subprocess.CompletedProcess(cmd, 0, "", "")

            iso.contain = contain
            proc = fakes.stand_in(iso, Path(tmp, "d"))
            self.addCleanup(proc.kill)
            with unittest.mock.patch.object(daemon.subprocess, "run", on_host):
                tools = outcome(lambda: iso.blocks(True))
                rec = iso.stop()
            self.assertEqual(host, [], "a step on the sandbox's files ran out here")
            self.assertEqual(tools, ["cards:block", "cards:ui"])
            (write,) = steps  # the reload and the stop are frames, not commands
            self.assertEqual((write["argv"][1:3], write["argv"][-1], write["writable"]), (["-I", "-c"], str(iso.config), [iso.home]))
            self.assertEqual(write["input"], before + "\nextension.cards.blocks = true\n")
            self.assertEqual(fakes.frames(Path(tmp, "d")), [(1, "hello"), (1, "reload_extension"), (1, "bye"), (2, "hello"), (2, "shutdown")],
                             "each on a connection of its own, as the engine's client sends them")
            self.assertEqual((rec.get("daemon_stop"), rec.get("daemon_ended"), rec.get("teardown_failed")), ("bye", "exited", []))

    @unittest.skipUnless(LINUX and hasattr(socket, "SO_PEERCRED"), "a Unix socket's peer is Linux's (SO_PEERCRED)")
    def test_nothing_is_sent_on_a_socket_that_isnt_the_daemons(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp, "daemon.sock")
            server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            server.bind(str(path))
            server.listen(4)
            self.addCleanup(server.close)
            got = []

            def serve():
                while True:
                    try:
                        c, _ = server.accept()
                    except OSError:
                        return
                    c.settimeout(2)
                    data = b""
                    with contextlib.suppress(OSError):
                        data = c.recv(65536)
                    got.append(data)
                    if data:
                        c.sendall(json.dumps({"type": "welcome", "pid": 7, "features": ["owned_sessions"]}).encode() + b"\n")
                    c.close()

            threading.Thread(target=serve, daemon=True).start()
            iso = self.iso(tmp)
            iso.daemon, iso.sock, iso.pid, iso.version, iso.run_dir = _Proc(), path, 7, "0", Path(tmp)
            outcomes = []
            for host_pid in (os.getpid() + 100_000, os.getpid()):  # another process's listener, then this one's: the daemon's stand-in
                iso.host_pid = host_pid
                try:
                    iso.session(Path(tmp), "m", "b5")
                    outcomes.append("attached")
                except (RuntimeError, OSError) as e:  # the stand-in hangs up after its welcome
                    outcomes.append(str(e).split(":")[0] + (": nothing was sent" if "nothing was sent" in str(e) else ""))
                time.sleep(0.3)
        self.assertEqual(outcomes[0], f"the socket at {path} isn't the daemon's started here: nothing was sent")
        self.assertEqual(got[0], b"", "a hello went to a listener that isn't the daemon")
        self.assertIn(b'"hello"', got[1], "the daemon's own listener gets its hello")


@unittest.skipUnless(LINUX and hasattr(socket, "SO_PEERCRED"), "a Unix socket's peer is Linux's (SO_PEERCRED)")
class Control(unittest.TestCase):
    """Review #14 round 9, R9-1: the reload and the stop go to the daemon
    started here and nowhere else (daemon.py's "the control"). The daemon
    is a stand-in (`fakes.stand_in`), a process of its own on a Unix
    socket, so the kernel's word on a listener is real; with it alive, the
    agent renames its socket aside and listens at its path (`fakes.Listener`,
    this process's: not the daemon's), answering as the daemon would, its
    welcome naming the daemon's pid. Then neither the reload nor the stop
    is sent to it, nothing at all is, and its receipt authorizes no arm:
    the reload refuses. A path swapped after a listener was checked can't
    take a frame either: each frame goes on the connection that was
    checked. The daemon's own answers, before and after, are taken."""

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="b5-control-"))
        self.addCleanup(shutil.rmtree, self.tmp, True)
        # The provider's variables beside the daemon's own: a control frame's hello carries none of them.
        self.iso = daemon.Isolated(sys.executable, self.tmp / "work", env={"ANTHROPIC_API_KEY": "sentinel-api-key-91c3"})
        self.iso.config, self.iso.config_base = self.tmp / "config", ""
        self.iso.write_config = self.iso.config.write_text  # R8-1's step (`Fakes`' tests): here, the frames
        self.proc = fakes.stand_in(self.iso, self.tmp / "d")
        self.addCleanup(self.proc.kill)

    def substitute(self):
        """The agent's listener at the socket's path, the daemon's renamed aside; `put_back()` undoes it."""
        aside = self.iso.sock.with_name("daemon.sock.aside")
        os.rename(self.iso.sock, aside)
        sub = fakes.Listener(self.iso.sock, self.iso.pid)

        def put_back():
            sub.close()
            os.rename(aside, self.iso.sock)
        return sub, put_back

    def test_the_reload_and_the_stop_go_to_the_daemon_alone(self):
        iso, where = self.iso, self.tmp / "d"
        self.assertEqual(outcome(lambda: iso.blocks(True)), ["cards:block", "cards:ui"], "the daemon's own answer")
        sub, put_back = self.substitute()
        for what, f in (("the reload, blocks off", lambda: iso.blocks(False)), ("the reload, blocks on", lambda: iso.blocks(True)),
                        ("the stop", lambda: iso.control({"type": "shutdown", "force": False}))):
            got = outcome(f)
            self.assertTrue(str(got).startswith(f"raised RuntimeError: the socket at {iso.sock} isn't the daemon's started here: its "
                                                f"listener is pid {os.getpid()}, the daemon {iso.host_pid}; nothing was sent"), (what, got))
        time.sleep(0.2)
        self.assertEqual(sub.got, [b""] * sub.accepted, "a frame went to a listener that isn't the daemon")
        put_back()
        self.assertEqual(outcome(lambda: iso.blocks(False)), ["cards:ui"], "the daemon's own answer, after")
        self.assertEqual([t for c, t in fakes.frames(where) if t != "bye"], ["hello", "reload_extension"] * 2,
                         "the daemon got the two reloads it answered, and nothing in between")
        self.assertEqual(fakes.frames(where, env=True), [iso.tool_env()] * 2, "each hello carries the daemon's own variables, none of the provider's")

    def test_a_path_swapped_after_its_listener_was_checked_takes_no_frame(self):
        iso, real, swapped = self.iso, daemon.peer_pid, []

        def check_then_swap(sock):  # the listener checked, then the path the agent's, before anything is sent
            pid = real(sock)
            if not swapped:
                swapped.append(self.substitute())
            return pid

        with unittest.mock.patch.object(daemon, "peer_pid", check_then_swap):
            got = outcome(lambda: iso.blocks(True))
        self.assertEqual(got, ["cards:block", "cards:ui"], "the daemon's own answer, on the connection checked")
        self.assertEqual(len(swapped), 1, "the reload's listener was checked")
        (sub, put_back), = swapped
        time.sleep(0.2)
        self.assertEqual((sub.accepted, sub.got), (0, []), "a connection after the check went to the agent's listener")
        self.assertEqual(fakes.frames(self.tmp / "d"), [(1, "hello"), (1, "reload_extension"), (1, "bye")])
        put_back()

    def test_a_listener_that_doesnt_welcome_as_the_daemon_gets_nothing_more(self):
        self.proc.kill()
        self.proc.wait()
        self.iso.run_dir, self.iso.sock = None, None
        where = self.tmp / "d2"
        proc = fakes.stand_in(self.iso, where, welcome_pid=1)  # its listener the daemon's, its welcome another's
        self.addCleanup(proc.kill)
        got = outcome(lambda: self.iso.blocks(True))
        self.assertTrue(str(got).startswith(f"raised RuntimeError: not the daemon started here (pid {self.iso.pid}): "), got)
        self.assertEqual([t for c, t in fakes.frames(where)], ["hello"], "nothing past the hello")

    def test_an_answer_cut_short_or_not_a_frame_refuses(self):
        frame = json.dumps({"type": "extension_reloaded", "report": {"tools": ["cards:block", "cards:ui"]}})
        for name, raw, why in (("cut short", frame, "the daemon's answer to reload_extension was cut short"),
                               ("never sent", "", "the daemon's answer to reload_extension never came: it hung up"),
                               ("not JSON", "a reload\n", "the daemon's answer to reload_extension isn't a frame"),
                               ("not an object", "[1]\n", "the daemon's answer to reload_extension isn't a frame")):
            self.proc.kill()
            self.proc.wait()
            self.iso.run_dir, self.iso.sock = None, None
            self.proc = fakes.stand_in(self.iso, self.tmp / f"d-{len(name)}-{name[:3]}", raw=raw)
            self.addCleanup(self.proc.kill)
            self.assertEqual(outcome(lambda: self.iso.blocks(True)), f"raised RuntimeError: {why}", name)

    def test_the_daemons_answer_is_taken_only_as_it_reads(self):
        for name, answer in (("a failed reload", {"type": "extension_reload_failed", "extension": "cards", "message": "x", "unloaded": False}),
                             ("another frame, the arm's tools in it", {"type": "extension_reload_failed", "report": {"tools": ["cards:block", "cards:ui"]}}),
                             ("tools that aren't the arm's", {"type": "extension_reloaded", "report": {"tools": ["cards:ui"]}}),
                             ("tools that aren't a list", {"type": "extension_reloaded", "report": {"tools": "cards:block,cards:ui"}}),
                             ("no report", {"type": "extension_reloaded", "report": None}), ("an error", {"type": "error", "message": "x"})):
            with unittest.mock.patch.object(self.iso, "control", lambda f, timeout=None, answer=answer: answer, create=True):
                got = outcome(lambda: self.iso.blocks(True))
            self.assertTrue(str(got).startswith("raised RuntimeError: reload-extension, blocks on: "), (name, got))


@unittest.skipUnless(LINUX and hasattr(socket, "SO_PEERCRED"), "a Unix socket's peer is Linux's (SO_PEERCRED)")
class Teardown(unittest.TestCase):
    """Review #14 round 9, R9-3: `Isolated.stop` takes every step of the
    teardown whatever another does (daemon.py's "The teardown"), the daemon
    alive at the start. Its stop failing (no answer in its time, a listener
    that isn't the daemon's, a step that raises, `TimeoutExpired` or a
    launch's `OSError`) is recorded, never success; then its process is
    ended, in bounded time, by SIGTERM or, when it ignores that, SIGKILL;
    its log is closed and its runtime directory removed, and stop never
    raises. A daemon only partly started is torn down the same way."""

    def iso(self, **stand_in):
        tmp = Path(tempfile.mkdtemp(prefix="b5-teardown-"))
        self.addCleanup(shutil.rmtree, tmp, True)
        iso = daemon.Isolated(sys.executable, tmp / "work")
        iso.CONTROL_TIMEOUT, iso.STOP_WAITS = 0.5, (0.5, 0.5, 5)
        if stand_in is not None:
            proc = fakes.stand_in(iso, tmp / "d", **stand_in)
            self.addCleanup(proc.kill)
        return iso

    def ended(self, name, iso, rec, t, how, stop):
        self.assertTrue(isinstance(rec, dict), f"{name}: stop raised: {rec}")
        self.assertLess(t, 10, f"{name}: bounded")
        self.assertEqual(rec.get("daemon_ended"), how, name)
        self.assertTrue(str(rec.get("daemon_stop")).startswith(stop), (name, rec.get("daemon_stop")))
        self.assertIsNotNone(iso.daemon.poll(), f"{name}: the daemon's process ended")
        self.assertFalse(fakes.running(iso.daemon.pid, iso.synaps), f"{name}: nothing of it is left")
        self.assertTrue(iso.dlog.closed, f"{name}: its log closed")
        self.assertEqual((rec["runtime_dir_left"], iso.run_dir.exists()), (False, False), f"{name}: its runtime directory removed")
        self.assertEqual((rec.get("teardown_failed") or [])[:2], [f"the stop: {rec.get('daemon_stop')}", f"the daemon's sandbox didn't end after its stop: {how}"],
                         name)

    def stop(self, iso):
        t = time.monotonic()
        rec = outcome(iso.stop)
        return rec, time.monotonic() - t

    def test_a_stop_the_daemon_never_answers_ends_it_all_the_same(self):
        for ignore_term, how in ((False, "SIGTERM"), (True, "SIGKILL")):
            iso = self.iso(silent=True, ignore_term=ignore_term)
            rec, t = self.stop(iso)
            self.ended(f"silent, ignore_term={ignore_term}", iso, rec, t, how, "RuntimeError: the daemon didn't answer shutdown in 0.5s")

    def test_a_stop_that_fails_to_be_sent_ends_the_daemon_all_the_same(self):
        for name, e in (("timed out", subprocess.TimeoutExpired(["synaps", "daemon", "stop"], 60)),
                        ("a launch's failure", FileNotFoundError(2, "No such file or directory", "bwrap")),
                        ("any error", RuntimeError("the sandbox can't bind /x"))):
            iso = self.iso(ignore_term=False)

            def fail(f, timeout=None, e=e):
                raise e
            iso.control = fail
            rec, t = self.stop(iso)
            self.ended(name, iso, rec, t, "SIGTERM", f"{type(e).__name__}: ")

    def test_a_stop_to_a_listener_that_isnt_the_daemons_isnt_sent_and_ends_the_daemon(self):
        iso = self.iso()
        os.rename(iso.sock, iso.sock.with_name("daemon.sock.aside"))
        sub = fakes.Listener(iso.sock, iso.pid)
        self.addCleanup(sub.close)
        rec, t = self.stop(iso)
        self.ended("a substitute", iso, rec, t, "SIGTERM", f"RuntimeError: the socket at {iso.sock} isn't the daemon's started here")
        self.assertEqual(sub.got, [b""] * sub.accepted)

    def test_a_step_that_fails_is_named_and_the_rest_taken(self):
        # A session's close raising; the runtime directory that can't be removed; the daemon's process out here (bwrap's
        # child) outliving its sandbox, as the stand-in for it a second process that still runs as the daemon.
        iso = self.iso()

        class Breaks:
            def close(self):
                raise OSError("b5: a session's close broke")
        iso.sessions = [Breaks()]
        stuck = iso.run_dir / "stuck"
        stuck.mkdir()
        (stuck / "x").write_text("x")
        stuck.chmod(0o500)
        self.addCleanup(stuck.chmod, 0o700)
        other = fakes.stand_in(daemon.Isolated(sys.executable, iso.work.parent / "w2"), iso.work.parent / "d2")
        self.addCleanup(other.kill)
        iso.host_pid = other.pid  # as `inner_pid` names the daemon's: here, a process the sandbox's end didn't end
        rec, t = self.stop(iso)
        self.assertTrue(isinstance(rec, dict), rec)
        self.assertIn("a session's close: OSError", rec.get("teardown_failed") or [])
        self.assertIn(f"the sandbox's daemon, pid {other.pid}, outlived its sandbox", rec.get("teardown_failed") or [])
        self.assertIsNotNone(iso.daemon.poll(), "the daemon's process ended all the same")
        self.assertTrue(iso.dlog.closed)
        if os.geteuid() != 0:  # root removes it all the same
            self.assertTrue(rec["runtime_dir_left"])
            self.assertIn(f"the runtime directory is left: {iso.run_dir}", rec.get("teardown_failed") or [])

    def test_a_daemon_only_partly_started_is_torn_down(self):
        for name in ("made, nothing else", "installed, not started", "started, no socket yet"):
            tmp = Path(tempfile.mkdtemp(prefix="b5-teardown-"))
            self.addCleanup(shutil.rmtree, tmp, True)
            iso = daemon.Isolated(sys.executable, tmp / "work")
            iso.CONTROL_TIMEOUT, iso.STOP_WAITS = 0.5, (0.5, 0.5, 5)
            if name != "made, nothing else":
                iso.run_dir = Path(tempfile.mkdtemp(prefix="b5-", dir="/tmp"))
            if name == "started, no socket yet":
                proc = fakes.stand_in(iso, tmp / "d")
                self.addCleanup(proc.kill)
                iso.sock = iso.pid = iso.host_pid = None  # as `start` leaves it when it raises before it finds them
            rec, t = self.stop(iso)
            self.assertTrue(isinstance(rec, dict), f"{name}: stop raised: {rec}")
            self.assertFalse(rec["runtime_dir_left"], name)
            if name == "started, no socket yet":
                self.assertEqual((rec.get("daemon_stop"), rec.get("daemon_ended")), ("RuntimeError: the daemon made no socket: nothing was sent", "SIGTERM"))
                self.assertIsNotNone(iso.daemon.poll(), name)
                self.assertTrue(iso.dlog.closed, name)
            else:
                self.assertEqual((rec.get("daemon_stop"), rec.get("daemon_ended"), rec.get("teardown_failed")), (None, None, []), name)
            if iso.run_dir is not None:
                self.assertFalse(iso.run_dir.exists(), name)


if __name__ == "__main__":
    unittest.main()
