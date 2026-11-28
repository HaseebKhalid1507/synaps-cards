# The blocks corpus (`blocks/1`, and `blocks/2` in `top.json`)

The contract of `cards_spec::block` (B1, `docs/blocks.md` v1.3), as data.
`crates/cards-spec/tests/blocks.rs` checks every case against the crate's
public API. CI runs it in both of serde_json's map orders (`preserve_order`
on and off), so every byte pinned here is the same in both.

**Who writes what.** `scripts/oracle_blocks.py`, a second implementation in
Python, writes every golden: normalized ops, digests, results, generations,
tags, edit texts, a message's body and notice lines, and all of
`limits.json`. A refusal's text is written by hand. `scripts/oracle.py`
runs both oracles; `--check` (a CI step) fails if any golden is stale.
After changing a case, run `python3 scripts/oracle.py` to fill it.

Every case has an `about`. A case from one of the design's examples has a
`section` too (§1.1–§1.6, §2.1, §3.3, §3.5, §3.6), and a test checks that
every normative section is present (round 2 L2).

## `valid.json` and `invalid.json`

A `cards_block` call's input (`input`, `{"ops":[…]}`), and then either:

- `normalized`: the batch as `parse_call` normalizes it (keys in schema
  order, maps in byte order, defaults filled, empty optional strings absent,
  strings sanitized, numbers canonical), `digest` (the first 16 hex digits
  of SHA-256 over it, compact) and `result` (`ok N ops (blocks/1 #…)`); or
- `error`: the refusal, `path: message`, without the `cards_block: ` the
  extension puts in front.

Every op and every agent kind has valid and invalid cases. Two valid cases
spell one batch two ways, so they share a digest.

## `limits.json`

Each numeric bound twice: at N, accepted, then N+1, refused, with its
refusal. Bounds on bytes (a call's 8 KiB, each kind's body cap) are hit
exactly: the oracle sizes the strings, with 1- to 4-byte characters. The
bulkiest accepted cases keep their digest only, which still pins their
bytes.

## `top.json` (B7, `blocks/2`)

`blocks/2` is `blocks/1` and `at:"top"` (§1.1, §6.4): one note or status
pinned in the top strip, by a `put` or a `move`. Each case is a call
(`input`) read under `blocks/2`, with `normalized`, `digest` and `result`,
or its `error`, as in `valid.json` and `invalid.json`; and `blocks_1`, the
refusal `blocks/1` gives instead, wherever the two differ. A case without
`blocks_1` reads the same in both catalogs.

- **Normalized,** a top op has `"at":"top"` where `at` goes, and no
  `target` or `slot`.
- **The result names the lowest catalog the call is in:** `blocks/2` with a
  top op, `blocks/1` without, so a desk that knows only `blocks/1` binds
  every call it can draw, and reads the rest as plain rows (§1.6).
- **`blocks/1` is unchanged:** every case in the other files reads the same
  under `blocks/2`, but one: `invalid.json`'s `§1.1: at:"top" is blocks/2's`,
  a note put on top, which `blocks/2` accepts. (Its other new refusals, an
  `at` that is another string and a `target` of `"top"`, are here.)

## `tags.json`

A conversation's first message, then the generation (SHA-256 over its
`role` and `content`, keys sorted, `_synaps_*` keys left out, at every
level) and an incarnation tag (`blocks/1`, the generation, the id, the
creation number, the tool id and the op index, NUL-separated; the first 32
hex digits of its SHA-256), each with its preimage.

## `edits.json`

An edit message (§3.3) built from its parts: `id`, `base`, `of`, the
user's `parts`, the title and the summary pieces. `text` is the message;
`design` is the design's own text, where the case is one of its examples.
Each case reads back to its edit.

## `look_alikes.json`

Texts that are, or nearly are, an edit. `edit` is what `message::parse`
reads, or `null`. Line 2 is read for what it says: another JSON spelling
of the same patch (key order, spaces, escapes) is the same edit, while a
control character, a missing `of` or a path that isn't the user's is not.

## `notices.json`

A user's text, then what `message::split` reads: `body`, the notice
`lines` (0 to 2, one per kind) and the ids `named_twice` (which apply
neither). Includes the bounds (8 ids, versions 1 to 999,999,999), the
wrappers that must stay whole (`<event>`, a compaction summary, an
extension's saved block) and cut, spaced and look-alike lines.

## `b5-baseline/` (frozen, not generated)

What the agent sees at 5e1f872, the commit B5's measurement is calibrated
against, captured there byte for byte: `description.md`,
`description-block.md`, `schema.json` and `schema-blocks.json` as that
commit has them; `initialize.json`, its `initialize` result with blocks off
and on; and `outputs.json`, `cards_block`'s answer to every call of the
corpus (5e1f872's `valid`, `invalid` and `limits`, then `top.json`'s calls,
which `blocks/1` refuses or answers). No oracle writes them.
`crates/cards-ext/tests/baseline.rs` drives the built extension against
them under every setting that leaves `blocks/2` off, and runs unchanged at
5e1f872 itself. A test that fails here is a change to what B5 measured:
move the baseline only in a reviewed PR that says so (after B5b's tuning,
say), never to make a test pass.
