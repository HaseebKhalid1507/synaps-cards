# How the token-count endpoint renders a call in history (B5a round 13)

§2.8's disclosed amendment of round 13 rests on this. Before it, the endpoint calibration (`calibrate.endpoint`) counted
a call's arguments compact (`calibrate.compact`: `,` and `:`, raw Unicode). Since round 13 it counts them as the
endpoint renders them in history (`calibrate.history`: `json.dumps`, `, ` and `: `, non-ASCII escaped).

**How it was measured.** All of it was free: Anthropic's token-count endpoint only, with 0 requests to `/v1/messages`.
It was made on 2026-11-30 at `4d5c4cd`, in a clean clone, through the run's own broker path (account inference2).
`calibrate.endpoint` and `calibrate.endpoint_problems` ran on each model as `run.py` runs them. That is 581 counts per
model: each call's pair, its arguments as text, the receipt, and the three baselines. Then each call's arguments were
counted again as text in other renderings, through the same probe (`calibrate.text_probe`), with each pair's
difference kept as measured. The usage snapshot was read once (HTTP 200). `/v1/models` listed 14 models, and the 12
below were calibrated.

## The 12 models at `4d5c4cd`, and counted as rendered

The frozen bounds are a pair allowance within 0–64 tokens and the calls' framings within an interquartile of 4.

| model | quartiles at `4d5c4cd` (compact) | interquartile | verdict | every call's framing, counted as `json.dumps` | forced `tool_choice` |
|---|---|---|---|---|---|
| `claude-sonnet-5-5` (the run's) | 51 / 62 / 610 | 559 | fails | **46**, interquartile 0 | refused (400): asked in words (`UNFORCED`, round 12) |
| `claude-haiku-5-5` | 51 / 62 / 610 | 559 | fails | 46, interquartile 0 | taken |
| `claude-opus-5-5` | 51 / 62 / 610 | 559 | fails | 46, interquartile 0 | refused (400) |
| `claude-fable-5-2` | 51 / 62 / 610 | 559 | fails | 46, interquartile 0 | refused (400) |
| `claude-sonnet-5` | 49 / 60 / 608 | 559 | fails | 44, interquartile 0 | taken |
| `claude-opus-5` | 49 / 60 / 608 | 559 | fails | 44, interquartile 0 | taken |
| `claude-opus-4-8` | 49 / 60 / 608 | 559 | fails | 44, interquartile 0 | taken |
| `claude-opus-4-7` | 73 / 84 / 632 | 559 | fails (and allowance 84 > 64) | 68, interquartile 0 (68 > 64: still fails) | taken |
| `claude-sonnet-4-6` | 67.25 / 80 / 539 | 471.75 | fails (and allowance 80 > 64) | 58, interquartile 0 | taken |
| `claude-opus-4-6` | 67.25 / 80 / 539 | 471.75 | fails (and allowance 80 > 64) | 58, interquartile 0 | taken |
| `claude-opus-4-5-20251101` | 67.25 / 80 / 539 | 471.75 | fails (and allowance 80 > 64) | 58, interquartile 0 | taken |
| `claude-haiku-4-5-20251001` | 67.25 / 80 / 539 | 471.75 | fails (and allowance 80 > 64) | 58, interquartile 0 | taken |

On every model, each of the 288 calls has the same framing when its arguments are counted as `json.dumps`. Whether a
model takes forced `tool_choice` was read from the count endpoint too. On Sonnet 5.5 its 400 has the same words the
run's `/v1/messages` request got at `cc898ff`.

## Which rendering: Claude Sonnet 5.5, all 288 calls

| arguments counted as | median | quartiles | interquartile | range |
|---|---|---|---|---|
| compact, raw Unicode (`4d5c4cd`'s) | 62 | 51 / 62 / 610 | 559 | 47 – 11,637 |
| `, ` and `: `, raw Unicode | 46 | 46 / 46 / 566 | 520 | 46 – 11,555 |
| compact, non-ASCII escaped | 55 | 50 / 55 / 89 | 39 | 47 – 398 |
| **`, ` and `: `, non-ASCII escaped (`json.dumps`)** | **46** | **46 / 46 / 46** | **0** | **46 – 46** |

The separators and the escaping each explain part of the excess. On ASCII-only calls the excess correlates +0.967 with
the structural `,` and `:`. Over all calls it correlates +0.975 with the non-ASCII characters, about 5.7 tokens each,
since an escaped `é` or emoji is six or twelve characters. Only both changes together leave nothing. Key order, the
whitespace inside strings and escaped newlines need no change: `json.dumps` keeps the keys in their order and the
strings as they are, and it escapes `\n` as `compact` does.

## The output side stays compact

The model writes a call's arguments compact. In the round 12 probe (the output control's 16 paid requests on Sonnet
5.5, $0.117976), each of the 15 samples' reported output was exactly its compact arguments' count plus 39. The 16th
wrote text before its call and was excluded. Counted as `json.dumps`, the same 15 would spread from −916 to 38
(quartiles 18 / 31 / 35). So block-call output, the output control and the ops on dismissed blocks keep `compact`,
and only the pair's input side changes. On Sonnet 5.5 the pair allowance is 46, the call's framing on output 39, and
the result's framing 7.

## In the suite

`eval/tests/fixtures/endpoint_sonnet_5_5.json` holds Sonnet 5.5's recorded numbers, bound to the calibration set's
digest. Those are each pair's difference, each call's arguments counted compact and as `json.dumps`, and the probe's 16
replies. `test_count.EndpointRendering` replays them through `calibrate.endpoint` and `calibrate.output_control`:
- Counted as rendered, every call's framing is 46, and the calibration qualifies.
- Counted compact (`4d5c4cd`'s form), it doesn't: quartiles 51 / 62 / 610.
- The output side is 39 on every sample, so the probe's one exclusion is all that remains of its `why_not`.
- Counted as `json.dumps`, the output samples would spread.

## At the head

The endpoint calibration on `claude-sonnet-5-5` ran in a clean clone at `c0c7fd0`, exactly as `run.py` 331-332 makes
it, through the broker, using the count endpoint only. Every other route was refused: there was no `/v1/messages`, no
usage snapshot and no model list. **It qualifies:** pair allowance 46, quartiles 46 / 46 / 46 (interquartile 0),
range 46 – 46, baselines 1868 three times, 581 counts, and `endpoint_problems` empty. All 288 pair differences are the
ones the round 12 probe counted at `4d5c4cd`, and all 288 argument counts are the diagnosis's `json.dumps` counts. The
tools and the calibration set have the probe's digests. With the probe's output control as recorded put on that
counter, the call's framing is 39, the result's 7, and its `why_not` is only the probe's one exclusion: "1 of the
output control's 16 requests: not one call and nothing else (text: 1), excluded, never framing".
