# `cards_block`, deferred: loading its definition only when it's used (scope, no code)

**Status:** a scope note for Haseeb's decision. Nothing here is built. It follows B5a's full run (synaps-cards #14, `eval/evidence/b5a-result.md`): the definition cost 1,519 input tokens on every request, and the model used blocks only when the user named one. **Read at:** SynapsCLI `origin/dev` `013d1c47` (release 0.13.0), cited as `CLI:`; `ae/` is `crates/agent-engine/src/`.

## The finding: Synaps already defers it, for anyone with progressive disclosure on

- **Progressive tool disclosure** is a user setting, off by default (`progressive_tool_disclosure`, `CLI:crates/agent-core/src/core/config.rs:1491-1495`).
  - **On:** each chat starts with a small core: `bash`, `read`, `write`, `edit`, `multi_edit`, `grep`, `find`, `ls`, `search_tools`, `activate_tools`, `search_skills`, `load_skill`. Extension, MCP and late tools wait for an exact activation (`CLI:ae/tools/activation.rs:347-396`).
  - **Off** (the default): providers get every tool, byte for byte.
- **Pinned tools** load from the first request anyway: `tools.always_loaded` (`config.rs:1508-1514`). Extension tools are named `ext.<plugin>:<tool>`, so this one is `ext.cards:block`.
- **Haseeb's own config already has it on:** `progressive_tool_disclosure = true`, and `tools.always_loaded = ext.axel:search, ext.axel:recall, ext.cards:ui`.
  - `cards_ui` is pinned. `cards_block` isn't.
  - So on his setup, `cards_block` is deferred as soon as blocks are on, with no code at all.
- **B5a measured the other mode.** Its isolated daemon ran the default, with disclosure off. The run's first request (`builds/full-33ebb46-20261201T061428/records.jsonl`) declares all 21 tools, none deferred, and its system prompt has no catalog. So the 1,519 is the cost of the fully loaded mode.

## What deferred costs, and the prompt cache

**How it works, in one chat with disclosure on:**
1. **The system prompt lists the tool.** One line per activatable tool outside the core (`CLI:ae/tools/prompt_catalog.rs`): its id, then the description's first sentence, clamped to 100 characters (`sanitize_summary`, lines 91-112).
   - The list is frozen per session, so activations and late tools never change it.
   - Today's line is `- ext.cards:block: Living blocks in the user's desktop app, like a plan that ticks, instead of narrating progress.` (this PR's round 2 shortened the first sentence to 95 characters, so it is no longer cut at "narrating pr…"). That's 26 cl100k tokens; the endpoint wasn't asked for it, so about 40 on Sonnet 5.5 is an estimate (the whole definition's measured ratio, 1,471 for 952 cl100k). It is the whole fixed cost per request, against the definition's 1,471 loaded (measured, round 2).
2. **The definition is sent but not loaded.** On Anthropic's native transport, for a model with tool search (`CLI:crates/agent-core/src/core/models.rs:40-62`, Sonnet 5.5 included), deferred tools go out with `"defer_loading": true` (`CLI:ae/runtime/api.rs:1559-1570`, `CLI:ae/tools/registry.rs:689-746` `deferred_tool_split`, `tools.deferred_loading` default on, `config.rs:1502-1507`).
   - Anthropic: *"the API excludes deferred tools from the system-prompt prefix"*. They cost nothing in context until referenced (platform docs, "Tool search tool", `defer_loading`).
3. **The model activates it.** It calls `activate_tools` with `["ext.cards:block"]`, and the result is a `tool_reference` block.
   - The API expands the definition **inline, at that point in the conversation**, so the cached prefix (tools, system) doesn't change while the reference is in the history (`registry.rs:726-730`; `CLI:tests/phase3_activation.rs:1270-1280`: the loaded tools are byte-identical after an activation).
   - The expansion is written into the cache once, as new input at activation, and later rounds read it from the cache. That is a cache read on every round, not one charge for the session's life: a cache rewrite or expiry, or a provider setting that changes the prefix, pays it as fresh input again. And being in the context isn't the same as being billed.
   - The grant lasts the session and survives a daemon reload (`CLI:ae/session/types.rs:1294-1300` and `:1350-1354`).
   - Confirmation follows `tools.activation_confirm`: `auto` by default, `prompt` for a y/n dialog, `deny` (`config.rs:1496-1501`).

**Where the cache does break:**
- **Deferred loading off, a provider other than Anthropic, or a model without tool search.** Activation adds the tool to the `tools` array at the next round. On Anthropic, tools come first in the prefix, so the whole cached prefix is written again once, at the cache-write price. What another provider charges for that, or whether it caches a prefix at all, is that provider's.
- **A lost reference** (compaction, or a reload that drops it). The activation stays, but `deferred_tool_split` moves the tool to the loaded list (`CLI:ae/tools/registry.rs:726-730`: an activated tool whose `tool_reference` isn't in the history is loaded; `CLI:tests/phase3_activation.rs:1282-1286` checks it). That costs twice:
  - **A tools-and-system rewrite.** Anthropic's cache has levels: tools, then system, then messages. Replacing the history with a summary invalidates the messages' cache, but it needn't touch the tools and system before them, which the next request could still have read. A tool newly in the loaded list changes the tools, and with them the cache identity of everything after (`CLI:ae/runtime/request.rs:280-291`: the prefix fingerprint hashes the loaded tools and leaves out the deferred ones). So where the tools and system were still reusable, losing the reference rewrites them too, at the cache-write price. This break is the lost reference's own, on top of what the compaction costs.
  - **The full definition from then on**, on every request, as in B5a.
  - The summary request and the first request after the compaction are separate events. The summary request can be the chat's own next request and read the old history from the cache (`CLI:ae/runtime/compaction_cached.rs:11-20`); the rewrite above falls on the first request after it.
  - The lost reference matches the description's "After a compaction your blocks are gone": the blocks go, the tool stays loaded.

**The trade:**

| Kind of session | Loaded | Deferred |
|---|---|---|
| Never uses blocks | 1,471 tokens on every request (measured) | the catalog line on every request (26 cl100k, about 40 estimated), and nothing else |
| Uses blocks | 1,471 tokens on every request | one `activate_tools` call; the definition written into the cache once at activation, then a cache read on every later round; a lost reference loads it again, with the rewrite above |

- **The activation's round.** The definition isn't there until the activation's result. So the activation adds no round when it rides in a message with other calls the turn needs anyway, and the blocks come one round later. It adds a round when the first block is needed at once, or when nothing else is due. How often each happens isn't known: B3's batching rule ("Put ops in a message that already calls tools") was written for the loaded tool, and B5a measured only the loaded mode.
- B5a's on-runs used blocks only when asked: 3 of 45 tasks (9 runs), the three hand-back tasks.

## The desk's setting

- **The switch** is `extension.cards.blocks`. It is daemon-wide and takes effect at `synaps daemon reload-extension cards`, not per chat. Off means `block` isn't declared at all.
- **With blocks on, the cost depends on the user's Synaps config:**

  | Config | Cost per request |
  |---|---|
  | Progressive disclosure off (the default) | the whole definition (B5a's case) |
  | Progressive disclosure on | the catalog line, plus activation when used |
  | On, with `ext.cards:block` in `tools.always_loaded` | the whole definition |

- **The desk could offer three states:** off, when asked, and always. "Always" adds `ext.cards:block` to `tools.always_loaded`.
  - "When asked" differs from "always" only with disclosure on, so the desk would have to read that setting and say so.
  - Writing `tools.always_loaded` from the desk is new desk work.
- **Notices and hand-backs need no change.** Dismiss/show notices and hand-backs only concern live blocks, and a live block exists only after an activation. The grant outlives a reload, and after a lost reference the tool is loaded.

## How the agent would know to activate it

- **The catalog line is the main cue.** `search_tools` also matches keywords over the same compact descriptors (`CLI:ae/tools/discovery.rs:1-25`), so "block" and "plan" find it.
- **B5a's one pattern was the user naming a block** ("a plan block", "a diff block", "a note block"). That's exactly what the catalog line answers.
- **Unasked use was nil in B5a**, even with the tool loaded in all 126 on-runs of the other 42 tasks. Deferring gives up little.
- **The line should fit 100 characters and name what a block is.** Round 2 made it fit: the first sentence is 95 characters, whole on the line. It still names only the plan. The candidate `Blocks in the user's desktop app: a plan that ticks, a status, a diff, a note, a metric or a file.` is 98 characters (33 cl100k on the line, 7 more than today's).
  - It is also the loaded description's first sentence, so it belongs with B5's next description change, measured like this one.
- **An optional nudge:** `cards_ui` is pinned in Haseeb's config. Its description could point to `ext.cards:block` for a living plan or status. That's about 15 tokens on every request; measure it before adopting it.
- **The desk can't activate the tool for the model today.** The wire has no client command for an activation. Grants come from the model's `activate_tools` under host policy, or are restored after a reload (`session/types.rs`). Adding one is a SynapsCLI change.

## Options

1. **Defer through Synaps as it is** (recommended).
   - "Blocks on" with progressive disclosure means on demand.
   - Zero SynapsCLI changes, which keeps `docs/blocks.md`'s hard rule.
   - Cards-side work, all small:
     - a first sentence that names the kinds, within 100 characters (it fits since round 2; naming the kinds is left for B5's next description change);
     - `docs/blocks.md` §1.1 naming the three modes;
     - the desk's setting copy, which reads the disclosure setting.
   - B5 would measure the deferred mode as a new, labelled experiment. The fixed cost becomes the catalog line, and the definition becomes a per-session cost, so the result isn't comparable with the 33ebb46 run and can't reuse its verdict.
2. **Pin it** (`tools.always_loaded`). This is today's cost. It's for users who want unasked use, which B5a didn't see.
3. **The desk activates it for a chat**, when the user asks for a block or turns blocks on for that chat. This needs a new SynapsCLI wire command, so it breaks the design's hard rule and is Haseeb's call.
4. **A stub `cards_block`.** A tiny definition whose first call returns the contract would work without disclosure. But calls made before the contract arrives get refused, which is B5a's failure mode. Not recommended.

**Recommendation: option 1.** It costs nothing in SynapsCLI. On Haseeb's own setup it is already the behaviour, and it fits the one way B5a saw blocks used.

Next, in order, nothing paid until Haseeb approves a run:
1. a first sentence that names the kinds (it fits the 100 characters since round 2);
2. §1.1's three modes;
3. the desk's setting copy;
4. a deferred-arm experiment, if he wants a number for it.
