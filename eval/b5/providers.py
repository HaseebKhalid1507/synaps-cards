"""Providers: the request shapes, the counts §2.8 takes from them, and the
tap that records what the engine sends.

**The neutral form** is Anthropic's Messages shape (`system`, `tools` with
`input_schema`, `messages` of content blocks). The method is written in it
(calibrate.py, count.py). An OpenAI-compatible provider's chat bodies are
converted to it (`from_chat`) and back (`to_chat`).

**Counting a request** (`Provider.count`):
- `anthropic`: the token-count endpoint, `POST /v1/messages/count_tokens`
  (free; exact). Its counts are `endpoint`'s.
- `openai_compatible`: no endpoint; a completion of one output token, and
  its reported input (`prompt_tokens`, which includes the cached part).
  Its counts calibrate the proxy. Each is paid: its usage goes to
  `on_usage` (spend.py's `Budget.paid`) before the count is returned.

**A forced call** (`Provider.force`, calibrate.py's output control): a
completion that must call the tool named by the body's `tool_choice`
(Anthropic's `tool`, an OpenAI-compatible provider's `function`), one
call only (Anthropic's `disable_parallel_tool_use`, an OpenAI-compatible
provider's `parallel_tool_calls: false`), not streamed. It returns the
whole response as one shape, never just its first call (review #14
round 3, R3-1): `{"output"`: the reported output tokens, or None;
`"calls"`: every call, `{"name", "input"}`, the input None if it isn't
JSON; `"text"`: all its text; `"other"`: what else it carried (thinking,
reasoning, a refusal, another choice); `"stop"`: why it stopped, and
`"by_call"`: whether that was the call (Anthropic's `tool_use`, an
OpenAI-compatible provider's `tool_calls` or `stop`)`}`. Whether it is
one call and nothing else is the method's to say (calibrate.py's
`alone`), not the adapter's. So the adapter reads everything: **a part it
doesn't read is named in `other`, never taken for nothing** (review #14
round 4, R4-2). A chat message's reasoning is `reasoning_content`,
`reasoning` or a non-empty `reasoning_details` (a gateway's typed blocks,
text, summary or encrypted, with no readable string: OpenRouter's
"preserving reasoning blocks"), or a reasoning-token count; any other
non-zero `completion_tokens_details` count is output too; a content part
that isn't text is named by its type; and any other message field that
isn't empty (`None`, `""`, `[]`, `{}`) is an unread part. An Anthropic
response's content is read the same way: every block that isn't
`tool_use` or `text` is named. Each is paid, with an endpoint too,
whatever it carried: its usage goes to `on_usage` before it returns.

**A model that refuses forced tool choice** (`UNFORCED`; round 12) is
asked, not forced. Claude Sonnet 5.5, the run's model, answers
Anthropic's `tool_choice` `tool` or `any` with HTTP 400 ("not supported
for this model"), whatever its thinking: Anthropic's docs list it among
the models that reject forced tool use, and its free count endpoint
refuses the same bodies with the same words. Its forced call goes with
`tool_choice` `auto` and the rest of the body's choice (parallel calls
off), without the tool's name, which `auto` refuses; the body's words
ask for the call, as they always did. A forced call never thinks, so
neither does this one before it calls: up-front thinking goes off by the
model's own switch (Sonnet 5.5's `between_tools`; `disabled` is a 400 on
it). Nothing else in the request changes, and whether the response is
one call and nothing else is still `alone`'s to say: a reply that writes
or thinks first, calls twice or doesn't call is excluded and counted, as
any other. Every other model is forced as before.

**OAuth through a Synaps auth broker** (`Broker`; run.py's "The pilot's
credential", and a real run's with `--allow-real-run-on-broker`): the
`anthropic` provider's own calls (the counts and the forced calls) carry
an access token the broker vends for one pinned account (`GET
/token?provider=anthropic&account=LABEL`), fetched through the run's
relay on the run's token (b5/broker.py; run.py's "The broker's
credential"), held in memory only and fetched again 5 minutes before it
expires or after a 401, never written anywhere. Each request then leads
its `system` with Claude Code's transport identity (`IDENTITY`), as the
engine's OAuth requests do (SynapsCLI `0a71ea0d`, `runtime/helpers.rs`
50-55 and 561-589), with the engine's OAuth betas (`request.rs`
409-418). Every count the method takes is a difference of two requests
that both carry it, so it cancels; a forced call's output is what the
output control reads. The identity is added to the harness's own
bodies only (the probes', the forced calls'): the definition control
counts the engine's first request as it was sent (`from_anthropic`),
whose system leads with it already, so it carries one, never two
(review #14 round 6, R6-4). The account is shared, so these calls are paced
(`Broker.pace`) and a 429, 529 or overloaded answer is waited out (its
`retry-after`, or 5 s doubling to 120 s), at most 6 tries, never in a
tight loop.

**The tap** (`Tap`) sits between the daemon and its provider: the daemon's
base URL points at it (`SYNAPS_ANTHROPIC_BASE_URL`, or the local
provider's `LOCAL_ENDPOINT`), and it passes every request through
unchanged, recording each request's body, when it went and when its last
byte came back. The definition control reads the first request of a run.
Its timings are the report's request latency (report.py's "Latency"),
one of the two intervals it names.
"""

import http.client
import json
import threading
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from . import broker

ANTHROPIC = "https://api.anthropic.com"
ANTHROPIC_VERSION = "2023-06-01"
IDENTITY = "You are Claude Code, Anthropic's official CLI for Claude."  # the OAuth transport identity (module docs)
OAUTH_BETA = "claude-code-20250219,oauth-2025-04-20"  # the engine's OAuth betas (module docs)
FORCE_MAX_TOKENS = 4096  # a forced call's cap: the output control's calls are at most 2 KiB
# A model that refuses forced tool choice, by its id as given, and its switch for up-front thinking off (module docs).
UNFORCED = {"claude-sonnet-5-5": {"type": "between_tools"}}


# ── The neutral form and OpenAI's chat ─────────────────────────────────────


def _text(content):
    if isinstance(content, str):
        return content
    return "".join(p.get("text", "") for p in content or [] if isinstance(p, dict) and p.get("type") == "text")


def to_chat(body, model):
    """A neutral body as an OpenAI-compatible chat completion request."""
    msgs = []
    if body.get("system"):
        msgs.append({"role": "system", "content": body["system"] if isinstance(body["system"], str) else _text(body["system"])})
    for m in body["messages"]:
        parts = m["content"] if isinstance(m["content"], list) else [{"type": "text", "text": m["content"]}]
        if m["role"] == "assistant":
            calls = [{"id": p["id"], "type": "function", "function": {"name": p["name"], "arguments": json.dumps(p["input"], separators=(",", ":"), ensure_ascii=False)}}
                     for p in parts if p["type"] == "tool_use"]
            out = {"role": "assistant", "content": _text(parts) or None}
            if calls:
                out["tool_calls"] = calls
            msgs.append(out)
        else:
            for p in parts:
                if p["type"] == "tool_result":
                    msgs.append({"role": "tool", "tool_call_id": p["tool_use_id"], "content": _text(p["content"]) if not isinstance(p["content"], str) else p["content"]})
            text = _text(parts)
            if text:
                msgs.append({"role": "user", "content": text})
    tools = [{"type": "function", "function": {"name": t["name"], "description": t.get("description", ""), "parameters": t.get("input_schema", {})}}
             for t in body.get("tools") or []]
    out = {"model": model, "messages": msgs}
    if tools:
        out["tools"] = tools
    if (body.get("tool_choice") or {}).get("type") == "tool":
        out["tool_choice"] = {"type": "function", "function": {"name": body["tool_choice"]["name"]}}
        if body["tool_choice"].get("disable_parallel_tool_use"):
            out["parallel_tool_calls"] = False
    return out


def from_chat(req):
    """An OpenAI-compatible chat request in the neutral form."""
    system, messages = [], []
    for m in req.get("messages", []):
        role, content = m.get("role"), m.get("content")
        if role in ("system", "developer"):
            system.append(_text(content) if not isinstance(content, str) else content)
        elif role == "assistant":
            parts = []
            if content:
                parts.append({"type": "text", "text": _text(content) if not isinstance(content, str) else content})
            for c in m.get("tool_calls") or []:
                f = c.get("function", {})
                try:
                    inp = json.loads(f.get("arguments") or "{}")
                except json.JSONDecodeError:
                    inp = f.get("arguments")
                parts.append({"type": "tool_use", "id": c.get("id"), "name": f.get("name"), "input": inp})
            messages.append({"role": "assistant", "content": parts})
        else:
            part = ({"type": "tool_result", "tool_use_id": m.get("tool_call_id"), "content": _text(content) if not isinstance(content, str) else content}
                    if role == "tool" else {"type": "text", "text": _text(content) if not isinstance(content, str) else content})
            if messages and messages[-1]["role"] == "user":
                messages[-1]["content"].append(part)
            else:
                messages.append({"role": "user", "content": [part]})
    tools = [{"name": t["function"]["name"], "description": t["function"].get("description", ""), "input_schema": t["function"].get("parameters", {})}
             for t in req.get("tools") or [] if t.get("type") == "function"]
    return {"system": "\n\n".join(system), "tools": tools, "messages": messages}


def from_anthropic(req):
    """An Anthropic request (as the engine sent it) in the neutral form: the
    same, cut to what counts. Its `system` stays as it was sent, blocks and
    all: on OAuth its first block is the transport identity already, so a
    count of it adds none (`Anthropic._system`; review #14 round 6, R6-4).
    `cache_control` marks are left in: they don't change a count."""
    return {"system": req.get("system") or "", "tools": req.get("tools") or [], "messages": req.get("messages") or []}


# ── Providers ──────────────────────────────────────────────────────────────


def broken(url, e):
    """An answer cut short or broken on the wire (`http.client`'s
    `IncompleteRead`, a bad status line, ...), as the provider's refusal
    is: a RuntimeError naming its type, never its bytes (review #14 round
    8, R8-4)."""
    return RuntimeError(f"{url}: the answer was cut short or broken ({type(e).__name__})")


def error_body(e):
    """An HTTP error's body, `(its first 600 bytes, None)`, or `(None, the
    error's type)` when reading it breaks: cut short by its length or in a
    chunk, the connection reset (review #14 round 9, R9-2). Read in a `try`
    of its own: an error raised in a handler isn't its siblings' to catch."""
    try:
        return e.read()[:600], None
    except (http.client.HTTPException, OSError, ValueError) as broke:
        return None, type(broke).__name__


def refused(url, e, body, broke):
    """An HTTP error's refusal (`error_body`'s): its status, and its body's
    first bytes, or, when that broke, its type alone, never its bytes."""
    if broke is not None:
        return RuntimeError(f"{url}: HTTP {e.code}, its body cut short or broken ({broke})")
    return RuntimeError(f"{url}: HTTP {e.code}: {body!r}")


def tokens(url, v):
    """`v`, a count of tokens the provider answered: a whole number, 0 or
    more. Anything else (null, a string, true, a fraction) is a
    RuntimeError naming its type, never a number made up (R8-4)."""
    if isinstance(v, int) and not isinstance(v, bool) and v >= 0:
        return v
    raise RuntimeError(f"{url}: the answer's count isn't one ({type(v).__name__})")


def post(url, body, headers, timeout=120):
    data = json.dumps(body, ensure_ascii=False).encode()
    r = urllib.request.Request(url, data=data, method="POST", headers={"content-type": "application/json", **headers})
    try:
        with broker.urlopen(r, timeout=timeout) as resp:  # a redirect isn't followed (b5/broker.py's "No redirect")
            return json.loads(resp.read())
    except urllib.error.HTTPError as e:
        raise refused(url, e, *error_body(e)) from None
    except http.client.HTTPException as e:
        raise broken(url, e) from None


class Broker:
    """OAuth access tokens from a Synaps auth broker, for one account
    (module docs). `get()` is a token, fetched when there is none or it is
    5 minutes from expiring; `invalidate()` drops it (after a 401). Its
    repr names the endpoint and the account, never a token."""

    MARGIN_MS = 5 * 60 * 1000
    TRIES, FIRST_WAIT, LONGEST_WAIT = 6, 5.0, 120.0
    PACE = 0.25  # seconds between two of the harness's calls on the shared account

    def __init__(self, endpoint, machine_token, account, clock=time.time, sleep=time.sleep):
        if not (endpoint and machine_token and account) or account == "auto":
            raise ValueError("a broker takes an endpoint, a machine token and an account label (not auto)")
        self.endpoint, self._machine, self.account = endpoint.rstrip("/"), machine_token, account
        self.clock, self.sleep = clock, sleep
        self._token, self._expires, self._last = None, 0, None
        self.fetched = 0

    def __repr__(self):
        return f"Broker({self.endpoint!r}, account={self.account!r})"

    def get(self):
        now_ms = self.clock() * 1000
        if self._token is None or now_ms + self.MARGIN_MS >= self._expires:
            q = urllib.request.Request(f"{self.endpoint}/token?provider=anthropic&account={self.account}",
                                       headers={"authorization": f"Bearer {self._machine}"})
            try:
                with broker.urlopen(q, timeout=30) as r:
                    v = json.loads(r.read())
            except urllib.error.HTTPError as e:
                raise RuntimeError(f"the broker's /token for {self.account}: HTTP {e.code}") from None
            except http.client.HTTPException as e:
                raise broken(f"the broker's /token for {self.account}", e) from None
            life = v.get("ttl_ms") or v.get("expires") if isinstance(v, dict) else None
            if not (isinstance(v, dict) and isinstance(v.get("access_token"), str) and isinstance(life, int)):
                raise RuntimeError(f"the broker's /token for {self.account}: the answer isn't a token and its life")
            if v.get("account") not in (None, self.account):
                raise RuntimeError(f"the broker vended account {v.get('account')!r}, not the pinned {self.account!r}")
            self._token = v["access_token"]
            self._expires = now_ms + v["ttl_ms"] if v.get("ttl_ms") else v["expires"]
            self.fetched += 1
        return self._token

    def invalidate(self):
        self._token = None

    def pace(self):
        """Wait until `PACE` has passed since the last call."""
        now = self.clock()
        if self._last is not None and now - self._last < self.PACE:
            self.sleep(self.PACE - (now - self._last))
        self._last = self.clock()

    def post(self, url, body, headers, timeout=120):
        """`post`, with this broker's token: a 401 fetches a new one once; a
        429, 529 or overloaded answer is waited out (module docs)."""
        wait, renewed = self.FIRST_WAIT, False
        for attempt in range(1, self.TRIES + 1):
            self.pace()
            r = urllib.request.Request(url, data=json.dumps(body, ensure_ascii=False).encode(), method="POST",
                                       headers={"content-type": "application/json", **headers, "authorization": f"Bearer {self.get()}"})
            try:
                with broker.urlopen(r, timeout=timeout) as resp:
                    return json.loads(resp.read())
            except http.client.HTTPException as e:  # cut short: never retried, a refusal (R8-4)
                raise broken(url, e) from None
            except urllib.error.HTTPError as e:
                text, broke = error_body(e)  # the status decides what's next; a broken body is no answer (R9-2)
                if e.code == 401 and not renewed:
                    self.invalidate()
                    renewed = True
                    continue
                busy = e.code in (429, 529) or (e.code >= 500 and b"overloaded" in (text or b""))
                if not busy or attempt == self.TRIES:
                    raise refused(url, e, text, broke) from None
                after = e.headers.get("retry-after") if e.headers else None
                try:
                    pause = min(max(float(after), 1.0), self.LONGEST_WAIT) if after else wait
                except ValueError:
                    pause = wait
                self.sleep(pause)
                wait = min(wait * 2, self.LONGEST_WAIT)
        raise RuntimeError(f"{url}: no answer in {self.TRIES} tries")


class Anthropic:
    name = "anthropic"
    has_endpoint = True

    def __init__(self, model, api_key, base=ANTHROPIC, on_usage=None, broker=None):
        self.model, self.key, self.base = model.split("/", 1)[-1], api_key, base.rstrip("/")
        self.count_url, self.models = f"{self.base}/v1/messages/count_tokens", set()
        self.on_usage, self.broker = on_usage, broker

    def headers(self):
        if self.broker is not None:  # OAuth (module docs): the token rides `Broker.post`
            return {"anthropic-version": ANTHROPIC_VERSION, "anthropic-beta": OAUTH_BETA}
        if not self.key:  # run.py's broker auth, the pilot's: the daemon holds the credential, the harness none
            raise RuntimeError("no provider key: under --auth broker the harness makes no provider call of its own")
        return {"x-api-key": self.key, "anthropic-version": ANTHROPIC_VERSION}

    def _system(self, b, system):
        """`b` with `system`. A captured prefix's (a list of blocks: the
        engine's own request, `from_anthropic`) goes as it was sent: on
        OAuth it leads with the identity already. A neutral body's (a
        string: the probes', the forced calls') is led by the transport
        identity on OAuth (module docs), once."""
        if isinstance(system, list):
            if system:
                b["system"] = system
        elif self.broker is not None:
            b["system"] = [{"type": "text", "text": IDENTITY}] + ([{"type": "text", "text": system}] if system else [])
        elif system:
            b["system"] = system
        return b

    def _post(self, url, b, timeout=120):
        if self.broker is not None:
            return self.broker.post(url, b, self.headers(), timeout=timeout)
        return post(url, b, self.headers(), timeout=timeout)

    def count(self, body):
        """The token-count endpoint's input tokens for a neutral body."""
        b = self._system({"model": self.model, "messages": body["messages"]}, body.get("system"))
        if body.get("tools"):
            b["tools"] = body["tools"]
        r = self._post(self.count_url, b)
        return tokens(self.count_url, r.get("input_tokens") if isinstance(r, dict) else None)

    def force(self, body):
        """A forced call (module docs): the response's shape. Paid: its
        usage goes to `on_usage` first."""
        b = self._system({"model": self.model, "max_tokens": FORCE_MAX_TOKENS, "messages": body["messages"], "tools": body["tools"],
                          "tool_choice": body["tool_choice"]}, body.get("system"))
        if self.model in UNFORCED:  # asked, not forced (module docs, "A model that refuses forced tool choice")
            b["tool_choice"] = {k: v for k, v in body["tool_choice"].items() if k != "name"} | {"type": "auto"}
            b["thinking"] = UNFORCED[self.model]
        r = self._post(f"{self.base}/v1/messages", b, timeout=300)
        u = r.get("usage") or {}
        if r.get("model"):
            self.models.add(r["model"])
        if self.on_usage is not None:
            self.on_usage({k: u.get(k) or 0 for k in ("input_tokens", "output_tokens", "cache_read_input_tokens", "cache_creation_input_tokens")})
        return anthropic_shape(r)


class OpenAICompatible:
    name = "openai_compatible"
    has_endpoint = False

    def __init__(self, model, base, api_key=None, on_usage=None):
        self.model, self.base, self.key = model.split("/", 1)[-1], base.rstrip("/"), api_key
        self.on_usage = on_usage
        self.count_url, self.models = f"{self.base}/chat/completions", set()  # the models that answered

    def count(self, body):
        """A one-token completion's reported input for a neutral body. The
        completion is paid: its usage goes to `on_usage` first, which may
        stop the run."""
        req = to_chat(body, self.model) | {"max_tokens": 1, "stream": False}
        headers = {"authorization": f"Bearer {self.key}"} if self.key else {}
        r = post(self.count_url, req, headers)
        u = r.get("usage") if isinstance(r, dict) else None
        n = tokens(self.count_url, u.get("prompt_tokens") if isinstance(u, dict) else None)
        if r.get("model"):
            self.models.add(r["model"])
        if self.on_usage is not None:
            cached = (u.get("prompt_tokens_details") or {}).get("cached_tokens") or 0
            self.on_usage({"input_tokens": n - cached, "cache_read_input_tokens": cached,
                           "output_tokens": u.get("completion_tokens", 0)})
        return n

    def force(self, body):
        """A forced call (module docs): the response's shape. Paid: its
        usage goes to `on_usage` first."""
        req = to_chat(body, self.model) | {"max_tokens": FORCE_MAX_TOKENS, "stream": False}
        headers = {"authorization": f"Bearer {self.key}"} if self.key else {}
        r = post(self.count_url, req, headers, timeout=300)
        u = r.get("usage") or {}
        if r.get("model"):
            self.models.add(r["model"])
        if self.on_usage is not None:
            cached = (u.get("prompt_tokens_details") or {}).get("cached_tokens") or 0
            self.on_usage({"input_tokens": u.get("prompt_tokens", 0) - cached, "cache_read_input_tokens": cached,
                           "output_tokens": u.get("completion_tokens", 0)})
        return chat_shape(r)


def _count(v):
    """A reported token count, or None if there isn't one."""
    return v if isinstance(v, (int, float)) and not isinstance(v, bool) else None


def anthropic_shape(r):
    """A Messages response to a forced call, as the module docs' shape."""
    content = r.get("content") or []
    return {"output": _count((r.get("usage") or {}).get("output_tokens")),
            "calls": [{"name": c.get("name"), "input": c.get("input")} for c in content if c.get("type") == "tool_use"],
            "text": "".join(c.get("text") or "" for c in content if c.get("type") == "text"),
            "other": [c.get("type") for c in content if c.get("type") not in ("tool_use", "text")],
            "stop": r.get("stop_reason"), "by_call": r.get("stop_reason") == "tool_use"}


def chat_shape(r):
    """A chat completion's response to a forced call, as the module docs'
    shape: its first choice, any other choice a part of it."""
    choices = r.get("choices") or [{}]
    m, u = choices[0].get("message") or {}, r.get("usage") or {}
    calls = []
    for c in m.get("tool_calls") or []:
        f = c.get("function") or {}
        try:
            inp = json.loads(f.get("arguments")) if isinstance(f.get("arguments"), str) else None
        except json.JSONDecodeError:
            inp = None
        calls.append({"name": f.get("name"), "input": inp})
    details = u.get("completion_tokens_details") or {}
    other = (["reasoning"] if m.get("reasoning_content") or m.get("reasoning") or m.get("reasoning_details")
             or (details.get("reasoning_tokens") or 0) > 0 else [])
    other += ["refusal"] if m.get("refusal") else []
    other += [f"output for {k}" for k, v in sorted(details.items()) if k != "reasoning_tokens" and (_count(v) or 0) > 0]
    content = m.get("content")
    if isinstance(content, list):
        other += [f"content of type {p.get('type') if isinstance(p, dict) else type(p).__name__}" for p in content
                  if not (isinstance(p, dict) and p.get("type") == "text")]
    other += [f"an unread part: {k}" for k in sorted(m) if k not in CHAT_READ and m[k] not in (None, "", [], {})]
    other += ["another choice"] * (len(choices) - 1)
    return {"output": _count(u.get("completion_tokens")), "calls": calls, "text": _text(content) if content else "",
            "other": other, "stop": choices[0].get("finish_reason"), "by_call": choices[0].get("finish_reason") in ("tool_calls", "stop")}


CHAT_READ = ("role", "content", "tool_calls", "reasoning_content", "reasoning", "reasoning_details", "refusal")  # chat_shape's


# ── The tap ────────────────────────────────────────────────────────────────


class Tap:
    """A recording pass-through to `upstream` (module docs). `records` holds
    one dict per request, in the order they came: `{"path", "t_sent",
    "t_done", "status", "request": the body as JSON}`. Bodies are never
    changed; headers pass through but for the hop's own. A request is
    recorded when it comes, and `take` waits for those still streaming: a
    client has the last byte before the tap is done writing it."""

    HOP = {"host", "content-length", "connection", "transfer-encoding", "accept-encoding"}

    def __init__(self, upstream):
        self.upstream = upstream.rstrip("/")
        self.records, self.lock = [], threading.Lock()
        tap = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *a):
                pass

            def do_GET(self):
                self._pass(None)

            def do_POST(self):
                self._pass(self.rfile.read(int(self.headers.get("content-length") or 0)))

            def _pass(self, raw):
                rec = {"path": self.path, "t_sent": time.monotonic(), "t_done": None, "status": None}
                done = threading.Event()
                with tap.lock:
                    tap.records.append((rec, done))
                try:
                    self._forward(rec, raw)
                finally:
                    rec["t_done"] = time.monotonic()
                    done.set()

            def _forward(self, rec, raw):
                try:
                    rec["request"] = json.loads(raw) if raw else None
                except json.JSONDecodeError:
                    rec["request"] = None
                headers = {k: v for k, v in self.headers.items() if k.lower() not in tap.HOP}
                req = urllib.request.Request(tap.upstream + self.path, data=raw, method=self.command, headers=headers)
                try:
                    resp = broker.urlopen(req, timeout=600)  # the daemon's bearer goes nowhere else (b5/broker.py's "No redirect")
                except urllib.error.HTTPError as e:
                    resp = e
                with resp:  # the upstream connection, closed once relayed
                    status = resp.status if hasattr(resp, "status") else resp.code
                    if broker.redirect(status):  # neither followed nor passed on to a client that could follow it
                        rec["status"] = 502
                        body = json.dumps({"type": "error", "error": {"type": "api_error",
                                                                      "message": f"the tap: upstream answered {status}, a redirect: not followed"}}).encode()
                        self.send_response(502)
                        self.send_header("content-type", "application/json")
                        self.send_header("content-length", str(len(body)))
                        self.end_headers()
                        self.wfile.write(body)
                        return
                    rec["status"] = status
                    self.send_response(rec["status"])
                    for k, v in resp.headers.items():
                        if k.lower() not in tap.HOP:
                            self.send_header(k, v)
                    self.send_header("transfer-encoding", "chunked")
                    self.end_headers()
                    while True:
                        chunk = resp.read1(65536) if hasattr(resp, "read1") else resp.read(65536)
                        if not chunk:
                            break
                        self.wfile.write(b"%x\r\n%s\r\n" % (len(chunk), chunk))
                        self.wfile.flush()
                    self.wfile.write(b"0\r\n\r\n")
                    self.wfile.flush()

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    @property
    def url(self):
        return f"http://127.0.0.1:{self.server.server_address[1]}"

    def take(self, wait=30):
        """The records so far, each finished (or given up on after `wait`
        seconds, its `t_done` None), and forget them."""
        with self.lock:
            out, self.records = self.records, []
        for _, done in out:
            done.wait(wait)
        return [rec for rec, _ in out]

    def close(self):
        self.server.shutdown()
        self.server.server_close()
