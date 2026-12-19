"""A second implementation of `cards_spec::control` (docs/control.md v4.1)
for its goldens in `fixtures/control/`, written apart from the Rust:

- `codes.json`: §3.5's code↔exit table, each code's reasons, and the key a
  reason goes under (§1.4), written whole from the table below;
- `request_ids.json`: §3.6's request-id grammar and the relay's first check
  of an id against its host's clock (`verdict`);
- `ops.json`: an attempt's `op` (§3.6), SHA-256 over `control/op/1`, `cmd`,
  the args sorted, `if_rev` and the target's JSON, each after a NUL;
- `targets.json`: §2.3's target as the wire carries it, each selector's
  grammar and the one rule across them (`showing` names no desk or window).
"""

import hashlib
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FIX = ROOT / "fixtures" / "control"

# §3.5, row by row: exit, then its codes.
EXITS = [
    (1, ["full", "internal"]),
    (2, ["bad_request", "bad_params", "unknown_method", "too_large", "ambiguous", "conflict"]),
    (3, ["no_desk", "unavailable", "wrong_daemon", "duplicate"]),
    (4, ["not_allowed"]),
    (5, ["stale"]),
    (6, ["busy", "in_progress"]),
    (7, ["rate_limited", "overloaded"]),
    (8, ["not_found"]),
    (9, ["unsupported", "protocol"]),
    (10, ["timeout", "unknown_outcome"]),
    (11, ["cancelled"]),
]

# §1.4's list, in its order.
CODES = (
    "bad_request bad_params unknown_method too_large ambiguous conflict no_desk unavailable wrong_daemon duplicate "
    "not_allowed stale busy in_progress rate_limited overloaded not_found unsupported protocol full internal "
    "cancelled timeout unknown_outcome"
).split()

# §3.5's reasons: (reasons, required). `full: attachments` is §4.4's.
WHYS = {
    "not_allowed": ("user_only off stopped grant_ended focused_pane id_predates_grant", True),
    "busy": ("needs_you unsent_text gesture pointer attaching restoring no_room fold", True),
    "unsupported": ("not_live reveals_not_live phase split_off", True),
    "cancelled": ("deadline disconnected stopped grant_ended", True),
    "unknown_outcome": ("expired desk_gone relay_restarted several_desks", True),
    "full": ("attachments", False),
}

H_MS = 15 * 60 * 1000
RID = re.compile(r"r1-([0-9a-f]{8})-(0|[1-9][0-9]{0,19})-([0-9a-f]{16,32})")


def write_codes():
    exit_of = {c: e for e, cs in EXITS for c in cs}
    assert sorted(exit_of) == sorted(CODES), "every code has one exit"
    rows = []
    for c in CODES:
        whys, required = WHYS.get(c, ("", False))
        rows.append({
            "code": c,
            "exit": exit_of[c],
            "reason_key": "detail" if c == "unknown_outcome" else "why",
            "why": whys.split(),
            "why_required": required,
        })
    return {
        "about": "docs/control.md §1.4 and §3.5: each code, its exit, and its reasons. Written by scripts/oracle_control.py.",
        "exit_ok": 0,
        "exit_no_lane": 3,
        "codes": rows,
    }


def verdict(case):
    """`ok`, or the code the relay answers (`bad_request`, or
    `unknown_outcome` for an id expired)."""
    m = RID.fullmatch(case["id"])
    if not m or int(m.group(2)) >= 2**64:
        return "bad_request"
    boot, ms = m.group(1), int(m.group(2))
    now = case["now"]
    if boot != now["boot"]:
        return "unknown_outcome: expired"
    if ms > now["ms"]:
        return "bad_request"
    if now["ms"] - ms >= H_MS:
        return "unknown_outcome: expired"
    return "ok"


def sorted_compact(v):
    assert not isinstance(v, float), "no command's args take a fraction"
    return json.dumps(v, ensure_ascii=False, separators=(",", ":"), sort_keys=True)


def target_json(t):
    """The target's JSON: its keys in the wire's order; a desk named
    `desktop-<hex>` is the hex alone."""
    out = {}
    for k in ("desk", "window", "pane", "tab", "showing"):
        if k in t:
            v = t[k]
            if k == "desk" and v.startswith("desktop-"):
                v = v[len("desktop-"):]
            out[k] = v
    assert set(t) <= set(out), t
    return json.dumps(out, ensure_ascii=False, separators=(",", ":"))


def fill_op(case):
    rev = "" if case.get("if_rev") is None else str(case["if_rev"])
    pre = "\0".join(["control/op/1", case["cmd"], sorted_compact(case.get("args", {})), rev, target_json(case.get("target", {}))])
    case["preimage"] = pre
    case["op"] = hashlib.sha256(pre.encode()).hexdigest()[:32]


HEX = re.compile(r"[0-9a-f]{6,32}")
HOST = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}")
CHAT = re.compile(r"[A-Za-z0-9._:-]{1,128}")
POSITIVE = re.compile(r"[1-9][0-9]{0,19}")


def positive(s, most=2**64 - 1):
    return bool(POSITIVE.fullmatch(s)) and int(s) <= most


def desk_ok(s):
    if s.startswith("desktop-"):
        return bool(HEX.fullmatch(s[len("desktop-"):]))
    return bool(HEX.fullmatch(s) or HOST.fullmatch(s))


def tab_ok(s):
    if s in ("next", "prev", "last"):
        return True
    if s.startswith("nth:"):
        return positive(s[4:], 2**32 - 1)
    return s.startswith("t") and positive(s[1:])


def target_verdict(t):
    """`ok`, or `bad_params`: every key known, each selector in its
    grammar, and `showing` (which picks the desk and the window) with
    neither a desk nor a window."""
    level = {
        "desk": desk_ok,
        "window": lambda s: s.startswith("w") and positive(s[1:]),
        "pane": lambda s: s.startswith("p") and positive(s[1:]),
        "tab": tab_ok,
        "showing": lambda s: bool(CHAT.fullmatch(s)),
    }
    for k, v in t.items():
        if k not in level or not isinstance(v, str) or not level[k](v):
            return "bad_params"
    if "showing" in t and ("desk" in t or "window" in t):
        return "bad_params"
    return "ok"


def fill(path, dump):
    """`(before, after)` for one fixture file."""
    before = path.read_text() if path.exists() else ""
    if path.name == "codes.json":
        return before, dump(write_codes())
    f = json.loads(before)
    for case in f["cases"]:
        if path.name == "request_ids.json":
            case["verdict"] = verdict(case)
        elif path.name == "ops.json":
            fill_op(case)
        elif path.name == "targets.json":
            case["verdict"] = target_verdict(case["target"])
    return before, dump(f)


def files():
    return [FIX / n for n in ("codes.json", "request_ids.json", "ops.json", "targets.json")]
