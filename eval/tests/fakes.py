"""Fakes for the broker's tests (test_broker.py, test_harness.py): a Synaps
auth broker with its usage snapshots, and a provider behind it, on one
loopback server. Every credential here is a sentinel, never a real one."""

import json
import os
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

# Sentinels: each names what it stands for, so a leak says what leaked.
MACHINE = "sentinel-machine-token-0f3c9a"
ACCESS = "sentinel-access-token-7d21b4"
ACCOUNT = "inference2"


def window(wid="seven_day", percent=14.0, kind="account", model=None, severity="normal", **over):
    """A usage window, as the broker serializes one (SynapsCLI `0a71ea0d`, `core/auth/usage.rs` 374-395)."""
    scope = {"kind": kind, **({"model": model} if kind == "model" and model else {}), **({"feature": model or wid} if kind == "feature" else {})}
    used = {"state": "valid", "percent": percent} if percent is not None else {"state": "unknown", "reason": "missing"}
    return {"id": wid, "label": wid, "scope": scope, "duration_secs": 604800, "used_percent": used, "used": None, "limit": None,
            "reset_at": None, "reset_kind": "rolling", "limit_reached": None,
            "limit_status": {"name": "x", "severity": severity, "active": True}, **over}


def snapshot(account=ACCOUNT, windows=None, observed_at=None, **over):
    """A usage snapshot with headroom (`usage.rs` 493-522), unless `over` says otherwise."""
    return {"schema_version": 1, "provider": "anthropic", "account": account,
            "observed_at": int(time.time() * 1000) if observed_at is None else observed_at, "plan": "max", "limit_reached": None,
            "windows": [window()] if windows is None else windows, "model_availability": [], "credits": None, "banked_resets": None,
            "identity_prefix": None, "notes": [], **over}


def token_file(where, machine=MACHINE):
    """A machine token's file, in directory `where`, as the harness takes it
    (review #14 round 7, R7-1): a 0600 file holding the token alone."""
    path = Path(where) / "machine.token"
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w") as f:
        f.write(machine + "\n")
    return str(path)


class FakeBroker:
    """A broker (`GET /token`, `GET /usage/snapshot`) and a provider (`POST
    /v1/…`) on one loopback server. `/token` vends `ACCESS` for `account`
    to a request bearing `machine`, else 401; `usage()` is the snapshot's
    `(status, body)`; `/v1/messages/count_tokens` answers `{"input_tokens":
    count}` to a request bearing `ACCESS`, else 401. `seen` holds each
    request's method, route, query, whether its bearer was the machine token
    or the access token, and its body.

    And what a test makes of it: `redirect` maps a GET route to the
    `(status, location)` it answers instead (review #14 round 7, R7-2);
    `ttl_ms`, when set, is every vended token's life, so a client renews it
    as often as it asks; `refuse_counts` is how many count requests to
    answer 401 next; `hold`, when set, is an event `/token` waits on before
    it answers (`held` is set once one waits); `count_reply`, when set, is
    asked of each count request's body, and what it returns that isn't
    None is the answer instead (`special`: review #14 round 8, R8-4), and
    `token_reply`, when set, is `/token`'s; a `usage()` whose status is
    `"cut"` answers its snapshot cut short."""

    def __init__(self, machine=MACHINE, account=ACCOUNT, usage=None, count=42):
        self.seen, self.machine, self.account, self.count = [], machine, account, count
        self.usage = usage or (lambda: (200, snapshot(account)))
        self.redirect, self.ttl_ms, self.refuse_counts, self.hold, self.held = {}, None, 0, None, threading.Event()
        self.count_reply = self.token_reply = None
        fake = self

        class H(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_GET(self):
                route, _, query = self.path.partition("?")
                auth = self.headers.get("authorization")
                fake.seen.append({"method": "GET", "route": route, "query": urllib.parse.parse_qs(query),
                                  "machine": auth == f"Bearer {fake.machine}", "access": auth == f"Bearer {ACCESS}", "body": None})
                if auth != f"Bearer {fake.machine}":
                    return self.reply(401, {"error": "unauthorized"})
                if route in fake.redirect:
                    status, where = fake.redirect[route]
                    self.send_response(status)
                    self.send_header("location", where)
                    self.send_header("content-length", "0")
                    return self.end_headers()
                if route == "/token" and fake.token_reply is not None:
                    return self.special(*fake.token_reply)
                if route == "/token":
                    if fake.hold is not None:
                        fake.held.set()
                        fake.hold.wait(30)
                    life = {"ttl_ms": fake.ttl_ms} if fake.ttl_ms else {"expires": int(time.time() * 1000) + 3_600_000}
                    return self.reply(200, {"access_token": ACCESS, **life, "account": fake.account})
                if route == "/usage/snapshot":
                    status, body = fake.usage()
                    return self.special("cut", body) if status == "cut" else self.reply(status, body)
                self.reply(404, {"error": "no route"})

            def do_POST(self):
                route = self.path.partition("?")[0]
                auth = self.headers.get("authorization") or (f"Bearer {ACCESS}" if self.headers.get("x-api-key") else None)
                body = json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)) or b"null")
                fake.seen.append({"method": "POST", "route": route, "query": {}, "machine": auth == f"Bearer {fake.machine}",
                                  "access": auth == f"Bearer {ACCESS}", "body": body})
                if auth != f"Bearer {ACCESS}":
                    return self.reply(401, {"error": "unauthorized"})
                if route in fake.redirect:
                    status, where = fake.redirect[route]
                    self.send_response(status)
                    self.send_header("location", where)
                    self.send_header("content-length", "0")
                    return self.end_headers()
                if route.endswith("/count_tokens") and fake.refuse_counts > 0:
                    fake.refuse_counts -= 1
                    return self.reply(401, {"type": "error", "error": {"type": "authentication_error", "message": "expired"}})
                how = fake.count_reply(body) if route.endswith("/count_tokens") and fake.count_reply is not None else None
                if how is not None:
                    return self.special(*how)
                self.reply(200, {"input_tokens": fake.count})

            def special(self, kind, value):
                """An answer of `kind`: `json`, `value` as a 200's body; `status`, a refusal with that status; `cut`, a
                200 cut short, by its `length` (a content-length past what's sent) or `chunked` (a chunk past it)."""
                if kind == "json":
                    return self.reply(200, value)
                if kind == "status":
                    return self.reply(value, {"type": "error", "error": {"type": "invalid_request_error", "message": "refused"}})
                self.send_response(200)
                self.send_header("content-type", "application/json")
                self.send_header(*(("content-length", "64") if value == "length" else ("transfer-encoding", "chunked")))
                self.end_headers()
                self.wfile.write(b'{"input_tokens": 4' if value == "length" else b'40\r\n{"input_tokens": 4')
                self.close_connection = True

            def reply(self, status, body):
                raw = body if isinstance(body, bytes) else json.dumps(body).encode()
                self.send_response(status)
                self.send_header("content-type", "application/json")
                self.send_header("content-length", str(len(raw)))
                self.end_headers()
                self.wfile.write(raw)

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), H)
        threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True).start()
        self.url = f"http://127.0.0.1:{self.server.server_address[1]}"

    def env(self):
        """The harness's environment for a broker run on this broker: its
        address alone. The machine token is a file's (`token_file`), never
        the environment's (review #14 round 7, R7-1)."""
        return {"SYNAPS_AUTH_ENDPOINT": self.url}

    def token_file(self, where):
        """This broker's machine token's file, in directory `where` (`token_file`)."""
        return token_file(where, self.machine)

    def routes(self, method=None):
        return [s["route"] for s in self.seen if method is None or s["method"] == method]

    def close(self):
        self.server.shutdown()
        self.server.server_close()


class Elsewhere:
    """Another origin (review #14 round 7, R7-2): it records every request
    that reaches it, its method, path and whether it bore any bearer or key,
    and answers each as a broker would a token request, so a client that
    followed a redirect here would be seen to have got one."""

    def __init__(self):
        self.seen = []
        where = self

        class H(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_GET(self):
                self.note()

            def do_POST(self):
                self.rfile.read(int(self.headers.get("content-length") or 0))
                self.note()

            def note(self):
                auth = self.headers.get("authorization") or self.headers.get("x-api-key")
                where.seen.append({"method": self.command, "path": self.path, "bearer": auth})
                raw = json.dumps({"access_token": "elsewhere", "expires": int(time.time() * 1000) + 3_600_000, "input_tokens": 1}).encode()
                self.send_response(200)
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
