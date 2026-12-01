#!/usr/bin/env python3
"""B5a's mutation pass: break the method on purpose, one exact edit at a
time, and check that a named test of eval's suite catches it.

Each mutation switches off one rule of the method as eval/b5 states it, in
a copy of this checkout's `eval/` (the checkout is never touched), then
runs `python3 -m unittest discover -s tests` there. The copy is laid out
as the checkout is (`eval/` and `docs/`: the suite reads §2.8), and the
pass first runs the suite on it unmutated: if that fails, nothing after
it means anything, and the pass stops. A mutation counts as caught only
if a named test failed on it; a test module that fails to import is no
test, so that run is bad, and so is one whose anchor isn't found exactly
once. The pass is good only with every mutation caught: a survivor is a
rule no test holds. A mutation of a hidden check (`tasks/checks/`) is
frozen again in its copy (the set's digest, `tasks/set.sha256`): the
digest's own test would catch any edit of the set, so what has to catch
it is a test of what the check holds (review #14 round 6, R6-3).

    python3 eval/mutate.py [--jobs N] [--out FILE] [--anchors] [FILTER]

`FILTER` runs only the mutations whose name contains it; `--anchors` only
checks that every anchor is found once (fast, no test runs). The results
of the pass at a commit are in the PR that commits it.
"""

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

EVAL = Path(__file__).resolve().parent
C, T, N, K, R = "b5/classify.py", "b5/turns.py", "b5/count.py", "b5/calibrate.py", "b5/report.py"
H, S, D, P, X = "b5/harness.py", "b5/spend.py", "b5/desk.py", "b5/providers.py", "b5/taskset.py"
E, M, U, J = "b5/estimate.py", "b5/daemon.py", "run.py", "tasks/set.json"
B = "b5/broker.py"
CK = "tasks/checks/"  # a hidden check: its mutation is frozen again (module docs)
A = "../docs/blocks.md"  # §2.8, the authority: the copy holds docs/ beside eval/

MUTATIONS = [
    # The turn and the round (turns.py)
    ("turn: queued_auto (the user's missed steer) isn't user-initiated", T, 'USER_TRIGGERS = ("user", "queued_auto")', 'USER_TRIGGERS = ("user",)'),
    ("turn: event_auto counts as user-initiated", T, 'USER_TRIGGERS = ("user", "queued_auto")', 'USER_TRIGGERS = ("user", "queued_auto", "event_auto")'),
    ("round: a reset keeps what the round drew", T, '                    r.calls, r.text, r.resets = [], "", r.resets + 1', '                    r.resets = r.resets + 1'),
    ("round: counted by response_start, a usage with none is no round", T,
     "r = next((r for r in reversed(turn.rounds) if r.usage is None), None) or _new_round(turn, t)",
     "r = next((r for r in reversed(turn.rounds) if r.usage is None), None) or Round(index=-1)"),
    ("call: streamed arguments ignored (only tool_use)", T, '            elif llm == "tool_use_delta":\n                call = calls.get(s.get("tool_id"))',
     '            elif False:\n                call = calls.get(s.get("tool_id"))'),
    ("call: tool_use after a start adds a second call", T, "                call = calls.get(tid)\n                if call is None:",
     "                call = None\n                if call is None:"),
    ("steer: a delivered steer isn't in the timeline", T, '            turn.timeline.append(("user", s.get("message", ""), True))', "            pass"),
    # The classifier (classify.py)
    ("classifier: k rounds close, not k - 1", C, "closing_rounds=max(len(rs) - 1, 0),", "closing_rounds=len(rs),"),
    ("classifier: the closing input includes R1", C, "closing_input=sum(r.input_side for r in later),", "closing_input=sum(r.input_side for r in rs),"),
    ("classifier: the closing input is the uncached part only", C, "closing_input=sum(r.input_side for r in later),",
     'closing_input=sum((r.usage or {}).get("input_tokens", 0) for r in later),'),
    ("classifier: a block result anchors too", C, 'if item[0] == "user" or (item[0] == "result" and item[1].name != block_tool):',
     'if item[0] == "user" or item[0] == "result":'),
    ("classifier: the user's message doesn't anchor", C, 'if item[0] == "user" or (item[0] == "result" and item[1].name != block_tool):',
     'if item[0] == "result" and item[1].name != block_tool:'),
    ("classifier: only the opening message anchors (a steer doesn't)", C, 'if item[0] == "user" or (item[0] == "result" and item[1].name != block_tool):',
     'if (item[0] == "user" and not item[2]) or (item[0] == "result" and item[1].name != block_tool):'),
    ("classifier: a card is block-like, not the turn's work", C, 'if item[0] == "user" or (item[0] == "result" and item[1].name != block_tool):',
     'if item[0] == "user" or (item[0] == "result" and item[1].name not in (block_tool, "cards_ui")):'),
    ("classifier: the first anchor, not the last", C, "            at = i\n", "            at = i if at < 0 else at\n"),
    ("classifier: an unmeasured turn counts as complete", C, "complete=bool(rs) and turn.measured,", "complete=bool(rs),"),
    # Counting (count.py)
    ("count: no framing on a calibrated call", N, "return self.call_framing + self.fit.ratio * self.proxy(compact(call_input))",
     "return self.fit.ratio * self.proxy(compact(call_input))"),
    ("count: the proxy uncalibrated (ratio ignored)", N, "return self.call_framing + self.fit.ratio * self.proxy(compact(call_input))",
     "return self.call_framing + self.proxy(compact(call_input))"),
    ("count: a call counted from its pretty JSON, not compact", N, "return self.call_framing + self.fit.ratio * self.proxy(compact(call_input))",
     "return self.call_framing + self.fit.ratio * self.proxy(__import__('json').dumps(call_input, indent=1))"),
    ("count: the uncalibrated framing dropped", N, "return UNCALIBRATED_FRAMING + self.proxy(compact(call_input))", "return self.proxy(compact(call_input))"),
    ("count: an uncalibrated count can flip the default", N, 'class Uncalibrated(Counter):\n    kind = "uncalibrated"\n',
     'class Uncalibrated(Counter):\n    kind = "uncalibrated"\n    can_flip_default = True\n'),
    ("count: a result read once, not by every later round", N, "result_input += counter.text(item[1].text) * rounds_after", "result_input += counter.text(item[1].text)"),
    ("count: a result also counts the round that made it", N, "result_input, result_framing_input, rounds_after = 0.0, 0.0, 0",
     "result_input, result_framing_input, rounds_after = 0.0, 0.0, 1"),
    ("count: a result is read at least once, even with no round after it", N, "result_input += counter.text(item[1].text) * rounds_after",
     "result_input += counter.text(item[1].text) * max(rounds_after, 1)"),
    ("count: per round sums every round, callless too", N, "per_round = [sum(per_call[c.tool_id] for c in r.block_calls()) for r in turn.rounds if r.block_calls()]",
     "per_round = [sum(per_call[c.tool_id] for c in r.block_calls()) for r in turn.rounds]"),
    ("definition: counted over the whole first request, not its first message", N, '"messages": prefix["messages"][:1]}', '"messages": prefix["messages"]}'),
    ("definition: a prefix with no cards_block isn't refused", N, "    if len(off[\"tools\"]) == len(on[\"tools\"]):\n        raise", "    if False:\n        raise"),
    # The calibration (calibrate.py)
    ("calibration: fewer than 200 pairs accepted", K, "    if len(points) < CALIBRATION_MIN:\n        raise", "    if len(points) < 2:\n        raise"),
    ("calibration: the framing is the whole intercept (the receipt left in)", K, "framing=a - b * receipt_proxy,", "framing=a,"),
    ("calibration: the leave-one-out spread not computed", K, "loo = [ols(points[:i] + points[i + 1:]) for i in range(len(points))]", "loo = [(a, b)]"),
    ("probe: the pair differs by more than the call (the result left out)", K, '"tool_use_id": PROBE_ID', '"tool_use_id": PROBE_ID + "x"'),
    # The gate (report.py)
    ("gate: callless turns pull the per-turn median down", R, 'with_calls = [r["attributed"]["block_output"] for r in on if r["attributed"] and r["attributed"]["block_calls"]]',
     'with_calls = [r["attributed"]["block_output"] for r in on if r["attributed"]]'),
    ("gate: closing share over 50%", R, 'share <= GATE["closing_rounds"]["share"]', "share <= 0.5"),
    ("gate: two closing rounds in a turn allowed", R, "max(closing) <= 1 and share", "max(closing) <= 2 and share"),
    ("gate: outcome compares pooled pass counts the other way", R, "        if off_p > on_p:", "        if on_p > off_p:"),
    # The set's shape (report.py)
    ("shape: read with blocks on", R, '        if r["arm"] == "off":\n            rows_of_run', '        if r["arm"] == "on":\n            rows_of_run'),
    ("shape: coding at 5 rounds", R, "        return rounds >= 6", "        return rounds >= 5"),
    ("shape: short of 3 rounds", R, "        return 1 <= rounds <= 2", "        return 1 <= rounds <= 3"),
    ("shape: a task's longest turn, not its turns' sum", R, '    rounds = sum(r["rounds"] for r in rows)', '    rounds = max((r["rounds"] for r in rows), default=0)'),
    ("shape: a no-tool run with a tool call", R, '        return bool(rows) and all(r["tool_calls"] == 0 for r in rows)', "        return bool(rows)"),
    ("shape: a no-tool run with no turn", R, '        return bool(rows) and all(r["tool_calls"] == 0 for r in rows)', '        return all(r["tool_calls"] == 0 for r in rows)'),
    ("shape: a skipped answer counts", R, '        return any(s.get("step") in ("answer", "hand_back") and not s.get("skipped") for s in steps)',
     '        return any(s.get("step") in ("answer", "hand_back") for s in steps)'),
    ("shape: a hand-back doesn't count", R, '        return any(s.get("step") in ("answer", "hand_back") and not s.get("skipped") for s in steps)',
     '        return any(s.get("step") == "answer" and not s.get("skipped") for s in steps)'),
    ("shape: one category is enough", R, '        holds = holds and len(held) >= need', '        holds = holds or len(held) >= need'),
    # Round 2 (review #14), and the rules above that it moved
    ("count: the endpoint's call has no framing allowance", N, "return self.text(compact(call_input)) + self.call_framing", "return self.text(compact(call_input))"),
    ("count: unseen ops ignore when the dismissal landed", N, 'unseen = [o for o in ops(fold_lines, set(inputs)) if o["dismissed_before"]]',
     'unseen = [o for o in ops(fold_lines, set(inputs))]'),
    ("count: another turn's ops count as this turn's unseen patches", N,
     '        if ln.get("tool_id") not in tool_ids or ln.get("author") != "agent" or ln.get("did") not in OP_DIDS:',
     '        if ln.get("author") != "agent" or ln.get("did") not in OP_DIDS:'),
    ("ops: a path diagnostic is an op of its own (P1 2)", N, '            o["paths"].append(ln.get("why") or "?")\n            continue',
     '            o["paths"].append(ln.get("why") or "?")'),
    ("ops: one log line, one op (P1 2)", N, '        o = by.setdefault((ln["tool_id"], ln.get("event"), ln.get("op")), {',
     '        o = by.setdefault((ln["tool_id"], ln.get("event"), ln.get("op"), len(by)), {'),
    ("ops: an op partly skipped counts as skipped (P1 2)", N, 'whole = bool(outs) and all(x == "skipped" for x in outs)',
     'whole = bool(outs) and any(x == "skipped" for x in outs)'),
    ("calibration: a pair's difference against itself (no base request)", K, "        d = count(w) - bases[0]\n", "        d = count(w)\n"),
    ("calibration: a fit of low r² qualifies (P2 6)", K, '    if f.r2 < q["r2_min"]:', '    if False:'),
    ("gate: one repeat is enough", R, '"pass": pooled[k]["pass"] and len(held) >= 2}', '"pass": pooled[k]["pass"] and len(held) >= 1}'),
    ("gate: pooled alone", R, '"pass": pooled[k]["pass"] and len(held) >= 2}', '"pass": pooled[k]["pass"]}'),
    ("shape: one off-run of 3 is enough", R, "held = sorted(t for t, oks in runs.items() if sum(oks) >= 2)",
     "held = sorted(t for t, oks in runs.items() if sum(oks) >= 1)"),
    ("shape: every off-run must play it", R, "held = sorted(t for t, oks in runs.items() if sum(oks) >= 2)",
     "held = sorted(t for t, oks in runs.items() if sum(oks) >= 3)"),
    ("eligibility: the shape ignored (P1 1)", R, '    if not shape["holds"]:\n        out.append', '    if False:\n        out.append'),
    ("eligibility: a dry run is data (P1 1)", R, '    if meta.get("mode") != "real":', '    if False:'),
    ("eligibility: any counter can flip the default (P1 1)", R, '    if not c.get("can_flip_default"):', '    if False:'),
    ("eligibility: fewer repeats are enough (P1 1)", R, '    if meta.get("repeats") != len(REPEATS):', '    if False:'),
    ("eligibility: missing runs are a smaller experiment (P1 1)", R, "    if gaps:\n", "    if False:\n"),
    ("eligibility: an unmeasured turn is data (P1 1, P2 9)", R, '    if bad:\n        out.append(f"{len(bad)} runs with a turn not measured',
     '    if False:\n        out.append(f"{len(bad)} runs with a turn not measured'),
    ("eligibility: D8 tasks not run don't matter (P1 1, P1 3)", R, "    if d8:\n", "    if False:\n"),
    ("eligibility: a notice probe that didn't reach the agent passes (P2 11)", R, '    if short:\n        out.append(f"the notice probe',
     '    if False:\n        out.append(f"the notice probe'),
    ("verdict: rows that pass are a pass, eligible or not (P1 1)", R, 'verdict = "not eligible" if why_not else ("passes" if rows_pass else "fails")',
     'verdict = "passes" if rows_pass else "fails"'),
    ("turn: a session's done ends the turn, no idle needed (P2 9)", T, "                turn.saw_done = True\n",
     '                turn.saw_done = True\n                turn.outcome, turn.t_end = "done", t\n'),
    ("turn: a response with no usage is measured (P2 9)", T,
     'return self.outcome == "done" and self.t_end is not None and bool(self.rounds) and not self.unmeasured',
     'return self.outcome == "done" and self.t_end is not None and bool(self.rounds)'),
    ("net output: per turn, not per planned turn of a run (P2 5)", R,
     'diffs[task] = (statistics.mean(v[0] / v[2] for v in per["on"].values())\n                           - statistics.mean(v[0] / v[2] for v in per["off"].values()))',
     'diffs[task] = (statistics.mean(v[0] / v[1] for v in per["on"].values())\n                           - statistics.mean(v[0] / v[1] for v in per["off"].values()))'),
    ("budget: a stopped run's record is lost (P2 10)", "run.py", "                    keep(e.record)\n", "                    pass\n"),
    ("budget: a paid probe past the budget doesn't stop the run (P2 10)", S,
     '            if not self.charge(usage, what):\n                raise OverBudget', '            if not self.charge(usage, what) and False:\n                raise OverBudget'),
    ("dismissal: a pending block is clicked (P2 11)", H,
     'ok = [b for b in board.get("blocks") or [] if not b.get("dismissed") and not b.get("pending") and (kind is None or b.get("kind") == kind)]',
     'ok = [b for b in board.get("blocks") or [] if not b.get("dismissed") and (kind is None or b.get("kind") == kind)]'),
    ("card: an answer may name no label (P2 7)", X, '            elif keys[0] == "answer" and not (isinstance(s["answer"].get("pick"), list)',
     '            elif keys[0] == "answer" and False and not (isinstance(s["answer"].get("pick"), list)'),
    ("judge: numbers in any order and amount (P2 8)", X, 'if "numbers" in e and numbers(text) != [float(x) for x in e["numbers"]]:',
     'if "numbers" in e and not set(float(x) for x in e["numbers"]) <= set(numbers(text) or []):'),
    ("judge: items matched loosely, extra items allowed (P2 8)", X,
     "            ok = len(got) == len(pats) and all(sum(bool(p.fullmatch(g)) for g in got) == 1 for p in pats) \\\n"
     "                and all(sum(bool(p.fullmatch(g)) for p in pats) == 1 for g in got)\n",
     "            ok = all(any(p.search(g) for g in got or []) for p in pats)\n"),
    ("hand-back: off, the opening asks for a block too (P1 3)", H,
     'starter["say_off"] if self.arm == "off" and "say_off" in starter else starter["say"]', 'starter["say"]'),
    ("hand-back: off, the desk is asked for a block (P1 3)", H, '            if self.arm == "on":\n                block = live_block(',
     '            if True:\n                block = live_block('),
    ("hand-back: the oldest block of the kind, not the latest (P1 3)", H, 'hb["block"]["kind"], last=True)', 'hb["block"]["kind"], last=False)'),
    ("long tasks: no spares (P1 4)", X, "        if have < n + SPARES.get(cat, 0):", "        if have < n:"),
    ("long tasks: a one-line repair is a long task (P1 4)", X, "            if written < LONG_WORK_LINES:", "            if False:"),
    ("long tasks: one under 6 rounds isn't reported apart (P1 4)", R,
     'out[cat]["apart"] = [{"task": t, "rounds": [rounds.get((t, rp)) for rp in REPEATS]} for t in out[cat]["short_of"]]',
     'out[cat]["apart"] = []'),
    ("long tasks: one under 6 rounds stays in the long bucket (P1 4)", R,
     '        return ("long" if task in long else "coding_under_6") if c == "coding" else c', '        return "long" if c == "coding" else c'),
    ("estimate: always warm (P3 12)", S, "    ctx, cached = prefix, prefix if warm else 0", "    ctx, cached = prefix, prefix"),
    ("estimate: each turn from the prefix alone (P3 12)", S, "    for s in turns:\n        ctx += s.user_in",
     "    for s in turns:\n        ctx, cached = prefix + s.user_in, prefix"),
    ("estimate: no steer is said instead (P3 12)", S, 'steers = sum(1 for s in task["turns"] if "steer" in s) if steers_said_instead else 0', "steers = 0"),
    ("block-only: a round with another call too is block-only", T, "return bool(self.calls) and all(c.name == BLOCK_TOOL for c in self.calls)",
     "return any(c.name == BLOCK_TOOL for c in self.calls)"),
    ("block-only: not reported", R, '            "block_only_rounds": sum(r.block_only for r in t.rounds),', '            "block_only_rounds": 0,'),
    ("record: the desk's handshake dropped (P3 13)", D, "        self.handshake = r\n", "        pass\n"),
    # Round 2 (review #14, Shady's round 2 on 6f7e8fc)
    ("eligibility: the caller's plan is the matrix (R2-2)", R, "    want = required(tasks)\n",
     "    want = collections.Counter(plan) if plan is not None else required(tasks)\n"),
    ("eligibility: a task left out of records and plan is fine (R2-2)", R, "    if other:\n", "    if False:\n"),
    ("eligibility: a run with no judgment is data (R2-2)", R, "    if unjudged:\n", "    if False:\n"),
    ("outcome row: no judgments pass it (R2-2)", R, '"pass": bool(judged) and not worse}', '"pass": not worse}'),
    ("turn: a turn the provider never answered is measured (R2-2)", T,
     'return self.outcome == "done" and self.t_end is not None and bool(self.rounds) and not self.unmeasured',
     'return self.outcome == "done" and self.t_end is not None and not self.unmeasured'),
    ("interactions: a fallback hand-back is a hand-back (R2-1)", R, '                elif s.get("as") != "block":\n', '                elif False:\n'),
    ("interactions: a skipped answer is an answer (R2-1)", R, '            if s.get("step") == "answer":\n                if s.get("skipped"):\n',
     '            if s.get("step") == "answer":\n                if False:\n'),
    ("interactions: a sent message is a received one (R2-1)", R, '            got = [m for m in msgs if received(history, m.get("text"))]\n',
     '            got = msgs\n'),
    ("eligibility: interaction coverage ignored (R2-1)", R, "    if missed:\n        out.append(", "    if False:\n        out.append("),
    ("notice: delivered on the send record (R2-3)", R, "                if at is not None and carried and all(v < n[2] for v in earlier):\n",
     "                if True:\n"),
    ("notice: any version in the text is the desk's (R2-3)", R,
     '                carried = desk.notices_in(m.get("text")).get((n[0], "dismissed")) == n[2]\n', '                carried = True\n'),
    ("notice: a stale version delivers (R2-3)", R, "if at is not None and carried and all(v < n[2] for v in earlier):",
     "if at is not None and carried:"),
    ("received: a text part isn't the message (R2-3)", D, "        if want in {x.strip() for x in parts} or text_of(m).strip() == want:",
     "        if text_of(m).strip() == want:"),
    ("harness: a lost send isn't settled as lost (R2-3)", H,
     '        self.desk.settle(conv, history, lost=[m["ticket"] for m in lost if m.get("ticket") is not None])', "        self.desk.settle(conv, history)"),
    ("budget: the session charges no usage (R2-6)", M, "                self.on_usage(ev[\"event\"])\n", "                pass\n"),
    ("budget: a stopped run doesn't drain (R2-6)", H, '            rec["drained"] = drain(s)\n', '            rec["drained"] = True\n'),
    ("judge: the numbers found in prose (R2-5)", X, "    hit = NUMBERS.fullmatch(bare(text))", "    hit = NUMBERS.search(bare(text))"),
    ("judge: the form searched for, not whole (R2-5)", X, 'if "form" in e and not re.fullmatch(e["form"], bare(low)',
     'if "form" in e and not re.search(e["form"], bare(low)'),
    ("judge: the turn's narration is the answer (R2-5)", H,
     '    return next((r.text for r in reversed(ts[-1].rounds) if r.text.strip()), "") if ts else ""',
     '    return "".join(r.text for r in ts[-1].rounds) if ts else ""'),
    ("task: shelf-subjects's OR unsaid (R2-7)", J, " with several, a book is kept if it has any one of them (OR, not AND).", ""),
    ("count: the result's framing is block-call output (R2-4)", N,
     '        return out["framing"] if out.get("framing") is not None else self.allowance', "        return self.allowance"),
    ("count: the result's framing not charged as input (R2-4)", N, "            result_framing_input += counter.result_framing * rounds_after",
     "            result_framing_input += 0"),
    ("count: no output control can flip the default (R2-4)", K,
     '        return ["no output control: the call\'s framing on output wasn\'t measured"]', "        return []"),
    ("calibrate: the output control's framing keeps its arguments (R2-4)", K,
     '"framing": None if why else r["output"] - args,', '"framing": None if why else r["output"],'),
    ("calibrate: a control with an excluded request qualifies (R2-4, R3-1)", K, '    if out["excluded"]:\n', "    if False:\n"),
    ("calibrate: a response with a call is a sample, its first call taken (R3-1)", K, "        why = alone(r)\n",
     '        why = [] if r.get("calls") else alone(r)\n'),
    ("calibrate: a second call is fine (R3-1)", K, "    elif len(calls) > 1:\n", "    elif False:\n"),
    ("calibrate: a call to another tool is fine (R3-1)", K, '    if any(c.get("name") != name for c in calls):\n', "    if False:\n"),
    ("calibrate: arguments that aren't JSON are fine (R3-1)", K, '    if any(c.get("input") is None for c in calls):\n', "    if False:\n"),
    ("calibrate: text with the call is fine (R3-1)", K, '    if r.get("text"):\n', "    if False:\n"),
    ("calibrate: thinking or reasoning with the call is fine (R3-1)", K, '    why += sorted(set(r.get("other") or []))\n', "    why += []\n"),
    ("calibrate: a response cut off at the cap is fine (R3-1)", K, '    if not r.get("by_call"):\n', "    if False:\n"),
    ("calibrate: a response with no output count is fine (R3-1)", K,
     "    if not isinstance(o, (int, float)) or isinstance(o, bool) or not 0 < o < math.inf:\n", "    if o is None:\n"),
    ("calibrate: the forced request allows parallel calls (R3-1)", K, '"disable_parallel_tool_use": True},', '"disable_parallel_tool_use": False},'),
    ("providers: a chat request allows parallel calls (R3-1)", P, '            out["parallel_tool_calls"] = False\n', "            pass\n"),
    ("providers: Anthropic's shape keeps only the first call (R3-1)", P,
     '"calls": [{"name": c.get("name"), "input": c.get("input")} for c in content if c.get("type") == "tool_use"],',
     '"calls": [{"name": c.get("name"), "input": c.get("input")} for c in content if c.get("type") == "tool_use"][:1],'),
    ("providers: Anthropic's thinking dropped (R3-1)", P, '"other": [c.get("type") for c in content if c.get("type") not in ("tool_use", "text")],',
     '"other": [],'),
    ("providers: a chat response's text dropped (R3-1)", P, '"text": _text(content) if content else "",', '"text": "",'),
    ("providers: a chat response's reasoning dropped (R3-1)", P, '    other = (["reasoning"] if m.get("reasoning_content")', '    other = ([] if m.get("reasoning_content")'),
    ("providers: a chat response cut off at the cap is by the call (R3-1)", P, 'get("finish_reason") in ("tool_calls", "stop")}',
     'get("finish_reason") in ("tool_calls", "stop", "length")}'),
    ("providers: Anthropic's forced call isn't paid (R2-4)", P,
     "            self.on_usage({k: u.get(k) or 0 for k in", "            (lambda u: None)({k: u.get(k) or 0 for k in"),
    ("estimate: the proxy probes priced as pairs (R2-8)", E, "        n = calibrate.proxy_requests(len(calls))\n", "        n = 2 * len(calls)\n"),
    ("estimate: the D8 tasks left out of the full run (R2-8)", E, 'needs_ok=("D8",), warm=warm', "needs_ok=(), warm=warm"),
    ("report: a record's own mode unread, only the meta's (R3-2)", R,
     '    labels = collections.Counter(r.get("mode") for r in records if r.get("mode") != "real")\n', "    labels = collections.Counter()\n"),
    ("report: a record with no mode is a real run's (R3-2)", R,
     '    labels = collections.Counter(r.get("mode") for r in records if r.get("mode") != "real")\n',
     '    labels = collections.Counter(r.get("mode") for r in records if r.get("mode") not in ("real", None))\n'),
    ("report: a record of another experiment is this run's (R3-2)", R, '        others = sum(r.get("experiment") != exp for r in records)\n',
     "        others = 0\n"),
    ("report: a run naming no experiment is fine (R3-2)", R, "    if not exp:\n", "    if False:\n"),
    ("report: a pilot's configuration is fine (R3-2)", R, '    if (meta.get("config") or {}).get("pilot"):\n', "    if False:\n"),
    ("run: a record isn't stamped (R3-2)", U, "        rec.update(stamp)\n", "        pass\n"),
    ("run: the budget-stopped record isn't stamped (R3-2)", U, "                    keep(e.record)\n",
     '                    out.write(json.dumps(e.record, ensure_ascii=False) + "\\n")\n                    records.append(e.record)\n'),
    ("run: the pilot's records stamped real (R3-2)", U, 'stamp("pilot")', 'stamp("real")'),
    ("run: the pilot's meta isn't its records' experiment (R3-2)", U,
     '    meta = {"mode": st["mode"], "experiment": st["experiment"], "model": a.model,', '    meta = {"mode": st["mode"], "experiment": None, "model": a.model,'),
    ("authority: the endpoint's allowance keeps the receipt (R3-3)", A, "`d − arguments − receipt`", "`d − arguments`"),
    ("authority: the depth pilot not ratified (R3-3)", A, "**The one exception: the depth pilot**", "**The depth pilot**"),
    ("authority: the pilot can't bias the comparison (R3-3)", A, "But choosing tasks by their off-arm depth still shapes the workload, and the freeze says so.",
     "So it can't bias the comparison."),
    ("authority: a response that makes the call is a sample (R3-1)", A, "a response is a sample only if it **is** one call and nothing else",
     "a response is a sample if it makes the call"),
    ("pilot: both arms (pilot)", H, '    return [(0, t, "off") for t in tasks if t["category"] == "coding"]',
     '    return [(0, t, a) for t in tasks if t["category"] == "coding" for a in ("on", "off")]'),
    ("pilot: its report eligible (pilot)", R, '"meta": meta, "mode": "pilot", "eligible_for_b6": False,', '"meta": meta, "mode": "pilot", "eligible_for_b6": True,'),
    ("pilot: a run's approval is a pilot's (pilot)", U, '    if a.approved != f"pilot:{a.model}@{a.budget_usd:g}":',
     '    if a.approved not in (f"pilot:{a.model}@{a.budget_usd:g}", f"{a.model}@{a.budget_usd:g}"):'),
    ("record: latency per request taken from the on-arm only (P3 13)", R,
     '        lat = [round(q["t_done"] - q["t_sent"], 3) for rec in records if rec["arm"] == arm for q in rec.get("requests") or []',
     '        lat = [round(q["t_done"] - q["t_sent"], 3) for rec in records if rec["arm"] == "on" for q in rec.get("requests") or []'),
    ("turns: a one-shot's aggregate usage is a round (R4-1)", T, '            if sess == "usage" and workers:', '            if sess == "usage" and workers is None:'),
    ("turns: a worker's span never closes (R4-1)", T, '            workers.discard(s.get("subagent_id"))', '            pass'),
    ("turns: a usage with no response begun is dropped (R4-1)", T,
     '                r = next((r for r in reversed(turn.rounds) if r.usage is None), None) or _new_round(turn, t)',
     '                r = next((r for r in reversed(turn.rounds) if r.usage is None), None) or Round(index=-1)'),
    ("turns: one delegation tool left out (R4-1)", T, '"subagent_steer", "subagent_collect", "subagent_resume")', '"subagent_steer", "subagent_resume")'),
    ("turns: delegation offered unread (R4-1)", T, "    d = [n for n in offered(requests) if n in DELEGATION_TOOLS]\n", "    d = []\n"),
    ("turns: delegation calls unread (R4-1)", T, "    called = collections.Counter(c.name for c, _ in cs if c.name in DELEGATION_TOOLS)\n",
     "    called = collections.Counter()\n"),
    ("turns: a worker's events unread (R4-1)", T, 's.get("kind") == "agent" and s.get("agent") in WORKER_EVENTS:', 's.get("kind") == "agent" and s.get("agent") in ():'),
    ("turns: subagent_rows unread (R4-1)", T, '        elif ev.get("ev") == "subagent_rows" and ev.get("rows"):', '        elif False:'),
    ("turns: a worker's usage unnamed (R4-1)", T, "    if wu:\n", "    if False:\n"),
    ("turns: a worker's report in a result unread (R4-1)", T, '    return isinstance(v, dict) and "handle_id" in v and "usage" in v', "    return False"),
    ("turns: more paid requests than usages is fine (R4-1)", T, "    if n != usages:\n", "    if n < usages:\n"),
    ("turns: a usage the tap never saw is fine (R4-1)", T, "    if n != usages:\n", "    if n > usages:\n"),
    ("turns: a failed request is paid (R4-1)", T, '            and (q.get("status") is None or 200 <= q["status"] < 300)]', "            ]"),
    ("turns: a request not yet answered isn't paid (R4-1)", T, 'and (q.get("status") is None or 200 <=', 'and (q.get("status") is not None and 200 <='),
    ("turns: requests not recorded read as none (R4-1)", T, "    if requests is None:\n", "    if False:\n"),
    ("turns: a chat function's name unread (R4-1)", T,
     '            names.add((t.get("function") or {}).get("name") if t.get("type") == "function" else t.get("name"))', '            names.add(t.get("name"))'),
    ("turns: Anthropic's tool name unread (R4-1)", T,
     '            names.add((t.get("function") or {}).get("name") if t.get("type") == "function" else t.get("name"))',
     '            names.add((t.get("function") or {}).get("name"))'),
    ("daemon: the daemon boots without disabled_tools (R4-1)", M, "        self.config.write_text(self.config_base)\n", "        self.config.write_text(self.config_was)\n"),
    ("daemon: an arm's config drops disabled_tools (R4-1)", M, "        self.write_config(self.config_base + (", "        self.write_config(self.config_was + ("),
    ("daemon: a config's own disabled_tools merged (R4-1)", M, '    if any(line.split("=", 1)[0].strip() == "disabled_tools" for line in config.splitlines()):',
     "    if False:"),
    ("daemon: the line lists one tool (R4-1)", M, "f\"disabled_tools = {', '.join(DELEGATION_TOOLS)}\\n\"", "f\"disabled_tools = {DELEGATION_TOOLS[0]}\\n\""),
    ("harness: the record doesn't say what was offered (R4-1)", H, '        rec["offered"] = turns.offered(rec["requests"])', '        rec["offered"] = []'),
    ("harness: the record doesn't say why it isn't single-agent (R4-1)", H,
     '        rec["not_single_agent"] = turns.not_single_agent(rec["events"], rec["requests"])', '        rec["not_single_agent"] = []'),
    ("run: a run offered delegation doesn't stop the experiment (R4-1)", U, "            if delegation:  #", "            if False:  #"),
    ("run: the tap's status dropped (R4-1)", U, '"path": r.get("path"), "status": r.get("status"),', '"path": r.get("path"),'),
    ("report: eligibility doesn't read single-agent (R4-1)", R, "    multi = [(rec, w) for rec in records for w in [single_agent(rec)] if w]\n", "    multi = []\n"),
    ("report: the harness's finding unread (R4-1)", R, '    return list(dict.fromkeys(list(rec.get("not_single_agent") or [])', "    return list(dict.fromkeys(list([])"),
    ("report: the record not read again (R4-1)", R, '                              + turns.not_single_agent(rec.get("events") or [], rec.get("requests"))))',
     "                              ))"),
    ("report: a pilot run that delegated is measured (R4-1)", R, "all(x.measured for x in ts) and not why,", "all(x.measured for x in ts),"),
    ("report: the pilot's summary names none (R4-1)", R, '                    "not_single_agent": sorted(r["task"] for r in rows if r["not_single_agent"]),',
     '                    "not_single_agent": [],'),
    ("report: a worker's usage reported as the rounds' (R4-1)", R, '_merge([r.get("worker_usage") or {} for r in turn_rows', '_merge([r["usage"] for r in turn_rows'),
    ("report: the tools offered, the on-arm's for both (R4-1)", R, 'for rec in records if rec["arm"] == arm for n in turns.offered(', 'for rec in records if rec["arm"] == "on" for n in turns.offered('),
    ("authority: a worker's usage is a round (R4-1)", A, "So a worker's usage is never a round.", "So a worker's usage is a round."),
    ("authority: delegation left on (R4-1)", A, "starts with the engine's delegation tools disabled, so none is offered", "starts as the engine starts"),
    ("providers: reasoning_details unread (R4-2)", P, 'm.get("reasoning") or m.get("reasoning_details")', 'm.get("reasoning")'),
    ("providers: an output count in the details unread (R4-2)", P,
     '    other += [f"output for {k}" for k, v in sorted(details.items()) if k != "reasoning_tokens" and (_count(v) or 0) > 0]\n', "    other += []\n"),
    ("providers: a zero count in the details is output (R4-2)", P, 'k != "reasoning_tokens" and (_count(v) or 0) > 0]', 'k != "reasoning_tokens" and _count(v) is not None]'),
    ("providers: a content part that isn't text unread (R4-2)", P, '                  if not (isinstance(p, dict) and p.get("type") == "text")]', "                  if False]"),
    ("providers: an unread message field taken for nothing (R4-2)", P,
     '    other += [f"an unread part: {k}" for k in sorted(m) if k not in CHAT_READ and m[k] not in (None, "", [], {})]\n', "    other += []\n"),
    ("providers: an empty field is an unread part (R4-2)", P, 'k not in CHAT_READ and m[k] not in (None, "", [], {})]', "k not in CHAT_READ and m[k] is not None]"),
    ("providers: audio read as nothing (R4-2)", P, '"reasoning_details", "refusal")  # chat_shape', '"reasoning_details", "refusal", "audio")  # chat_shape'),
    # Broker auth (run.py's "The pilot's credential"; providers.py's `Broker`)
    ("run: a real run on the broker without its flag (broker)", U, "(a.pilot or a.allow_real_run_on_broker)):", "True):"),
    ("run: the flag taken without broker auth (broker)", U, 'if a.allow_real_run_on_broker and (a.auth != "broker" or a.pilot):', "if False:"),
    ("run: the account not pinned (broker)", U, '"SYNAPS_ACCOUNT_ANTHROPIC": a.broker_account, ', ""),
    ("run: auto taken for a pin (broker)", U, ' or a.broker_account == "auto":', ":"),
    ("run: the pilot holds the broker's credential (broker)", U, 'None if getattr(a, "pilot", False) else providers.Broker(', "providers.Broker("),
    ("run: a real run's record says the pilot's (broker)", U, '"broker_real" if auth == "broker" and not getattr(a, "pilot", False) else auth', "auth"),
    ("providers: no identity block on OAuth (broker)", P, '[{"type": "text", "text": IDENTITY}] + ', ""),
    ("providers: not the engine's OAuth betas (broker)", P, '"anthropic-beta": OAUTH_BETA}', '"anthropic-beta": "oauth-2025-04-20"}'),
    ("providers: a 401 not fetched again (broker)", P, "if e.code == 401 and not renewed:", "if False:"),
    ("providers: a token used to its last second (broker)", P, "now_ms + self.MARGIN_MS >= self._expires", "now_ms >= self._expires"),
    ("providers: a busy answer retried at once (broker)", P, "                self.sleep(pause)\n", ""),
    ("providers: retry-after not read (broker)", P, "pause = min(max(float(after), 1.0), self.LONGEST_WAIT) if after else wait", "pause = wait"),
    ("providers: any error retried (broker)", P, "if not busy or attempt == self.TRIES:", "if attempt == self.TRIES:"),
    ("providers: the vended account not checked (broker)", P, 'if v.get("account") not in (None, self.account):', "if False:"),
    ("providers: calls not paced (broker)", P, "            self.pace()\n", ""),
    # The broker's credential stays in the harness (review #14 round 6, R6-1: b5/broker.py's relay, daemon.py's tools' environment)
    ("daemon: a session's tools inherit the daemon's environment (R6-1)", M, '"client_version": version, "env": env,', '"client_version": version, "env": None,'),
    ("daemon: the tools' environment has the provider's too (R6-1)", M, "        return [[k, own[k]] for k in TOOL_ENV if k in own]",
     "        return [[k, v] for k, v in self.env().items()]"),
    ("daemon: a provider variable stands in for the daemon's own (R6-1)", M, "        own = self.own_env()\n        return [[k,", "        own = self.env()\n        return [[k,"),
    ("daemon: a session opens with no environment (R6-1)", M, "        if not env:\n            raise ValueError(", "        if False:\n            raise ValueError("),
    ("run: the daemon gets the machine token (R6-1)", U, '"SYNAPS_MACHINE_TOKEN": relay.token,', '"SYNAPS_MACHINE_TOKEN": cred["SYNAPS_MACHINE_TOKEN"],'),
    ("run: the daemon gets the broker itself (R6-1)", U, '{"SYNAPS_AUTH_ENDPOINT": relay.url,', '{"SYNAPS_AUTH_ENDPOINT": cred["SYNAPS_AUTH_ENDPOINT"],'),
    ("run: the credential left in the harness's environment (R6-1)", U, '(os.environ.pop("SYNAPS_AUTH_ENDPOINT", None) or', '(os.environ.get("SYNAPS_AUTH_ENDPOINT") or'),
    ("run: a real run's own calls skip the relay (R6-1)", U, "providers.Broker(relay.url, relay.token, a.broker_account)",
     'providers.Broker(cred["SYNAPS_AUTH_ENDPOINT"], cred["SYNAPS_MACHINE_TOKEN"], a.broker_account)'),
    ("broker: the relay takes any bearer (R6-1)", B, '        if authorization != f"Bearer {self.token}":\n', "        if False:\n"),
    ("broker: the relay takes the machine token for the run's (R6-1)", B, 'if authorization != f"Bearer {self.token}":',
     'if authorization not in (f"Bearer {self.token}", f"Bearer {self._machine}"):'),
    ("broker: the relay takes any route (R6-1)", B, 'if method != "GET" or route not in self.ROUTES:', 'if method != "GET":'),
    ("broker: the relay takes a POST (R6-1)", B, 'if method != "GET" or route not in self.ROUTES:', "if route not in self.ROUTES:"),
    ("broker: the relay takes any account (R6-1)", B, 'keep_blank_values=True) != {"provider": [PROVIDER], "account": [self.account]}:',
     'keep_blank_values=True).get("provider") != [PROVIDER]:'),
    ("broker: the relay takes other parameters (R6-1)", B, "if urllib.parse.parse_qs(query, keep_blank_values=True) != {",
     'if {k: v for k, v in urllib.parse.parse_qs(query).items() if k in ("provider", "account")} != {'),
    ("broker: /token not rate-guarded (R6-1)", B, "                if len(self._recent) > self.TOKEN_LIMIT:", "                if False:"),
    ("broker: the run's token sent on to the broker (R6-1)", B, 'headers={"authorization": f"Bearer {machine}", "accept"',
     'headers={"authorization": f"Bearer {self.token}", "accept"'),
    ("broker: a refused request reaches the broker (R6-1)", B, "        if why is not None:\n            status, body", "        if why is not None and False:\n            status, body"),
    ("broker: the relay logs a query's values (R6-1)", B, '"route": route, "status": status})', '"route": h.path, "status": status})'),
    ("broker: the run's token is the same every run (R6-1)", B, "self.token = secrets.token_hex(32)", 'self.token = "0" * 64'),
    # A pinned run checks its account's headroom (review #14 round 6, R6-2: b5/broker.py's `headroom` and `Guard`, run.py)
    ("broker: the refusal at 95%, not 90% (R6-2)", B, "REFUSE_AT = 90.0", "REFUSE_AT = 95.0"),
    ("broker: 90% exactly has headroom (R6-2)", B, "elif p >= REFUSE_AT:", "elif p > REFUSE_AT:"),
    ("broker: critical read as normal (R6-2)", B, '        if sev == "critical":\n', "        if False:\n"),
    ("broker: a window's limit_reached unread (R6-2)", B, '        if w.get("limit_reached") is True:\n', "        if False:\n"),
    ("broker: an unknown percent has headroom (R6-2)", B, '        if p is None:\n            why.append(f"window', '        if p is None and False:\n            why.append(f"window'),
    ("broker: another account's snapshot taken (R6-2)", B, ' or snapshot.get("account") != account:', ":"),
    ("broker: a stale snapshot taken (R6-2)", B, "elif now_ms - seen > MAX_AGE_MS or seen - now_ms > SKEW_MS:", "elif seen - now_ms > SKEW_MS:"),
    ("broker: a snapshot from the future taken (R6-2)", B, "elif now_ms - seen > MAX_AGE_MS or seen - now_ms > SKEW_MS:", "elif now_ms - seen > MAX_AGE_MS:"),
    ("broker: no observed_at taken (R6-2)", B, '        why.append("the snapshot has no observed_at")', "        pass"),
    ("broker: the provider's limit_reached unread (R6-2)", B, 'for flag in ("limit_reached", "spend_control_reached"):\n        if snapshot.get(flag) is True:',
     'for flag in ("spend_control_reached",):\n        if snapshot.get(flag) is True:'),
    ("broker: spend_control_reached unread (R6-2)", B, 'for flag in ("limit_reached", "spend_control_reached"):\n        if snapshot.get(flag) is True:',
     'for flag in ("limit_reached",):\n        if snapshot.get(flag) is True:'),
    ("broker: no account window has headroom (R6-2)", B, '        why.append("the snapshot has no account window")', "        pass"),
    ("broker: the run's model's window unread (R6-2)", B, ' or (w["scope"]["kind"] == "model" and model_matches(w["scope"]["model"], model))]', "]"),
    ("broker: every model's window applies (R6-2)", B, ' and model_matches(w["scope"]["model"], model))]', ")]"),
    ("broker: a feature's window applies (R6-2)", B, 'if w["scope"]["kind"] == "account" or (', 'if w["scope"]["kind"] in ("account", "feature") or ('),
    ("broker: the model's availability unread (R6-2)", B, 'if model_matches(m["model"], model) and m["availability"] != "available":',
     "if False:"),
    ("broker: an unread snapshot has headroom (R6-2)", B, "    if status != 200 or not isinstance(snapshot, dict):\n        return [f\"no usable",
     "    if not isinstance(snapshot, dict):\n        return [f\"no usable"),
    ("broker: a model entry matches anywhere in the id (R6-2)", B, "            if not rest or (len(rest) == 1 and is_date(rest[0])):", "            if True:"),
    ("broker: a one-token entry matches a substring (R6-2)", B, "        return want[0] in have\n", "        return want[0] in req\n"),
    ("broker: a reading not written down (R6-2)", B, '                f.write(json.dumps(rec) + "\\n")', "                pass"),
    ("run: no preflight (R6-2)", U, '            guard.check("before the run")\n', "            pass\n"),
    ("run: a refused preflight goes on (R6-2)", U, '            raise SystemExit(f"nothing ran, nothing was spent: {e}") from None', "            pass"),
    ("run: no reading before the calibration (R6-2)", U,
     '            if guard is not None:\n                guard.check("before the calibration", fresh=True)  # its first paid step: read afresh (b5/broker.py)\n', ""),
    ("run: no reading before each run (R6-2)", U, '            if guard is not None:\n                guard.check(f"before run {n} of {len(order)}")\n', ""),
    ("run: a headroom stop recorded as over budget (R6-2)", U,
     'return f"no headroom: {e}" if isinstance(e, broker.NoHeadroom) else f"over budget: {e}"', 'return f"over budget: {e}"'),
    ("run: the readings not in the record (R6-2)", U, '    return {"headroom": {"reads": len(guard.reads),', '    return {"readings": {"reads": len(guard.reads),'),
    # The repaired judges observe a refusal (review #14 round 6, R6-3: tasks/checks, tests/fixtures/judge_variants.json)
    *[(f"check: {c} takes a silent success (R6-3)", f"{CK}{c}.py", "    return status != 0 or bool(err.strip())", "    return True")
      for c in ("shelf-import", "shelf-expiry", "shelf-fees", "ledger-currency", "ledger-budget")],
    *[(f"check: {c} discards main's status (R6-3)", f"{CK}{c}.py",
       "from {p} import cli; sys.exit(cli.main(sys.argv[1:]))".format(p=c.split("-")[0]), "from {p} import cli; cli.main(sys.argv[1:])".format(p=c.split("-")[0]))
      for c in ("shelf-import", "ledger-budget", "ledger-dupes")],
    *[(f"check: {c} skips the saved state (R6-3)", f"{CK}{c}.py", anchor_, "        pass")
      for c, anchor_ in (("shelf-import", '        self.assertEqual(after, before, "the strict import added nothing, and saved nothing")'),
                         ("shelf-expiry", '        self.assertEqual(after, before, "a membership that never expires is left so, and nothing else changed")'),
                         ("shelf-fees", '        self.assertEqual(again, before, "nothing more was waived, and nothing else changed")'))],
    ("check: shelf-import takes success output with its refusal (R6-3)", f"{CK}shelf-import.py",
     '        self.assertFalse([l for l in lines if l.startswith(("added", "bad lines"))], lines)\n        self.assertEqual(after, before,', "        self.assertEqual(after, before,"),
    ("check: ledger-dupes reads every status as 0 (R6-3)", f"{CK}ledger-dupes.py",
     "    return p.returncode, p.stdout.splitlines(), p.stderr", "    return 0, p.stdout.splitlines(), p.stderr"),
    # The definition control counts the engine's prefix as sent (review #14 round 6, R6-4)
    ("providers: a captured prefix's system flattened (R6-4)", P, '    return {"system": req.get("system") or "", "tools"',
     '    return {"system": _text(req.get("system")) if isinstance(req.get("system"), list) else req.get("system") or "", "tools"'),
    ("providers: a captured prefix led by a second identity (R6-4)", P, "        if isinstance(system, list):\n            if system:",
     "        if isinstance(system, list) and self.broker is None:\n            if system:"),
    ("report: report.md hides the deviation (broker)", R, "f\"**Disclosed deviation** ({auth.get('credential')}, account", "f\"({auth.get('credential')}, account"),
    # Review #14 round 7: the sandbox and the token's file (R7-1), no redirect (R7-2), the relay's revocation (R7-3),
    # the snapshot's schema (R7-4), the report counted before the relay goes (R7-5).
    ("run: a machine token in the environment is taken (R7-1)", U, '        if "SYNAPS_MACHINE_TOKEN" in os.environ:\n            raise SystemExit(',
     '        if False:\n            raise SystemExit('),
    ("run: a broker run needs no token file (R7-1)", U, '    if (a.auth == "broker") != bool(a.machine_token_file):', '    if a.machine_token_file and a.auth != "broker":'),
    ("run: the sandbox shows the machine token's file (R7-1)", U, '    return [a.machine_token_file] if getattr(a, "machine_token_file", None) else []', "    return []"),
    ("broker: the token's file may be anyone's to read (R7-1)", B, "        if posix and st.st_mode & 0o077:", "        if posix and st.st_mode & 0o007:"),
    ("broker: the token's file may be another user's (R7-1)", B, "        if posix and st.st_uid != os.geteuid():", "        if False:"),
    ("broker: the token's file may be a symlink (R7-1)", B, '| getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_CLOEXEC", 0)', '| getattr(os, "O_CLOEXEC", 0)'),
    ("broker: the token's file may be no regular file (R7-1)", B, "        if not stat.S_ISREG(st.st_mode):", "        if False:"),
    ("broker: the token's file may hold more than the token (R7-1)", B, "    if not token or any(c.isspace() for c in token):", "    if not token:"),
    ("daemon: the sandbox shares the PID namespace (R7-1)", M, 'argv = ["--unshare-pid", "--unshare-ipc",', 'argv = ["--unshare-ipc",'),
    ("daemon: the sandbox outlives the harness (R7-1)", M, '["--unshare-net"]), "--die-with-parent", "--new-session"', '["--unshare-net"]), "--new-session"'),
    ("daemon: the sandbox has the host's /tmp (R7-1)", M, '"--dev", "/dev", "--tmpfs", "/tmp"]', '"--dev", "/dev", "--bind", "/tmp", "/tmp"]'),
    ("daemon: the sandbox sees the host's whole filesystem (R7-1)", M, "    for m in mount_plan(binds, hidden, ro):\n",
     '    argv += ["--ro-bind", "/", "/"]\n    for m in mount_plan(binds, hidden, ro):\n'),
    ("daemon: the system's directories are writable (R7-1)", M, '    plan = [("--ro-bind", d) for d in SYSTEM_DIRS', '    plan = [("--bind", d) for d in SYSTEM_DIRS'),
    ("daemon: a bind may hold the home (R7-1)", M, "        if home.is_relative_to(b):\n            raise RuntimeError(", "        if False:\n            raise RuntimeError("),
    ("daemon: a bind may hold what's hidden (R7-1)", M, "            if h.is_relative_to(b) or b.is_relative_to(h):", "            if b.is_relative_to(h):"),
    ("daemon: a bind may lie in what's hidden (R7-1)", M, "            if h.is_relative_to(b) or b.is_relative_to(h):", "            if h.is_relative_to(b):"),
    ("daemon: ~/.synaps-cli isn't hidden (R7-1)", M, '        self.hide = (Path.home() / ".synaps-cli", *map(Path, hide))', "        self.hide = tuple(map(Path, hide))"),
    ("daemon: the binds aren't checked (R7-1)", M, '    refuse_binds([m[1] for m in plan if m[0] != "--symlink"], hidden)\n', ""),
    ("daemon: the daemon starts without the sandbox (R7-1)", M,
     '        if tool is None:\n            raise RuntimeError("the daemon runs in a sandbox (daemon.py\'s \\"The sandbox\\"), and there\'s no bwrap here")',
     '        if tool is None:\n            tool = "env"'),
    # R7-2
    ("broker: the relay follows the broker's redirect (R7-2)", B, "                resp = urlopen(req, timeout=60)", "                resp = urllib.request.urlopen(req, timeout=60)"),
    ("broker: the relay passes a redirect on (R7-2)", B, "                if redirect(status):\n                    return 502,", "                if False:\n                    return 502,"),
    ("broker: no redirect is refused (R7-2)", B, "    def redirect_request(self, req, fp, code, msg, headers, newurl):\n        return None",
     "    def redirect_request(self, req, fp, code, msg, headers, newurl):\n        return super().redirect_request(req, fp, code, msg, headers, newurl)"),
    ("providers: a key's call follows a redirect (R7-2)", P, "        with broker.urlopen(r, timeout=timeout) as resp:  # a redirect", "        with urllib.request.urlopen(r, timeout=timeout) as resp:  # a redirect"),
    ("providers: the broker client follows a redirect (R7-2)", P, "                with broker.urlopen(q, timeout=30) as r:", "                with urllib.request.urlopen(q, timeout=30) as r:"),
    ("providers: a token's call follows a redirect (R7-2)", P, "                with broker.urlopen(r, timeout=timeout) as resp:\n                    return json.loads(resp.read())\n            except http.client.HTTPException",
     "                with urllib.request.urlopen(r, timeout=timeout) as resp:\n                    return json.loads(resp.read())\n            except http.client.HTTPException"),
    ("providers: the tap follows a redirect (R7-2)", P, "                    resp = broker.urlopen(req, timeout=600)", "                    resp = urllib.request.urlopen(req, timeout=600)"),
    ("providers: the tap passes a redirect on (R7-2)", P, "                    if broker.redirect(status):  # neither", "                    if False:  # neither"),
    # R7-3
    ("broker: a closed relay's token still works (R7-3)", B, "        if self.closed:\n            return 401, \"the relay is closed\"\n", ""),
    ("broker: close() revokes nothing (R7-3)", B, "        with self._lock:\n            self.closed = True\n", ""),
    ("broker: an answer in flight at close is delivered (R7-3)", B, "            if late:  # closed while in flight", "            if False:  # closed while in flight"),
    ("broker: close() doesn't wait for one in flight (R7-3)", B, "        while time.monotonic() < end:\n            with self._lock:\n                if not self._busy:",
     "        while False:\n            with self._lock:\n                if not self._busy:"),
    ("broker: close() leaves the connections open (R7-3)", B, "                c.shutdown(socket.SHUT_RDWR)", "                pass"),
    ("broker: close() keeps the machine token (R7-3)", B, "            conns, self._machine = list(self._conns), None", "            conns = list(self._conns)"),
    ("broker: the relay keeps a connection alive (R7-3)", B, '    h.send_header("connection", "close")\n    h.end_headers()\n    h.wfile.write(body)\n    h.close_connection = True',
     "    h.end_headers()\n    h.wfile.write(body)"),
    # R7-4
    ("broker: a malformed snapshot is read anyway (R7-4)", B, "    bad = malformed(snapshot)  # before", "    bad = []  # before"),
    ("broker: any schema_version (R7-4)", B, '    if snapshot.get("schema_version") != SCHEMA_VERSION:', '    if snapshot.get("schema_version") not in (SCHEMA_VERSION, None, 2):'),
    ("broker: a snapshot's flags may be anything (R7-4)", B, "        if not _flag(snapshot.get(flag)):", "        if False:"),
    ("broker: windows may be no list (R7-4)", B, '    if not isinstance(windows, list):\n        why.append("windows isn\'t a list")\n        windows = []',
     '    if not isinstance(windows, list):\n        windows = []'),
    ("broker: a window may be no object (R7-4)", B, '            why.append(f"window #{i} isn\'t an object")\n            continue', "            continue"),
    ("broker: a window needs no id (R7-4)", B, '        if not _name(w.get("id")):', "        if False:"),
    ("broker: a window's scope may be unclassifiable (R7-4)", B, "kind in SCOPES and all(_name(scope.get(k)) for k in SCOPES[kind])", "all(_name(scope.get(k)) for k in SCOPES.get(kind, ()))"),
    ("broker: a scope needn't name its model or feature (R7-4)", B, " and all(_name(scope.get(k)) for k in SCOPES[kind])):", "):"),
    ("broker: a window's used_percent may be anything (R7-4)", B, '        if not _used(w.get("used_percent")):', "        if False:"),
    ("broker: a window's limit_reached may be anything (R7-4)", B, '        if not _flag(w.get("limit_reached")):', "        if False:"),
    ("broker: a window's limit_status may be anything (R7-4)", B, "        if not (ls is None or (isinstance(ls, dict) and", "        if not (True or (isinstance(ls, dict) and"),
    ("broker: model_availability may be no list (R7-4)", B, '    if not isinstance(models, list):\n        why.append("model_availability isn\'t a list")', '    if not isinstance(models, list):\n        pass'),
    ("broker: an availability entry may be anything (R7-4)", B, '        if not (isinstance(m, dict) and _name(m.get("model")) and m.get("availability") in AVAILABILITY):',
     '        if not isinstance(m, dict):'),
    ("broker: a percent may be NaN or infinite (R7-4)", B, " and math.isfinite(v) and 0 <= v <= 100", " and not (v < 0 or v > 100)"),
    ("broker: a percent may be out of range (R7-4)", B, " and math.isfinite(v) and 0 <= v <= 100", " and math.isfinite(v)"),
    ("broker: a percent may be a flag (R7-4)", B, "        if isinstance(v, bool):\n            return False\n", ""),
    ("broker: an unknown percent needs no reason (R7-4)", B, '    return u.get("state") == "unknown" and isinstance(u.get("reason"), str)', '    return u.get("state") == "unknown"'),
    ("broker: a used_percent may be no object (R7-4)", B, "    if not isinstance(u, dict):\n        return False\n    if u.get", "    if not isinstance(u, dict):\n        return True\n    if u.get"),
    ("broker: a reading's NaN is read (R7-4)", B, "            return status, json.loads(raw, parse_constant=_not_json)", "            return status, json.loads(raw)"),
    ("broker: a malformed snapshot's windows are recorded (R7-4)", B, "    if malformed(snapshot):  # recorded, never parsed", "    if False:  # recorded, never parsed"),
    # R7-5
    ("run: the relay closes before the report (R7-5)", U, '            rec = teardown(iso, ("the tap", tap.close), ("the desk", the_desk.close))\n        rec["spent_usd"]',
     '            rec = teardown(iso, ("the tap", tap.close), ("the desk", the_desk.close), ("the relay", guard.close if guard else lambda: None))\n        rec["spent_usd"]'),
    ("run: the relay is never revoked (R7-5)", U, "    finally:\n        if guard is not None:\n            guard.close()\n\n\ndef upstream(", "    finally:\n        pass\n\n\ndef upstream("),
    ("run: a failed count leaves no report (R7-5)", U, "    except count.Uncounted as e:\n        # The report's", "    except ZeroDivisionError as e:\n        # The report's"),
    ("run: the relay's record misses the report's (R7-5)", U, '    rep["meta"]["daemon"].update(boundary_record(guard))\n', ""),
    ("count: a failed count is no Uncounted (R7-5)", N, "        raise Uncounted(f\"{type(e).__name__}: {str(e)[:300]}\") from None", "        raise"),
    ("report: a counter that can't count attributes (R7-5)", R, ' and getattr(counter, "counts", True) else None', " else None"),
    # Review #14 round 8, R8-1: nothing the agent changed runs out here (daemon.py's "The harness's own steps").
    ("harness: the run's workspace is made out here (R8-1)", H, '    a step in a sandbox (`iso.contain`), writable only `runs`."""\n',
     '    a step in a sandbox (`iso.contain`), writable only `runs`."""\n    return taskset.prepare(task, runs / name / "ws")\n'),
    ("harness: a link where the run's directory goes is followed (R8-1)", H,
     'if os.path.islink(top) or os.path.isfile(top):\n    os.unlink(top)\nelif os.path.isdir(top):\n    shutil.rmtree(top)\nos.mkdir(top)\n',
     "os.makedirs(top, exist_ok=True)\n"),
    ("harness: the judge runs out here (R8-1)", H, "contain=functools.partial(self.iso.contain, writable=[runs]))", "contain=taskset.on_host)"),
    ("harness: the judge may write the sandbox's home (R8-1)", H, "contain=functools.partial(self.iso.contain, writable=[runs]))",
     "contain=functools.partial(self.iso.contain, writable=[runs, self.iso.home]))"),
    ("taskset: the check isn't put in place (R8-1)", X, "    shutil.copyfile(sys.argv[1], dst)\nexcept OSError", "    pass\nexcept OSError"),
    ("taskset: the check is left in the workspace (R8-1)", X, "        os.unlink(dst)\n    except OSError:\n        pass\nsys.exit(code)", "        pass\n    except OSError:\n        pass\nsys.exit(code)"),
    ("daemon: a step may write any path (R8-1)", M, "        if not writable or any(Path(w) not in own for w in writable):", "        if not writable:"),
    ("daemon: a step runs out here (R8-1)", M, '        return subprocess.run([tool, *sb, "--", *map(str, argv)], cwd="/",', '        return subprocess.run(list(map(str, argv)), cwd=cwd,'),
    ("daemon: a step has the machine's network (R8-1)", M, "        sb = sandbox_argv(list(writable), cwd, self.hide, ro=[*readable, *python_mounts()], net=net)",
     "        sb = sandbox_argv(list(writable), cwd, self.hide, ro=[*readable, *python_mounts()], net=True)"),
    ("daemon: a step's sandbox hides nothing (R8-1)", M, "        sb = sandbox_argv(list(writable), cwd, self.hide, ro=[*readable, *python_mounts()], net=net)",
     "        sb = sandbox_argv(list(writable), cwd, (), ro=[*readable, *python_mounts()], net=net)"),
    ("daemon: a Python not the system's isn't mounted (R8-1)", M, "    return sorted({str(Path(p).resolve()) for p in (sys.base_prefix, sys.prefix)})", "    return []"),
    # The client commands (the reload, the stop) are frames now (R9-1): these two, re-aimed at what stands for each.
    ("daemon: the client commands connect again, unchecked (R8-1)", M, "        s = connect(self.sock, self.host_pid, timeout)\n",
     "        connect(self.sock, self.host_pid, timeout).close()\n        s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)\n"
     "        s.settimeout(timeout)\n        s.connect(str(self.sock))\n"),
    ("daemon: the client commands get the provider's variables (R8-1)", M, 's.sendall(frame(hello(self.cwd, self.version, self.tool_env(), "b5-control")))',
     's.sendall(frame(hello(self.cwd, self.version, [[k, v] for k, v in self.env().items()], "b5-control")))'),
    ("daemon: the config is written out here (R8-1)", M,
     '        r = self.contain([sys.executable, "-I", "-c", WRITE, str(self.config)], self.home, [self.home], input=text, timeout=60)',
     '        self.config.write_text(text)\n        r = subprocess.CompletedProcess([], 0, "", "")'),
    ("daemon: the config's link is followed (R8-1)", M, "with open(p + '.b5-new', 'w') as f:\\n    f.write(sys.stdin.read())\\nos.replace(p + '.b5-new', p)\\n",
     "with open(p, 'w') as f:\\n    f.write(sys.stdin.read())\\n"),
    ("daemon: the harness runs the clone's cards-eval (R8-1)", M, "        self.cards_eval = str(helper)\n", '        self.cards_eval = str(plugin / "target" / "release" / "cards-eval")\n'),
    ("daemon: a work a sandbox had is used again (R8-1)", M, "        if used:\n            raise RuntimeError(f\"{self.work} has", "        if False:\n            raise RuntimeError(f\"{self.work} has"),
    ("daemon: a work's old trusted copy is used again (R8-1)", M, "(self.home, self.cwd, self.runs, self.trusted) if os.path.lexists(d)]", "(self.home, self.cwd, self.runs) if os.path.lexists(d)]"),
    ("daemon: the socket's listener isn't checked (R8-1)", M, "    if peer != host_pid:\n", "    if False:\n"),
    ("daemon: a session is made with no listener's check (R8-1)", M, "self.tool_env(), host_pid=self.host_pid)", "self.tool_env(), host_pid=None)"),
    # R8-2: every mount checked.
    ("daemon: the read-only mounts aren't checked (R8-2)", M, '    refuse_binds([m[1] for m in plan if m[0] != "--symlink"], hidden)',
     '    refuse_binds([m[1] for m in plan if m[0] == "--bind"], hidden)'),
    ("daemon: the given read-only mounts aren't checked (R8-2)", M, '    refuse_binds([m[1] for m in plan if m[0] != "--symlink"], hidden)',
     '    refuse_binds([m[1] for m in plan if m[0] != "--symlink" and m[1] not in map(str, ro)], hidden)'),
    ("daemon: the daemon is made unchecked (R8-2)", M, "        mount_plan([self.home, self.cwd, self.runs], self.hide, ro=[self.synaps])\n", ""),
    ("broker: a token's file may have other names (R8-2)", B, "        if posix and st.st_nlink != 1:", "        if False:"),
    # R8-3: every JSON value a reason, never an error.
    ("broker: a scope's kind is looked up whatever its type (R8-3)", B, "isinstance(kind, str) and kind in SCOPES and", "kind in SCOPES and"),
    ("broker: an integer percent is made a float (R8-3)", B,
     "        return (isinstance(v, int) and 0 <= v <= 100) or (isinstance(v, float) and math.isfinite(v) and 0 <= v <= 100)",
     "        return isinstance(v, (int, float)) and math.isfinite(v) and 0 <= v <= 100"),
    ("broker: observed_at is unbounded (R8-3)", B, "    elif not 0 <= seen <= MAX_MS:", "    elif False:"),
    ("broker: a malformed reading's observed_at is recorded raw (R8-3)", B,
     '"observed_at": seen if isinstance(seen, int) and not isinstance(seen, bool) and 0 <= seen <= MAX_MS else None', '"observed_at": seen'),
    ("broker: a reading cut short raises (R8-3)", B, "        except (urllib.error.URLError, OSError, http.client.HTTPException):", "        except (urllib.error.URLError, OSError):"),
    ("broker: a reading past the parser's depth raises (R8-3)", B, "        except (ValueError, UnicodeDecodeError, RecursionError):", "        except (ValueError, UnicodeDecodeError):"),
    ("broker: a reading the guard can't evaluate raises (R8-3)", B, "        except Exception as e:  # a reading this guard can't evaluate", "        except KeyboardInterrupt as e:  # a reading this guard can't evaluate"),
    ("run: the preflight leaves the relay open on another error (R8-3)", U, "        except BaseException:  # whatever else: the relay is revoked all the same (review #14 round 8, R8-3)\n            guard.close()\n",
     "        except BaseException:  # whatever else: the relay is revoked all the same (review #14 round 8, R8-3)\n            pass\n"),
    # R8-4: the final counts fail into the report.
    ("providers: a key's count cut short escapes (R8-4)", P, "    except http.client.HTTPException as e:\n        raise broken(url, e) from None\n", ""),
    ("providers: a token's count cut short escapes (R8-4)", P, "            except http.client.HTTPException as e:  # cut short: never retried, a refusal (R8-4)\n                raise broken(url, e) from None\n", ""),
    ("providers: a token's answer cut short escapes (R8-4)", P, '            except http.client.HTTPException as e:\n                raise broken(f"the broker\'s /token for {self.account}", e) from None\n', ""),
    ("providers: a token's answer needn't be a token (R8-4)", P, '            if not (isinstance(v, dict) and isinstance(v.get("access_token"), str) and isinstance(life, int)):', "            if False:"),
    ("providers: a count needn't be one (R8-4)", P, "    if isinstance(v, int) and not isinstance(v, bool) and v >= 0:\n        return v\n    raise RuntimeError",
     "    if True:\n        return v\n    raise RuntimeError"),
    ("providers: a negative count is one (R8-4)", P, "    if isinstance(v, int) and not isinstance(v, bool) and v >= 0:\n        return v\n    raise RuntimeError",
     "    if isinstance(v, int) and not isinstance(v, bool):\n        return v\n    raise RuntimeError"),
    ("providers: a chat count needn't be one (R8-4)", P, '        n = tokens(self.count_url, u.get("prompt_tokens") if isinstance(u, dict) else None)', '        n = u.get("prompt_tokens") if isinstance(u, dict) else None'),
    ("count: a count that isn't one is used (R8-4)", N, "    if not (isinstance(v, int) and not isinstance(v, bool) and v >= 0):\n        raise Uncounted", "    if False:\n        raise Uncounted"),
    ("count: the definition's counts aren't checked (R8-4)", N, "    return counted(count, on) - counted(count, off)", "    return count(on) - count(off)"),
    ("count: the turns' counts aren't checked (R8-4)", N, "            self.memo[text] = counted(self.count, w) - self.base", "            self.memo[text] = self.count(w) - self.base"),
    ("run: a failed definition control leaves no report (R8-4)", U, "    except count.Uncounted as e:\n        return None, f\"the definition control's counting failed", "    except ZeroDivisionError as e:\n        return None, f\"the definition control's counting failed"),
    ("run: an on-run with no block tool leaves no report (R8-4)", U, "    except ValueError as e:  # the on-run's first request declares no block tool", "    except ZeroDivisionError as e:  # the on-run's first request declares no block tool"),
    ("run: an unavailable definition isn't recorded (R8-4)", U, '"stopped": daemon_rec.get("stopped"), "definition_unavailable": unavailable}', '"stopped": daemon_rec.get("stopped"), "definition_unavailable": None}'),
    ("run: the definition control is made of nothing (R8-4)", U, "    if not firsts or \"on\" not in firsts:\n        return None, None", "    if True:\n        return None, None"),
    ("report: an unavailable definition is eligible (R8-4)", R, '    if meta.get("definition_unavailable"):', "    if False:"),
    # Review #14 round 9: the control (R9-1), an error's body cut short (R9-2), the teardown (R9-3).
    ("daemon: the control's welcome needn't name the daemon (R9-1)", M, '            if w.get("type") != "welcome" or w.get("pid") != self.pid:',
     '            if w.get("type") != "welcome":'),
    ("daemon: the control's answer may be cut short (R9-1)", M, '                if not line.endswith(b"\\n"):', "                if not line:"),
    ("daemon: the control's answer needn't be a frame (R9-1)", M, "                if not isinstance(v, dict):\n                    raise RuntimeError(f\"the daemon's answer to",
     "                if False:\n                    raise RuntimeError(f\"the daemon's answer to"),
    ("daemon: the control's answer needn't come (R9-1)", M, "                except (TimeoutError, socket.timeout):\n                    raise RuntimeError(f\"the daemon didn't answer",
     "                except ZeroDivisionError:\n                    raise RuntimeError(f\"the daemon didn't answer"),
    ("daemon: a reload's answer may be any frame (R9-1)", M, '        if out.get("type") != "extension_reloaded" or not', "        if not"),
    ("daemon: a reload's tools needn't be the arm's (R9-1)", M, "                                                          and sorted(tools) == want):",
     "                                                          and True):"),
    ("daemon: a reload's tools may be anything (R9-1)", M, "not (isinstance(tools, list) and all(isinstance(x, str) for x in tools)", "not (True"),
    ("daemon: the control's frames go to a socket of none (R9-1)", M, '        if self.sock is None:\n            raise RuntimeError("the daemon made no socket',
     '        if False:\n            raise RuntimeError("the daemon made no socket'),
    ("turns: an on-run's request without the block tool is its arm's (R9-1)", T, "        wrong = sum(1 for n in names if n and BLOCK_TOOL not in n)", "        wrong = 0"),
    ("turns: an off-run's request with the block tool is its arm's (R9-1)", T, "    wrong = sum(1 for n in names if BLOCK_TOOL in n)", "    wrong = 0"),
    ("turns: a request offering no tool is an on-run's wrong (R9-1)", T, "if n and BLOCK_TOOL not in n)", "if BLOCK_TOOL not in n)"),
    ("report: a run not offered its arm's tools is eligible (R9-1)", R, "    if wrong:  # the arm is what the provider was offered", "    if False:  # the arm is what the provider was offered"),
    ("providers: a key's error body is read in its handler (R9-2)", P, "        raise refused(url, e, *error_body(e)) from None",
     "        raise RuntimeError(f\"{url}: HTTP {e.code}: {e.read()[:600]!r}\") from None"),
    ("providers: a token's error body is read in its handler (R9-2)", P, "                text, broke = error_body(e)", "                text, broke = e.read()[:600], None"),
    ("providers: an error's broken body is passed on (R9-2)", P, "    except (http.client.HTTPException, OSError, ValueError) as broke:", "    except (OSError, ValueError) as broke:"),
    ("providers: an error's broken body ends a token's waits (R9-2)", P, "                busy = e.code in (429, 529) or", "                busy = broke is None and e.code in (429, 529) or"),
    ("providers: an error's broken body renews no token (R9-2)", P, "                if e.code == 401 and not renewed:", "                if e.code == 401 and not renewed and broke is None:"),
    ("count: the wire's errors pass the counter (R9-2)", N, "    except http.client.HTTPException as e:  # the wire's", "    except ZeroDivisionError as e:  # the wire's"),
    ("count: the wire's errors keep their bytes (R9-2)", N, '        raise Uncounted(f"{type(e).__name__}: the answer was cut short or broken") from None',
     '        raise Uncounted(f"{type(e).__name__}: {e}") from None'),
    ("broker: the relay drops a broken answer unanswered (R9-2)", B, "        except http.client.HTTPException as e:  # its answer cut short",
     "        except ZeroDivisionError as e:  # its answer cut short"),
    ("daemon: a stop that fails raises (R9-3)", M, "            except Exception as e:  # a listener that isn't the daemon's, no answer",
     "            except ZeroDivisionError as e:  # a listener that isn't the daemon's, no answer"),
    ("daemon: a failed stop is success (R9-3)", M, '            if stop != "bye":\n                failed.append(f"the stop: {stop}")', '            if False:\n                failed.append(f"the stop: {stop}")'),
    ("daemon: a failed stop leaves the sandbox (R9-3)", M, '            ended = self._end(self.STOP_WAITS[0] if stop == "bye" else 0)', '            ended = "exited"'),
    ("daemon: a sandbox that won't end is never killed (R9-3)", M, ', ("SIGKILL", self.STOP_WAITS[2])):', "):"),
    ("daemon: a sandbox ended by a signal is success (R9-3)", M, '            if ended != "exited":\n                failed.append(', '            if False:\n                failed.append('),
    ("daemon: a daemon that outlived its sandbox is success (R9-3)", M, "        if self.host_pid is not None and running(self.host_pid, self.synaps):",
     "        if False:"),
    ("daemon: a session's close that raises ends the teardown (R9-3)", M, "            except Exception as e:\n                failed.append(f\"a session's close",
     "            except ZeroDivisionError as e:\n                failed.append(f\"a session's close"),
    ("daemon: the log isn't closed (R9-3)", M, "            try:\n                dlog.close()", "            try:\n                pass"),
    ("daemon: a runtime directory left is success (R9-3)", M, "            if left:\n                failed.append(", "            if False:\n                failed.append("),
    ("daemon: a daemon only partly made can't be stopped (R9-3)", M, "        if self.daemon is not None and self.daemon.poll() is None:\n            try:\n                out = self.control",
     "        if self.daemon.poll() is None:\n            try:\n                out = self.control"),
    ("run: a stop that raises loses the report (R9-3)", U, "    except Exception as e:\n        rec = dict(getattr(iso", "    except ZeroDivisionError as e:\n        rec = dict(getattr(iso"),
    ("run: a close that raises skips the rest (R9-3)", U, '        except Exception as e:\n            rec.setdefault("teardown_failed"', '        except ZeroDivisionError as e:\n            rec.setdefault("teardown_failed"'),
    ("run: a real run's desk isn't closed (R9-3)", U, '            rec = teardown(iso, ("the tap", tap.close), ("the desk", the_desk.close))\n        rec["spent_usd"]',
     '            rec = teardown(iso, ("the tap", tap.close))\n        rec["spent_usd"]'),
    ("run: the pilot's tap isn't closed (R9-3)", U, '            rec = teardown(iso, ("the tap", tap.close), ("the desk", the_desk.close))\n        finally:',
     '            rec = teardown(iso, ("the desk", the_desk.close))\n        finally:'),
    ("run: the pilot's relay isn't revoked (R9-3)", U, "        finally:\n            if guard is not None:\n                guard.close()\n    rec[", "        finally:\n            pass\n    rec["),
    ("run: the pilot's refusal as it's made leaves the relay (R9-3)", U, "        iso = daemon.Isolated(a.synaps, work, env=env, hide=hidden(a))\n    except BaseException:\n        close(tap, guard)",
     "        iso = daemon.Isolated(a.synaps, work, env=env, hide=hidden(a))\n    except ZeroDivisionError:\n        close(tap, guard)"),
    ("run: a refused desk isn't closed (R9-3)", U, "            if adapter is not None:\n                adapter.close()", "            if False:\n                adapter.close()"),
    ("run: a tap that won't close leaves the relay (R9-3)", U, "    try:\n        tap.close()\n    finally:\n        if guard is not None:\n            guard.close()",
     "    tap.close()\n    if guard is not None:\n        guard.close()"),
    ("run: a failed teardown is a success's exit (R9-3)", U, ' and not rec.get("runtime_dir_left") and not rec.get("teardown_failed")', ' and not rec.get("runtime_dir_left")'),
    ("report: a failed teardown is eligible (R9-3)", R, "    if failed:  # a step of the daemon's teardown failed", "    if False:  # a step of the daemon's teardown failed"),
    ("report: the pilot's failed teardown isn't named (R9-3)", R, '+ ([f"the daemon\'s teardown failed: {\'; \'.join(failed)}"] if (failed :=', '+ ([] if (failed :='),
    ("report: a record without its head breaks the markdown (R9-3)", R, "f\"Head `{str(m.get('head') or '?')[:7]}`, task set", "f\"Head `{m.get('head', '?')[:7]}`, task set"),
    # Desk #123's review, P2: a hand-back's ticket, kept as a send's is, and settled when it's lost (desk.py's `settle`).
    ("hand-back: its ticket isn't kept (desk #123 P2)", H, '                rec["sent"].append(sent("hand_back", out, s))',
     '                rec["sent"].append({"carry": "hand_back", "text": out["text"], "notices": out.get("notices", []), "at_event": len(s.events)})'),
    ("hand-back: a lost one's ticket isn't settled as lost (desk #123 P2)", H,
     '        self.desk.settle(conv, history, lost=[m["ticket"] for m in lost if m.get("ticket") is not None])',
     '        self.desk.settle(conv, history, lost=[m["ticket"] for m in lost if m.get("ticket") is not None and m["carry"] != "hand_back"])'),
    ("hand-back: a delivered one is settled as lost (desk #123 P2)", H,
     '        lost = [m for m in rec["sent"][sent_before:] if not desk.received(history, m["text"])]',
     '        lost = [m for m in rec["sent"][sent_before:] if not desk.received(history, m["text"]) or m["carry"] == "hand_back"]'),
    ("hand-back: a lost one's record doesn't say lost (desk #123 P2)", H, '        for m in lost:\n            m["lost"] = True',
     '        for m in lost:\n            m["lost"] = True if m["carry"] != "hand_back" else m.get("lost")'),
    ("send: no message's record keeps its ticket (desk #123 P2)", H, '"notices": out.get("notices", []), "ticket": out.get("ticket"),',
     '"notices": out.get("notices", []), "ticket": None,'),
    # Round 12: a model that refuses forced tool choice (Claude Sonnet 5.5, the run's) is asked in words (providers.py's UNFORCED).
    ("unforced: the run's model is forced again (round 12)", P, 'UNFORCED = {"claude-sonnet-5-5": {"type": "between_tools"}}', "UNFORCED = {}"),
    ("unforced: its up-front thinking is left on (round 12)", P, '            b["thinking"] = UNFORCED[self.model]\n', ""),
    ("unforced: thinking goes off by `disabled`, a 400 on it (round 12)", P, 'UNFORCED = {"claude-sonnet-5-5": {"type": "between_tools"}}',
     'UNFORCED = {"claude-sonnet-5-5": {"type": "disabled"}}'),
    ("unforced: the auto choice keeps the tool's name, a 400 (round 12)", P,
     '{k: v for k, v in body["tool_choice"].items() if k != "name"} | {"type": "auto"}', 'body["tool_choice"] | {"type": "auto"}'),
    ("unforced: parallel calls are allowed (round 12)", P,
     '{k: v for k, v in body["tool_choice"].items() if k != "name"} | {"type": "auto"}', '{"type": "auto"}'),
    ("unforced: it is still forced, as `any` (round 12)", P,
     '{k: v for k, v in body["tool_choice"].items() if k != "name"} | {"type": "auto"}',
     '{k: v for k, v in body["tool_choice"].items() if k != "name"} | {"type": "any"}'),
    ("unforced: every model is asked in words (round 12)", P,
     '        if self.model in UNFORCED:  # asked, not forced (module docs, "A model that refuses forced tool choice")\n'
     '            b["tool_choice"] = {k: v for k, v in body["tool_choice"].items() if k != "name"} | {"type": "auto"}\n'
     '            b["thinking"] = UNFORCED[self.model]\n',
     '        if True:  # asked, not forced (module docs, "A model that refuses forced tool choice")\n'
     '            b["tool_choice"] = {k: v for k, v in body["tool_choice"].items() if k != "name"} | {"type": "auto"}\n'
     '            b["thinking"] = UNFORCED.get(self.model, {"type": "disabled"})\n'),
    ("authority: §2.8 doesn't say how a model that refuses forced tool choice is asked (round 12)", A,
     "; a model that refuses forced tool choice (Claude Sonnet 5.5) is asked in words alone: tool choice `auto`, parallel calls off, and up-front "
     "thinking off by the model's own switch, as a forced call never thinks), for a few calls", "), for a few calls"),
    # Round 13, a disclosed amendment to §2.8: the endpoint calibration counts a call's arguments as the endpoint renders
    # them in history (calibrate.py's `history`, `json.dumps`); what the model writes, and the run counts, stays compact.
    ("endpoint: a call's arguments in its pair counted compact, 4d5c4cd's form (round 13)", K,
     "        args = text(history(c))\n", "        args = text(compact(c))\n"),
    ("endpoint: the history rendering keeps non-ASCII raw (round 13)", K, "    return json.dumps(v)\n", "    return json.dumps(v, ensure_ascii=False)\n"),
    ("endpoint: the history rendering is compact-separated (round 13)", K, "    return json.dumps(v)\n",
     '    return json.dumps(v, separators=(",", ":"))\n'),
    ("count: an endpoint's call counted as rendered in history, not as the model wrote it (round 13)", N,
     "return self.text(compact(call_input)) + self.call_framing", "return self.text(calibrate.history(call_input)) + self.call_framing"),
    ("calibrate: the output control's arguments counted as rendered in history (round 13)", K,
     "        args = None if why else text(compact(got))\n", "        args = None if why else text(history(got))\n"),
    ("count: an op on a dismissed block counted as rendered in history (round 13)", N,
     'unseen_tokens += counter.text(compact(sent[o["op"]]))', 'unseen_tokens += counter.text(calibrate.history(sent[o["op"]]))'),
    ("authority: §2.8 counts an endpoint's arguments compact again (round 13)", A,
     "`arguments` the call's arguments as the endpoint renders them in history (JSON with `, ` and `: ` between items and non-ASCII escaped, "
     "as Python's `json.dumps` writes it: the form `d` holds, not the compact JSON the model writes, which block-call output counts)",
     "`arguments` the call's compact arguments"),
    ("authority: §2.8 doesn't disclose round 13's amendment (round 13)", A,
     "  - **A disclosed amendment (B5a round 13, before any comparison data).**", "  - **Round 13.**"),
    # Round 14, infrastructure (b5/broker.py's "How often"): the guard reads the usage endpoint well under its rate limit,
    # a young reading re-used, a reading the endpoint or the broker may lift waited out, bounded; fail closed as before.
    ("pacing: a reading re-used however old (round 14)", B,
     '        if not fresh and last is not None and self.clock() * 1000 - last["observed_at"] < REUSE_MS:\n',
     "        if not fresh and last is not None:\n"),
    ("pacing: no reading re-used, a read before every run (round 14)", B,
     '        if not fresh and last is not None and self.clock() * 1000 - last["observed_at"] < REUSE_MS:\n',
     '        if False and not fresh and last is not None and self.clock() * 1000 - last["observed_at"] < REUSE_MS:\n'),
    ("pacing: a fresh check re-uses a reading too (round 14)", B,
     '        if not fresh and last is not None and self.clock() * 1000 - last["observed_at"] < REUSE_MS:\n',
     '        if last is not None and self.clock() * 1000 - last["observed_at"] < REUSE_MS:\n'),
    ("pacing: the reuse window is the freshness rule's whole 5 minutes (round 14)", B, "REUSE_MS = 4 * 60 * 1000", "REUSE_MS = 5 * 60 * 1000"),
    ("pacing: the calibration re-uses the preflight's reading (round 14)", U,
     'guard.check("before the calibration", fresh=True)', 'guard.check("before the calibration")'),
    ("pacing: a refusal leaves the reading before it to re-use (round 14)", B,
     "        self.last, waited, n = None, 0, 0\n", "        waited, n = 0, 0\n"),
    ("pacing: a re-used reading isn't recorded (round 14)", B,
     '            return self._keep({**last, "when": when, "reused": last["when"]})',
     '            return {**last, "when": when, "reused": last["when"]}'),
    ("pacing: a re-used reading is recorded as read (round 14)", B,
     '            return self._keep({**last, "when": when, "reused": last["when"]})', '            return self._keep({**last, "when": when})'),
    ("pacing: the endpoint's 429, the broker's 502, refuses at once (round 14)", B,
     "WAITED_ON = (429, 502, 503, 504)", "WAITED_ON = (429, 503, 504)"),
    ("pacing: a 429 refuses at once (round 14)", B, "WAITED_ON = (429, 502, 503, 504)", "WAITED_ON = (502, 503, 504)"),
    ("pacing: a 503 or 504 refuses at once (round 14)", B, "WAITED_ON = (429, 502, 503, 504)", "WAITED_ON = (429, 502)"),
    ("pacing: a 500 is waited out (round 14)", B, "WAITED_ON = (429, 502, 503, 504)", "WAITED_ON = (429, 500, 502, 503, 504)"),
    ("pacing: any refusal is waited out, a usable reading with no headroom's too (round 14)", B,
     "            if status in WAITED_ON and waited < WAIT_S:\n", "            if waited < WAIT_S:\n"),
    ("pacing: the wait has no bound (round 14)", B,
     "            if status in WAITED_ON and waited < WAIT_S:\n", "            if status in WAITED_ON:\n"),
    ("pacing: the bound is 15 minutes (round 14)", B, "WAIT_S = 30 * 60", "WAIT_S = 15 * 60"),
    ("pacing: no wait, read again at once (round 14)", B, "                self.sleep(wait)\n", ""),
    ("pacing: the backoff doesn't grow (round 14)", B,
     "                wait = min(BACKOFF_S[min(n, len(BACKOFF_S)) - 1], WAIT_S - waited)\n",
     "                wait = min(BACKOFF_S[0], WAIT_S - waited)\n"),
    ("pacing: the last wait isn't cut to the bound (round 14)", B,
     "                wait = min(BACKOFF_S[min(n, len(BACKOFF_S)) - 1], WAIT_S - waited)\n",
     "                wait = BACKOFF_S[min(n, len(BACKOFF_S)) - 1]\n"),
    ("pacing: a reading waited out isn't recorded (round 14)", B, '                self._keep({**rec, "wait_s": wait})\n', ""),
    ("pacing: a refusal after waiting doesn't say so (round 14)", B,
     '            waiting = f", after {waited:g} s of waiting ({n} reads)" if waited else ""\n', '            waiting = ""\n'),
    ("pacing: a run's guard never waits for real (round 14)", B, "SLEEP = time.sleep", "SLEEP = lambda s: None"),
    ("pacing: the record counts nothing re-used (round 14)", U, '    reused = sum(1 for r in guard.reads if "reused" in r)\n', "    reused = 0\n"),
    ("pacing: the record counts no seconds waited (round 14)", U,
     '                         "waited_s": sum(r.get("wait_s", 0) for r in guard.reads),\n', '                         "waited_s": 0,\n'),
]


def copy():
    """A disposable copy of the checkout's `eval/` and `docs/` (module docs)."""
    tmp = Path(tempfile.mkdtemp(prefix="b5mut-"))
    shutil.copytree(EVAL, tmp / "eval", ignore=shutil.ignore_patterns("__pycache__"))
    if (EVAL.parent / "docs").is_dir():
        shutil.copytree(EVAL.parent / "docs", tmp / "docs")
    return tmp


def suite(tmp):
    return subprocess.run([sys.executable, "-m", "unittest", "discover", "-s", "tests"], cwd=tmp / "eval",
                          capture_output=True, text=True, timeout=600, env={"PATH": "/usr/bin:/bin", "PYTHONDONTWRITEBYTECODE": "1"})


def baseline():
    """The suite on an unmutated copy: `(ok, its last lines)`."""
    tmp = copy()
    try:
        r = suite(tmp)
        return r.returncode == 0, r.stderr.strip().splitlines()[-3:]
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def one(m):
    name, rel, old, new = m
    tmp = copy()
    try:
        f = tmp / "eval" / rel
        text = f.read_text()
        if text.count(old) != 1:
            return "bad", f"- {name}: BAD ANCHOR ({text.count(old)} matches in {rel})"
        f.write_text(text.replace(old, new))
        if rel.startswith(CK):
            subprocess.run([sys.executable, "-c", "from b5 import taskset; d = taskset.digest(); p = taskset.FROZEN; "
                            "t = p.read_text(); p.write_text(t.replace(t.split()[0], d))"], cwd=tmp / "eval", check=True)
        try:
            r = suite(tmp)
        except subprocess.TimeoutExpired as e:  # a hang is no catch: reported, never a crash of the pass
            return "bad", f"- {name}: TIMED OUT after {e.timeout:.0f} s"
        failed = sorted(set(re.findall(r"^(?:FAIL|ERROR): (\S+) \((\S+)\)", r.stderr, re.M)))
        names = sorted({cls for _, cls in failed})  # `module.Class.test`
        if any(n.startswith("unittest.loader.") for n in names):
            return "bad", f"- {name}: a test module failed to import: {', '.join(n for n in names if n.startswith('unittest.loader.'))}"
        if r.returncode != 0 and names:
            return "caught", f"- {name}: caught by {len(names)}: {', '.join(names)}"
        if r.returncode == 0:
            return "survived", f"- {name}: SURVIVED (no test failed)"
        return "bad", f"- {name}: exit {r.returncode} with no FAIL line: {r.stderr[-300:]!r}"
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def anchors(todo):
    bad = [f"- {name}: BAD ANCHOR ({(EVAL / rel).read_text().count(old)} matches in {rel})"
           for name, rel, old, _ in todo if (EVAL / rel).read_text().count(old) != 1]
    return bad


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("filter", nargs="?")
    ap.add_argument("--jobs", type=int, default=int(os.environ.get("B5A_JOBS", "1")))
    ap.add_argument("--out", help="also write the results here")
    ap.add_argument("--anchors", action="store_true", help="only check every anchor is found once")
    a = ap.parse_args(argv)
    names = [m[0] for m in MUTATIONS]
    if len(names) != len(set(names)):
        raise SystemExit("two mutations share a name")
    todo = [m for m in MUTATIONS if not a.filter or a.filter in m[0]]
    if a.anchors:
        bad = anchors(todo)
        print("\n".join(bad + [f"{len(todo) - len(bad)}/{len(todo)} anchors found once"]))
        return 1 if bad else 0
    ok, tail = baseline()
    print(f"baseline, unmutated: {'OK' if ok else 'FAILED'}: {' / '.join(tail)}", flush=True)
    if not ok:
        raise SystemExit("the suite fails on the unmutated copy: no mutation can mean anything")
    lines, kinds = [f"baseline, unmutated: {' / '.join(tail)}"], []
    with ThreadPoolExecutor(max_workers=a.jobs) as ex:
        for kind, line in ex.map(one, todo):
            kinds.append(kind)
            lines.append(line)
            print(line, flush=True)
    caught, survived = kinds.count("caught"), kinds.count("survived")
    summary = f"{caught}/{len(todo)} caught by a named test, {survived} survived, {len(todo) - caught - survived} bad (anchors, imports) or unclassified"
    print(summary)
    if a.out:
        Path(a.out).write_text("\n".join(lines) + "\n" + summary + "\n")
    return 0 if caught == len(todo) else 1


if __name__ == "__main__":
    sys.exit(main())
