---
name: synaps-desk
description: Arrange the user's synaps-desk window (open a chat beside theirs, show or close tabs, split, panels, Settings, Usage, scroll) with the synaps-desk CLI, once they let agents drive it.
---

# Driving synaps-desk

The CLI is built with cards, beside its extension: `~/.synaps-cli/plugins/cards/target/release/synaps-desk` (below, `synaps-desk`; `SD=~/.synaps-cli/plugins/cards/target/release/synaps-desk` and `"$SD"` work as well). The relay it talks to runs inside cards when `extension.cards.control` is on.

`synaps-desk <noun> <verb> [args]` prints one JSON object and exits with a stable code. It only works while the user has switched on **Let agents drive this window** (palette or Settings › Agent control). If they haven't, you get `no_desk` (exit 3): ask them, once, in plain text. Never ask them to switch it on for you silently, and never try to work around it.

What you can do is layout only: open a live chat as a new tab in a pane the user isn't in, show or close tabs there, split, close panes, set the panels, open Settings or Usage, scroll. You can't type, send, answer prompts, halt chats, move the user's focus, or touch the focused pane. Anything that needs the user freezes its pane: you wait (`busy`), you don't push.

## Read first, then act with `--if-rev`

```
synaps-desk state                       # the window: panes, tabs, rev
synaps-desk commands                    # what this desk can do now
synaps-desk --if-rev 418 tab show t7    # stale (exit 5) if the layout moved: read state again
```

## Retries: mint an id, resend it

A call may time out after it ran. Mint the id first, and resend **the same id** with the same command and target:

```
RID=$(synaps-desk request-id)
synaps-desk --request-id "$RID" pane split --side right
```

It runs at most once. Ids last 15 minutes; past that, read `state` and `log --request-id "$RID"`, then mint a new one.

## Exit codes

| Exit | Means | Do |
|---|---|---|
| 0 | ok | |
| 1 | ran and failed (`full`, `internal`) | read `state` |
| 2 | fix the call (`bad_params`, `ambiguous`, `conflict`, …) | `ambiguous`: name `--desk`/`--window`; `conflict`: the id was used for another call, mint a new one |
| 3 | nothing to talk to (`no_desk`, `unavailable`) | ask the user to let agents drive a window |
| 4 | not allowed (`why` says) | `focused_pane`: use another pane or `--split right`; `id_predates_grant`: mint a new id |
| 5 | `stale` | read `state`, decide again |
| 6 | `busy` (`why` says) | it waited `--wait` and didn't run; try later with the same id |
| 7 | `rate_limited`, `overloaded` | wait `retry_ms` |
| 8 | `not_found` | the target is gone: read `state` |
| 9 | `unsupported` | not live, or not in this version |
| 10 | `timeout`, `unknown_outcome` | read `state` and `log --request-id`; resend the same id where `detail` allows (`several_desks`: add `--desk`) |
| 11 | `cancelled` | `deadline`, `disconnected`: resend the same id; `stopped`, `grant_ended`: the user stopped it, don't retry |

When the user presses STOP, stop. Don't retry `stopped` or `grant_ended`, and don't ask them to switch it back on unless they bring it up.
