# The usage endpoint's rate limit, and how often the guard reads it (B5a round 14)

Round 14 changes infrastructure, not the method. The headroom guard (b5/broker.py) now reads the usage
endpoint well under its rate limit, and it waits out the endpoint's refusal instead of stopping. Its rules
for whether a reading has headroom are unchanged. That covers freshness, `MAX_AGE_MS` 5 minutes, the 90%
refusal, the schema and the account. §2.8, the calibration, the counter, the gate, the budget and the task
set are untouched as well.

## What stopped the full run at `dc3154a`

The full run started on 2026-11-30 at 23:37:17 EST. Its calibration qualified, the watchdog's gate let it
through, and it ran 18 runs, 0 to 17, all passing, for $1.092261 in 153 charges. At 23:48:12, before run 18
of 270, it stopped: `account inference2 before run 18 of 270: no usable usage snapshot (HTTP 502)`. The stop
was clean. Its records were kept and its report was written, not eligible because the run stopped.

The guard read the snapshot before every run. These are the run's reads, in seconds from its preflight, taken
from its `headroom.jsonl`:

| check | s | status |
|---|---|---|
| before the run | 0.0 | 200 |
| before the calibration | 7.8 | 200 |
| before runs 0 to 17 | 198.8, 219.9, 241.0, 270.2, 300.2, 327.0, 355.5, 369.5, 389.5, 408.6, 429.4, 463.5, 498.0, 535.4, 574.6, 595.3, 618.2, 636.0 | 200, each with `seven_day` at 2% |
| before run 18 | about 654 | **502** |

Other readers of the same account were active in the same 12 minutes. The launcher's check at 23:36:13
read it once. The user's own Synaps daemon read it once at 23:37:04 for its account selection. The
launcher's preflight at 23:37:17, 0.3 s before the run's, read it once. So the run's 21st read was the
account's 24th in 12 minutes, the first 23 of them answered 200.

**The cause is the endpoint's rate limit, which the broker passes on as a 502:**

- **The mapping.** In SynapsCLI `0a71ea0d`, the engine and broker the run used, a 429 from the usage
  endpoint becomes `UsageError::RateLimited`. Its message is "usage endpoint rate limited (HTTP 429, retry
  after Ns)" (`core/auth/usage.rs` 252-255). `into_broker_error` turns it into `BrokerError::Transport`
  (usage.rs 228), and the broker's `/usage/snapshot` answers any error it doesn't name with HTTP 502
  (`src/cmd/auth_broker.rs` 1173-1187). That gives a body of `{"error": "broker transport error: usage:
  usage endpoint rate limited (HTTP 429, …)"}`.
- **Seen directly the same day.** At 18:35:59 EST, a direct read of the broker's `/usage/snapshot` for
  inference2 answered exactly that: HTTP 502 with `{"error":"broker transport error: usage: usage endpoint
  rate limited (HTTP 429, retry after 300s)"}`. That read was made while round 12's probe was being prepared.
- **The run's own 502.** The guard records only a status, so the run's 502 left no body. The user's daemon,
  a separate process with its own read table and its own log, shows what the endpoint was saying.
  - At 23:54:13 EST, six minutes after the stop, the daemon read inference2 and logged `usage read …
    account=inference2 outcome=failed kind=rate_limited status=429` (`~/.synaps-cli/synaps.log.2026-12-01`,
    04:54:13Z). Its other account, read in the same breath, answered 200.
  - Its next read of inference2, at 00:00:59 EST, answered 200.
  - Its read at 23:37:04, before the run started, also answered 200.
  - During those six minutes nothing else asked the endpoint for inference2. The broker's hold answers a
    read inside it with the held failure and sends nothing (`usage_reads.rs` 9-13 and 221-247). That is also
    why the launcher's read right after the run was a 502.
- **Not the credential.** The run's two tokens were vended at 23:37:25 and 23:40:37, and both expire at
  about 04:06. The broker logged no refresh failure in the window: its journal holds only the token
  issuances.
- **What the logs can't say.** The broker logs no usage read. It sets up no tracing subscriber, and its
  journal has only the `[auth-broker]` lines. The endpoint's limit isn't published, and this run doesn't pin
  it down. The 13 reads in the five minutes to 23:45:36 all passed, and the 21st failed with about as many
  before it. That fits a longer window, or the account's other readers, better than a fixed count in five
  minutes. So the pacing doesn't aim at a number. It reads about once in four minutes, one read in five or
  six of what the run did, and it waits out the limit if the limit comes anyway.

## The pacing (b5/broker.py's "How often")

- **Re-use.** A reading with headroom is re-used, recorded as `reused`, until its `observed_at` is 4 minutes
  old (`REUSE_MS`). That is inside the 5 minutes (`MAX_AGE_MS`) that the guard already accepted as fresh, so
  every run still starts on a reading the unchanged rules call fresh. Before this round that reading was
  about 25 s old. The preflight reads, and so does the check before a real run's calibration, its first paid
  step. A refusal is never re-used, and neither is the reading before it.
- **Waiting.** A reading whose status the endpoint or the broker may lift is waited out. Those statuses are
  429, and the broker's 502, 503 and 504 (`WAITED_ON`).
  - The guard reads again after 60, 120 and 240 s, then every 300 s, for at most 30 minutes in all
    (`BACKOFF_S`, `WAIT_S`). The last wait is cut to the bound, which makes 9 reads.
  - Nothing runs while it waits.
  - The broker's own hold of a failed read (2, 4, 8, then 10 minutes, or a longer `retry-after`) answers
    most of those reads without asking the endpoint.
  - This run's limit lasted more than 6 minutes and less than 13 (above). 30 minutes covers that twice.
- **Fail closed, as before.** These still refuse at once:
  - a usable reading with no headroom;
  - any other unusable answer: an unreadable 200, a 500, a 4xx, or no answer from the relay.
  A reading still unusable at the bound refuses too. The refusal says how long it waited and how many reads
  it made, and the plan stops as before, its records kept.
- **The record.** `headroom.jsonl` marks each reading `reused` (with the check it was read for) or `wait_s`
  (the wait after it). The report's `daemon.headroom` counts the readings recorded (`reads`), the ones read
  from the endpoint (`network`), the ones re-used (`reused`), and the seconds waited (`waited_s`).
  `config.auth.boundary.headroom` names `reuse_s`, `waited_on`, `backoff_s` and `wait_s`.

**On the stopped run's own schedule**, the guard now reads 4 times where it read 21: at 0, 7.8, 270.2 and
535.4 s. It never reads more than 3 times in any five minutes, counting the preflight's and the
calibration's (test_broker.py, `Pacing.test_the_full_runs_schedule_reads_four_times_not_twenty_one`). A whole
run of 270 runs at the observed pace takes about two hours, and the guard would read about 32 times in it,
not about 272.

**A disclosed change of behaviour.** A run may now start on a reading up to 4 minutes old rather than about
25 s old. In 4 minutes at this pace about ten runs start, costing about $0.60, against a 7-day window at 2%
and a refusal at 90%.

**A broker's broken answer is waited out too.** The relay answers anything the broker does wrong (unreachable,
cut short, a redirect) with its own 502, and that 502 is now waited out rather than refused at once. It still
refuses at the bound.

## The tests

There are 13 new tests: `test_broker.Pacing` (10) and three in `test_harness.Pilot`. On `dc3154a`'s guard,
given round 14's names and arguments and nothing else, 10 of the 13 fail.

- **7 fail on their assertions.** Each young reading is read again, the schedule makes 21 reads, the pilot
  stops after its first run, and the refusals carry no wait.
- **3 fail on the incident itself.** Two raise `NoHeadroom` at the first 429 or 502. The third finds no
  reading marked `reused`.
- **3 pass on the old code by design.** They pin what the old guard already did: the constants, the
  calibration's fresh read, and never re-using a refusal.

Four earlier tests now switch the new pacing off, because they test what a refusal mid-run leaves rather than
how often the guard reads:

- `Headroom.test_the_guard_records_each_reading_nonsecret_and_refuses`, with `REUSE_MS` 0;
- the pilot's late-refusal test, with `REUSE_MS` 0;
- `FinalCounts`'s runs, with `REUSE_MS` 0 and `WAIT_S` 0, which covers its cut-short preflight.

Their assertions are unchanged. The suite never waits for real: `tests/fakes.py` gives the guard a `sleep`
that fails at once, so a mutation that waits where it shouldn't fails quickly instead of hanging the pass.
