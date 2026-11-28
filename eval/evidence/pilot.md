# The depth pilot at 61d1b36

On bella, in a clean clone at `61d1b36`, run in a build lane: `python3 eval/run.py --pilot --provider anthropic --auth broker --model claude-sonnet-5-5 --budget-usd 8 --approved pilot:claude-sonnet-5-5@8 --synaps …/synaps --work …`. It used a throwaway Synaps home, runtime directory and daemon. Haseeb approved the pilot only on 2026-11-28: Sonnet 5.5, about $8, with a hard stop at $10. The harness's budget was $8, and a watchdog on the ledger stood ready to stop the run at $9.50. Every record is a pilot's (`mode: pilot`), so it is never B6 data.

## The credential: a disclosed deviation

The pilot ran on Haseeb's Max subscription. The OAuth tokens were vended by the Synaps auth broker (`--auth broker`, run.py's "The pilot's credential"); no API key was involved.
- **Infrastructure, not method.** On OAuth the engine leads every request's `system` with Claude Code's transport identity ("You are Claude Code, Anthropic's official CLI for Claude."). Synaps's identity and its assistant guidance follow (SynapsCLI `0a71ea0d`, `runtime/helpers.rs` 561-589). All 130 requests led with it. It is the same in every run, and in both arms of any later run on the same auth.
- **Spend** is counted and guarded at list price, as for a key, although OAuth isn't billed per call.
- **No credential is in the evidence.** The daemon was given a loopback relay's address and a throwaway token for the run, never the machine's broker token. Every artifact was checked: no machine token, no `sk-ant-` string, no bearer value, and no authorization or API-key header.

**The token-count endpoint works under OAuth.** One probe, `POST /v1/messages/count_tokens` with the identity block first, returned HTTP 200 and `input_tokens: 42`. So on Anthropic the counter is the endpoint, as §2.8 specifies, and the proxy-tokenizer fallback isn't needed.

## Result: the screen fails

**9 of 22** coding tasks reached 6 rounds. The set needs 20, with 2 spares.
- **13 are under depth:** 5 at 4 rounds and 8 at 5.
- **The short ones ran on bash alone.** Each of the 4-round tasks made 3 bash calls: two to look and read, then one that edits and runs the tests in the same command. Only one assistant message in the whole pilot made more than one call. The tasks are shallow for this model; tool batching isn't what kept them short.

Nothing was revised here. Replacing or revising tasks is the next step before the freeze, and is published with it (§2.8).

## Harness checks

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

## What it doesn't measure

The pilot has no counter, calibration, output control or definition control (run.py's docs). So the call's framing allowance and the proxy fit are the full run's.

Under `--auth broker` the harness makes no provider call of its own, and refuses a real run. A full run on OAuth would need the harness's direct calls (the counter's token counts and the forced calls) sent on OAuth. That isn't built.

## Its `pilot.md`

# B5 depth pilot: claude-sonnet-5-5, blocks off, once (never B6 data)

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
