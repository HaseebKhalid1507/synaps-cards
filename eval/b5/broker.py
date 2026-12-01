"""A Synaps auth broker's credential, kept from the agent, and the pinned
account's headroom (review #14 round 6, R6-1 and R6-2; round 7, R7-1 to
R7-4).

**The machine token** (R7-1) is read from its file (`read_token`,
`--machine-token-file`), never the environment: a process's starting
environment stays readable in `/proc/<pid>/environ` for its life, whatever
it pops later, so a broker run with `SYNAPS_MACHINE_TOKEN` in its
environment is refused. The file must be a regular file of the user's,
not a symlink and with no other name (a hard link), that no one else can
read or write (0600 or tighter), holding the token alone. It is held in
the harness's memory, by the relay alone, and no tool can reach that: the
daemon and everything it starts, and every step of the harness's on the
sandbox's files, run in a sandbox, in a PID namespace without the harness
and with none of the user's files, the token's file included (daemon.py's
"The sandbox" and "The harness's own steps"). Where the file may be: the
sandbox's mounts are checked against it, read-only ones too, so a file in
`/usr` or `/etc` (or the run's own directories) is refused before the
daemon is made (review #14 round 8, R8-2); anywhere else, the home
included, it isn't in the sandbox.

**The relay** (`Relay`) is a broker run's credential boundary: the
daemon gets the relay's loopback address and a token minted for this run
(`Relay.token`, 32 random bytes), and so do the harness's own calls
(run.py's `upstream`). A request is relayed only if it carries the run's
token, is one the engine or the harness makes (`GET /token`, `GET
/usage/snapshot`), and names exactly the provider (`anthropic`) and the
pinned account. The machine token replaces the run's on the way out.
Anything else is refused before it reaches the broker. `/token` is
rate-guarded (`TOKEN_LIMIT` a minute, then 429 with a `retry-after`), so a
confused client can't hammer the shared broker. `log` keeps each
request's method, route and status, never a header, a query's values or a
body (a `/token` body is an access token).

**No redirect** (R7-2). Every request of the harness's that bears a
credential (the relay's on the machine token, a real run's own on the
run's token, an access token or a key, and the tap's on the daemon's)
goes through `urlopen`, which follows no redirect: a bearer is never
replayed to a `location`, on another origin or this one, past the route
and account the request was checked for (SynapsCLI `0a71ea0d`'s broker
client is no-redirect for the same reason, `core/auth/broker.rs`
4745-4753). The relay answers a broker's 3xx with a 502, and the tap a
provider's, neither passing the `location` on to a client that could
follow it.

**Its lifetime** (R7-3). `close()` revokes the run's token first: from
then on every request is refused (401), on a connection accepted before
too, and nothing more reaches the broker. A request in flight has
`DRAIN_S` to finish, and its answer is dropped (a 401), never delivered;
then every connection still open is cut and the machine token let go
(Python can't wipe a string: the reference is dropped). The relay keeps
no connection alive past one reply (`connection: close`). A real run
closes it only after its report is written (run.py's `real`, R7-5): the
report's counting fetches tokens too, and by then the daemon's sandbox,
and every process the agent started in it, is gone.

**What a tool can still reach** (the accepted residual, as in any Synaps
session): the daemon's own environment, inside its sandbox, holds the
relay's address and the run's token, so a tool the agent runs could fetch
an access token of the pinned account through the relay while it lives.
That token is short-lived and the provider's, and revoking the relay can't
revoke one already fetched (it lives to its own expiry). The `/token`
limit bounds the fetching, not what a fetched token is used for. Neither
the machine token, nor any file or process of the user's outside the
sandbox, is in a tool's reach.

**Headroom** (`headroom`, `Guard`). The engine never holds an account the
user chose (SynapsCLI `0a71ea0d`, `core/auth/broker.rs` 2549-2567 and
4347-4352: the pinned route goes straight to the account's token, past
auto-selection's holds), so a pinned run checks its account itself. It
checks before anything is spent (the preflight, before the desk, the daemon,
the calibration and any task) and again before every run of the plan. A
reading is the broker's normalized usage snapshot (`GET
/usage/snapshot?provider=anthropic&account=LABEL`; `core/auth/usage.rs`
493-522). It has headroom only if all of these hold; anything else
refuses, so an unreadable, stale, partial or malformed reading fails
closed:
- it was read (HTTP 200, a JSON object, no NaN or Infinity in it) and is
  the pinned account's (`provider` and `account`);
- it is the schema (`malformed`, R7-4), checked whole before any window
  is chosen: `schema_version` 1; `windows` and `model_availability`
  lists; every window an object with an id, a scope of the schema's
  (`account`, `model` naming one, `feature` naming one; `usage.rs`
  353-361), a `used_percent` valid (a finite number in 0..=100: the
  engine's `UsedPercent::from_f64`, 318-328, clamps an overrun to 100 and
  keeps anything else unknown) or unknown with its reason, and a
  `limit_reached` and `limit_status` of their types or null; every
  availability entry naming a model and one of the schema's words. A
  window this guard can't read could be the one that binds, so it isn't
  passed over. Fields it doesn't read are left alone, and a well-formed
  window of another model's or a feature's is ignored, as the engine's
  verdict ignores it. Every JSON value gets a reason, never an error
  (review #14 round 8, R8-3): a scope's kind of any type, a percent of
  any size (an integer is compared as one, never made a float);
- it is fresh: `observed_at`, an integer, at most `MAX_AGE_MS` old and at most
  `SKEW_MS` ahead of this clock (the broker never serves a reading over
  60 s old, `broker.rs` 2027; the minute ahead is for two machines'
  clocks);
- the provider flags no exhaustion (`limit_reached`,
  `spend_control_reached`);
- it has an account window, and every window that applies (the
  account's, and a model's that names the run's model, as the engine
  matches them: `quota_policy.rs` 133-155) has a valid percent under
  `REFUSE_AT`, no `limit_reached` and no `critical` severity; an unknown
  percent refuses;
- the provider's availability for the run's model, if it reports one, is
  `available`.
A refusal at the preflight ends the invocation, nothing spent. One during
the run stops it as the budget does (run.py's `run_all`), its records
kept: an incomplete experiment, never eligible (report.py). A reading the
guard can't evaluate at all (a body cut short, or anything this guard
didn't foresee) is a refusal too, recorded with its error's type
(`Guard.check`), never an error that skips the stop's report. Every reading
is recorded, nonsecret (`headroom.jsonl`: when, the account,
`observed_at`, each applying window's id, percent and severity, and the
verdict). A snapshot holds no credential (`usage.rs` 493: "secret-free").

**How often** (round 14: infrastructure, a disclosed change; nothing of
the method, and no reading's verdict above). The usage endpoint is rate
limited, and the broker answers its 429 with a 502 (SynapsCLI
`0a71ea0d`: `core/auth/usage.rs` 228 makes it a `BrokerError::Transport`,
which `src/cmd/auth_broker.rs` 1173-1187 answers with a 502, its body
"broker transport error: usage: usage endpoint rate limited (HTTP 429,
…)"). Read before every run, about every 25 s, the full run at `dc3154a`
met it on its 21st read in 11 minutes and stopped; the endpoint still
refused the account six minutes later, and not 13 minutes later
(eval/evidence/headroom-pacing.md). So:
- a reading with headroom is re-used, recorded with `reused` (the check it
  was read for), by every check until its `observed_at` is `REUSE_MS` (4
  minutes) old, inside `MAX_AGE_MS`: every run still starts on a reading
  the rules above call fresh, and the endpoint is read about once in 4
  minutes. The preflight reads (there is nothing to re-use), and so does
  the check before a real run's calibration, its first paid step (`fresh`).
  A refusal is never re-used, nor the reading before it: the next check
  reads;
- an unusable reading whose status the endpoint or the broker may lift
  (`WAITED_ON`: 429, and the broker's 502, 503 or 504) is waited out: read
  again after 60, 120, 240, then every 300 s (`BACKOFF_S`), for at most
  `WAIT_S` (30 minutes) in all, the last wait cut to the bound. Each such
  reading is recorded with its `wait_s`, and nothing runs while it waits.
  The broker holds a failed read too (`usage_reads.rs` 9-13 and 221-247: a
  read inside its hold is answered with the same failure and asks the
  endpoint nothing; the holds back off 2, 4, 8, then 10 minutes, or a
  longer `retry-after`), so most of these reads cost the endpoint nothing,
  and the bound leaves it about five;
- everything else decides as before, at once: a usable reading with no
  headroom, any other unusable one (an unreadable 200, a 500, a 4xx, no
  answer from the relay) refuses, and so does a reading still unusable at
  the bound, its message saying how long it waited and how many reads.
Fail closed, as before: no run starts without a reading that has headroom
and is under `REUSE_MS` old, and the plan stops on any other.
"""

import http.client
import json
import math
import os
import secrets
import socket
import stat
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PROVIDER = "anthropic"


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    """A redirect isn't followed (module docs, "No redirect"): a 3xx comes
    back as the HTTPError it is."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


_OPENER = urllib.request.build_opener(_NoRedirect)


def urlopen(req, timeout):
    """`urllib.request.urlopen`, following no redirect (module docs, "No
    redirect"): every request of the harness's that bears a credential
    goes through it."""
    return _OPENER.open(req, timeout=timeout)


def redirect(status):
    """Whether `status` is a redirect's."""
    return status is not None and 300 <= status < 400
REFUSE_AT = 90.0  # a window this used (percent) or more refuses (module docs)
MAX_AGE_MS = 5 * 60 * 1000
SKEW_MS = 60 * 1000
# How often the usage endpoint is read (module docs, "How often"; round 14): infrastructure, never a reading's verdict.
REUSE_MS = 4 * 60 * 1000  # a reading with headroom is re-used while its observed_at is younger than this: inside MAX_AGE_MS
WAITED_ON = (429, 502, 503, 504)  # an unusable reading's statuses that the endpoint or the broker may lift: read again
BACKOFF_S = (60, 120, 240, 300)  # the waits before each read again, the last repeated
WAIT_S = 30 * 60  # the waits' bound, in all: then a reading still unusable refuses
SLEEP = time.sleep  # how a guard waits, unless it is given how (the suite's never waits: tests/fakes.py)


def read_token(path):
    """The machine token, read from `path` (module docs, "The machine
    token"): a regular file of this user's, never a symlink, with no other
    name (a hard link elsewhere would be the same file where the sandbox
    may show it: daemon.py's "The sandbox"), that no one else can read or
    write (0600 or tighter), holding the token alone.
    Raises ValueError naming what's wrong, never the content. Its owner
    and mode are POSIX's (elsewhere a broker run can't start its daemon:
    the sandbox is Linux's)."""
    if not path:
        raise ValueError("no file is named (--machine-token-file PATH)")
    try:
        # Never a symlink; never blocking on a FIFO (refused next: not a regular file).
        fd = os.open(path, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_CLOEXEC", 0) | getattr(os, "O_NONBLOCK", 0))
    except OSError as e:
        raise ValueError(f"its file can't be opened: {e.strerror} (a symlink isn't followed)") from None
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode):
            raise ValueError("its file isn't a regular file")
        posix = os.name == "posix"
        if posix and st.st_uid != os.geteuid():
            raise ValueError("its file isn't yours")
        if posix and st.st_mode & 0o077:
            raise ValueError(f"its file is open to others (mode {stat.S_IMODE(st.st_mode):04o}): chmod 600 it")
        if posix and st.st_nlink != 1:
            raise ValueError(f"its file has other names ({st.st_nlink} hard links): the sandbox could show one")
        raw = b""
        while chunk := os.read(fd, 65536):
            raw += chunk
    finally:
        os.close(fd)
    try:
        token = raw.decode("utf-8").strip()
    except UnicodeDecodeError:
        raise ValueError("its file isn't UTF-8") from None
    if not token or any(c.isspace() for c in token):
        raise ValueError("its file doesn't hold one token alone")
    return token


class Relay:
    """The run's broker boundary (module docs): `url` and `token` are what
    the daemon and the harness's own calls get. Its repr names the endpoint
    and the account, never a token."""

    ROUTES = ("/token", "/usage/snapshot")
    TOKEN_LIMIT = 30  # /token requests a minute
    DRAIN_S = 5.0  # how long close() lets a request in flight finish (its answer dropped) before it cuts the connection

    def __init__(self, endpoint, machine_token, account, clock=time.monotonic):
        if not (endpoint and machine_token and account) or account == "auto":
            raise ValueError("a relay takes the broker's endpoint, its machine token and an account label (not auto)")
        self.endpoint, self._machine, self.account, self.clock = endpoint.rstrip("/"), machine_token, account, clock
        self.token = secrets.token_hex(32)  # the run's: revoked when the relay closes (module docs, "Its lifetime")
        self.log, self._recent, self._lock = [], [], threading.RLock()
        self.closed, self._conns, self._busy = False, set(), 0
        relay = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *a):
                pass

            def setup(self):
                super().setup()
                with relay._lock:
                    relay._conns.add(self.connection)

            def finish(self):
                try:
                    super().finish()
                finally:
                    with relay._lock:
                        relay._conns.discard(self.connection)

            def do_GET(self):
                relay._serve(self)

            def do_POST(self):
                self.rfile.read(int(self.headers.get("content-length") or 0))
                relay._serve(self)

        class Server(ThreadingHTTPServer):
            def handle_error(self, request, client_address):
                pass  # a connection cut at close (module docs, "Its lifetime"): nothing to say

        self.server = Server(("127.0.0.1", 0), Handler)
        threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True).start()

    def __repr__(self):
        return f"Relay({self.endpoint!r}, account={self.account!r})"

    @property
    def url(self):
        return f"http://127.0.0.1:{self.server.server_address[1]}"

    def refuses(self, method, path, authorization):
        """Why a request isn't relayed, `(status, reason)`, or None."""
        if self.closed:
            return 401, "the relay is closed"
        if authorization != f"Bearer {self.token}":
            return 401, "not this run's token"
        route, _, query = path.partition("?")
        if method != "GET" or route not in self.ROUTES:
            return 403, "not a route the run takes"
        if urllib.parse.parse_qs(query, keep_blank_values=True) != {"provider": [PROVIDER], "account": [self.account]}:
            return 403, "not this run's provider and account"
        if route == "/token":
            with self._lock:
                now = self.clock()
                self._recent[:] = [t for t in self._recent if now - t < 60] + [now]
                if len(self._recent) > self.TOKEN_LIMIT:
                    return 429, f"over {self.TOKEN_LIMIT} /token a minute"
        return None

    def _serve(self, h):
        route = h.path.partition("?")[0]
        with self._lock:  # admitted, or not, as one step with close's revocation
            why = self.refuses(h.command, h.path, h.headers.get("authorization"))
            machine = self._machine
            if why is None:
                self._busy += 1
        if why is not None:
            status, body = why[0], _error(why[1])
            headers = [("retry-after", "30")] if status == 429 else []
        else:
            try:
                status, body, headers = self._relay(h.path, machine)
            finally:
                with self._lock:
                    self._busy -= 1
                    late = self.closed
            if late:  # closed while in flight: its answer is dropped (module docs, "Its lifetime")
                status, body, headers = 401, _error("the relay is closed"), []
        with self._lock:  # before the reply: whoever has it can read its line
            self.log.append({"method": h.command, "route": route, "status": status})
        _reply(h, status, body, headers)

    def _relay(self, path, machine):
        """The broker's answer to `path`, on the machine token: `(status,
        body, headers)`. A redirect isn't followed, nor passed on (module
        docs, "No redirect")."""
        req = urllib.request.Request(self.endpoint + path, method="GET",
                                     headers={"authorization": f"Bearer {machine}", "accept": "application/json"})
        try:
            try:
                resp = urlopen(req, timeout=60)
            except urllib.error.HTTPError as e:
                resp = e
            with resp:
                status = resp.status if hasattr(resp, "status") else resp.code
                if redirect(status):
                    return 502, _error(f"the broker answered {status}, a redirect: not followed"), []
                return status, resp.read(), [(k, v) for k, v in resp.headers.items() if k.lower() == "retry-after"]
        except (urllib.error.URLError, OSError) as e:
            return 502, _error(f"the broker is unreachable: {type(e).__name__}"), []
        except http.client.HTTPException as e:  # its answer cut short, an error's too: no answer (review #14 round 9, R9-2)
            return 502, _error(f"the broker's answer was cut short or broken ({type(e).__name__})"), []

    def close(self):
        """Revoke the run's token, then stop (module docs, "Its lifetime"):
        from here every request is refused, on a connection accepted before
        too; one in flight has `DRAIN_S` to finish, its answer dropped, then
        every connection is cut and the machine token let go."""
        with self._lock:
            self.closed = True
        self.server.shutdown()
        self.server.server_close()
        end = time.monotonic() + self.DRAIN_S
        while time.monotonic() < end:
            with self._lock:
                if not self._busy:
                    break
            time.sleep(0.02)
        with self._lock:
            conns, self._machine = list(self._conns), None
        for c in conns:
            try:
                c.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass


def _error(why):
    return json.dumps({"error": f"relay: {why}"}).encode()


def _reply(h, status, body, headers=()):
    """One answer, and the connection closed after it (module docs, "Its lifetime")."""
    h.send_response(status)
    h.send_header("content-type", "application/json")
    for k, v in headers:
        h.send_header(k, v)
    h.send_header("content-length", str(len(body)))
    h.send_header("connection", "close")
    h.end_headers()
    h.wfile.write(body)
    h.close_connection = True


# ── Headroom ───────────────────────────────────────────────────────────────


class NoHeadroom(Exception):
    """The pinned account has no headroom, or no reading says it has (module docs)."""


def model_matches(entry, requested):
    """Whether a model-scoped entry names `requested`, as the engine reads
    it (SynapsCLI `0a71ea0d`, `core/auth/quota_policy.rs` 133-155)."""
    seps = "-_/:."
    entry, req = (entry or "").strip().lower(), (requested or "").strip().lower()
    if not entry or not req:
        return False
    if entry == req:
        return True

    def split(s):
        for c in seps[1:]:
            s = s.replace(c, "-")
        return s.split("-")

    want, have = split(entry), split(req)
    if len(want) == 1:
        return want[0] in have

    def is_date(t):
        return len(t) == 8 and t.isdigit()

    for i in range(len(have) - len(want) + 1):
        if have[i:i + len(want)] == want:
            rest = have[i + len(want):]
            if not rest or (len(rest) == 1 and is_date(rest[0])):
                return True
    return False


SCHEMA_VERSION = 1  # the snapshot's (`usage.rs` 495-497) this guard reads
SCOPES = {"account": (), "model": ("model",), "feature": ("feature",)}  # `WindowScope`'s kinds and what each names (353-361)
AVAILABILITY = ("available", "exhausted", "unknown")  # `Availability` (421-427)


def _flag(v):
    return v is None or isinstance(v, bool)


def _name(v):
    return isinstance(v, str) and bool(v)


def _used(u):
    """Whether `u` is a well-formed `UsedPercent` (`usage.rs` 287-328):
    valid, its percent a finite number in 0..=100 (the engine's
    `from_f64` clamps an overrun to 100 and keeps anything else unknown),
    or unknown, with its reason."""
    if not isinstance(u, dict):
        return False
    if u.get("state") == "valid":
        v = u.get("percent")
        if isinstance(v, bool):
            return False
        # An integer is compared as one: making 10**400 a float overflows (review #14 round 8, R8-3).
        return (isinstance(v, int) and 0 <= v <= 100) or (isinstance(v, float) and math.isfinite(v) and 0 <= v <= 100)
    return u.get("state") == "unknown" and isinstance(u.get("reason"), str)


def malformed(snapshot):
    """What isn't the snapshot's schema in `snapshot` (module docs,
    "Headroom"): a list of reasons, each `the snapshot is malformed: …`,
    empty if it is the schema. Every window is checked, whatever it
    applies to; optional fields may be absent or null."""
    why = []
    if snapshot.get("schema_version") != SCHEMA_VERSION:
        why.append(f"schema_version {str(snapshot.get('schema_version'))[:16]!r}, not {SCHEMA_VERSION}")
    for flag in ("limit_reached", "spend_control_reached"):
        if not _flag(snapshot.get(flag)):
            why.append(f"{flag} isn't a flag")
    windows = snapshot.get("windows")
    if not isinstance(windows, list):
        why.append("windows isn't a list")
        windows = []
    for i, w in enumerate(windows):
        if not isinstance(w, dict):
            why.append(f"window #{i} isn't an object")
            continue
        label = f"window #{i}" + (f" ({w['id'][:64]})" if isinstance(w.get("id"), str) else "")
        scope = w.get("scope")
        if not _name(w.get("id")):
            why.append(f"{label} has no id")
        kind = scope.get("kind") if isinstance(scope, dict) else None  # a string before it's looked up: a list isn't hashable (R8-3)
        if not (isinstance(kind, str) and kind in SCOPES and all(_name(scope.get(k)) for k in SCOPES[kind])):
            why.append(f"{label}: its scope is none of the schema's")
        if not _used(w.get("used_percent")):
            why.append(f"{label}: its used_percent is none of the schema's")
        if not _flag(w.get("limit_reached")):
            why.append(f"{label}: its limit_reached isn't a flag")
        ls = w.get("limit_status")
        if not (ls is None or (isinstance(ls, dict) and (ls.get("severity") is None or isinstance(ls.get("severity"), str)))):
            why.append(f"{label}: its limit_status is none of the schema's")
    models = snapshot.get("model_availability")
    if not isinstance(models, list):
        why.append("model_availability isn't a list")
        models = []
    for i, m in enumerate(models):
        if not (isinstance(m, dict) and _name(m.get("model")) and m.get("availability") in AVAILABILITY):
            why.append(f"model_availability #{i} is none of the schema's")
    return [f"the snapshot is malformed: {w}" for w in why]


def _percent(w):
    p = w.get("used_percent")
    return float(p["percent"]) if p.get("state") == "valid" else None


def applying(snapshot, model):
    """The windows of a well-formed `snapshot` (`malformed`) that constrain
    a run of `model`: the account's, and each model's that names it
    (module docs)."""
    return [w for w in snapshot["windows"]
            if w["scope"]["kind"] == "account" or (w["scope"]["kind"] == "model" and model_matches(w["scope"]["model"], model))]


def headroom(status, snapshot, account, model, now_ms):
    """Why the pinned account has no headroom for `model`, as a list of
    reasons, from one reading (`status`, the parsed body); empty if it has
    (module docs). Every reason is nonsecret."""
    if status != 200 or not isinstance(snapshot, dict):
        return [f"no usable usage snapshot (HTTP {status})"]
    bad = malformed(snapshot)  # before a window is chosen: one it can't read could be the one that binds
    if bad:
        return bad
    why = []
    if snapshot.get("provider") != PROVIDER or snapshot.get("account") != account:
        why.append(f"the snapshot is {_short(snapshot.get('provider'))}/{_short(snapshot.get('account'))}'s, not {PROVIDER}/{account}'s")
    seen = snapshot.get("observed_at")
    if not isinstance(seen, int) or isinstance(seen, bool):
        why.append("the snapshot has no observed_at")
    elif not 0 <= seen <= MAX_MS:  # compared with a float clock, a larger integer overflows (R8-3)
        why.append("the snapshot's observed_at is out of range")
    elif now_ms - seen > MAX_AGE_MS or seen - now_ms > SKEW_MS:
        why.append(f"the snapshot is stale (observed {round((now_ms - seen) / 1000)} s ago)")
    for flag in ("limit_reached", "spend_control_reached"):
        if snapshot.get(flag) is True:
            why.append(f"the provider says {flag}")
    windows = applying(snapshot, model)
    if not any(w["scope"]["kind"] == "account" for w in windows):
        why.append("the snapshot has no account window")
    for w in windows:
        p, sev = _percent(w), (w.get("limit_status") or {}).get("severity")
        if p is None:
            why.append(f"window {w.get('id')}: its percent is unknown")
        elif p >= REFUSE_AT:
            why.append(f"window {w.get('id')}: {p:g}% used, the refusal is at {REFUSE_AT:g}%")
        if w.get("limit_reached") is True:
            why.append(f"window {w.get('id')}: limit reached")
        if sev == "critical":
            why.append(f"window {w.get('id')}: critical")
    for m in snapshot["model_availability"]:
        if model_matches(m["model"], model) and m["availability"] != "available":
            why.append(f"model {m.get('model')}: {m.get('availability')}")
    return why


MAX_MS = 2 ** 53  # the largest `observed_at` read: any later millisecond is no clock's


def _short(v):
    """A value of the snapshot's, for a reason or a record: its repr, at most 64 characters."""
    return repr(v)[:64] if isinstance(v, (str, int, float, bool, type(None))) else f"<{type(v).__name__}>"


def summary(status, snapshot, model):
    """A reading's nonsecret record (module docs)."""
    if status != 200 or not isinstance(snapshot, dict):
        return {"status": status}
    if malformed(snapshot):  # recorded, never parsed: the reasons say what's wrong
        seen = snapshot.get("observed_at")
        return {"status": status, "account": str(snapshot.get("account"))[:64] if isinstance(snapshot.get("account"), str) else None,
                "observed_at": seen if isinstance(seen, int) and not isinstance(seen, bool) and 0 <= seen <= MAX_MS else None, "windows": None}
    return {"status": status, "account": snapshot.get("account"), "observed_at": snapshot.get("observed_at"),
            "windows": [[w.get("id"), _percent(w), (w.get("limit_status") or {}).get("severity")] for w in applying(snapshot, model)]}


def _not_json(name):
    raise ValueError(f"{name} isn't JSON")


class Guard:
    """The pinned account's headroom for `model`, read through `relay`
    (module docs), which it closes. `check(when)` reads the snapshot, or
    re-uses the last reading with headroom while it is young (module docs,
    "How often"), records it (`reads`, and `headroom.jsonl` under `work` if
    given) and raises `NoHeadroom` if there is none. `clock` is the time in
    seconds, `sleep` how a wait is waited (`SLEEP`'s, if not given)."""

    def __init__(self, relay, model, work=None, clock=time.time, sleep=None):
        self.relay, self.account, self.model = relay, relay.account, model
        self.path = None if work is None else work / "headroom.jsonl"
        self.clock, self.sleep, self.reads = clock, sleep or SLEEP, []
        self.last = None  # the last reading's record, while it had headroom: the one a check may re-use

    def __repr__(self):
        return f"Guard({self.relay!r})"

    def close(self):
        self.relay.close()

    def read(self):
        q = urllib.parse.urlencode({"provider": PROVIDER, "account": self.account})
        r = urllib.request.Request(f"{self.relay.url}/usage/snapshot?{q}", headers={"authorization": f"Bearer {self.relay.token}"})
        try:
            with urlopen(r, timeout=30) as resp:
                raw, status = resp.read(), resp.status
        except urllib.error.HTTPError as e:
            e.close()
            return e.code, None
        except (urllib.error.URLError, OSError, http.client.HTTPException):  # an answer cut short (IncompleteRead) too
            return None, None
        try:  # JSON has no NaN or Infinity, and a reading holding one isn't read (module docs, "Headroom")
            return status, json.loads(raw, parse_constant=_not_json)
        except (ValueError, UnicodeDecodeError, RecursionError):
            return status, None

    def _keep(self, rec):
        self.reads.append(rec)
        if self.path is not None:
            with open(self.path, "a") as f:
                f.write(json.dumps(rec) + "\n")
        return rec

    def check(self, when, fresh=False):
        """The account's headroom `when` (module docs): the last reading
        re-used while it is younger than `REUSE_MS`, unless `fresh`; else
        read, an unusable reading the endpoint or the broker may lift
        (`WAITED_ON`) read again after each wait of `BACKOFF_S`, for at most
        `WAIT_S` in all. Every reading is recorded, a re-used one as
        `reused` (the check it was read for) and one waited out with its
        `wait_s`."""
        last = self.last
        if not fresh and last is not None and self.clock() * 1000 - last["observed_at"] < REUSE_MS:
            return self._keep({**last, "when": when, "reused": last["when"]})
        self.last, waited, n = None, 0, 0
        while True:
            status, snap = self.read()
            n += 1
            try:
                why, seen = headroom(status, snap, self.account, self.model, self.clock() * 1000), summary(status, snap, self.model)
            except Exception as e:  # a reading this guard can't evaluate refuses, recorded (module docs, "Headroom"; R8-3)
                why, seen = [f"the snapshot can't be read ({type(e).__name__})"], {"status": status}
            rec = {"when": when, **seen, "headroom": not why, "why": why}
            if not why:
                self.last = self._keep(rec)
                return rec
            if status in WAITED_ON and waited < WAIT_S:
                wait = min(BACKOFF_S[min(n, len(BACKOFF_S)) - 1], WAIT_S - waited)
                self._keep({**rec, "wait_s": wait})
                self.sleep(wait)
                waited += wait
                continue
            self._keep(rec)
            waiting = f", after {waited:g} s of waiting ({n} reads)" if waited else ""
            raise NoHeadroom(f"account {self.account} {when}: " + "; ".join(why) + waiting)
