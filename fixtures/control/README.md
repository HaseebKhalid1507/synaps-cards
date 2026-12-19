# The app-control corpus (`docs/control.md` v4.1)

The contract of `cards_spec::control` (C1a), as data.
`crates/cards-spec/tests/control.rs` checks every case against the crate's
public API, in serde_json's two map orders. The goldens are written by
`scripts/oracle_control.py`, a second implementation in Python
(`python3 scripts/oracle.py` writes them, `--check` fails if one is stale;
CI runs it).

| File | What | Golden |
|---|---|---|
| `codes.json` | §1.4's codes in order: each one's exit (§3.5), its reasons, whether it needs one, and the key the reason goes under | the whole file |
| `request_ids.json` | request ids, each checked at `now` (a boot tag and a boot clock in ms) as the relay checks it first (§3.6) | `verdict`: `ok`, `bad_request` or `unknown_outcome: expired` |
| `ops.json` | a call's `cmd`, `args`, `if_rev` and `target` (as the wire carries it) | `preimage` and `op` (§3.6) |
| `targets.json` | a target as the wire carries it in a `call` or a `desk.call` (§2.3): each selector's grammar, and `showing` with no desk or window | `verdict`: `ok` or `bad_params` |

The flags' cases and the frames' are in the test itself.
