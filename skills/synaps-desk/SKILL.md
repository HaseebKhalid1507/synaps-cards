---
name: synaps-desk
description: Arrange the user's synaps-desk window (open a chat beside theirs, show or close tabs, split, panels, Settings, Usage, scroll) with the synaps-desk CLI, once they let agents drive it.
---

# Driving synaps-desk

**The command is `synaps-desk`**, every example below as written. Cards' setup installs it as `~/.local/bin/synaps-desk`, a two-line wrapper for the binary it builds beside its extension (`<plugin>/target/release/synaps-desk`; the plugin is `~/.synaps-cli/plugins/cards` unless it was installed elsewhere). If your shell says `synaps-desk: command not found`, `~/.local/bin` isn't on its `PATH`, or setup found another `synaps-desk` there and left it alone: setup's last line says which. Then put the binary's full path where `synaps-desk` is written, the same in every command. The relay it talks to runs inside cards when `extension.cards.control` is on.

`synaps-desk <noun> <verb> [args]` prints one JSON object and exits with a stable code. It only works while the user has switched on **Let agents drive this window** (palette or Settings › Agent control). If they haven't, you get `no_desk` (exit 3): ask them, once, in plain text. A `no_desk` saying a desk **is still connecting** isn't that: it's switched on and on its way, so wait a second, run `synaps-desk info` to see the desks again, and retry; don't ask. Never ask them to switch it on for you silently, and never try to work around it.

What you can do is layout only: open a live chat as a new tab in a pane the user isn't in, show or close tabs there, split, close panes, set the panels, open Settings or Usage, scroll. You can't type, send, answer prompts, halt chats, move the user's focus, or touch the focused pane. Anything that needs the user freezes its pane: you wait (`busy`), you don't push.

## Read first, then act with `--if-rev`

```
synaps-desk state                       # the window: panes, tabs, rev
synaps-desk commands                    # what this desk can do now
synaps-desk --if-rev 418 tab show t7    # stale (exit 5) if the layout moved: read state again
```

`synaps-desk help pane.split` (or `help pane split`) asks the desk for one command: its args, effects, and `off` (why it can't run in that window now). With no desk (exit 3), `commands` and `help <cmd>` still exit 3, with the last listing read under `cached` (when, and from which desk): what that desk could do then, not what a desk can do now. `synaps-desk --help` is the usage, then that cached listing.

## Retries: mint an id, resend it exactly

A call may time out after it ran. Mint the id first; `request-id` prints the id alone on its line:

```
RID=$(synaps-desk request-id)
synaps-desk --request-id "$RID" pane split --side right
```

A retry is the **same call**: the same id, command, args, `--if-rev` and target flags, each spelled the same way (`--last 20` and `--args '{"last":20}'` are different calls). Then it runs at most once. In a later bash call `$RID` is gone: paste the id itself.

- **Changing anything** (another pane, another arg, a new `--if-rev`) is a new call: read `state` and `log --request-id <the old id>` first, and mint a new id only once you know what the old one did.
- **`conflict`** means the id is already bound to another call or target. It is not leave to repeat the action under a fresh id: it may have run. Read `state` and the log, then decide.
- Ids last 15 minutes; past that, read `state` and `log --request-id <id>`, then mint a new one.

## Exit codes

| Exit | Means | Do |
|---|---|---|
| 0 | ok | |
| 1 | ran and failed (`full`, `internal`) | read `state` |
| 2 | fix the call (`bad_params`, `bad_request`, `ambiguous`, `conflict`, `too_large`) | `ambiguous`: name `--desk`/`--window`; `conflict`: see above, don't just re-mint |
| 3 | nothing to talk to (`no_desk`, `unavailable`, `wrong_daemon`, `duplicate`) | `no_desk`: ask the user, once, to let agents drive a window, unless it says a desk is still connecting: then wait a second, `synaps-desk info`, and retry, without asking. `unavailable`: the relay isn't there (`extension.cards.control` off, the daemon down): that is setup, not the user's consent; say what the message says |
| 4 | not allowed (`why` says) | `focused_pane`: use another pane or `--split right`; `id_predates_grant`: mint a new id |
| 5 | `stale` | read `state`, decide again |
| 6 | `busy`, `in_progress` (`why` says) | it waited `--wait` and didn't run; try later with the same id |
| 7 | `rate_limited`, `overloaded` | wait (`retry_ms` if given), then resend the same id |
| 8 | `not_found` | the target is gone: read `state` |
| 9 | `unsupported`, `protocol` | not live, not in this version, split panes off in that window (`split_off`: ask the user), or the CLI and relay disagree |
| 10 | `timeout`, `unknown_outcome` | it may have run: read `state` and `log --request-id`, then resend the same id where `detail` allows (`several_desks`: add `--desk`) |
| 11 | `cancelled` | `deadline`, `disconnected`: resend the same id; `stopped`, `grant_ended`: the user stopped it, don't retry |

When the user presses STOP, stop. Don't retry `stopped` or `grant_ended`, and don't ask them to switch it back on unless they bring it up.
