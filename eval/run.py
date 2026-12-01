#!/usr/bin/env python3
"""B5's runs (docs/blocks.md §2.8): the frozen task set, blocks on and off,
three repeats, interleaved, against the eval's own isolated daemon
(b5/daemon.py), then the report (b5/report.py).

    eval/run.py --dry-run --synaps PATH [--work DIR] [--tasks ID,…] [--repeats N] [--keep] [--d8-stand-in]
    eval/run.py --provider anthropic --model claude-… --budget-usd 40 --approved claude-…@40 \\
                --desk 'CMD' --synaps PATH [--work DIR]
    eval/run.py --estimate [--json]
    eval/run.py --pilot --provider anthropic --model claude-… --budget-usd 7 --approved pilot:claude-…@7 \\
                --synaps PATH [--work DIR]

**The dry run** is free: the provider is the scripted model (b5/scripted.py)
served here, the counter is calibrated against it with its own tokenizer
(`bytes4`), and the desk is the stand-in (b5/desk.py). It proves the
harness end to end: install, the reloads, every runnable task in both arms
(with `--d8-stand-in`, the hand-back tasks too, against the stand-in's D8),
the steers, the card answers, the dismiss notices, the fold report, the
judge, the calibration, the definition control and the report. Its numbers
are a stand-in's and say so; they are never data.

**A real run** spends money, so it takes all of these, or it doesn't start:
- `--approved MODEL@USD`, equal to `--model` and `--budget-usd`: the
  approval, written out (Haseeb approves the model and the budget);
- `--desk CMD`: synaps-desk's adapter for `b5-desk/1`, with D6b's dismiss
  notices (and D8, for the hand-back tasks; without it they are "not run");
- the provider's credential in the environment (`ANTHROPIC_API_KEY`), never
  on the command line.
Its daemon's provider is reached through the tap (b5/providers.py), so the
first requests and the latencies are recorded as sent, each with its
status. **Single-agent**, the pilot too (review #14 round 4, R4-1): the
daemon is started with its delegation tools disabled (b5/daemon.py), and
every run's requests are checked for them: a run whose requests offered
one stops the run there, its record kept, since the config didn't take.
Every paid request
is charged against the budget and written to `paid.jsonl` as it comes, the
probes of a provider with no token-count endpoint included (spend.py). A
run the budget stops (a soft stop: spend.py) still writes its report, of
every run that spent, the stopped one marked: an incomplete experiment,
never eligible (report.py).

**The estimate** (`--estimate`) prints the spend of a full run per
candidate model (b5/spend.py), from the set's own shape, and the depth
pilot's: no provider call.

**The depth pilot** (`--pilot`; review #14 round 2; §2.8's one exception
to "fixed before any data", ratified in round 3) screens the long tasks'
depth before the set is frozen, its complete results and any task
replaced after them published with the freeze: every coding task of the set, 22,
blocks off, once each, on `--model` (the model B5b will run), through the
same isolated daemon, round parser, ledger and soft stop as a real run.
It spends money, so it takes its own approval, written out
(`--approved pilot:MODEL@USD`: a run's approval is never a pilot's, nor
the other way round), and a budget. No desk (blocks off: nothing rides a
message, so the stand-in passes the text through), no calibration, no
output or definition control, no counter: it measures rounds, nothing
attributed. It never relaxes the experiment's rules: `--repeats`,
`--tasks`, `--desk` and `--d8-stand-in` are refused, and every record it
writes is `mode: pilot`, which the report never makes eligible, whatever
the report it lands in says of itself (below). It writes
`pilot.json` and `pilot.md` (report.py's `pilot`): each task's rounds and
their margin over 6, and the head, tree and task-set digest it ran.
One off-run per task is a screen, not the two-of-three the experiment
holds a task to.

**The pilot's credential** is the provider's key (`ANTHROPIC_API_KEY`), or,
with `--auth broker`, an OAuth login vended by a Synaps auth broker: the
harness takes the broker's address, `SYNAPS_AUTH_ENDPOINT`, from the
environment, and its machine token from a file (`--machine-token-file`,
0600, the user's; never the environment, nor the command line), and the
daemon fetches its access tokens itself (SynapsCLI `0a71ea0d`,
`core/config.rs` 523-533) through the harness's relay (b5/broker.py).
It still reaches the provider through the tap, and every
response is still charged at list price, though OAuth isn't billed per
call. **A disclosed infrastructure deviation, not a method change:** on
OAuth the engine leads every request's `system` with Claude Code's
transport identity, then Synaps's identity and its assistant guidance
(`runtime/helpers.rs` 561-589), the same in every run, so the record says
so (`config.auth`, and `pilot.md`). The pilot makes no provider call of
its own, so it holds no credential at all. **A real run on the broker is
refused** unless `--allow-real-run-on-broker` says so, written out: its
own provider calls (the calibration, the counter, the output control and
the definition control) then go through the broker too (b5/providers.py,
`Broker`), each led by the same identity block, once, which every count's
difference cancels: the harness adds it to its own probes and forced
calls, and the definition control counts the engine's first request as
it was sent, its identity already in it (review #14 round 6, R6-4). The
record and `report.md` disclose it as for the pilot. **The account is pinned**
(`--broker-account LABEL`, required): the broker may hold several logins
of the provider, and the daemon is given `SYNAPS_ACCOUNT_ANTHROPIC`, so
every token it fetches is that account's (SynapsCLI `0a71ea0d`,
`core/auth/account.rs` 366-386: the variable comes before the config).
`auto` isn't a pin, so it's refused. The record names the label.

**The broker's credential** (review #14 round 6, R6-1; round 7, R7-1 to
R7-3) never reaches the agent. The machine token is read from its file,
never the environment, whose starting copy stays readable in
`/proc/<pid>/environ` (one there is refused), and is held by the
harness's relay alone (b5/broker.py's module docs): the daemon, and a
real run's own calls, get the relay's loopback address and a token minted
for the run, and the relay passes on only the run's own requests
(`/token` and `/usage/snapshot`, for the pinned account), follows no
redirect, and is revoked when the run ends, on its open connections too.
**The daemon and every tool it starts run in a sandbox** (b5/daemon.py's
"The sandbox", every run's, dry or real): a PID namespace of its own, so
the harness, its relay and every other process of the user's are not
there to read; a filesystem with the system's directories read-only and
the run's own home, workspaces and runtime directory, so the user's home,
`~/.synaps-cli` and the machine token's file don't exist in it; and
nothing in it outlives the daemon; nor does any step of the harness's
on the sandbox's files run out here (b5/daemon.py's "The harness's own
steps"; round 8, R8-1). Every session's tools spawn with the
daemon's own variables, none of the provider's (b5/daemon.py's "The
tools' environment"), so a shell's `env` shows no credential, the run's
token included. And a credential is taken out of the harness's own
environment as it is read (a key too), so nothing the harness starts
(git, the plugin's setup and build, the desk, `cards-eval`) inherits it.
**The accepted residual**, as in any Synaps session: inside the sandbox,
the daemon's own environment holds the relay's address and the run's
token, so a tool the agent runs can reach them, and through the relay an
access token of the pinned account, short-lived, while the run lasts. No
long-lived credential (the machine token, the user's config and logins,
the broker's files) is in its reach. A real run's relay outlives the
daemon until the report is written (R7-5): the report's counting may need
a token, and nothing of the agent's is left by then. **Headroom** (R6-2): the engine never holds an account the
user pinned, so the harness reads the account's usage snapshot itself,
through the relay: before anything starts (refused, nothing has run or
been spent), before a real run's calibration, and before every run of the
plan; one with no headroom stops the run as the budget does, its records
kept. A reading has headroom only if it is fresh and the account's own,
and every window that constrains the run is under 90% and not critical;
anything else, an unreadable reading included, refuses (b5/broker.py's
module docs). The endpoint is rate limited (round 14, infrastructure): a
reading with headroom is re-used before a run while it is under 4 minutes
old (the preflight and the calibration read afresh), and a reading the
endpoint or the broker may lift (a 429, or the broker's 502, 503 or 504)
is waited out, read again after 60, 120, 240 and then every 300 s, for at
most 30 minutes, before it refuses (b5/broker.py's "How often"). Every
reading is in `headroom.jsonl`, a re-used one marked so, and the record
names the guard (`config.auth.boundary`) and holds its first and last
reading, how many were read and re-used, the seconds waited, and the
relay's requests by route and status, never a value.

**Every record says what made it** (`stamp`; review #14 round 3, R3-2):
`records.jsonl`'s every line, a run the budget stopped included, carries
the invocation's `mode` (`dry`, `real` or `pilot`) and `experiment`, an
id fresh for each invocation, and so does `meta`. A report is eligible
only if every one of its records is a real run's of its own experiment
(report.py's "The verdict"), so a pilot's or a dry run's records can't
be reused in one, whatever its `meta` says.

**The run's record** (`report.json`'s `meta`) is what B5b needs to say it ran
the same harness: the head and whether its tree was clean, the task set's
digest, the synaps binary's path, version and SHA-256, the desk adapter's
handshake (its `impl` and `commit`) and executable, and the nonsecret
configuration (`config`: provider, upstream base URL, model, the proxy
and its tokenizer's version when there is no endpoint, Python, the
platform). Credentials are never in it.

Everything a run makes is under `--work`: `records.jsonl`, `report.json`,
`report.md`, `calibration.json`, `paid.jsonl` (a real run's), the daemon's
log and each run's workspace. A `--work` a sandbox has had is refused
(b5/daemon.py's "The harness's own steps"): what an agent left there is
never built, run or trusted again, so each run takes a new one.
"""

import argparse
import json
import os
import platform
import shlex
import shutil
import sys
import tempfile
import time
import uuid
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from b5 import broker, calibrate, count, daemon, desk, harness, providers, proxy, report, scripted, spend, taskset, turns  # noqa: E402
from b5.estimate import table  # noqa: E402


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    mode = ap.add_mutually_exclusive_group(required=True)
    mode.add_argument("--dry-run", action="store_true", help="the scripted model and the stand-in desk: free, never data")
    mode.add_argument("--provider", choices=("anthropic", "openai_compatible"), help="a real run (spends money)")
    mode.add_argument("--estimate", action="store_true", help="the spend estimate of a full run, per candidate model")
    ap.add_argument("--pilot", action="store_true",
                    help="with --provider: the depth pilot, the coding tasks blocks off once (spends money; never B6 data)")
    ap.add_argument("--synaps", help="the synaps binary (built from SynapsCLI dev)")
    ap.add_argument("--work", help="where the run's files go (default: a new temporary directory)")
    ap.add_argument("--keep", action="store_true", help="keep the run's workspaces")
    ap.add_argument("--tasks", help="only these task ids, comma-separated (a dry run's subset; a real run runs the set)")
    ap.add_argument("--repeats", type=int, default=3)
    ap.add_argument("--model")
    ap.add_argument("--base-url", help="openai_compatible: the provider's base URL")
    ap.add_argument("--proxy", default="cl100k", help="the proxy tokenizer, without an endpoint: cl100k or o200k")
    ap.add_argument("--budget-usd", type=float)
    ap.add_argument("--auth", choices=AUTHS, default="key",
                    help="anthropic: the daemon's credential, the provider's key (ANTHROPIC_API_KEY) or a Synaps auth broker's "
                         "OAuth (SYNAPS_AUTH_ENDPOINT, and --machine-token-file): the pilot's only (module docs)")
    ap.add_argument("--broker-account", help="with --auth broker: the broker's account to pin the run to, by label")
    ap.add_argument("--machine-token-file", help="with --auth broker: the broker's machine token, a 0600 file of yours holding it "
                                                 "alone; never the environment (module docs, \"The broker's credential\")")
    ap.add_argument("--allow-real-run-on-broker", action="store_true",
                    help="with --auth broker: let a real run use the broker, its own provider calls too (module docs)")
    ap.add_argument("--approved", help="MODEL@USD: the approval of this model and budget, written out")
    ap.add_argument("--desk", help="synaps-desk's b5-desk/1 adapter command")
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--d8-stand-in", action="store_true",
                    help="a dry run's D8: the stand-in desk hands back, so the hand-back tasks run in both arms (never data)")
    a = ap.parse_args(argv)

    if a.estimate:
        t = table(taskset.load())
        print(json.dumps(t, indent=1) if a.json else t["markdown"])
        return 0
    if a.pilot and not a.provider:
        ap.error("--pilot runs on a provider: --provider and --model")
    if a.auth == "broker" and not (a.provider == "anthropic" and (a.pilot or a.allow_real_run_on_broker)):
        ap.error("--auth broker is the depth pilot's, on anthropic; a real run on it takes --allow-real-run-on-broker, "
                 "written out (its own provider calls go through the broker too)")
    if a.allow_real_run_on_broker and (a.auth != "broker" or a.pilot):
        ap.error("--allow-real-run-on-broker is a real run's, with --auth broker")
    a.broker_account = (a.broker_account or "").strip() or None
    if (a.auth == "broker") != bool(a.broker_account) or a.broker_account == "auto":
        ap.error("--auth broker takes --broker-account LABEL, an account of the broker's (not auto), and nothing else does")
    if (a.auth == "broker") != bool(a.machine_token_file):
        ap.error("--auth broker takes --machine-token-file PATH, the machine token's file, and nothing else does")
    if not a.synaps:
        ap.error("--synaps is required for a run")
    tasks = taskset.load()
    problems = taskset.problems(tasks)
    if problems:
        ap.error("the task set isn't §2.8's: " + "; ".join(problems))
    frozen = taskset.FROZEN.read_text().split()[0]
    if taskset.digest() != frozen:
        ap.error("the task set differs from its frozen digest (tasks/set.sha256)")
    if a.pilot:
        return pilot(a, tasks, frozen)
    if a.provider:
        return real(a, tasks, frozen)
    return dry(a, tasks, frozen)


def dry(a, tasks, frozen):
    if a.tasks:
        keep = set(a.tasks.split(","))
        unknown = keep - {t["id"] for t in tasks}
        if unknown:
            raise SystemExit(f"no such task: {', '.join(sorted(unknown))}")
        tasks = [t for t in tasks if t["id"] in keep]
    if a.d8_stand_in:  # the hand-back tasks, both arms, against the stand-in's D8 (desk.py)
        tasks = [dict(t, needs=[n for n in t["needs"] if n != "D8"]) for t in tasks]
    work = Path(a.work or tempfile.mkdtemp(prefix="b5-dry-")).resolve()
    work.mkdir(parents=True, exist_ok=True)
    model = scripted.Scripted()
    started, st = time.time(), stamp("dry")
    try:  # the scripted model outlives the daemon until the report is written: the definition control counts on it (`finish`)
        iso = daemon.Isolated(a.synaps, work, env={"LOCAL_ENDPOINT": model.url})
        d = desk.StandIn()
        d.hello()
        try:
            iso.install()
            iso.start()
            # The calibration, against the scripted model with its own tokenizer.
            calls, _ = calibrate.load()
            tools = _block_tools(iso)
            prov = providers.OpenAICompatible("stub", model.url)
            fit, pairs = calibrate.calibrate(calls, tools, lambda b: prov.count(b), proxy.bytes4, "bytes4")
            out = calibrate.output_control(calls, tools, prov.force, lambda s: fit.ratio * proxy.bytes4(s))
            fit.models = tuple(sorted(prov.models))
            counter = count.Scripted(fit, proxy.bytes4, out)
            (work / "calibration.json").write_text(json.dumps({"config": calibrate.config(prov, tools), "counter": counter.describe(),
                                                               "fit": fit.summary(), **pairs, "output_control": out}, indent=1))
            model.requests.clear()
            records = []
            firsts = run_all(a, tasks, iso, "local/stub", d, work, records, model=model, dry=True, stamp=st)
        finally:
            rec = teardown(iso)
        return finish(a, work, records, counter, firsts, tasks, frozen, rec, started, st, "local/stub (scripted)",
                      config(a, prov, d, endpoint=False), count_request=lambda body: prov.count(body))
    finally:
        model.close()


def real(a, tasks, frozen):
    if a.repeats != len(report.REPEATS):
        raise SystemExit(f"a real run is §2.8's {len(report.REPEATS)} repeats, not --repeats {a.repeats}")
    if not (a.model and a.budget_usd and a.approved and a.desk):
        raise SystemExit("a real run takes --model, --budget-usd, --approved MODEL@USD and --desk (run.py's docs)")
    if a.approved != f"{a.model}@{a.budget_usd:g}":
        raise SystemExit(f"--approved {a.approved!r} isn't this run's {a.model}@{a.budget_usd:g}")
    if a.tasks:
        raise SystemExit("a real run runs the whole frozen set")
    if a.d8_stand_in:
        raise SystemExit("--d8-stand-in is the dry run's: a real run takes D8 from synaps-desk")
    work = Path(a.work or tempfile.mkdtemp(prefix="b5-run-")).resolve()
    work.mkdir(parents=True, exist_ok=True)
    budget = spend.Budget(a.budget_usd, a.model, ledger=work / "paid.jsonl")
    # On the broker, the account's headroom is read first (b5/broker.py): refused, nothing has started.
    prov, tap, env, model_id, guard = upstream(a, budget, work)
    adapter = None
    try:
        iso = daemon.Isolated(a.synaps, work, env=env, hide=hidden(a))  # its sandbox's mounts checked first (R8-2)
        adapter = desk.Process(a.desk)
        the_desk = desk.for_real_run(adapter)
    except BaseException:
        try:  # a desk refused is closed too (R9-3)
            if adapter is not None:
                adapter.close()
        finally:
            close(tap, guard)
        raise
    has_d8 = "D8" in the_desk.impl
    for t in tasks:
        if has_d8 and t["needs"] == ["D8"]:
            t["needs"] = []
    started = time.time()
    records, firsts, stopped, st = [], None, None, stamp("real")
    counter = count.NoCounter("the run stopped before its calibration finished")
    # The relay outlives the daemon until the report is written: its counting may need a token (review #14 round 7,
    # R7-5), and nothing the agent started is left to use it (daemon.py's "The sandbox"). Then it is revoked, whatever happened.
    try:
        try:
            iso.install()
            iso.start()
            if guard is not None:
                guard.check("before the calibration", fresh=True)  # its first paid step: read afresh (b5/broker.py)
            tools = _block_tools(iso)
            calls, _ = calibrate.load()
            # The output control (calibrate.py): a call's framing on output; paid
            # with an endpoint too, so each request is charged as a probe.
            if prov.has_endpoint:
                framing, raw = calibrate.endpoint(calls, tools, prov.count)
                counter = count.Endpoint(prov.count, tools, framing, raw)
                counter.output = calibrate.output_control(calls, tools, prov.force, counter.text)
                counter.models = tuple(sorted(prov.models))
                body = {"framing": framing, **raw, "output_control": counter.output}
            else:
                px = proxy.get(a.proxy)
                fit, raw = calibrate.calibrate(calls, tools, prov.count, px, a.proxy)
                out = calibrate.output_control(calls, tools, prov.force, lambda s: fit.ratio * px(s))
                fit.models = tuple(sorted(prov.models))
                counter = count.Calibrated(fit, px, out)
                body = {"fit": fit.summary(), **raw, "output_control": out}
            (work / "calibration.json").write_text(json.dumps({"config": calibrate.config(prov, tools), "counter": counter.describe(),
                                                               **body}, indent=1))
            tap.take()
            firsts = run_all(a, tasks, iso, model_id, the_desk, work, records, tap=tap, budget=budget, stamp=st, guard=guard)
        except (spend.OverBudget, broker.NoHeadroom) as e:
            stopped = stop_reason(e)
            print(f"stopped: {e}", file=sys.stderr)
        finally:  # every step, whatever another does (review #14 round 9, R9-3): a failed one is named, and the report written
            rec = teardown(iso, ("the tap", tap.close), ("the desk", the_desk.close))
        rec["spent_usd"], rec["stopped"] = round(budget.spent, 4), stopped
        return finish(a, work, records, counter, firsts, tasks, frozen, rec, started, st, a.model,
                      config(a, prov, the_desk, endpoint=prov.has_endpoint), guard=guard, count_request=prov.count)
    finally:
        if guard is not None:
            guard.close()


def upstream(a, budget, work=None):
    """A real run's provider (its paid probes charged to `budget`), the tap
    the daemon reaches it through, the daemon's environment for it, the
    model id the daemon is given, and on the broker its headroom guard
    (b5/broker.py), its relay in it, the preflight passed: None otherwise.
    The credential is taken out of this process's environment as it is
    read, so nothing the harness starts (git, the plugin's setup and build,
    the desk, `cards-eval`) inherits it (module docs, "The broker's
    credential")."""
    if a.provider == "anthropic" and getattr(a, "auth", "key") == "broker":
        # The machine token is its file's, never the environment's: a process's starting environment stays readable in
        # /proc/<pid>/environ for its life, whatever it pops (review #14 round 7, R7-1). One there refuses, before anything.
        if "SYNAPS_MACHINE_TOKEN" in os.environ:
            raise SystemExit("--auth broker reads the machine token from --machine-token-file, never the environment: "
                             "a process's starting environment stays readable (/proc/<pid>/environ) for its life. "
                             "Unset SYNAPS_MACHINE_TOKEN")
        endpoint = (os.environ.pop("SYNAPS_AUTH_ENDPOINT", None) or "").strip()
        if not endpoint:
            raise SystemExit("--auth broker takes the broker's address, SYNAPS_AUTH_ENDPOINT, in the environment")
        try:
            machine = broker.read_token(getattr(a, "machine_token_file", None))
        except ValueError as e:
            raise SystemExit(f"--auth broker, the machine token: {e}") from None
        relay = broker.Relay(endpoint, machine, a.broker_account)
        guard = broker.Guard(relay, a.model, work)
        try:
            guard.check("before the run")
        except broker.NoHeadroom as e:
            guard.close()
            raise SystemExit(f"nothing ran, nothing was spent: {e}") from None
        except BaseException:  # whatever else: the relay is revoked all the same (review #14 round 8, R8-3)
            guard.close()
            raise
        # The pilot holds no credential: it makes no call. A real run's own calls take the broker's tokens, through the relay.
        own = None if getattr(a, "pilot", False) else providers.Broker(relay.url, relay.token, a.broker_account)
        prov = providers.Anthropic(a.model, None, base=providers.ANTHROPIC, on_usage=budget.paid("probe"), broker=own)
        tap = providers.Tap(providers.ANTHROPIC)
        return prov, tap, {"SYNAPS_AUTH_ENDPOINT": relay.url, "SYNAPS_MACHINE_TOKEN": relay.token,
                           "SYNAPS_ACCOUNT_ANTHROPIC": a.broker_account, "SYNAPS_ANTHROPIC_BASE_URL": tap.url}, a.model, guard
    if a.provider == "anthropic":
        key = os.environ.pop("ANTHROPIC_API_KEY", None)
        if not key:
            raise SystemExit("ANTHROPIC_API_KEY isn't set")
        prov = providers.Anthropic(a.model, key, on_usage=budget.paid("probe"))
        tap = providers.Tap(providers.ANTHROPIC)
        return prov, tap, {"ANTHROPIC_API_KEY": key, "SYNAPS_ANTHROPIC_BASE_URL": tap.url}, a.model, None
    if not a.base_url:
        raise SystemExit("openai_compatible takes --base-url")
    prov = providers.OpenAICompatible(a.model, a.base_url, os.environ.get("OPENAI_API_KEY"), on_usage=budget.paid("probe"))
    tap = providers.Tap(a.base_url)
    return prov, tap, {"LOCAL_ENDPOINT": tap.url}, f"local/{a.model}", None


def hidden(a):
    """What a run's sandbox must not show, beside ~/.synaps-cli (daemon.py's
    "The sandbox"): on the broker, the machine token's file."""
    return [a.machine_token_file] if getattr(a, "machine_token_file", None) else []


def close(tap, guard):
    try:
        tap.close()
    finally:
        if guard is not None:
            guard.close()


def teardown(iso, *closes):
    """The daemon's teardown (`Isolated.stop`, which records a step that
    fails, never raising for it), then each of `closes`, `(name, close)`,
    every one whatever another raised (review #14 round 9, R9-3). The
    daemon's record: each failure named in its `teardown_failed`, never
    taken for success (report.py: the run isn't eligible)."""
    try:
        rec = iso.stop()
    except Exception as e:
        rec = dict(getattr(iso, "record", None) or {})
        rec.update({"daemon_exit": None, "teardown_failed": [f"the daemon's stop: {type(e).__name__}: {str(e)[:300]}"]})
    for name, close_it in closes:
        try:
            close_it()
        except Exception as e:
            rec.setdefault("teardown_failed", []).append(f"{name}'s close: {type(e).__name__}: {str(e)[:300]}")
    return rec


def clean(rec):
    """Whether the daemon's teardown was: it exited, its runtime directory gone, no step failed."""
    return rec.get("daemon_exit") is not None and not rec.get("runtime_dir_left") and not rec.get("teardown_failed")


def stop_reason(e):
    """A run's `stopped`, from what stopped it."""
    return f"no headroom: {e}" if isinstance(e, broker.NoHeadroom) else f"over budget: {e}"


def boundary_record(guard):
    """A broker run's nonsecret record of its guard and relay (b5/broker.py):
    the first and last headroom reading, how many were recorded, how many
    of those were read from the endpoint and how many re-used, the seconds
    waited, and the relay's requests by route and status."""
    if guard is None:
        return {}
    by = {}
    for r in guard.relay.log:
        k = f"{r['method']} {r['route']} {r['status']}"
        by[k] = by.get(k, 0) + 1
    reused = sum(1 for r in guard.reads if "reused" in r)
    return {"headroom": {"reads": len(guard.reads), "network": len(guard.reads) - reused, "reused": reused,
                         "waited_s": sum(r.get("wait_s", 0) for r in guard.reads),
                         "first": guard.reads[0] if guard.reads else None, "last": guard.reads[-1] if guard.reads else None},
            "relay": dict(sorted(by.items()))}


def pilot(a, tasks, frozen):
    """The depth pilot (module docs): it spends money, so it checks
    everything first."""
    if a.repeats != len(report.REPEATS) or a.tasks or a.desk or a.d8_stand_in:
        raise SystemExit("the pilot runs every coding task of the set once, blocks off, with no desk: "
                         "--repeats, --tasks, --desk and --d8-stand-in are the experiment's")
    if not (a.model and a.budget_usd and a.approved):
        raise SystemExit("the pilot takes --model, --budget-usd and --approved pilot:MODEL@USD (run.py's docs)")
    if a.approved != f"pilot:{a.model}@{a.budget_usd:g}":
        raise SystemExit(f"--approved {a.approved!r} isn't this pilot's pilot:{a.model}@{a.budget_usd:g}")
    work = Path(a.work or tempfile.mkdtemp(prefix="b5-pilot-")).resolve()
    work.mkdir(parents=True, exist_ok=True)
    budget = spend.Budget(a.budget_usd, a.model, ledger=work / "paid.jsonl")
    prov, tap, env, model_id, guard = upstream(a, budget, work)  # on the broker, the preflight first (b5/broker.py)
    try:  # made in the try, so a refusal (its mounts: R8-2) still closes the tap and revokes the relay (R9-3)
        the_desk = desk.StandIn()  # blocks off: nothing rides, the text goes as typed
        the_desk.hello()
        iso = daemon.Isolated(a.synaps, work, env=env, hide=hidden(a))
    except BaseException:
        close(tap, guard)
        raise
    started, records, stopped, st = time.time(), [], None, stamp("pilot")
    try:
        iso.install()
        iso.start()
        tap.take()
        run_all(a, tasks, iso, model_id, the_desk, work, records, tap=tap, budget=budget, order=harness.pilot_plan(tasks), stamp=st,
                guard=guard)
    except (spend.OverBudget, broker.NoHeadroom) as e:
        stopped = stop_reason(e)
        print(f"stopped: {e}", file=sys.stderr)
    finally:  # every step, whatever another does (review #14 round 9, R9-3); the pilot's report makes no call, so the relay goes now
        try:
            rec = teardown(iso, ("the tap", tap.close), ("the desk", the_desk.close))
        finally:
            if guard is not None:
                guard.close()
    rec["spent_usd"], rec["stopped"] = round(budget.spent, 4), stopped
    rec.update(boundary_record(guard))
    meta = {"mode": st["mode"], "experiment": st["experiment"], "model": a.model, "head": rec.get("head"), "head_dirty": rec.get("head_dirty"), "taskset": frozen,
            "synaps": rec.get("synaps_version"), "synaps_sha256": rec.get("synaps_sha256"), "daemon": rec,
            "config": config(a, prov, the_desk, endpoint=prov.has_endpoint), "secs": round(time.time() - started, 1),
            "stopped": stopped, "spent_usd": rec["spent_usd"]}
    rep = report.pilot(records, meta)
    (work / "pilot.json").write_text(json.dumps(rep, indent=1, ensure_ascii=False))
    (work / "pilot.md").write_text(report.pilot_markdown(rep))
    print(report.pilot_markdown(rep))
    print(f"work: {work}")
    return 0 if records and clean(rec) else 1


def config(a, prov, the_desk, endpoint):
    """The run's nonsecret configuration (module docs, "The run's record")."""
    out = {"provider": "scripted" if a.dry_run else a.provider, "base_url": getattr(prov, "base", None),
           "model": getattr(prov, "model", None), "repeats": 1 if getattr(a, "pilot", False) else a.repeats,
           "python": platform.python_version(),
           "platform": platform.platform(), "desk": {"handshake": the_desk.handshake}}
    if a.desk and not a.dry_run:
        exe = shlex.split(a.desk)[0]
        path = shutil.which(exe) or exe
        out["desk"]["executable"] = daemon.binary_digest(path) if os.path.isfile(path) else {"path": exe}
    if getattr(a, "provider", None) == "anthropic":
        auth = getattr(a, "auth", "key")
        out["auth"] = dict(AUTH_RECORD["broker_real" if auth == "broker" and not getattr(a, "pilot", False) else auth])
        if auth == "broker":
            out["auth"]["account"] = a.broker_account
            out["auth"]["boundary"] = BOUNDARY_RECORD
    if getattr(a, "pilot", False):
        out["pilot"] = "the coding tasks, blocks off, once: no counter"
    elif not endpoint and not a.dry_run:
        out["proxy"] = a.proxy
        try:
            import tiktoken
            out["tiktoken"] = tiktoken.__version__
        except ImportError:
            out["tiktoken"] = None
    return out


def _block_tools(iso):
    """The tools every probe carries (calibrate.py): `cards_block` as the
    extension declares it (`cards-ext`'s `tool.rs` `initialize`: its
    `description-block.md` and cards-spec's `schema-blocks.json`), from the
    installed checkout. Both requests of a pair carry it, so it cancels out
    of every difference; the definition itself is measured on the engine's
    own first request (count.definition)."""
    plugin = Path(iso.base, "plugins", "cards")
    return [{"name": "cards_block",
             "description": (plugin / "crates/cards-ext/src/description-block.md").read_text().rstrip(),
             "input_schema": json.loads((plugin / "crates/cards-spec/schema-blocks.json").read_text())}]


MODES = ("dry", "real", "pilot")
AUTHS = ("key", "broker")
BROKER_ENV = ("SYNAPS_AUTH_ENDPOINT",)  # the broker's address: the machine token is a file's (module docs)
# The record's word for each (module docs, "The pilot's credential"): what it was, never its value.
AUTH_RECORD = {
    "key": {"credential": "the provider's key", "deviation": None},
    "broker": {"credential": "OAuth, vended by a Synaps auth broker",
               "deviation": "infrastructure, not method: on OAuth the engine leads every request's system with Claude Code's "
                            "transport identity, then Synaps's identity and its assistant guidance, the same in every run; "
                            "spend is at list price, though OAuth isn't billed per call"},
    # A real run's: the harness's own calls on the broker too (module docs).
    "broker_real": {"credential": "OAuth, vended by a Synaps auth broker, the harness's own calls too",
                    "deviation": "infrastructure, not method: on OAuth the engine leads every request's system with Claude Code's "
                                 "transport identity, then Synaps's identity and its assistant guidance, the same in every run and "
                                 "both arms; the harness's own calls (the calibration, the counter, the output and definition "
                                 "controls) lead with the same identity block, once (the definition control's is the engine's "
                                 "own: it counts the engine's first request as sent), and every count is a difference of two requests "
                                 "that both carry it; spend is at list price, though OAuth isn't billed per call"},
}


# A broker run's credential boundary and headroom guard (b5/broker.py), as the record says them: nonsecret.
BOUNDARY_RECORD = {
    "credential": "the machine token is read from its 0600 file, never the environment, and stays in the harness's relay; the "
                  "daemon and the harness's own calls get the relay and a token minted for the run, revoked when the run's report "
                  "is written; no credential-bearing request follows a redirect; the daemon and every tool run in a sandbox (a PID "
                  "namespace and a filesystem of their own: no process or file of the user's outside it, every mount checked), and so "
                  "does every step of the harness's on the sandbox's files (its workspaces, judges and config); nothing is sent to the "
                  "daemon but on a connection whose listener the kernel names as it, its sessions' and its reload's and stop's alike, "
                  "never through the engine's CLI; the harness's cards-eval is its own copy; every session's tools get the daemon's own "
                  "variables, none of the provider's",
    "residual": "inside the sandbox, the daemon's own environment holds the relay's address and the run's token, so a tool can "
                "fetch an access token of the pinned account, short-lived, while the run lasts; nothing long-lived is in reach",
    "headroom": {"refuse_at_percent": broker.REFUSE_AT, "max_age_s": broker.MAX_AGE_MS // 1000, "skew_s": broker.SKEW_MS // 1000,
                 "read": "before the run, before a real run's calibration, and before every run of the plan, where a reading with "
                         "headroom observed under reuse_s ago is re-used; one unusable with a status of waited_on is read again "
                         "after each of backoff_s (the last repeated), for at most wait_s in all, then refuses",
                 "reuse_s": broker.REUSE_MS // 1000, "waited_on": list(broker.WAITED_ON), "backoff_s": list(broker.BACKOFF_S),
                 "wait_s": broker.WAIT_S},
}


def stamp(mode):
    """What every record of an invocation carries (module docs, "Every
    record says what made it"): its mode, and an experiment id of its own."""
    if mode not in MODES:
        raise ValueError(f"mode {mode!r}, not one of {MODES}")
    return {"mode": mode, "experiment": uuid.uuid4().hex}


def run_all(a, tasks, iso, model_id, the_desk, work, records, *, stamp, model=None, tap=None, budget=None, dry=False,
            order=None, guard=None):
    """Every run of the plan (or of `order`, the pilot's), each record
    stamped (`stamp`, module docs) and appended to `records` and to
    `records.jsonl` as it finishes, a run the budget stopped included (it
    raises on, its record kept). Returns each arm's first request, in the
    neutral form, for the definition control (`finish` counts it). With a
    `guard` (b5/broker.py), the account's headroom is checked before every
    run, a young reading re-used (its "How often"): none raises
    `NoHeadroom` before the run starts."""
    if order is None:
        order, _ = harness.plan(tasks, a.repeats)
    if tap is not None:
        def take():
            return [{"t_sent": r["t_sent"], "t_done": r.get("t_done"), "path": r.get("path"), "status": r.get("status"),
                     "request": r["request"]} for r in tap.take()]
        to_neutral = providers.from_anthropic if a.provider == "anthropic" else providers.from_chat
    else:
        def take():
            out = list(model.requests)
            model.requests.clear()
            return [{"request": r} for r in out]
        to_neutral = providers.from_chat
    runner = harness.Runner(iso, model_id, the_desk, work, scripted=model, budget=budget, requests=take, dry=dry)
    out = open(work / "records.jsonl", "w")
    firsts = {}

    def keep(rec):
        rec.update(stamp)
        out.write(json.dumps(rec, ensure_ascii=False) + "\n")
        out.flush()
        records.append(rec)

    try:
        for n, (r, task, arm) in enumerate(order):
            if budget and not budget.room_for_another():
                raise spend.OverBudget(f"no room for run {n} of {len(order)}: spent {budget.spent:.2f} of {budget.usd:.2f} USD, "
                                       f"the largest run {budget.largest:.2f}")
            if guard is not None:
                guard.check(f"before run {n} of {len(order)}")
            try:
                rec = runner.run(n, r, task, arm)
            except spend.OverBudget as e:
                if getattr(e, "record", None) is not None:
                    keep(e.record)
                raise
            if budget:
                budget.run_done()
            first = next((q["request"] for q in rec["requests"] if q.get("request") and (q["request"].get("messages"))), None)
            if first is not None:
                firsts.setdefault(arm, to_neutral(first))
            keep(rec)
            delegation = [x for x in rec["offered"] if x in turns.DELEGATION_TOOLS]
            if delegation:  # the daemon's config didn't take (daemon.py's "Single-agent"): nothing more is spent
                raise SystemExit(f"run {n} ({task['id']} {arm}): the isolated daemon offered delegation ({', '.join(delegation)}); "
                                 "B5 is single-agent. Its record is kept; nothing more runs.")
            print(f"{n + 1}/{len(order)} {task['id']} {arm} r{r + 1}: {'pass' if rec['judge']['pass'] else 'FAIL'}", flush=True)
    finally:
        out.close()
    return firsts


def definition_control(count_request, firsts, work):
    """The definition control (count.definition), of the on-arm's first
    request, and why it is unavailable if it is (review #14 round 8,
    R8-4): `(tokens, None)`, or `(None, why)` when no on-run sent one or
    its counting failed. `definition.json` holds it, and what else differs
    from the off-arm's, when both arms ran."""
    if not firsts or "on" not in firsts:
        return None, None
    try:
        tokens = count.definition(count_request, firsts["on"])
    except count.Uncounted as e:
        return None, f"the definition control's counting failed ({e})"
    except ValueError as e:  # the on-run's first request declares no block tool: no control to make
        return None, f"the definition control can't be made ({e})"
    if "off" in firsts:
        (work / "definition.json").write_text(json.dumps({"tokens": tokens, "else_differs": count.prefix_diff(firsts["on"], firsts["off"])}))
    return tokens, None


def finish(a, work, records, counter, firsts, tasks, frozen, daemon_rec, started, st, model, cfg=None, guard=None, count_request=None):
    """The report, whatever the run's counting does (review #14 round 7,
    R7-5; round 8, R8-4): the definition control of `firsts` (a completed
    run's; a stopped one has none) and the turns' attribution are the
    last counts, and either failing is written into the report, unavailable
    and ineligible, the records and the stop kept."""
    # Eligibility checks the runs against the prescribed plan: three repeats, whatever --repeats was.
    order, not_run = harness.plan(tasks, len(report.REPEATS))
    definition, unavailable = definition_control(count_request, firsts, work)
    meta = {"mode": st["mode"], "experiment": st["experiment"], "model": model, "head": daemon_rec.get("head"), "taskset": frozen, "repeats": a.repeats,
            "synaps": daemon_rec.get("synaps_version"), "synaps_sha256": daemon_rec.get("synaps_sha256"),
            "head_dirty": daemon_rec.get("head_dirty"), "daemon": daemon_rec, "config": cfg or {},
            "secs": round(time.time() - started, 1), "stopped": daemon_rec.get("stopped"), "definition_unavailable": unavailable}
    plan = [(t["id"], arm, r + 1) for r, t, arm in order]
    try:
        rep = report.build(records, counter, definition, not_run, meta, plan=plan)
    except count.Uncounted as e:
        # The report's counting failed for good (review #14 round 7, R7-5): it is written all the same, its turns
        # unattributed, the counter none, and so ineligible, the reason named.
        rep = report.build(records, count.NoCounter(f"the report's counting failed ({e})"), definition, not_run, meta, plan=plan)
    # A broker run's guard and relay, their last use the report's (`boundary_record`).
    rep["meta"]["daemon"].update(boundary_record(guard))
    (work / "report.json").write_text(json.dumps(rep, indent=1, ensure_ascii=False))
    (work / "report.md").write_text(report.markdown(rep))
    print(report.markdown(rep))
    ok = bool(records) and clean(daemon_rec)
    print(f"work: {work}")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
