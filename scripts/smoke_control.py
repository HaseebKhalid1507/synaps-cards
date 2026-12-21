#!/usr/bin/env python3
"""App control against a real Synaps daemon (docs/control.md §6, family 1; Shady's G1 on #26).

    python3 scripts/smoke_control.py --synaps PATH [--work DIR] [--keep]

PATH is an identified daemon binary: CI uses SynapsCLI's 0.13.0 release
(013d1c47, the build `fixtures/pages/daemon/` pins), checked against its
published SHA-256. Everything runs in a throwaway HOME under /tmp (the
daemon's default folders inside it, so its sockets are its own and the
relay serves, as it does only on the default folders), with
`SYNAPS_DAEMON_AUTOSPAWN=0`: no running daemon is read, reached or started.

The plugin is installed as a user has it, a clone of this checkout at
`<home>/.synaps-cli/plugins/cards`, with this checkout's release build
copied in (`target/release/{cards-ext,synaps-desk}`; CI builds it with
`scripts/setup.sh` first). A desk is played here, holding a table of the
ids it ran as a real desk's replay table does. Then:

1. Gate off (the manifest's default): `reload-extension cards` loads cards,
   and no control socket appears; the CLI says `unavailable`, exit 3.
2. Gate on (`extension.cards.control = true` in the home's config), reload:
   the relay binds once its parent proves itself this daemon; its welcome
   names the daemon this script started (its pid, and a generation and
   boot id the desk must echo); a desk.hello naming another generation is
   `wrong_daemon`.
3. The desk dials and shows w1 with a grant; `RID=$(synaps-desk
   request-id)` then `synaps-desk --request-id "$RID" pane split` (in sh,
   as the skill writes it) runs once on the desk, exit 0.
4. An actual extension reload: the old relay goes, a new one binds under a
   new relay boot; the desk redials it, keeping its table.
5. The same id again: the new relay never logged it, so it asks the desk
   (`desk.seen`), the desk says it holds it, the relay routes the resend
   there, and the desk answers from its table: exit 0 with the first
   result, and the desk's count of runs is still 1.
   Then `help pane.split` (§3.5 "Help", C1d): the desk is asked `commands
   --all`, the answer is its Spec with `off`, and the listing is cached in
   the home's `~/.cache/synaps-desk/commands.json` without `off`.
6. Gate off again, reload: the socket is gone; the CLI says `unavailable`,
   and `help pane split` and `commands` still exit 3, with the cached
   listing marked `cached`; `--help` lists it by noun.

Each check is printed; the exit is 0 only when all pass.
"""

import argparse
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FAILED = []


def check(ok, what, detail=""):
    print(("ok   " if ok else "FAIL ") + what + ("" if ok or not detail else f"\n     {detail}"), flush=True)
    if not ok:
        FAILED.append(what)
    return ok


def until(pred, secs, step=0.1):
    end = time.monotonic() + secs
    while time.monotonic() < end:
        v = pred()
        if v:
            return v
        time.sleep(step)
    return pred()


class Line:
    """One connection to the relay, a JSON line at a time."""

    def __init__(self, path):
        self.s = socket.socket(socket.AF_UNIX)
        self.s.settimeout(10)
        self.s.connect(str(path))
        self.buf = b""

    def send(self, v):
        self.s.sendall((json.dumps(v) + "\n").encode())

    def read(self):
        while b"\n" not in self.buf:
            chunk = self.s.recv(65536)
            if not chunk:
                raise EOFError("closed")
            self.buf += chunk
        line, self.buf = self.buf.split(b"\n", 1)
        return json.loads(line)

    def close(self):
        self.s.close()


def welcome(path):
    c = Line(path)
    c.send({"id": 0, "method": "hello", "params": {"role": "cli", "protocol": 1}})
    w = c.read()
    c.close()
    return w.get("result") or {}


class Desk(threading.Thread):
    """A desk played here: one window with Any, and the table of ids it ran,
    kept across its connections as a desk process keeps its own."""

    INSTANCE = "desktop-" + "5a0ce" * 6 + "01"
    GRANT = "g" + "7e57" * 4

    def __init__(self):
        super().__init__(daemon=True)
        self.table = {}
        self.runs = 0
        self.seen = []
        self.calls = []
        self.reads = []
        self.conn = None
        self.lock = threading.Lock()

    def dial(self, path, life):
        c = Line(path)
        c.s.settimeout(None)
        c.send({"id": 0, "method": "hello", "params": {"role": "desk", "protocol": 1}})
        w = c.read()
        c.send({"id": 1, "method": "desk.hello", "params": {"instance": self.INSTANCE, "host": "smoke", "version": "0", "daemon": life}})
        h = c.read()
        c.send({"method": "desk.summary", "params": {"windows": [{"id": "w1", "any": True, "grant": self.GRANT, "showing": []}]}})
        self.conn = c
        threading.Thread(target=self.serve, args=(c,), daemon=True).start()
        return w.get("result") or {}, h

    def serve(self, c):
        try:
            while True:
                f = c.read()
                m, p = f.get("method"), f.get("params") or {}
                rid = p.get("request_id")
                with self.lock:
                    if m == "desk.seen":
                        self.seen.append(rid)
                        held = rid in self.table
                        state = {"state": {"is": "committed", "window": "w1", "grant": self.GRANT}} if held else {}
                        c.send({"id": f["id"], "result": state})
                    elif m == "desk.call" and p.get("cmd") == "commands":
                        # A read: never in the table, never a run. Its
                        # answer names what it reached, as a desk's does.
                        self.reads.append(p.get("args"))
                        reached = {"desk": self.INSTANCE, "window": "w1"}
                        c.send({"id": f["id"], "result": {"request_id": rid, "target": reached, "result": LISTING, "rev": 20}})
                    elif m == "desk.call":
                        self.calls.append(p)
                        if rid not in self.table:
                            self.runs += 1
                            self.table[rid] = {"request_id": rid, "result": {"pane": f"p{2 + self.runs}"}, "rev": 10 + self.runs}
                        c.send({"id": f["id"], "result": self.table[rid]})
        except (EOFError, OSError, ValueError):
            return


# The desk's listing (`commands --all`), `off` as its window has it now.
LISTING = [
    {"id": "pane.split", "title": "Split a pane", "summary": "Split a pane right or down",
     "args": [{"name": "side", "kind": "enum:right|down", "required": False, "positional": False}],
     "effects": ["LAYOUT", "PERSIST"], "agent": {"effects": ["LAYOUT", "PERSIST"], "how": "a pane that isn't focused"},
     "palette": True, "rows": [], "off": "9 panes is the most"},
    {"id": "state", "title": "The window", "summary": "Its panes, tabs and rev", "args": [], "effects": ["READ"],
     "agent": {"effects": ["READ"], "how": "read in one turn"}, "palette": False, "rows": [], "off": None},
]


def bare(spec):
    return {k: v for k, v in spec.items() if k != "off"}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--synaps", required=True)
    ap.add_argument("--work")
    ap.add_argument("--keep", action="store_true")
    a = ap.parse_args()
    synaps = str(Path(a.synaps).resolve())
    built = ROOT / "target/release"
    for b in ("cards-ext", "synaps-desk"):
        if not os.access(built / b, os.X_OK):
            print(f"build first: {built / b} (bash scripts/setup.sh)", file=sys.stderr)
            return 2
    home = Path(a.work) if a.work else Path(tempfile.mkdtemp(prefix="cc-", dir="/tmp"))  # sockets stay short
    base = home / ".synaps-cli"
    run = base / "run"
    cwd = home / "cwd"
    for d in (base, cwd):
        d.mkdir(parents=True, exist_ok=True)
    version = subprocess.run([synaps, "--version"], capture_output=True, text=True).stdout.strip()
    print(f"synaps: {version} ({synaps})\nhome: {home}", flush=True)

    plugin = base / "plugins" / "cards"
    head = subprocess.run(["git", "-C", str(ROOT), "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()
    subprocess.run(["git", "clone", "-q", str(ROOT), str(plugin)], check=True)
    subprocess.run(["git", "-C", str(plugin), "checkout", "-q", head], check=True)
    (plugin / "target/release").mkdir(parents=True)
    for b in ("cards-ext", "synaps-desk"):
        shutil.copy2(built / b, plugin / "target/release" / b)
    cli = str(plugin / "target/release/synaps-desk")
    sock = run / "synaps-desk-control.sock"

    env = {"HOME": str(home), "PATH": os.environ["PATH"], "USER": os.environ.get("USER", "smoke"), "LANG": "C.UTF-8",
           "TERM": "dumb", "SYNAPS_DAEMON_AUTOSPAWN": "0", "RUST_LOG": "warn"}
    config = base / "config"

    def gate(on):
        config.write_text(f"extension.cards.control = {'true' if on else 'false'}\n")

    def reload():
        r = subprocess.run([synaps, "daemon", "reload-extension", "cards", "--json"], env=env, cwd=cwd,
                           capture_output=True, text=True, timeout=120)
        try:
            out = json.loads(r.stdout)
        except json.JSONDecodeError:
            out = {"stdout": r.stdout[-800:], "stderr": r.stderr[-800:]}
        return r.returncode == 0 and out.get("ok") is True, out

    def desk_cli(*args, shell=None):
        e = dict(env, SYNAPS_DESK_CONTROL_SOCKET=str(sock), PATH=f"{plugin / 'target/release'}:{env['PATH']}")
        if shell:
            r = subprocess.run(["sh", "-c", shell], env=e, capture_output=True, text=True, timeout=60)
        else:
            r = subprocess.run([cli, *args], env=e, capture_output=True, text=True, timeout=60)
        try:
            return r.returncode, json.loads(r.stdout)
        except json.JSONDecodeError:
            return r.returncode, {"stdout": r.stdout, "stderr": r.stderr}

    gate(False)
    dlog = open(home / "daemon.log", "w")
    daemon = subprocess.Popen([synaps, "daemon", "--foreground", "--idle-exit", "300"], env=env, cwd=cwd,
                              stdin=subprocess.DEVNULL, stdout=dlog, stderr=subprocess.STDOUT)
    desk = Desk()
    try:
        up = until(lambda: (run / "daemon.sock").exists() or daemon.poll() is not None, 30)
        if not check(up and daemon.poll() is None, "daemon: its own, on its socket in the throwaway home", str(sorted(run.glob("*")))):
            return finish(home, a.keep, daemon, synaps, env, cwd)

        # 1. Gate off.
        ok, out = reload()
        check(ok, "gate off: reload-extension cards loads it", json.dumps(out)[:800])
        time.sleep(3)
        check(not sock.exists(), "gate off: no control socket")
        code, v = desk_cli("state")
        check(code == 3 and v.get("error", {}).get("code") == "unavailable", "gate off: the CLI says unavailable, exit 3", json.dumps(v))

        # 2. Gate on: the relay binds once proven, and names this daemon.
        gate(True)
        ok, out = reload()
        check(ok, "gate on: reload-extension cards loads it", json.dumps(out)[:800])
        bound = until(sock.exists, 75)
        if not check(bound, "gate on: the relay binds its socket once its parent proves itself the daemon"):
            return finish(home, a.keep, daemon, synaps, env, cwd)
        w = welcome(sock)
        d = w.get("daemon") or {}
        check(d.get("pid") == daemon.pid and isinstance(d.get("generation"), int) and d.get("boot_id"),
              f"proof: the welcome names this daemon (pid {daemon.pid}), its generation and boot id", json.dumps(w))
        life = {"boot_id": d.get("boot_id"), "generation": d.get("generation"), "pid": d.get("pid")}
        wrong = Line(sock)
        wrong.send({"id": 0, "method": "hello", "params": {"role": "desk", "protocol": 1}})
        wrong.read()
        wrong.send({"id": 1, "method": "desk.hello", "params": {"instance": "desktop-" + "0" * 32, "host": "x", "version": "0",
                                                                  "daemon": dict(life, generation=life["generation"] + 1)}})
        r = wrong.read()
        check(r.get("error", {}).get("code") == "wrong_daemon", "lifetime: a desk of another daemon generation is wrong_daemon", json.dumps(r))
        wrong.close()

        # 3. The desk, and one call from the skill's own lines.
        _, h = desk.dial(sock, life)
        check(h == {"id": 1, "result": {}}, "desk: hello, desk.hello and its summary", json.dumps(h))
        time.sleep(0.3)
        code, v = desk_cli(shell="RID=$(synaps-desk request-id)\nsynaps-desk --request-id \"$RID\" pane split --side right")
        rid = v.get("request_id")
        check(code == 0 and v.get("ok") is True and desk.runs == 1, "call: the skill's mint-and-resend lines run it once, exit 0",
              json.dumps({"code": code, "out": v, "runs": desk.runs}))
        first = v.get("result")

        # 4. An actual extension reload: a new relay, and the desk redials it.
        boot1 = w.get("relay_boot")
        ok, out = reload()
        check(ok, "reload: reload-extension cards again", json.dumps(out)[:800])

        def new_relay():
            try:
                return sock.exists() and welcome(sock).get("relay_boot") not in (None, boot1)
            except OSError:
                return False

        if not check(until(new_relay, 75, 0.25), "reload: a new relay binds, under a new relay boot"):
            return finish(home, a.keep, daemon, synaps, env, cwd)
        w2 = welcome(sock)
        d2 = w2.get("daemon") or {}
        life2 = {"boot_id": d2.get("boot_id"), "generation": d2.get("generation"), "pid": d2.get("pid")}
        check(d2.get("pid") == daemon.pid, "reload: the same daemon", json.dumps(w2))
        _, h = desk.dial(sock, life2)
        check(h == {"id": 1, "result": {}}, "reload: the desk redials the new relay, its table kept", json.dumps(h))
        time.sleep(0.3)

        # 5. The same id: asked, recovered, replayed, not run again.
        code, v = desk_cli("--request-id", rid, "pane", "split", "--side", "right")
        check(rid in desk.seen, "recovery: the new relay asks the desk about the id (desk.seen)", json.dumps(desk.seen))
        check(code == 0 and v.get("result") == first and v.get("request_id") == rid,
              "recovery: the resend reaches the desk that holds it, and answers as the first did", json.dumps({"code": code, "out": v}))
        check(desk.runs == 1 and len(desk.calls) == 2, "recovery: the desk ran it once (2 calls, 1 run)",
              json.dumps({"runs": desk.runs, "calls": len(desk.calls)}))
        check(desk.calls[-1].get("grant") == Desk.GRANT and desk.calls[-1].get("window") == "w1",
              "recovery: under the binding the desk held, its window and grant", json.dumps(desk.calls[-1]))

        # 5b. help <cmd> is the desk's, and the listing is cached without off.
        code, v = desk_cli("help", "pane.split")
        check(code == 0 and v.get("result") == LISTING[0] and desk.reads == [{"all": True}],
              "help: pane.split is the desk's Spec (commands --all), its off as the window has it",
              json.dumps({"code": code, "out": v, "reads": desk.reads}))
        cache = home / ".cache/synaps-desk/commands.json"
        try:
            kept = json.loads(cache.read_text())
        except (OSError, ValueError) as e:
            kept = {"error": str(e)}
        check(kept.get("version") == 1 and kept.get("desk") == Desk.INSTANCE and kept.get("all") is True
              and kept.get("specs") == [bare(s) for s in LISTING],
              "help: the listing cached in the home's ~/.cache, from this desk, without off", json.dumps(kept)[:800])

        # 6. Gate off again.
        gate(False)
        ok, out = reload()
        check(ok, "gate off again: reload-extension cards", json.dumps(out)[:800])
        check(until(lambda: not sock.exists(), 20), "gate off again: the socket is gone")
        code, v = desk_cli("state")
        check(code == 3, "gate off again: the CLI says unavailable, exit 3", json.dumps(v))
        code, v = desk_cli("help", "pane", "split")
        c = v.get("cached") or {}
        check(code == 3 and v.get("ok") is False and v.get("error", {}).get("code") == "unavailable"
              and c.get("result") == bare(LISTING[0]) and c.get("desk") == Desk.INSTANCE and c.get("at") == kept.get("at"),
              "no relay: help pane split exits 3, with the cached Spec beside the error", json.dumps({"code": code, "out": v}))
        code, v = desk_cli("commands")
        check(code == 3 and (v.get("cached") or {}).get("result") == [bare(s) for s in LISTING],
              "no relay: commands exits 3, with the cached listing", json.dumps({"code": code, "out": v}))
        code, v = desk_cli("--help")
        text = v.get("stdout", "")
        check(code == 0 and text.startswith("usage: synaps-desk") and f", from {Desk.INSTANCE} (" in text
              and "pane split" in text, "--help: the usage, then the cached listing by noun", text[-800:])
    finally:
        if desk.conn:
            desk.conn.close()
    return finish(home, a.keep, daemon, synaps, env, cwd)


def finish(home, keep, daemon, synaps, env, cwd):
    if daemon.poll() is None:
        subprocess.run([synaps, "daemon", "stop"], env=env, cwd=cwd, capture_output=True, text=True, timeout=60)
        try:
            daemon.wait(timeout=20)
        except subprocess.TimeoutExpired:
            daemon.terminate()
            daemon.wait(timeout=10)
    if FAILED:
        print(f"\n{len(FAILED)} failed; the daemon's log is {home / 'daemon.log'}", flush=True)
        log = (home / "daemon.log").read_text()[-3000:] if (home / "daemon.log").exists() else ""
        print(log)
    if not keep and not FAILED:
        shutil.rmtree(home, ignore_errors=True)
    print("smoke_control: " + ("ok" if not FAILED else "FAILED"))
    return 1 if FAILED else 0


if __name__ == "__main__":
    sys.exit(main())
