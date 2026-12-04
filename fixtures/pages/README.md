# The pages corpus (`pages/1`)

The contract of `cards_spec::page` (R1a, `docs/pages.md`), as data.
`crates/cards-spec/tests/pages_corpus.rs` checks every case against the
crate's public API; `tests/pages.rs` holds the properties. CI runs both in
serde_json's two map orders (`preserve_order` on and off), so every byte
pinned here is the same in both.

`{"$repeat": x, "n": n}` anywhere in a case is `x` n times: a string's
text, or a list's elements. It keeps the long cases readable.

## `refusals.json`: every refusal with its followed case

Each case is a call that is `refused`, with its refusal (`error`, the text
after `cards_page: `), and the same call with the advice `followed`, which
is accepted (§5.3, "Advice that works"). `setup` calls make the page first;
a call with no `page` goes to that page, and `"BASE"` is its version. A
`record` case edits the setup page's record (a JSON pointer and a value)
and reads it back: refused as edited, and read as it was. `offer` narrows
the kinds this cards makes. A case from the design's own text has a
`section`, and its `design` text must be the refusal, byte for byte.

**Every refusal literal with advice has its own case.** A test reads the
page module's sources, takes each string literal that holds `; ` (a
refusal and its advice), and fails if no pinned refusal holds all of it, so
two refusals that share their advice each need a case. What it proves is
that much: a refusal written without `; ` in one literal (its advice in a
variable, or none) isn't found. It is a net for the usual spelling, not a
proof that no refusal can land without its pair.

`scripts/pages_refusals.py` writes the inputs. The refusal texts are pinned
by review: a new case has none, `CARDS_BLESS=/tmp/b.jsonl cargo test -p
cards-spec --test pages_corpus` writes what the code says, and
`python3 scripts/pages_refusals.py --bless /tmp/b.jsonl` fills the missing
ones. The script keeps every pinned text.

## `examples.json`: the design's pages

The design's three example pages and the b2-notes sequence (made, patched,
bound, with the design's own `base` tokens). Each pins the calls'
`digests`, the record's bytes (`record_sha256`, `bytes`), its `charge`
(§8.4) and each block's provenance line (`headers`, §2.2). Each reads back
from its record, which is its normal form.

## `selectors.json`

Selectors from the design (§3.4, the appendix's pages) over source values
shaped as the design's sources are, with each `answer`: the value, its
extent (`whole`, `{"cut": len}` or `{"prefix": [len, read]}`) and what an
aggregate left out (`n_of_m`); or the reason there is none (`miss`).

## `messages.json`

The page message (§7.3): `presses` built and read back, `look_alikes`
(texts that are, or nearly are, a press), and `fills` (a form's `tell` with
its values).

A golden that is null in these three is written by `CARDS_BLESS=1 cargo
test -p cards-spec --test pages_corpus`, for review.

## `daemon/` (R1b)

`hello.json` is the `hello` cards sends a daemon in §1.3's proof, with its
uuid and version written as `00000000-0000-4000-8000-000000000000` and
`cards VERSION`; the bytes are pinned, keys in the daemon's order.
`welcome.json` is the pinned daemon's own answer to it, byte for byte:
SynapsCLI `013d1c47` (0.13.0, protocol 3; `daemon_build` `013d1c47`), a
release build of that commit, run in a home of its own by `pages_daemon`'s
`pinned_daemon` (`CARDS_PINNED_WELCOME_OUT`). Its fields are that commit's
`Welcome` (`ae/session/wire.rs:700-725`).
`tests/pages_daemon.rs` answers with it, its `pid`, `profile` and
`generation` made the test's.

## `initialize-off.json` (R1b)

`initialize`'s whole answer from main at `7a63f79`, before pages, with no
config and with `blocks` on. With `pages` off (absent, `false` or `"off"`),
the extension's answer is these bytes exactly.
