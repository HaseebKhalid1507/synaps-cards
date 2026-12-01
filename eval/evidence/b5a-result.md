# The full run at 33ebb46: not eligible

B5a's one full run, the attempt Shady approved in review #14 round 14. It ran to the end and is kept as it ran: no re-run, no re-scoring, and no threshold or prompt changed after it. **The gate is not eligible:** 4 of the 8 gate rows fail, the set's shape doesn't hold, and the notice probes never ran. The facts come first. The interpretation is labelled as such, and so is what the result means for the default.

## How it ran

- **Where:** avante, in a clean clone at `33ebb46`, through the launcher `arun-b5a real` (outside the repo, round 14) in one of avante's build lanes. Started 2026-12-01 06:14 EST, ended 07:58; 6,250 s.
- **What:** `eval/run.py`, real mode. Claude Sonnet 5.5 (`claude-sonnet-5-5`) on the Synaps auth broker's OAuth (account `inference2`; the disclosed deviation in the report below). 3 repeats, blocks on and off, interleaved. Task set `99d13b7a031f`. Engine `synaps 0.12.0`, SHA-256 `7e16310215d3…`. Desk: synaps-desk `febc554` (D6b + D8). Experiment `67bb82ea5305…`.
- **Calibration:** the token-count endpoint. Every probe pair's framing was 46, so the interquartile range was 0. The output control's 16 samples were all exactly 39, the call's framing. So the counter can flip the default. The watchdog's gate passed at 06:18:20.
- **Spend: $11.307091 at list price in 1,615 charges.**
  - The runs: 1,599 responses, $11.189216.
  - The output control: 16 responses, $0.117836.
  - The count endpoint's 581 requests cost nothing.
  - Running total: the two probes and the stopped attempt at `dc3154a` brought it to $1.328073 before this run; now **$12.635164 of the $80**.
  - Tokens: 38,431 uncached input, 669,359 output, 14,976,042 cache read and 1,215,614 cache write.
  - Largest single response: $0.050387. No stop was needed.
- **Harness checks:**
  - **Runs:** all 270 ran (45 tasks × 2 arms × 3), with none left unrun. One experiment id and `mode: real` on every record.
  - **Turns:** 404 user-initiated (201 on, 203 off), none started by an event.
  - **Requests:** all 1,599 went to `/v1/messages`, and every one returned HTTP 200.
  - **Single-agent:** the daemon's 8 delegation tools were disabled, and no run is flagged.
  - **Headroom (round 14's pacing):** 272 checks, of which 26 read the network and 246 re-used a reading. 0 s spent waiting. The 7-day window went from 12% to 14%. Through the relay: 2 token fetches and 26 usage reads, all 200.
  - **Shutdown:** the daemon stopped cleanly (exit 0), left no runtime directory and had no teardown failure. Its log is empty.
  - **Interactions:** all 24 the report lists happened as planned (15 card answers, 9 hand-backs).

## The result

| Row | Gate (§2.8) | Got, pooled | Repeats passing | Pass |
|---|---|---|---|---|
| Block-call output per turn | median ≤ 500, p90 ≤ 900 | median 606, p90 1,203, over the 12 turns with a call (189 on-arm turns had none) | 2 | **no** |
| Block-call output per round | median ≤ 65 | median 408, over 18 rounds | none | **no** |
| Closing rounds | ≤ 1 in every turn, and in ≤ 40% of turns | at most 3 in a turn; in 4.5% of 201 turns | 2 | **no** |
| The definition | ≤ 1,000 input tokens | 1,519 | (one control) | **no** |
| Output per turn, on − off | median ≤ +300 | median 0.0 over 45 tasks | 1, 2, 3 | yes |
| Repairs and re-puts | ≤ 1 per 10 turns | 3 repairs and 0 re-puts in 201 turns | 1, 2, 3 | yes |
| Skipped ops | ≤ 5% of ops | 0 of 13 | 1, 2, 3 | yes |
| Task outcome | none worse with blocks | 270 judged, none worse | 1, 2, 3 | yes |

**The set's shape, blocks off, doesn't hold:**

| Bucket | Needs | Played |
|---|---|---|
| Coding, ≥ 6 rounds | ≥ 20 | 21 of 22 (`ledger-export` at 4, 9, 4 is reported apart) |
| Short, 1–2 rounds | ≥ 10 | **3 of 10** |
| No tool call | ≥ 5 | 5 of 5 |
| Interactive | ≥ 5 | 8 of 8 |

**The notice probes didn't run.** Four tasks dismiss the first live block after round 3, and eligibility needs that notice to reach the agent in 2 of 3 on-runs of each. In all 12 of those on-runs the dismissal was skipped: "no live block". Nothing was clicked, sent or delivered.

**Verdict:** the rows don't all pass and the set's shape doesn't hold, so the gate is **not eligible**. It isn't eligible for B6 either.

## Diagnosis: the facts

1. **Every block call came from a prompt that asked for one.** 12 of the 201 on-arm turns called `cards_block`, all of them in the 3 hand-back tasks. Their on-arm prompts name the block: "in a plan block", "as a proposed diff block", "as a note block". The other 42 tasks made no block call in any of their 126 on-runs, and that includes all 22 coding tasks. So the three attributed rows (per turn, per round, closing) rest on 3 tasks and 9 runs:

   | Task | Repeat, turn | Rounds with a call: output | Refused |
   |---|---|---|---|
   | `ledger-handback-diff` | 1, 2, 3 (turn 1) | the diff's put: 722; 763; 670 | 0 |
   | `ledger-handback-note` | 1 (turn 1) | the note's put: 656, 547 | 1 |
   | `ledger-handback-note` | 2, 3 (turn 1) | the note's put: 539; 542 | 0 |
   | `shelf-handback-plan` | 1 (turn 1) | the plan's put: 411, 416, 405 | 2 |
   | `shelf-handback-plan` | 2 (turn 1) | the plan's put: 387 | 0 |
   | `shelf-handback-plan` | 3 (turn 1) | the plan's put: 379, 368, 358 | 2 |
   | `shelf-handback-plan` | 1, 2, 3 (turn 2, after the hand-back) | ticks: 116; 75 and 130; 117 | 0 |

2. **Per round, nothing came in at or under 65.**
   - **The puts the prompts asked for** run from 358 to 763.
   - **The ticks after the hand-back** run from 75 to 130.
   - **The cheapest call of the run** was a one-step tick, `{"ops":[{"id":"plan","op":"patch","state":{"explore":"doing"}}]}`. It counted 75: 36 for its arguments and 39 for the call's framing.
   - **Where the 65 came from:** §2.8 takes it from §2.7's budget, which puts a call's framing at "~8". On Sonnet 5.5 the output control measured 39, in all 16 samples.
3. **Per turn, the turns run from 116 to 1,232.** The three above the p90 limit (1,105, 1,203 and 1,232) are the three turns with refused puts, each re-sent whole. The 9 turns without a refusal run from 116 to 763. This only says where the row's values come from. The row stands as reported.
4. **The closing rounds trace back to caps the tool never declares.**
   - **The count:** 9 turns had 14 block-only rounds, and all 14 were closing.
   - **Within the limit:** 6 turns had one, where the prompt asked for the block and then told the model to wait.
   - **Over the limit:** 3 turns had 3, 3 and 2. Those turns hold all 5 refusals:
     - **`shelf-handback-plan`, repeats 1 and 3:** a step's label was over 100 characters. The refusal said "put the rest in its note". The model did, the note went over its own cap of 80, and the third put passed.
     - **`ledger-handback-note`, repeat 1:** the note's text was 1,508 characters, over 1,500, and the refusal said "split it over notes". The second put passed.
   - **What the definition declares:** the schema gives `maxLength` only for `title`, `summary` and `why` (80 each). A step's label (100), a step's note (80) and a note's text (1,500) appear in neither the schema nor the description, and `body` is an untyped object.
5. **The definition is 1,519 tokens**, counted with `cards_block` declared. Nothing else differed between the two prefixes (`else_differs` is empty). The description is 1,858 bytes (331 words), and the schema is 1,738 bytes as compact JSON. §2.7 estimated about 885 tokens.
6. **The short tasks run long, and almost every time.** The shape is counted blocks off, where `cards_block` isn't offered. The 7 short tasks that missed took 3 to 5 rounds blocks off, with 1 to 5 tool calls each: the model reads before it answers. 6 of the 7 missed in all three repeats, and `shelf-q-fine` in 2 of 3.

   | Short task | Rounds blocks off, repeats 1–3 |
   |---|---|
   | `ledger-q-columns`, `ledger-q-split` | 3, 3, 3 |
   | `ledger-q-kinds` | 4, 4, 3 |
   | `ledger-q-tests`, `shelf-q-tests` | 4, 4, 4 |
   | `shelf-q-fine` | 3, 2, 3 |
   | `shelf-q-limit` | 5, 3, 5 |
   | `ledger-q-debit`, `shelf-q-book` (held) | 2, 2, 2 |
   | `shelf-q-days` (held) | 2, 2, 3 |

   The depth pilot screened only the coding tasks, so the short ones had never run on this model.
7. **The notice probes had no block to dismiss.** The four tasks with a dismissal are coding tasks: `ledger-close`, `ledger-since`, `shelf-overdue-cli` and `shelf-reserve`. In their 12 on-runs the model opened no block, so D6b's notice path never ran on the real model. Shady's round 14 review raised this risk from the stopped attempt's records: "it may finish without enough notice coverage".
8. **The rows that passed:**
   - **On − off output:** median 0.0 pooled. It was −59 on the long tasks, which used no block in either arm.
   - **Repairs:** 3, all of them repairs of the refusals above.
   - **Skipped ops:** none of the 13.
   - **Task outcome:** no task did worse with blocks. 123 of the 135 on-runs passed their judge, against 119 of 135 off.
   - **Four tasks failed in all six runs, in both arms.** In each one's first off-run:
     - `nt-isbn` gave the right digit with its working, where the check wants the bare answer;
     - `shelf-q-book` gave an absolute path;
     - `ledger-handback-diff` and `shelf-renew` failed their tests.

     The row compares the two arms, so these failures don't move it.

## Diagnosis: an interpretation

Which reading fits each failing row: blocks cost too much, the run didn't get enough block use to judge, or the task set doesn't suit Sonnet 5.5.

- **The definition: blocks cost too much.** It is fixed and measured without any use. It is 52% over the gate and 72% over §2.7's estimate. Every on-arm request carries it, and in this run it bought block use in 12 of 201 turns. It is the row §2.8's "B5 tunes the description" is for.
- **Per round: mostly not enough of the use the gate prices, plus a per-call cost §2.7 didn't foresee.**
  - **What the gate prices:** the 65 budgets the progress calls of a coding turn (§2.7's ticks and patches), and this run has none in a coding turn.
  - **What set the median instead:** a put of something the user asked for (a diff, a note, a plan).
  - **But the run's own progress calls miss too.** Its few ticks (75–130) are also over 65, and 39 tokens of each is framing.
  - **So:** the run can't say what blocks cost per round in ordinary work. What it does show points over the gate on this model.
- **Per turn: not enough use to judge, and the tool's refusals push it up.** It rests on 12 turns from one bucket, all of them prompted, and the turns past the p90 limit are the refusal turns.
- **Closing rounds: the tool's contract, not chatter.** Every turn over the limit comes from a refused put over a cap the definition doesn't state, and in two of them the refusal's own advice led there. The share (4.5%) is far under 40%.
- **The shape: the task set doesn't suit Sonnet 5.5,** in its short bucket only. The shape is measured blocks off, so no change to the description can move it.
- **The notice probes: not enough block use.** They need a block the model opens without being asked, and it opened none.

**Overall:** with this description, Sonnet 5.5 used blocks only when the user named one. So the run measured blocks' fixed cost (the definition) well, but measured their running cost on 9 prompted runs, not on ordinary work.

## What it means for the default

The method settles the first three points:
- **The default stays off.** B6 ships only if every row holds on an eligible report (§2.8). This report isn't eligible, and 4 of its 8 rows fail.
- **What §2.8 says to do next:** for a failed gate, "B5 tunes the description and measures again, on the same frozen set", and "if it still fails, the default stays off, and Haseeb gets the report". This is B5a's report, and Shady's ruling keeps it as it ran.
- **On this model, a B5b on the same frozen set can't be eligible, whatever the description says.** The short bucket is counted blocks off, and 6 of its 7 misses missed in every repeat. Only a change in the model's own behaviour with blocks off would move it.

**Options for B5b and B6** (none of them decided, and none needs a run now):
1. **Stop at B5a.** The default stays off and blocks stay opt-in. This report goes to Haseeb, with nothing more spent.
2. **B5b as §2.8 writes it: tune, then measure again on the same set and model.** The definition is 1,519 tokens against a gate of 1,000 and a target of 800. Declare the caps in the schema. Fix the label refusal's advice, which points to a field with a lower cap. This measures the tuned tool, but it can't be eligible on Sonnet 5.5 (the shape), so it can't flip the default.
3. **B5b on another model,** one that plays the short tasks in 1 to 2 rounds blocks off. The set stays frozen. Screening the short bucket on that model first would be a new exception to §2.8, like the depth pilot, ratified before any data.
4. **A new experiment, labelled as one and not comparable with this run.** It would need:
   - short tasks screened or rewritten;
   - enough block use for the attributed rows: for example, a minimum number of block turns in coding tasks, or tasks where a block comes naturally without being named;
   - notice probes that don't depend on a block nobody asked for.

   Shady's ruling bars these changes for this result. They would be a new set and a new freeze.
5. **Gate amendments, disclosed, before any new data.** The per-round 65 assumed about 8 tokens of framing per call, and Sonnet 5.5's is 39. Whether 65 stays is a decision about the method, not a re-score of this run.
6. **For B6, whichever option is taken:** every request pays for the definition, whether blocks are used or not. If the model keeps using blocks only when asked, a tool on by default costs about 1.5k prefix tokens for little use. Declaring it only when it's needed is a design option for B3 and B6; this run didn't measure it.

## Where the files are

They are not committed. `records.jsonl` is 113 MB, over GitHub's 100 MB limit, and no earlier evidence committed raw records either. They live on avante, in `~/Jawz/workspace/synaps-cards/builds/full-33ebb46-20261201T061428/`, which the launcher copied from the run's `~/.cache/b5a-run/real-20261201T061428/work/` (the two copies are identical):

| File | Bytes | SHA-256 |
|---|---|---|
| `report.md` | 11,180 | `999c0433fa3cc5819504e2beeef87f65654600c2b081e430cbb625cfef7c1b25` |
| `report.json` | 479,356 | `3a40ba1d9f73341b4efb2a9b2c7464044afb7f27eda1ac2197cbe2c1a8e17ca9` |
| `records.jsonl` | 113,252,258 | `397f777faaf483c8cde754d841a288b86b648a99792c4e097aa844101efc2463` |
| `paid.jsonl` | 279,232 | `76e36457437fed1f8499c959056ab5904ec74dbd0852659a4f189a709cd15548` |
| `calibration.json` | 25,775 | `2df83c5a61bd3a014d943d92d38570eca043a85a191488cdb203095bcb50220e` |
| `definition.json` | 36 | `9564525dff3cc370cd413cec2a64e73c6495b17b691b4584047c9f5865bbd523` |
| `headroom.jsonl` | 56,540 | `2b603ffeadc26944d535779c68df13ff90cbe32f34ac81670b681eb3fd247eb1` |
| `watchdog.log` | 76,312 | `76faee4e6f69f42a0124c9447e58ff9a7d6eb3e243fd006a08dfde52c70ff5f6` |
| `daemon.log` | 0 | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

## Its `report.md`

Exactly as `report.py` wrote it, apart from its heading, demoted two levels to sit under this one (as `pilot.md` demotes its own):


### B5 report: real run, claude-sonnet-5-5

Head `33ebb46`, task set `99d13b7a031f`, 404 user-initiated turns, counter **endpoint**.

**Disclosed deviation** (OAuth, vended by a Synaps auth broker, the harness's own calls too, account `inference2`): infrastructure, not method: on OAuth the engine leads every request's system with Claude Code's transport identity, then Synaps's identity and its assistant guidance, the same in every run and both arms; the harness's own calls (the calibration, the counter, the output and definition controls) lead with the same identity block, once (the definition control's is the engine's own: it counts the engine's first request as sent), and every count is a difference of two requests that both carry it; spend is at list price, though OAuth isn't billed per call.

| Row | Kind | Pooled | Repeats passing | Pass |
|---|---|---|---|---|
| block_output_per_turn | attributed | `{"median": 606.0, "p90": 1203.0, "turns": 12, "turns_without_calls": 189}` | [2] | **no** |
| block_output_per_round | attributed | `{"median": 408.0, "rounds": 18}` | [] | **no** |
| closing_rounds | classified | `{"max": 3, "share": 0.04477611940298507, "turns": 201}` | [2] | **no** |
| definition | fixed-prefix control | `{"tokens": 1519}` | [] | **no** |
| output_on_minus_off | reported | `{"median": 0.0, "tasks": 45, "unmatched_turns": [["shelf-reserve", 1], ["shelf-reserve", 3]]}` | [1, 2, 3] | yes |
| repairs_and_reputs | counted | `{"repairs": 3, "reputs": 0, "turns": 201}` | [1, 2, 3] | yes |
| skipped_ops | counted | `{"ops": 13, "share": 0.0, "skipped": 0}` | [1, 2, 3] | yes |
| task_outcome | judged | `{"judged": 270, "worse_with_blocks": []}` | [1, 2, 3] | yes |

The set's shape, blocks off: **does not hold**: coding 21 of 22 (≥ 6 rounds; ≥ 20), short: `ledger-export`, short 3 of 10 (1–2 rounds; ≥ 10), short: `ledger-q-columns`, `ledger-q-kinds`, `ledger-q-split`, `ledger-q-tests`, `shelf-q-fine`, `shelf-q-limit`, `shelf-q-tests`, no_tool 5 of 5 (no tool call; ≥ 5), interactive 8 of 8 (the user's answer or hand-back sent; ≥ 5).
Coding tasks under 6 rounds blocks off, reported apart, not long: `ledger-export` (4, 9, 4).
Gate rows: **not every row passes** (pooled and in 2 of 3 repeats).
Eligible for B6: **no**: the set's shape doesn't hold; the notice probe didn't reach the agent in 2 of 3 on-runs: ledger-close, ledger-since, shelf-overdue-cli, shelf-reserve.
Gate: **not eligible**.

Also reported: `{"block_only_rounds": {"closing": 14, "rounds": 14, "turns": 201, "turns_with": 9}, "by_bucket": {"coding_under_6": {"rows": {"block_output_per_round": {"median": null, "rounds": 0}, "block_output_per_turn": {"median": null, "p90": null, "turns": 0, "turns_without_calls": 3}, "closing_rounds": {"max": 0, "share": 0.0, "turns": 3}, "output_on_minus_off": {"median": 14.0, "tasks": 1, "unmatched_turns": []}, "repairs_and_reputs": {"repairs": 0, "reputs": 0, "turns": 3}, "skipped_ops": {"ops": 0, "share": null, "skipped": 0}, "task_outcome": {"judged": 6, "worse_with_blocks": []}}, "tasks": ["ledger-export"]}, "interactive": {"rows": {"block_output_per_round": {"median": 408.0, "rounds": 18}, "block_output_per_turn": {"median": 606.0, "p90": 1203.0, "turns": 12, "turns_without_calls": 36}, "closing_rounds": {"max": 3, "share": 0.1875, "turns": 48}, "output_on_minus_off": {"median": -25.166666666666686, "tasks": 8, "unmatched_turns": []}, "repairs_and_reputs": {"repairs": 3, "reputs": 0, "turns": 48}, "skipped_ops": {"ops": 13, "share": 0.0, "skipped": 0}, "task_outcome": {"judged": 48, "worse_with_blocks": []}}, "tasks": ["ledger-card-header", "ledger-card-negative", "ledger-card-zero", "ledger-handback-diff", "ledger-handback-note", "shelf-card-period", "shelf-card-prefix", "shelf-handback-plan"]}, "long": {"rows": {"block_output_per_round": {"median": null, "rounds": 0}, "block_output_per_turn": {"median": null, "p90": null, "turns": 0, "turns_without_calls": 105}, "closing_rounds": {"max": 0, "share": 0.0, "turns": 105}, "output_on_minus_off": {"median": -59.0, "tasks": 21, "unmatched_turns": [["shelf-reserve", 1], ["shelf-reserve", 3]]}, "repairs_and_reputs": {"repairs": 0, "reputs": 0, "turns": 105}, "skipped_ops": {"ops": 0, "share": null, "skipped": 0}, "task_outcome": {"judged": 126, "worse_with_blocks": []}}, "tasks": ["ledger-aging", "ledger-allocate", "ledger-budget", "ledger-chart", "ledger-close", "ledger-currency", "ledger-dupes", "ledger-monthly", "ledger-semicolon", "ledger-since", "shelf-expiry", "shelf-export", "shelf-fees", "shelf-fines", "shelf-import", "shelf-isbn", "shelf-overdue-cli", "shelf-phrase", "shelf-renew", "shelf-reserve", "shelf-subjects"]}, "no_tool": {"rows": {"block_output_per_round": {"median": null, "rounds": 0}, "block_output_per_turn": {"median": null, "p90": null, "turns": 0, "turns_without_calls": 15}, "closing_rounds": {"max": 0, "share": 0.0, "turns": 15}, "output_on_minus_off": {"median": 0.0, "tasks": 5, "unmatched_turns": []}, "repairs_and_reputs": {"repairs": 0, "reputs": 0, "turns": 15}, "skipped_ops": {"ops": 0, "share": null, "skipped": 0}, "task_outcome": {"judged": 30, "worse_with_blocks": []}}, "tasks": ["nt-days", "nt-double-entry", "nt-half-even", "nt-isbn", "nt-sort"]}, "short": {"rows": {"block_output_per_round": {"median": null, "rounds": 0}, "block_output_per_turn": {"median": null, "p90": null, "turns": 0, "turns_without_calls": 30}, "closing_rounds": {"max": 0, "share": 0.0, "turns": 30}, "output_on_minus_off": {"median": 2.1666666666666714, "tasks": 10, "unmatched_turns": []}, "repairs_and_reputs": {"repairs": 0, "reputs": 0, "turns": 30}, "skipped_ops": {"ops": 0, "share": null, "skipped": 0}, "task_outcome": {"judged": 60, "worse_with_blocks": []}}, "tasks": ["ledger-q-columns", "ledger-q-debit", "ledger-q-kinds", "ledger-q-split", "ledger-q-tests", "shelf-q-book", "shelf-q-days", "shelf-q-fine", "shelf-q-limit", "shelf-q-tests"]}}, "closing_input": 131800, "interaction_failures": [], "interactions": [{"happened": {"answer": 1, "hand_back": 0}, "missed": [], "repeat": 1, "task": "ledger-card-negative", "want": {"answer": 1, "hand_back": 0}}, {"happened": {"answer": 1, "hand_back": 0}, "missed": [], "repeat": 1, "task": "shelf-card-period", "want": {"answer": 1, "hand_back": 0}}, {"happened": {"answer": 1, "hand_back": 0}, "missed": [], "repeat": 1, "task": "ledger-card-header", "want": {"answer": 1, "hand_back": 0}}, {"happened": {"answer": 1, "hand_back": 0}, "missed": [], "repeat": 1, "task": "shelf-card-prefix", "want": {"answer": 1, "hand_back": 0}}, {"happened": {"answer": 1, "hand_back": 0}, "missed": [], "repeat": 1, "task": "ledger-card-zero", "want": {"answer": 1, "hand_back": 0}}, {"happened": {"answer": 0, "hand_back": 1}, "missed": [], "repeat": 1, "task": "shelf-handback-plan", "want": {"answer": 0, "hand_back": 1}}, {"happened": {"answer": 0, "hand_back": 1}, "missed": [], "repeat": 1, "task": "ledger-handback-diff", "want": {"answer": 0, "hand_back": 1}}, {"happened": {"answer": 0, "hand_back": 1}, "missed": [], "repeat": 1, "task": "ledger-handback-note", "want": {"answer": 0, "hand_back": 1}}, {"happened": {"answer": 1, "hand_back": 0}, "missed": [], "repeat": 2, "task": "ledger-card-negative", "want": {"answer": 1, "hand_back": 0}}, {"happened": {"answer": 1, "hand_back": 0}, "missed": [], "repeat": 2, "task": "shelf-card-period", "want": {"answer": 1, "hand_back": 0}}, {"happened": {"answer": 1, "hand_back": 0}, "missed": [], "repeat": 2, "task": "ledger-card-header", "want": {"answer": 1, "hand_back": 0}}, {"happened": {"answer": 1, "hand_back": 0}, "missed": [], "repeat": 2, "task": "shelf-card-prefix", "want": {"answer": 1, "hand_back": 0}}, {"happened": {"answer": 1, "hand_back": 0}, "missed": [], "repeat": 2, "task": "ledger-card-zero", "want": {"answer": 1, "hand_back": 0}}, {"happened": {"answer": 0, "hand_back": 1}, "missed": [], "repeat": 2, "task": "shelf-handback-plan", "want": {"answer": 0, "hand_back": 1}}, {"happened": {"answer": 0, "hand_back": 1}, "missed": [], "repeat": 2, "task": "ledger-handback-diff", "want": {"answer": 0, "hand_back": 1}}, {"happened": {"answer": 0, "hand_back": 1}, "missed": [], "repeat": 2, "task": "ledger-handback-note", "want": {"answer": 0, "hand_back": 1}}, {"happened": {"answer": 1, "hand_back": 0}, "missed": [], "repeat": 3, "task": "ledger-card-negative", "want": {"answer": 1, "hand_back": 0}}, {"happened": {"answer": 1, "hand_back": 0}, "missed": [], "repeat": 3, "task": "shelf-card-period", "want": {"answer": 1, "hand_back": 0}}, {"happened": {"answer": 1, "hand_back": 0}, "missed": [], "repeat": 3, "task": "ledger-card-header", "want": {"answer": 1, "hand_back": 0}}, {"happened": {"answer": 1, "hand_back": 0}, "missed": [], "repeat": 3, "task": "shelf-card-prefix", "want": {"answer": 1, "hand_back": 0}}, {"happened": {"answer": 1, "hand_back": 0}, "missed": [], "repeat": 3, "task": "ledger-card-zero", "want": {"answer": 1, "hand_back": 0}}, {"happened": {"answer": 0, "hand_back": 1}, "missed": [], "repeat": 3, "task": "shelf-handback-plan", "want": {"answer": 0, "hand_back": 1}}, {"happened": {"answer": 0, "hand_back": 1}, "missed": [], "repeat": 3, "task": "ledger-handback-diff", "want": {"answer": 0, "hand_back": 1}}, {"happened": {"answer": 0, "hand_back": 1}, "missed": [], "repeat": 3, "task": "ledger-handback-note", "want": {"answer": 0, "hand_back": 1}}], "notice_probes": {"ledger-close": {"clicked": 0, "delivered": 0, "lost": 0, "refused": 0, "runs": 3, "sent": 0, "skipped": 3}, "ledger-since": {"clicked": 0, "delivered": 0, "lost": 0, "refused": 0, "runs": 3, "sent": 0, "skipped": 3}, "shelf-overdue-cli": {"clicked": 0, "delivered": 0, "lost": 0, "refused": 0, "runs": 3, "sent": 0, "skipped": 3}, "shelf-reserve": {"clicked": 0, "delivered": 0, "lost": 0, "refused": 0, "runs": 3, "sent": 0, "skipped": 3}}, "notices_delivered": 0, "partly_skipped_ops": 0, "refusals": 5, "repairs": 3, "reputs": 0, "request_latency_per_round": {"off": {"median": 1.586, "p90": 7.745, "requests": 794}, "on": {"median": 1.798, "p90": 7.442, "requests": 805}}, "result_framing_input": 196.0, "result_input": 1019.0, "skipped_by_reason": {}, "skipped_paths_by_reason": {}, "tools_offered": {"off": ["activate_tools", "bash", "cards_ui", "edit", "find", "grep", "load_skill", "ls", "memory_fetch", "memory_forget", "memory_search", "memory_store", "multi_edit", "read", "search_skills", "search_tools", "shell_end", "shell_send", "shell_start", "write"], "on": ["activate_tools", "bash", "cards_block", "cards_ui", "edit", "find", "grep", "load_skill", "ls", "memory_fetch", "memory_forget", "memory_search", "memory_store", "multi_edit", "read", "search_skills", "search_tools", "shell_end", "shell_send", "shell_start", "write"]}, "unseen_ops": 0, "unseen_tokens": 0.0, "wire_interval_per_round": {"off": {"median": 0.445, "p90": 6.976, "rounds": 794}, "on": {"median": 0.441, "p90": 6.473, "rounds": 805}}, "worker_usage_per_arm": {"off": {"cache_creation_input_tokens": 0, "cache_read_input_tokens": 0, "input_tokens": 0, "output_tokens": 0}, "on": {"cache_creation_input_tokens": 0, "cache_read_input_tokens": 0, "input_tokens": 0, "output_tokens": 0}}}`

