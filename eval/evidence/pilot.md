# The depth pilots

Two screens of the coding tasks' depth, §2.8's one exception, before the set is frozen. Each ran every coding task once, blocks off. The first found 13 tasks under 6 rounds. They were revised, each given a follow-up turn (eval/README.md, "The task set"). The second ran the revised set and found 20 of 22 at depth. Both are pilots' records (`mode: pilot`), never B6 data. Haseeb approved $10 for the pilots together (2026-11-28). They spent **$2.50** at list price.

**Their relay and headroom check were the runner's, not the harness's** (review #14 round 6, R6-1 and R6-2): a loopback relay holding the machine token behind a throwaway one, and a usage read that refused an account at 90% or more, or critical. Both lived in the operator's runner, outside this checkout. Since round 7 the harness has its own (`b5/broker.py`; run.py's "The broker's credential"). Its relay holds the machine token. Every session's tools get the daemon's own variables only. And it reads the pinned account's headroom before the run and before every run. A broker run from this checkout depends on no runner for either.

## The second, at 1962a2b: 20 of 22 reach 6 rounds

On bella, in a clean clone at `1962a2b`, run in a build lane: `python3 eval/run.py --pilot --provider anthropic --auth broker --broker-account inference2 --model claude-sonnet-5-5 --budget-usd 7 --approved pilot:claude-sonnet-5-5@7 --synaps …/synaps --work …`. It used a throwaway Synaps home, runtime directory and daemon, as the first did.
- **Budget.** The runner took the first pilot's $0.97 off the approval: a harness budget of $7, and the watchdog's hard stop at $8.53, so the two stay under $9.50 together.
- **Account: `inference2`, pinned.** The broker holds two Anthropic logins. Before the run, `default` read 100% (critical) on its 7-day window, and `inference2` read 13% (normal), 8% on its scoped window. The run was pinned to `inference2` (`--broker-account`, so the daemon has `SYNAPS_ACCOUNT_ANTHROPIC`), and the relay in front of the broker refuses a token for any other account. The runner refuses an account at 90% or more, or critical, with nothing spent: a rehearsal on `default` stopped at that check. After the run `inference2` read 14% and 9%.
- **The credential** is the first pilot's disclosed deviation, unchanged (below).

### Result: the screen passes, thinly

**20 of 22** coding tasks reached 6 rounds. The set needs 20; `ledger-export` (4) and `shelf-subjects` (5) are under it, the 2 spares.
- **Every revised task is at depth now:** the 13 moved from 4–5 rounds to 7–14.
- **But one off-run is noisy.** The 9 tasks that weren't revised moved by up to 5 rounds between the pilots: `ledger-export` 9 → 4, `shelf-subjects` 7 → 5, `ledger-chart` 8 → 6, `ledger-aging` 10 → 8, `ledger-close` 6 → 8, `ledger-monthly` 9 → 11. Eight tasks are at +0 or +1. So the set holds 20 at depth in this screen with no margin, and the experiment holds each task to two of three repeats (`set_shape`), not one.
- **Two steer tasks counted two turns** (`ledger-since`, `shelf-overdue-cli`): their steer arrived after the first turn had ended, so by §2.8 it is a user-initiated turn of its own (the missed steer), and its rounds count. That rule is unchanged; in the first pilot `shelf-overdue-cli` did the same.

### The judge, and the checks it showed wrong

16 passed and 6 failed. The rounds are measured either way. Five of the six were the new follow-up checks rejecting work that did what the turn asked, and one was an original check that did the same in both pilots:
- `ledger-dupes`: the model printed to stderr through `err=sys.stderr`, a default bound at import that the check's `redirect_stderr` can't see.
- `shelf-fines`: the model added a child member to the workspace's test helpers; the check compared with a fixed member set.
- `shelf-import`, `shelf-expiry`, `shelf-fees`: each turn specifies the library's ValueError, not how the CLI reports it; the checks wanted the CLI to raise, and the models' printed an error or exited through argparse.
- `shelf-subjects` (not revised): the task compares subjects with case and accents ignored and lists them "by subject"; both pilots' models sorted that way, and the check took only the order as written.

The checks are fixed (`e4a0ba1`, `53bc86e`, and `2fe8343` for `shelf-subjects` on its own), and so are two others with the same assumption that passed this time (`ledger-currency`, `ledger-budget`). Each still fails at the start and on the first turn's work alone, and passes its reference solution. The model's saved workspaces for `ledger-dupes`, `shelf-fines`, `shelf-import` and `shelf-subjects` pass them; the two not kept were tried on variants of the reference CLI (printing the error and returning 1, or argparse's error: pass; going on after it: fail).

**The depth stands for the set as it is now.** The checks are hidden from the model, copied in only to judge, and no prompt or workspace changed since this run. The set's digest moved from `056b31325133` to `7ec4c2261b34` for the checks alone.

### Harness checks

- **All 22 runs ran,** blocks off, once each, in 712 s. Task set `056b31325133…`.
- **Engine:** SynapsCLI `synaps 0.12.0`, SHA-256 `7e16310215d3…`, the same as both earlier runs'. The head was clean.
- **Records:** every line of `records.jsonl` carries `mode: pilot` and the run's single experiment id, `f54d761e4040…`, matching its meta.
- **Single-agent:** the daemon booted with its 8 delegation tools disabled, none was offered in any request, and no run is flagged.
- **Requests:** all 177 went through the tap to `/v1/messages`, on `claude-sonnet-5-5`, and all returned HTTP 200. None was left unfinished, and there was no 429 or overload.
- **Charges:** 177 paid charges, one per response. Every run was measured.
- **The broker:** 3 token fetches and 2 usage reads through the relay, every one for `inference2`; none refused.
- **Shutdown:** the daemon stopped cleanly (stop 0, exit 0) and left no runtime directory. Its log is empty.
- **No credential is in the evidence:** its 7 files were scanned for the machine token, any `sk-ant-` string, a bearer value, and authorization, `x-api-key` and `access_token` fields: none.
- **Spend: $1.54 at list price** ($2.50 with the first pilot's $0.97).
  - Tokens: 432 uncached input, 94,889 output, 1,635,154 cache read, 169,015 cache write.
  - Largest run: $0.12 (`shelf-phrase`). Largest single response: $0.04.
  - No stop was needed.

### Its `pilot.md`

#### B5 depth pilot: claude-sonnet-5-5, blocks off, once (never B6 data)

Head `1962a2b`, task set `056b31325133`, spent $1.54.

20 of 22 coding tasks reached 6 rounds (the set needs 20, with 2 spares). Under: `ledger-export`, `shelf-subjects`. Not measured: none. Not run: none. One off-run a task: a screen, not the experiment's two of three.

**Disclosed deviation** (OAuth, vended by a Synaps auth broker): infrastructure, not method: on OAuth the engine leads every request's system with Claude Code's transport identity, then Synaps's identity and its assistant guidance, the same in every run; spend is at list price, though OAuth isn't billed per call.

| Task | Rounds | Over 6 | Turns | Measured | Judged |
|---|---|---|---|---|---|
| `ledger-export` | 4 | -2 | 1 | yes | pass |
| `shelf-subjects` | 5 | -1 | 1 | yes | fail |
| `ledger-chart` | 6 | +0 | 1 | yes | pass |
| `ledger-currency` | 7 | +1 | 2 | yes | pass |
| `ledger-dupes` | 7 | +1 | 2 | yes | fail |
| `ledger-since` | 7 | +1 | 2 | yes | pass |
| `shelf-expiry` | 7 | +1 | 2 | yes | fail |
| `shelf-fees` | 7 | +1 | 2 | yes | fail |
| `shelf-import` | 7 | +1 | 2 | yes | fail |
| `shelf-overdue-cli` | 7 | +1 | 2 | yes | pass |
| `shelf-reserve` | 7 | +1 | 1 | yes | pass |
| `ledger-aging` | 8 | +2 | 1 | yes | pass |
| `ledger-allocate` | 8 | +2 | 2 | yes | pass |
| `ledger-close` | 8 | +2 | 1 | yes | pass |
| `ledger-semicolon` | 8 | +2 | 2 | yes | pass |
| `shelf-fines` | 8 | +2 | 2 | yes | fail |
| `shelf-renew` | 9 | +3 | 2 | yes | pass |
| `ledger-budget` | 10 | +4 | 2 | yes | pass |
| `shelf-export` | 10 | +4 | 2 | yes | pass |
| `ledger-monthly` | 11 | +5 | 1 | yes | pass |
| `shelf-phrase` | 12 | +6 | 2 | yes | pass |
| `shelf-isbn` | 14 | +8 | 2 | yes | pass |

## The first, at 61d1b36: 9 of 22 reach 6 rounds

On bella, in a clean clone at `61d1b36`, run in a build lane: `python3 eval/run.py --pilot --provider anthropic --auth broker --model claude-sonnet-5-5 --budget-usd 8 --approved pilot:claude-sonnet-5-5@8 --synaps …/synaps --work …`. It used a throwaway Synaps home, runtime directory and daemon. Haseeb approved the pilot only on 2026-11-28: Sonnet 5.5, about $8, with a hard stop at $10. The harness's budget was $8, and a watchdog on the ledger stood ready to stop the run at $9.50. Every record is a pilot's (`mode: pilot`), so it is never B6 data.

### The credential: a disclosed deviation

The pilot ran on Haseeb's Max subscription. The OAuth tokens were vended by the Synaps auth broker (`--auth broker`, run.py's "The pilot's credential"); no API key was involved.
- **Infrastructure, not method.** On OAuth the engine leads every request's `system` with Claude Code's transport identity ("You are Claude Code, Anthropic's official CLI for Claude."). Synaps's identity and its assistant guidance follow (SynapsCLI `0a71ea0d`, `runtime/helpers.rs` 561-589). All 130 requests led with it. It is the same in every run, and in both arms of any later run on the same auth.
- **Spend** is counted and guarded at list price, as for a key, although OAuth isn't billed per call.
- **No credential is in the evidence.** The daemon was given a loopback relay's address and a throwaway token for the run, never the machine's broker token. Every artifact was checked: no machine token, no `sk-ant-` string, no bearer value, and no authorization or API-key header.

**The token-count endpoint works under OAuth.** One probe, `POST /v1/messages/count_tokens` with the identity block first, returned HTTP 200 and `input_tokens: 42`. So on Anthropic the counter is the endpoint, as §2.8 specifies, and the proxy-tokenizer fallback isn't needed.

### Result: the screen fails

**9 of 22** coding tasks reached 6 rounds. The set needs 20, with 2 spares.
- **13 are under depth:** 5 at 4 rounds and 8 at 5.
- **The short ones ran on bash alone.** Each of the 4-round tasks made 3 bash calls: two to look and read, then one that edits and runs the tests in the same command. Only one assistant message in the whole pilot made more than one call. The tasks are shallow for this model; tool batching isn't what kept them short.

Nothing was revised here. Replacing or revising tasks is the next step before the freeze, and is published with it (§2.8).

### Harness checks

- **All 22 runs ran,** blocks off, once each, in 450 s. Task set `eb4bbb400758…`.
- **Engine:** SynapsCLI `synaps 0.12.0`, SHA-256 `7e16310215d3…`, the same as the dry run's. The head was clean.
- **Records:** every line of `records.jsonl` carries `mode: pilot` and the run's single experiment id, `a62ede85b864…`, matching its meta.
- **Single-agent:** the daemon booted with its 8 delegation tools disabled, none was offered in any request, and no run is flagged.
- **Requests:** all 130 went through the tap to `/v1/messages`, on `claude-sonnet-5-5`, and all returned HTTP 200. None was left unfinished, and there was no 429 or overload.
- **Charges:** 130 paid charges, one per response. Every run was measured.
- **Shutdown:** the daemon stopped cleanly (stop 0, exit 0) and left no runtime directory. Its log is empty.
- **Judge:** 20 passed. Two failed (`shelf-import`, `shelf-subjects`); their rounds are still measured.
- **Spend: $0.97 at list price.**
  - Tokens: 312 uncached input, 56,458 output, 1,049,751 cache read, 119,396 cache write.
  - Largest run: $0.08 (`ledger-aging`). Largest single response: $0.04.
  - No stop was needed.

### What it doesn't measure

The pilot has no counter, calibration, output control or definition control (run.py's docs). So the call's framing allowance and the proxy fit are the full run's.

Under `--auth broker` the harness makes no provider call of its own, and refuses a real run. A full run on OAuth would need the harness's direct calls (the counter's token counts and the forced calls) sent on OAuth. That isn't built. (Since built, at `96e3a89`, and refused unless written out: run.py's `--allow-real-run-on-broker`.)

### Its `pilot.md`

#### B5 depth pilot: claude-sonnet-5-5, blocks off, once (never B6 data)

Head `61d1b36`, task set `eb4bbb400758`, spent $0.97.

9 of 22 coding tasks reached 6 rounds (the set needs 20, with 2 spares). Under: `ledger-allocate`, `ledger-budget`, `ledger-currency`, `ledger-dupes`, `ledger-semicolon`, `shelf-expiry`, `shelf-export`, `shelf-fees`, `shelf-fines`, `shelf-import`, `shelf-isbn`, `shelf-phrase`, `shelf-renew`. Not measured: none. Not run: none. One off-run a task: a screen, not the experiment's two of three.

**Disclosed deviation** (OAuth, vended by a Synaps auth broker): infrastructure, not method: on OAuth the engine leads every request's system with Claude Code's transport identity, then Synaps's identity and its assistant guidance, the same in every run; spend is at list price, though OAuth isn't billed per call.

| Task | Rounds | Over 6 | Turns | Measured | Judged |
|---|---|---|---|---|---|
| `ledger-budget` | 4 | -2 | 1 | yes | pass |
| `ledger-dupes` | 4 | -2 | 1 | yes | pass |
| `shelf-fines` | 4 | -2 | 1 | yes | pass |
| `shelf-import` | 4 | -2 | 1 | yes | fail |
| `shelf-isbn` | 4 | -2 | 1 | yes | pass |
| `ledger-allocate` | 5 | -1 | 1 | yes | pass |
| `ledger-currency` | 5 | -1 | 1 | yes | pass |
| `ledger-semicolon` | 5 | -1 | 1 | yes | pass |
| `shelf-expiry` | 5 | -1 | 1 | yes | pass |
| `shelf-export` | 5 | -1 | 1 | yes | pass |
| `shelf-fees` | 5 | -1 | 1 | yes | pass |
| `shelf-phrase` | 5 | -1 | 1 | yes | pass |
| `shelf-renew` | 5 | -1 | 1 | yes | pass |
| `ledger-close` | 6 | +0 | 1 | yes | pass |
| `ledger-since` | 7 | +1 | 1 | yes | pass |
| `shelf-overdue-cli` | 7 | +1 | 2 | yes | pass |
| `shelf-reserve` | 7 | +1 | 1 | yes | pass |
| `shelf-subjects` | 7 | +1 | 1 | yes | fail |
| `ledger-chart` | 8 | +2 | 1 | yes | pass |
| `ledger-export` | 9 | +3 | 1 | yes | pass |
| `ledger-monthly` | 9 | +3 | 1 | yes | pass |
| `ledger-aging` | 10 | +4 | 1 | yes | pass |
