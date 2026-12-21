<!--
  docs/control.md: app control, agents drive synaps-desk through a CLI (design v4.1).
-->

> **This file is the design,** copied verbatim below the line from the desk's
> design workspace (`synaps-desktop/app-control/DESIGN.md`, v4.1, sha256
> `7ce22ddaeac8a2ba15c11541918a4182957124da942640a53e46a3b9d2813629`, approved at design level in Shady's review,
> `## Round 5 (v4.1)`, with every decision of its §9 approved by Haseeb). The
> workspace copy changes first; this one follows it. A test holds the copy
> below the line to that hash, byte for byte (`crates/cards-spec/tests/control.rs`).
>
> **What is built: C1a, the contract.** `cards_spec::control`
> (`crates/cards-spec/src/control.rs`) holds the frames, methods and roles,
> and every method's params (§1.3, §1.4); the target grammar (§2.1, §2.3);
> the code↔exit table and each code's reasons (§1.4, §3.5); the limits (§1.3,
> §3.5, §3.6, §5.3); an attempt's `op` (§3.6); and the request id's grammar,
> its boot tag and its horizon (§3.6). The fixtures are `fixtures/control/`,
> their goldens written by `scripts/oracle_control.py`.
>
> **C1b, the relay, the CLI and the skill.** The relay is
> `crates/cards-ext/src/control/` (`route.rs` decides, `lane.rs` carries out),
> served behind the `control` setting; `proof.rs` keeps the daemon's `boot_id`;
> the CLI is `crates/cards-ext/src/bin/synaps-desk/`, installed by
> `scripts/setup.sh` as a wrapper at `~/.local/bin/synaps-desk`
> (`scripts/install-cli.sh`: never over a file it didn't write, never sudo or
> a shell rc); the skill is `skills/synaps-desk/SKILL.md`. Suspend, resume and
> a wall-clock change are manual gate M1 (`docs/control-acceptance.md`), owed
> before D2 is approved.
>
> **Readings C1a took** where the design names a thing and not its form:
> - A frame's `id` is a number from 0 to 2^53. `params` is an object and may be
>   left out. A notification (`routed`, `desk.cancel`, `desk.summary`) has no
>   `id`, and every other method needs one. Unknown keys are refused at every
>   level (#57's `deny_unknown_fields`), so the wire carries no caller claim.
> - `wait_ms` and `deadline_ms` are durations from the frame's arrival: the
>   desk's clock isn't the daemon host's. A deadline is 1 ms to 90 s (the
>   longest `--wait` plus a minute): §3.5 bounds `--wait` and not `--timeout`.
> - The reason goes under `why`, or under `detail` for `unknown_outcome`, as
>   §1.4 and §3.5 write them, so `detail` stays free on every other code for
>   `detail.outcome` (§3.5). `full` may say `attachments` (§4.4).
> - A request id's random part is 16 to 32 lowercase hex (64 to 128 bits). Its
>   ms is decimal with no leading zero. An id is accepted from its mint until
>   just before mint + H; at mint + H it is `unknown_outcome: expired`.
> - The boot tag: on Linux the boot id's first 8 hex, lowercased; on macOS
>   `kern.boottime` rounded half up to its second, as that second's low 32 bits.
> - `op` is the first 16 bytes of SHA-256 over `control/op/1`, `cmd`, the args
>   as compact JSON with every object's keys sorted, `if_rev` in decimal or
>   nothing, and the target's JSON, each after a NUL. The target is the one the
>   flags make: `--target 3fa91c/w1` and `--desk 3fa91c --window w1` are one,
>   and so are `desktop-3fa91c` and `3fa91c`.
> - A desk selector is a hex prefix (6 to 32, with or without `desktop-`) or a
>   host label (1 to 64 bytes of letters, digits, `.`, `_`, `-`). It names
>   every connected desk whose hex starts with it or whose host is spelled the
>   same; one desk, or `ambiguous`. `--target` is `<desk>[/w<n>[/p<n>[/t<n>]]]`.
>   Each level is named once, by the path or by its flag. `--showing` takes no
>   desk or window, and a target on the wire with `showing` and a desk or a
>   window is `bad_params`, in a `call` or a `desk.call`: one rule, wherever
>   a target comes in. A tab is `t<n>`, `next`, `prev`, `last` or `nth:<n>`.
>   A chat is 1 to 128 bytes of letters, digits, `.`, `_`, `:`, `-`.
> - `desk.cancel` names the `desk.call` it withdraws by that frame's `id`, and
>   the desk still answers that call. `desk.seen`'s `state` is the entry's
>   state, window and grant, the binding the routing log takes back. A
>   `desk.summary` has at most 8 windows, each with at most 9 chats showing,
>   and a grant exactly while it has Any, no grant on two windows.
>
> **Readings C1b took** (the relay's and the CLI's; `lane.rs` and `route.rs`
> say each where it is kept):
> - **One deadline for the handshake,** 2 s from accept: a CLI's `hello`, and
>   a desk's `hello`, `desk.hello` and first `desk.summary`. Bytes trickling in
>   don't extend it, a first frame that isn't a well-formed `hello` closes at
>   once, and a desk not through by then is closed. A desk is **ready** once
>   its first summary lands; until then it is connecting, not "no windows".
>   While any desk is connecting, a call that names no desk (the default, or
>   `--showing`) and would pick one is `ambiguous`; a desk named while still
>   connecting is `no_desk` (try again).
> - **The routing log** is one door for every insertion, fresh or recovered:
>   the cap of 4,096, then the route rate (20, then 4 a second). It is a
>   sorted vector of 64-byte entries: 256 KiB at its cap with its allocation,
>   measured with the allocator's own block sizes, inside §5.3's 320 KiB (the
>   last doubling briefly holds both halves, 384 KiB, while it copies).
>   Entries leave at mint + H on the relay's timer, with no call to prompt it,
>   and an empty log keeps no wake. Whatever moves the log's next expiry (a
>   route pinned, recovered, or kept without being forwarded) wakes the
>   timer as it lets go of the relay's state; nothing else need happen.
> - **A lookup (`desk.seen`) binds once.** When its answers are in, the id is
>   checked again and the log read again: a route pinned meanwhile is the
>   route (or its `conflict`, or `desk_gone`). Each question is owned by the
>   desk it was put to: only that connection's answer counts, once. A lookup
>   that used the call's whole deadline forwards nothing: `timeout`, resend
>   the same id. Its time is spent on the relay's clock, the one ids are
>   checked on, in whole milliseconds: what's left is forwarded, never
>   rounded up. The duplicate ping is kept only by the old connection's own
>   well-formed answer; otherwise the old one is closed, and the newcomer,
>   refused `duplicate`, redials on its backoff (§2.1, Shady's ruling 7).
> - **Every wait the relay keeps is bounded and owned:** at most 4 calls in
>   flight per CLI and 256 relay-wide, withdrawn ones included, each dropped
>   at its deadline + 2 s if the desk never answers (an attached CLI is told
>   `timeout`, the desk `desk.cancel`); one timer thread for all of them.
> - **Output is counted at enqueue** against its connection's bound and the
>   relay's 16 MiB, the bytes a writer holds included, for every line. A line
>   that doesn't fit isn't queued: a `desk.call` is refused `overloaded` with
>   no `routed`; a `desk.seen` counts that desk not here; any other line
>   closes its connection (which couldn't be told). A CLI that isn't reading
>   isn't read: its reader stops while it holds over half its 1 MiB
>   (§5.3's "stop reading"), and a peer that doesn't read for 30 s is closed.
> - **The id first:** a call's `request_id` is checked before its other
>   params: not an id, a random part under 64 bits, or from the future is
>   `bad_request`; expired or another boot's is `unknown_outcome: expired`.
>   A call whose `desk.call`, at its largest, wouldn't fit a frame is
>   `too_large` before it is routed.
> - **The CLI** has absolute deadlines (connect and hello 2 s each, a call its
>   deadline + 2 s, writes included), reads at most a frame per line, checks
>   every line as a frame and the hello's answer as a `Welcome`; anything else
>   is `protocol` (exit 9). A refused hello exits with its code's exit
>   (`overloaded` is 7). `request-id` prints the id alone on its line (not
>   JSON), so `RID=$(synaps-desk request-id)` works. `help <cmd>` and the
>   cached listing are C1d's (below). Positionals go
>   in `args["_"]` for the desk's registry to name; a flag's value is a
>   string and `--args` is typed, so the two are different calls.
>
> **Rulings since v4.1** (Shady, on desk #218's seam; the workspace design
> takes them at its next revision):
> - **`unsupported: split_off`** is a shared reason: `pane.split` (and
>   `session.open --split`) when split panes are off in the window's
>   settings. Exit 9, as `unsupported` is. A setting, not a transient state:
>   `--wait` doesn't outlast it, so it isn't `busy`. §3.5's exit 9 row reads
>   `unsupported` (`why`: `not_live`, `reveals_not_live`, `phase`,
>   `split_off`).
> - **A `cmd` the registry doesn't have is `bad_params`,** refused by the desk
>   before anything is reserved (§3.6), with no reason: an unknown command is
>   a bad argument to a known method (`desk.call`), not an unknown method.
>   The message names `synaps-desk commands`.
>
> **Rulings since v4.1, §3.5 "Help" (C1d; Lynx, on D2 item 13):**
> - **`help <cmd>` is the desk's.** `help pane.split` (or `help pane split`)
>   reads the desk's listing, `commands --all`, as a read with its own id,
>   and answers that one Spec as the call's `result`, its `off` as the window
>   has it now; exit 0. A name the desk doesn't list is `bad_params` (exit
>   2), naming `synaps-desk commands`.
> - **The cache** is the last live listing:
>   `$XDG_CACHE_HOME/synaps-desk/commands.json` when that is set and
>   absolute, else `~/.cache/synaps-desk/commands.json`, on Linux and macOS
>   alike (Windows waits for D6). Every successful live `commands` (with or
>   without `--all`) and `help <cmd>` rewrites it: `{"version": 1, "at": <unix
>   ms>, "desk": <id or null>, "all": <bool>, "specs": [...]}`, **with every
>   Spec's `off` taken out** (it is one window's, now, and goes stale), written
>   to a temporary file beside it and renamed over it, its folder 0700 and
>   the file 0600. At most a frame (64 KiB). One file: the last write wins,
>   and it says which desk it came from. A write that fails changes nothing
>   and says nothing.
> - **Without a desk** (exit 3 only: `no_desk`, `unavailable`, `wrong_daemon`,
>   `duplicate`, connect refused, the hello failed), `commands` and `help
>   <cmd>` still fail as they did, `ok: false` with the live error and its
>   exit 3, with `cached: {at, desk, all, result}` beside it: the listing
>   (the agent's Specs only, unless `--all` and the cache holds the user's
>   too), or the one Spec (null if the cache hasn't it). A cache that can't
>   be read, isn't a file, is past a frame, isn't version 1 or isn't that
>   shape is no cache: `cached: null`. `off` is taken out again as it is
>   read. Any other failure, and every other read, has no `cached`.
> - **`--help`** is the usage, then the cached listing by noun, marked
>   `cached <when>, from <desk>` (when in UTC, to the minute): the file read,
>   never the socket.

---

# synaps-desk app control: agents drive the desk through a CLI (design v4.1)

**Author:** Zero · **Status:** design only, no code. **v4.1** answers Shady's Round 4 (`review-design-shady.md`, `## Round 4 (v4)`): REVISE, narrowly. He accepted the rest of v4 at design level, and both open implementation items as D1 gates (§6). Haseeb's proxy (Astra 6.3) has made three rulings:
- **D-A:** v1 ships **Off and per-window Any only**. Own waits for a host-issued per-call capability (§8). There is no process inspection.
- **D-B:** every finding that isn't about identity is fixed in this document before any code.
- **D-C:** agent layout changes stay cuts, with no motion. Each changed region gets a brief, static mark in the theme's colours that doesn't touch hit-testing or re-aim (§4.4).

**Hard rule kept:** no SynapsCLI change in v1.

**Read at** (every anchor was re-read there):
- synaps-desk `main` `a965a58`, cited `DESK:`. `sd/` is `crates/synaps-desktop/src/`, `sc/` is `crates/synaps-client/src/`.
- synaps-cards `afc97b5`, the rev the desk pins (`DESK:Cargo.toml:31`), cited `CARDS:`. `cx/` is `crates/cards-ext/src/`.
- SynapsCLI `origin/dev` `013d1c47`, cited `CLI:`, read only for what extensions may do. `ae/` is `crates/agent-engine/src/`.
- gpui-pre `0.3.15`, cited `GPUI:`. Prior work: cards design v1.2, blocks v1.3 (`CARDS:docs/`), agent pages SPEC §7.2 (`workspace/synaps-desktop/agent-pages/SPEC.md:1719-1795`), desk #57 (`9c99475`).

---

## Changes in v4.1

| Finding | Fix | § |
|---|---|---|
| **R4-1** An agent's departure wrote the user's read baseline: `pane.close` reached `switch_out → saw_active` | Read state now depends on who caused the change, coming or going. A **read hold** covers every agent-origin UI turn and every event of a seq an agent attached or released. Under it, `stash`, `leave_for_close`, the landing and `Event::Detached` leave `seen` and `unread` alone. Both move into a `ReadBook` whose writers check the hold. `agent_shown` keeps its own job for tabs an agent brings in. Shady's trace is a named regression | §4.4, §5.5, §6 |
| **R4-2** `pane.close` hid its detach | `DAEMON` splits into `attach` and `detach`. `DAEMON(detach)` is declared for `pane.close`, a last tab's close, and any departure that leaves a chat in no pane, with the rail in the plan. A detach-only plan isn't charged to the attach bucket | §3.2, §3.3, §4.5 |
| **D-C** How agent changes look | A static 1 s corner mark on each changed region, in a new derived theme role `agent_mark`. No hitbox, no motion, no generation of its own; the same at every motion level | §4.4, §6 |
| **D1 gates** | Shady's acceptance checks for the pure `effective()` and the scoped cut primitive (`PanelFx` included) are copied into D1. D2 doesn't start until they pass | §6 |
| v4 (Round 3) | Kept, and accepted in Round 4: retry bindings (§3.6); the navigation path, effective layout, cuts and re-aim (§4.4); persistence wording (§4.5); the segmented oracle (§6); accounting (§1.7, §5.3); landing identity, the clock canary, the bearer token (§5.5, §3.6, §8); the ANY CALLER disclosure (§4.2, §4.5) | — |
| Rounds 1–2 | Still in force: no caller identity (D-A), stable retry ids, focus is the user's, effects over classes, fresh authority every turn, STOP as the linearization point, the export model, per-launch forwards, the thread contract, the reserved chip, the exit table | — |

---

## TL;DR

- **One lane, and desks dial home.** The `cards` extension serves a control socket beside its pages socket, behind a new gate, `control` (default off). A desk dials it only while one of its windows lets agents drive: directly on the daemon's machine, or through one more `-L` in `synaps-desktop-remote`. The CLI on the daemon host connects to the same socket. The extension relays, and the desk decides and acts.
- **The CLI.** `synaps-desk <noun> <verb> [args]` is a thin client. It prints one JSON object and exits with a stable code. Its commands and help come from the desk's registry.
- **One registry, in the desk** (`sd/commands.rs`): ids, titles, keys, args, **effects** and handlers. Palette rows, key bindings and the lane are all generated from it.
- **Consent in v1 is Off or Any.** The user lets **any caller** on the daemon host drive **one window, by hand, for this run**. That includes other chats, workers and plain programs, because v1 knows no caller (D-A). Consent is never saved. Own comes later, with a host-issued capability (§8).
- **The focused pane is the user's.** Agents never move focus, and never change the focused pane's tabs or scroll. Anything that needs you freezes its pane and its panel. Agent changes are cuts, and each changed region shows a static mark for 1 s. A click in a region an agent changed needs a fresh pointer move after the change was drawn.
- **Never.** No command sends input to a chat, answers a prompt, starts a runtime, or changes what counts as read, whether it brings a chat in or moves one away. None halts, ends or deletes a chat, touches accounts or settings, opens the palette, or destroys unsent text.
- **Accountability.** While a window has Any, a chip in reserved chrome shows `◇ ANY CALLER · STOP`. STOP ends the grant in one UI turn: queued calls are cancelled, and committed ones stay done.
- **Retries.** Mint an id with `RID=$(synaps-desk request-id)`, then resend with it from any bash call. It runs at most once, only under the grant that was live when it was minted, and never after STOP. Past 15 minutes the desk refuses rather than guesses.
- **First slice (D2):** the reads `state`, `commands` and `log`, plus eight verbs: open a chat in a pane, show or close tabs, split, close panes, set panels, open Settings or Usage, and scroll.

---

## 0. What the code gives us today

| # | Fact | Where |
|---|---|---|
| F1 | A desk process opens **one window**. A second window is a second process with its own daemon connection, sharing the settings file ("the last to save wins") | `DESK:sd/main.rs:408-409`, `:429`, `:496-539` |
| F2 | A window has at most 9 panes. A `PaneId` is the lowest free one, so it is **reused** | `DESK:sd/pane.rs:31-37`, `:823-831` |
| F3 | A tab's id is unique in its window; a reopened tab keeps its id | `DESK:sd/tabs.rs:208-211`, `:300-309`, `:995-1013`; `DESK:sd/pane.rs:1287` |
| F4 | Only each pane's current tab is attached, in `Mirror`, which takes input ownership **iff nobody holds it**. At most 5 attachments | `DESK:sd/tabs.rs:1-12`; `DESK:sd/app.rs:4670`; `DESK:sc/protocol.rs:213-221`; `DESK:sc/client.rs:1180-1182` |
| F5 | `in_pane` acts on a pane without moving focus. A focus change re-arms that pane's card keys (`ARM`, 500 ms) | `DESK:sd/pane.rs:983-998`, `:1153-1166`; `DESK:sd/app.rs:287-290` |
| F6 | Commands live in three lists (palette rows, `AppAct`, GPUI actions), and they already differ: the palette's ToggleRail skips the key path's repeat filter | `DESK:sd/palette.rs:70-110`, `:1062-1113`, `:1433-1490`; `DESK:sd/app.rs:362-412`, `:7455-7458`, `:11857` |
| F7 | Input-carrying client calls: `submit`, `steer`, `abort`, `answer`, `steer_subagent`, `cancel_worker`, `engine_command`. `rename` is a compare-and-set | `DESK:sc/client.rs:1063-1081`, `:1094-1170` |
| F8 | 16 APP `AppKey`s save to this machine; their set is a `u16`, full | `DESK:sd/settings_saved.rs:28-47`, `:138-156` |
| F9 | Focus side effects exist outside navigation. `open_view` focuses the pane that already holds the view. `find_open` focuses its input. `find_close` restores focus, falling back to the **composer** | `DESK:sd/views.rs:1191-1203`; `DESK:sd/find_view.rs:782-795`, `:810-830` |
| F10 | Unsent text lives in many places: composers, a masked secret input, block edit drafts, card answers, naming rows, settings fields. The composer has a **Send button** as well as Enter. Settings prints the local settings-file path | `DESK:sd/app.rs:3003-3011`, `:9185-9194`; `DESK:sd/draft_view.rs:15-22`; `DESK:sd/settings_view.rs:1770-1773` |
| F11 | The telemetry and pages lanes find their socket in a fixed order and check the server is the same user (Unix only) | `DESK:sc/pages.rs:74-91`; `DESK:sc/peer.rs:1-29`; `DESK:sd/telemetry.rs:91-106` |
| F12 | The launcher forwards three sockets at **fixed per-host paths**, removes them unconditionally, and its cleanup removes them again | `DESK:scripts/synaps-desktop-remote:200-218` |
| F13 | The pointer lease, press-bound targets and "just moved" (600 ms, timestamp per hit region) keep agent changes to **blocks** from acting under the pointer. Keys never meet them | `DESK:sd/lease.rs:1-45`, `:72-75` |
| F14 | Live window capture doesn't exist: `render_to_image` is test-only, and the platform default bails | `DESK:sd/file_stills.rs:104-117`; `GPUI:src/window.rs:3265-3272`; `GPUI:src/platform.rs:1545-1550` |
| F15 | An extension never initiates calls. The only client-to-extension message on `daemon.sock` is `ReloadExtension` | `CLI:docs/extensions/protocol.md:68-70`; `CLI:ae/session/wire.rs:282-292`; `CLI:ae/extensions/notify_router.rs:1-17` |
| F16 | Tool hooks carry the chat's id, supplied by the host; a worker has none and runs no `before_tool_call` hook (used by §8 only) | `CLI:docs/extensions/session-id.md:3-18`, `:29-37` |
| F17 | `cards-ext` serves the pages socket on **its own threads** (accept, one per connection), apart from the stdin JSON-RPC loop, which answers one frame at a time. It checks the peer's uid and proves its parent is the daemon, behind a config gate | `CARDS:cx/page/lane.rs:15-36`, `:544-546`, `:620-622`; `CARDS:cx/main.rs:31-35`; `CARDS:cx/rpc.rs:103-116`; `CARDS:cx/page/sys.rs:155-195`; `CARDS:cx/page/proof.rs:1-14`; `CARDS:.synaps-plugin/plugin.json:12-25` |
| F18 | A desk instance id is `desktop-<32 hex>`. A daemon lifetime is `(boot_id, generation, pid)` from `Welcome` | `DESK:sc/conn.rs:140-143`; `DESK:sc/protocol.rs:822-858` |
| F19 | **Prompt keys act only in the focused pane.** Card keys are live only there, from its root or its Allow all box, once armed: Ctrl/Cmd+Enter is Yes, Esc is No, Space toggles Allow all, and Enter/Esc work in a secret field. An unfocused pane's card is click-only. In the composer, the first Esc only leaves it and re-arms; Esc Esc halts | `DESK:sd/app.rs:1895-1903`, `:6704-6714`, `:10420-10422`, `:11745-11772`, `:11798-11810` |
| F20 | **Split and close move focus today.** `split_at` focuses the new pane and its composer. Closing the focused pane hands focus to a neighbour, whose composer gets the keys. A pane's last tab closing closes the pane. Close pane acts on the focused pane | `DESK:sd/pane.rs:1243-1262`, `:1312-1318`, `:1702-1706`, `:1107-1135`, `:1429-1434`; `DESK:sd/app.rs:4306-4307`, `:4988-4992` |
| F21 | **A prompt is a list row,** so a scroll or a resize can take it out of view. NEEDS YOU has one source: a pending prompt or a wait card (an open card is ASKED) | `DESK:sd/authorize.rs:1-12`, `:549-555`; `DESK:sd/model.rs:876-888` |
| F22 | **An attach does more than show.** If the chat has ended, it resumes the chat's journal as a fallback, and it marks the chat read | `DESK:sd/app.rs:4664-4681`; `DESK:sd/model.rs:1280-1287`, `:1493-1502`, `:2061-2063` |
| F23 | **Panel toggles are saved.** The split tree computes every pane's rect. Tabs per pane are unbounded; only closed tabs are capped | `DESK:sd/app.rs:7308-7319`; `DESK:sd/pane.rs:1294-1307`; `DESK:sd/tabs.rs:33` |
| F24 | **Every tab change goes through `reconcile(None)`.** `tab_act`, `focus_tab` and `close_tab` all do. With no hint, `attach_tab` builds `tab_fallback`, a journal resume for an ended chat, and an `AttachGate` may defer the attach to a timer. `tabs.remove` reveals the right neighbour, or for a view, the session tab behind it | `DESK:sd/app.rs:5042-5063`, `:4978-4993`, `:4300-4310`, `:4622-4638`, `:4683-4712`; `DESK:sd/tabs.rs:655-672`; `DESK:sd/model.rs:1496-1502`, `:2218-2225` |
| F25 | **Read state follows attachment.** A landing clears unread. While a chat is attached, the poll never marks it unread. A landing re-points the visible tab to whatever attached. `want` closes the naming row. A plain attach that fails only sets `last_error`, and its tab stays. **Leaving writes too:** `switch_out`, a landing and `Event::Detached` each set the leaving chat's `seen` baseline through `saw_active` | `DESK:sd/model.rs:2061-2063`, `:1905-1908`, `:1425-1426`, `:1553-1566`, `:2059-2060`, `:2207-2208`, `:2085-2092`, `:1366-1382`, `:2251-2253`; `DESK:sd/tabs.rs:1046-1075` |
| F26 | **Panels are what fits, not what was asked.** `sides` fits both panels to the width. When `toggled` opens one panel it may fold the other, and it saves what is shown. With split panes, the right panel and then the rail yield, and the split folds when pane minimums can't be met | `DESK:sd/app.rs:845-877`, `:955-985`, `:10547-10573`, `:10624-10660` |
| F27 | **Layout moves on springs.** Split, close and panel toggles fly, and yields ride them. Tab strips spring and scrolls glide. Under Reduced and Off motion, springs start nothing and the layout lands at once | `DESK:sd/pane.rs:745-783`, `:1688-1695`; `DESK:sd/app.rs:7307-7319`, `:10575-10622`, `:10700-10703`; `DESK:sd/motion.rs:2820-2823`; `DESK:sd/tabstrip.rs:309-321` |
| F28 | **Saves start from render.** Tab and layout changes are saved `SAVE_DELAY` later, off the UI thread, and so are panel changes | `DESK:sd/app.rs:11453`, `:5079-5092`, `:5241-5250`, `:7386-7396` |
| F29 | **GPUI draws and presents in one frame callback,** after running the next-frame callbacks | `GPUI:src/window.rs:2052-2058`, `:2087-2089` |

---

## 1. Transport and topology

### 1.1 The options

| | **A. Control lane in an extension; desks dial in (chosen)** | B. Each desk serves a socket, reverse-forwarded | C. Through the daemon protocol | D. Through chat history, as cards do |
|---|---|---|---|---|
| Core change | None | None | **Yes**: `daemon.sock` has no client-to-extension route (F15) | None |
| Over ssh | One more `-L` (F12) | `-R`: a crashed desk leaves its path on the host, and the next `-R` fails the launch | — | — |
| Several desks | One socket; the relay lists desks | N sockets to discover and clean | — | Only desks showing the caller's chat |
| Reply to the caller | Yes | Yes | — | **No**: the extension can't push (F15) |
| Own, later (§8) | The host's per-call capability reaches cards' hooks, beside the relay | Every desk would need the capability table | — | — |

**Why not cards' choice.** A card answer *is* input, so it must pass the daemon's input rules (`CARDS:docs/design.md:302-316`). App control never sends input (§4.3), so a socket is the right road, as pages took (`SPEC.md:1719-1749`).
**Why an extension.** It lives exactly as long as the daemon, can prove its daemon, installs as cards does, and is where Own's capability will arrive (§8).

### 1.2 Topology

```
 avante (daemon host)                                       bella (desk host)
 ┌────────────────────────────────────────┐                 ┌────────────────────────────────┐
 │ synaps daemon ◄──── daemon.sock ───────┼──── -L ─────────┤ synaps-desktop                 │
 │  ├ a chat's bash: synaps-desk ──┐      │                 │  control thread (Any on only)  │
 │  └ cards-ext: relay ◄───────────┘ ◄── synaps-desk-control.sock ── -L (one more, per launch) ┘
 └────────────────────────────────────────┘                 laptop: another desk, same lane
```

### 1.3 The lane

- **Where:** `<run>/synaps-desk-control.sock` (`-<profile>` for a profile's daemon), beside what `cx/page/proof.rs` proves. No proven daemon, no lane.
- **When (relay):** only while `extension.cards.control = true` and the parent is proven. Otherwise nothing is bound. **cards gains no permission, hook or tool in v1:** the manifest adds one config key.
- **When (desk):** only while one of its windows has Any (§4.2).
- **Socket rules:** pages' (F17). Bind in a private folder, set 0600, then move into place. Serve only while holding `<socket>.lock`. Replace a stale path only if it still names it. Refuse another uid before reading a byte. The code is shared with pages through one module, not copied. It runs on its own threads with its own bounds, so a stalled control client stalls neither pages nor the stdin loop (F17).
- **Roles.** The first frame is `hello {role, protocol: 1}`, within 2 s, or the connection is closed. A `cli` connection may send only `info`, `call` and `watch`. A `desk` connection may send only `desk.*` frames. Anything else gets `unknown_method`, then close.
- **The desk's side** looks in pages' order (F11): `--control-socket`; else the run dir's socket for a daemon proven local; else `$SYNAPS_DESK_CONTROL_SOCKET`. It checks the server's uid, then requires `hello`'s daemon lifetime to equal its own `Welcome`'s (§2.1).
- **The CLI's side:** `--socket`, else `$SYNAPS_DESK_CONTROL_SOCKET`, else the run-dir path for `--profile` / `$SYNAPS_PROFILE`, plus the uid check.
- **Lifecycle.** An extension reload drops the socket and the routing log (memory only). Desks reconnect with back-off (1 s doubling to 30 s). A CLI call during the gap gets `unavailable`. The relay persists nothing.

### 1.4 Frames, methods, errors

Framing is synaps-telemetry's, as pages uses it: one JSON object a line; `{"id","method","params"}` → `{"id","result"}` or `{"id","error":{"code","message","detail"?,"why"?,…}}`; notifications have no `id`. **Replies may come out of order** on every connection (unlike pages, `CARDS:cx/page/lane.rs:31-35`), so a long wait never blocks other calls.

| From → to | Method | Params → result |
|---|---|---|
| any → relay | `hello` | `{role, protocol}` → `{relay_boot, features:[], daemon:{pid, generation, boot_id, profile}}`. `features` lets Own arrive later without a protocol bump (§8) |
| CLI → relay | `info` | → `{desks:[{id, host, version, windows:[{id, any}]}]}`. No chat names |
| CLI → relay | `call` | `{request_id, target?, cmd, args, if_rev?, wait_ms, deadline_ms}` → `{request_id, target (full ids), rev, result, subject:"any", grant, replayed?, life:{daemon, relay_boot, desk_epoch}}`. The reads `state`, `commands` and `log` are `call`s too |
| relay → CLI | `routed` (notification) | `{request_id, desk}`, once the relay hands the call to a desk |
| CLI → relay | `watch` | (**D4**) `{target?, kinds}` → event lines until close |
| relay → desk | `desk.call` / `desk.cancel` | the call with the window and grant the relay pinned for its id (§3.6), the peer pid (audit only) and the deadline / withdraw one waiter, from a CLI connection that closed |
| relay → desk | `desk.seen` | `{request_id}` → `{state?}`, the desk's replay entry, if any (§3.6) |
| desk → relay | `desk.hello` | `{instance, host, version, daemon life}` → `ok` \| `wrong_daemon` \| `duplicate` |
| desk → relay | `desk.summary` | per window: `{any, grant, showing:[chat]}` (for `--showing`, §2.3). Sent on change, at most 4 a second. The relay stamps each grant it hasn't seen with its own clock (the birth rule, §3.6) |

**Codes:** `bad_request`, `bad_params`, `unknown_method`, `too_large`, `ambiguous`, `conflict`, `no_desk`, `unavailable`, `wrong_daemon`, `duplicate`, `not_allowed` (with `why`), `stale`, `busy` (with `why`), `in_progress`, `rate_limited`, `overloaded`, `not_found`, `unsupported`, `protocol`, `full`, `internal`, `cancelled` (with `why`), `timeout`, `unknown_outcome` (with `detail`). §3.5 maps each one to an exit code.

### 1.5 Remote desks, several desks, the trust chain

- **The launcher** makes a private folder per launch (`mktemp -d "$run/synaps-desktop-remote.XXXXXX"`, 0700) and puts **all four** forwards in it: daemon, telemetry, pages and control. Its cleanup removes only that folder. This fixes F12's shared paths, which matter once two desks run on one host. It passes `SYNAPS_DESK_CONTROL_SOCKET` as it passes pages'. The forward is idle unless a window has Any; ssh holds one more listening socket (§1.7). A host without the lane fails only that forward's connections, and Settings says `no control lane on <host>`.
- **Several desks:** each dials its own daemon's lane. The relay keeps `instance → connection, last summary` in memory. **Several daemons:** each profile has its own lane; the CLI picks one by profile.
- **Trust chain, plainly:**
  - On the desk host, the desk's uid check sees the user's own **ssh** listener.
  - SSH authenticates the host and the user.
  - On the daemon host, the relay's uid check sees **sshd** running as the user.
  - The daemon-lifetime match in `hello` catches misrouting, not a hostile endpoint. A same-uid process can pose as a desk or a relay; that is outside the boundary (§4.1).
  - Peer pids are for the audit and the chip only. They are never identity, and a socket passed to another process keeps the first connector's pid.

### 1.6 Windows

The lane would be `\\.\pipe\synaps-desk-control-<endpoint key>`, with an ACL for the user's SID and the server-owner check (`DESK:sc/ipc.rs:57-73`). No lane exists on Windows today (F11). v1's modes (Off, Any) need no kernel facts, so Windows gets the same product in its own phase (D6), with the request id's clock from `GetTickCount64` (§3.6). Until then it builds with the lane compiled out, as pages does (`DESK:sc/pages.rs:80`).

### 1.7 Cost, per state

| State | Desk | Relay (`cards-ext`) |
|---|---|---|
| `control` gate off | — | Nothing bound, and no thread. The stdin loop is untouched in every state (F17) |
| Gate on, no desk dialled | — | One thread parked on accept |
| **Never enabled this run** | **Nothing:** no control thread, socket, timer, table, summary or wake. The registry is static data the palette uses anyway. Nothing is hashed or tracked on user actions | — |
| Any on, relay absent | The control thread retries from 1 s up to 30 s, so one wake per 30 s at most | — |
| Any on, idle | One thread blocked on a read, and no snapshot. The replay table grows with use, up to 640 KiB. The audit ring is at most 1 MiB | Accept, plus a reader and a writer per desk. The routing log is at most 320 KiB, and each grant stamp is 16 B |
| **Stopped** (Any was on earlier this run) | The thread exits. The replay table and one expiry timer linger until the newest entry expires (17 min at most), then are freed. Regions an agent changed keep their unpointed mark, a few bytes each, until the pointer re-aims. The audit file stays | Log entries expire on their own timer |
| Agent side; launcher | The skill's description costs about 50 tokens in every chat's prompt, and nothing else is standing. The launcher holds one more idle ssh listener | |

Tests (§6): never-enabled must show a **zero** allocator delta against a build with the lane compiled out, over the same scripted run. Stopped must show bounded lingering state that returns to zero after expiry.

---

## 2. Addressing

### 2.1 Ids and lifetimes

| Level | Id | Never reused within | Source |
|---|---|---|---|
| Desk | the full instance, `desktop-<32 hex>`. Shown as `bella · 3fa91c` (the first 6 hex **after** the prefix) | ever (128 random bits) | F18 |
| Window | `w1`, `w2`, … | the desk process | a counter. One window today (F1) |
| Pane | `p1`, `p2`, … | the desk process | a counter per pane incarnation, mapped to the reused `PaneId` (F2) |
| Tab | `t1`, `t2`, … | the desk process | a counter per open incarnation, mapped to `(pane, Tab.id)`. A reopened tab gets a new id (F3) |
| Grant | `g` + 16 hex | ever | random, per Any switched on (§4.2) |
| Chat | session id or name | the daemon | the session list |
| Item | transcript item id | edits | `DESK:sc/transcript.rs:477-479` |

- **Abbreviations.** A desk may be named by any unique hex prefix of 6 or more characters after `desktop-`, or by `host` when that host has exactly one desk. A collision gets `ambiguous` with the list. Hosts are display only.
- **Lifetimes.** Every reply carries `life`: the daemon `(boot_id, generation, pid)` (F18; C1 extends `proof.rs` to keep `boot_id`), the relay's `relay_boot` (128 random bits per bind), and the desk instance with its `desk_epoch` (§4.5).
- **Mismatches.** A `desk.hello` whose daemon lifetime differs from the relay's proven one gets `wrong_daemon`. A hello reusing a connected instance gets `duplicate`. The relay then pings the old connection (1 s) and replaces it only if the ping goes unanswered.

### 2.2 Revisions

- Each window has a `rev` (u64) over a **layout signature**: the split tree and its shares to 1 %; the panes and each pane's tabs (ids, order, current); the focused pane; the **effective** sides (open or strip, not widths) and the fold (§4.4); the view tabs; and whether Find is open.
- **Computed on demand,** in the UI turn that needs it: every admission, right after every commit, and every `state` build. A hash that differs from the last one bumps `rev`. Nothing is tracked on user actions.
- **What `rev` is:** a compare-and-set on structure, nothing more. Authorization and the gates never use it; they are computed fresh (§4.4). Shares are quantized to 1 %, so a smaller drag compares equal, deliberately: equal layouts should pass `--if-rev`. Size, minimizing, scroll, theme, text size and attention are not in it unless they change the effective sides or the fold. `state` reports them, and the gates see them live.
- **Cost.** Linear in tabs, which are unbounded (F23): at most 100 µs with 9 panes × 500 tabs, measured in D2.

### 2.3 Selectors

`--desk`, `--window`, `--pane`, `--tab`, or one path, `--target 3fa91c/w1/p2/t7`. `--showing <chat>` picks the desk and window where that chat is a current tab (the relay resolves it from summaries; it's a selector, not a credential). A tab can be `--nth N`, `--next`, `--prev` or `--last`. Relative forms are resolved in the desk, in the admission's UI turn. The reply names the ids used, and a replay reuses the first resolution (§3.6).

### 2.4 Who is calling: nobody, in v1

- **The wire carries no caller claim, and the relay attributes nothing.** Every call that reaches the lane has one subject, `any`. That means every chat, every worker and every script running as the user on the daemon host (or reaching it through a forward).
- **That is why Any is narrow by construction (§4.2).** The user switches it on by hand, for one window, for this run; the chip shows while it lasts; and the verbs are layout only.
- **The peer pid** (`SO_PEERCRED` / `LOCAL_PEERPID`, F17) is recorded in the audit and shown in the chip's menu as "last call from pid N". It is labelled as not identity.
- **Removed from v2:** the hooks, the trap rewrite, the mint table and the process scans (Shady R2-1, R2-7 to R2-9). None of it ships. §8 is how Own comes back.

### 2.5 The default target

1. **Desk:** the only connected desk with an Any window. With several, `ambiguous` with the list. A desk still in its handshake counts, so it also makes the result `ambiguous`. The relay never picks the quickest desk. A retry follows §3.6, not this rule.
2. **Window:** the only Any window on that desk; otherwise `ambiguous`.
3. **Pane, for pane verbs:** `--pane`. Verbs that show something default to the **most recently used pane that isn't focused**; with none, `not_allowed: focused_pane` with the hint `--split right`.
4. **Where a chat opens:** a new tab in the target pane (`Place::New`, `DESK:sd/tabs.rs:39-47`), never replacing the tab on screen.

v1 can't default to "the window showing my chat", since it doesn't know the caller. `--showing <chat>` says it explicitly; Own restores the default (§8).

---

## 3. The command surface

### 3.1 One registry, in the desk

```rust
pub(crate) struct Spec {
    pub id: &'static str,        // "pane.split": the CLI's `pane split`, the wire's `cmd`
    pub title: &'static str,     // the palette row
    pub summary: &'static str,   // one line of help
    pub keys: Keys,              // chords and key context: bind_keys' source and the palette label
    pub args: &'static [Arg],    // name, type (str, int, bool, enum, id), required, bounds
    pub effects: Effects,        // upper bound (§3.2); USER_ONLY is one of them
    pub agent: Option<AgentVariant>, // the lane's version, if any (§3.3); None: user-only
    pub palette: bool,
}
```

- **Handlers.** A macro generates `enum Cmd` and the GPUI actions. `fn plan(&AppView, Cmd, &Args) -> Plan` is pure. `fn commit(&mut AppView, Plan, …)` acts. Both match exhaustively.
- **Two separate questions.** `fn off(&AppView, Cmd) -> Option<&str>` answers "unavailable now" for user and agent alike (the palette's reasons, `DESK:sd/palette.rs:1063-1113`). Authorization is §4: per effect, never mixed into `off`.
- **Palette, keys, lane.** The palette's Commands group is the `palette: true` Specs. `bind_keys` is generated, and the repeat filter and focus fallbacks wrap `run` (`DESK:sd/app.rs:1160-1240`). The lane's `commands` is the table, with `off` evaluated for the target.
- **Agent variants are separate handlers.** A user's Ctrl+\ splits and focuses (F20); the agent's `pane.split` plans with `focus: None` and runs a non-focusing path. One Spec, two handlers, one test asserting both stay inside the Spec's effects.
- **Dynamic rows.** Session, file and engine-command rows are instances of a Spec with arguments (`session.open <id>`), not Specs. Engine slash commands are one `USER_ONLY` Spec (`DESK:sd/palette.rs:223-235`).
- **Drift tests:** every bound action maps to one Spec; every palette row is a Spec or a Spec instance; each label equals its chord; the clash test covers new chords; `fixtures/commands.json` is the golden listing.
- **No saved keys in v1.** `AppKeySet` stays a `u16`; Own adds the first saved key and widens it then (F8, §8).

### 3.2 Effects

| Effect | What it means | Gates (§4.4) |
|---|---|---|
| `READ` | Returns data | The export model (§4.6); read rates |
| `SHOW(p)` | What pane p shows changes, or a view covers it. Always done through the agent navigation path (§4.4) | G1, G2, G4, G6; the lease on p |
| `ADD(p)` | A tab joins p's strip without being shown | G1, G2 |
| `REMOVE(p, tabs)` | Tabs close. Closing the shown tab also SHOWs whatever `tabs.remove` reveals (F24). Closing a pane's last tab closes the pane | G1, G2, G3, plus SHOW's gates for the reveal |
| `LAYOUT(Δ)` | The difference in the effective layout (F26): sides that open, close or change width; panes whose absolute rect changes; the fold | Each part is gated on its own: G1, G2, G4, G7 |
| `SCROLL(p)` | p's list moves | G1, G2; the lease |
| `DAEMON(attach)` | `attach_agent` (§4.4): `Mirror`, with no fallback and no read marking. The shown worker's watch queries run. **Never input, resume or create** | The attach bucket and `ATTACH_MAX`; the tripwire |
| `DAEMON(detach)` | An attachment is released because no pane shows its store any more: the pane closes (`DESK:sd/app.rs:4518-4525`), its last tab closes, or a departure leaves the store unshown (`DESK:sd/pane.rs:1658-1664`). Any input ownership it held goes; the chat keeps running. Done under the read hold (§4.4) | The tripwire. Not charged to the attach bucket |
| `PERSIST` | A save follows: tabs and layout from render, and panels (F28) | Off the UI thread; may finish after STOP (§4.5) |
| `USER_ONLY` | See §4.3 | Refused before the args are parsed |

**Agents have no FOCUS effect and no read-state effect.** An agent's `Plan` has no field that can name a focus target or mark a chat read, and the read hold (§4.4) stops the code it reuses from doing either on the way out. A plan lists every store its after-state leaves in no pane, each a `DAEMON(detach)`. It records its effects, the panes it touches, and the **regions** it changes: each pane, the rail, the right panel. A plan that attaches or detaches a chat also changes the rail, whose rows show OPENING (`DESK:sd/rail.rs:24-29`). The oracle (§6) asserts that the observed change is within the plan, and the plan is within the Spec.

### 3.3 Actions (D2's in bold)

| Command | Args | Effects | The agent's version |
|---|---|---|---|
| **`session.open`** | `<chat>`, `--pane P` \| `--split right\|down` | SHOW(p) or ADD(p), DAEMON(attach), PERSIST; DAEMON(detach) if the chat it replaces is left in no pane. With `--split`, also `pane.split`'s effects | Both forms use the navigation path and have the same limits. The chat opens as a new tab (`Place::New`) in a pane that isn't focused. **Live chats only** in D2; anything else gets `unsupported: not_live`. Resume joins `session.new` in D3. If the chat is already open anywhere, the call answers with its tab and changes nothing (`already_open: true`) |
| **`tab.show`** | `<tab>` \| `--nth/--next/--prev/--last`, `--pane` | SHOW(p), DAEMON(attach), PERSIST; DAEMON(detach) as for `session.open` | `tabs.focus` on a pane that isn't focused, then the navigation path. Never `reconcile(None)` (F24) |
| **`tab.close`** | `<tab>` | REMOVE(p), plus the reveal's SHOW and DAEMON(attach); DAEMON(detach) if the closed chat is left in no pane. The last tab: `pane.close`'s effects. PERSIST | `tabs.close`, then the navigation path. If the reveal would show a chat that isn't live, the whole call is refused (`unsupported: reveals_not_live`). Detach only: the chat keeps running |
| **`pane.split`** | `--pane`, `--side right\|down` | LAYOUT, ADD of an empty pane, PERSIST | `split_at` **without** `focus_pane`, the session tab and `focus_composer` (F20), done as a cut. It may split the focused pane; focus stays in it. `full` at 9 panes |
| **`pane.close`** | `<pane>` | REMOVE(p, all tabs), LAYOUT, PERSIST; DAEMON(detach) and the rail, unless another pane shows its store (`DESK:sd/app.rs:4487-4513`) | `close_pane` run on p through `in_pane`, as a cut, under the read hold. Never the focused pane, so focus never moves (`DESK:sd/pane.rs:1702-1706`) |
| **`panel.set`** | `--rail/--right open\|closed` | LAYOUT, PERSIST (only that side's key) | `toggled` without its fold of the other side (`DESK:sd/app.rs:977-979`). If the side can't open alone, the call gets `busy: no_room`. Done as a cut |
| **`view.open`** | `settings\|usage`, `--pane` | SHOW(p); DAEMON(detach) if the plan releases the chat it covers | `open_view` (`DESK:sd/views.rs:1191-1203`) into a pane that isn't focused, without its focus of another pane (F9). If the view is open elsewhere, the call answers with that pane and changes nothing |
| **`scroll.to`** | `top\|bottom\|item:<id>`, `--pane` | SCROLL(p) | The pane's `ListState` (`DESK:sd/pane.rs:92`), on a pane that isn't focused, with no glide. `bottom` follows the tail |
| `session.new`, `session.resume`, `session.rename` | `--cwd PATH`, `--pane`; `<chat> <name>`, `--expect` | SHOW/ADD, DAEMON (D3 adds create and resume to it) | D3: `create` and resume (`DESK:sd/app.rs:5042-5046`). Rename is the daemon's compare-and-set (F7). Section 4.2's wording is updated first |
| `find.open/step/close` | `<query>`, flags | In a pane that isn't focused | D3: the bar opens without taking focus, and closing it never moves focus (cf. F9) |
| `theme.set`, `accent.set`, `text.size`, `usage.range/host`, `runs.fold`, `session.favourite`, `block.pin/fold` | A value | APPEAR, LAYOUT(all), PERSIST | D3. Text size resizes every pane, so the freeze applies |
| `tab.reopen`, `tab.move`, `pane.join`, `pane.equalise`; `worker.open/step`, `file.open`, `image.open` | | SHOW, ADD, LAYOUT | D3. The worker, file and image verbs only watch (`DESK:sd/tabs.rs:57-67`) |
| `window.size`, `window.new` | | LAYOUT(all) | Later. `window.new` waits until a process can hold more than one window (F1) |
| `pane.focus` | — | — | **Not in v1.** Focus is the user's (§4.4) |

**Attach mode.** An agent-opened chat attaches in `Mirror`, as a user's click does. `Mirror` takes input ownership only when nobody holds it (F4), and the agent still can't type into the chat (§4.3). `Observe` would leave the user unable to type in a tab the agent opened.

### 3.4 Reads

- **`state [--sessions [--cursor C]]`**, built in one UI turn when asked (§5.3). For each window:
  - `rev`, `grant`, size, OS-active, minimized, the effective sides and the fold (§4.4), whether each side holds attention, theme and text size;
  - the focused pane, and the kind of element focused (`list`, `composer`, `find`, `palette`, `view`, `card`, `none`), never its content;
  - the split tree.

  For each pane: its tabs (id, kind, chat, label, worker, daemon-host file path, current, `needs_you`, `has_unsent`), `frozen`, `focused`, whether Find is open (its query only if an agent opened it), and its scroll (at bottom, following, top item). `--sessions` pages the daemon's chat list (100 per page, opaque cursor). Strings are capped (labels 120 B, paths 1 KiB). A reply is at most 64 KiB, with stated truncation.
- **`visible --pane P [--with-text] [--max-bytes N]`** (D4). Item ids and kinds in view. `--with-text` adds committed rows' text (2 KiB a row, N in all: 16 KiB by default, 64 KiB at most), marked `"untrusted": true`. Never presentation layers (§4.6).
- **`watch`** (D4): JSON lines; a queue of 256, then `{"ev":"lost"}` and a fresh `state`; it ends when the grant ends (§4.5).
- **`screenshot`** (D5): only after the masking contract of §4.6 passes its tests.
- **`commands [--all]`**, **`help <cmd>`**, **`log [--last N≤200] [--request-id R]`** (§4.6), **`instances`** (the relay's `info`), **`request-id`** (local: prints a fresh id, §3.6).

### 3.5 CLI ergonomics

**Syntax.** `synaps-desk [global flags] <noun> <verb> [positional] [--arg value]…`.
- **Global flags:** `--desk`, `--window`, `--pane`, `--tab`, `--target`, `--showing`, `--if-rev N`, `--wait DUR`, `--request-id ID`, `--timeout DUR`, `--profile`, `--socket`, `--human`, `--args '{…}'`.
- **`--wait DUR`** (default 5 s, at most 30 s) is how long a call may wait for a `busy` state to clear (a gesture, the lease, a pane that needs you). For `session.open`, it is also how long the reply waits for the attach to land. Waiting happens before admission, so a call that waits has not run.
- **Output.** One JSON object on stdout, always, including `request_id` and, once routed, the full `target`. `--human` prints a line instead. `watch` prints JSON lines.

```
$ RID=$(synaps-desk request-id)
$ synaps-desk --request-id "$RID" pane split --side right
{"ok":true,"request_id":"r1-9c41d2e0-5843210-7f3a…","result":{"pane":"p3"},"target":{"desk":"desktop-3fa91c…","window":"w1","pane":"p1"},"rev":418,"subject":"any","grant":"g5e0c…","life":{…}}
$ synaps-desk tab show t7 --if-rev 418
{"ok":false,"request_id":"r1-9c41d2e0-5843977-01bb…","error":{"code":"stale","message":"w1 is at rev 421"},"rev":421}      # exit 5
$ synaps-desk session open zero-17664 --split right --wait 10s
{"ok":true,…,"result":{"pane":"p4","tab":"t9","attach":"landed"},…}
```

`session.open`'s `attach` is `landed`, `pending` (the wait ran out) or `failed: <why>`. A retry returns the receipt as it stands now, so `pending` can become `landed` (§3.6).

**Deadlines.**
- `--timeout` defaults to `--wait` plus 10 s. The CLI sends `deadline_ms`.
- A call not admitted by its deadline answers `cancelled: deadline`: it did not run, so the same id may be resent.
- The CLI waits for the deadline plus 2 s. If no reply comes, it answers `timeout`: resend the same id (§3.6).

**Help.** `--help` gives usage, then the desk's commands by noun. `help <cmd>` gives args and effects. `commands --all` includes user-only Specs, marked. Without a desk, the CLI shows the cached listing (`~/.cache/synaps-desk/commands.json`), marked cached.

**Exit codes.** Each code maps to one exit; connection failures are listed too.

| Exit | Codes | Meaning |
|---|---|---|
| 0 | — | ok |
| 1 | `full`, `internal` | It ran and failed |
| 2 | `bad_request`, `bad_params`, `unknown_method`, `too_large`, `ambiguous`, `conflict` | Fix the call: args, size, target, or a request id reused for another operation or target |
| 3 | `no_desk`, `unavailable`, `wrong_daemon`, `duplicate`; connect refused; handshake failed | Nothing to talk to. The hint for `no_desk`: ask the user for "Let agents drive this window" |
| 4 | `not_allowed` (`why`: `user_only`, `off`, `stopped`, `grant_ended`, `focused_pane`, `id_predates_grant`) | Not permitted. When the id was seen before, `detail.outcome` tells what happened to it (§3.6) |
| 5 | `stale` | `--if-rev` or a rename's `--expect` failed |
| 6 | `busy` (`why`: `needs_you`, `unsent_text`, `gesture`, `pointer`, `attaching`, `restoring`, `no_room`, `fold`), `in_progress` | Later: `--wait` ran out, or another copy of the id is still waiting |
| 7 | `rate_limited`, `overloaded` | Retry after `retry_ms` |
| 8 | `not_found` | The target is gone |
| 9 | `unsupported` (`why`: `not_live`, `reveals_not_live`, `phase`), `protocol` | Not live, an older desk or CLI, or not in this phase |
| 10 | `timeout`; `unknown_outcome` (`detail`: `expired`, `desk_gone`, `relay_restarted`, `several_desks`) | Unknown. Read `state` and `log --request-id`; resend the same id where the detail allows |
| 11 | `cancelled` (`why`: `deadline`, `disconnected`; or `stopped`, `grant_ended`) | It did not run. The first two may be resent with the same id; the last two never run |

### 3.6 Retries: one id across bash calls

**The id** is `r1-<boot>-<ms>-<rand>`: 8 hex of the daemon host's boot id (Linux `/proc/sys/kernel/random/boot_id`, macOS `kern.boottime` rounded to whole seconds); that host's boot clock in ms (`CLOCK_BOOTTIME`; on macOS `CLOCK_MONOTONIC`, which Apple documents as counting sleep); and 32 hex of randomness. `synaps-desk request-id` prints one, and without `--request-id` the CLI mints one per invocation. The CLI and the relay read the same system-wide clock, so a genuine id is never from the future. The desk never compares the id with its own clock.

**The relay checks every id first.** From another boot, or older than **H = 15 minutes**: `unknown_outcome: expired`. From the future at all, or with a random part under 64 bits: `bad_request`.

**Three bindings, each immutable once made:**
1. **Birth (relay).** The relay stamps each grant with its own clock when a `desk.summary` first shows it. An id may start a new reservation only under a grant stamped **before the id was minted**; otherwise `not_allowed: id_predates_grant` ("mint a new id"). This covers every refusal that never reached a table (`rate_limited`, `overloaded`, `ambiguous`, `no_desk`, `off`). A relay restart re-stamps live grants as their desks reconnect, so older ids fail closed.
2. **Route (relay).** Before its first `desk.call`, the relay writes `request_id → {desk, window, grant}` to its routing log, kept until the id expires (mint time + H). Every later attempt goes there, under that grant, whatever its selectors say; a selector naming another target is `conflict`.
3. **Entry (desk).** The desk reserves under the pinned grant only if that is still the window's live grant; otherwise the entry is created terminal (`cancelled: grant_ended`). No entry is deleted before it expires.

**An entry** is one fixed 256 B record: the key (28 B); `op`, a 16 B hash of `cmd`, the canonical args, `if_rev` and the target as given; the grant, window and resolved target; the state, waiter count and latest deadline; the expiry; and a 128 B receipt (code, ids created or used, `rev` after, attach state). **States:** **Waiting** (reserved, not admitted); **Refused** after reservation (`busy`, `stale`, `not_found`, `full`, `rate_limited` on attach, `not_allowed: focused_pane`, `unsupported`); **Committed**, with its receipt; **Cancelled** (`deadline`, `disconnected`: retryable); **Dead** (`stopped`, `grant_ended`: terminal).

**Lookup at the desk,** in the UI thread (§5.3):

| Found | Same `op` | Other `op` |
|---|---|---|
| Nothing | Charge the reservation bucket. Reserve as Waiting if the pinned grant is live; else create the entry Dead | — |
| Waiting | Join: the waiter count goes up, and one outcome answers every waiter | `conflict` |
| Refused or Cancelled, grant live | Waiting again, judged afresh | `conflict` |
| Refused or Cancelled, grant ended | Dead: `cancelled: grant_ended`, with `detail.outcome` | `conflict` |
| Committed | Replay the receipt, with `replayed: true` | `conflict` |
| Dead | `cancelled` again, with its `why` | `conflict` |

**Waiters.** A Waiting entry becomes `cancelled: disconnected` only when its **last** waiter's connection closes. A waiter whose own deadline passes while others still wait gets `in_progress`, never `cancelled`, since the attempt may still run. The entry's deadline is its latest waiter's.

**The claim.** An id commits at most once on a desk; only under the grant that was live when it was minted and first reserved it; never after that grant ends; and never on a second desk while the desk holding it is connected. **Not claimed:** exactly-once when the holding desk has gone and a caller names another desk by hand. A restarted desk is a new desk: the log answers `desk_gone`, and the birth rule refuses the id under the new process's grant. What the old desk committed persists as the user's layout (§4.5) and is never applied twice.

**Retention and capacity.**
- Desk entries live H + 2 minutes of the desk's monotonic clock from reservation; a suspended desk keeps them longer, the safe side.
- Only the reservation bucket creates entries: per desk, shared across grants, bursts of 20 then 2 a second (§4.5). So at most 20 + 2 × 1,020 = 2,060 entries exist at once. The cap is **2,112 records**, at most 640 KiB with the index and allocator overhead, measured (§6). At the cap a new id gets `overloaded` and no entry; the birth rule covers it.
- The relay's log gains one entry per first route, at most 4 a second relay-wide: at most 3,620 within H, against a cap of 4,096 (at most 320 KiB, measured).

**Which desk a retry reaches.**
1. **In the log:** the pinned desk, or `unknown_outcome: desk_gone`.
2. **Not in the log, minted after this relay bound:** new, routed by §2.5 after the birth check.
3. **Not in the log, minted before** (the relay reloaded): `desk.seen` to every connected desk, waiting 1 s. One holds it: there, and its binding re-enters the log. Several: `unknown_outcome: several_desks`. None: `unknown_outcome: relay_restarted`, and the birth rule already bars a fresh run. A desk still reconnecting can't answer, so the relay never guesses.

**Reads** are never reserved, cached or logged for routing.

---

## 4. Security and consent

### 4.1 The boundary, plainly

- **On the daemon host, nothing new.** A same-uid process can already attach to any chat and submit, read every journal and run `synaps`. The lane never sends input (§4.3), so it adds no power there.
- **v1 has no caller identity.** Any agent, worker or script on the daemon host can drive an Any window. Nothing short of an OS sandbox stops a hostile same-uid process, and v1 doesn't pretend otherwise.
- **What is new, and what §4 protects:**
  - **the desk's machine:** an agent on avante can reach bella's screen;
  - **the user's attention, keys and pointer:** things can move under their hands.
- **What leaves the desk:** only the export model of §4.6.

### 4.2 Modes

| Mode | Who | Where | Lifetime |
|---|---|---|---|
| **Off** (default) | Nobody | — | — |
| **Any** | **Every caller that reaches the lane** (§2.4): this chat, other chats, workers, plain programs, and callers through a forward | **One window**, switched on by hand | **This run only.** It ends at STOP, when switched off, or when the process exits. **Never saved** |

- **Switching it on is user-only:** from the palette row, or Settings › Agent control › This window. The operator's gate `extension.cards.control` must also be on; otherwise the row says `no control lane on avante`.
- **The row tells the whole truth.** This is Shady's wording, kept:
  > **Allow any caller on avante to control this window.** Any agent, worker or program using your avante account, including other chats and callers through its forwards, can rearrange the unfocused parts of this window and read its layout, chat and tab names, and control activity. This is not limited to this chat. Drafts and secret inputs are never exposed. Callers can't type, send, answer prompts, halt chats or move your focus. Changes they make are kept like your own. This lasts until you press STOP, switch it off, or close this window. It is not remembered.

  The host and account shown are the proven daemon's (`Welcome`), never a name a caller supplies. The row says STOP stops **this window**.
- **What switching on does:** it mints a grant id, starts the control thread, and shows the chip. The grant can be used once the relay has stamped it (§3.6).
- **Consent is never saved.** There is no `AppKey` for it, so a relaunch is Off. Arrangements that agents commit are saved like any other layout (§4.5).
- **No consent prompts (§9-8).** An out-of-scope call gets `not_allowed`, with a hint naming the row.
- **Later phases update this text first.** D3 adds starting runtimes and D4 adds text reads; each must change the row before it ships.

### 4.3 Never: the user-only list

| Never, for any chat | Why | Touches |
|---|---|---|
| Send text: composer send or steer, card answers, block hand-backs and restores, dismiss or show notices, worker steers. **No typing into any field, even unsent** | It is a message the user didn't write | `DESK:sc/client.rs:1094-1104`, `:1143`; `DESK:sd/app.rs:5468` |
| Answer, allow or deny any permission or secret prompt; allow-all; `/confirms` | It is the user's control over tools | `DESK:sc/client.rs:1112-1121`; `DESK:sd/app.rs:6540` |
| Halt a turn, cancel a worker, end, delete, forget or purge a chat or a page | It destroys work | `DESK:sc/client.rs:1106`, `:1156`; `DESK:sd/app.rs:8738-8745` |
| Engine slash commands; change model or thinking | A chat's own config | `DESK:sd/palette.rs:223-235`, `:1111-1112` |
| Any account act. Today the only one is the auth state's `clear`, which drops cooldowns | Identity and money | `DESK:sd/accounts.rs:1-3`; `DESK:sc/client.rs:1083-1092` |
| Any settings row except the panel toggles of `panel.set`; DAEMON CONFIG; Agent control itself (Any, STOP) | They silence warnings, redirect reads, or widen scope | `DESK:sd/settings_saved.rs:35-36`, `:39-41`, `:44`; `DESK:sd/settings_view.rs:4-7` |
| Take over input; attach in any mode but `Mirror`; resume or create, by any path, fallbacks included; change a chat's read state, arriving or departing | Input ownership; starting runtimes; the user's own record of what they've seen | `DESK:sd/app.rs:4670`; F22, F24, F25 |
| Open the palette; **move focus anywhere**; change the focused pane's tabs, scroll or shown view | It chooses where the user's next key goes | F19; §4.4 |
| Close anything that holds unsent text | It destroys the user's text | F10 |
| Quit, close the window, clipboard, OS notifications | The user's machine | — |

### 4.4 Effect admission, and what it guarantees

**The gates** apply in the UI turn that commits, to every part of the plan (§3.2):
- **G1, the focused pane is the user's.** No SHOW, ADD, REMOVE or SCROLL of the focused pane, and no side may close while it holds the focus holder. A LAYOUT change that moves or resizes the focused pane is allowed, subject to G2 and I4. Otherwise `not_allowed: focused_pane`.
- **G2, freeze.** A pane is **frozen** while any of its tabs needs you: NEEDS YOU or ASKED by `Model::fact` (F21), a secret prompt, or a non-zero `awaiting_input` (`DESK:sc/protocol.rs:941-943`). No part of a plan may SHOW, ADD, REMOVE or SCROLL a frozen pane, or change its absolute rect, moving included. A **side holds attention** while the rail shows a NEEDS YOU or ASKED row (`DESK:sd/rail.rs:24-32`) or the right panel's NOW names a prompt or a card (`DESK:sd/agent_rail.rs:30-33`); it may not close. Otherwise `busy: needs_you`.
- **G3, unsent text.** Nothing removed may hold unsent text of any kind (F10). Otherwise `busy: unsent_text`.
- **G4, something under way.** The call waits as a timer, up to `--wait`, then answers `busy`. `gesture`: a press, drag or divider grab (`DESK:sd/app.rs:7314`); an IME composition; a menu, the palette, a popup, or a naming row, which an attach would close (F25); a layout or panel flight (F27), so a cut never interrupts the user's own motion. `attaching`: the user's own attach, resume or open by name in flight in a pane the plan shows into. `restoring`: a restore not yet settled (`DESK:sd/tabs.rs:646-649`). These keep the UI coherent; they are **not** the safety argument.
- **G5, the lease** (F13): the call waits while the pointer is over a region it changes.
- **G6, live only.** A SHOW may reveal only a chat live in the latest list, or already attached in another pane. Otherwise the call is refused and nothing changes (`unsupported: not_live` / `reveals_not_live`).
- **G7, the fold.** A plan that would fold or unfold the split gets `busy: fold`. Agents never change which panes are drawn.

**The effective layout (R3-3).** Painting draws what fits, not what was asked (F26). One pure function, `effective(width, height, panels, tree, clamp) -> Layout`, returns both sides (open with a width, or a strip), the fold, and every pane's absolute rect and whether it is drawn. D1 extracts it from `sides` and `pane_yields`, and render calls it, so planning and painting can't disagree. Every plan computes `Layout` before and after, and derives LAYOUT(Δ):
- a side that closes, explicitly or by yielding to the split, gets G1 and G2's side rule;
- every pane whose absolute rect changes, including one a side only moves, gets G2 and joins the changed regions;
- a change to the fold, or to any pane's drawn flag, is G7.

The agent's `panel.set` changes only the side it names: where `toggled` would fold the other side to make room, the call gets `busy: no_room`, and only the named side's key is saved. A split that makes the right panel yield is allowed if that side holds neither attention nor the focus holder.

**The agent navigation path (R3-2).** Every agent verb that changes what a pane shows uses this one path, never `reconcile(None)` (F24): `session.open` in both forms, `tab.show`, `tab.close`'s reveal, and `view.open`.
1. **Plan** on a copy of the pane's `Tabs`: which tab is current afterwards, and its chat. G6 applies.
2. **Commit** in the pane through `in_pane`: the tab change, then `reconcile_agent`, which stashes and loads as `reconcile` does but calls `attach_agent`, not `attach_tab`. It has **no `AttachGate`**: the attach goes in this turn, so no deferred continuation exists (`DESK:sd/app.rs:4683-4712` never runs for it). It has **no fallback and `open: false`**, so the `named.attaching` slot holds nothing that could resume (`DESK:sd/model.rs:1280-1287`, `:2218-2225`). Its seq is recorded as **agent-origin**, with the pane and tab incarnations it is for.
3. **Read state never moves on an agent's account, coming or going (R4-1).**
   - **Today,** `stash` and `leave_for_close` both reach `switch_out`, whose first act is `saw_active` (`DESK:sd/app.rs:4466`, `:4518`; `DESK:sd/model.rs:1425-1426`). That advances the leaving chat's `seen` baseline (`:1553-1566`). A landing does the same for the chat it replaces (`:2059-2060`), and so does `Event::Detached` (`:2207-2208`).
   - **The read hold, for departures.** D1 moves the private `seen` and `unread` (`:432-437`) into a `ReadBook`. Its writers are today's only ones: `saw_active`, "opened: read" (`:2061-2063`), the poll (`:1910-1922`) and the prune (`:1569-1574`). While the book is **held**, `saw_active` and "opened: read" do nothing. It is held (a) for the whole of every agent-origin UI turn, by a guard `LaneCx` opens and drops, so `pane.close`, a last tab's close, `stash`, `repoint`, `release_live` and every detach are covered by whatever path they take; and (b) while handling the events of a seq with agent provenance: one `attach_agent` sent, or one an agent-origin turn released (`DESK:sd/app.rs:4523-4524`, `:4728-4730`; `DESK:sd/pane.rs:1662-1663`). Provenance is a set of at most `2 × ATTACH_MAX`. An entry goes when its seq detaches, or when a human selects its tab, which also ends `agent_shown`. Polls and human turns are never held, and no hold outlives its turn or its seq, so normal tracking resumes once the user picks the tab.
   - **`agent_shown`, for arrivals.** A tab an agent brings in is `agent_shown` until a human selects its pane or tab. Until then, `saw_active` skips it and the poll judges it as if it were off screen (`:1900`, `:1905-1908`).
   - **The effect.** An agent's departure leaves the chat's baseline where the last poll left it, so the next poll marks anything newer unread (`:1910-1916`). That may include a message the user glimpsed in the last poll interval: an agent can make a chat look unread, never read. That's the safe direction.
4. **The tripwire.** In an agent-origin turn, and while handling an agent-origin seq's events, the model's effect sink drops `Effect::Resume`, `Effect::Create` and every input command. Test builds panic; release builds audit and answer `internal`. Whatever the reused methods do, no runtime starts and no input leaves.

Every attach this path sends is charged to the attach bucket and to `ATTACH_MAX` (`DESK:sc/client.rs:1180-1182`); past either, `full: attachments`. A detach-only plan isn't charged.

**Cuts (R3-4).** The agent's split, close, panel and scroll handlers run with springs suppressed in the regions they change until the next drawn frame, the path Reduced and Off motion already take (F27): no `fly_split`, `fly_close`, panel flight, yield ride, tab-strip spring or scroll glide. Each changed region then carries the change mark (below). **Why cuts rather than "wait until settled":** a cut presents one state, the plan's after-state, so there is no in-between frame to test, nothing is moving when a prompt arrives, and no geometry is left to finish after STOP. The user's own gestures keep their motion.

**The change mark (D-C).** A cut is easy to miss, so each region whose generation an agent change bumps (below; landings included) carries a static mark:
- **Look.** Four corner brackets inside the region: 2 px thick, 12 px arms (a quarter of the side on regions under 48 px), inset 2 px. The shape is unlike any focus ring or selection, so it never reads as focus moving. It's painted over the region's content and under menus, popups, the palette and the chip.
- **Colour.** A new theme role, `agent_mark = f.mark("agent_mark", t.claude_label, &[canvas, chrome])`, beside `run_mark` (`DESK:sd/theme.rs:1254`): the theme's agent colour (`r.agent`'s source, `:1179`), floored to 3:1 (`MARK`, `:62`) on both grounds it is drawn on. It never takes the user's accent, which colours `focus` (`:1085`, `:1255`). A theme change recolours it on the next frame, like any role.
- **Duration.** 1 s, counted from the first presented frame that draws the region at the marking generation, which is the frame re-aim keys on, so a slow first frame never shortens it. Another agent change to the region restarts it. It ends as a cut: one frame shows it, the next doesn't; there is no fade. One timer per window is armed for the earliest end, and there's none while no mark exists. A mark outlives STOP until its 1 s is up (§4.5); it reports and never acts.
- **Inert.** Paint-only quads (`GPUI:src/window.rs:5140`), with no hitbox (`:5900`), id, cursor, tooltip or listener. Showing or ending a mark bumps no generation, counts as no motion, and changes no hit-region bounds, so re-aim, `JUST_MOVED` and the observation check below never see it.
- **Motion levels.** Identical under Full, Reduced and Off, because nothing in it moves. A user who reduced motion needs the cue at least as much.
- **Cost.** At most 11 marks (9 panes, 2 sides), no allocation per frame, and nothing when Any was never on.

**Re-aim, by presented generation:**
- Each region (each pane, the rail, the right panel) has a generation. Every agent change to it, landings included, bumps the generation and **unpoints** the region: presses there need a re-aim. In paint, a region records the generation it was drawn at and whether anything in it still moves. GPUI draws and presents in one frame callback (F29), so an input event handled after it comes after that frame was presented.
- A pointer move inside a region **re-aims** it only if handled after a drawn frame showed the region at its current generation with nothing moving. A press acts only in a re-aimed region, and at least `JUST_MOVED` (600 ms) after that frame; otherwise it does nothing, once, and says `this moved just now`. The 600 ms damps physical lag; the order of events is the guarantee.
- A later agent change unpoints it again. A press already down stays bound to its target until release (F13). The chip and STOP are never unpointed.
- **Checked by observation too:** a region whose hit-region bounds differ between the last frame before an agent commit and the first after is unpointed even if the plan didn't list it, and the oracle fails.

**The invariants,** each a predicate on one agent step:
- **I1** No agent-origin turn sends a daemon input command, a resume or a create.
- **I2** No user text changes or is lost.
- **I3** Attention is kept: no agent step changes a frozen pane's absolute rect, shown tab, strip or scroll, hides a side holding attention, or writes any chat's read state (`seen`, `unread`), arriving or departing.
- **I4** The key destination `D` is unchanged: the focused element; the focused pane; and that pane's current tab, tab list, view, Find bar and **scroll anchor** (following the tail, or its top item). Reflow from an allowed resize may change pixel offsets, never the anchor. A focused pane holding a card is frozen (G2), so no resize brings a card's keys on screen.
- **I5** No scope or safety setting changes. **I6** Only export types leave the desk.
- **I7** No press activates a control in a region an agent changed until the region is re-aimed.

**How each is kept.** I1: `LaneCx` exposes only `attach_agent` and D3's daemon ops, and the tripwire backs it. I2: G3, G4, and no writer into user fields. I3: G2, G7, and step 3's read hold and `agent_shown`. I4: G1 and the plan type; in test builds any `focus` call during an agent turn or agent-origin landing panics. I5: `LaneCx`'s only setters are the panel keys, and a `USER_ONLY` handler panics in test builds (#57's trick, `agent_bridge.rs:124` at `9c99475`). I6: §4.6. I7: cuts and re-aim.

**The guarantee.** No irreversible activation (send, steer, answer, approve, deny, Allow all, halt, or closing written text) results from an agent step without a **later explicit human selection of its destination**.
- **Keys.** Every irreversible key acts only in the focused pane: composer Enter (`DESK:sd/app.rs:3006-3011`); card Yes and No, Esc included (F19); Space on Allow all; the secret field's Enter and Esc; Esc Esc to halt. An unfocused pane's card is click-only (`DESK:sd/app.rs:10420-10422`). By I4 no agent step changes which pane, tab or element that is, so every such key acts where the user's own last selection put it, at any delay.
- **Navigation keys.** Alt+N or F6 can reach a pane an agent made, but moving focus is itself the human selection. Focus lands in the composer (`DESK:sd/pane.rs:1107-1135`), and a prompt there still needs an Esc out and a second, armed key (`DESK:sd/app.rs:11752-11758`).
- **Pointer.** Approval controls sit on cards, whose panes are frozen (I3). Any other control an agent moved needs a re-aim at the presented frame (I7).

**Why this holds for any sequence.** I1–I7 are checked per agent step, and admitted steps keep them by gate and by type. User steps are unrestricted, and they are exactly the human selections the guarantee asks for. §6's oracle checks each step, and compares key behaviour only within segments between human selections.

### 4.5 Accountability: the chip, STOP, lifetimes, persistence

- **The chip** sits in **reserved chrome**, a slot at the left of the top bar that layout never gives away (`DESK:sd/chrome.rs:802`): fixed high-contrast colours, at least 12 px, drawn above menus and the palette. Narrow windows shrink it to `■ STOP`; it never disappears.
  - With Any on it shows **`◇ ANY CALLER · STOP`**, brightening while a call waits or commits and for 20 s after. A read adds a dot for 10 s; the label and STOP never change.
  - Its menu lists recent calls: command, outcome, and "caller not authenticated; connection pid N". Never an agent's name.
- **STOP** is the chip's button, Ctrl+Alt+Q (Cmd+Alt+Q; the clash test checks it) handled at the window root before any focused element, and a palette row. No arming delay. It stops **this window** (= this process, F1); another desk keeps its own.

| Lifetime | Starts | Ends | What ends with it |
|---|---|---|---|
| CLI connection | `hello` | Close; 30 s not reading; 60 s idle | Its watches, and its waiter on each Waiting entry (§3.6) |
| Desk connection | `desk.hello` ok | Close, relay reload, `wrong_daemon` | Every Waiting entry → `cancelled: disconnected` (retryable); watches; the relay's summary |
| Request entry | Reservation (§3.6) | Expiry, H + 2 min | — |
| **Grant** | The user switches Any on | Off, STOP, process exit | Waiting and Refused entries → Dead (`stopped` / `grant_ended`); watches; unwritten read replies (below) |
| Lane (control thread) | The first grant | The last grant ends | The socket and queues; the table lingers to expiry |
| Relay | Bind | Reload, exit | The routing log, the grant stamps, every desk connection |

**Admitted means committed.** One UI turn re-resolves the target, checks the entry's grant is the window's live grant, plans, gates and commits; if anything fails, nothing changes. So nothing admitted is left to revoke.

**STOP runs in one UI turn** (at most 16 ms with every queue full), the **linearization point**; every admission is a UI turn too, so each lies wholly before or after it. (1) Every grant ends and `desk_epoch += 1`, stored into the atomics the control thread reads. (2) Every Waiting or Refused entry becomes Dead (`stopped`): it did not run and never will. (3) Timers check the epoch first. (4) Watches end with `{"ev":"end","why":"stopped"}`. (5) The control thread is told to close the lane; the UI never joins a thread or flushes a file.

**After STOP, only four things may happen:** the first frame drawing a cut committed just before it (no geometry continues, §4.4); the landing of an attach committed before it, content only, in its own tab incarnation, audited `landed_after_stop` (§5.5); the change marks of committed changes and of those landings, each shown once for its 1 s (§4.4); and **saves of committed arrangements** (PERSIST), `SAVE_DELAY` later, off the UI thread (F28).

**Persistence, plainly.** Consent is never saved, so no save can revive a grant and a relaunch is Off. Arrangements agents commit are saved exactly as the user's are, and the next launch restores them as the user's layout. That's deliberate: they are visible and undoable, and suppressing the save would fight the scheduler that runs from render. STOP doesn't undo them.

**Read replies after a revoke.** `state`, `log` and `commands` are built in a UI turn under a live grant, and the control thread checks the grant atomic **immediately before writing**. If it moved, the payload is dropped and the reply is `not_allowed: stopped` or `grant_ended`. A write whose check came before the store is ordered before STOP. Watch events are checked one by one.

**The global stop is the operator's:** `extension.cards.control=false`, then `synaps daemon reload-extension cards`. Settings › Agent control says so.

**Rate limits,** per desk unless stated, with where each is charged:

| Bucket | Charged at | Limit |
|---|---|---|
| Arrival | Every `call` frame, in the control thread, before the UI sees it | 40 a second |
| Reservation | Every new table entry (§3.6) | Bursts of 20, then 2 a second, shared across grants |
| Attach | Every commit whose plan has `DAEMON(attach)`; a detach-only plan isn't charged | 12 a minute |
| Reads | Arrival (reads never reserve) | `state` 10 a second, `visible` 4, `commands` and `log` 2 |
| Watches; relay | Opening one; a first route (log insert) | 4 open; 4 a second across all desks |

Exceeding one gives `rate_limited` with `retry_ms`. Refusals and cancellations refund nothing.

**Audit.** One line per call, allowed or refused: time, desk, window, grant, epoch, `request_id`; `subject: any` and "caller not authenticated; connection pid N"; the command, its args redacted (§4.6) and its effects; the outcome, `rev` before and after, and the time taken. At most 8 arg fields, depth 2, 256 B each, 2 KiB a line. A 512-line ring (at most 1 MiB) and a file beside the settings file (1 MiB, two generations), written off the UI thread. Settings › Agent control › Activity shows it. It is a record, not forensics: the same uid can edit it.

### 4.6 Privacy: the export model

Every read builds an **export type**: a struct whose fields are newtypes with a declared source. Examples are `TabId`, `ChatName` (daemon data), `DaemonPath`, `DeskHost` and `Len`. No export type has a `String` field, and no newtype can be built from a desk surface outside this table. **Provenance is a type, checked by the compiler.**

| Surface | Exported |
|---|---|
| Composer drafts; card answers in progress; block edit drafts and draft docks (F10); naming rows; settings fields being edited | **Never.** Only `has_unsent: true` |
| The secret input and every prompt input | **Never.** Only `needs_you: "secret"` |
| The user's Find query | **Never** (`query: null, by: "user"`). A bar an agent opened returns its own query |
| Desk-local strings: the settings-file path, env, paths, the user's name | **Never.** The one desk-local string exported is `DeskHost`, the desk's short host label (≤ 64 B, sanitized), in `instances` and `state` |
| DAEMON CONFIG values; the Usage page's ACCOUNTS block | **Never** in v1. Usage figures yes |
| Chat names, titles, cwd, the session list; file tabs' paths (`DaemonPath`: the daemon host's, as the wire carried them) | Yes: daemon data, readable by any same-uid process anyway |
| Committed transcript rows, tool names, inputs and result previews; file-tab text (`DESK:sd/fileview.rs:1-17`) | Only with `visible --with-text` (D4), marked untrusted |
| Clipboard, notifications, other apps | **Never** |
| `log` | The window's entries. Free-text args (queries, names, cwd) appear as **`{len}` only**: no hash, so a low-entropy name can't be guessed offline. Ids and enums appear verbatim |

- **Screenshots (D5)** wait for a contract. Every sensitive element in the table is **tagged at paint time** in the scene being captured, and the mask comes from that same scene, applied before encoding. The capture **refuses** if any tagged bounds can't be resolved, or the frame isn't settled. The PNG goes to `--out` (8 MiB at most). Under Own (§8), the mask also covers every chat out of the caller's scope.
- **Tests.**
  - A sentinel goes into every surface in the table and must be absent from every read, event and log line, including derived values: no length outside `Len` fields, and no hash anywhere.
  - A compile-fail test proves that an export type can't take a raw `String`.

### 4.7 Prompt injection

- **Structural refusals** come first: user-only commands are refused before their args are parsed.
- **Agent text never becomes chrome:** queries and names are capped and sanitized with `cards_spec::sanitize`. Chat names are held to `[a-z0-9-]{1,40}` (`DESK:sc/client.rs:1063-1067`).
- **Other chats' text is data:** bounded and marked untrusted.
- **No self-widening:** there is no prompt to wear down, and Any is switched on only by the user.
- **The blast radius of an injected agent anywhere on the daemon host, while a window has Any:**
  - **it can:**
    - open live chats into panes the user isn't in (rate-limited);
    - show, close or scroll tabs there, unless frozen, holding a draft, or revealing a chat that isn't live;
    - split, close panes and set panels, unless that moves a frozen pane, closes a side that holds attention, or changes the fold;
    - read structure, and leave arrangements that persist like the user's own;
  - **it cannot:** send, approve, end, type, move focus, touch the focused pane's tabs or scroll, hide anything that needs you, close unsent text, start a runtime, change what is read or unread, or act on a window without Any.

---

## 5. Concurrency

### 5.1 The user goes first

The gates of §4.4 apply by effect. Reads never wait.

### 5.2 Several agents

- **One subject.** v1 can't tell agents apart (§2.4), so it has no driver lease. That lease was keyed on the per-call identity Shady showed broken (R2-2).
- **One mutation per window per UI turn.** Plan, gates and commit run in one turn, so two calls never interleave inside a command.
- **Agents coordinate by `--if-rev`:** read `state`, act with `--if-rev`, and re-read on `stale`. The chip's menu shows the pid behind each recent call, for the user's benefit.

### 5.3 The thread contract and its bounds

- **The control thread** runs off the UI thread. It owns the socket, framing, parsing and arg validation (the arg specs are static data), the arrival and read buckets, each connection's waiters, out-of-order reply writing, and the **fences**: the per-window grant atomics and `desk_epoch`, checked before any read reply or event is written. It holds no UI snapshot and no replay state.
- **The UI thread owns the replay table,** a plain struct in `AppView` with no lock. It takes **one call per turn** from a bounded channel. In that turn it looks up or reserves the entry, resolves the target, checks the grant, plans, gates, commits and writes the receipt. STOP marks entries in its own turn. Replies go back over a channel, so no lock is ever held across a socket write or a UI wait. Because `AppView` owns the table, it outlives the thread.
- **Budget:** at most 1 ms typical and 4 ms worst per turn, on the 10k-item fixture and on 9 panes × 500 tabs. A measured test fails the build past it. `state` (at most 64 KiB) is built in one turn and never cached.
- **Waits** are timers that re-queue the call, and **landings** are events. Neither ever blocks the UI.

| Bound | Limit | When exceeded |
|---|---|---|
| Waiting calls per window / per desk; waiters per entry | 8 / 32; 8 | `overloaded` |
| In flight per CLI connection | 4 | `overloaded` |
| Request frame | 64 KiB | `too_large` |
| Replay table | 2,112 records of 256 B; at most 640 KiB with the index, measured | `overloaded`, with no entry (§3.6) |
| Routing log (relay) | 4,096 entries; at most 320 KiB, measured | `overloaded`; the relay rate keeps it under, and that is tested |
| `desk.seen` fan-out | 8 desks, 1 s | A desk that doesn't answer counts as "not here" |
| Pending output per CLI connection / relay-wide / desk-side | 1 MiB / 16 MiB / 4 MiB | Stop reading that connection / `overloaded` / `overloaded` |
| Connections | 64 CLI, 8 desks | Refused at accept |
| A peer that doesn't read; an idle CLI; the handshake | 30 s; 60 s; 2 s | Closed |
| STOP | At most 16 ms on the UI thread, with every queue full | Measured |

- **Find (D3).** `find_open` rebuilds its corpus on the UI thread (`DESK:sd/find_view.rs:797-798`, `:973-1008`). Before Find joins the lane, D3 must cancel superseded searches, limit them to 1 a second per desk, and measure the rebuild on the large fixture, moving it off the UI thread if it busts the budget.

### 5.4 Stale state

- **Ids are never reused** (§2.1). An action on `t7` or `p3` hits exactly that object, or gets `not_found`.
- **`--if-rev N`** is checked against `rev` computed in the commit's own turn (§2.2); otherwise `stale` with the current `rev`.
- **Rename** (D3) uses the daemon's own compare-and-set (F7).

### 5.5 Completion and landings

- **Committed means** the desk's part is done: the tab exists, and the attach was sent in that turn, never deferred (§4.4).
- **A landing is bound** to its agent-origin record `(pane incarnation, tab incarnation, attach_seq)`. It fills the tab only if all three still hold: the pane exists, that tab incarnation is still its current tab, and the store still wants that seq (`DESK:sd/live.rs:275-277`). Otherwise the landing is obsolete: it is ignored, and the receipt says `superseded`. An obsolete answer never fills whatever now occupies that slot.
- **The restricted handler** runs under the read hold (§4.4): neither "opened: read" nor its `saw_active` of the chat it replaces runs (`DESK:sd/model.rs:2059-2063`). `tabs.attached` runs only when the landed chat is the tab's own (`DESK:sd/tabs.rs:1050-1052`). If the daemon hands back another chat (a new id), it is detached and reported as `failed: moved`. No tab is renamed, merged or removed.
- **A failure keeps the tab.** Today a plain attach that fails only sets `last_error` (F25), and with no fallback in the slot, nothing resumes. D2 tests both.
- **Not re-gated, by design.** A landing has no layout or focus effect left to gate. A prompt that arrives with the content is attention appearing, which I3 allows. The pane's generation goes up, so re-aim applies (§4.4).
- **The receipt** becomes `landed`, `failed: <why>` or `superseded`, and a retry sees the current one.
- **A connection lost after routing** gives `timeout` at the CLI. Resend with the same `--request-id` (§3.6).

---

## 6. Phasing and tests

The order is **C1 → D1 → D2** (the first slice, usable from D2), then D3, C2/D4, D5 and C3/D6. Own is a separate track (§8).

| PR | Repo | Contents | Useful alone because | Tests |
|---|---|---|---|---|
| **C0** | cards | This design, as `docs/control.md` | It fixes the contract | — |
| **C1** | cards | **Spec** `cards_spec::control`: frames, the target grammar, the code↔exit table, limits, the `op` normalization, the request-id grammar. **Relay** `cx/control/`, on its own threads: roles, hello, lifetimes, duplicates, grant stamps and the birth rule, the routing log pinned before forwarding, `desk.seen`, out-of-order replies, bounds. **CLI** `synaps-desk` (with `request-id`) and the **skill**. `proof.rs` keeps `boot_id`. One manifest config key, and no permission, hook or tool | Infrastructure, labelled as such, and testable end to end against a fake desk | Spec goldens. Relay tables. Family 1's relay side. The clock canary on Linux and macOS |
| **D1** | desk | The registry seed: Specs with effects and agent variants for D2's commands, plus the palette rows and keys they replace. `effective()` extracted from `sides` and `pane_yields`, with render calling it. The scoped cut primitive, unused. `ReadBook` with its hold, never set. No behaviour change | Drift ends for those commands, and painting and planning share one layout | Drift tests. The palette, key and split motion suites pass unchanged. **D1's gates,** below |
| **D2** | desk | **The first slice.** The lane client (Unix). Any per window, with the disclosure row, and no saved key. Gates G1–G7, the navigation path, the read hold, the tripwire, cuts, the change mark and re-aim. Fences, the epoch and STOP. The replay table. Audit and `log`. The chip. Reads: `state`, `commands`, `log`. **Verbs:** `session.open` (live chats), `tab.show`, `tab.close`, `pane.split`, `pane.close`, `panel.set`, `view.open`, `scroll.to`. The launcher's per-launch folder and forward | **Agents arrange the user's window:** chats side by side, Usage or Settings up, panels, scroll. Every action is gated, visible, stoppable and safe to retry | All five families below; the policy table; the measured budgets |
| **D3** | desk | Every `AppAct` and key becomes a Spec, and `AppAct` is deleted. `session.new`/`resume`, rename, agent Find, appearance, worker, file and image verbs, each with §4.2's text updated | One table for the whole surface | Drift over everything; the families grow with each Spec |
| **C2/D4** | both | `watch`, `visible` | Agents observe and react | Event order, `lost`, the end at grant end, read bounds, sentinels |
| **D5** | desk + gpui-pre patch | `screenshot`, after §4.6's contract | Evidence without xdotool | Golden stills, tagged-mask tests, refusal when tags can't be resolved |
| **C3/D6** | both | The Windows pipe, Off and Any, and the id's clock from `GetTickCount64` | Windows desks | `windows-latest` |

**D1's gates,** copied from Shady's Round 4 appendix. They are tests to pass, not results yet; D2 doesn't start until they do.
- **`effective()`.** Today `pane_yields` consumes and reinstates `layout_clamp`, can replace `panes.tree` and `panes.drawn`, and sets `folded` (`DESK:sd/app.rs:10625-10659`); `pane_sides` keeps yields during a divider grab (`:10555-10572`).
  1. One calculation over immutable inputs serves admission and render. Planning can't consume a clamp or normalize the live tree by accident.
  2. If a restore needs a normalized tree or a new clamp, `effective()` returns that transition and the owning path applies it. No mutation hides behind the name.
  3. Equivalence covers restore and clamping, fold boundaries, yields, absolute pane rects and the drag hold, not just a wide window.
  4. With no grant, palette, key and layout motion behave exactly as today.
- **The scoped cut primitive.** `PanelFx` has `fly`, `moving` and `tie` but no scoped cut (`DESK:sd/chrome.rs:449-479`; its frame path `:1234-1326`), and the tab strip starts its own springs (`DESK:sd/tabstrip.rs:309-327`, `:353-363`). Reduced motion is the behaviour to match, not an API to reuse.
  1. Every changed region reaches its final geometry on the first drawn frame: split and close, panel yields and ties, tab strips, scroll, and the tabs `session.open` and `view.open` create.
  2. No stale spring, ghost, tie or render-time start moves anything on the second frame after the scope ends.
  3. The global motion setting never flips, and unrelated human motion isn't cancelled; G4 still waits for the user's affected flights.
  4. *(With the lane, in D2.)* Re-aim uses the latest generation actually drawn and presented, not a next-frame callback that runs before draw (F29).
  5. *(D2.)* Two commits before one frame; STOP before that frame; a landing that bumps the generation again. STOP stays outside the fence.

**The five trace families,** all gating D2:
1. **Retry and routing.** Every case gives at most one commit and the exact code of §3.6, each attempt from a **separate CLI process**:
   - a lost reply; a join while Waiting; the same id with another op or target (`conflict`); `cancelled: deadline` or `disconnected`, then a retry that runs once;
   - **R3-1's trace:** reserve, refused (`busy`, `stale`, `not_found`), STOP, a new grant, a retry of the same id: it never commits. The same for `rate_limited` and `overloaded` before reservation, and for an id minted while the window was Off (the birth rule);
   - two waiters: one disconnects (the other's attempt lives); one's deadline passes (`in_progress`, then the true outcome);
   - a relay reload, then a retry: one desk holds it, several (`several_desks`), none (`relay_restarted`), and with `--desk`;
   - a desk gone (`desk_gone`) or restarted (the birth rule refuses); ids expired, from another boot, from the future, or short;
   - the table and the log driven at their maximum rates: the caps are never reached.
2. **Effects and input, segmented differential.**
   - **Fixture:** a permission prompt, a secret prompt, a wait card and an open card; drafts in every composer, a card answer, a block edit, a naming row and a settings edit; an ended chat in a background tab and an ended neighbour beside a shown tab; a rail NEEDS YOU row for a chat in no pane, and a NOW naming a prompt; a window where only one side fits; layouts at the fold's edge; the pointer parked over Send, tab ×, Allow and rail rows.
   - **User events** (key down and up, held repeats, IME start and commit, press, drag, release, wheel, pointer moves) interleave with random D2 verbs.
   - **After every agent step and agent-origin landing:** `D` is identical, scroll anchor included; no frozen pane's rect, tab, strip or scroll changed, and no side holding attention closed; the unread set and seen baselines are unchanged; no `Resume`, `Create` or input effect left; the fold didn't change.
   - **R4-1's trace.** A human-shown chat B, in a pane that is no longer focused, gets a message or ends a turn after its last baseline. From that state, separately: the agent closes B's pane; shows another tab in it; closes B's tab, shown and as the last. `seen` and `unread` are unchanged after the step, after B's `Detached`, and after any landing; the next poll then marks B unread. Again with B's store shared by two panes. And after a human selects B, ordinary tracking is back.
   - **The change mark.** It is on the first presented frame of a change and still at 999 ms, gone on the first frame from 1000 ms, restarted by a second change, and a full 1 s after a 300 ms first frame. It looks the same under Full, Reduced and Off. The pointer cases below run with the mark painted and with it compiled out, with identical outcomes and hit-region bounds. `agent_mark` meets 3:1 on canvas and chrome in every bundled theme (`ROLE_NAMES`, `DESK:sd/theme.rs:874-877`). No timer is left after the last mark ends.
   - **Segments.** The trace is cut at each human destination selection (a focus change, a tab click, a view or Find the user opens). Each segment re-runs from its own start state with and without its agent steps. A fresh **Esc, Ctrl/Cmd+Enter, Space on Allow all, Tab, secret-field Enter, composer Enter or Esc Esc**, 0 ms, 1 ms, 801 ms and 10 s after an agent step, reaches the same handler and target in both runs. Later history need not match.
   - **Pointer:** a parked press in a changed region does nothing, at any delay; a move handled before the change's frame was drawn, then a press 600 ms later, does nothing; a move after that frame, then a press 600 ms later, acts.
   - **Oracle:** the observed change, hit-region bounds and every daemon command (detaches included), is within the plan, and the plan within the Spec. Every verb is admitted and refused at least once, and that coverage is asserted.
3. **Lifecycle.** STOP, a grant ending, a desk disconnect and a relay reload are injected at every point between reservation, queueing, waiting, admission, commit, the first frame, the landing, building a read, writing it, and a save finishing. Asserted: nothing is admitted after the linearization point; committed stays committed, and Dead marks only work never admitted; after STOP only §4.5's four things happen; a dropped read is never written. **R3-2's traces:** show an ended tab; close a shown tab whose neighbour ended; rapid background switches; landings, success and failure, after the user picks another tab, closes or moves the tab, or focuses the pane, and after STOP; unread through every path; the agent path never creating `attach_wait`.
4. **Temporal and transport.**
   - **`rev`:** human changes bump it (a divider drag of 1 % or more, a tab click, a panel toggle, a focus change, a resize that changes a yield). A drag under 1 %, a resize with the same yields, minimizing and a prompt arriving don't, while `state` and the gates still see them.
   - **R3-3's traces:** opening the right panel where only one side fits (`busy: no_room`); a split that would close a side whose NOW names a prompt (`busy: needs_you`); a split at the fold's edge (`busy: fold`).
   - Also: two mutations before a frame with `--if-rev`; a pane closed and recreated (new id); desk ids sharing a prefix; a duplicate hello; the wrong daemon lifetime; two launcher lifetimes on one host; a peer that never reads; STOP within 16 ms with saturated queues.
5. **Privacy and resources:** sentinels, derived values included, and the compile-fail provenance test; never-enabled at a zero allocator delta and stopped returning to zero after expiry, against a lane-less build (§1.7); the replay table and routing log measured at their caps; `rev` on 9 × 500 tabs; each phase's latency and memory budgets.

**Mutants.**
- cargo-mutants `--in-diff` runs on a throwaway `mutants/<pr>` branch, reported in each PR body as the Files PRs do. Zero may survive in `control/policy.rs`, the gates, `effective()`, the navigation path, the read hold or the replay table; any other miss is named and explained.
- **Off-repo route mutants,** each of which must fail a named test: a verb touching the focused pane; the split variant focusing; G2 skipped for a moved pane; a side left out of the effective diff; `panel.set` folding the other side; the agent path calling `attach_tab`, keeping the `AttachGate` or the fallback, or clearing unread; re-aim armed at commit instead of draw; springs left on; the hold dropped from `stash`, `leave_for_close`, the landing or `Detached`; a detach missing from a plan, or charged to the attach bucket; the mark given a hitbox, a generation bump or a fade; Refused entries deleted; the birth check or the route pin skipped; one waiter's disconnect cancelling the entry; the read write fence skipped; one `USER_ONLY` Spec flipped.

**CI.**
- The desk's lanes (Linux, Windows with the lane compiled out, split-on) run the D PRs.
- macOS runs on manual runs and tags (`DESK:.github/workflows/ci.yml:260-262`). C1 runs the clock canary on a macOS runner in cards' CI, on the deployed API: sleep and resume, a relay restart, and a wall-clock change.
- cards CI's smoke test runs family 1 against a real daemon and a fake desk. `scripts/oracle.py` gains the code↔exit table as a second implementation.

---

## 7. What carries over

- **#57** (draft, `9c99475`): **close it as superseded** once this contract is accepted.
  - **Its invariants carry over:** an allowlist owned by the host (`agent_bridge.rs:35-38`); a size cap before parsing and `deny_unknown_fields` (`:7-27`, `:47-51`); the scope and revision checked before dispatch (`:52-57`); the reject-before-routing panic test (`:124`).
  - **Its code does not:** it has no transport, its `allow` is synchronous, and its deny costs nothing (`:58-61`, `:110-111`).
- **The pages lane:** the socket rules, peer check, parent proof, framing, threads and lookup order, shared through one module (§1.3).
- **Blocks:**
  - presentation versus content (`CARDS:docs/blocks.md:549-563`) is the line between the layout effects and USER_ONLY;
  - the lease, press-bound targets and just-moved grow into G5 and re-aim (§4.4), which bind them to drawn frames;
  - writes stay off the UI thread (`DESK:sd/app.rs:7460-7463`).
- **Cards:** a card never resolves a prompt; the sanitizer; the rate-limit shape (`CARDS:docs/design.md:555-559`).

---

## 8. Own, later

**Why not now.** A same-uid process can always forge what it can see, so Own needs the host to **issue** identity rather than the relay infer it. v2's inference bound the wrong caller (R2-1), and D-A defers Own until the host issues it.

**The core change, in its smallest form:**

| Piece | What the host does |
|---|---|
| Mint | Before spawning each tool call of a chat (never a worker's), it mints a 128-bit capability `cap` |
| Hand to the tool | It puts `cap` in the tool process's env (`SYNAPS_TOOL_CAP`) |
| Tell extensions | It names `cap`, with `session_id`, on the tool hooks extensions already receive (F16), or on an observe-only `tool_call.started/ended` notification |
| Revoke | It ends `cap` when the call ends: completed, cancelled, timed out or crashed |

**A bearer token, said plainly.** `cap` proves possession, nothing more. A same-uid process that can read the tool's env can use it. Own narrows what confused and injected agents can do; it is not isolation from a hostile same-uid process. `cap` is never logged. An unknown or ended `cap` is refused (`not_allowed: cap`), never quietly demoted to `any`. A window with Any still accepts calls that carry no `cap`.

**The core-free alternative** is a cards model tool whose `tool.call` carries the chat's id. It is authenticated by the host, and stays the fallback if core says no. Its cost is schema tokens on every request of every chat, and it isn't the CLI.

**How Own layers onto v1 with no redesign:**
- **Wire.** The relay advertises `features:["own"]` in `hello` (§1.4), and the CLI sends `cap` from its env.
- **Subjects.** The replay key gains `chat:<id>` as its own namespace. `cap` authenticates each attempt; the stable subject deduplicates. The three bindings of §3.6 stay as they are.
- **Grants.** Own is the first saved setting (`AppKeySet` widens then, F8). Its scope check, that the subject's chat is a current tab in this window, runs in the admission turn. Text reads are scoped to that chat, and the default target becomes "the window showing my chat".
- **Revocation.** When a `cap` ends, its Waiting entries become Dead (`grant_ended`). Admitted means committed (§4.5), so nothing else is outstanding.
- **Unchanged:** effects, gates, the navigation path, cuts and re-aim, STOP, the export model and the tests. Family 1 gains attribution cases, and screenshots mask out-of-scope chats (§4.6).

**Also later, and not blocking:** a client-to-extension request route on `daemon.sock` would remove the extra `-L` (F15).

---

## 9. Decisions for Haseeb

Each has a recommended default, a one-line reason and Shady's Round 4 view. The proxy (Astra 6.3) has decided D-A, D-B and D-C.

1. **D-A: v1 is Off plus per-window Any; Own waits for a host-issued capability.** **Decided by the proxy.** Nobody is credited who can't be proven, and the UI says ANY CALLER. *Shady: yes; the disclosure matches the authority.*
2. **D-B: fix every non-identity finding before code.** **Decided by the proxy.** A hole is cheaper to close on paper than in a PR. *Shady: yes; R4-1 and R4-2 were the last two, and v4.1 closes both with a named regression.*
3. **D-C: agent changes are cuts, each marked for 1 s by a static corner mark in the theme's agent colour.** **Decided by the proxy.** Nothing moves to test or to finish after STOP, and the user still sees what changed. *Shady accepted cuts in Round 4; the mark is new in v4.1, inert by construction and by test (§6).*
4. **Home and first slice.** The relay lives in `cards-ext` behind a `control` gate, with no new permission, hook or tool. D2 has eight verbs and three reads, for live chats only. **Recommended: yes.** It reuses pages' socket code and starts no runtimes. *Shady: yes, with the restricted rules on every arrival and departure, which v4.1 now has.*
5. **The user's attention is protected.** Agents never move focus or touch the focused pane's tabs, scroll or view; whatever needs you is frozen; a changed region needs a fresh pointer move. **Recommended: yes.** It makes key safety a structural fact, not a bet on timing. *Shady: yes; keep the tripwires.* The cost: an agent waits while a pane it would move needs you.
6. **Consent is never saved; committed arrangements persist as the user's; STOP is per window.** **Recommended: yes.** Arrangements are visible and undoable, and a relaunch is always Off. *Shady: yes; STOP is cancellation, not undo.*
7. **Retries use caller-minted ids with three immutable bindings: birth, route and entry.** **Recommended: yes.** Without identity, it's the only key an agent can carry from one bash call to the next. *Shady: yes for v1; birth is a freshness rule, not authentication.*
8. **Deferred:** consent prompts (none), screenshots until scene-bound masking (D5), and a model tool (the CLI plus a skill instead). **Recommended: yes.** Summonable prompts breed approval fatigue, unmasked pixels leak drafts, and a tool schema costs every request. *Shady: yes; keep the authenticated tool as Own's fallback (§8).*
