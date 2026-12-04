#!/usr/bin/env python3
"""Write fixtures/pages/refusals.json: every refusal of `pages/1` with its
followed case (docs/pages.md §5.3, "Advice that works").

Each case is a call that is refused and the same call with the advice
followed, which is accepted. `setup` calls make the page first; a call with
no `page` is sent to it, with "BASE" replaced by its version. A `record`
case edits the setup page's record (`edit`: JSON pointer, value) and reads
it back. `offer` narrows what this cards makes.

The refusal texts (`error`) are pinned by hand: a new case has none, and
`CARDS_BLESS=/tmp/b.jsonl cargo test -p cards-spec --test pages_corpus`
writes what the code says, and `pages_refusals.py --bless /tmp/b.jsonl`
fills the missing ones, for review. This script keeps every pinned text,
by `about`.
"""

import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "fixtures", "pages", "refusals.json")

A = {"from": "file", "path": "data/a.json"}


def rep(x, n):
    """`x` n times, as `{"$repeat": x, "n": n}`, which the test expands: a
    string's text, or a list's elements."""
    return {"$repeat": x, "n": n}


def create(*ops, sources=None, **kw):
    c = {"page": "p", "title": "P"}
    if sources is not None:
        c["sources"] = sources
    c.update(kw)
    if ops:
        c["ops"] = list(ops)
    return c


def change(*ops, **kw):
    c = dict(kw)
    c["base"] = "BASE"
    if ops:
        c["ops"] = list(ops)
    return c


def put(id, kind, body, **kw):
    op = {"op": "put", "id": id, "kind": kind, "body": body}
    op.update(kw)
    return op


def patch(id, **kw):
    op = {"op": "patch", "id": id}
    op.update(kw)
    return op


def md(id, text="x", **kw):
    return put(id, "markdown", {"text": text}, **kw)


def tiles(n, **extra):
    return [dict({"id": f"t{i}", "label": "T", "value": "1"}, **extra) for i in range(1, n + 1)]


def stats(id, ts, **kw):
    return put(id, "stats", {"tiles": ts}, **kw)


def chart(id, **body):
    b = {"plot": "line", "series": [{"id": "s1", "label": "S", "points": [1, 2]}]}
    b.update(body)
    return put(id, "chart", b)


def series(n, points=2):
    return [{"id": f"s{i}", "label": "S", "points": rep([1], points)} for i in range(1, n + 1)]


def items(n, **extra):
    return [dict({"id": f"i{i}", "label": "I"}, **extra) for i in range(1, n + 1)]


def table(id, **body):
    b = {"columns": [{"id": "a", "label": "A", "key": "a"}]}
    b.update(body)
    return put(id, "table", b)


def cols(n):
    return [{"id": f"c{i}", "label": "C", "key": f"k{i}"} for i in range(1, n + 1)]


def buttons(n, act=None):
    return [{"id": f"b{i}", "label": "B", "do": act or {"halt": True}} for i in range(1, n + 1)]


def fields(n):
    return [{"id": f"f{i}", "label": "F", "type": "text"} for i in range(1, n + 1)]


def form(id, fs=None, submit=None):
    return put(id, "form", {"fields": fs or fields(1), "submit": submit or {"save": True}})


CHAT = put("chat", "chat", {"session": "self"})
WITH_CHAT = [create(CHAT)]
WITH_A = [create(sources={"a": A})]

CASES = []


def case(about, refused, followed, setup=None, **kw):
    c = {"about": about}
    if setup:
        c["setup"] = setup
    c.update(kw)
    c["refused"] = refused
    c["followed"] = followed
    CASES.append(c)


# ── The call ──────────────────────────────────────────────────────────────

big = rep("x", 9000)
case("a call over 16 KiB", create(md("a", big), md("b", big)), create(md("a", big)))
case("an unknown parameter", create(color="red"), create())
case("read with anything else", {"page": "p", "read": True, "title": "P"}, {"page": "p", "read": True})
case("list with anything else", {"list": True, "page": "p"}, {"list": True})
case("delete with anything else", {"page": "p", "base": "BASE", "delete": True, "title": "Q"}, {"page": "p", "base": "BASE", "delete": True}, setup=[create()])
case("a title over 80", create(title=rep("T", 81)), create(title=rep("T", 80), sub="T"))
case("a new page with no title", {"page": "p", "ops": [md("a")]}, {"page": "p", "title": "P", "ops": [md("a")]})
case("a sub over 120", create(sub=rep("s", 121)), create(sub=rep("s", 120)))
case("17 ops", create(*[md(f"b{i}") for i in range(17)]), create(*[md(f"b{i}") for i in range(16)]))
case("a call that changes nothing", {"page": "p", "base": "BASE"}, {"page": "p", "base": "BASE", "title": "Q"}, setup=[create()])
case(
    "a base that isn't a version",
    {"page": "p", "base": "14", "title": "Q"},
    {"page": "p", "base": "BASE", "title": "Q"},
    setup=[create()],
    section="§5.3",
    design='base: "14" isn\'t a page\'s version; copy the base= token of the last result, or read the page',
)
nine = [md(f"b{i}") for i in range(1, 10)]
case("remove with 9 ids", change({"op": "remove", "ids": [f"b{i}" for i in range(1, 10)]}), change({"op": "remove", "ids": [f"b{i}" for i in range(1, 9)]}), setup=[create(*nine)])
binds9 = {f"tiles.t{i}.{f}": "a.k" for i in (1, 2, 3) for f in ("was", "state", "series")}
binds8 = dict(list(binds9.items())[:8])
case("9 bound paths on a block", change(stats("s", tiles(3), bind=binds9)), change(stats("s", tiles(3), bind=binds8)), setup=WITH_A)
case("a block title over 80", create(md("a", title=rep("T", 81))), create(md("a", title=rep("T", 80))))
case("a chat with a span", create(dict(CHAT, span=6)), create(CHAT))
case(
    "a bound path naming no item",
    change(stats("s", tiles(1), bind={"tiles.t9.value": "a.k"})),
    change(stats("s", [{"id": "t1", "label": "T"}], bind={"tiles.t1.value": "a.k"})),
    setup=WITH_A,
)
case("a path its kind doesn't bind", change(md("m", bind={"rows": "a.k"})), change(put("m", "markdown", {}, bind={"text": "a.k"})), setup=WITH_A)
case(
    "a patch removing 9 items",
    change(patch("l", remove=[f"items.i{i}" for i in range(1, 10)])),
    change(patch("l", remove=[f"items.i{i}" for i in range(1, 9)])),
    setup=[create(put("l", "list", {"items": items(9)}))],
)
case("a patch title over 80", change(patch("a", title=rep("T", 81))), change(patch("a", title=rep("T", 80))), setup=[create(md("a"))])
case("a patch that changes nothing", change(patch("a")), change(patch("a", title="A")), setup=[create(md("a"))])
case(
    "a patch typing what it binds",
    change(patch("s", set={"tiles.t1.value": "41"}, bind={"tiles.t1.value": "a.k"})),
    change(patch("s", bind={"tiles.t1.value": "a.k"})),
    setup=[create(stats("s", tiles(1)), sources={"a": A})],
)
case(
    "a patch removing what it changes",
    change(patch("l", remove=["items.i1"], set={"items.i1.label": "J"})),
    change(patch("l", remove=["items.i1"])),
    setup=[create(put("l", "list", {"items": items(2)}))],
)

# ── Sources ───────────────────────────────────────────────────────────────

case(
    "a session other than self",
    create(sources={"s": {"from": "daemon", "what": "session", "session": "20261203-212004-9f3a"}}),
    create(sources={"s": {"from": "daemon", "what": "session", "session": "self"}}),
)
case(
    "sessions with a session",
    create(sources={"s": {"from": "daemon", "what": "sessions", "session": "self"}}),
    create(sources={"s": {"from": "daemon", "what": "sessions"}}),
)
case(
    "a session with cwd",
    create(sources={"s": {"from": "daemon", "what": "session", "session": "self", "cwd": "."}}),
    create(sources={"s": {"from": "daemon", "what": "session", "session": "self"}}),
)
case(
    "sessions of another folder",
    create(sources={"s": {"from": "daemon", "what": "sessions", "cwd": "/home/haseeb"}}),
    create(sources={"s": {"from": "daemon", "what": "sessions", "cwd": "."}}),
)
case(
    "telemetry's config",
    create(sources={"t": {"from": "telemetry", "method": "telemetry.config"}}),
    create(sources={"t": {"from": "telemetry", "method": "telemetry.summary"}}),
)
case(
    "a control character in a param",
    create(sources={"t": {"from": "telemetry", "method": "telemetry.session", "params": {"id": "a\u0007b"}}}),
    create(sources={"t": {"from": "telemetry", "method": "telemetry.session", "params": {"id": "ab"}}}),
)
case(
    "a bidi control in a path",
    create(sources={"f": {"from": "file", "path": "data/a\u202eb.json"}}),
    create(sources={"f": {"from": "file", "path": "data/ab.json"}}),
)
case(
    "lines on a json file",
    create(sources={"f": {"from": "file", "path": "data/a.json", "lines": 10}}),
    create(sources={"f": {"from": "file", "path": "data/a.json"}}),
)
case(
    "an empty path component",
    create(sources={"f": {"from": "file", "path": "data//a.json"}}),
    create(sources={"f": {"from": "file", "path": "data/a.json"}}),
)
case(
    "a path that climbs",
    create(sources={"f": {"from": "file", "path": "../notes/a.json"}}),
    create(sources={"f": {"from": "file", "path": "/home/haseeb/Projects/notes/a.json"}}),
)
case("a source called saved", create(sources={"saved": A}), create(sources={"kept": A}))
case(
    "a file read too often",
    create(sources={"checks": {"from": "file", "path": "out/checks.json", "every": 1}}),
    create(sources={"checks": {"from": "file", "path": "out/checks.json", "every": 2}}),
    section="§5.3",
    design="sources.checks.every: 1 is under a file's 2 s",
)
eight = {f"s{i}": A for i in range(1, 9)}
case("a ninth source", change(sources={"s9": A}), change(sources={"s9": A, "s1": None}), setup=[create(sources=eight)])

# ── Selectors ─────────────────────────────────────────────────────────────

bind = lambda sel: change(stats("s", [{"id": "t1", "label": "T"}], bind={"tiles.t1.value": sel}))
case("a control character in a selector", bind("a.k\u0001"), bind("a.k"), setup=WITH_A)
case("a selector over 160", bind("a" + ".k" * 80), bind("a" + ".k" * 79), setup=WITH_A)
case("7 ops in a selector", bind("a|first|first|first|first|first|first|first"), bind("a|first|first|first|first|first|first"), setup=WITH_A)
case("an op that isn't one", bind("a|uniq"), bind("a|count"), setup=WITH_A)
case(
    "a selector naming no source",
    change(md("x"), md("y"), stats("facts", [{"id": "cost", "label": "Cost"}], bind={"tiles.cost.value": "sess|count"})),
    change(md("x"), md("y"), stats("facts", [{"id": "cost", "label": "Cost"}], bind={"tiles.cost.value": "pr|count"})),
    setup=[create(sources={"checks": A, "pr": A})],
    section="§5.3",
    design='ops[2].bind["tiles.cost.value"]: no source "sess" (sources: checks, pr)',
)

# ── The page ──────────────────────────────────────────────────────────────

case("a second chat", change(put("c2", "chat", {"session": "self"})), change(put("chat", "chat", {"session": "self"})), setup=WITH_CHAT)
blocks24 = [create(*[md(f"b{i}") for i in range(1, 13)]), change(*[md(f"b{i}") for i in range(13, 25)])]
case("a 25th block", change(md("b25")), change({"op": "remove", "id": "b1"}, md("b25")), setup=blocks24)
case(
    "a block that isn't there",
    change(md("facts"), {"op": "move", "id": "tests", "after": "facts"}),
    change(md("facts"), {"op": "move", "id": "checks", "after": "facts"}),
    setup=[create(*[md(b) for b in ["facts", "checks", "rounds", "left", "acts"]], CHAT, page="pr-150")],
    section="§5.3",
    design='ops[1]: no block "tests" on pr-150 (it has: facts, checks, rounds, left, acts, chat)',
)
case(
    "a source taken from under its binding",
    change(sources={"a": None}),
    change(patch("s", bind={"tiles.t1.value": None}, set={"tiles.t1.value": "41"}), sources={"a": None}),
    setup=[create(stats("s", [{"id": "t1", "label": "T"}], bind={"tiles.t1.value": "a.k"}), sources={"a": A})],
)
bound8 = lambda b: put(b, "stats", {"tiles": [{"id": f"t{i}", "label": "T"} for i in (1, 2)]}, bind={f"tiles.t{i}.{f}": "a.k" for i in (1, 2) for f in ("was", "state", "series", "value")})
case(
    "a 33rd bound path",
    change(put("e", "stats", {"tiles": [{"id": "t1", "label": "T"}]}, bind={"tiles.t1.value": "a.k"})),
    change(stats("e", tiles(1))),
    setup=[create(bound8("b1"), bound8("b2"), bound8("b3"), bound8("b4"), sources={"a": A})],
)
long = rep("x", 16000)
case(
    "a page over 128 KiB",
    change(md("b9", long)),
    change(md("b9", rep("x", 500))),
    setup=[create(md("b1", long))] + [change(md(f"b{i}", long)) for i in range(2, 9)],
)
pts = rep([7], 240)
full = lambda b: put(b, "chart", {"plot": "line", "series": [{"id": f"s{i}", "label": "S", "points": pts} for i in range(1, 5)]})
case(
    "a page over 8,000 values",
    change(full("c9")),
    change(chart("c9")),
    setup=[create(full("c1"), full("c2"))] + [change(full(f"c{i}"), full(f"c{i + 1}")) for i in (3, 5, 7)],
)
case(
    "removing an item that is bound",
    change(patch("c", remove=["series.s1"])),
    change(patch("c", remove=["series.s1"], bind={"series.s1.points": None})),
    setup=[create(put("c", "chart", {"plot": "line", "series": [{"id": "s1", "label": "S"}, {"id": "s2", "label": "S", "points": [1]}]}, bind={"series.s1.points": "a"}), sources={"a": A})],
)
case("appending to text", change(patch("m", append={"text": ["y"]})), change(patch("m", set={"text": "y"})), setup=[create(md("m"))])
case("a button that tells with no chat", create(put("acts", "actions", {"buttons": buttons(1, {"tell": "Go."})})), create(put("acts", "actions", {"buttons": buttons(1, {"tell": "Go."})}), CHAT))
case(
    "a refresh of no source",
    change(put("acts", "actions", {"buttons": buttons(1, {"refresh": ["b"]})})),
    change(put("acts", "actions", {"buttons": buttons(1, {"refresh": ["a"]})})),
    setup=WITH_A,
)
case(
    "a kind this cards doesn't make",
    create(chart("c")),
    create(md("c")),
    offer=["markdown", "stats", "status"],
    section="§5.3",
    design='ops[0].kind: this cards doesn\'t make "chart" yet (it makes: markdown, stats, status)',
)

step = lambda i: {"id": f"s{i:02d}-" + "x" * 20, "label": rep("L", 100), "state": "done", "note": rep("n", 80)}
case("a plan over 4 KiB", create(put("pl", "plan", {"steps": [step(i) for i in range(20)]})), create(put("pl", "plan", {"steps": [step(i) for i in range(12)]})))
big_button = lambda i: {"id": f"b{i}", "label": rep("L", 40), "note": rep("n", 160), "do": {"tell": rep("t", 500)}}
case(
    "an actions body over 4 KiB",
    change(put("acts", "actions", {"buttons": [big_button(i) for i in range(6)]})),
    change(put("acts", "actions", {"buttons": [big_button(i) for i in range(4)]})),
    setup=WITH_CHAT,
)

# ── Records ───────────────────────────────────────────────────────────────

case("a newer page record", None, None, setup=[create(md("a"))], record=[["/format", 2]])
case("a record using a block id twice", None, None, setup=[create(md("a"), md("b"))], record=[["/blocks/1/id", "a"]])
case(
    "a record typing a bound path",
    None,
    None,
    setup=[create(stats("s", [{"id": "t1", "label": "T"}], bind={"tiles.t1.value": "a.k"}), sources={"a": A})],
    record=[["/blocks/0/body/tiles/0/value", "41"]],
)
case("a record with markdown over 16 KiB", None, None, setup=[create(md("m", rep("x", 16000)))], record=[["/blocks/0/body/text", rep("é", 8193)]])
EIGHT = {f"s{i}": A for i in range(8)}
NINTH = {"from": "file", "path": "data/a.json", "by": "20261203-212004-9f3a"}
case("a record with 9 sources", None, None, setup=[create(sources=EIGHT)], record=[["/sources/s8", NINTH]])
case("a record whose block is past its page", None, None, setup=[create(md("a"))], record=[["/blocks/0/rev", 2]])

# ── Kinds ─────────────────────────────────────────────────────────────────

case("a put typing what it binds", change(stats("s", tiles(1), bind={"tiles.t1.value": "a.k"})), change(stats("s", [{"id": "t1", "label": "T"}], bind={"tiles.t1.value": "a.k"})), setup=WITH_A)
case("a tile with no value", create(stats("s", [{"id": "t1", "label": "T"}])), create(stats("s", tiles(1))))
fat = [dict(t, label=rep("L", 60), value=rep("v", 24), unit=rep("u", 16), series=rep([1000.5], 32)) for t in tiles(6)]
case("a stats body over 2 KiB", create(stats("s", fat)), create(stats("s", fat[:3])))
case("a tile id used twice", create(stats("s", [tiles(1)[0], tiles(1)[0]])), create(stats("s", tiles(2))))
states = lambda n: {f"w{i}": "ok" for i in range(n)}
case("13 state words", create(put("l", "list", {"items": items(1), "states": states(13)})), create(put("l", "list", {"items": items(1), "states": states(12)})))
case("a control character in a state word", create(put("l", "list", {"items": items(1), "states": {"w\u0000": "ok"}})), create(put("l", "list", {"items": items(1), "states": {"w": "ok"}})))
case("markdown of 401 lines", create(md("m", "a\n" * 400 + "a")), create(md("m", "a\n" * 399 + "a")))
case("rows on a typed markdown", create(put("m", "markdown", {"text": "x", "rows": 6})), create(md("m")))
case("7 tiles", create(stats("s", tiles(7))), create(stats("s", tiles(6))))
case("a tile label over 60", create(stats("s", tiles(1, label=rep("L", 61)))), create(stats("s", tiles(1, label=rep("L", 60)))))
case("a tile value over 24", create(stats("s", tiles(1, value=rep("v", 25)))), create(stats("s", tiles(1, value=rep("v", 24)))))
case("a tile series over 32", create(stats("s", tiles(1, series=rep([1], 33)))), create(stats("s", tiles(1, series=rep([1], 32)))))
case("a status text over 80", create(put("st", "status", {"text": rep("t", 81)})), create(put("st", "status", {"text": rep("t", 80), "detail": "t"})))
case(
    "progress with n missing and of bound",
    change(put("st", "status", {"text": "Porting", "progress": {}}, bind={"progress.of": "a|count"})),
    change(put("st", "status", {"text": "Porting", "progress": {"n": 3}}, bind={"progress.of": "a|count"})),
    setup=WITH_A,
)
case("101 list items", create(put("l", "list", {"items": items(101)})), create(put("l", "list", {"items": items(100)})))
case("a list label over 120", create(put("l", "list", {"items": items(1, label=rep("L", 121))})), create(put("l", "list", {"items": items(1, label=rep("L", 120))})))
case("9 columns", create(table("t", columns=cols(9))), create(table("t", columns=cols(8))))
case("201 table rows", create(table("t", rows=[{"id": f"r{i}", "a": 1} for i in range(201)])), create(table("t", rows=[{"id": f"r{i}", "a": 1} for i in range(200)])))
case("a column label over 40", create(table("t", columns=[{"id": "a", "label": rep("L", 41), "key": "a"}])), create(table("t", columns=[{"id": "a", "label": rep("L", 40), "key": "a"}])))
case("a row key no column reads", create(table("t", rows=[{"id": "r", "a": 1, "z": 2}])), create(table("t", rows=[{"id": "r", "a": 1}])))
case("a cell over 120", create(table("t", rows=[{"id": "r", "a": rep("c", 121)}])), create(table("t", rows=[{"id": "r", "a": rep("c", 120)}])))
case("241 x labels", create(chart("c", x=rep(["a"], 241))), create(chart("c", x=rep(["a"], 240))))
case("an x label over 16", create(chart("c", x=[rep("x", 17)])), create(chart("c", x=[rep("x", 16)])))
case("5 series", create(chart("c", series=series(5))), create(chart("c", series=series(4))))
marks = lambda n: [{"id": f"m{i}", "y": 1, "label": "M"} for i in range(n)]
case("3 marks", create(chart("c", marks=marks(3))), create(chart("c", marks=marks(2))))
case("a series label over 40", create(chart("c", series=[{"id": "s", "label": rep("L", 41), "points": [1]}])), create(chart("c", series=[{"id": "s", "label": rep("L", 40), "points": [1]}])))
case("241 points", create(chart("c", series=series(1, 241))), create(chart("c", series=series(1, 240))))
case("a mark label over 16", create(chart("c", marks=[{"id": "m", "y": 1, "label": rep("M", 17)}])), create(chart("c", marks=[{"id": "m", "y": 1, "label": rep("M", 16)}])))
case("a plot that isn't one", create(chart("c", plot="pie")), create(chart("c", plot="bars")), section="§5.3", design='ops[0].body.plot: "pie" is not a plot (bars, stack, line)')
case("101 log lines", create(put("g", "log", {"lines": rep(["l"], 101)})), create(put("g", "log", {"lines": rep(["l"], 100)})))
case("a log line over 240", create(put("g", "log", {"lines": [rep("l", 241)]})), create(put("g", "log", {"lines": [rep("l", 240)]})))
case("a chat of another session", create(put("chat", "chat", {"session": "20261203-212004-9f3a"})), create(CHAT))
case("7 buttons", create(put("a", "actions", {"buttons": buttons(7)})), create(put("a", "actions", {"buttons": buttons(6)})))
case("a button label over 40", create(put("a", "actions", {"buttons": [{"id": "b", "label": rep("L", 41), "do": {"halt": True}}]})), create(put("a", "actions", {"buttons": [{"id": "b", "label": rep("L", 40), "do": {"halt": True}}]})))
case("a tell over 500", change(put("a", "actions", {"buttons": buttons(1, {"tell": rep("t", 501)})})), change(put("a", "actions", {"buttons": buttons(1, {"tell": rep("t", 500)})})), setup=WITH_CHAT)
case("a refresh of 9 sources", change(put("a", "actions", {"buttons": buttons(1, {"refresh": rep(["a"], 9)})})), change(put("a", "actions", {"buttons": buttons(1, {"refresh": True})})), setup=WITH_A)
case("a refresh of saved", change(put("a", "actions", {"buttons": buttons(1, {"refresh": ["saved"]})})), change(put("a", "actions", {"buttons": buttons(1, {"refresh": ["a"]})})), setup=WITH_A)
case("6 fields", create(form("f", fields(6))), create(form("f", fields(5))))
case("a field label over its cap", create(form("f", [{"id": "f", "label": rep("L", 61), "type": "text"}])), create(form("f", [{"id": "f", "label": rep("L", 40), "type": "text"}])))
choice = lambda opts: [{"id": "c", "label": "C", "type": "choice", "options": opts}]
case("7 choices", create(form("f", choice([f"o{i}" for i in range(7)]))), create(form("f", choice([f"o{i}" for i in range(6)]))))
case("a choice over 60", create(form("f", choice([rep("o", 61), "b"]))), create(form("f", choice([rep("o", 60), "b"]))))
case("options on a text field", create(form("f", [{"id": "f", "label": "F", "type": "text", "options": ["a", "b"]}])), create(form("f", fields(1))))
case("min on a text field", create(form("f", [{"id": "f", "label": "F", "type": "text", "min": 1}])), create(form("f", fields(1))))
case("a save with a label", create(form("f", submit={"save": True, "label": "Keep"})), create(form("f")))
case("a submit label over 40", change(form("f", submit={"label": rep("L", 41), "tell": "Go."})), change(form("f", submit={"label": rep("L", 40), "tell": "Go."})), setup=WITH_CHAT)
case("a submit with no tell", change(form("f", submit={"label": "Go"})), change(form("f", submit={"save": True})), setup=WITH_CHAT)
case("a submit tell over 500", change(form("f", submit={"label": "Go", "tell": rep("t", 501)})), change(form("f", submit={"label": "Go", "tell": rep("t", 500)})), setup=WITH_CHAT)


def main():
    old = {}
    if os.path.exists(OUT):
        for c in json.load(open(OUT))["cases"]:
            old[c["about"]] = c.get("error")
    # `--bless FILE`: the texts the test wrote (one JSON object a line,
    # {"about", "error"}), for the cases that have none yet.
    if len(sys.argv) == 3 and sys.argv[1] == "--bless":
        for line in open(sys.argv[2]):
            b = json.loads(line)
            if old.get(b["about"]) is None:
                old[b["about"]] = b["error"]
    seen = set()
    for c in CASES:
        assert c["about"] not in seen, c["about"]
        seen.add(c["about"])
        c["error"] = old.get(c["about"])
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w") as f:
        json.dump({"cases": CASES}, f, indent=1, ensure_ascii=False)
        f.write("\n")
    print(f"{len(CASES)} cases, {sum(1 for c in CASES if c['error'] is None)} to bless")


if __name__ == "__main__":
    main()
