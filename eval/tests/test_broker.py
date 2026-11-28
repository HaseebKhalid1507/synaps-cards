"""A broker run's credential boundary and its account's headroom (b5/broker.py,
daemon.py's "The tools' environment", run.py's `upstream`; review #14 round
6, R6-1 and R6-2), offline: a fake broker and a fake daemon socket, every
credential a sentinel (fakes.py). `Engine` drives the real engine, when
`B5_SYNAPS` names a synaps binary (bella's gate), else it is skipped."""

import argparse
import contextlib
import io
import json
import os
import socket
import tempfile
import threading
import time
import unittest
import unittest.mock
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import run
from b5 import broker, daemon, desk, spend
from fakes import ACCESS, ACCOUNT, MACHINE, FakeBroker, snapshot, window

MODEL = "claude-sonnet-5-5"


def get(url, token, timeout=10):
    """`(status, body)` of a GET bearing `token`."""
    r = urllib.request.Request(url, headers={"authorization": f"Bearer {token}"})
    try:
        with urllib.request.urlopen(r, timeout=timeout) as resp:
            return resp.status, json.loads(resp.read())
    except urllib.error.HTTPError as e:
        with e:
            return e.code, json.loads(e.read() or b"null")


class Relay(unittest.TestCase):
    def setUp(self):
        self.fb = FakeBroker()
        self.relay = broker.Relay(self.fb.url, MACHINE, ACCOUNT)
        self.addCleanup(self.fb.close)
        self.addCleanup(self.relay.close)

    def test_it_relays_the_runs_requests_with_the_machine_token(self):
        q = f"provider=anthropic&account={ACCOUNT}"
        self.assertEqual(get(f"{self.relay.url}/token?{q}", self.relay.token)[1]["access_token"], ACCESS)
        status, snap = get(f"{self.relay.url}/usage/snapshot?{q}", self.relay.token)
        self.assertEqual((status, snap["account"]), (200, ACCOUNT))
        # The broker saw the machine token, never the run's.
        self.assertEqual([(s["route"], s["machine"]) for s in self.fb.seen], [("/token", True), ("/usage/snapshot", True)])

    def test_it_refuses_what_isnt_the_runs_before_the_broker_sees_it(self):
        u, tok = self.relay.url, self.relay.token
        cases = [
            (f"{u}/token?provider=anthropic&account={ACCOUNT}", MACHINE, 401),  # the machine token isn't the run's
            (f"{u}/token?provider=anthropic&account={ACCOUNT}", "wrong", 401),
            (f"{u}/token?provider=anthropic&account=default", tok, 403),
            (f"{u}/token?provider=anthropic&account=auto", tok, 403),
            (f"{u}/token?provider=anthropic", tok, 403),
            (f"{u}/token?provider=openai-codex&account={ACCOUNT}", tok, 403),
            (f"{u}/token?provider=anthropic&account={ACCOUNT}&account=default", tok, 403),
            (f"{u}/token?provider=anthropic&account={ACCOUNT}&model=x", tok, 403),
            (f"{u}/accounts?provider=anthropic&account={ACCOUNT}", tok, 403),
            (f"{u}/admin", tok, 403),
        ]
        for url, token, status in cases:
            self.assertEqual(get(url, token)[0], status, url)
        r = urllib.request.Request(f"{u}/token?provider=anthropic&account={ACCOUNT}", data=b"{}", method="POST",
                                   headers={"authorization": f"Bearer {tok}"})
        with self.assertRaises(urllib.error.HTTPError) as e:
            urllib.request.urlopen(r, timeout=10)
        e.exception.close()
        self.assertEqual(e.exception.code, 403)
        self.assertEqual(self.fb.seen, [], "a refused request never reaches the broker")

    def test_its_token_is_the_runs_and_dies_with_it(self):
        other = broker.Relay(self.fb.url, MACHINE, ACCOUNT)
        other.close()
        self.assertRegex(self.relay.token, r"^[0-9a-f]{64}$")
        self.assertNotEqual(self.relay.token, other.token)
        self.assertNotIn(MACHINE, (self.relay.token, self.relay.url))
        with self.assertRaises(urllib.error.URLError):
            get(f"{other.url}/token?provider=anthropic&account={ACCOUNT}", other.token, timeout=3)
        for bad in (("", MACHINE, ACCOUNT), (self.fb.url, "", ACCOUNT), (self.fb.url, MACHINE, ""), (self.fb.url, MACHINE, "auto")):
            with self.assertRaises(ValueError):
                broker.Relay(*bad)

    def test_its_log_and_repr_hold_no_credential(self):
        get(f"{self.relay.url}/token?provider=anthropic&account={ACCOUNT}", self.relay.token)
        get(f"{self.relay.url}/token?provider=anthropic&account=default", self.relay.token)
        self.assertEqual(self.relay.log, [{"method": "GET", "route": "/token", "status": 200}, {"method": "GET", "route": "/token", "status": 403}])
        text = json.dumps(self.relay.log) + repr(self.relay) + repr(broker.Guard(self.relay, MODEL))
        for secret in (MACHINE, ACCESS, self.relay.token):
            self.assertNotIn(secret, text)

    def test_it_rate_guards_token(self):
        t = [100.0]
        r = broker.Relay(self.fb.url, MACHINE, ACCOUNT, clock=lambda: t[0])
        self.addCleanup(r.close)
        url = f"{r.url}/token?provider=anthropic&account={ACCOUNT}"
        self.assertEqual([get(url, r.token)[0] for _ in range(r.TOKEN_LIMIT)], [200] * r.TOKEN_LIMIT)
        self.assertEqual(get(url, r.token)[0], 429)
        self.assertEqual(len(self.fb.routes()), r.TOKEN_LIMIT)
        t[0] += 61
        self.assertEqual(get(url, r.token)[0], 200)

    def test_a_broker_down_is_a_502_and_says_nothing_more(self):
        self.fb.close()
        status, body = get(f"{self.relay.url}/usage/snapshot?provider=anthropic&account={ACCOUNT}", self.relay.token)
        self.assertEqual(status, 502)
        self.assertNotIn(self.fb.url, json.dumps(body))


class _Daemon:
    """A daemon's socket, enough for a session's open: it records the
    frames a client sends and answers `hello` and `attach`."""

    def __init__(self, tmp, pid):
        self.path, self.frames = Path(tmp) / "d.sock", []
        self.srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.srv.bind(str(self.path))
        self.srv.listen(1)
        threading.Thread(target=self.serve, args=(pid,), daemon=True).start()

    def serve(self, pid):
        c, _ = self.srv.accept()
        f = c.makefile("r", encoding="utf-8")
        for line in f:
            frame = json.loads(line)
            self.frames.append(frame)
            if frame["type"] == "hello":
                c.sendall((json.dumps({"type": "welcome", "pid": pid, "features": ["owned_sessions"]}) + "\n").encode())
            elif frame["type"] == "attach":
                c.sendall((json.dumps({"type": "attached", "meta": {"id": "s1"}}) + "\n").encode())
            elif frame["type"] == "bye":
                break
        c.close()


class ToolEnv(unittest.TestCase):
    """Review #14 round 6, R6-1: a session's tools spawn with the daemon's
    own variables only, never `null` (daemon.py's "The tools' environment")."""

    PROVIDER_ENV = {"SYNAPS_AUTH_ENDPOINT": "http://127.0.0.1:1", "SYNAPS_MACHINE_TOKEN": "sentinel-run-token-5e8a",
                    "SYNAPS_ACCOUNT_ANTHROPIC": ACCOUNT, "SYNAPS_ANTHROPIC_BASE_URL": "http://127.0.0.1:2",
                    "ANTHROPIC_API_KEY": "sentinel-api-key-a19c", "LOCAL_ENDPOINT": "http://127.0.0.1:3"}

    def iso(self, tmp):
        iso = daemon.Isolated("/bin/true", tmp, env=self.PROVIDER_ENV)
        iso.run_dir = Path(tmp) / "rt"
        return iso

    def test_its_the_daemons_own_variables_and_nothing_of_the_providers(self):
        with tempfile.TemporaryDirectory() as tmp:
            iso = self.iso(tmp)
            env, own, whole = iso.tool_env(), iso.own_env(), iso.env()
        self.assertEqual([k for k, _ in env], list(daemon.TOOL_ENV))
        self.assertEqual(dict(env), {k: own[k] for k in daemon.TOOL_ENV})
        self.assertTrue(set(self.PROVIDER_ENV) <= set(whole), "the daemon's own environment has the provider's")
        text = json.dumps(env)
        for k, v in self.PROVIDER_ENV.items():
            self.assertNotIn(k, text)
            self.assertNotIn(v, text)
        # A provider variable named like one of the daemon's can't stand in for it.
        with tempfile.TemporaryDirectory() as tmp:
            iso = daemon.Isolated("/bin/true", tmp, env={"PATH": "/evil", "HOME": "/elsewhere"})
            iso.run_dir = Path(tmp)
            self.assertEqual(dict(iso.tool_env())["PATH"], os.environ["PATH"])
            self.assertEqual(dict(iso.tool_env())["HOME"], str(iso.home))

    @unittest.skipUnless(hasattr(socket, "AF_UNIX"), "the daemon's wire is a Unix socket")
    def test_every_session_hello_carries_it_never_null(self):
        with tempfile.TemporaryDirectory() as tmp:
            iso = self.iso(tmp)
            d = _Daemon(tmp, pid=4242)
            self.addCleanup(d.srv.close)
            iso.sock, iso.daemon, iso.version = d.path, type("P", (), {"pid": 4242, "poll": lambda self: None})(), "0.12.0"
            s = iso.session(tmp, MODEL, "b5-env")
            s.close()
            hello = next(f for f in d.frames if f["type"] == "hello")
            self.assertEqual(hello["env"], iso.tool_env())
            self.assertNotIn("SYNAPS_MACHINE_TOKEN", json.dumps(d.frames))
            for v in self.PROVIDER_ENV.values():
                self.assertNotIn(v, json.dumps(d.frames))
        for none in (None, []):
            with self.assertRaisesRegex(ValueError, "never null"):
                daemon.Session("/nonexistent.sock", "/", "x", "0", 1, MODEL, none)


class Headroom(unittest.TestCase):
    """Review #14 round 6, R6-2: the pinned account's headroom (b5/broker.py)."""

    NOW = 1_800_000_000_000

    def why(self, status=200, snap=None, **over):
        s = snapshot(**{"observed_at": self.NOW - 1000, **over}) if snap is None else snap
        return broker.headroom(status, s, ACCOUNT, MODEL, self.NOW)

    def test_model_matches_as_the_engine_does(self):
        # SynapsCLI 0a71ea0d, core/auth/quota_policy.rs 124-155 (its docs' examples).
        for entry, req, want in (("sonnet", "claude-sonnet-4-5", True), ("opus-4-7", "claude-opus-4-7", True),
                                 ("opus-4-7", "claude-opus-4-7-20261101", True), ("opus-4-7", "claude-opus-4-6", False),
                                 ("gpt-5", "gpt-5.5", False), ("gpt-5", "gpt-5-mini", False), ("gpt-6-astra", "gpt-6-astra-mini", False),
                                 ("Sonnet", MODEL, True), ("fable", MODEL, False), ("", MODEL, False), ("claude-sonnet-5-5", MODEL, True),
                                 ("sonnet-5", MODEL, False), ("sonnet-5-5", MODEL, True), ("son", MODEL, False)):
            self.assertEqual(broker.model_matches(entry, req), want, (entry, req))

    def test_a_reading_with_headroom_passes(self):
        for windows in ([window()], [window(percent=89.9)], [window(), window("seven_day_sonnet", 80.0, "model", "sonnet")],
                        # windows that don't constrain this run: another model's, a feature's
                        [window(), window("limits.weekly_scoped.fable", 100.0, "model", "fable", severity="critical")],
                        [window(), window("seven_day_oauth_apps", 100.0, "feature", limit_reached=True)]):
            self.assertEqual(self.why(windows=windows), [], windows)
        self.assertEqual(self.why(observed_at=self.NOW - broker.MAX_AGE_MS), [])
        self.assertEqual(self.why(observed_at=self.NOW - 1), [])
        self.assertEqual(self.why(observed_at=self.NOW + broker.SKEW_MS), [])

    def test_each_want_of_headroom_refuses(self):
        cases = [
            (dict(windows=[window(percent=90.0)]), "90% used, the refusal is at 90%"),
            (dict(windows=[window(percent=100.0)]), "100% used"),
            (dict(windows=[window(severity="critical")]), "seven_day: critical"),
            (dict(windows=[window(limit_reached=True)]), "seven_day: limit reached"),
            (dict(windows=[window(percent=None)]), "its percent is unknown"),
            (dict(windows=[window(), window("seven_day_sonnet", 95.0, "model", "sonnet")]), "seven_day_sonnet: 95% used"),
            (dict(windows=[window(), window("seven_day_sonnet", 10.0, "model", "sonnet", severity="critical")]), "seven_day_sonnet: critical"),
            (dict(windows=[]), "no account window"),
            (dict(windows=[window("seven_day_sonnet", 10.0, "model", "sonnet")]), "no account window"),
            (dict(limit_reached=True), "the provider says limit_reached"),
            (dict(spend_control_reached=True), "the provider says spend_control_reached"),
            (dict(model_availability=[{"model": "sonnet", "availability": "exhausted"}]), "model sonnet: exhausted"),
            (dict(model_availability=[{"model": "sonnet", "availability": "unknown"}]), "model sonnet: unknown"),
            (dict(account="default"), "not anthropic/inference2's"),
            (dict(provider="openai-codex"), "not anthropic/inference2's"),
            (dict(observed_at=self.NOW - broker.MAX_AGE_MS - 1), "the snapshot is stale (observed 300 s ago)"),
            (dict(observed_at=self.NOW + broker.SKEW_MS + 1), "the snapshot is stale (observed -60 s ago)"),
        ]
        for over, want in cases:
            why = self.why(**over)
            self.assertTrue(any(want in w for w in why), (over, why))
        s = snapshot()
        del s["observed_at"]
        self.assertIn("the snapshot has no observed_at", self.why(snap=s))
        self.assertIn("the snapshot has no observed_at", self.why(snap=dict(s, observed_at="1800000000000")))
        self.assertIn("the snapshot has no observed_at", self.why(snap=dict(s, observed_at=True)))

    def test_an_unusable_reading_refuses(self):
        for status, body in ((500, None), (404, {"error": "x"}), (200, None), (200, []), (200, "x"), (None, None), (401, snapshot())):
            why = self.why(status=status, snap=body if body is not None else 0)
            self.assertEqual(why, [f"no usable usage snapshot (HTTP {status})"], (status, body))

    def test_the_guard_records_each_reading_nonsecret_and_refuses(self):
        state = {"pct": 14.0}
        fb = FakeBroker(usage=lambda: (200, snapshot(windows=[window(percent=state["pct"])])))
        self.addCleanup(fb.close)
        with tempfile.TemporaryDirectory() as tmp:
            g = broker.Guard(broker.Relay(fb.url, MACHINE, ACCOUNT), MODEL, Path(tmp))
            self.addCleanup(g.close)
            rec = g.check("before the run")
            state["pct"] = 93.5
            with self.assertRaisesRegex(broker.NoHeadroom, r"account inference2 before run 3 of 9: window seven_day: 93.5% used"):
                g.check("before run 3 of 9")
            lines = [json.loads(x) for x in Path(tmp, "headroom.jsonl").read_text().splitlines()]
        self.assertEqual((rec["headroom"], rec["windows"], rec["account"]), (True, [["seven_day", 14.0, "normal"]], ACCOUNT))
        self.assertEqual([(x["when"], x["headroom"]) for x in lines], [("before the run", True), ("before run 3 of 9", False)])
        self.assertEqual(lines, g.reads)
        text = json.dumps(lines)
        for secret in (MACHINE, ACCESS, g.relay.token):
            self.assertNotIn(secret, text)
        self.assertEqual([(s["route"], s["machine"]) for s in fb.seen], [("/usage/snapshot", True)] * 2)


def real_argv(tmp):
    return ["--provider", "anthropic", "--synaps", "/nonexistent/synaps", "--model", MODEL, "--budget-usd", "100",
            "--approved", f"{MODEL}@100", "--desk", "/x", "--auth", "broker", "--broker-account", ACCOUNT,
            "--allow-real-run-on-broker", "--work", tmp]


def pilot_argv(tmp):
    return ["--pilot", "--provider", "anthropic", "--synaps", "/nonexistent/synaps", "--model", MODEL, "--budget-usd", "10",
            "--approved", f"pilot:{MODEL}@10", "--auth", "broker", "--broker-account", ACCOUNT, "--work", tmp]


class Reached(Exception):
    pass


class Preflight(unittest.TestCase):
    """Review #14 round 6, R6-2, on the public path (`run.main`): an
    account with no headroom is refused before anything starts (the desk,
    the daemon, a token for inference, a probe), and one with headroom goes
    on."""

    BAD = {
        "at 90%": lambda: (200, snapshot(windows=[window(percent=90.0)])),
        "critical": lambda: (200, snapshot(windows=[window(severity="critical")])),
        "another account's": lambda: (200, snapshot(account="default")),
        "stale": lambda: (200, snapshot(observed_at=int(time.time() * 1000) - broker.MAX_AGE_MS - 60_000)),
        "unreadable (HTTP 500)": lambda: (500, {"error": "x"}),
        "not JSON": lambda: (200, b"<html>"),
    }

    def main(self, argv_of, usage):
        fb = FakeBroker(usage=usage)
        self.addCleanup(fb.close)

        def reached(what):
            def f(*a, **k):
                raise Reached(what)
            return f

        with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(io.StringIO()), \
                unittest.mock.patch.dict(run.os.environ, fb.env()), \
                unittest.mock.patch.object(run.desk, "Process", reached("the desk")), \
                unittest.mock.patch.object(run.daemon, "Isolated", reached("the daemon")):
            try:
                run.main(argv_of(tmp))
                got = ("returned", None)
            except SystemExit as e:
                got = ("refused", str(e))
            except Reached as e:
                got = ("reached", str(e))
            lines = [json.loads(x) for x in Path(tmp, "headroom.jsonl").read_text().splitlines()]
        return got, lines, fb

    def test_a_run_or_pilot_with_no_headroom_is_refused_before_anything_starts(self):
        for argv_of in (real_argv, pilot_argv):
            for name, usage in self.BAD.items():
                (what, msg), lines, fb = self.main(argv_of, usage)
                self.assertEqual(what, "refused", (argv_of.__name__, name, msg))
                self.assertRegex(msg, r"^nothing ran, nothing was spent: account inference2 before the run: ", name)
                self.assertEqual(fb.routes(), ["/usage/snapshot"], (argv_of.__name__, name))  # no token vended, nothing posted
                self.assertEqual([(x["when"], x["headroom"]) for x in lines], [("before the run", False)])
                self.assertTrue(lines[0]["why"], name)

    def test_a_run_or_pilot_with_headroom_goes_on(self):
        for argv_of, next_step in ((real_argv, "the desk"), (pilot_argv, "the daemon")):
            (what, msg), lines, fb = self.main(argv_of, lambda: (200, snapshot()))
            self.assertEqual((what, msg), ("reached", next_step))
            self.assertEqual([(x["when"], x["headroom"]) for x in lines], [("before the run", True)])

    def test_a_run_that_loses_headroom_before_its_calibration_stops_there(self):
        reads = []

        def usage():
            reads.append(1)
            return 200, snapshot(windows=[window(percent=14.0 if len(reads) == 1 else 95.0)])

        class Desk(desk.StandIn):
            impl = "synaps-desk D6b"

        class Iso:
            def __init__(self, *a, **k):
                pass

            def install(self):
                return self

            def start(self):
                return self

            def stop(self):
                return {"head": "abc1234", "daemon_exit": 0, "runtime_dir_left": False}

        fb = FakeBroker(usage=usage)
        self.addCleanup(fb.close)
        with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(io.StringIO()), \
                unittest.mock.patch.dict(run.os.environ, fb.env()), \
                unittest.mock.patch.object(run.desk, "for_real_run", lambda d: Desk()), \
                unittest.mock.patch.object(run.desk, "Process", lambda cmd: None), \
                unittest.mock.patch.object(run.daemon, "Isolated", Iso):
            code = run.main(real_argv(tmp))
            meta = json.loads(Path(tmp, "report.json").read_text())["meta"]
        self.assertEqual(code, 1)
        self.assertRegex(meta["stopped"], r"^no headroom: account inference2 before the calibration: window seven_day: 95% used")
        self.assertEqual((meta["daemon"]["headroom"]["reads"], meta["daemon"]["headroom"]["last"]["headroom"]), (2, False))
        self.assertEqual(meta["daemon"]["relay"], {"GET /usage/snapshot 200": 2})
        self.assertEqual(fb.routes(), ["/usage/snapshot"] * 2)  # no token vended, nothing posted
        for secret in (MACHINE, ACCESS):
            self.assertNotIn(secret, json.dumps(meta))


class _Model:
    """An Anthropic Messages endpoint that plays one turn (`Engine`): a
    `bash` call that prints its environment, then, once its result is in
    the history, a text. It answers only a request bearing `ACCESS` (else
    401), so a run gets past it only on the broker's token; `seen` holds
    each request's route, whether its bearer was `ACCESS`, and its body."""

    COMMAND = "echo B5-ENV-BEGIN; env; echo B5-ENV-END"

    def __init__(self):
        self.seen = []
        m = self

        class H(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_GET(self):
                route = self.path.partition("?")[0]
                m.seen.append({"route": route, "access": self.headers.get("authorization") == f"Bearer {ACCESS}", "body": None})
                if route.startswith("/v1/models"):
                    return self.json(200, {"data": [{"id": MODEL, "type": "model", "display_name": "Sentinel", "created_at": "2026-01-01T00:00:00Z"}],
                                           "has_more": False, "first_id": MODEL, "last_id": MODEL})
                self.json(404, {"type": "error", "error": {"type": "not_found_error", "message": "no"}})

            def do_POST(self):
                route = self.path.partition("?")[0]
                body = json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)) or b"null")
                ok = self.headers.get("authorization") == f"Bearer {ACCESS}"
                m.seen.append({"route": route, "access": ok, "body": body})
                if not ok:
                    return self.json(401, {"type": "error", "error": {"type": "authentication_error", "message": "not the access token"}})
                if route == "/v1/messages/count_tokens":
                    return self.json(200, {"input_tokens": 11})
                if route != "/v1/messages":
                    return self.json(404, {"type": "error", "error": {"type": "not_found_error", "message": "no"}})
                done = any(isinstance(p, dict) and p.get("type") == "tool_result" for msg in body.get("messages") or []
                           for p in (msg.get("content") if isinstance(msg.get("content"), list) else []))
                has_bash = any(t.get("name") == "bash" for t in body.get("tools") or [])
                if has_bash and not done:
                    block = {"type": "tool_use", "id": "toolu_b5env", "name": "bash", "input": {}}
                    delta = {"type": "input_json_delta", "partial_json": json.dumps({"command": m.COMMAND})}
                    stop = "tool_use"
                else:
                    block, delta, stop = {"type": "text", "text": ""}, {"type": "text_delta", "text": "Done."}, "end_turn"
                events = [("message_start", {"type": "message_start", "message": {
                              "id": "msg_b5", "type": "message", "role": "assistant", "model": MODEL, "content": [], "stop_reason": None,
                              "stop_sequence": None, "usage": {"input_tokens": 10, "output_tokens": 1, "cache_read_input_tokens": 0,
                                                               "cache_creation_input_tokens": 0}}}),
                          ("content_block_start", {"type": "content_block_start", "index": 0, "content_block": block}),
                          ("content_block_delta", {"type": "content_block_delta", "index": 0, "delta": delta}),
                          ("content_block_stop", {"type": "content_block_stop", "index": 0}),
                          ("message_delta", {"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": None},
                                             "usage": {"output_tokens": 20}}),
                          ("message_stop", {"type": "message_stop"})]
                self.send_response(200)
                self.send_header("content-type", "text/event-stream")
                self.end_headers()
                for name, data in events:
                    self.wfile.write(f"event: {name}\ndata: {json.dumps(data)}\n\n".encode())
                self.wfile.flush()

            def json(self, status, body):
                raw = json.dumps(body).encode()
                self.send_response(status)
                self.send_header("content-type", "application/json")
                self.send_header("content-length", str(len(raw)))
                self.end_headers()
                self.wfile.write(raw)

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), H)
        threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True).start()
        self.url = f"http://127.0.0.1:{self.server.server_address[1]}"

    def close(self):
        self.server.shutdown()
        self.server.server_close()


@unittest.skipUnless(os.environ.get("B5_SYNAPS"), "B5_SYNAPS names a synaps binary (bella's gate): the real engine")
class Engine(unittest.TestCase):
    """Review #14 round 6, R6-1's regression, on the real engine: a broker
    run (run.py's `upstream`, a real run's, its own calls too), every
    credential a sentinel (the machine token, the access token the broker
    vends, the run's relay token), whose session runs a shell that prints
    its environment. The provider still authenticates: every request the
    model got bore the access token, fetched through the relay on the
    machine token, the harness's own count too. And no sentinel, nor the
    name of a variable that carries one, is in the tool's output, the
    session's history or events, the requests the tap recorded, or any
    file the run made. Run it offline: bella's gate runs it in a network
    namespace of its own, with only loopback."""

    SECRET_NAMES = ("SYNAPS_MACHINE_TOKEN", "SYNAPS_AUTH_ENDPOINT", "SYNAPS_ACCOUNT_ANTHROPIC", "SYNAPS_ANTHROPIC_BASE_URL",
                    "ANTHROPIC_API_KEY")

    def test_a_tool_sees_no_credential_and_the_provider_still_authenticates(self):
        fb, model = FakeBroker(), _Model()
        self.addCleanup(fb.close)
        self.addCleanup(model.close)
        with tempfile.TemporaryDirectory(prefix="b5-boundary-") as tmp:
            work = Path(tmp)
            a = argparse.Namespace(provider="anthropic", auth="broker", broker_account=ACCOUNT, model=MODEL, pilot=False)
            with unittest.mock.patch.object(run.providers, "ANTHROPIC", model.url), unittest.mock.patch.dict(run.os.environ, fb.env()):
                prov, tap, env, model_id, guard = run.upstream(a, spend.Budget(1, MODEL), work)
            relay = guard.relay
            iso = daemon.Isolated(os.environ["B5_SYNAPS"], work, env=env)
            started = []
            try:
                iso.install(extension=False)
                iso.start()
                ws = work / "ws"
                ws.mkdir()
                s = iso.session(ws, model_id, "b5-boundary")

                def idle(f):
                    ev = (f.get("event") or {}).get("ev") if f.get("type") == "event" else None
                    started.append(ev == "turn_started")
                    return ev == "idle" and any(started)

                s.submit("Show me the environment.")
                s.until(idle, 180)
                history, events, frames = s.messages(), s.events, s.frames
                own = prov.count({"system": "A probe.", "messages": [{"role": "user", "content": "x"}], "tools": []})
            finally:
                iso.stop()
                sent = tap.take()
                run.close(tap, guard)
            files = {str(p.relative_to(work)): p.read_bytes() for p in work.rglob("*") if p.is_file()}
        secrets = {"the machine token": MACHINE, "the access token": ACCESS, "the run's token": relay.token}
        # The provider authenticated: on the broker's token, fetched through the relay on the machine token.
        posts = [x for x in model.seen if x["body"] is not None]
        self.assertGreaterEqual(len([x for x in posts if x["route"] == "/v1/messages"]), 2, [x["route"] for x in model.seen])
        self.assertTrue(all(x["access"] for x in model.seen), "every request the model got bore the access token")
        self.assertEqual(own, 11)
        self.assertTrue(fb.seen and all(x["machine"] for x in fb.seen), "the broker saw only the machine token")
        self.assertIn("/token", fb.routes())
        first = next(x["body"] for x in posts if x["route"] == "/v1/messages")
        self.assertEqual(first["system"][0]["text"], run.providers.IDENTITY, "an OAuth request")
        # The tool ran, in the session's own environment.
        out = json.dumps(history)
        self.assertIn("B5-ENV-BEGIN", out)
        self.assertIn(f"HOME={iso.home}", out)
        self.assertIn(f"SYNAPS_RUNTIME_DIR={iso.run_dir}", out)
        # And nothing of a credential is anywhere the run wrote or sent.
        where = {"the tool's output (history)": out, "the session's events": json.dumps(events), "the session's frames": json.dumps(frames),
                 "the requests the tap recorded": json.dumps(sent), "the requests the model got": json.dumps(posts),
                 "the relay's log": json.dumps(relay.log), "the guard's readings": json.dumps(guard.reads)}
        # A failure names what leaked and where, never the value or the text around it.
        for what, text in where.items():
            for name, value in secrets.items():
                self.assertFalse(value in text, f"{name} is in {what}")
        for name in self.SECRET_NAMES:
            self.assertFalse(f"{name}=" in out, f"the tool's environment has {name}")
        self.assertTrue(any(k.startswith("home/.synaps-cli/") for k in files), sorted(files)[:20])
        for path, raw in files.items():
            for name, value in secrets.items():
                self.assertFalse(value.encode() in raw, f"{name} is in {path}")
