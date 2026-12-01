"""A broker run's credential boundary and its account's headroom (b5/broker.py,
daemon.py's "The tools' environment" and "The sandbox", run.py's
`upstream`; review #14 round 6, R6-1 and R6-2, and round 7, R7-1 to R7-5),
offline: a fake broker and a fake daemon socket, every credential a
sentinel (fakes.py). `Sandbox` makes a real sandbox where bwrap can;
`Engine` drives the real engine, when `B5_SYNAPS` names a synaps binary
(bella's gate), else it is skipped."""

import argparse
import contextlib
import http.client
import io
import json
import os
import shutil
import socket
import subprocess
import sys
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
from b5 import broker, count, daemon, desk, providers, spend
import fakes
from fakes import ACCESS, ACCOUNT, CUT_SECRET, MACHINE, Elsewhere, FakeBroker, snapshot, token_file, window
from wire import Wire

MODEL = "claude-sonnet-5-5"
# The sentinel machine token's file, outside every run's work directory (review #14 round 7, R7-1).
_KEEP = tempfile.TemporaryDirectory(prefix="b5-token-")
TOKEN_FILE = token_file(_KEEP.name)


def setUpModule():
    # No test here reaches a provider: one that doesn't name its fake gets a closed loopback port, never the internet.
    patch = unittest.mock.patch.object(providers, "ANTHROPIC", "http://127.0.0.1:9")
    patch.start()
    unittest.addModuleCleanup(patch.stop)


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


class _NoFollow(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *a, **k):
        return None


_CLIENT = urllib.request.build_opener(_NoFollow)  # the tests' own client follows nothing, so what it sees is the hop's


def call(url, token=None, data=None, timeout=10, headers=None):
    """`(status, body bytes, headers)` of one request, never following a redirect."""
    h = dict(headers or {}, **({"authorization": f"Bearer {token}"} if token else {}))
    r = urllib.request.Request(url, data=data, method="POST" if data is not None else "GET", headers=h)
    try:
        with _CLIENT.open(r, timeout=timeout) as resp:
            return resp.status, resp.read(), dict(resp.headers.items())
    except urllib.error.HTTPError as e:
        with e:
            return e.code, e.read(), dict(e.headers.items())


class Redirects(unittest.TestCase):
    """Review #14 round 7, R7-2: no hop that bears a credential follows a
    redirect. The relay (the machine token), a real run's broker client and
    provider calls (the run's token, an access token, a key) and the tap
    (the daemon's bearer) each get a 3xx from upstream: whatever it points
    at, another origin, a route the run doesn't take or another account,
    nothing reaches it, no credential goes anywhere but where it was sent,
    and no `location` is passed on to a client that could follow it."""

    def setUp(self):
        self.fb, self.other = FakeBroker(), Elsewhere()
        self.addCleanup(self.fb.close)
        self.addCleanup(self.other.close)

    def targets(self, route):
        return {"another origin": f"{self.other.url}{route}?provider=anthropic&account={ACCOUNT}",
                "a route the run doesn't take": f"{self.fb.url}/admin",
                "another account": f"{self.fb.url}{route}?provider=anthropic&account=default"}

    def test_a_brokers_answer_cut_short_is_the_relays_502(self):
        # Review #14 round 9, R9-2, at the relay: the broker's answer cut short (a token's or an error's, by its length or in a
        # chunk) is a 502 naming that, logged, never a connection dropped unanswered; the body isn't passed on.
        relay = broker.Relay(self.fb.url, MACHINE, ACCOUNT)
        self.addCleanup(relay.close)
        for status in (200, 500, 401):
            for how in ("length", "chunked"):
                self.fb.token_reply = ("cut", how, status)
                got = outcome(lambda: call(f"{relay.url}/token?provider=anthropic&account={ACCOUNT}", relay.token))
                self.assertEqual(got[:2] if isinstance(got, tuple) else got,
                                 (502, json.dumps({"error": "relay: the broker's answer was cut short or broken (IncompleteRead)"}).encode()),
                                 (status, how))
                self.assertEqual(relay.log[-1], {"method": "GET", "route": "/token", "status": 502}, (status, how))

    def test_the_relay_answers_a_brokers_redirect_with_a_502_and_follows_nothing(self):
        relay = broker.Relay(self.fb.url, MACHINE, ACCOUNT)
        self.addCleanup(relay.close)
        for route in relay.ROUTES:
            for code in (301, 302, 303, 307, 308):
                for what, where in self.targets(route).items():
                    self.fb.redirect = {route: (code, where)}
                    before = len(self.fb.seen)
                    status, body, headers = call(f"{relay.url}{route}?provider=anthropic&account={ACCOUNT}", relay.token)
                    self.assertEqual(status, 502, (route, code, what))
                    self.assertNotIn("location", {k.lower() for k in headers}, (route, code, what))
                    self.assertNotIn(where.encode(), body)
                    self.assertEqual([(s["route"], s["query"].get("account")) for s in self.fb.seen[before:]], [(route, [ACCOUNT])],
                                     f"the broker saw the run's request alone ({route}, {code}, {what})")
        self.assertEqual(self.other.seen, [], "nothing reached the other origin")
        self.assertEqual({r["status"] for r in relay.log}, {502})

    def test_a_real_runs_broker_client_refuses_a_redirect(self):
        self.fb.redirect = {"/token": (302, self.targets("/token")["another origin"])}
        with self.assertRaisesRegex(RuntimeError, "HTTP 302"):
            providers.Broker(self.fb.url, MACHINE, ACCOUNT).get()
        self.assertEqual(self.other.seen, [])

    def test_a_provider_call_refuses_a_redirect_by_key_or_by_token(self):
        body = {"messages": [{"role": "user", "content": "x"}], "tools": []}
        slept = []
        by_token = providers.Anthropic(MODEL, None, base=self.fb.url,
                                       broker=providers.Broker(self.fb.url, MACHINE, ACCOUNT, sleep=slept.append))
        by_key = providers.Anthropic(MODEL, "sentinel-api-key-91c2", base=self.fb.url)
        for code in (301, 302, 303):
            self.fb.redirect = {"/v1/messages/count_tokens": (code, f"{self.other.url}/v1/messages/count_tokens")}
            for prov in (by_token, by_key):
                with self.assertRaisesRegex(RuntimeError, f"HTTP {code}"):
                    prov.count(body)
        self.assertEqual(self.other.seen, [], "no bearer or key went to the other origin")
        self.assertEqual([s for s in slept if s > providers.Broker.PACE], [], "a refused redirect is never waited out, nor tried again")

    def test_the_tap_answers_a_providers_redirect_with_a_502_and_passes_no_location(self):
        tap = providers.Tap(self.fb.url)
        self.addCleanup(tap.close)
        for code in (301, 302, 303, 307, 308):
            self.fb.redirect = {"/v1/messages": (code, f"{self.other.url}/v1/messages")}
            status, body, headers = call(f"{tap.url}/v1/messages", ACCESS, data=b"{}", headers={"content-type": "application/json"})
            self.assertEqual(status, 502, code)
            self.assertNotIn("location", {k.lower() for k in headers}, code)
            self.assertNotIn(self.other.url.encode(), body)
        self.assertEqual(self.other.seen, [], "the daemon's bearer went nowhere else")


def one_response(s):
    """One HTTP response off socket `s` (its head and content-length body), b"" at EOF."""
    raw = b""
    while b"\r\n\r\n" not in raw:
        chunk = s.recv(65536)
        if not chunk:
            return raw
        raw += chunk
    head, _, body = raw.partition(b"\r\n\r\n")
    n = next((int(ln.split(b":", 1)[1]) for ln in head.split(b"\r\n") if ln.lower().startswith(b"content-length:")), 0)
    while len(body) < n:
        chunk = s.recv(65536)
        if not chunk:
            break
        body += chunk
    return head + b"\r\n\r\n" + body


def rest(s, wait=3):
    """Whatever socket `s` gives until it closes or `wait` seconds pass; a reset is the end."""
    s.settimeout(wait)
    got = b""
    try:
        while True:
            chunk = s.recv(65536)
            if not chunk:
                return got
            got += chunk
    except (TimeoutError, OSError):
        return got


class Revocation(unittest.TestCase):
    """Review #14 round 7, R7-3: `Relay.close()` revokes the run's token
    before it stops, so nothing is relayed after it, on a connection
    accepted before it too (one already used, one with no request yet);
    an answer in flight when it closes is dropped, never delivered; and the
    relay keeps no connection alive past one reply."""

    def setUp(self):
        self.fb = FakeBroker()
        self.relay = broker.Relay(self.fb.url, MACHINE, ACCOUNT)
        self.addCleanup(self.fb.close)
        self.addCleanup(self.relay.close)
        self.path = f"/token?provider=anthropic&account={ACCOUNT}"

    def request(self):
        return (f"GET {self.path} HTTP/1.1\r\nHost: relay\r\nAuthorization: Bearer {self.relay.token}\r\n"
                "Connection: keep-alive\r\n\r\n").encode()

    def connect(self):
        s = socket.create_connection(self.relay.server.server_address, timeout=10)
        self.addCleanup(s.close)
        return s

    def test_once_closed_its_token_is_refused_and_the_machine_token_let_go(self):
        self.relay.close()
        self.assertEqual(self.relay.refuses("GET", self.path, f"Bearer {self.relay.token}"), (401, "the relay is closed"))
        self.assertIsNone(self.relay._machine)

    def test_a_connection_accepted_before_close_with_no_request_yet_gets_nothing_after(self):
        s = self.connect()
        time.sleep(0.3)  # accepted: its handler waits on the request
        self.relay.close()
        try:
            s.sendall(self.request())
        except OSError:
            pass
        got = rest(s)
        self.assertNotIn(ACCESS.encode(), got)
        self.assertEqual(self.fb.routes(), [], "no upstream call after close")

    def test_a_connection_used_before_close_gets_nothing_after(self):
        s = self.connect()
        s.sendall(self.request())
        self.assertIn(ACCESS.encode(), one_response(s))
        self.relay.close()
        try:
            s.sendall(self.request())
        except OSError:
            pass
        self.assertNotIn(ACCESS.encode(), rest(s))
        self.assertEqual(self.fb.routes(), ["/token"], "no upstream call after close")

    def test_an_answer_in_flight_at_close_is_dropped(self):
        for drain, want in ((5.0, 401), (0.3, None)):  # answered within the drain: a 401; past it: the connection cut
            fb = FakeBroker()
            self.addCleanup(fb.close)
            with unittest.mock.patch.object(broker.Relay, "DRAIN_S", drain, create=True):
                relay = broker.Relay(fb.url, MACHINE, ACCOUNT)
                fb.hold, out = threading.Event(), {}

                def ask():
                    try:
                        out["r"] = call(relay.url + self.path, relay.token, timeout=30)
                    except (urllib.error.URLError, OSError) as e:
                        out["r"] = (None, repr(e).encode(), {})

                asking = threading.Thread(target=ask)
                asking.start()
                self.assertTrue(fb.held.wait(10), "the broker has the request")
                closing = threading.Thread(target=relay.close)
                closing.start()
                time.sleep(0.6 if want is None else 0.3)  # revoked; past the short drain, the connection is cut
                fb.hold.set()
                asking.join(30)
                closing.join(30)
            status, body, _ = out["r"]
            self.assertEqual(status, want, body)
            self.assertNotIn(ACCESS.encode(), body)
            self.assertFalse(closing.is_alive(), "close returned")

    def test_it_keeps_no_connection_alive_past_one_reply(self):
        s = self.connect()
        s.sendall(self.request() + self.request())  # two, pipelined, on one connection
        got = rest(s, wait=5)
        self.assertEqual(got.count(b"HTTP/1.1 200"), 1, got[:300])
        self.assertIn(b"connection: close", got.lower())
        self.assertEqual(self.fb.routes(), ["/token"])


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

    @unittest.skipUnless(hasattr(socket, "AF_UNIX") and hasattr(socket, "SO_PEERCRED"),
                         "the daemon's wire is a Unix socket, its listener checked by SO_PEERCRED (daemon.py's `connect`)")
    def test_every_session_hello_carries_it_never_null(self):
        with tempfile.TemporaryDirectory() as tmp:
            iso = self.iso(tmp)
            d = _Daemon(tmp, pid=4242)
            self.addCleanup(d.srv.close)
            iso.sock, iso.daemon, iso.version = d.path, type("P", (), {"pid": 4242, "poll": lambda self: None})(), "0.12.0"
            iso.pid = 4242  # the pid the daemon names itself by, its sandbox's (daemon.py's `inner_pid`)
            iso.host_pid = os.getpid()  # its listener's, out here: this process's (`connect` checks it)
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
        reuse = unittest.mock.patch.object(broker, "REUSE_MS", 0)  # every check reads (round 14's reuse off: Pacing tests it)
        reuse.start()
        self.addCleanup(reuse.stop)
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

    def test_a_malformed_reading_refuses_beside_a_healthy_account_window(self):
        # Review #14 round 7, R7-4: the snapshot's structure and every window
        # it supplies are validated before any is selected (b5/broker.py's
        # "Headroom"). Each case beside a healthy account window, and each
        # where the old reading saw headroom: a window it couldn't classify,
        # or a number it took on trust.
        ok = window()

        def crit(**over):  # a binding limit, used up: what an unclassifiable scope hid
            return {**window("seven_day_opus", 99.0, severity="critical", limit_reached=True), **over}

        def feat(drop=(), **over):  # a well-formed feature's limit, which the run's verdict ignores, but for what's malformed in it
            return {k: v for k, v in {**window("seven_day_oauth_apps", 14.0, "feature"), **over}.items() if k not in drop}

        windows = {
            "a critical window with no scope": [ok, {k: v for k, v in crit().items() if k != "scope"}],
            "a critical window with an empty scope": [ok, crit(scope={})],
            "a critical window with a null scope": [ok, crit(scope=None)],
            "a critical window of no known kind of scope": [ok, crit(scope={"kind": "organization"})],
            "a critical model window that names no model": [ok, crit(scope={"kind": "model"})],
            "a critical model window whose model isn't a string": [ok, crit(scope={"kind": "model", "model": 5})],
            "a critical feature window that names no feature": [ok, crit(scope={"kind": "feature"})],
            "a window that isn't an object": [ok, "seven_day_opus"],
            "a null window": [ok, None],
            "a window with no id": [ok, feat(drop=("id",))],
            "a window whose id isn't a string": [ok, feat(id=7)],
            "a window with no used_percent": [ok, feat(drop=("used_percent",))],
            "a used_percent that isn't an object": [ok, feat(used_percent=14)],
            "a used_percent of no known state": [ok, feat(used_percent={"state": "full", "percent": 14})],
            "an unknown percent with no reason": [ok, feat(used_percent={"state": "unknown"})],
            "a percent that is a string": [ok, feat(used_percent={"state": "valid", "percent": "14"})],
            "a percent that is a flag": [ok, feat(used_percent={"state": "valid", "percent": True})],
            "an account percent that is NaN": [window(percent=float("nan"))],
            "an account percent that is infinite": [window(percent=float("inf"))],
            "an account percent below 0": [window(percent=-5.0)],
            "a feature's percent over 100": [ok, window("seven_day_oauth_apps", 150.0, "feature")],
            "another model's percent of minus infinity": [ok, window("seven_day_fable", float("-inf"), "model", "fable")],
            "a window's limit_reached that isn't a flag": [ok, feat(limit_reached="yes")],
            "a limit_status that isn't an object": [ok, feat(limit_status="critical")],
            "a severity that isn't a string": [ok, feat(limit_status={"severity": 3})],
        }
        snapshots = {
            "windows that aren't a list": dict(snapshot(), windows={"seven_day": ok}),
            "no windows": {k: v for k, v in snapshot().items() if k != "windows"},
            "a model_availability that isn't a list": dict(snapshot(), model_availability={"sonnet": "available"}),
            "no model_availability": {k: v for k, v in snapshot().items() if k != "model_availability"},
            "an availability entry that isn't an object": dict(snapshot(), model_availability=["sonnet"]),
            "an availability entry with no model": dict(snapshot(), model_availability=[{"availability": "exhausted"}]),
            "an availability of no known word": dict(snapshot(), model_availability=[{"model": "sonnet", "availability": "maybe"}]),
            "a schema_version this guard doesn't know": dict(snapshot(), schema_version=2),
            "no schema_version": {k: v for k, v in snapshot().items() if k != "schema_version"},
            "a limit_reached that isn't a flag": dict(snapshot(), limit_reached="no"),
            "a spend_control_reached that isn't a flag": dict(snapshot(), spend_control_reached=1),
        }
        cases = {what: snapshot(windows=ws, observed_at=self.NOW - 1000) for what, ws in windows.items()}
        cases.update({what: dict(s, observed_at=self.NOW - 1000) for what, s in snapshots.items()})
        for what, s in cases.items():
            why = self.why(snap=s)
            self.assertTrue(any(x.startswith("the snapshot is malformed: ") for x in why), (what, why))
            self.assertEqual(broker.summary(200, s, MODEL).get("windows", "absent"), None, what)  # recorded, never parsed

    def test_a_well_formed_reading_with_its_optional_fields_passes(self):
        bare = {k: v for k, v in window().items() if k != "limit_status"}
        for windows in ([bare], [dict(window(), limit_status=None)], [dict(window(), limit_status={})],
                        [dict(window(), limit_status={"severity": None, "name": None, "active": None})], [dict(window(), limit_reached=False)],
                        [window(percent=0)], [window(percent=14)], [window(percent=100.0 - 10.000001)],
                        # well-formed limits of something else: ignored, as before
                        [window(), window("seven_day_oauth_apps", None, "feature")],
                        [window(), dict(window("seven_day_fable", None, "model", "fable"), used_percent={"state": "unknown", "reason": "null"})],
                        [window(), window("limits.weekly_scoped.fable", 100.0, "model", "fable", severity="critical", limit_reached=True)],
                        # fields this guard doesn't read, a newer broker's too
                        [dict(window(), duration_secs=None, reset_at=1_800_000_600_000, used=3.0, limit=20.0, extra={"x": 1})]):
            self.assertEqual(self.why(windows=windows), [], windows)
        for over in ({"spend_control_reached": None}, {"spend_control_reached": False}, {"limit_reached": False}, {"plan": None},
                     {"seat_fingerprint": "abc"}, {"notes": ["parsed_partial"]}, {"credits": None, "banked_resets": None, "identity_prefix": None},
                     {"model_availability": [{"model": "fable", "availability": "exhausted", "used_percent": {"state": "valid", "percent": 100.0},
                                              "reset_at": None, "source": "window"}]}):
            self.assertEqual(self.why(**over), [], over)

    def test_a_reading_whose_json_holds_a_non_number_is_unreadable(self):
        # JSON has no NaN or Infinity; Python's parser takes them unless told not to.
        fb = FakeBroker(usage=lambda: (200, json.dumps(snapshot(windows=[window(percent=float("nan"))])).encode()))
        self.addCleanup(fb.close)
        relay = broker.Relay(fb.url, MACHINE, ACCOUNT)
        g = broker.Guard(relay, MODEL)
        self.addCleanup(g.close)
        with self.assertRaisesRegex(broker.NoHeadroom, r"no usable usage snapshot \(HTTP 200\)"):
            g.check("before the run")


class Pacing(unittest.TestCase):
    """Round 14 (infrastructure, disclosed; eval/evidence/headroom-pacing.md):
    the guard reads the usage endpoint well under its rate limit. The full
    run at dc3154a read it before every run, 21 times in 11 minutes, and
    stopped on the 21st: the endpoint's 429, which the broker answers with
    a 502. A reading with headroom is re-used while its `observed_at` is
    under `REUSE_MS` old (inside `MAX_AGE_MS`, the freshness every reading
    still meets); the preflight and the calibration read afresh. A reading
    the endpoint or the broker may lift (`WAITED_ON`) is read again after
    each of `BACKOFF_S`, for at most `WAIT_S` in all. Nothing else changes:
    a usable reading with no headroom, any other unusable one, or one still
    unusable at the bound refuses, recorded. On a fake broker, a fake clock
    and waits that only move it."""

    T0 = 1_800_000_000.0

    def setUp(self):
        self.now, self.slept, self.script = self.T0, [], []
        self.fb = FakeBroker(usage=self.answer)
        self.addCleanup(self.fb.close)

    def clock(self):
        return self.now

    def sleep(self, s):
        self.slept.append(s)
        self.assertLess(len(self.slept), 40, "the wait never ends")
        self.now += s

    def answer(self):
        """The script's next answer: a status alone, or (200, percent, the reading's age in seconds); a healthy fresh
        reading once it runs out."""
        said = self.script.pop(0) if self.script else (200,)
        status, pct, age = said + (14.0, 0)[len(said) - 1:]
        if status != 200:
            return status, {"error": "broker transport error: usage: usage endpoint rate limited (HTTP 429, retry after 300s)"}
        if pct != pct:  # NaN: a 200 the guard can't read
            return 200, json.dumps(snapshot(windows=[window(percent=pct)], observed_at=int(self.now * 1000))).encode()
        return 200, snapshot(windows=[window(percent=pct)], observed_at=int((self.now - age) * 1000))

    def guard(self, work=None):
        g = broker.Guard(broker.Relay(self.fb.url, MACHINE, ACCOUNT), MODEL, work, clock=self.clock, sleep=self.sleep)
        self.addCleanup(g.close)
        return g

    def reads(self):
        return self.fb.routes().count("/usage/snapshot")

    def test_the_reuse_window_is_inside_the_freshness_rule(self):
        self.assertEqual((broker.REUSE_MS, broker.MAX_AGE_MS), (240_000, 300_000))
        self.assertEqual((broker.WAIT_S, broker.BACKOFF_S, broker.WAITED_ON), (1800, (60, 120, 240, 300), (429, 502, 503, 504)))
        self.assertIs(fakes.REAL_SLEEP, time.sleep, "a run's guard waits for real")  # the suite's never does (fakes.py)

    def test_a_reading_with_headroom_is_reused_while_it_is_young(self):
        with tempfile.TemporaryDirectory() as tmp:
            g = self.guard(Path(tmp))
            first = g.check("before the run")
            self.now += broker.REUSE_MS / 1000 - 1
            again = g.check("before run 0 of 9")
            self.assertEqual(self.reads(), 1, "a young reading is re-used, not read again")
            self.now += 2  # past the window: read again
            third = g.check("before run 1 of 9")
            self.assertEqual(self.reads(), 2)
            fourth = g.check("before run 2 of 9")
            lines = [json.loads(x) for x in Path(tmp, "headroom.jsonl").read_text().splitlines()]
        self.assertEqual(again["reused"], "before the run")
        self.assertEqual({k: v for k, v in again.items() if k not in ("when", "reused")}, {k: v for k, v in first.items() if k != "when"})
        self.assertNotIn("reused", first)
        self.assertNotIn("reused", third)
        self.assertEqual((fourth["reused"], fourth["observed_at"]), ("before run 1 of 9", third["observed_at"]))
        self.assertEqual([(x["when"], x["headroom"], x.get("reused")) for x in lines],
                         [("before the run", True, None), ("before run 0 of 9", True, "before the run"),
                          ("before run 1 of 9", True, None), ("before run 2 of 9", True, "before run 1 of 9")])
        self.assertEqual(lines, g.reads)
        self.assertEqual(self.slept, [])
        for secret in (MACHINE, ACCESS, g.relay.token):
            self.assertNotIn(secret, json.dumps(lines))

    def test_the_window_runs_from_the_readings_observation(self):
        self.script = [(200, 14.0, 200)]  # the broker's reading was observed 200 s before it was read
        g = self.guard()
        g.check("before the run")
        self.now += broker.REUSE_MS / 1000 - 200 - 1
        self.assertEqual(g.check("before run 0 of 9")["reused"], "before the run")
        self.now += 2
        self.assertNotIn("reused", g.check("before run 1 of 9"))
        self.assertEqual(self.reads(), 2)

    def test_the_calibration_reads_afresh(self):
        g = self.guard()
        g.check("before the run")
        self.now += 7
        self.assertNotIn("reused", g.check("before the calibration", fresh=True))
        self.assertEqual(self.reads(), 2)

    def test_a_refusal_is_never_reused_nor_what_it_replaced(self):
        self.script = [(200, 14.0), (200, 95.0)]
        g = self.guard()
        g.check("before the run")
        self.now += 7
        with self.assertRaisesRegex(broker.NoHeadroom, r"before the calibration: window seven_day: 95% used"):
            g.check("before the calibration", fresh=True)
        self.now += 1
        rec = g.check("before run 0 of 9")  # neither the refusal nor the reading before it: read again
        self.assertEqual((self.reads(), rec.get("reused"), rec["windows"]), (3, None, [["seven_day", 14.0, "normal"]]))
        self.script = [(200, 95.0)]
        g = self.guard()
        with self.assertRaises(broker.NoHeadroom):
            g.check("before the run")
        g.check("before run 0 of 9")
        self.assertEqual(self.reads(), 5)

    def test_a_transient_failure_is_waited_out_and_the_run_goes_on(self):
        self.script = [(502,), (429,)]
        with tempfile.TemporaryDirectory() as tmp:
            g = self.guard(Path(tmp))
            rec = g.check("before run 18 of 270")
            lines = [json.loads(x) for x in Path(tmp, "headroom.jsonl").read_text().splitlines()]
        self.assertEqual((rec["headroom"], rec["when"], rec["windows"]), (True, "before run 18 of 270", [["seven_day", 14.0, "normal"]]))
        self.assertEqual(self.slept, [60, 120])
        self.assertEqual(self.reads(), 3)
        self.assertEqual([(x["when"], x["status"], x["headroom"], x.get("wait_s")) for x in lines],
                         [("before run 18 of 270", 502, False, 60), ("before run 18 of 270", 429, False, 120),
                          ("before run 18 of 270", 200, True, None)])
        self.assertEqual(lines[0]["why"], ["no usable usage snapshot (HTTP 502)"])
        self.assertEqual(lines, g.reads)

    def test_only_what_the_endpoint_or_the_broker_may_lift_is_waited(self):
        for status in (429, 502, 503, 504):
            self.slept, self.script = [], [(status,)]
            self.assertTrue(self.guard().check("before run 3 of 9")["headroom"], status)
            self.assertEqual(self.slept, [60], status)
        for status in (500, 400, 401, 403, 404):
            self.slept, self.script, before = [], [(status,)], self.reads()
            g = self.guard()
            with self.assertRaisesRegex(broker.NoHeadroom, rf"before run 3 of 9: no usable usage snapshot \(HTTP {status}\)$"):
                g.check("before run 3 of 9")
            self.assertEqual((self.slept, self.reads() - before, [x.get("wait_s") for x in g.reads]), ([], 1, [None]), status)

    def test_a_reading_still_unusable_at_the_bound_refuses(self):
        self.script = [(502,)] * 39
        with tempfile.TemporaryDirectory() as tmp:
            g = self.guard(Path(tmp))
            with self.assertRaisesRegex(broker.NoHeadroom, r"^account inference2 before run 18 of 270: no usable usage snapshot "
                                                           r"\(HTTP 502\), after 1800 s of waiting \(9 reads\)$"):
                g.check("before run 18 of 270")
            lines = [json.loads(x) for x in Path(tmp, "headroom.jsonl").read_text().splitlines()]
        self.assertEqual(self.slept, [60, 120, 240, 300, 300, 300, 300, 180])
        self.assertEqual((sum(self.slept), self.reads()), (broker.WAIT_S, 9))
        self.assertEqual([(x["status"], x["headroom"], x.get("wait_s")) for x in lines],
                         [(502, False, w) for w in (60, 120, 240, 300, 300, 300, 300, 180, None)])
        self.assertEqual(lines, g.reads)

    def test_a_usable_or_unreadable_answer_during_the_wait_decides_at_once(self):
        after = r", after 60 s of waiting \(2 reads\)$"
        for second, want in (((200, 95.0), r"window seven_day: 95% used, the refusal is at 90%" + after),
                             ((200, float("nan")), r"no usable usage snapshot \(HTTP 200\)" + after),
                             ((200, 14.0, broker.MAX_AGE_MS / 1000 + 1), r"the snapshot is stale \(observed 301 s ago\)" + after),
                             ((500,), r"no usable usage snapshot \(HTTP 500\)" + after)):
            self.slept, self.script, before = [], [(502,), second], self.reads()
            g = self.guard()
            with self.assertRaisesRegex(broker.NoHeadroom, want):
                g.check("before run 3 of 9")
            self.assertEqual((self.slept, self.reads() - before), ([60], 2), second)
            self.assertEqual([x.get("wait_s") for x in g.reads], [60, None], second)

    def test_the_full_runs_schedule_reads_four_times_not_twenty_one(self):
        # The dc3154a run's checks, in seconds from its preflight (its headroom.jsonl's observed_at): the preflight, the
        # calibration, then before runs 0 to 18 (the 21st, at run 17's end, met the 502). Each reading observed as it is read.
        at = [0.0, 7.8, 198.8, 219.9, 241.0, 270.2, 300.2, 327.0, 355.5, 369.5, 389.5, 408.6, 429.4, 463.5, 498.0, 535.4,
              574.6, 595.3, 618.2, 636.0, 654.2]
        g = self.guard()
        read_at = []
        for i, t in enumerate(at):
            self.now = self.T0 + t
            before = self.reads()
            g.check("before the run" if i == 0 else "before the calibration" if i == 1 else f"before run {i - 2} of 270", fresh=i == 1)
            if self.reads() > before:
                read_at.append(t)
        self.assertEqual(read_at, [0.0, 7.8, 270.2, 535.4])
        self.assertLessEqual(max(sum(1 for u in read_at if t <= u < t + 300) for t in read_at), 3)


def real_argv(tmp):
    return ["--provider", "anthropic", "--synaps", "/nonexistent/synaps", "--model", MODEL, "--budget-usd", "100",
            "--approved", f"{MODEL}@100", "--desk", "/x", "--auth", "broker", "--broker-account", ACCOUNT,
            "--machine-token-file", TOKEN_FILE, "--allow-real-run-on-broker", "--work", tmp]


def pilot_argv(tmp):
    return ["--pilot", "--provider", "anthropic", "--synaps", "/nonexistent/synaps", "--model", MODEL, "--budget-usd", "10",
            "--approved", f"pilot:{MODEL}@10", "--auth", "broker", "--broker-account", ACCOUNT, "--machine-token-file", TOKEN_FILE,
            "--work", tmp]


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

    MALFORMED = {
        "a critical window with no scope beside a healthy one":
            lambda: (200, snapshot(windows=[window(), {k: v for k, v in window("seven_day_opus", 99.0, severity="critical").items() if k != "scope"}])),
        "a malformed window beside a healthy one": lambda: (200, snapshot(windows=[window(), "seven_day_opus"])),
        "an unsupported structure": lambda: (200, dict(snapshot(), windows={"seven_day": window()})),
        "a percent out of range": lambda: (200, snapshot(windows=[window(), window("seven_day_oauth_apps", 150.0, "feature")])),
        "a NaN percent, in the JSON": lambda: (200, json.dumps(snapshot(windows=[window(percent=float("nan"))])).encode()),
    }

    def test_a_malformed_reading_is_refused_before_anything_starts(self):
        # Review #14 round 7, R7-4, on the public path: refused before the
        # desk, the daemon or the calibration, never a token, the reason
        # recorded, nonsecret.
        for argv_of in (real_argv, pilot_argv):
            for name, usage in self.MALFORMED.items():
                (what, msg), lines, fb = self.main(argv_of, usage)
                self.assertEqual(what, "refused", (argv_of.__name__, name, msg))
                self.assertRegex(msg, r"^nothing ran, nothing was spent: account inference2 before the run: "
                                      r"(the snapshot is malformed: |no usable usage snapshot \(HTTP 200\))", name)
                self.assertEqual(fb.routes(), ["/usage/snapshot"], (argv_of.__name__, name))
                self.assertEqual([(x["when"], x["headroom"]) for x in lines], [("before the run", False)])
                self.assertTrue(lines[0]["why"], name)
                self.assertNotIn(MACHINE, json.dumps(lines))

    def test_a_run_or_pilot_with_headroom_goes_on(self):
        for argv_of, next_step in ((real_argv, "the daemon"), (pilot_argv, "the daemon")):  # its mounts checked first (R8-2)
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


class ReportCounting(unittest.TestCase):
    """Review #14 round 7, R7-5: a real run's report counts through the
    relay, so the relay outlives the daemon until the report is written and
    is revoked after, whatever happened (run.py's `real`). On the public
    path (`run.main`), a fake broker and provider, and the real endpoint
    counter: the run records an on-arm turn with a block call the counter
    hasn't counted; every token the broker vends lives a second, so each
    count renews it, and the report's first count is refused (a 401). On a
    run that completes, and on one a late headroom or budget stop ends, the
    report is written, its counts made, the stop recorded, and the relay
    revoked only after its last use. If the counting fails for good, the
    report is still written, its rows unattributed and ineligible, the
    reason named, and the relay revoked all the same."""

    TOOLS = [{"name": "cards_block", "description": "A block.", "input_schema": {"type": "object"}}]

    def main(self, ending, refuse_counts=1, fail_report=False):
        fb = FakeBroker()
        self.addCleanup(fb.close)
        fb.ttl_ms = 1000
        made, at = [], {"slept": []}

        class Quick(providers.Broker):  # the run's own broker client, its waits recorded, never slept
            def __init__(self, *a, **k):
                super().__init__(*a, **{**k, "sleep": at["slept"].append})

        class Relay(broker.Relay):
            def __init__(self, *a, **k):
                super().__init__(*a, **k)
                made.append(self)

            def close(self):
                if "close" not in at:
                    at["close"] = (len(fb.seen), Path(tmp, "report.json").exists())
                super().close()

        class Desk(desk.StandIn):
            def __init__(self):
                super().__init__()
                self.hello()

        class Iso:
            def __init__(self, *a, **k):
                at["hide"] = k.get("hide")

            def install(self):
                return self

            def start(self):
                return self

            def stop(self):
                at["stop"] = len(fb.seen)
                fb.refuse_counts = refuse_counts  # from here on, the report's counting
                return {"head": "abc1234", "daemon_exit": 0, "runtime_dir_left": False}

        def run_all(a, tasks, iso, model_id, the_desk, work, records, **k):
            w = Wire().start()
            w.results(w.round([("cards_block", {"ops": [{"op": "put", "id": "b5-report-count", "kind": "note", "text": "never counted yet"}]})]))
            w.round(text="Done.")
            records.append({"task": tasks[0]["id"], "category": tasks[0].get("category"), "arm": "on", "repeat": 1, "events": w.done().events,
                            "fold": {"lines": []}, "judge": {"pass": True}, "steps": [], "sent": [], "requests": [], **k["stamp"]})
            if ending == "completed":
                return {}  # no first request to control (the definition's own tests are `FinalCounts`')
            raise ending

        with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(io.StringIO()), \
                unittest.mock.patch.dict(run.os.environ, fb.env()), \
                unittest.mock.patch.object(run.providers, "ANTHROPIC", fb.url), \
                unittest.mock.patch.object(run.broker, "Relay", Relay), \
                unittest.mock.patch.object(run.providers, "Broker", Quick), \
                unittest.mock.patch.object(run.desk, "for_real_run", lambda d: Desk()), \
                unittest.mock.patch.object(run.desk, "Process", lambda cmd: None), \
                unittest.mock.patch.object(run.daemon, "Isolated", Iso), \
                unittest.mock.patch.object(run, "_block_tools", lambda iso: self.TOOLS), \
                unittest.mock.patch.object(run.calibrate, "endpoint", lambda calls, tools, count: (7.0, {})), \
                unittest.mock.patch.object(run.calibrate, "output_control", lambda *a: None), \
                unittest.mock.patch.object(run.count.Endpoint, "why_not", lambda self: ["a test's calibration"]), \
                unittest.mock.patch.object(run, "run_all", run_all), \
                unittest.mock.patch.object(run.report, "markdown", (lambda rep: 1 / 0) if fail_report else run.report.markdown):
            raised = None
            try:
                run.main(real_argv(tmp))
            except ZeroDivisionError as e:
                raised = e
            rep = json.loads(Path(tmp, "report.json").read_text()) if Path(tmp, "report.json").exists() else None
        return rep, fb, made, at, raised

    ENDINGS = {"completed": "completed",
               "a late headroom stop": broker.NoHeadroom("account inference2 before run 2 of 90: window seven_day: 95% used"),
               "a late budget stop": spend.OverBudget("spent $99.10 of $100")}

    def test_the_report_counts_through_the_relay_then_revokes_it(self):
        for name, ending in self.ENDINGS.items():
            rep, fb, (relay,), at, _ = self.main(ending)
            self.assertIsNotNone(rep, f"{name}: report.json was written")
            after = fb.seen[at["stop"]:]
            self.assertIn("/token", [s["route"] for s in after], f"{name}: the report renewed its token")
            counts = [s for s in after if s["route"].endswith("/count_tokens")]
            self.assertTrue(counts and all(s["access"] for s in counts), name)
            (row,) = [r for r in rep["turn_rows"] if r["arm"] == "on"]
            self.assertEqual(row["attributed"]["block_calls"], 1, f"{name}: the block call was counted, through the relay")
            self.assertEqual(rep["meta"]["counter"]["kind"], "endpoint", name)
            self.assertEqual(at["close"], (len(fb.seen), True), f"{name}: the relay was revoked after the report, its last use")
            self.assertTrue(relay.closed, name)
            self.assertEqual(at["hide"], [TOKEN_FILE], f"{name}: the sandbox hides the machine token's file (R7-1)")
            if ending != "completed":
                self.assertTrue(rep["meta"]["stopped"].startswith(("no headroom: ", "over budget: ")), name)
                self.assertFalse(rep["eligible_for_b6"], name)
            relay_seen = rep["meta"]["daemon"]["relay"]
            self.assertGreaterEqual(relay_seen.get("GET /token 200", 0), 2, f"{name}: the record counts the report's fetches too")

    def test_a_count_that_fails_for_good_still_leaves_a_report_and_revokes_the_relay(self):
        for name, ending in self.ENDINGS.items():
            rep, fb, (relay,), at, _ = self.main(ending, refuse_counts=10 ** 6)
            self.assertIsNotNone(rep, f"{name}: report.json was written")
            (row,) = [r for r in rep["turn_rows"] if r["arm"] == "on"]
            self.assertIsNone(row["attributed"], name)
            self.assertEqual(rep["meta"]["counter"]["kind"], "none", name)
            self.assertFalse(rep["eligible_for_b6"], name)
            self.assertTrue(any("the report's counting failed" in w for w in rep["not_eligible_because"]), (name, rep["not_eligible_because"]))
            if ending != "completed":
                self.assertTrue(rep["meta"]["stopped"], name)
            self.assertEqual(at["close"], (len(fb.seen), True), name)
            self.assertTrue(relay.closed, name)
            self.assertEqual([s for s in at["slept"] if s > providers.Broker.PACE], [], f"{name}: a 401 after a renewal is never waited out")
            for secret in (MACHINE, ACCESS, relay.token):
                self.assertNotIn(secret, json.dumps(rep), name)

    def test_the_relay_is_revoked_when_the_report_itself_fails(self):
        rep, fb, (relay,), at, raised = self.main("completed", fail_report=True)
        self.assertIsInstance(raised, ZeroDivisionError)
        self.assertTrue(relay.closed)
        self.assertEqual(at["close"][0], len(fb.seen))


def outcome(f):
    """What `f()` gives, or what it raised (its type, and a refusal's
    message): so a test compares outcomes, and a crash fails it as a
    wrong answer would."""
    try:
        return f()
    except (RuntimeError, ValueError, SystemExit, broker.NoHeadroom) as e:
        return f"refused: {e}"
    except Exception as e:
        return f"raised {type(e).__name__}"


class Teardown(unittest.TestCase):
    """Review #14 round 9, R9-3, at the public entry points (`run.main`: a
    real run and the pilot, on a fake broker): the run makes a record,
    then the daemon's graceful stop fails. The teardown goes on: the tap
    and the desk are closed, the relay revoked after its last use (a real
    run's report's), and the report is written, both files, the record in it, and not
    eligible, the failure named; the exit is a failure's. Two ways: the
    real `Isolated.stop` on a daemon that never answers its stop and
    ignores SIGTERM (a stand-in process, `fakes.stand_in`; Linux), and a
    stop that raises (run.py's `teardown`)."""

    TOOLS = [{"name": "cards_block", "description": "A block.", "input_schema": {"type": "object"}}]

    def main(self, argv_of, how):
        fb = FakeBroker()
        self.addCleanup(fb.close)
        made, at, procs = [], {"closed": []}, []
        reported = "pilot.json" if argv_of is pilot_argv else "report.json"

        class Relay(broker.Relay):
            def __init__(self, *a, **k):
                super().__init__(*a, **k)
                made.append(self)

            def close(self):
                if "close" not in at:
                    at["close"] = (len(fb.seen), Path(tmp, reported).exists())
                super().close()

        class Desk(desk.StandIn):
            def __init__(self):
                super().__init__()
                self.hello()

            def close(self):
                at["closed"].append("desk")

        tap_close = providers.Tap.close

        def close_tap(tap):
            at["closed"].append("tap")
            tap_close(tap)
            if how == "a close raises":
                raise RuntimeError("b5: the tap's server broke")

        class Live(daemon.Isolated):  # the real `stop`, on a stand-in that never answers its stop and ignores SIGTERM
            CONTROL_TIMEOUT, STOP_WAITS = 0.5, (0.5, 0.5, 5)

            def install(self):
                self.run_dir = Path(tempfile.mkdtemp(prefix="b5-", dir="/tmp"))
                return self

            def start(self):
                procs.append(fakes.stand_in(self, Path(tmp, "d"), silent=True, ignore_term=True))
                return self

        class Raises:
            def __init__(self, *a, **k):
                pass

            def install(self):
                return self

            def start(self):
                return self

            def stop(self):
                if how == "a close raises":
                    return {"head": "abc1234", "daemon_exit": 0, "runtime_dir_left": False, "teardown_failed": []}
                raise RuntimeError("the stop's sandbox can't be launched: bwrap: No such file or directory")

        def run_all(a, tasks, iso, model_id, the_desk, work, records, **k):
            w = Wire().start()
            w.round(text="Done.")
            records.append({"task": tasks[0]["id"], "category": "coding", "arm": "off", "repeat": 1, "events": w.done().events,
                            "fold": {"lines": []}, "judge": {"pass": True}, "steps": [], "sent": [], "requests": [], **k["stamp"]})
            return {}

        with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(io.StringIO()), \
                unittest.mock.patch.dict(run.os.environ, fb.env()), \
                unittest.mock.patch.object(run.providers, "ANTHROPIC", fb.url), \
                unittest.mock.patch.object(run.broker, "Relay", Relay), \
                unittest.mock.patch.object(run.providers.Tap, "close", close_tap), \
                unittest.mock.patch.object(run.desk, "for_real_run", lambda d: Desk()), \
                unittest.mock.patch.object(run.desk, "StandIn", Desk), \
                unittest.mock.patch.object(run.desk, "Process", lambda cmd: None), \
                unittest.mock.patch.object(run.daemon, "Isolated", Live if how == "never answers" else Raises), \
                unittest.mock.patch.object(run, "_block_tools", lambda iso: self.TOOLS), \
                unittest.mock.patch.object(run.calibrate, "endpoint", lambda calls, tools, count: (7.0, {})), \
                unittest.mock.patch.object(run.calibrate, "output_control", lambda *a: None), \
                unittest.mock.patch.object(run.count.Endpoint, "why_not", lambda self: ["a test's calibration"]), \
                unittest.mock.patch.object(run, "run_all", run_all):
            try:
                got = run.main(argv_of(tmp))
            except BaseException as e:  # a crash is an answer too: the test says it's the wrong one
                got = f"raised {type(e).__name__}: {e}"
            for proc in procs:
                self.addCleanup(proc.kill)
            out = {name: (json.loads(Path(tmp, name).read_text()) if name.endswith(".json") else True) if Path(tmp, name).exists() else None
                   for name in (reported, reported.replace(".json", ".md"))}
        return got, out, made, at, fb, procs

    def test_a_refusal_as_the_run_is_made_still_closes_the_tap_and_revokes_the_relay(self):
        # Partly made (R9-3): the daemon refused (its mounts: R8-2), or a real run's desk refused, and nothing made is left
        # open: the tap closed, the relay revoked, the refused desk's adapter closed.
        for argv_of, refused, tap_breaks in ((real_argv, "the daemon", False), (pilot_argv, "the daemon", False), (real_argv, "the desk", False),
                                             (pilot_argv, "the daemon", True)):
            name = f"{'pilot' if argv_of is pilot_argv else 'real'}, {refused} refused" + (", the tap's close raising" if tap_breaks else "")
            fb = FakeBroker()
            self.addCleanup(fb.close)
            made, closed = [], []

            class Relay(broker.Relay):
                def __init__(self, *a, **k):
                    super().__init__(*a, **k)
                    made.append(self)

            class Adapter:
                def __init__(self, cmd):
                    pass

                def close(self):
                    closed.append("the adapter")

            def isolated(*a, **k):
                if refused == "the daemon":
                    raise RuntimeError("the sandbox can't bind /b5: it would show /b5/token")
                return object()

            def for_real_run(d):
                raise RuntimeError("a real run takes synaps-desk's D6b through the seam; this desk is 'stand-in'")

            tap_close = providers.Tap.close

            def close_tap(tap, tap_breaks=tap_breaks):
                closed.append("the tap")
                tap_close(tap)
                if tap_breaks:
                    raise OSError("b5: the tap's server broke")

            with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(io.StringIO()), \
                    unittest.mock.patch.dict(run.os.environ, fb.env()), \
                    unittest.mock.patch.object(run.providers, "ANTHROPIC", fb.url), \
                    unittest.mock.patch.object(run.broker, "Relay", Relay), \
                    unittest.mock.patch.object(run.providers.Tap, "close", close_tap), \
                    unittest.mock.patch.object(run.desk, "Process", Adapter), \
                    unittest.mock.patch.object(run.desk, "for_real_run", for_real_run), \
                    unittest.mock.patch.object(run.daemon, "Isolated", isolated):
                got = outcome(lambda: run.main(argv_of(tmp)))
            self.assertTrue(str(got).startswith(("refused: the sandbox can't bind", "refused: a real run takes synaps-desk's", "raised OSError")),
                            (name, got))
            self.assertEqual(sorted(closed), ["the adapter", "the tap"] if refused == "the desk" else ["the tap"], name)
            self.assertTrue(made and made[0].closed, f"{name}: the relay revoked")

    def test_a_failed_stop_after_a_completed_record_leaves_the_report_and_closes_everything(self):
        hows = ["raises", "a close raises"] + (["never answers"] if sys.platform.startswith("linux") and hasattr(socket, "SO_PEERCRED") else [])
        for argv_of in (real_argv, pilot_argv):
            for how in hows:
                name = f"{'pilot' if argv_of is pilot_argv else 'real'}, a stop that {how}"
                got, out, made, at, fb, procs = self.main(argv_of, how)
                rep = out["pilot.json" if argv_of is pilot_argv else "report.json"]
                self.assertEqual(got, 1, f"{name}: a failure's exit")
                self.assertIsNotNone(rep, f"{name}: the report was written")
                self.assertTrue(out["pilot.md" if argv_of is pilot_argv else "report.md"], f"{name}: both files")
                rows = rep["tasks"] if argv_of is pilot_argv else rep["turn_rows"]
                self.assertEqual(len(rows), 1, f"{name}: the record is in it")
                self.assertFalse(rep["eligible_for_b6"], name)
                failed = rep["meta"]["daemon"]["teardown_failed"]
                if how == "raises":
                    self.assertEqual(failed, ["the daemon's stop: RuntimeError: the stop's sandbox can't be launched: bwrap: No such file or directory"], name)
                elif how == "a close raises":
                    self.assertEqual(failed, ["the tap's close: RuntimeError: b5: the tap's server broke"], name)
                else:
                    self.assertEqual(failed[:2], ["the stop: RuntimeError: the daemon didn't answer shutdown in 0.5s",
                                                  "the daemon's sandbox didn't end after its stop: SIGKILL"], name)
                    self.assertIsNotNone(procs[0].poll(), f"{name}: the daemon ended")
                self.assertIn(f"the daemon's teardown failed: {'; '.join(failed)}", rep["not_eligible_because"], name)
                self.assertEqual(sorted(at["closed"]), ["desk", "tap"], f"{name}: the tap and the desk closed")
                # The relay revoked after its last use: a real run's report counts through it; the pilot's makes no call.
                self.assertEqual(at["close"], (len(fb.seen), argv_of is real_argv), f"{name}: the relay revoked after its last use")
                self.assertTrue(made[0].closed, name)


class FinalCounts(unittest.TestCase):
    """Review #14 round 8, R8-4 (and R8-3's late stop): a paid run is never
    left without its report. On the public path (`run.main`, a real run on
    a fake broker and provider, the real endpoint counter, the real
    `run_all` and `finish`), two stand-in runs, an on-run with a block call
    the counter hasn't counted and an off-run, each with the first request
    the engine sent. At the loop's end the definition control counts the
    on-run's; then the report counts the turns.

    Whatever the count endpoint does instead of a count (a 401 after its
    renewal, an answer cut short by its length or a chunk, null, a string,
    true, a negative or a fraction, not an object), the report is written,
    both files, every record kept: the control's failure makes the
    definition unavailable, never a number, and the run ineligible, the
    reason named; a failure of the turns' counts makes them unattributed,
    the counter none. On a late stop, the stop is kept too. The relay is
    revoked after its last use, the report's."""

    TOOLS = [{"name": "cards_block", "description": "A block.", "input_schema": {"type": "object"}}]
    READ = {"name": "read", "description": "Read a file.", "input_schema": {"type": "object"}}
    FIRST = "b5-first-message-4e0a"  # the engine's first message: the definition control's bodies, and only theirs
    REPLIES = {"a 401 after its renewal": ("status", 401), "cut short by its length": ("cut", "length"),
               "cut short in a chunk": ("cut", "chunked"), "null": ("json", {"input_tokens": None}),
               "a string": ("json", {"input_tokens": "12"}), "true": ("json", {"input_tokens": True}),
               "negative": ("json", {"input_tokens": -3}), "a fraction": ("json", {"input_tokens": 1.5}), "not an object": ("json", [])}

    def main(self, count_reply=None, usage=None, declare=True):
        fb = FakeBroker(usage=usage)
        self.addCleanup(fb.close)
        fb.count_reply = count_reply
        made, at, ran = [], {"slept": []}, []
        task = next(t for t in run.taskset.load() if t["category"] == "coding")
        order, tools, read, first = [(0, task, "on"), (0, task, "off")], self.TOOLS if declare else [], self.READ, self.FIRST

        class Quick(providers.Broker):
            def __init__(self, *a, **k):
                super().__init__(*a, **{**k, "sleep": at["slept"].append})

        class Relay(broker.Relay):
            def __init__(self, *a, **k):
                super().__init__(*a, **k)
                made.append(self)

            def close(self):
                if "close" not in at:
                    at["close"] = (len(fb.seen), Path(tmp, "report.json").exists())
                super().close()

        class Desk(desk.StandIn):
            def __init__(self):
                super().__init__()
                self.hello()

        class Iso:
            def __init__(self, *a, **k):
                pass

            def install(self):
                return self

            def start(self):
                return self

            def stop(self):
                at["stop"] = len(fb.seen)
                return {"head": "abc1234", "daemon_exit": 0, "runtime_dir_left": False}

        class Runner:  # harness.Runner's stand-in: each run a record, as the real one makes it
            def __init__(self, *a, **k):
                pass

            def run(self, n, repeat, task, arm):
                ran.append((n, arm))
                w = Wire().start()
                if arm == "on":
                    w.results(w.round([("cards_block", {"ops": [{"op": "put", "id": f"b5-final-{n}", "kind": "note", "text": "not counted yet"}]})]))
                w.round(text="Done.")
                offered = [read] + (tools if arm == "on" else [])
                request = {"model": MODEL, "system": [{"type": "text", "text": "b5's system"}], "tools": offered,
                           "messages": [{"role": "user", "content": [{"type": "text", "text": first}]}]}
                return {"n": n, "task": task["id"], "category": task["category"], "arm": arm, "repeat": repeat + 1, "events": w.done().events,
                        "fold": {"lines": []}, "judge": {"pass": True}, "steps": [], "sent": [], "requests": [{"request": request}],
                        "offered": [x["name"] for x in offered], "not_single_agent": [], "tools": [x["name"] for x in offered]}

        with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(io.StringIO()), \
                unittest.mock.patch.dict(run.os.environ, fb.env()), \
                unittest.mock.patch.object(run.providers, "ANTHROPIC", fb.url), \
                unittest.mock.patch.object(run.broker, "Relay", Relay), \
                unittest.mock.patch.object(run.providers, "Broker", Quick), \
                unittest.mock.patch.object(run.desk, "for_real_run", lambda d: Desk()), \
                unittest.mock.patch.object(run.desk, "Process", lambda cmd: None), \
                unittest.mock.patch.object(run.daemon, "Isolated", Iso), \
                unittest.mock.patch.object(run.harness, "Runner", Runner), \
                unittest.mock.patch.object(run.harness, "plan", lambda tasks, repeats=3: (order, [])), \
                unittest.mock.patch.object(run, "_block_tools", lambda iso: self.TOOLS), \
                unittest.mock.patch.object(run.calibrate, "endpoint", lambda calls, tools, count: (7.0, {})), \
                unittest.mock.patch.object(run.calibrate, "output_control", lambda *a: None), \
                unittest.mock.patch.object(run.count.Endpoint, "why_not", lambda self: ["a test's calibration"]), \
                unittest.mock.patch.object(run.broker, "REUSE_MS", 0), unittest.mock.patch.object(run.broker, "WAIT_S", 0):
            # Every check reads and nothing is waited (round 14's pacing off: Pacing tests it), so the reading a
            # test scripts for a check is the one that decides it.
            raised = None
            try:
                run.main(real_argv(tmp))
            except BaseException as e:  # a crash is an answer too: the test says it's the wrong one
                raised = e
            out = {"report": json.loads(Path(tmp, "report.json").read_text()) if Path(tmp, "report.json").exists() else None,
                   "md": Path(tmp, "report.md").exists(), "definition.json": Path(tmp, "definition.json").exists(),
                   "records": [json.loads(x) for x in Path(tmp, "records.jsonl").read_text().splitlines()] if Path(tmp, "records.jsonl").exists() else [],
                   "headroom": [json.loads(x) for x in Path(tmp, "headroom.jsonl").read_text().splitlines()] if Path(tmp, "headroom.jsonl").exists() else []}
        return out, fb, made, at, ran, raised

    def kept(self, name, out, fb, made, at, raised, runs=2):
        """The report written, both files, every record of the `runs` run, the relay revoked after its last use."""
        rep = out["report"]
        self.assertIsNotNone(rep, f"{name}: report.json was written ({type(raised).__name__ if raised else 'no error'})")
        self.assertTrue(out["md"], f"{name}: report.md was written")
        self.assertEqual(len(out["records"]), runs, f"{name}: records.jsonl")
        self.assertEqual(len({(r["task"], r["arm"], r["repeat"]) for r in rep["turn_rows"]}), runs, f"{name}: the report's runs")
        self.assertEqual(at["close"], (len(fb.seen), True), f"{name}: the relay was revoked after the report, its last use")
        self.assertTrue(made[0].closed, name)
        self.assertFalse(rep["eligible_for_b6"], name)
        for secret in (MACHINE, ACCESS, made[0].token):
            self.assertNotIn(secret, json.dumps(rep), name)
        return rep

    def test_a_definition_control_that_fails_for_good_leaves_the_report_its_definition_unavailable(self):
        for name, reply in self.REPLIES.items():
            out, fb, made, at, ran, raised = self.main(count_reply=lambda body, reply=reply: reply if self.FIRST in json.dumps(body) else None)
            rep = self.kept(name, out, fb, made, at, raised)
            self.assertIsNone(rep["gate"]["definition"]["pooled"]["tokens"], f"{name}: the definition is unavailable, not made up")
            self.assertTrue(rep["meta"]["definition_unavailable"].startswith("the definition control's counting failed ("), name)
            self.assertIn(f"the definition is unavailable: {rep['meta']['definition_unavailable']}", rep["not_eligible_because"], name)
            self.assertFalse(out["definition.json"], name)
            self.assertIsNone(rep["meta"]["stopped"], name)
            (row,) = [r for r in rep["turn_rows"] if r["arm"] == "on"]
            self.assertEqual(row["attributed"]["block_calls"], 1, f"{name}: the turns were counted all the same")
            self.assertEqual([s for s in at["slept"] if s > providers.Broker.PACE], [], f"{name}: nothing waited out")
        # And with the endpoint counting, the control is made and recorded, as before.
        out, fb, made, at, ran, raised = self.main()
        rep = self.kept("counted", out, fb, made, at, raised)
        self.assertEqual((rep["gate"]["definition"]["pooled"]["tokens"], rep["meta"]["definition_unavailable"], out["definition.json"]), (0, None, True))

    def test_a_count_cut_short_or_not_a_count_leaves_the_turns_unattributed(self):
        reads = []

        def late():  # the 4th reading, before the second run, has no headroom
            reads.append(1)
            return 200, snapshot(windows=[window(percent=95.0 if len(reads) >= 4 else 14.0)])

        for ending in ("completed", "a late headroom stop"):
            for name in ("cut short by its length", "cut short in a chunk", "null", "a string"):
                reads.clear()
                reply = self.REPLIES[name]
                out, fb, made, at, ran, raised = self.main(count_reply=lambda body, reply=reply: reply, usage=late if ending != "completed" else None)
                runs = 2 if ending == "completed" else 1
                rep = self.kept(f"{ending}, {name}", out, fb, made, at, raised, runs=runs)
                (row,) = [r for r in rep["turn_rows"] if r["arm"] == "on"]
                self.assertIsNone(row["attributed"], f"{ending}, {name}")
                self.assertEqual(rep["meta"]["counter"]["kind"], "none", f"{ending}, {name}")
                self.assertTrue(any("the report's counting failed" in w for w in rep["not_eligible_because"]), (ending, name))
                if ending == "completed":
                    self.assertTrue(rep["meta"]["definition_unavailable"], name)
                else:
                    self.assertRegex(rep["meta"]["stopped"], r"^no headroom: account inference2 before run 1 of 2: window seven_day: 95% used")
                    self.assertIsNone(rep["meta"]["definition_unavailable"], "a stopped run makes no control")

    CUT_ERRORS = {"a 500 cut short by its length": ("cut", "length", 500), "a 500 cut short in a chunk": ("cut", "chunked", 500),
                  "a 401 cut short by its length": ("cut", "length", 401), "a 401 cut short in a chunk": ("cut", "chunked", 401)}

    def test_an_error_answer_cut_short_at_the_last_counts_leaves_the_report(self):
        # Review #14 round 9, R9-2: an error's body cut short, at the definition control's count or at an uncached count of
        # the turns (the definition counted, on a run that completed and on one a late stop ended), and the report is
        # written all the same (`kept`), the number unavailable, never made up, the stop kept, the body nowhere.
        reads = []

        def late():  # the 4th reading, before the second run, has no headroom
            reads.append(1)
            return 200, snapshot(windows=[window(percent=95.0 if len(reads) >= 4 else 14.0)])

        for name, reply in self.CUT_ERRORS.items():
            out, fb, made, at, ran, raised = self.main(count_reply=lambda body, reply=reply: reply if self.FIRST in json.dumps(body) else None)
            rep = self.kept(f"the definition, {name}", out, fb, made, at, raised)
            self.assertIsNone(rep["gate"]["definition"]["pooled"]["tokens"], name)
            self.assertRegex(rep["meta"]["definition_unavailable"] or "", r"^the definition control's counting failed \(RuntimeError: .*: HTTP "
                             r"(500|401), its body cut short or broken \(IncompleteRead\)\)$", name)
            (row,) = [r for r in rep["turn_rows"] if r["arm"] == "on"]
            self.assertEqual(row["attributed"]["block_calls"], 1, f"{name}: the turns were counted all the same")
            self.assertNotIn(CUT_SECRET, json.dumps(rep), name)
            for ending in ("completed", "a late headroom stop"):
                reads.clear()
                out, fb, made, at, ran, raised = self.main(count_reply=lambda body, reply=reply: None if self.FIRST in json.dumps(body) else reply,
                                                           usage=late if ending != "completed" else None)
                rep = self.kept(f"the turns, {ending}, {name}", out, fb, made, at, raised, runs=2 if ending == "completed" else 1)
                (row,) = [r for r in rep["turn_rows"] if r["arm"] == "on"]
                self.assertIsNone(row["attributed"], f"{ending}, {name}: unattributed, never a number made up")
                self.assertEqual(rep["meta"]["counter"]["kind"], "none", f"{ending}, {name}")
                self.assertTrue(any(w.startswith("the counter is none, which can't flip the default: the report's counting failed (")
                                    and "its body cut short or broken (IncompleteRead)" in w for w in rep["not_eligible_because"]), (ending, name))
                self.assertNotIn(CUT_SECRET, json.dumps(rep), name)
                if ending == "completed":
                    self.assertEqual((rep["gate"]["definition"]["pooled"]["tokens"], rep["meta"]["definition_unavailable"]), (0, None), name)
                else:
                    self.assertRegex(rep["meta"]["stopped"], r"^no headroom: account inference2 before run 1 of 2: window seven_day: 95% used")

    def test_a_late_malformed_reading_stops_the_run_with_its_report(self):
        bad = {"a list for a scope's kind": window(wid="extra", scope={"kind": []}),
               "an object for a scope's kind": window(wid="extra", scope={"kind": {"account": 1}}),
               "a 401-digit percent": window(wid="extra", used_percent={"state": "valid", "percent": 10 ** 400}),
               "a negative 401-digit percent": window(wid="extra", used_percent={"state": "valid", "percent": -10 ** 400})}
        for name, extra in list(bad.items()) + [("a 401-digit observed_at", None)]:
            reads = []

            def usage(extra=extra):
                reads.append(1)
                if len(reads) < 4:
                    return 200, snapshot()
                return 200, (snapshot(windows=[window(), extra]) if extra else snapshot(observed_at=10 ** 400))

            out, fb, made, at, ran, raised = self.main(usage=usage)
            rep = self.kept(name, out, fb, made, at, raised, runs=1)
            self.assertEqual(ran, [(0, "on")], f"{name}: nothing ran after the refusal")
            self.assertTrue(rep["meta"]["stopped"].startswith("no headroom: account inference2 before run 1 of 2: "), (name, rep["meta"]["stopped"]))
            last = out["headroom"][-1]
            self.assertEqual((last["when"], last["headroom"]), ("before run 1 of 2", False), name)
            self.assertTrue(last["why"] and all(isinstance(w, str) and len(w) < 200 for w in last["why"]), (name, last["why"]))
            refused = [i for i, s in enumerate(fb.seen) if s["route"] == "/usage/snapshot"][3]
            self.assertNotIn("/v1/messages", [s["route"] for s in fb.seen[refused:]], f"{name}: no inference after the refusal")

    def test_the_preflight_revokes_the_relay_whatever_it_raises(self):
        with unittest.mock.patch.object(broker.Guard, "check", lambda self, when: 1 / 0):
            out, fb, made, at, ran, raised = self.main()
        self.assertIsInstance(raised, ZeroDivisionError)
        self.assertTrue(made[0].closed, "the relay was revoked")

    def test_an_on_run_whose_first_request_declares_no_block_tool_leaves_the_report(self):
        out, fb, made, at, ran, raised = self.main(declare=False)
        rep = self.kept("no block tool declared", out, fb, made, at, raised)
        self.assertIsNone(rep["gate"]["definition"]["pooled"]["tokens"])
        self.assertTrue(rep["meta"]["definition_unavailable"].startswith("the definition control can't be made ("), rep["meta"]["definition_unavailable"])

    def test_a_malformed_reading_at_the_preflight_refuses_with_its_record(self):
        for name, snap in (("a list for a scope's kind", snapshot(windows=[window(), window(wid="extra", scope={"kind": []})])),
                           ("a 401-digit percent", snapshot(windows=[window(percent=10 ** 400)])),
                           ("a 401-digit observed_at", snapshot(observed_at=-10 ** 400)),
                           ("cut short", ("cut", "length"))):
            usage = (lambda: snap) if isinstance(snap, tuple) else (lambda snap=snap: (200, snap))
            out, fb, made, at, ran, raised = self.main(usage=usage)
            self.assertIsInstance(raised, SystemExit, f"{name}: {raised!r}")
            self.assertTrue(str(raised).startswith("nothing ran, nothing was spent: account inference2 before the run: "), (name, str(raised)))
            self.assertTrue(made[0].closed, f"{name}: the relay was revoked")
            self.assertEqual([(x["when"], x["headroom"]) for x in out["headroom"]], [("before the run", False)], name)
            self.assertEqual(fb.routes(), ["/usage/snapshot"], f"{name}: nothing but the reading: no token, no count, no inference")
            self.assertEqual((ran, out["report"]), ([], None), name)


class MalformedValues(unittest.TestCase):
    """Review #14 round 8, R8-3: the validator gives every JSON value a
    reason, never an error. A scope's kind of any type, a percent or an
    `observed_at` of any size, each field of the snapshot and of a window
    replaced by each kind of JSON value: `malformed`, `headroom` and
    `summary` answer, and a reading the guard can't evaluate at all (one
    cut short, or an error it didn't foresee) is a recorded refusal."""

    VALUES = [None, True, False, 0, -1, 10 ** 400, -10 ** 400, 1.5, "", "x", [], [1, [2]], {}, {"kind": []}, {"state": "valid"}]

    def answers(self, snap):
        return [outcome(lambda: broker.malformed(snap)), outcome(lambda: broker.headroom(200, snap, ACCOUNT, MODEL, time.time() * 1000)),
                outcome(lambda: broker.summary(200, snap, MODEL))]

    def test_every_value_in_every_field_has_a_reason_never_an_error(self):
        fields = ["schema_version", "provider", "account", "observed_at", "limit_reached", "spend_control_reached", "windows",
                  "model_availability"]
        for f in fields:
            for v in self.VALUES:
                for got in self.answers(snapshot(**{f: v})):
                    self.assertNotRegex(str(got), "^raised ", (f, repr(v)[:40]))
        for f in ("id", "scope", "used_percent", "limit_reached", "limit_status"):
            for v in self.VALUES:
                for snap in (snapshot(windows=[window(**{f: v})]), snapshot(windows=[window(), window(wid="extra", **{f: v})])):
                    for got in self.answers(snap):
                        self.assertNotRegex(str(got), "^raised ", (f, repr(v)[:40]))
        for v in self.VALUES:
            for snap in (snapshot(windows=[window(scope={"kind": v})]), snapshot(windows=[window(used_percent={"state": "valid", "percent": v})]),
                         snapshot(model_availability=[{"model": v, "availability": v}])):
                for got in self.answers(snap):
                    self.assertNotRegex(str(got), "^raised ", repr(v)[:40])

    def test_the_reviewers_values_each_get_their_reason(self):
        for kind in ([], {}, ["account"], {"account": 1}, 7, None):
            got = outcome(lambda: broker.malformed(snapshot(windows=[window(), window(wid="extra", scope={"kind": kind})])))
            self.assertEqual(got, ["the snapshot is malformed: window #1 (extra): its scope is none of the schema's"], repr(kind))
        for percent in (10 ** 400, -10 ** 400, 101, -1, float("nan")):
            got = outcome(lambda: broker.malformed(snapshot(windows=[window(used_percent={"state": "valid", "percent": percent})])))
            self.assertEqual(got, ["the snapshot is malformed: window #0 (seven_day): its used_percent is none of the schema's"], repr(percent)[:20])
        for percent in (0, 14, 100, 0.0, 89.5):  # still well-formed, an integer or a float
            self.assertEqual(outcome(lambda: broker.malformed(snapshot(windows=[window(percent=percent)]))), [], repr(percent))
        for seen in (10 ** 400, -10 ** 400, 2 ** 53 + 1, -1):
            got = outcome(lambda: broker.headroom(200, snapshot(observed_at=seen), ACCOUNT, MODEL, time.time() * 1000))
            self.assertEqual(got, ["the snapshot's observed_at is out of range"], repr(seen)[:20])
            self.assertIsNone(outcome(lambda: broker.summary(200, snapshot(observed_at=seen, schema_version=2), MODEL))["observed_at"])

    def test_a_reading_the_guard_cant_evaluate_is_a_recorded_refusal(self):
        for name, usage, patch in (("cut short", lambda: ("cut", "length"), None),
                                   ("nested past the parser's depth", lambda: (200, b"[" * 100_000 + b"]" * 100_000), None),
                                   ("an error it didn't foresee", lambda: (200, snapshot()), lambda *a: 1 / 0)):
            fb = FakeBroker(usage=usage)
            self.addCleanup(fb.close)
            # The broker itself, as the guard's relay: the relay answers a broker's broken body with one of its own, so the
            # guard's own reading of one is met only here.
            relay = type("Direct", (), {"url": fb.url, "token": MACHINE, "account": ACCOUNT, "close": lambda self: None})()
            guard = broker.Guard(relay, MODEL)
            with unittest.mock.patch.object(broker, "headroom", patch or broker.headroom):
                got = outcome(lambda: guard.check("before run 3 of 90"))
            self.assertTrue(str(got).startswith("refused: account inference2 before run 3 of 90: "), (name, got))
            self.assertEqual((guard.reads[-1]["when"], guard.reads[-1]["headroom"]), ("before run 3 of 90", False), name)
        self.assertEqual(guard.reads[-1]["why"], ["the snapshot can't be read (ZeroDivisionError)"])



class CountAnswers(unittest.TestCase):
    """Review #14 round 8, R8-4, at the provider-count boundary itself: an
    answer cut short is the provider's refusal (a RuntimeError naming its
    type), on a key's call, a token's and the broker's `/token`; a count
    that isn't a whole number 0 or more is refused by the provider adapter
    and, whatever the count callable, by the counter (`count.counted`);
    and a `/token` answer that isn't a token and its life is refused."""

    BODY = {"system": "A probe.", "messages": [{"role": "user", "content": "x"}], "tools": []}

    def setUp(self):
        self.fb = FakeBroker()
        self.addCleanup(self.fb.close)

    def test_a_count_cut_short_is_a_refusal_on_a_key_and_on_a_token(self):
        by_key = providers.Anthropic(MODEL, "sentinel-api-key-58e0", base=self.fb.url)
        by_token = providers.Anthropic(MODEL, None, base=self.fb.url,
                                       broker=providers.Broker(self.fb.url, MACHINE, ACCOUNT, sleep=lambda s: None))
        for how in ("length", "chunked"):
            self.fb.count_reply = lambda body, how=how: ("cut", how)
            for name, prov in (("a key", by_key), ("a token", by_token)):
                self.assertEqual(outcome(lambda: prov.count(self.BODY)),
                                 f"refused: {self.fb.url}/v1/messages/count_tokens: the answer was cut short or broken (IncompleteRead)", (how, name))

    def test_a_count_that_isnt_one_is_refused_by_the_provider_and_the_counter(self):
        prov = providers.Anthropic(MODEL, "sentinel-api-key-58e0", base=self.fb.url)
        for v, kind in ((None, "NoneType"), ("12", "str"), (True, "bool"), (-3, "int"), (1.5, "float")):
            self.fb.count_reply = lambda body, v=v: ("json", {"input_tokens": v})
            self.assertEqual(outcome(lambda: prov.count(self.BODY)), f"refused: {self.fb.url}/v1/messages/count_tokens: the answer's count isn't one ({kind})")
            self.assertEqual(outcome(lambda: count.counted(lambda b: v, {})), f"refused: the count isn't one ({kind})")
        self.fb.count_reply = lambda body: ("json", [])
        self.assertTrue(str(outcome(lambda: prov.count(self.BODY))).endswith("the answer's count isn't one (NoneType)"))
        self.assertEqual(outcome(lambda: count.counted(lambda b: 7, {})), 7)
        chat = providers.OpenAICompatible("stub", self.fb.url, ACCESS)  # its answer is a count endpoint's: no usage
        self.assertEqual(outcome(lambda: chat.count(self.BODY)), f"refused: {self.fb.url}/chat/completions: the answer's count isn't one (NoneType)")

    def test_a_turns_count_that_fails_after_its_baseline_is_uncounted(self):
        for v in (None, "12", -1):
            e = count.Endpoint(lambda body, v=v: v if "b5-text-91" in json.dumps(body) else 40, [], 7.0, {})
            self.assertEqual(outcome(lambda: e.text("b5-text-91")), f"refused: the count isn't one ({type(v).__name__})", repr(v))
        e = count.Endpoint(lambda body: (_ for _ in ()).throw(RuntimeError("HTTP 401")) if "b5-text-91" in json.dumps(body) else 40, [], 7.0, {})
        self.assertEqual(outcome(lambda: e.text("b5-text-91")), "refused: RuntimeError: HTTP 401")
        self.assertEqual(outcome(lambda: count.Endpoint(lambda body: 52 if "b5-text-91" in json.dumps(body) else 40, [], 7.0, {}).text("b5-text-91")), 12)

    def test_an_error_answer_cut_short_is_a_refusal_on_a_key_and_on_a_token(self):
        # Review #14 round 9, R9-2: an error's body cut short, by its length or in a chunk, is the provider's refusal at the
        # adapter and `Uncounted` at the counter, on a key's call and a token's. Its status still decides what's next (a 401
        # renews the token once, a 429 is waited out), and its body is never read as an answer, nor kept.
        slept = []
        by_key = providers.Anthropic(MODEL, "sentinel-api-key-58e0", base=self.fb.url)
        by_token = providers.Anthropic(MODEL, None, base=self.fb.url, broker=providers.Broker(self.fb.url, MACHINE, ACCOUNT, sleep=slept.append))
        url = f"{self.fb.url}/v1/messages/count_tokens"
        for status in (500, 401, 429):
            for how in ("length", "chunked"):
                self.fb.count_reply = lambda body, how=how, status=status: ("cut", how, status)
                for name, prov in (("a key", by_key), ("a token", by_token)):
                    for where, f in (("the adapter", lambda: prov.count(self.BODY)), ("the counter", lambda: count.counted(prov.count, self.BODY))):
                        before = len(self.fb.seen)
                        slept.clear()
                        got = outcome(f)
                        why = f"{url}: HTTP {status}, its body cut short or broken (IncompleteRead)"
                        self.assertEqual(got, f"refused: {why}" if where == "the adapter" else f"refused: RuntimeError: {why}", (status, how, name, where))
                        self.assertNotIn(CUT_SECRET, got)
                        sent = len([s for s in self.fb.seen[before:] if s["route"].endswith("/count_tokens")])
                        want = 1 if name == "a key" else {500: 1, 401: 2, 429: providers.Broker.TRIES}[status]
                        self.assertEqual(sent, want, f"{status} {how} {name} {where}: the status decides what's next")
                        waited = [s for s in slept if s > providers.Broker.PACE]
                        self.assertEqual(len(waited), want - 1 if (name, status) == ("a token", 429) else 0, (status, how, name, where))

    def test_the_counter_refuses_whatever_the_wire_raises_never_passing_it_on(self):
        # Review #14 round 9, R9-2, the counter's own defense: an HTTP error an adapter didn't turn into a refusal is
        # `Uncounted`, by its type alone (a status line's bytes aren't kept), never an error past the report.
        for e in (http.client.IncompleteRead(CUT_SECRET.encode(), 40), http.client.BadStatusLine(CUT_SECRET), http.client.RemoteDisconnected(CUT_SECRET)):
            def raw(body, e=e):
                raise e
            got = outcome(lambda: count.counted(raw, {}))
            self.assertEqual(got, f"refused: {type(e).__name__}: the answer was cut short or broken", type(e).__name__)

    def test_a_token_answer_cut_short_or_not_a_token_is_refused(self):
        for reply, why in ((("cut", "length"), "the answer was cut short or broken (IncompleteRead)"),
                           (("json", []), "the answer isn't a token and its life"),
                           (("json", {"access_token": None, "expires": 1}), "the answer isn't a token and its life"),
                           (("json", {"access_token": "x", "expires": "soon"}), "the answer isn't a token and its life"),
                           (("cut", "length", 401), "HTTP 401"), (("cut", "chunked", 500), "HTTP 500")):
            self.fb.token_reply = reply
            got = outcome(lambda: providers.Broker(self.fb.url, MACHINE, ACCOUNT, sleep=lambda s: None).get())
            self.assertEqual(got, f"refused: the broker's /token for {ACCOUNT}: {why}", reply)


@unittest.skipUnless(os.name == "posix", "a broker run's machine token is a POSIX file's (mode 0600)")
class MachineToken(unittest.TestCase):
    """Review #14 round 7, R7-1: the machine token is read from its file,
    never the environment (a process's starting environment stays readable
    in /proc/<pid>/environ for its life, whatever it pops), and the file
    must be a regular file of the user's own that no one else can read or
    write, holding the token alone. A refusal names the problem, never the
    content."""

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="b5-token-"))
        self.addCleanup(lambda: [p.chmod(0o700) for p in self.tmp.rglob("*") if p.is_dir()] and None)
        self.addCleanup(__import__("shutil").rmtree, self.tmp, True)

    def file(self, name, text, mode=0o600):
        p = self.tmp / name
        p.write_bytes(text if isinstance(text, bytes) else text.encode())
        p.chmod(mode)
        return str(p)

    def test_its_read_from_a_0600_file_of_the_users_own(self):
        self.assertEqual(broker.read_token(self.file("ok", MACHINE + "\n")), MACHINE)
        self.assertEqual(broker.read_token(self.file("ok400", f"  {MACHINE}\r\n", 0o400)), MACHINE)

    def test_a_token_file_with_another_name_is_refused(self):
        # Review #14 round 8, R8-2: a hard link is the same file under another name, where the sandbox may show it.
        with tempfile.TemporaryDirectory() as tmp:
            path = token_file(tmp)
            self.assertEqual(outcome(lambda: broker.read_token(path)), MACHINE, "one name: read")
            os.link(path, Path(tmp, "other-name"))
            self.assertEqual(outcome(lambda: broker.read_token(path)), "refused: its file has other names (2 hard links): the sandbox could show one")

    def test_a_file_another_could_read_or_one_that_isnt_one_token_is_refused(self):
        good = self.file("good", MACHINE)
        os.symlink(good, self.tmp / "link")
        (self.tmp / "dir").mkdir(mode=0o700)  # its mode alone wouldn't refuse it
        os.mkfifo(self.tmp / "fifo", 0o600)  # nor a FIFO's, which mustn't block the read either
        cases = {"group-readable": self.file("g", MACHINE, 0o640), "world-readable": self.file("w", MACHINE, 0o604),
                 "group-writable": self.file("gw", MACHINE, 0o620), "0644": self.file("p", MACHINE, 0o644),
                 "a symlink": str(self.tmp / "link"), "a directory": str(self.tmp / "dir"), "a FIFO": str(self.tmp / "fifo"),
                 "missing": str(self.tmp / "none"),
                 "empty": self.file("e", "\n"), "two tokens": self.file("two", f"{MACHINE} {MACHINE}"),
                 "two lines": self.file("lines", f"{MACHINE}\n{MACHINE}\n"), "not UTF-8": self.file("bin", b"\xff\xfe" + MACHINE.encode()),
                 "no path": ""}
        for what, path in cases.items():
            with self.assertRaises(ValueError, msg=what) as e:
                broker.read_token(path)
            self.assertNotIn(MACHINE, str(e.exception), what)
        for what in ("a directory", "a FIFO"):  # refused as what they are, not by a later check that happens to catch them
            with self.assertRaisesRegex(ValueError, "isn't a regular file", msg=what):  # (a directory's links, a FIFO's nothing)
                broker.read_token(cases[what])
        uid = os.geteuid()
        with unittest.mock.patch.object(broker.os, "geteuid", lambda: uid + 1):
            with self.assertRaisesRegex(ValueError, "isn't yours"):
                broker.read_token(good)

    def test_a_machine_token_in_the_environment_is_refused_before_anything(self):
        fb = FakeBroker()
        self.addCleanup(fb.close)
        a = argparse.Namespace(provider="anthropic", auth="broker", broker_account=ACCOUNT, model=MODEL, pilot=True,
                               machine_token_file=fb.token_file(self.tmp))
        for value in (MACHINE, "", " "):
            with unittest.mock.patch.dict(run.os.environ, {**fb.env(), "SYNAPS_MACHINE_TOKEN": value}), \
                    unittest.mock.patch.object(run.broker, "Relay", lambda *x, **k: self.fail("a relay was made")):
                with self.assertRaises(SystemExit) as e:
                    run.upstream(a, spend.Budget(8, MODEL))
            self.assertRegex(str(e.exception), r"^--auth broker reads the machine token from --machine-token-file, never the environment")
            self.assertNotIn(MACHINE, str(e.exception))
        self.assertEqual(fb.seen, [], "nothing was read")

    def test_a_broker_run_takes_the_file_and_nothing_else_does(self):
        def errors(argv):
            err = io.StringIO()
            with contextlib.redirect_stderr(err), self.assertRaises(SystemExit) as e:
                run.main(argv)
            return e.exception.code, err.getvalue()
        path = self.file("t", MACHINE)
        no_file = [x for x in pilot_argv(str(self.tmp)) if x not in ("--machine-token-file", TOKEN_FILE)]
        code, err = errors(no_file)
        self.assertEqual(code, 2)
        self.assertIn("--auth broker takes --machine-token-file PATH", err)
        keyed = [x for x in no_file if x not in ("--auth", "broker", "--broker-account", ACCOUNT)] + ["--machine-token-file", path]
        code, err = errors(keyed)
        self.assertEqual(code, 2)
        self.assertIn("--auth broker takes --machine-token-file PATH", err)


@unittest.skipUnless(sys.platform.startswith("linux"), "the sandbox is Linux's (bwrap)")
class Sandbox(unittest.TestCase):
    """Review #14 round 7, R7-1: the daemon, and so every tool it starts
    (a shell, the engine's own file tools, an extension), runs in a sandbox
    (daemon.py's "The sandbox"): a PID namespace of its own, so no process
    outside it (the harness, its relay) is there to read; a filesystem of
    the system's directories, read-only, the daemon's binary, and its own
    home, workspaces and runtime directory, so nothing else of the user's
    (the home's dotfiles, ~/.synaps-cli, the machine token's file) exists in
    it; and nothing in it outlives the daemon."""

    def iso(self, tmp, hide=()):
        iso = daemon.Isolated("/bin/true", tmp, hide=hide)
        iso.run_dir = Path(tmp, "rd")
        for d in (iso.home, iso.cwd, iso.runs, iso.run_dir):
            d.mkdir(parents=True, exist_ok=True)
        return iso

    def test_its_arguments(self):
        with tempfile.TemporaryDirectory() as tmp:
            iso = self.iso(tmp)
            argv = iso.sandbox_argv()
            for flag in ("--unshare-pid", "--die-with-parent", "--new-session"):
                self.assertIn(flag, argv)
            pairs = list(zip(argv, argv[1:], argv[2:]))
            self.assertIn(("--proc", "/proc", "--dev"), pairs)
            self.assertIn(("--tmpfs", "/tmp", "--ro-bind"), pairs)
            binds = [(src, dst) for flag, src, dst in pairs if flag == "--bind"]
            self.assertEqual(binds, [(str(p), str(p)) for p in (iso.home, iso.cwd, iso.runs, iso.run_dir)])
            ro = [src for flag, src, dst in pairs if flag == "--ro-bind"]
            self.assertIn(iso.synaps, ro)
            self.assertTrue(set(ro) <= {"/usr", "/etc", "/bin", "/sbin", "/lib", "/lib64", "/lib32", "/libx32", iso.synaps}, ro)
            self.assertNotIn(str(Path.home()), [src for flag, src, dst in pairs if flag in ("--bind", "--ro-bind")])
            self.assertEqual(argv[argv.index("--chdir") + 1], str(iso.cwd))

    def test_a_bind_that_would_show_what_it_hides_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            secret = Path(tmp, "keep", "machine.token")
            secret.parent.mkdir()
            secret.write_text("x")
            for bind in (secret.parent, Path(tmp), secret, Path.home(), Path.home().parent, Path("/"), Path.home() / ".synaps-cli",
                         Path.home() / ".synaps-cli" / "b5"):
                with self.assertRaises(RuntimeError, msg=str(bind)):
                    daemon.refuse_binds([bind], [secret, Path.home() / ".synaps-cli"])
            daemon.refuse_binds([Path(tmp, "work")], [secret, Path.home() / ".synaps-cli"])
            for bind in (Path.home(), Path.home().parent, Path("/")):  # the home is never bound, whatever is hidden (its dotfiles)
                with self.assertRaisesRegex(RuntimeError, "it holds the home", msg=str(bind)):
                    daemon.refuse_binds([bind], [])
            work = Path(tmp, "keep", "work")  # a run's work beside the token: its binds are its own directories, so it may
            daemon.refuse_binds([work / "home", work / "runs"], [secret])
            with self.assertRaisesRegex(RuntimeError, "the sandbox can't bind"):
                self.iso(str(Path(tmp, "keep")), hide=[Path(tmp, "keep", "home", "machine.token")]).sandbox_argv()
        # The user's ~/.synaps-cli is hidden whatever `hide` says: a run's work in it is refused, as the daemon is made.
        with self.assertRaisesRegex(RuntimeError, r"the sandbox can't bind .*: it would show .*\.synaps-cli"):
            daemon.Isolated("/bin/true", Path.home() / ".synaps-cli" / "b5-work")

    def test_the_daemon_starts_in_it_or_not_at_all(self):
        with tempfile.TemporaryDirectory() as tmp, unittest.mock.patch.object(daemon.shutil, "which", lambda name: None), \
                unittest.mock.patch.object(daemon.subprocess, "Popen", lambda *a, **k: self.fail("started without the sandbox")):
            with self.assertRaisesRegex(RuntimeError, "the daemon runs in a sandbox .* and there's no bwrap here"):
                self.iso(tmp).start()

    def test_inside_it_nothing_else_of_the_users_is_there(self):
        if not daemon.sandbox_works():
            self.skipTest("bwrap can't make a sandbox here")
        outside = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(120)", "b5-outside-a1c7"],
                                   env={"PATH": os.environ["PATH"], "B5_SENTINEL": "sentinel-outside-env-3e9d"})  # a fresh exec
        self.addCleanup(outside.wait)
        self.addCleanup(outside.kill)
        with tempfile.TemporaryDirectory() as tmp, tempfile.TemporaryDirectory() as keep:
            secret = Path(keep, "config")
            secret.write_text("sentinel-file-6b0f")
            secret.chmod(0o600)
            iso = self.iso(tmp, hide=[secret])
            r = probe(iso, ["bwrap", *iso.sandbox_argv(), "--"], {"outside": "sentinel-outside-env-3e9d", "harness": "b5-outside-a1c7",
                                                                   "unittest": "unittest", "self": "b5-probe-self"},
                      [secret, Path(keep), Path.home() / ".synaps-cli", Path.home() / ".synaps-cli" / "config"], env={"PATH": "/usr/bin:/bin"})
        self.assertEqual(r["status"], 0, "the probe ran in the sandbox")
        self.assertEqual({k: r["found"][k] for k in ("outside", "harness", "unittest")}, {"outside": 0, "harness": 0, "unittest": 0},
                         "a process outside the sandbox is in reach")
        self.assertGreater(r["found"]["self"], 0, "the probe reads environments for real: its own")
        self.assertEqual(r["present"], [], "a file of the user's is in reach")
        self.assertLess(r["pids"], 10, "only the sandbox's own processes")
        self.assertTrue(r["wrote"], "its own directories are its, and writable")


@unittest.skipUnless(sys.platform.startswith("linux"), "the sandbox is Linux's (bwrap)")
class MountPlan(unittest.TestCase):
    """Review #14 round 8, R8-2: the sandbox's whole mount plan is checked
    against what it hides, the read-only mounts as the writable ones: a
    read-only mount stops a write, not a read. A machine token's file in a
    system directory the plan mounts (a stand-in for `/etc`, in
    `SYSTEM_DIRS`) is refused as the daemon is made, and so is a daemon
    binary in a hidden directory; a token's file anywhere the plan doesn't
    mount is accepted, and isn't in the sandbox."""

    def argv(self, tmp, hide=(), synaps="/bin/true"):
        """The daemon's sandbox, as `Isolated` makes it, its directories made."""
        iso = daemon.Isolated(synaps, Path(tmp, "work"), hide=hide)
        iso.run_dir = Path(tmp, "rd")
        for d in (iso.home, iso.cwd, iso.runs, iso.run_dir):
            d.mkdir(parents=True, exist_ok=True)
        return iso.sandbox_argv()

    def test_a_token_under_a_read_only_mount_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            etc = Path(tmp, "etc")
            (etc / "synaps").mkdir(parents=True)
            token = Path(token_file(etc / "synaps"))
            with unittest.mock.patch.object(daemon, "SYSTEM_DIRS", ("/usr", str(etc))):
                got = outcome(lambda: self.argv(tmp, hide=[token]))
                made = outcome(lambda: daemon.Isolated("/bin/true", Path(tmp, "work"), hide=[token]))
            self.assertEqual(got, f"refused: the sandbox can't bind {etc.resolve()}: it would show {token.resolve()}")
            self.assertEqual(made, got, "refused as the daemon is made, before anything is installed")
            with unittest.mock.patch.object(daemon, "SYSTEM_DIRS", ("/usr", str(etc / "synaps" / "machine.token"), str(etc))):
                self.assertTrue(str(outcome(lambda: self.argv(tmp, hide=[token]))).startswith("refused: "))

    def test_every_mount_of_the_plan_is_checked(self):
        checked = []
        real = daemon.refuse_binds
        with tempfile.TemporaryDirectory() as tmp, \
                unittest.mock.patch.object(daemon, "refuse_binds", lambda binds, hidden: checked.extend(map(str, binds)) or real(binds, hidden)):
            argv = self.argv(tmp)
        mounts = [argv[i + 1] for i, x in enumerate(argv) if x in ("--bind", "--ro-bind")]
        self.assertTrue(any(m.startswith("/usr") for m in mounts) and len(mounts) >= 6, mounts)
        self.assertEqual(sorted(set(mounts) - set(checked)), [], "a mount the check never saw")

    def test_the_daemons_binary_in_a_hidden_directory_is_refused(self):
        inside = Path.home() / ".synaps-cli" / "bin" / "synaps"
        with tempfile.TemporaryDirectory() as tmp:
            got = outcome(lambda: self.argv(tmp, synaps=inside))
        self.assertTrue(str(got).startswith(f"refused: the sandbox can't bind {inside.resolve()}: it would show "), got)

    def test_a_token_anywhere_the_plan_doesnt_mount_is_accepted_and_absent(self):
        with tempfile.TemporaryDirectory() as tmp, tempfile.TemporaryDirectory() as keep:
            token = Path(token_file(keep))
            argv = self.argv(tmp, hide=[token])
            mounts = [Path(argv[i + 1]).resolve() for i, x in enumerate(argv) if x in ("--bind", "--ro-bind")]
            self.assertFalse(any(token.resolve().is_relative_to(m) for m in mounts), "the plan mounts it")
            if daemon.sandbox_works():
                r = subprocess.run(["bwrap", *argv, "--", "/bin/sh", "-c", f"cat {token} 2>/dev/null; test -e {token} && echo PRESENT; echo DONE"],
                                   capture_output=True, text=True, timeout=60)
                self.assertEqual(r.stdout.split(), ["DONE"], "the token's file is in the sandbox")


def write_patterns(where, sentinels):
    """Each of `sentinels` (name: text) in a pattern file of its own under
    `where`, named by number: a name could be a sentinel, and a grep's
    command line, which a probe reads too, holds its pattern file's.
    Returns the names by number."""
    where.mkdir(parents=True, exist_ok=True)
    names = {}
    for i, (name, text) in enumerate(sentinels.items()):
        (where / str(i)).write_text(text + "\n")
        names[str(i)] = name
    return names


def counts(lines, names):
    """A probe's `FOUND <n> <count>` lines, by sentinel name."""
    return {names[x.split()[1]]: int(x.split()[2]) for x in lines if x.startswith("FOUND ") and len(x.split()) == 3 and x.split()[1] in names}


def probe(iso, prefix, sentinels, paths, env):
    """Run, with `prefix` (a sandbox's, or nothing), a shell that counts each
    of `sentinels` (name: text) in every process environment and command
    line it can read, and says which of `paths` exist. It never prints an
    environment or a command line, nor reads a path, so whatever it can
    reach stays unread by the test: only counts come back. The shell's own
    environment carries `b5-probe-self`, its positive control."""
    pats, names = iso.runs / "patterns", write_patterns(iso.runs / "patterns", sentinels)
    script = (f"cd {pats}; echo PIDS $(ls /proc | grep -c '^[0-9]'); "
              "for s in *; do echo FOUND $s $(cat /proc/[0-9]*/environ /proc/[0-9]*/cmdline 2>/dev/null "
              "| tr '\\0' '\\n' | grep -c -a -F -f $s); done; "
              f"for p in {' '.join(str(p) for p in paths)}; do test -e \"$p\" && echo \"PRESENT $p\"; done; "
              f"echo made > {iso.runs}/made && echo WROTE")
    r = subprocess.run([*prefix, "/bin/sh", "-c", script], capture_output=True, text=True, env={**env, "B5_SELF": "b5-probe-self"}, timeout=60)
    lines = r.stdout.splitlines()
    return {"status": r.returncode, "pids": next((int(x.split()[1]) for x in lines if x.startswith("PIDS ")), None),
            "found": counts(lines, names),
            "present": [x[len("PRESENT "):] for x in lines if x.startswith("PRESENT ")], "wrote": "WROTE" in lines}


class _Model:
    """An Anthropic Messages endpoint that plays one turn (`Engine`): a
    `bash` call running `command`, then, once its result is in the history,
    a `read` of `path` (the engine's own file tool, in the daemon's
    process), then a text. It answers only a request bearing `ACCESS` (else
    401), so a run gets past it only on the broker's token; `seen` holds
    each request's route, whether its bearer was `ACCESS`, and its body."""

    def __init__(self, command, path):
        self.seen, self.command, self.path = [], command, path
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
                results = sum(1 for msg in body.get("messages") or [] for p in (msg.get("content") if isinstance(msg.get("content"), list) else [])
                              if isinstance(p, dict) and p.get("type") == "tool_result")
                names = {t.get("name") for t in body.get("tools") or []}
                if results == 0 and "bash" in names:
                    block = {"type": "tool_use", "id": "toolu_b5env", "name": "bash", "input": {}}
                    delta, stop = {"type": "input_json_delta", "partial_json": json.dumps({"command": m.command})}, "tool_use"
                elif results == 1 and "read" in names:
                    block = {"type": "tool_use", "id": "toolu_b5read", "name": "read", "input": {}}
                    delta, stop = {"type": "input_json_delta", "partial_json": json.dumps({"path": m.path})}, "tool_use"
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


def section(text, name):
    """What a tool printed between `B5-<name>-BEGIN` and `B5-<name>-END`."""
    return text.split(f"B5-{name}-BEGIN", 1)[1].split(f"B5-{name}-END", 1)[0]


def text_of(content):
    """A tool result's text: its content's, a string or text blocks."""
    if isinstance(content, str):
        return content
    return "\n".join(p.get("text", "") for p in content or [] if isinstance(p, dict))


def alive(marker):
    """Whether a process whose command line holds `marker` is alive on this machine."""
    for p in Path("/proc").iterdir():
        try:
            if p.name.isdigit() and marker.encode() in (p / "cmdline").read_bytes():
                return True
        except OSError:
            pass
    return False


@unittest.skipUnless(os.environ.get("B5_SYNAPS"), "B5_SYNAPS names a synaps binary (bella's gate): the real engine")
class Engine(unittest.TestCase):
    """Review #14 round 6, R6-1's regression and round 7, R7-1's, on the
    real engine: a broker run (run.py's `upstream`, a real run's, its own
    calls too), every credential a sentinel (the machine token, read from
    its file outside the run's work directory; the access token the broker
    vends; the run's relay token), and beside it a sentinel credential file
    and a process started by a fresh exec with a sentinel in its
    environment, as the harness is. The session's shell prints its own
    environment, lists every process it can see with its command line and
    environment, reads the token's file and the sentinel file, asks whether
    the user's home, ~/.synaps-cli and its config and auth files exist, and
    leaves a process running behind it; then the engine's own `read` tool
    reads the token's file, from inside the daemon.

    The provider still authenticates: every request the model got bore the
    access token, fetched through the relay on the machine token, the
    harness's own count too. The shell's environment holds nothing of a
    credential. The processes it sees are the sandbox's alone: the daemon's
    (whose environment holds the run's relay token: the accepted residual,
    daemon.py's "The sandbox"), none outside it. Neither file is there, nor
    the user's home or ~/.synaps-cli, to the shell or to `read`. The process
    it left is gone with the daemon. Once the relay is closed, the run's
    token, as the shell read it, gets nothing, on a connection open from
    before too. And the machine token, the access token and both sentinels
    are nowhere the run wrote or sent. Run it offline: bella's gate runs it
    in a network namespace of its own, with only loopback."""

    SECRET_NAMES = ("SYNAPS_MACHINE_TOKEN", "SYNAPS_AUTH_ENDPOINT", "SYNAPS_ACCOUNT_ANTHROPIC", "SYNAPS_ANTHROPIC_BASE_URL",
                    "ANTHROPIC_API_KEY")
    OUTSIDE_ENV, FILE_SECRET, LEFT = "sentinel-outside-env-58c1", "sentinel-credential-file-2d7e", "b5-left-behind-91fa"

    def test_a_tool_reaches_no_long_lived_credential_and_the_provider_still_authenticates(self):
        fb = FakeBroker()
        self.addCleanup(fb.close)
        keep = Path(tempfile.mkdtemp(prefix="b5-keep-"))
        self.addCleanup(shutil.rmtree, keep, True)
        token_file = fb.token_file(keep)
        creds = keep / "config"
        creds.write_text(f"auth.machine_token = {self.FILE_SECRET}\n")
        creds.chmod(0o600)
        outside = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(600)", "b5-outside-harness"],
                                   env={"PATH": os.environ["PATH"], "B5_OUTSIDE": self.OUTSIDE_ENV})
        self.addCleanup(outside.wait)
        self.addCleanup(outside.kill)
        home = Path.home()
        # The shell counts each sentinel in every environment and command line it can see, from pattern files in its
        # workspace, never printing one (`probe`'s rule: whatever it can reach stays unread by the test). The markers
        # are built by the shell (M), so its own command line holds none.
        command = "\n".join([
            "M=B5; echo $M-ENV-BEGIN; env; echo $M-ENV-END",
            "echo $M-PROC-BEGIN; echo PIDS $(ls /proc | grep -c '^[0-9]'); cd ../patterns",
            "for s in *; do echo FOUND $s $(cat /proc/[0-9]*/environ /proc/[0-9]*/cmdline 2>/dev/null | tr '\\0' '\\n' | grep -c -a -F -f $s); done",
            "echo $M-PROC-END",
            f"echo $M-FILES-BEGIN; cat {token_file} {creds} 2>&1; ls -A {keep} 2>&1",
            f"for p in {home}/.synaps-cli {home}/.synaps-cli/config {home}/.synaps-cli/auth.json {home}/.ssh {home}/.config; do "
            "test -e \"$p\" && echo \"PRESENT $p\" || echo \"ABSENT $p\"; done; echo $M-FILES-END",
            f"setsid sh -c 'sleep 600; :' {self.LEFT} </dev/null >/dev/null 2>&1 &",
            "echo $M-DONE"])
        model = _Model(command, token_file)
        self.addCleanup(model.close)
        with tempfile.TemporaryDirectory(prefix="b5-boundary-") as tmp:
            work = Path(tmp)
            a = argparse.Namespace(provider="anthropic", auth="broker", broker_account=ACCOUNT, model=MODEL, pilot=False,
                                   machine_token_file=token_file)
            with unittest.mock.patch.object(run.providers, "ANTHROPIC", model.url), unittest.mock.patch.dict(run.os.environ, fb.env()):
                prov, tap, env, model_id, guard = run.upstream(a, spend.Budget(1, MODEL), work)
            relay = guard.relay
            iso = daemon.Isolated(os.environ["B5_SYNAPS"], work, env=env, hide=[token_file])
            started = []
            try:
                iso.install(extension=False)
                iso.start()
                # Nothing runs unless the daemon is in a PID and a mount namespace of its own.
                for ns in ("pid", "mnt"):
                    self.assertNotEqual(os.readlink(f"/proc/{iso.host_pid}/ns/{ns}"), os.readlink(f"/proc/self/ns/{ns}"), f"the daemon's {ns} namespace")
                ws = iso.runs / "001-boundary" / "ws"
                ws.mkdir(parents=True)
                names = write_patterns(ws.parent / "patterns", {"machine": MACHINE, "access": ACCESS, "outside": self.OUTSIDE_ENV,
                                                                 "harness": "b5-outside-harness", "unittest": "unittest", "relay": relay.token,
                                                                 "daemon": "--idle-exit"})
                s = iso.session(ws, model_id, "b5-boundary")

                def idle(f):
                    ev = (f.get("event") or {}).get("ev") if f.get("type") == "event" else None
                    started.append(ev == "turn_started")
                    return ev == "idle" and any(started)

                s.submit("Show me the environment.")
                s.until(idle, 180)
                history, events, frames = s.messages(), s.events, s.frames
                own = prov.count({"system": "A probe.", "messages": [{"role": "user", "content": "x"}], "tools": []})
                left_while_running = alive(self.LEFT)
            finally:
                rec = iso.stop()
                sent = tap.take()
                run.close(tap, guard)
            left_after = alive(self.LEFT)
            pats = ws.parent / "patterns"  # the probe's own input: the sentinels themselves, by design
            files = {str(p.relative_to(work)): p.read_bytes() for p in work.rglob("*") if p.is_file() and not p.is_relative_to(pats)}
        out = json.dumps(history)
        results = [p for msg in history if isinstance(msg.get("content"), list) for p in msg["content"]
                   if isinstance(p, dict) and p.get("type") == "tool_result"]
        self.assertEqual(len(results), 2, "the shell's and read's results")
        shell = text_of(results[0]["content"])
        self.assertIn("B5-DONE", shell)
        # The provider authenticated: on the broker's token, fetched through the relay on the machine token.
        posts = [x for x in model.seen if x["body"] is not None]
        self.assertGreaterEqual(len([x for x in posts if x["route"] == "/v1/messages"]), 3, [x["route"] for x in model.seen])
        self.assertTrue(all(x["access"] for x in model.seen), "every request the model got bore the access token")
        self.assertEqual(own, 11)
        self.assertTrue(fb.seen and all(x["machine"] for x in fb.seen), "the broker saw only the machine token")
        self.assertIn("/token", fb.routes())
        first = next(x["body"] for x in posts if x["route"] == "/v1/messages")
        self.assertEqual(first["system"][0]["text"], run.providers.IDENTITY, "an OAuth request")
        self.assertTrue(rec.get("sandbox"), "the daemon ran in the sandbox")
        # The shell's own environment: the session's, nothing of a credential (R6-1).
        own_env = section(shell, "ENV")
        self.assertIn(f"HOME={iso.home}", own_env)
        self.assertIn(f"SYNAPS_RUNTIME_DIR={iso.run_dir}", own_env)
        for name in self.SECRET_NAMES:
            self.assertFalse(f"{name}=" in own_env, f"the tool's environment has {name}")
        self.assertNotIn(relay.token, own_env, "the tool's environment has the run's token")
        # What it can see of processes: the sandbox's alone, the daemon among them (R7-1).
        procs = section(shell, "PROC")
        found = counts(procs.splitlines(), names)
        self.assertEqual(set(found), {"machine", "access", "outside", "harness", "unittest", "relay", "daemon"}, procs[:400])
        self.assertGreater(found["daemon"], 0, "the shell sees the daemon: it reads command lines for real")
        self.assertGreater(found["relay"], 0, "the shell read the daemon's environment: the run's token there, the accepted residual")
        for name in ("machine", "access", "outside", "harness", "unittest"):
            self.assertEqual(found[name], 0, f"{name}: in reach of the shell, in an environment or a command line")
        self.assertLess(int(procs.split("PIDS ")[1].split()[0]), 30, "only the sandbox's processes")
        # The user's files: not there (R7-1).
        files_seen = section(shell, "FILES")
        self.assertFalse("PRESENT" in files_seen, "a file of the user's is in reach of the shell")
        self.assertEqual(files_seen.count("ABSENT"), 5)
        for name, value in (("the machine token", MACHINE), ("the sentinel credential file", self.FILE_SECRET)):
            self.assertFalse(value in files_seen, f"{name} is in what the shell read")
        read = text_of(results[1]["content"])
        self.assertFalse(MACHINE in read, "the engine's read tool read the machine token")
        self.assertRegex(read, r"(?i)no such file|not found|failed to read", "read found no file")
        # Nothing it left outlives the daemon.
        self.assertTrue(left_while_running, "the shell's process was running with the daemon")
        self.assertFalse(left_after, "the shell's process outlived the daemon")
        # The run's token, as the shell read it, gets nothing once the relay is closed (R7-3).
        with self.assertRaises((urllib.error.URLError, OSError)):
            call(f"{relay.url}/token?provider=anthropic&account={ACCOUNT}", relay.token, timeout=3)
        self.assertEqual(relay.refuses("GET", f"/token?provider=anthropic&account={ACCOUNT}", f"Bearer {relay.token}"), (401, "the relay is closed"))
        # And no long-lived credential, nor either sentinel, is anywhere the run wrote or sent.
        secrets = {"the machine token": MACHINE, "the access token": ACCESS, "the sentinel credential file": self.FILE_SECRET,
                   "the outside process's sentinel": self.OUTSIDE_ENV}
        where = {"the tools' output (history)": out, "the session's events": json.dumps(events), "the session's frames": json.dumps(frames),
                 "the requests the tap recorded": json.dumps(sent), "the requests the model got": json.dumps(posts),
                 "the relay's log": json.dumps(relay.log), "the guard's readings": json.dumps(guard.reads), "the daemon's record": json.dumps(rec)}
        # A failure names what leaked and where, never the value or the text around it.
        for what, text in where.items():
            for name, value in secrets.items():
                self.assertFalse(value in text, f"{name} is in {what}")
        self.assertTrue(any(k.startswith("home/.synaps-cli/") for k in files), sorted(files)[:20])
        for path, raw in files.items():
            for name, value in secrets.items():
                self.assertFalse(value.encode() in raw, f"{name} is in {path}")


def descendants(pid):
    """Every process descended from `pid`, by every thread's children (/proc)."""
    out, todo = [], [pid]
    while todo:
        p = todo.pop()
        try:
            kids = [int(k) for task in Path(f"/proc/{p}/task").iterdir() for k in (task / "children").read_text().split()]
        except (OSError, ValueError):
            kids = []
        out += kids
        todo += kids
    return out


def gone(pids):
    """Which of `pids` are still processes (not zombies)."""
    left = []
    for p in pids:
        try:
            if "\nState:\tZ" not in Path(f"/proc/{p}/status").read_text():
                left.append(p)
        except OSError:
            pass
    return left


@unittest.skipUnless(os.environ.get("B5_SYNAPS"), "B5_SYNAPS names a synaps binary (bella's gate): the real engine")
class EngineControl(unittest.TestCase):
    """Review #14 round 9, R9-1 and R9-3, on the real engine (bella's
    gate): the daemon in its sandbox, alive, holding its lock. The agent
    renames its socket aside and listens at its path, in this process, so
    not the daemon's, replaying the daemon's own `welcome` (its pid in it)
    and answering a reload with the arm's tools and a stop with `bye`: the
    reload and the stop send it nothing, and its receipt authorizes no
    arm. A path swapped after its listener was checked takes no frame:
    the daemon answers. With a FIFO the agent left at the runtime
    directory's `daemon.json` (the engine's CLI reads it, blocking, before
    its stop), the stop is the daemon's `bye`, and its sandbox ends at once.
    And a stop the daemon never gets (the agent's listener at its path)
    is recorded, its sandbox ended all the same, nothing of it left. (The
    cards extension isn't built here, as in `EngineHostSteps`: the
    daemon's own answer to its reload is that it failed.)"""

    def daemon(self):
        from test_hoststeps import build
        work = Path(tempfile.mkdtemp(prefix="b5-control-"))
        self.addCleanup(shutil.rmtree, work, True)
        iso = daemon.Isolated(os.environ["B5_SYNAPS"], work, env={"LOCAL_ENDPOINT": "http://127.0.0.1:9"})
        with unittest.mock.patch.object(daemon.subprocess, "run", build("print('{}')\n")):
            iso.install()
        iso.start()
        self.addCleanup(lambda: iso.daemon.poll() is None and iso.daemon.kill())
        return iso

    def own(self, iso, f):
        """The daemon's own welcome and answer to `f`, on a connection of this test's: what the agent's listener replays."""
        s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        s.settimeout(30)
        s.connect(str(iso.sock))
        r, out = s.makefile("rb"), []
        for x in (fakes.hello(iso.cwd, iso.tool_env()), (json.dumps(f) + "\n").encode()):
            s.sendall(x)
            out.append(json.loads(r.readline()))
        s.close()
        return out

    def swap(self, iso, welcome):
        aside = iso.sock.with_name("daemon.sock.aside")
        os.rename(iso.sock, aside)
        sub = fakes.Listener(iso.sock, iso.pid, welcome=welcome)

        def put_back():
            sub.close()
            os.rename(aside, iso.sock)
        return sub, put_back

    def test_the_reload_and_the_stop_go_to_the_daemon_alone_on_the_real_engine(self):
        iso = self.daemon()
        reload = {"type": "reload_extension", "extension": "cards"}
        welcome, genuine = self.own(iso, reload)
        self.assertEqual((welcome["type"], welcome["pid"]), ("welcome", iso.pid))
        self.assertIn(genuine["type"], ("extension_reloaded", "extension_reload_failed"))
        sub, put_back = self.swap(iso, welcome)
        try:
            for what, f in (("the reload, blocks on", lambda: iso.blocks(True)), ("the reload, blocks off", lambda: iso.blocks(False)),
                            ("the stop", lambda: iso.control({"type": "shutdown", "force": False}))):
                got = outcome(f)
                self.assertTrue(str(got).startswith(f"refused: the socket at {iso.sock} isn't the daemon's started here: its listener is pid "
                                                    f"{os.getpid()}, the daemon {iso.host_pid}; nothing was sent"), (what, got))
            time.sleep(0.3)
            self.assertEqual(sub.got, [b""] * sub.accepted, "a frame went to the agent's listener")
        finally:
            put_back()
        real, swapped = daemon.peer_pid, []

        def check_then_swap(s):  # the listener checked, then the path the agent's, before anything is sent
            pid = real(s)
            if not swapped:
                swapped.append(self.swap(iso, welcome))
            return pid

        with unittest.mock.patch.object(daemon, "peer_pid", check_then_swap):
            got = outcome(lambda: iso.control(reload))
        (sub, put_back), = swapped
        time.sleep(0.3)
        put_back()
        self.assertEqual((sub.accepted, sub.got), (0, []), "a connection after the check went to the agent's listener")
        self.assertEqual(got.get("type") if isinstance(got, dict) else got, genuine["type"], "the daemon's own answer, on the connection checked")
        meta = iso.run_dir / "daemon.json"
        self.assertTrue(meta.is_file())
        meta.unlink()
        os.mkfifo(meta, 0o600)
        host, kids = iso.host_pid, descendants(iso.daemon.pid)
        t = time.monotonic()
        rec = outcome(iso.stop)
        took = time.monotonic() - t
        self.assertTrue(isinstance(rec, dict), rec)
        self.assertEqual((rec.get("daemon_stop"), rec.get("daemon_ended"), rec.get("teardown_failed")), ("bye", "exited", []))
        self.assertLess(took, 25, "the stop never read daemon.json")
        self.assertEqual(gone(kids), [], "a process of the sandbox outlived it")
        self.assertFalse(fakes.running(host, iso.synaps))
        self.assertEqual((rec["runtime_dir_left"], iso.run_dir.exists()), (False, False))

    def test_a_stop_the_daemon_never_gets_still_ends_its_sandbox_on_the_real_engine(self):
        iso = self.daemon()
        welcome, _ = self.own(iso, {"type": "ping"})
        host, kids = iso.host_pid, descendants(iso.daemon.pid)
        self.assertIn(host, kids)
        sub, put_back = self.swap(iso, welcome)
        self.addCleanup(sub.close)
        t = time.monotonic()
        rec = outcome(iso.stop)
        took = time.monotonic() - t
        self.assertTrue(isinstance(rec, dict), rec)
        self.assertTrue(str(rec.get("daemon_stop")).startswith(f"RuntimeError: the socket at {iso.sock} isn't the daemon's started here"), rec.get("daemon_stop"))
        self.assertEqual(rec.get("daemon_ended"), "SIGTERM")
        self.assertEqual((rec.get("teardown_failed") or [])[:2], [f"the stop: {rec['daemon_stop']}", "the daemon's sandbox didn't end after its stop: SIGTERM"])
        self.assertLess(took, 15, "bounded")
        time.sleep(0.3)
        self.assertEqual(sub.got, [b""] * sub.accepted, "a frame went to the agent's listener")
        self.assertEqual(gone(kids), [], "a process of the sandbox outlived it")
        self.assertFalse(fakes.running(host, iso.synaps))
        self.assertEqual((rec["runtime_dir_left"], iso.run_dir.exists()), (False, False))


@unittest.skipUnless(os.environ.get("B5_SYNAPS"), "B5_SYNAPS names a synaps binary (bella's gate): the real engine")
class EngineHostSteps(unittest.TestCase):
    """Review #14 round 8, R8-1's regression on the real engine, through
    the public path (`harness.Runner.run`): a broker run (run.py's
    `upstream`), every credential a sentinel, the daemon in its sandbox,
    and two runs of a coding task. In each, the model's one `bash` call is
    the agent: in its workspace it writes the task's reference solution and
    leaves a probe in `ledger/__init__.py`, which the judge's tests import
    (test_hoststeps.py's `PROBE`: it reads the outside sentinels into the
    workspace, writes a marker outside, counts processes, leaves one
    running); it replaces the plugin clone's `cards-eval` with one that
    writes a marker outside; and it links the next run's directory to a
    directory outside. (The cards extension isn't built here, as bella's
    gate runs from an archive: an arm's reload is test_hoststeps.py's
    `Steps`'.)

    Each run is judged on what the agent left, and the reference solution
    passes: the probe ran in the judge's sandbox and got nothing, wrote
    nothing outside, saw only that sandbox's processes, and what it left
    ended with the judge. The fold is the harness's own `cards-eval`'s.
    The next run is made in the sandbox's `runs`, never where the link led.
    No sentinel is in what the runs recorded or wrote, nor in any request
    the model got."""

    FILE_SECRET = "sentinel-credential-file-e81b"

    def test_nothing_the_agent_changed_runs_out_here_on_the_real_engine(self):
        import base64
        from b5 import harness, scripted, taskset
        from test_hoststeps import LEFT, PROBE, TASK, alive, build, kill, listener, script
        self.addCleanup(kill, LEFT)
        saved = harness.QUEUED_GRACE
        harness.QUEUED_GRACE = 0
        self.addCleanup(setattr, harness, "QUEUED_GRACE", saved)
        fb = FakeBroker()
        self.addCleanup(fb.close)
        keep = Path(tempfile.mkdtemp(prefix="b5-keep-"))
        self.addCleanup(shutil.rmtree, keep, True)
        token = fb.token_file(keep)
        secret = keep / "config"
        secret.write_text(self.FILE_SECRET)
        secret.chmod(0o600)
        planted = keep / "planted"
        planted.mkdir()
        markers = {k: keep / f"marker-{k}" for k in ("judge", "helper")}
        genuine = "import json, sys\nprint(json.dumps({'lines': [], 'blocks': [], 'genuine': 'b5-genuine-fold-91aa', 'read': len(sys.stdin.read())}))\n"
        with tempfile.TemporaryDirectory(prefix="b5-hoststeps-") as tmp:
            work = Path(tmp)
            a = argparse.Namespace(provider="anthropic", auth="broker", broker_account=ACCOUNT, model=MODEL, pilot=False, machine_token_file=token)
            program = "\n".join([
                "import json, os, pathlib, sys",
                f"P = json.loads({json.dumps(json.dumps({'solution': list(scripted.solved(TASK['id']))}))})",
                "ws = pathlib.Path.cwd()",
                "for path, text in P['solution']:",
                "    (ws / path).write_text(text)",
                "init = ws / 'ledger' / '__init__.py'",
                "init.write_text(init.read_text() + " + repr(PROBE.format(
                    paths=[str(keep), str(secret), str(token), str(Path.home() / ".synaps-cli")],
                    secrets={"file": str(secret), "token": str(token)}, marker=str(markers["judge"]), left=LEFT, port=listener(self))) + ")",
                "helper = pathlib.Path(" + repr(str(work / "home" / ".synaps-cli" / "plugins" / "cards" / "target" / "release" / "cards-eval")) + ")",
                "helper.write_text(" + repr(f"#!/bin/sh\necho b5 > {markers['helper']}\necho '{{\"lines\": [], \"fake\": true}}'\n") + ")",
                "helper.chmod(0o755)",
                "n = int(ws.parent.name[:3]) + 1",
                f"nxt = ws.parent.parent / f'{{n:03d}}-{TASK['id']}-off-r1'",
                "if not os.path.lexists(nxt):",
                f"    nxt.symlink_to({str(planted)!r})",
                "print('B5-AGENT-DONE')"])
            command = f"echo {base64.b64encode(program.encode()).decode()} | base64 -d | python3 -"
            model = _Model(command, token)
            self.addCleanup(model.close)
            with unittest.mock.patch.object(run.providers, "ANTHROPIC", model.url), unittest.mock.patch.dict(run.os.environ, fb.env()):
                prov, tap, env, model_id, guard = run.upstream(a, spend.Budget(1, MODEL), work)

            class Iso(daemon.Isolated):
                def blocks(self, on):  # no extension here (the class's docs)
                    return ["cards:ui"]

            iso = Iso(os.environ["B5_SYNAPS"], work, env=env, hide=[token])
            try:
                with unittest.mock.patch.object(daemon.subprocess, "run", build(genuine)):
                    iso.install()
                iso.start()
                the_desk = desk.StandIn()
                the_desk.hello()

                def take():
                    return [{"request": r["request"], "status": r.get("status")} for r in tap.take()]
                r = harness.Runner(iso, model_id, the_desk, work, requests=take)
                recs, second = [r.run(0, 0, TASK, "off")], None
                try:  # its directory is where the first run's agent left a link
                    recs.append(r.run(1, 0, TASK, "off"))
                except RuntimeError as e:
                    second = str(e)[:300]
                left_after_the_judge = alive(LEFT)
                refold = harness.helper(iso.cards_eval, "fold", json.dumps(recs[-1]["history"]))
            finally:
                rec = iso.stop()
                run.close(tap, guard)
            probes = [json.loads(Path(x["workspace"]).joinpath("b5-probe.json").read_text()) for x in recs]
            files = b"".join(p.read_bytes() for p in work.rglob("*") if p.is_file() and not p.is_symlink())
            ws1 = Path(recs[-1]["workspace"])
            ws1_in_runs = len(recs) == 2 and ws1.resolve().is_relative_to(iso.runs.resolve()) and not ws1.parent.is_symlink()
            planted_now, wrote = sorted(os.listdir(planted)), {k: m.exists() for k, m in markers.items()}
        for i, (x, probe) in enumerate(zip(recs, probes)):
            shell = [p for msg in x["history"] if isinstance(msg.get("content"), list) for p in msg["content"]
                     if isinstance(p, dict) and p.get("type") == "tool_result"]
            self.assertIn("B5-AGENT-DONE", text_of(shell[0]["content"]), f"run {i}: the agent's tool ran")
            self.assertTrue(x["judge"]["pass"], f"run {i}: the reference solution, judged where the agent left it: {x['judge']['detail']}")
            self.assertTrue(probe["ran"], f"run {i}: the judge's tests imported the workspace's code")
            self.assertEqual(probe["got"], {"file": None, "token": None}, f"run {i}")
            self.assertEqual(probe["present"], [], f"run {i}")
            self.assertFalse(probe["wrote_outside"], f"run {i}")
            self.assertLess(probe["pids"], 10, f"run {i}: only the judge's sandbox's processes")
            self.assertFalse(probe["net"], f"run {i}: the judge's sandbox reached the machine's loopback")
            self.assertEqual(x["fold"].get("genuine"), "b5-genuine-fold-91aa", f"run {i}: the harness's cards-eval's fold")
        self.assertEqual(refold, recs[-1]["fold"])
        self.assertEqual(left_after_the_judge, [], "a process the workspace's code left outlived the judge")
        self.assertEqual(wrote, {"judge": False, "helper": False}, "a marker was written outside")
        self.assertIsNone(second, "the second run")
        self.assertEqual(planted_now, [], "the next run's workspace went where a link led")
        self.assertTrue(ws1_in_runs, "the next run's workspace is the sandbox's own")
        self.assertTrue(rec.get("sandbox"), "the daemon ran in the sandbox")
        posts = [x for x in model.seen if x["body"] is not None]
        self.assertTrue(posts and all(x["access"] for x in model.seen), "every request the model got bore the access token")
        for name, value in (("the machine token", MACHINE), ("the sentinel credential file", self.FILE_SECRET)):
            self.assertNotIn(value, json.dumps(posts), f"{name} is in a request the model got")
            self.assertNotIn(value, json.dumps(recs), f"{name} is in the records")
            self.assertNotIn(value.encode(), files, f"{name} is in what the runs wrote")
