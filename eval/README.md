# B5's harness (docs/blocks.md §2.8)

The method B5 measures blocks by, fixed **before any run**: the frozen task
set, the turn and the round, the closing-round classifier, the counting, the
runs and the report. B5a commits it; B5b reuses it unchanged. Each part's
exact rules are in its module's docs, and its tests pin them.

| Part | Where | Tests |
|---|---|---|
| The frozen task set: 22 coding tasks (§2.8's 20 long ones of 6+ rounds and 2 spares, each real multi-file work), 10 short, 5 with no tool call, 8 where the user answers a card (5) or hands back an edit (3, both arms frozen, "needs D8, not run" until D8 lands) | `tasks/set.json`, the workspaces, checks and reference solutions; `b5/taskset.py`; its digest in `tasks/set.sha256` | `tests/test_taskset.py`: the shape is §2.8's, the digest holds, every check fails at the start and passes with its reference solution |
| A turn (`TurnStarted` to `Idle`, steers included, user-initiated only) and a round (one provider response: one usage) | `b5/turns.py` | `tests/test_classify.py` |
| The closing-round classifier | `b5/classify.py` | `tests/test_classify.py` |
| Counting: the token-count endpoint where there is one, else the proxy calibrated against reported usage (≥ 200 probe pairs), a call's framing measured on output (the output control: 16 forced calls, paid) and its result's as input on its own line (§2.8, "Framing"), result input, the definition's fixed-prefix control | `b5/count.py`, `b5/calibrate.py`, `b5/proxy.py`, `calibration.jsonl` (288 valid calls, 34–8,104 bytes of compact JSON) | `tests/test_count.py` |
| The runs: blocks on/off × 3 repeats, interleaved, against an isolated daemon (as `scripts/smoke.py` isolates one), single-agent: its delegation tools disabled, every request checked for them, a worker's usage never a round | `b5/harness.py`, `b5/daemon.py`, `b5/turns.py`, `run.py` | `tests/test_harness.py` (`SingleAgent`); the dry run |
| The desk seam: D6b's dismiss notices (and D8's hand-backs) come from synaps-desk over `b5-desk/1`, never typed in | `b5/desk.py` | `tests/test_harness.py` (`Seam`) |
| Providers, the tap, spend and the budget guard | `b5/providers.py`, `b5/spend.py`, `b5/estimate.py` | `tests/test_harness.py` |
| The mutation pass: each rule of the method broken on purpose, one exact edit at a time, and caught by a named test (`python3 eval/mutate.py`) | `mutate.py` (the manifest and its runner) | every mutation caught, none surviving |
| The report: the gate's rows (pooled **and** 2 of 3 repeats), the rows reported with no gate, and the set's shape as the run played it (coding ≥ 6 rounds, short 1–2, no tool call, the card answered; blocks off). The gate passes only if the shape holds. A coding task under 6 rounds blocks off is reported apart, never as long, and every row is reported per bucket | `b5/report.py` | `tests/test_harness.py` (`Gate`, `SetShape`) |

## Running it

```sh
# The tests (standard library only; CI runs them).
cd eval && python3 -m unittest discover -s tests

# The dry run: free. The scripted model (b5/scripted.py) plays every runnable
# task in both arms; the stand-in desk sends the notices (and, with
# --d8-stand-in, the hand-backs, so those tasks run too). Never data.
python3 eval/run.py --dry-run --synaps PATH/TO/synaps --work DIR [--d8-stand-in]

# The mutation pass: every rule broken once, each caught by a named test.
python3 eval/mutate.py --jobs 6

# The broker's credential boundary on the real engine (tests/test_broker.py's
# `Engine`; skipped without B5_SYNAPS): sentinel credentials, a fake broker and
# model, offline in a network namespace of its own, loopback only.
cd eval && B5_SYNAPS=PATH unshare -rn sh -c 'ip link set lo up && python3 -m unittest discover -s tests -p test_broker.py -k Engine'

# The spend estimate of a full run (the whole matrix) and of the depth
# pilot, per candidate model. No provider call.
python3 eval/run.py --estimate

# The depth pilot spends money: every coding task, blocks off, once, on the
# model B5b will run; its own approval. Never B6 data (run.py's docs).
ANTHROPIC_API_KEY=… python3 eval/run.py --pilot --provider anthropic --model claude-… \
    --budget-usd 8 --approved pilot:claude-…@8 --synaps PATH --work DIR
# Or on a Synaps auth broker's OAuth (a disclosed deviation, run.py's docs): the
# machine token is read from its file (0600, yours; never the environment) and
# stays in the harness's relay, and the account's headroom is checked before
# anything starts and before every run (b5/broker.py).
SYNAPS_AUTH_ENDPOINT=… python3 eval/run.py --pilot --provider anthropic --auth broker --machine-token-file FILE \
    --broker-account LABEL --model claude-… --budget-usd 8 --approved pilot:claude-…@8 --synaps PATH --work DIR

# A real run spends money: it needs the approval written out, synaps-desk's
# adapter and the credential in the environment (run.py's docs).
ANTHROPIC_API_KEY=… python3 eval/run.py --provider anthropic --model claude-… \
    --budget-usd 70 --approved claude-…@70 --desk 'synaps-desk-b5 …' --synaps PATH --work DIR
# Or on a Synaps auth broker's OAuth, its own calls too: refused unless written out (run.py's docs),
# with the same relay and headroom guard.
SYNAPS_AUTH_ENDPOINT=… python3 eval/run.py --provider anthropic --auth broker --machine-token-file FILE \
    --broker-account LABEL --allow-real-run-on-broker --model claude-… --budget-usd 70 --approved claude-…@70 \
    --desk 'synaps-desk-b5 …' --synaps PATH --work DIR
```

The run installs this checkout as a user installs the plugin (a clone at
HEAD, then `scripts/setup.sh`) into a throwaway Synaps home with its own
runtime directory and daemon, and builds `cards-eval` (the fold report, the
receipts and card answers, all cards-spec's own) in the same clone. The
daemon and its sessions use that home, never the user's Synaps home,
plugins or daemons. The provider's credential is taken out of the
harness's environment as it is read, so nothing the harness starts (the
install's build, the desk adapter) inherits it. Every session's tools get
the daemon's own variables, none of the provider's (b5/daemon.py's "The
tools' environment"). On a broker the daemon never holds the machine token
at all, only the harness's relay and a token minted for the run
(b5/broker.py), which the run revokes at its end.

**The daemon runs in a sandbox** (b5/daemon.py's "The sandbox"; review #14
round 7, R7-1), and with it every tool the agent runs: bubblewrap
(`bwrap`), which a run needs (Linux; without one the daemon isn't
started). In it the daemon and its tools have a PID namespace of their
own, so the harness, its relay and every other process of the user's are
not there to read (their memory, their environments); a filesystem of
their own, the system's directories read-only and the run's own home,
workspaces and runtime directory, so the user's home, `~/.synaps-cli`
(config, provider logins, broker files) and the machine token's file
don't exist in it; and nothing in it outlives the daemon. Every mount is
checked against what the sandbox hides, the read-only ones too (review
#14 round 8, R8-2): a machine token's file in `/usr` or `/etc`, or in the
run's own directories, is refused before the daemon is made; anywhere
else, the home included, it isn't in the sandbox. The file may have no
other name (a hard link).

**So does every step of the harness's on the sandbox's files** (b5/daemon.py's
"The harness's own steps"; R8-1). What is in the sandbox's writable
directories is the agent's to change, so once the daemon has started,
nothing there runs out here: each run's workspace is copied in, its tests
judged (the workspace's own modules imported) and the home's config
written, each in a sandbox of its own, with the daemon's view, a PID
namespace that ends with the step, and no network. The harness's
`cards-eval` is a copy made before the daemon starts, in no sandbox. A
work directory a sandbox has had is never used again: give each run a new
`--work`.

**Nothing is sent to the daemon but on a connection to it** (b5/daemon.py's
"the control"; R9-1). The socket's path is in the sandbox's runtime
directory, where the agent could put a listener of its own. Every
connection the harness makes, a session's and each control frame's (an
arm's reload, the stop), is checked before anything is sent on it: the
kernel names its listener (`SO_PEERCRED`), which must be the daemon
started here, and the daemon's `welcome` must name its pid. The reload
and the stop are frames the harness sends itself, as the engine's own
client does, never the engine's CLI, which would connect to the path
again, unchecked. And a run's arm is what the provider was offered, not
only the reload's word: a run whose requests weren't offered its arm's
tools (the block tool on, none off) is named, and the report isn't
eligible.

**The teardown takes every step, whatever another does** (b5/daemon.py's
"The teardown"; R9-3): the stop is asked for, then the daemon's sandbox
ended (SIGTERM, then SIGKILL, each waited for a bounded time), its log
closed and its runtime directory removed; then the tap, the desk and the
relay are closed. A step that fails is named in the record's
`teardown_failed`, the report is written all the same, and it isn't
eligible.

**What a tool can still reach**, plainly: what any Synaps session's tools
can. Inside the sandbox, the daemon's own environment holds the
provider's address and the run's credential (on a broker, the relay's
address and the run's token; otherwise the key), so a tool the agent
runs can read it, and on a broker fetch an access token of the pinned
account through the relay while the run lasts. That access token is
short-lived, and revoking the relay can't revoke one already fetched. The
network is the machine's. **On a broker, no long-lived credential is in
its reach**: not the machine token, nor any file or process of the
user's outside the sandbox. **On a key, the key is**: it is the daemon's
credential, so a tool can read it, and it lives as long as its owner
lets it. A key run keeps the user's files and processes out of reach,
not the key; give it a key made for the run alone and revoke it after.

## What a real run still needs

- **synaps-desk's `b5-desk/1` adapter** (`b5/desk.py` documents the protocol):
  D6b's `Desires` for the dismiss notices, D8 for the hand-backs. A real run
  refuses any desk whose `impl` doesn't name D6b, and the stand-in always.
  Without D8 the three hand-back tasks don't run, in either arm, and the
  run isn't eligible for B6 (report.py's "The verdict").
- **Haseeb's approval** of the model and the budget (`--approved`).
- For a provider with no token-count endpoint: `tiktoken`, for the proxy.

## The set is frozen at B5a

The set and its prompts are frozen when B5a lands (§2.8: "committed before
the first run", and "Tuning the description never changes them"), and B5b
reuses them unchanged: `tasks/set.sha256` is its digest, and
`tests/test_taskset.py` fails if a byte of it changes. There is no change
to make after B5a. What the frozen rules don't cover is reported, not
fixed: a coding task that runs under 6 rounds is reported apart, and the
set holds spares for it. A changed set would be a new experiment, said so,
and not comparable with this one.

**Revised once, before the freeze**, by §2.8's one exception, the depth
pilot. The pilot at `61d1b36` found 13 of the 22 coding tasks under 6
rounds. Each of those 13 now has a follow-up turn: a second `say` that
builds on the first change, with checks of its own in the task's hidden
check. No workspace changed, and no other task did. `evidence/pilot.md` holds the screens before and after.
