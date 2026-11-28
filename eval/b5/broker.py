"""A Synaps auth broker's credential, kept from the agent, and the pinned
account's headroom (review #14 round 6, R6-1 and R6-2).

**The relay** (`Relay`) is a broker run's credential boundary. The machine
token (`SYNAPS_MACHINE_TOKEN`) is held here, in the harness's memory, and
nowhere else: the daemon gets the relay's loopback address and a token
minted for this run (`Relay.token`, 32 random bytes), dead once the relay
closes, and so do the harness's own calls (run.py's `upstream`). A request
is relayed only if it carries the run's token, is one the engine or the
harness makes (`GET /token`, `GET /usage/snapshot`), and names exactly the
provider (`anthropic`) and the pinned account. The machine token replaces
the run's on the way out. Anything else is refused before it reaches the
broker. `/token` is rate-guarded (`TOKEN_LIMIT` a minute, then 429 with a
`retry-after`), so a confused client can't hammer the shared broker. `log`
keeps each request's method, route and status, never a header, a query's
values or a body (a `/token` body is an access token).

The relay narrows what a run can reach; it isn't a sandbox. The daemon
fetches real access tokens through it, and a process of the same user can
read another's memory and its environment (`/proc`). So the tools'
environment is kept clean too (daemon.py's "The tools' environment"): a
tool's ordinary output (an `env`, a `printenv`) carries no credential, the
run's token included.

**Headroom** (`headroom`, `Guard`). The engine never holds an account the
user chose (SynapsCLI `0a71ea0d`, `core/auth/broker.rs` 2549-2567 and
4347-4352: the pinned route goes straight to the account's token, past
auto-selection's holds), so a pinned run checks its account itself. It
checks before anything is spent (the preflight, before the desk, the daemon,
the calibration and any task) and again before every run of the plan. A
reading is the broker's normalized usage snapshot (`GET
/usage/snapshot?provider=anthropic&account=LABEL`; `core/auth/usage.rs`
493-522). It has headroom only if all of these hold; anything else
refuses, so an unreadable, stale or partial reading fails closed:
- it was read (HTTP 200, a JSON object) and is the pinned account's
  (`provider` and `account`);
- it is fresh: `observed_at` at most `MAX_AGE_MS` old and at most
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
kept: an incomplete experiment, never eligible (report.py). Every reading
is recorded, nonsecret (`headroom.jsonl`: when, the account,
`observed_at`, each applying window's id, percent and severity, and the
verdict). A snapshot holds no credential (`usage.rs` 493: "secret-free").
"""

import json
import secrets
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PROVIDER = "anthropic"
REFUSE_AT = 90.0  # a window this used (percent) or more refuses (module docs)
MAX_AGE_MS = 5 * 60 * 1000
SKEW_MS = 60 * 1000


class Relay:
    """The run's broker boundary (module docs): `url` and `token` are what
    the daemon and the harness's own calls get. Its repr names the endpoint
    and the account, never a token."""

    ROUTES = ("/token", "/usage/snapshot")
    TOKEN_LIMIT = 30  # /token requests a minute

    def __init__(self, endpoint, machine_token, account, clock=time.monotonic):
        if not (endpoint and machine_token and account) or account == "auto":
            raise ValueError("a relay takes the broker's endpoint, its machine token and an account label (not auto)")
        self.endpoint, self._machine, self.account, self.clock = endpoint.rstrip("/"), machine_token, account, clock
        self.token = secrets.token_hex(32)  # the run's: dead once the relay closes
        self.log, self._recent, self._lock = [], [], threading.Lock()
        relay = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *a):
                pass

            def do_GET(self):
                relay._serve(self)

            def do_POST(self):
                self.rfile.read(int(self.headers.get("content-length") or 0))
                relay._serve(self)

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True).start()

    def __repr__(self):
        return f"Relay({self.endpoint!r}, account={self.account!r})"

    @property
    def url(self):
        return f"http://127.0.0.1:{self.server.server_address[1]}"

    def refuses(self, method, path, authorization):
        """Why a request isn't relayed, `(status, reason)`, or None."""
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
        route, headers = h.path.partition("?")[0], []
        why = self.refuses(h.command, h.path, h.headers.get("authorization"))
        if why is not None:
            status, body = why[0], json.dumps({"error": f"relay: {why[1]}"}).encode()
            headers = [("retry-after", "30")] if status == 429 else []
        else:
            req = urllib.request.Request(self.endpoint + h.path, method="GET",
                                         headers={"authorization": f"Bearer {self._machine}", "accept": "application/json"})
            try:
                try:
                    resp = urllib.request.urlopen(req, timeout=60)
                except urllib.error.HTTPError as e:
                    resp = e
                with resp:
                    body = resp.read()
                    status = resp.status if hasattr(resp, "status") else resp.code
                    headers = [(k, v) for k, v in resp.headers.items() if k.lower() == "retry-after"]
            except (urllib.error.URLError, OSError) as e:
                status, body = 502, json.dumps({"error": f"relay: the broker is unreachable: {type(e).__name__}"}).encode()
        with self._lock:  # before the reply: whoever has it can read its line
            self.log.append({"method": h.command, "route": route, "status": status})
        _reply(h, status, body, headers)

    def close(self):
        self.server.shutdown()
        self.server.server_close()


def _reply(h, status, body, headers=()):
    h.send_response(status)
    h.send_header("content-type", "application/json")
    for k, v in headers:
        h.send_header(k, v)
    h.send_header("content-length", str(len(body)))
    h.end_headers()
    h.wfile.write(body)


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


def _percent(w):
    p = w.get("used_percent")
    if isinstance(p, dict) and p.get("state") == "valid":
        v = p.get("percent")
        if isinstance(v, (int, float)) and not isinstance(v, bool):
            return float(v)
    return None


def applying(snapshot, model):
    """The windows of `snapshot` that constrain a run of `model`: the
    account's, and each model's that names it (module docs)."""
    out = []
    for w in snapshot.get("windows") or []:
        scope = (w.get("scope") or {}) if isinstance(w, dict) else {}
        if scope.get("kind") == "account" or (scope.get("kind") == "model" and model_matches(scope.get("model"), model)):
            out.append(w)
    return out


def headroom(status, snapshot, account, model, now_ms):
    """Why the pinned account has no headroom for `model`, as a list of
    reasons, from one reading (`status`, the parsed body); empty if it has
    (module docs). Every reason is nonsecret."""
    if status != 200 or not isinstance(snapshot, dict):
        return [f"no usable usage snapshot (HTTP {status})"]
    why = []
    if snapshot.get("provider") != PROVIDER or snapshot.get("account") != account:
        why.append(f"the snapshot is {snapshot.get('provider')!r}/{snapshot.get('account')!r}'s, not {PROVIDER}/{account}'s")
    seen = snapshot.get("observed_at")
    if not isinstance(seen, int) or isinstance(seen, bool):
        why.append("the snapshot has no observed_at")
    elif now_ms - seen > MAX_AGE_MS or seen - now_ms > SKEW_MS:
        why.append(f"the snapshot is stale (observed {round((now_ms - seen) / 1000)} s ago)")
    for flag in ("limit_reached", "spend_control_reached"):
        if snapshot.get(flag) is True:
            why.append(f"the provider says {flag}")
    windows = applying(snapshot, model)
    if not any((w.get("scope") or {}).get("kind") == "account" for w in windows):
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
    for m in snapshot.get("model_availability") or []:
        if isinstance(m, dict) and model_matches(m.get("model"), model) and m.get("availability") != "available":
            why.append(f"model {m.get('model')}: {m.get('availability')}")
    return why


def summary(status, snapshot, model):
    """A reading's nonsecret record (module docs)."""
    if status != 200 or not isinstance(snapshot, dict):
        return {"status": status}
    return {"status": status, "account": snapshot.get("account"), "observed_at": snapshot.get("observed_at"),
            "windows": [[w.get("id"), _percent(w), (w.get("limit_status") or {}).get("severity")] for w in applying(snapshot, model)]}


class Guard:
    """The pinned account's headroom for `model`, read through `relay`
    (module docs), which it closes. `check(when)` reads the snapshot,
    records it (`reads`, and `headroom.jsonl` under `work` if given) and
    raises `NoHeadroom` if there is none."""

    def __init__(self, relay, model, work=None, clock=time.time):
        self.relay, self.account, self.model = relay, relay.account, model
        self.path = None if work is None else work / "headroom.jsonl"
        self.clock, self.reads = clock, []

    def __repr__(self):
        return f"Guard({self.relay!r})"

    def close(self):
        self.relay.close()

    def read(self):
        q = urllib.parse.urlencode({"provider": PROVIDER, "account": self.account})
        r = urllib.request.Request(f"{self.relay.url}/usage/snapshot?{q}", headers={"authorization": f"Bearer {self.relay.token}"})
        try:
            with urllib.request.urlopen(r, timeout=30) as resp:
                raw, status = resp.read(), resp.status
        except urllib.error.HTTPError as e:
            return e.code, None
        except (urllib.error.URLError, OSError):
            return None, None
        try:
            return status, json.loads(raw)
        except (json.JSONDecodeError, UnicodeDecodeError):
            return status, None

    def check(self, when):
        status, snap = self.read()
        why = headroom(status, snap, self.account, self.model, self.clock() * 1000)
        rec = {"when": when, **summary(status, snap, self.model), "headroom": not why, "why": why}
        self.reads.append(rec)
        if self.path is not None:
            with open(self.path, "a") as f:
                f.write(json.dumps(rec) + "\n")
        if why:
            raise NoHeadroom(f"account {self.account} {when}: " + "; ".join(why))
        return rec
