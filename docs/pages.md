<!--
  docs/pages.md: the agent-made pages design (`pages/1`), Revision 3.6.
-->

> **This file is the design,** copied verbatim below the line from the desk's
> design workspace (`synaps-desktop/agent-pages/SPEC.md`, Revision 3.6, sha256
> `fa58843f87b4c27a15a9dd24d77fbbd5af4f558226389ae95962a1d07bedd900`, approved
> in Shady's review, `## Revision 3.6`). The workspace copy changes first; this
> one follows it. A test holds the copy below the line to that hash, byte for
> byte (`crates/cards-spec/tests/pages_corpus.rs`).
>
> **What is built: R1a, the contract; R1b, the tool and its store; R2a, the
> pages lane; and R2a.1a and R2a.1b, its lifecycle outcomes, checked reads,
> row identity and feed.**
> `cards_spec::page`
> (`crates/cards-spec/src/page.rs`) holds the model and its identities, `ver`
> among them (§1.1); the records and their formats (§1.2–§1.5, §1.10, §2.5); the
> kinds (§2.3) and sources (§3.2); the call, its normal form, its digest and its
> refusals (§5.1–§5.3); the selector grammar, its evaluator and fitting, with cut
> inputs and what an aggregate left out (§3.4); the charge (§8.4); provenance and
> health (§2.2, §3.6); and the page message (§7.3). The fixtures are
> `fixtures/pages/`.
>
> **R1b** is `cards-ext`'s `page` tool (`crates/cards-ext/src/page.rs`), behind
> `extension.cards.pages`, off by default: off, `initialize` is main's byte for
> byte (`fixtures/pages/initialize-off.json`). On, it is declared where `HOME`
> names the roots, and served only once the parent has proven itself the daemon
> of the default roots (§1.3: `page/roots.rs` for checks 1 and 2 at
> `initialize`, `page/proof.rs` for check 3 after it). Then the process owns the
> profile's store (§1.3, §1.4, §1.10: `page/store.rs`). It makes `markdown`,
> `stats` and `status`, typed, and reads no source; its schema
> (`schema-page.json`) and description say only that. **Its caps are
> provisional** until R3's memory calibration (§8.4).
>
> **R2a** is the pages lane (§7.2: `page/lane.rs`): the socket the owner serves
> in the default run folder once the parent is proven and it holds the store
> (never before), under synaps-dash's socket rules and with each peer's
> credentials checked on accept. It serves `info`, `pages.index`, `pages.gone`,
> `pages.get`, `pages.watch`, `pages.wait`, `pages.trash`, `pages.restore` and
> `pages.purge`, with §7.2's limits and backpressure; it reads no file for a
> page and takes no act (R5, R6). Its writes and the tool's are one after the
> other, under one lock. No desk code yet: that is R2b and R3.
>
> **Readings R1a took** where the design leaves the choice (each module's docs
> list its own):
> - A conversation's id is 1 to 64 bytes of printable ASCII, with no space, no
>   `"` and no `\`. The host gives no grammar; the daemon's ids are 20. JSON
>   writes such an id as it is, so at 64 §1.10's bound holds for every id that
>   reads: a marker with every receipt at its longest is at most 2 KiB beside
>   its folder (its bytes less its `cwd` as JSON writes it).
> - A block's `rev` moves once a call that changes it, whatever the number of its
>   ops, as the page's does.
> - A chat block holds no values, so its provenance line (§2.2) is empty.
> - Markdown's 16 KiB is bytes, and so is a bound markdown's 64 KiB drawn: it is
>   cut on a character's boundary after sanitizing. Every other drawn text is
>   capped in characters.
> - A page's revision and each block's are 1 to 999,999,999, the last a `ver`
>   names, in a record and in the model; a block's is at most its page's. A
>   receipt's `base` and `rev`, and a deletion record's `rev`, are too.
> - A page holds at most 8 sources however it is read: a call, or a record.
> - `acc`'s `n of m` is over the elements its totals read. So `acc|head:3` of a
>   cut input is the whole's, with what those three left out, and §3.4's table
>   holds for `acc`; every total of a cut input (`acc` alone, `acc|count`,
>   `acc|last`) is still no value.
> - A running total past `f64` is too large in its place, and so is each after
>   it. An answer that holds one, or an aggregate that reads one, is no value
>   (`too large a number`); a step that only chooses totals or counts them
>   doesn't read them. So `acc|first` of `[1, 1e308, 1e308]` is 1, and
>   `acc|last` is no value, whether the input was cut or not.
> - A page's fitted values are held to 512 KiB (§8.4) by cutting the largest to
>   one size: a list from its far end, saying `+N more` (an end path counts its
>   earlier elements), and a bound markdown's text too, since 24 of them are
>   past 512 KiB with no list at all.
> - A last good value (§3.6) keeps its `n of m`.
> - A repeated key is refused in a source's value wherever the cut lands; the
>   keys a skipped object holds are charged until it ends.
> - A refusal names a key that isn't plain as `bind["tiles.cost.value"]` (§5.3).
>   A block that isn't there is named by its op: `ops[1]: no block "tests" …`.
> - A start path never draws fewer rows from a cut input than the whole would
>   draw (§3.4). With the source's caps (5,000 elements read, 200 rows shown)
>   this can't happen; under a test's small caps it gives no value.
> - A form's `tell` is filled in one pass: a value is never read as a template.
>
> **Readings R1b took** (`page.rs`, `page/store.rs` and `page/text.rs` list
> them with their reasons):
> - A call's result line is always exactly an envelope (§5.3), which the desk
>   binds; `already applied · that page was deleted 01:02`, `… and removed for
>   good`, `restored since` and a delete's `already applied` are its second
>   line. A replay of a deleted page's create names the version it had.
> - **What the rate charges** (§5.5; Shady, Round 2): a call is charged to
>   its chat once it is from a chat (not a worker), names a conversation,
>   parses, and finds pages open in this process (not closed by §1.3's check
>   2, or by a parent that isn't a daemon). From there every call counts,
>   whatever comes of it: reads and lists, a proof still pending, a store
>   another process holds, and every refusal the store gives. A worker's
>   call, one with no conversation, one that doesn't parse, and one to
>   closed pages aren't charged.
> - Times are shown in UTC: the host passes the extension no `TZ`.
> - A new page's result says `New page.` and `No desk is showing pages now.`:
>   this build reads no source, so it names no folder for one, and no desk
>   connects before R2.
> - At 64 pages the refusal names the caller's folder's three pages untouched
>   longest, never another folder's.
> - A named profile's folder is made (0700) if its first session hasn't made
>   it yet. Only that folder.
> - Every folder under `pages/` counts toward the 64, damaged and unsupported
>   ones too. A bad `saved.json` is set aside as a bad `page.json` is. A
>   rebuilt identity with no page record has the owner `recovered` in `/`.
> - A newer `format` in any of a page's three records, `saved.json` too, makes
>   the page unsupported, whatever the others are, with the `inc` its records
>   name: a format-1 identity's, else a newer record's header, else a format-1
>   page record's (§1.4's last row). Nothing in that folder is moved, set
>   aside or rewritten. The user's delete moves it by that `inc`; a folder no
>   record names an `inc` for can't be deleted by incarnation.
> - A record the check can't read for a reason other than its absence (a
>   mode, an I/O error), or a folder it can't list, fails the check: the write
>   is refused (`couldn't store the page (<error> on <dir>); nothing
>   changed`), and nothing is decided, set aside, rebuilt or dropped on it.
>   The next check that can read it goes on. A link, a folder or an oversized
>   file where a record should be is unreadable for good: damaged.
> - A delete is held to the incarnation the folder's records name, never to
>   an index entry. A `deleting` record whose folder no record names waits:
>   it isn't called `gone` with its folder unmoved.
> - A restore at r999,999,999 is refused before its commit: there is no next
>   revision, and the same one back would make the delete's `base` valid
>   again. A record found `restoring` there goes back to `gone`, its folder in
>   the trash.
> - A long markdown block's part ends at a line's end where lines fit. A line
>   too long for a part alone continues at a character's boundary, and that
>   part's `after` is `<lines>:<bytes>`. Each part is measured as it is sent,
>   escaped. An oversized block read beside others is named, with the call
>   that reads it alone.
> - A delete makes no revision: its receipt's `base` and `rev` are the
>   revision it deleted. A restore whose page record is damaged moves none.
> - A write's own reads are the check's (Shady, Round 2): a restore that
>   can't read its page record after its commit keeps its record
>   `restoring`, with the delete's receipt, and its revision moves once the
>   record reads; a delete that can't read it is refused before anything is
>   committed, the removal for good that makes room included. A call whose
>   page record can't be read now is refused with the error (`couldn't read
>   page <id> (<error> on <dir>); nothing changed`), never called damaged.
> - After a commit, a failed step (a folder's move, the index) is left to the
>   next check, which finishes what the record says; the answer is `ok`.
> - On Linux the parent's argv (§1.3's courtesy) only changes what a refusal
>   says, and that no proof is attempted for a parent that isn't a daemon.
> - The `welcome` fixture (`fixtures/pages/daemon/`) is the pinned daemon's own
>   bytes: a release build of SynapsCLI `013d1c47` (0.13.0, protocol 3,
>   `daemon_build` `013d1c47`). The `hello` is cards' bytes, its keys in that
>   commit's order.
>
> **Readings R2a took** (`page/lane.rs` lists them all):
>
> - The socket is bound in a private folder (0700) made for it in the run
>   folder, set to 0600, then moved into place, rather than under a `umask` of
>   0177: a umask is the whole process's, and this one has other threads
>   making files. It never exists with a wider mode where another can reach it.
> - A connection reads more only while fewer than 16 requests and 256 KiB are
>   read and not answered; a reply is written before the next request is worked
>   on. So `overloaded` for bytes is only reached by a read larger than the
>   room left, which the real limits never give; a test with smaller ones does.
> - A parked `pages.wait` answers when any byte arrives on its connection.
> - `pages.watch`'s grants are checked for the incarnation (`gone`) and the
>   `def` (`changed`); one that passes both gets no lease, `why:"unsupported"`:
>   no file reader yet, and `info.sources` is empty. A wait's `saved` and
>   `health` are empty until R5 and R6; a save count that moves is a page entry.
> - `in_ms` is a field of the `overloaded` error, for a purge, and for the
>   user's trash at the cap with every place held. Other refusals of a trash or
>   a restore are `not_allowed`, with the store's words.
> - `pages.gone`'s `after` is the `next` it gave: `<at_ms>.<inc>` of the last
>   row. A record being removed for good is no row, as a marker isn't.
> - **`pages.index` and `pages.gone` are paged by bytes as well as by rows**
>   (Shady, #21 Round 1, P2-3). A folder's path (`cwd`, `cwd_given`, a chat's
>   `cwd_given`) is up to 4,096 bytes, which no cap of this design bounds
>   further, and which JSON can write in six times that (`\u0001`). So
>   Revision 3.2's "about 1.5 KiB a row" and "256 records are four replies at
>   most" held for folders of usual length, not at that cap: 64 index rows at
>   it are over 4 MiB. Each reply holds the rows that keep it under the reply line's
>   1 MiB, and says `next` when rows are left. `pages.index` takes an
>   optional `after`, the `next` it gave: its rows are in id order, and
>   `next` is the last one's id. Every row comes whole, its paths never cut.
>   One row at every cap is under 80 KiB, so a reply always holds one. A
>   reader of every page of the index waits from the first page's `seq`:
>   what changed meanwhile comes in that wait. Without `after`, an index of
>   folders of usual length is one reply, as §7.2 says. §7.2's table says
>   all of this from Revision 3.3.
> - Each write from the socket is admitted as the tool's is (Shady, #21
>   Round 1, P2-1 and P2-2): under the owner's lock, the parent's pid read
>   again against the proven one (§1.3), then the check (§1.4), before any
>   state is read for it. The parent gone, the write is `unavailable`,
>   nothing changes, and pages close for good: the store is let go, the
>   lane stops and its path goes. A write committed whose later step failed
>   is finished by the next write's check; a restore left so answers
>   `unavailable` and is finished when sent again.
>
> **R2a.1a** builds §10's R2a.1a row:
>
> - **§1.8, §1.10 (a restore needs room):** with 64 pages in the store,
>   damaged and unsupported folders among them, `pages.restore` answers
>   `full` before its commit, as the last refusal, after those about the
>   page itself; `info.limits.pages_max` is 64. Counted after the check
>   before the write, so there is never a 65th.
> - **§1.10 (`removed` is said only when it is true):** a removal for good
>   committed and not finished answers `unavailable` with `committed: true`
>   and what failed, never `{removed: true}`; a restore or a delete left
>   half way answers the same, its first time too. A delete at the 256
>   whose room-making removal isn't finished is refused before its own
>   commit (row 14), so there is never a 257th. `removed for good` is said
>   from a marker only.
> - **§1.10 A1 to A5, and its table of 17 paths (§1.4's first failure
>   row):** a write whose check fails did nothing. The lane classifies its
>   acts under the lock, from the record each names: `committed: true` where
>   that record is in the state the act's own commit leaves (`deleting`,
>   `restoring`, `purging`), else `this request did nothing`. The tool
>   answers `the store couldn't be checked before this write (…). This call
>   did nothing. Send it again later`. Neither says `nothing changed`, and
>   no receipt is answered behind a failed check. Reads run no check.
> - **§7.2 (what the feed owes, for the deleted rows):** deletion records are
>   held by `inc`, each by every field `pages.gone` serves, by whether it is
>   a row, and by whether it is one of `gone_n`. So a purge's commit and its
>   finish are each counted, and a record changed behind the owner is too.
> - **§1.4 (the check owed):** a step after a commit that failed, or a check
>   that failed, is owed, and the keeper runs it at its next 5 s tick; with
>   nothing owed, it runs none before it is due. A folder whose sync after
>   a commit failed is owed until a check confirms it or finds it gone (the
>   write stays `ok`, with its warning). A removal for good the check
>   starts itself (a record past its 30 days) that commits and doesn't
>   finish fails that check with what failed, so it is owed, and the write
>   the check was admitting doesn't run (§1.10: nothing past a journal the
>   store can't finish).
>
> **R2a.1b** builds §10's R2a.1b row, and Shady's three pins from his
> Revision 3.6 ruling:
>
> - **§1.4 (which incarnation a folder is):** only an identity or page
>   record whose `id` is the folder's name says it, for the row, the
>   delete's guard and the move to the trash alike. An unsupported page that
>   none names is a row with `inc: null`, which no method can name. An
>   identity record that names another folder reads as unreadable there: a
>   folder copied by hand is recovered as a damaged page with an `inc` of
>   its own, and the original is untouched.
> - **§1.4 (a read answers the checked page, or it is refused):** the tool's
>   `read` in each of its forms, `pages.get` and a grant's look are one read
>   (`Store::read`), held to the entry's fingerprint: SHA-256 over the three
>   records' bytes as the check took them (`record::fingerprint`). It
>   answers from what it read, writes nothing and counts nothing. A read it
>   refuses for a live page marks its entry in memory and makes a check owed; the check that settles that folder clears
>   the mark and counts one entry for it, changed or not, and one that fails
>   counts none. A commit not read back is refused in words that say it is
>   stored. `pages.index` is the entry, its `chat` too: it opens no file and
>   hashes nothing. `index.json` keeps the fingerprint and the chat; a row
>   without them (an index written before R2a.1b) matches nothing, so each
>   folder is read once at the first start.
> - **§7.2 (the feed, for the index and for content):** index rows are held
>   by `id`, each by every field `pages.index` serves, by its fingerprint,
>   and by the marks a check cleared, which nothing serves.
> - **§1.4 (no lower revision in one owner's life):** the owner keeps the
>   highest `rev` each incarnation has had since its start, by incarnation,
>   so through a delete and a restore (pin 2), and raised at each commit
>   before its read back (pin 3). After the start's check a lower record
>   isn't taken: the page is damaged to this owner, and its files are left as
>   they are. `index.json` marks such a row so that no start takes it: the
>   next owner reads the folder again and takes the record (pin 1).
>
> **Readings R2a.1b took** (`page/store.rs` and `page/lane.rs` list them):
>
> - The fingerprint's framing: for each record, one byte for whether it is
>   there, then its length as eight bytes little-endian, then its bytes.
> - A `pages.wait` entry's `rev` is null for a row that isn't live, as the
>   row's is; its `inc` is null for a row that has none.
> - §1.4 gives the tool's words for a read refused because the files differ,
>   and not the lane's: the lane says `page pr-150's files aren't the page
>   they were when last checked; the store checks them within a few
>   seconds`.
> - A create whose read back failed has no entry until a check reads it; a
>   read of it by its id (the tool) or its `inc` (the lane) says it is
>   stored.
> - The tool's list shows a page damaged to this owner as replaced by an
>   earlier revision, not as kept beside it: nothing was set aside.
> - A mark is let go at a check that passes once nothing in the store names
>   its incarnation: no page, no deletion record and no marker (§1.4 keeps
>   one "for each incarnation the store holds"). So the marks are never more
>   than the store's rows, however many pages come and go in one life.
> - §1.4's refused read "forgets the size, time and inode its entry held":
>   the entry keeps them, and its mark makes the next check read the folder
>   whatever they say, which is the same within an owner's life. The mark
>   is never written: the index is written by a check that has read every
>   folder, or after a write's check has. A row written otherwise (an
>   expiry's removal, inside the check) has the stats and the fingerprint
>   last read, so the next owner's first read of a page changed in a way
>   stats can't show is refused once, and then counted, as §1.4 says.
> - `index.json` is taken up to R1b's 4 MiB. One larger (possible at the
>   caps, with every folder at its longest) isn't taken, and each start
>   reads every folder: a full-read fallback, which opens only if each of
>   those reads succeeds, not the same start made slower (Shady's P3-1 on
>   #23; `page/store.rs`'s `read_index`).

---

# Agent-made pages (synaps-cards v3, `pages/1`): design v3

**Author:** Zero · **Status:** design only. No code, no PRs. **Revision 3.6**: answers Shady's review of Revision 3.5 (`../review-agent-pages-spec-shady.md`, `## Revision 3.5`: REVISE, 0 P1, 1 P2 and 0 P3). Revision 3.5 answered his review of Revision 3.4 (the same file, `## Revision 3.4`: REVISE, 0 P1, 2 P2 and 1 P3). Revision 3.4 answered his review of Revision 3.3 (the same file, `## Revision 3.3`: REVISE, 0 P1, 3 P2 and 2 P3). Revision 3.3 brought §7.2 to what R2a shipped (cards #21, `398c1e2`) and to Shady's Round 2 on it (`../review-cards21-r2a-shady.md`, `## Round 2 (c24eaa0)`), with Haseeb's four rulings on what that reading found. Revision 3.2 answered Shady's Round 3.1 (`../review-agent-pages-spec-shady.md`, `## Round 3.1`: REVISE for one boundary, 1 P2 and four build pins). Revision 3.1 answered Round 3, and Revision 3 Round 2.
**Builds on** `docs/design.md` v1.2 (cards) and `docs/blocks.md` v1.3 (blocks) in synaps-cards. Both stay in force.
**Hard rule, unchanged:** zero changes to SynapsCLI. Everything below is the `cards` plugin, the desk (its client crate included), and the desk's remote launcher.

**Why this exists.** Haseeb: "there's a settings page and a usage page. what if we could give agents the ability to make custom pages (like html or markdown) that could act as dashboards or chats embedded in them." It has to be intuitive and low-friction, and stay fast and memory-light.

**Read at** (static reading only; nothing was built or run, and every number is a budget or an estimate, not a measurement):

| Cited as | Repo | Commit |
|---|---|---|
| `SPEC:` | synaps-cards `origin/main` (`cs/` = `crates/cards-spec/src/`, `cx/` = `crates/cards-ext/src/`) | `de8dd5c` |
| `R2A:` | synaps-cards `origin/main` after R2a, read for Revisions 3.3 to 3.6 and nothing else (`cs/` and `cx/` as above, `lane/` = `cx/page/lane/`) | `398c1e2` |
| `DESK:` | synaps-desk `origin/main` (`sd/` = `crates/synaps-desktop/src/`, `sc/` = `crates/synaps-client/src/`) | `4af3abe` |
| `CLI:` | SynapsCLI `origin/dev`, which is 0.13.0 (`ae/` = `crates/agent-engine/src/`, `core/` = `crates/agent-core/src/core/`) | `013d1c47` |
| `DASH:` | synaps-dash `main` | `4250899` |
| `GPUI:` | `gpui-pre` 0.3.12, the crate the desk pins through `gpui-kit =0.9.1` (`DESK:Cargo.toml:13-14`); its source as vendored by cargo | 0.3.12 |

Also read: `agent-ui/architecture.md` v3.4 (the dead core design; its security rules carried into cards), `agent-ui/review-blocks-design-shady.md` (four rounds), desk PRs #119, #135 and #141 with their reviews, and the mock beside this file (`mock/`; it is not a source of truth, and Appendix A is the list of where it and this spec differ).

Things I could not verify by reading are marked *(unverified)*.

---

## Revision 3.6: what changed

Shady's review of Revision 3.5 (`../review-agent-pages-spec-shady.md`, `## Revision 3.5`) says REVISE: 0 P1, 1 P2, 0 P3. It accepts the fingerprint, the admission's five parts and their table, the rule on revisions, the two PRs of R2a.1, and each choice Revision 3.5 called its own. Its point is one: **a reader that was refused had no way back when the store came back to the same content.** This revision changes §1.4 (the check's words for what is owed, the read's refusals, and a new rule under them); §7.2 (the `pages.get` row, what the feed owes, rule 12, the model, new cases W27 to W29, E1); a clause in §8.3's extension row; and §10's R2a.1b, R2b and R5 rows. Nothing else moves. It is from reading `398c1e2`; nothing was built or run. Revision 3.5 is kept at `/tmp/SPEC.v3.5.md`.

| Finding | What was wrong | Closed in |
|---|---|---|
| **P2-1** Recovery to the same content woke no refused reader | A read met other bytes and was refused. The files went back to the checked bytes before the keeper's check, which found the row and the fingerprint as they were and counted nothing: the feed counts differences in what the store projects (`R2A:cx/page/lane.rs:242-275`). Rule 12 lets a desk ask again only at an entry or on a new connection, so the page stayed held on a healthy connection, for good. A read that failed on files nobody changed did the same (`R2A:cx/page/store.rs:622-627`), and Revision 3.5 didn't make a check owed for it | §1.4: a refused read marks its entry, one bit, in memory. The check that reads that folder again clears the mark and counts one entry, with nothing differing too. A check that fails leaves the mark and counts nothing, and the keeper's tick is the only retry. A record that couldn't be read is refused in its own words, and is owed an entry the same way. §7.2: the `pages.get` row, the feed, rule 12, W27 to W29, E1. §8.3. §10: R2a.1b and R2b |

**Choices that are mine,** each the smallest that is sound:

- **Every refusal of a live page marks it,** not two named kinds (§1.4). The reader is one function, so one rule covers the two Shady names and the rest: a missing record, a commit not yet read back, the reader's own parse. The desk's rule then has no exception: an `unavailable` for a page the owner holds live is always followed by an entry, once a check has read the page again.
- **A read that failed forgets its entry's stats too,** as a read refused for its fingerprint does. So the check has to read what the reader couldn't before any entry says to come back, and an entry never leads a desk into the same refusal while the fault lasts. Its cost is stated in §1.4: while a record can't be read, the check fails and every write waits, as for any record the check can't read.
- **One path, offered and not required** (§1.4): the entry counts the marks a check cleared, and the feed compares that count with the rest of a row. Then no second way to count is built, and the mark's entry is one with any other for that row by construction.
- **A grant's look** is the same function, so it marks too. Rule 12 says in one sentence what the desk does with a grant answered `gone` meanwhile, and R5 tests it. §3.7 doesn't move.
- **E1 uses a file's mode,** the one read fault a real binary needs no hook for. It is held across two of the keeper's ticks, so the case waits about 12 s, and it can't run as root. Files put back to the same bytes are W27's and R2a.1b's, where the test runs the check: on the real binary a tick can fall between the two writes, and the check then takes the other bytes.

**A limit to know about.** A check that fails before it reaches the marked folder (another record's removal that can't finish, §1.10) leaves the page held for as long as that fault lasts. The check's order isn't changed for it: the journals finish before any folder is read.

**Not restated here.** Shady's rulings in that review carry build pins for the two PRs, and this revision changes no text for them: for R2a.1a, the first failure of a delete after its commit, and not only its repeat; for R2a.1b, an index written while a page was `damaged` for an earlier revision, read again by a new owner, and the revision's mark kept through an entry's removal and through a read back that fails. The PRs take them from the review.

## Revision 3.5: what changed

Shady's review of Revision 3.4 (`../review-agent-pages-spec-shady.md`, `## Revision 3.4`) says REVISE: 0 P1, 2 P2, 1 P3. It accepts the nullable `inc`, the feed held by `id`, the copied folder's recovery, the `chat` kept with the entry, the churn bounds, W18 to W21, and the refusal of reads after a commit whose read back failed. Its point: **two contracts couldn't be built as written.** An index row can't prove that a page's content is the content last checked. And the answers promised for a removal that isn't finished sat behind an admission that refuses every request first. This revision changes §1.4 (the failure table, when the check runs, the read, the live row, and a new rule on revisions); §1.10 (the removal's answers, and a table of every path); a bullet in §5.4 and a clause in §6.4; §7.2 (two method rows, what the feed owes, rules 10 and 12, cases W22 and W24, new cases W25 and W26, E1, versioning); §8.3's extension row; and §10, where R2a.1 is two PRs. Nothing else moves. It is from reading `398c1e2`; nothing was built or run. Revision 3.4 is kept at `/tmp/SPEC.v3.4.md`.

| Finding | What was wrong | Closed in |
|---|---|---|
| **P2-1** Equal rows don't prove equal content | Revision 3.4 held a read to the index row. A block's text, a button's payload, a source's path or a kept value can change with every field of that row the same: the entry keeps counts and `sgen`, not content (`R2A:cx/page/store.rs:1553-1564`, `:1128-1143`; `R2A:lane/methods.rs:183-204`). The read passed, and the next check counted nothing | §1.4: the entry keeps a fingerprint, SHA-256 over the three records' bytes as the check read them. A read is held to it, and a check that takes other bytes counts an entry, at the same `rev` too. It is computed only where the bytes are in hand already, and no list reads a file or hashes one. §6.4. §7.2: the feed, rule 12, W25, E1. §10: R2a.1b |
| **P2-2** A removal's answers sat behind an admission that refuses first | While a removal's fault lasts, the check before every write fails (`R2A:cx/page/store.rs:776-794`, `:896-920`), and the request is answered `nothing changed`, with no `committed`, before its method runs (`R2A:lane/methods.rs:115-143`; `R2A:cx/page.rs:505-510`, `:532-538`, `:589-605`). Revision 3.4 promised, in that state, the same `committed: true` again, `not_found` to a restore, and replays answered from receipts. And §1.10 still had a record in `purging` answer `removed for good` (`R2A:cx/page.rs:624-627`, `:810-816`) | §1.10: a failed admission is its own outcome, classified under the same lock from the record the request names. `committed: true` goes only where the request's own act is the one committed. Everything else waits as `unavailable`, a replay too, and none says `nothing changed`, `already applied` or `removed for good`. Seventeen paths, in one table. §1.4's failure table. §7.2: the acts' row, rule 10, W22. §10: R2a.1a |
| **P3-1** An earlier revision was refused once, then taken | The read was refused, and the next check took the record: it takes any valid page its identity holds (`R2A:cx/page/store.rs:1092-1107`). So a lower `rev` was answered under the same `boot`, which §7.2 forbids | §1.4: within one owner's life no check takes a lower `rev` for an incarnation. The page is `damaged` to every reader and its file is left alone, until the later record is back, the user deletes the page, or a new owner starts. §7.2: rule 12, W26. §10: R2a.1b |
| **R2a.1 is two PRs** (Shady) | Seven items hid two store contracts | §10. **R2a.1a:** lifecycle outcomes, capacity, and the deleted rows' feed. **R2a.1b,** on it: checked reads, row identity, and the index's and the content's feed. Each lists its tests, written first. Both land before R2b |

**Choices that are mine,** each the smallest that is sound:

- **The bytes, not a normal form** (§1.4). A read is made from three files and nothing else, so their bytes cover every field there is and every field a later build adds, with no list of fields to keep up. The cost is one pass of a hash over bytes already read.
- **Blocked, not looked up** (§1.10). Of Shady's two, the simpler: while admission fails, no receipt is read and no terminal answer is given. Replay protection doesn't need a replay answered during a fault.
- **`deleting` is classified with `restoring` and `purging`.** One rule for three acts and their three states, so no act's repeat is left saying less than is true.
- **The keeper checks at its next tick while a check is owed** (§1.4): a step after a commit failed, or a read met bytes that aren't the fingerprint's. Shady accepts the waits this shortens. Without it they last until the next write, or up to a day. With it they last as long as the fault, and 5 s. It rests on a flag the store keeps already (`R2A:cx/page/store.rs:1248-1257`), and each PR tests it.
- **A refused earlier revision is `damaged` on the wire,** with no new state and no field for why. So the desk can't tell it from any other damaged page in v1, and the tool says which. A new owner takes the record as it finds it, as after a power loss: a start can't tell the two apart.

## Revision 3.4: what changed

Shady's review of Revision 3.3 (`../review-agent-pages-spec-shady.md`, `## Revision 3.3`) says REVISE: 0 P1, 3 P2, 2 P3. It accepts the paging contract, the held position on a walk made again, the one flag, the restore's refusal and the order of the PRs. Its point is one: **a reader can't settle on changes its producer never counts.** The two things Revision 3.3 saw and left are of that kind, and they do block R2b. So this revision makes the producer's side true in R2a.1 and tightens the reader's cases. It changes §1.4 and §1.10; §7.2 (the method table, what the feed owes a reader, the bounds, rules 1, 3 to 7, 9 and 10, new rules 11 and 12, cases W3 and W11, new cases W17 to W24, E1); §8.3 and §8.4's index row; §10's R2a.1 and R2b rows; and a clause in each of §1.1 and §6.3. Nothing else moves. It is from reading `398c1e2`; nothing was built or run. Revision 3.3 is kept at `/tmp/SPEC.v3.3.md`.

| Finding | What was wrong | Closed in |
|---|---|---|
| **P2-1** A removal for good that stops half way says it is done, and nothing counts it | After `purging` is committed a failure is dropped, and the answer is `{removed:true}` with the files still there (`R2A:cx/page/store.rs:1248-1257`, `:1462-1466`; `R2A:lane/methods.rs:485-491`). The row leaves `pages.gone`, and the feed, which held a record only to whether it was a marker, counts nothing (`R2A:lane/methods.rs:292-293`; `R2A:cx/page/lane.rs:237-239`). A delete at 256 records took that for room made, so there could be a 257th (`R2A:cx/page/store.rs:1354-1357`, `:1424-1425`) | §1.10: a removal has three ends, and `removed` is said of one. Committed and not finished is `unavailable` with `committed: true`. The record keeps its receipts and its place, and is finished by the same request, by any write's check, or at a start. A removal that isn't finished has made no room. §7.2: the feed counts the commit and the finish. Rule 10, W22. §10: R2a.1 |
| **P2-2** A page with no incarnation was given one that others share | `pg-` and 24 zeros (`R2A:cx/page/store.rs:1085`). The feed held rows by `inc`, so two such rows were one, and a change to the one in the other's shadow was never counted (`R2A:cx/page/lane.rs:211`, `:226-234`). Rule 4 matched tabs and settings by a value that named nothing | §1.4: an incarnation comes only from a record that names its folder. An unsupported page without one has `inc: null`; none is made up, and nothing is written for it. §7.2: the feed holds rows by `id`, the index's own key, and compares all the lane answers of each. Rules 4 and 5, W23. §10: R2a.1 |
| **P2-3** "A read changes nothing" doesn't make a read safe | `pages.get`, the tool's `read`, a grant's check and the index's `chat` read files now, and paired them with an identity from the last check, held to nothing (`R2A:lane/methods.rs:198-202`, `:322-333`, `:394`; `R2A:cx/page.rs:836-856`; `R2A:cx/page/store.rs:718-733`). A page record put in another page's folder was answered as that page | §1.4: a read of a page's content reads the three records again, holds them to each other and to the entry, and is refused otherwise. It writes nothing. The lists read no file. The check runs when Revision 3.3 says. §7.2: `pages.get`, rule 12, W24. §8.3. §10: R2a.1 |
| **P3-1** Five and seven replies bound a store at rest, not a walk | Pages deleted behind a cursor and made ahead of it are all read: 17 replies can pass 221 rows with never more than 64 in the store. Revision 3.3 said only folders put there by hand could | §7.2: five and seven are a store at rest's. Rule 9: a 17th reply is the desk's budget and no fault. The walk is dropped whole and made again after a wait, on the same connection. W11 says "at rest", and W17 is the churn. §8.4 |
| **P3-2** The cases pinned a first walk's position, and no connection's scope | W1 and E1 fail a client that waits from a walk's last reply. None failed one that takes the first reply of a walk made again. Nothing said which connection a reply or a gathered row belongs to, or what a reply that names another store is | §7.2: rule 1 says it of every walk. Rule 3 closes the connection on another `store` or `boot`. Rule 11: everything read is one connection's and one store's. W3, W18 to W21. §10: R2b records E1's real run, and a skip isn't a pass |

**Three things more, from the same reading:**

- **Counting what the lane answers** closes the other gap Shady names under P2-2. A title changed behind the owner at the same `rev` was indexed and never counted: the feed held a row to `rev`, state and `sgen` only (`R2A:cx/page/lane.rs:196-202`). §1.4 said it was counted. Now it is.
- **A folder copied by hand** under another id kept the original's real `inc`, as a second, damaged row (`R2A:cx/page/store.rs:1097-1110`, `:1178-1183`), and `pages.get` and `pages.trash` by that `inc` took whichever id sorted first (`R2A:lane/methods.rs:318-320`). It is the zeros' fault with a real value, and §1.4's one rule closes both: an identity that names another `id` isn't that folder's, and the check recovers the copy with an `inc` of its own.
- **`64 pages already`,** not `64 pages live` (§1.10, §6.3): damaged and unsupported folders count (Shady). A restore that went through answers its row when sent again, at the cap too.

**Choices that are mine,** each the smallest that is sound:

- **`committed: true` on an `unavailable` error,** on a restore's unfinished answer as on a purge's. It is an error, so a client that knows nothing of it never reads it as done, and a field, so the desk reads no message. `overloaded` carries `in_ms` the same way.
- **The feed holds index rows by `id`,** not by `(id, inc)` and not by a handle of its own. It is the index's key already, one folder a name, so the feed and the index can't count rows differently, and a change of `inc` under an id is a field that differs like any other.
- **A walk over its budget keeps its connection.** Nothing is wrong with the lane. A fault of form still closes it.

## Revision 3.3: what changed

R2a is merged (cards #21, `398c1e2`). Its review found that the store accepts rows which §7.2's reply bounds couldn't hold, so it shipped `pages.index` and `pages.gone` paged by bytes. Shady's Round 2 (`../review-cards21-r2a-shady.md`, `## Round 2 (c24eaa0)`: MERGE, with R2-P3-1 carried to this spec) asks for the reader's contract before R2b reads the lane. This revision gives it, and folds in Haseeb's four rulings on what the first pass of it found. It changes §7.2; §1.4, §1.8 and §1.10; §8.3 and §8.4's index row; §10's R2b row and a new row, R2a.1; and it adds one clause to each of §6.3 (the restore's refusal), §6.6 and §7.1 (rule 8). Nothing else moves. It is from reading `398c1e2`; nothing was built or run. Revision 3.2 is kept at `/tmp/SPEC.v3.2.md`.

| Finding | What was wrong | Closed in |
|---|---|---|
| **#21 Round 1, P2-3** The reply bounds were estimates | "64 rows of about 1.5 KiB" and "256 records are four replies at most" assumed short folders. A folder is up to 4,096 bytes and JSON can write a byte as six, so 64 index rows can be 4.6 MiB | §7.2: both methods page by bytes as well as rows, `pages.index` takes `after` and gives `next`, and a row is never cut. The estimates are gone. At the store's caps the index is five replies at most and the deleted rows seven. §8.4's index row no longer says 96 KiB |
| **#21 Round 2, R2-P3-1** The walks are live, and nothing said what a reader must do | A walk isn't a snapshot. A desk that takes one reply for the index, or waits from its last reply's `seq`, can hold a partial view for good | §7.2, "Reading the two lists": ten rules, R2b's cases W1 to W16 for them, and E1 on the real lane. §10's R2b row names them |
| **The version** | Paging the index is a change a desk could misread | §7.2: it kept protocol 1 only because no desk had read the lane |
| **A walk for each change** (Haseeb: yes for R2b, coalesced) | Rule 5 walks the whole index again for any change, and didn't say what many changes cost | §7.2, rule 5: stale is one flag and never a queue, so 20 changes during a walk are one more walk (W15). R2b measures the walk at 64 rows on the real lane and records it. A method that reads one row is later, and only if that figure asks for it |
| **A model, and the lane once** (Haseeb) | W1 to W14 ran on a model of the lane only, and a model can drift | §7.2: **E1**, one case against the `cards-ext` binary at a pinned build, skipped as cards' `pinned_daemon` is. §10's R2b row |
| **A restore past the cap** (Haseeb: refused) | Only a create checked §1.8's 64 (`R2A:cx/page.rs:682`). A restore didn't (`R2A:cx/page/store.rs:1474-1503`), so a store could hold more, and nothing bounded a walk by count | §1.8, §1.10: 64 pages by every route. A restore at the cap is refused before its commit, and the page stays in the trash. §7.2: the error `full`, `info.limits.pages_max`, and why the desk's 16 replies are safe (rule 9). §10: R2a.1 builds it, tests first |
| **When the check runs** (Haseeb: the spec follows the code) | §1.4 and §8.3 said at every `pages.index`, and once a minute while a desk is connected. The code never did either (`R2A:lane/methods.rs:104-108`; `R2A:cx/page.rs:474-478`) | §1.4, §8.3: at the owner's start, before each write, and from the keeper 15 minutes after the start and then once a day. No read runs it, and none needs it to be safe |
| **Before R2b** | The copy of this file in synaps-cards is Revision 3.2, and Shady's R2-P3-2 (a test's race) is open | §10: **R2a.1**, a small cards PR: the restore's refusal, `docs/pages.md` embedded again from this revision, and the race |

**Seen in `398c1e2` while reading, and not changed in Revision 3.3,** which said neither blocks R2b. Shady ruled that both do, and Revision 3.4 closes both (P2-1, P2-2):

- **A removal for good that stops half way** (its folder's removal fails after `purging` is committed) answers `{removed:true}`, leaves the deleted rows, and counts no change until a later write's check finishes it (`R2A:cx/page/store.rs:1457-1466`, `:1248-1257`; `R2A:cx/page/lane.rs:236-239`; `R2A:lane/methods.rs:292-293`). Another desk keeps the row meanwhile. Revision 3.3 said rule 10 made that harmless. It doesn't: nobody has to click the row, and a click can be answered `unavailable`.
- **Two rows of the index can share an `inc`** (§7.2, rule 4), and the feed keys what it saw by `inc` (`R2A:cx/page/lane.rs:226-239`).

## Revision 3.2: what changed

Round 3.1 found Round 3 closed but for one boundary of the store slice, and pinned four side effects of Revision 3.1 for the gates. This revision closes those and moves nothing else. Revision 3.1 is kept at `/tmp/SPEC.v3.1.md`.

| Finding | What was wrong | Closed in |
|---|---|---|
| **R3.1-P2-1** A dead daemon's record could choose a live writer's store | The host starts its extensions before the daemon publishes its record, and pids are given out again. So a dead daemon's record of another profile could be the only one naming the extension's parent, for a while or for good, and 3.1's check 3 took it. 3.1 said so and left it | §1.3: **a record is a candidate until the parent answers for it.** A bounded connection to the socket beside the record must return the daemon's existing `welcome`, with the parent's pid, the record's profile and the record's current generation, the listener's credentials where the platform has them, and the parent read again. No attach and no new frame. Discovery runs after `initialize` is answered, and until it holds no store is opened, no socket is bound and every call is refused. §5.1, §7.2 and §9.6 follow. His three cases are in R1b's gate (§1.3, §9.8, §10) |
| **Pin: a project's copy shadows the user's** | Installing cards for the user isn't enough while a project's copy is loaded in its place, and 3.1 answered that with no tool at all, which told nobody | §1.3: a failed check 2 is a refusal now. From a project's copy it names the copy and says it takes the user's place. The path is compared as the host wrote it, never resolved. Cards and blocks go on working, and no second owner is started |
| **Pin: purge recovery at the cap** | A restart starts every horizon again. So a removal that needed no marker when it began can need one when recovery finishes it, with every place taken | §1.10: every removal holds a place before anything is removed, and a record in `purging` answers as a marker does. A marker is its record less the page's content, so it can't fail to encode after the files are gone. "At most 2 KiB" is now "2 KiB beside its `cwd`", and R1b measures it. The 30-day removal waits for the first horizon |
| **Pin: "monotonic" didn't say what a suspend does** | A clock that counts a suspend would end a horizon that the host's own timer still holds open | §5.4: the horizon's clock stands still in a suspend, as the host's does, and R1b names the clock it reads. A time shown for a horizon is an estimate made when it is shown, and the lane carries the span (§7.2) |
| **Pin: the round rule and main's overlays** | I8's overlays were examples, and "later than the page" doesn't keep two overlays in order with each other | §8.2: the inventory is every deferred draw in the desk. Every overlay moves by the same number of rounds, in every window. I8 gains overlay-against-overlay pairs held to main's recorded order, with clipping, the focus and an IME composition, a captured pointer and the ten-round ceiling. R3's gate carries them (§10) |

## Revision 3.1: what changed

Round 3 found Round 2 closed but for three contracts and one missing test, and pinned three points for the first slices' gates. This revision closes those and moves nothing else.

| Finding | What was wrong | Closed in |
|---|---|---|
| **R3-P1-1** `Resumed` took a lookup's report for lineage | When the conversation's own file is gone, the daemon's lookup takes a saved id that *contains* the query, follows that one's compactions, and still reports the query as `compacted`. So the clause could prove a conversation that descends from another | **The clause is removed.** §4.2: the proof has three clauses (Same, Witnessed, Successor), each an equality of ids the daemon wrote into a header or an event. Nothing in `continue_info` is proof. A saved conversation that compacted more than once ends in the dock-again step, as a live one does (§4.5). The substring case is a specified rejection, with two fixtures (§4.2, R6a) |
| **R3-P2-1** A purge could erase a create's replay fence | The user's purge, and the user's delete at the cap, removed a deletion record inside the 15 minutes its create receipt was promised for. A lost reply's retry then made the page again | §1.10: removing for good is one operation with one rule. The page's files go at once, and inside the horizon the record stays as a small marker that answers the retry. Markers are bounded, and at their cap a removal waits and says so. §5.4: the horizon runs on the owner's monotonic clock and starts again at a restart, so no change of the wall clock ends it early |
| **R3-P2-2** The store's root came from variables the host strips | The host starts an extension with a cleared environment, so `SYNAPS_BASE_DIR` and `SYNAPS_RUNTIME_DIR` never reach it. A pid match says which daemon, not where it keeps its profiles | §1.3: **`pages/1` serves the default roots only** (`~/.synaps-cli` and its `run/`). Three checks, on what the host does pass, show the daemon is on them: `HOME`, the `plugin_root` of `initialize`, and the parent's registration (which became a proof in 3.2). A daemon on moved roots gets no pages and is told why. Nothing is guessed, and the parent's environment is never read. §7.2 follows |
| **R3-P2-3** Nested deferral can paint under a menu and hit-test over it | GPUI prepaints deferred draws in rounds and paints them by priority, and the pointer follows prepaint order. I7 checked what is seen | §8.2: a fifth fact, the round rule that follows from it, and **I8**, which tests what is seen and what is reached together, under every app overlay. Plan B's tests gain the same cases. The topology that passes I8 is the one built |
| **R3-P3-1** The charge isn't resident memory yet | 48 bytes a node is an accounting rule until it is measured | §8.4 says "enforced" of the charge only. R3's gate names the worst shapes and the overlap of old, new and held, and the caps aren't final before it (§10) |
| **R3-P3-2** A filter of a cut array | `where` over a cut array is an incomplete prefix, and its `head` or `count` isn't the whole input's | §3.4: that state travels, and an op gives a value only when what was read proves it. R1a's property composes ops and compares completeness |
| **R3-P3-3** Static kinds were called exempt from the frame gate | That wasn't measured | §8.2 and §10: what R3 ships passes the frame, reach and memory gates that apply to it. The row below that said "five parts" is corrected |

**Both of Revision 3's questions are answered** (Haseeb; Shady agrees): pages are daemon-only in v1, and the no-core rule stays, with the dock-again step (§11).

## Revision 3: what changed

Shady's Round 2 found the architecture and the ship order right, the bound-value `—` rule and the health generations closed, and eight contracts still loose. Each finding, and where it is closed:

| Finding | What was wrong | Closed in |
|---|---|---|
| **R2-P1-1** `RECONNECT` took a name for lineage | `resolved_via:"chain"` is a named pointer, not a compaction. `continue_info` says how an actor was made, not what it holds. The attach's `meta.journal_id` is the id the session started with | §4.2: finding and proving are two steps, and proving is **one predicate** on the held attachment's current header (Same, Witnessed, Successor; a fourth, Resumed, was removed in 3.1). A named chain is rejected as a name is. Nothing of a chat is shown before the proof (§4.3), the proof is a line of every send (§6.5, §9.2), and `pages.follow` is sent only from it (§7.2). **Stated plainly:** a live compaction no desk saw usually can't be proven and needs the chat to dock itself again (§4.2, §4.5) |
| **R2-P2-1** `base` was a revision, not a page | A retry could change or delete a newer page that took the id, and a retried create could bring back a page an agent deleted | §1.1 (`ver`: incarnation and revision, one opaque token). §5.2–§5.4 (every change and delete carries it; a create's replay has its own contract and horizon; receipts live on in the deletion record). The folder is checked before any receipt is answered |
| **R2-P2-2** Four transitions lost state | One tombstone an id; a damaged page reserved by a file that was gone; saves invisible to another process; "nothing changed" after a rename | §1.3 (an identity record a page; a deletion record an incarnation; **one owner process a store**, so there is no other process). §1.4 (failures before and after the commit; what a folder is). §1.10 (several deleted incarnations of one id; a restore moves `rev`; bounds). §2.5 and §7.2 (a save generation in the projection; deleted pages are paged) |
| **R2-P2-3** The isolation gate asked for the impossible | A notify marks every ancestor view dirty, so "0 for the frame" can't hold, and the fallback was a sentence | §8.2: a stated topology, what GPUI does in it, a gate in parts (seven then, eight since 3.1) that measures ancestor work apart, and Plan B as a plan with its own rules and tests. §8.1 and §8.5 follow |
| **R2-P2-4** The strip had nowhere to get its destination | No reply carried the canonical destination before a lease existed, and a moved link kept the old value's lineage | §3.3 and §7.2 (`pages.resolve`, which reads nothing). §3.7 (resolved again when a grant becomes a lease; `tgt` and the lease id fence every value; revoke and regrant) |
| **R2-P2-5** Presence was already thrown away | The client decodes an omitted `cost_usd` and worker count as 0 | §3.2: presence bits kept at the client's decode, which is desk work listed in R4 (§10), with fixtures that start from raw frames |
| **R2-P2-6** A prefix could become a total; the arithmetic was off | Elements past 5,000 were dropped silently under `sum` and `last`. 256 KiB times 4 isn't 512 KiB | §3.4 (a cut input gives the whole answer or none; an aggregate says what it left out). §8.4 (a charged size that is enforced, sums redone, and what is an estimate said so). §1.8 (the page's caps set by that budget) |
| **R2-P2-7** `open` was a new outbound power | A browser launch from an agent's string, with remembered consent | **Deferred from `pages/1`** (Haseeb). §2.4, §9.3. §2.8 keeps the contract a later link button has to meet |
| **R2-P3-1** Four loose claims | Folder matching called unverified; a daemon source had no freshness rule; `boot` meant three things; Appendix A's header said the opposite of its cells | §1.9, §3.2 and §4.2 (the folder is matched as text, and why). §3.5 and §3.6 (a daemon source's freshness; telemetry's `generated_at`). §1.1, §3.6 and §7.2 (`boot` fences replies, not drawn values). Appendix A |

**Haseeb's decisions on Revision 2's four questions, built in:** one store a profile (§1.3); another chat docking itself waits for one click, `SHOW THIS CHAT` (§4.3); rolling spans, with a time zone in synaps-dash later (§3.2); `open` deferred (§2.8).

**What else moved, as a consequence:**

- **Pages need the daemon.** A store is a profile's, and the extension learns its profile only from the daemon that runs it. An in-process `synaps` makes no pages (§1.3, and question 1 of §11).
- **A page's file is at most 128 KiB and 8,000 nodes,** half of Revision 2's, so that its memory row is a sum that holds (§1.8, §8.4). A cap can be raised after a measurement, and never lowered once pages exist.
- **A restore moves the page's revision,** so nothing sent before the delete can apply after it (§1.10).

## Revision 2: what changed (history)

Round 1's verdict was that the architecture is right and the authority and truth contracts were not ready. The table is as Revision 2 left it. Where Round 2 reopened a row, Revision 3's table above has its final form.

| Finding | What was wrong | Closed in |
|---|---|---|
| **P1-1** Consent bound to words | A page could name any session. Approvals left out the host, the store, the page's incarnation and the chat they act on. A pid and a process epoch stood in for identity | §1.1 (one identity model). §4.2 (the chat is `self` only, one resolver, a re-point never carries consent). §6.5 and §9.2 (one authorization record, checked again at dispatch). §3.7 (revocation). §6.6 (local state keyed by store and incarnation). §9.8 (the required cases) |
| **P1-2** `PluginCommand` is a second way to execute | A button's `command` could run an installed plugin's executable or tool, inline on the session's actor, with no bound | Removed. `pages/1` has no `command` (§2.4, §9.3, C4). An engine-command subset is a later design of its own (§10, R7). Plugin commands are not planned |
| **P1-3** File grants approved a spelling | Check-then-open raced a link. A grant hashed the path as written, not what it resolved to. The folder wasn't canonical | §1.9 (the canonical folder, or no page). §3.3 (descriptor-relative opens, checks on the opened file). §3.7 (a grant binds the canonical destination; `refresh` has the scheduled read's rules). §9.4 |
| **P1-4** A typed value could wear a live badge | One header for a block of mixed fields. A typed fallback drew under `reading…` | §2.2 (provenance per value; a bound path takes no typed value and draws `—` until it is read; mixed blocks say so; origin, health and accuracy are three labels). §2.3. §12 (the examples) |
| **P1-5** The change protocol lost freshness | Equal bytes woke nobody, so a failure and a recovery to the same value were invisible, and an unchanged value went stale. Results had no fence | §3.6 (value and health generations, last check, last success, produced time, monotonic deadlines). §3.4 (a selector that stops matching, bad JSONL lines). §7.2 (`wait` renews health; every result is fenced). §8.5 (the nine gate tests) |
| **P2-1** `self` mixed up the journal and the actor | `tool.call`'s `session_id` is the conversation's journal id, and an actor keeps its id across a compaction, a `/clear` and a `/resume` | §4.2 (the binding stores the conversation; the resolver follows proven lineage only), §4.5, §7.2 (`pages.follow`) |
| **P2-2** Atomic files are not an atomic store | A crash between the page and the index left a stale index. Tombstones lived in a file called derived. An unknown format was quarantined | §1.3 (records are truth, the index a checked projection, private modes), §1.4 (the commit and its recovery), §1.7 (unsupported is not corrupt), §1.10 |
| **P2-3** A five-second guard is not idempotency | The host retries after up to 120 s, with the same params. Saved forms had no precondition | §5.2 and §5.4 (`base`: a change names the revision it changes, so nothing applies twice; receipts kept in the page record). §2.5 and §7.2 (`pages.save` carries the incarnation, the form's revision and schema, and the value it replaces) |
| **P2-4** "Not the authorize colours" was false | Main's Deny is a ghost on `card_d` and its Allow the accent filled, which is what the mock's asks use. The grant strip was never drawn | C5. §6.5 and §9.5 (an origin distinction made of place, words and structure, not colour). §6.1 (the head's two zones). §9.8 and Appendix A (hostile fixtures beside the real card) |
| **P2-5** A cached child view is not isolation | A cached view that draws afresh draws its cached children afresh. F10 and §6.4 disagreed on Reduced. F1 included a dock | §8.1 (what is counted, and "static grid"), §8.2 (the mechanism, and the test that must pass before any block kind is built), §8.5 (whole-window gates) |
| **P2-6** The bounds left out the expensive parts | An active dock is outside the tab cache. Serialized bytes are not resident bytes. Four loaded pages against nine panes. No queue or pending-byte limits | §8.4 (steady and peak, by part; a page on screen is never evicted). §4.3 and §4.7 (dock admission, and what a Full attach costs). §7.2 (backpressure). §3.3 (bounded I/O). Commands are out of v1, so their runner's bounds are §3.9's to design |
| **P2-7** The daemon projection was field names | Omitted fields read as zeros. The cost page mixed one host with all hosts. Telemetry money is an estimate | §3.2 (`daemon/1`, a tested projection with nulls; telemetry's host and time rules; the estimate's label). §12.2 |
| **P3-1** Deferred-tool cost overstated | Activation can add a round, and deferral depends on the transport | §5.1 |
| **P3-2** Loose contracts | 1–16 against 0–16 ops, an outline-only `read`, a 24-row `list`, "no timer", the `data/` exception, the launcher one-liner, a partial Appendix A | §1.8, §5.3, §8.3, §1.3, §7.2, Appendix A |
| Socket and remote judgment | Who authenticates what | §9.6 |
| Ship order | The first bite was too large | §10 follows Shady's seven steps |

Round 1 answers of Haseeb's that still stand: the cards extension's own socket; **no command sources in v1**; a chip and Ctrl P, never an automatic tab; a tail, a composer and `OPEN` to the real prompt; host-wide history plus labelled live totals for the folder; any main chat in the canonical folder may edit content, and an approval never transfers.

---

## TL;DR

- **A page is a tab the agent builds from typed blocks.** The desk draws every block natively. There is no HTML, no webview and no script. `pages/1` opens no link either: a URL is text, and a link button is a later design (§2.8).
- **A third tool in the `cards` plugin:** `page`, which the model sees as `cards_page`. One call carries a page id, the version it changes, its title, its sources and up to 16 block ops, applied together or not at all. It is off by default (`extension.cards.pages`).
- **The extension owns the pages.** Each profile has one store, in its own folder: `~/.synaps-cli/pages/<id>/` for the default profile. `pages/1` serves a daemon on its default folders only (§1.3). One extension process owns a store at a time. Pages outlive the chat that made them, compaction and a daemon restart.
- **The desk only renders.** It reads pages over a small socket the extension serves, on the pattern the desk already uses for telemetry (#135). The cards channel can't carry a page: it is session history (C1), and the desk also runs on another machine than the daemon (C2).
- **One identity model** (§1.1). A store, a page incarnation, a source definition and a chat binding each have an id. Everything the user approves is bound to those ids and checked again when it acts. Every change names the incarnation and revision it changes.
- **Layout** is a 12-column grid, with a span per block, plus one docked chat.
- **Eleven block kinds:** `markdown`, `stats`, `status`, `plan`, `list`, `table`, `chart`, `log`, `chat`, `actions` and `form`.
- **Bindings keep a page live for no tokens.** The desk reads daemon values and telemetry. The extension reads files, on the daemon's machine. **`pages/1` runs no command**, from a source or from a button.
- **Every value says where it came from** (§2.2): typed by the agent, read from a named source, or kept by the user. A bound value draws `—` until it is read. A value that isn't whole says so, or isn't drawn.
- **The chat is the session itself,** docked. It is always the chat that docked itself (`self`), in the page's folder. The dock shows a chat only after one predicate proves, on the attachment it holds, that this is the page's conversation (§4.2).
- **Buttons** tell the page's chat, halt it or refresh the page's sources. A form tells the chat or keeps its values with the page. Each act that leaves the page asks in place, naming the recipient.
- **Budgets** (§8): a static page asks for no frames. A changed value draws the blocks bound to it and the page's empty shell. A loaded page is at most 1 MiB at rest and 2 MiB at its own peak.
- **What ships first** (§10): the contract and store, the read-only service and launcher, then a small desk slice: a page of `markdown`, `stats` and `status`, opened from a chip or Ctrl P, edited live.

---

## 0. Where the code disagrees with the brief

| # | The brief, or the canon it leans on | What the code says | Here |
|---|---|---|---|
| C1 | "Reuse the existing cards/blocks channel" for the wire | That channel is the session's history: a tool call and a digest-bound result line, which the desk folds (design §2.2, blocks §1.6). It carries nothing at rest. Compaction empties the board (blocks §5.2), and only the session tab on screen is attached (`DESK:sd/tabs.rs:1-6`) | The history lane is kept for the chip and the edit signal (§7.1). The page's state travels on a second lane (§7.2) |
| C2 | "The extension owns the pages… The desk only renders" | The desk ships a remote launcher: the desk on one machine, the daemon on another, over forwarded sockets and two narrow whitelisted reads (`DESK:scripts/synaps-desktop-remote:1-27`). There the desk can't read the daemon host's files. How often Haseeb runs it that way is *(unverified)*; the design has to work either way. And an extension can't push to a client (`CLI:docs/extensions/protocol.md:70`) | Kept, and made true: the extension serves the store on a socket of its own, as synaps-dash serves telemetry (`DASH:README.md:39-78`; `DESK:sd/telemetry.rs:1-32`). The desk never opens a page file |
| C3 | Bindings "the desk refreshes itself", a file or a command among them | A file is on the daemon's machine, and a desk that read it would read the wrong machine's | §3.1: the desk reads what it already holds, and the extension reads files |
| C4 | Buttons "call an allowlisted extension tool" | No client frame runs a tool. The nearest is `SessionCommand::PluginCommand` (`CLI:ae/session/types.rs:1261`), and it is not an allowlist of anything: its backend is the plugin's executable, run in the plugin's root with the slash arguments, awaited with no timeout and no output cap (`ae/skills/commands.rs:88-113`), or an extension tool called with no prompt channel (`:145-208`). It runs inline on the session's actor (`ae/session/actor_cmds.rs:361-395`). A skill command only returns text, and an interactive one is refused (`commands.rs:115-135`) | **Not in `pages/1`.** A button tells the chat or halts it (§2.4). Shady's P1-2 |
| C5 | "anything mutating asks the user, like cards' allow/deny" | Cards have no allow or deny. That is the authorize card, the daemon's permission prompt, which agent UI never resolves (design §5.1). And colour can't tell the two apart: main's Deny is a ghost on `card_d` and its Allow the accent filled (`DESK:sd/authorize.rs:953-975`, `:1413-1419`), the same roles the mock's asks use | Pages ask in place, and what sets an ask apart is where it is, what it says and how it is built (§6.5, §9.5). Never a colour |
| C6 | Cards "carry no power" (design §5.2) | A source that runs a command is power, and so is a button that runs a plugin's | Neither is in `pages/1`. The one new power left is reading a file outside the page's folder, which asks (§3.7) |
| C7 | The top strip (`at:"top"`, desk #119) as a placement that exists | It isn't on main. Desk #119 and cards #15 (`blocks/2`) are open | Pages don't depend on it |
| C8 | "A page is a new placement for blocks" | Block kinds are sized for a transcript: a note holds 1,500 characters, a series 32 numbers, a conversation 32 live blocks (blocks §1.5, §7). The board is bound to history. And `cards_block`'s definition is frozen for B5's measurement | A sibling tool and catalog (§5). The block grammar is reused: ops, paths, items, sanitizing, the digest |
| C9 | Settings and Usage as the model for a page tab | They are singletons with two fixed slots (`DESK:sd/views.rs:863`, `:351`), "one of each at most… never saved or reopened" (`sd/tabs.rs:8-13`) | `Kind::Page` is a view kind with an id, and the per-view arrays become a small map (§6.1) |
| C10 | A "cost dashboard for a project" from a telemetry query | Telemetry has no folder dimension. Its filters are `from`, `to` and `host`, where `host` is the machine a request was made on, not the one the desk is connected to (`DASH:docs/telemetry-api.md:12-15`) | History is a host's or all hosts'. The folder's part is its live sessions, labelled as that (§12.2) |
| C11 | An embedded chat as one block among blocks | The desk attaches Full history only (`DESK:sc/conn.rs:92-98`), one attachment is one connection, and a view kind attaches nothing (`DESK:sd/tabs.rs:70-72`) | One chat a page, docked, sharing its session's store when a pane already holds it (§4) |
| C12 | An "open in browser" block as the escape hatch | Cards forbid links (design §5.4), the desk opens no URL anywhere today, and starting a browser from an agent's string is an outbound power of its own (Shady R2-P2-7) | **Not in `pages/1`** (Haseeb's decision). A URL is drawn as text. §2.8 keeps the contract a later link button has to meet |
| C13 | A third agent tool, paid for on every request | It needn't be, in some setups. With progressive disclosure on, a tool is a catalog line until it is activated (cards `docs/blocks-deferred.md`) | Never pinned. §5.1 says which setups defer it and what the first page costs |
| C14 | "Owner session" as one id | `tool.call`'s `session_id` is the conversation's journal id (`CLI:docs/extensions/protocol.md:232`). The daemon attaches by an actor id, which stays through a compaction while the journal id moves (`DESK:sc/protocol.rs:944-947`), and also stays through `/clear` and `/resume`, which begin another conversation under it (`CLI:ae/session/handle.rs:79-87`, `:100-127`) | A page stores the conversation. The desk finds a session for it in the daemon's list, and shows it only once one predicate proves it on the attachment it holds (§4.2) |
| C15 | Pages persist "under `~/.synaps-cli/pages/`" | Profiles share that base folder, and each profile keeps its sessions and its named chains in a folder of its own under it (`CLI:core/config.rs:132-138`, `core/session.rs:731-733`, `core/chain.rs:23-25`). A page's chat is one profile's conversation | One store a profile: that path is the default profile's, and a named profile's is in its own folder (§1.3) |

What the brief got right and the code confirms: typed native blocks, no webview, bindings that cost no tokens, extension ownership.

---

## 1. Page model and file format

### 1.1 Identities

Every approval, every cached value and every result in flight is tied to these, and to nothing else. A name, a path, a pid or a title is never an identity.

| Identity | Names | Minted | Used for |
|---|---|---|---|
| `store` (`st-` and 32 hex) | One page store: one profile's `pages/` on one machine (§1.3) | At random, once, when the store is made. Kept in `store.json` | The namespace for everything a desk remembers (§6.6). Two machines, or two profiles of one machine, with the same paths and page ids are two stores |
| `boot` | One run of the process that owns a store | At random, at each start | **A fence on replies and cursors** (§7.2): a reply from another boot is dropped, and a cursor from another boot resets. It is not part of a drawn value's lineage (§3.6), and never the store's identity |
| Daemon life | One daemon lifetime: `Welcome`'s `boot_id`, `generation` and `pid` (`DESK:sc/protocol.rs:822-858`) | By the daemon | Fencing what was found, attached or proven. It is "not an actor's identity" (`:850-851`) |
| `inc` (`pg-` and 24 hex) | One incarnation of a page | At random, when the page is made. A restore keeps it. An id made again after a delete gets a new one. An unsupported page whose records name none has none, and is given none (§1.4) | Approvals, kept values, local settings, and the fence on every asynchronous result |
| `rev`, and each block's `rev` | A revision, within one incarnation | Counted by the extension | Painted targets (§6.5), fences. **Never by itself the page a call means** |
| `ver` (the incarnation's 24 hex, a dot, and `rev`: `5b1e0c9a77d24f08a3c61e2d.14`) | One revision of one incarnation | Computed | The precondition of every change and delete (§5.2), and what a chip opens (§7.1). To the model it is one opaque token |
| `def` (16 hex) | One source definition: SHA-256 over `pages/1`, NUL, the source's name, NUL, its normalized JSON | Computed | Grants and leases (§3.7), and the lineage of a last good value (§3.6) |
| `tgt` (16 hex) | The canonical destination of a file outside the page's folder, as the extension resolved it: SHA-256 over that path | Computed, at each resolution (§3.3) | Grants, leases, and the lineage of that file's value. A link turned elsewhere is another `tgt` under the same `def` |
| `lease` (`ls-` and 12 hex) | One lease: one connection's leave to read one outside file | At random, when the lease is made | The fence on a value in flight (§3.7). A revoke and a new grant of the same thing make another one |
| `bind` (`cb-` and 16 hex) | One choice of the page's chat | At random, when a chat docks itself. Kept across a proven compaction. New on any re-point | Remembered consent and the dock's attach (§4.2) |
| `conv` | A conversation: the journal id the host gives in `tool.call` | By the daemon. It changes at a compaction | What a page stores for its chat and its writers |
| Actor | `SessionMeta.id`: what the daemon attaches by | By the daemon. It can outlive its conversation | What finding returns (§4.2). Never stored in a page, and never proof |
| Attachment | One `attach_seq` of one `Live` (`DESK:sd/live.rs:157-162`) | By the desk | What a proof is evaluated on (§4.2), and the last fence before a message is sent |

- **Durable and transient are kept apart.** `store`, `inc`, `def`, `tgt` and `bind` are durable. `boot`, the daemon life, the actor, the attachment and the lease are transient: they are checked each time something acts, and never remembered as consent.
- **A digest is a reference, not a credential.** Anything running as the user can compute one. What it does is stop consent given for one thing being used for another (§9.6).

### 1.2 What a page is

| Field | Rule |
|---|---|
| `id` | The agent's choice, `^[a-z][a-z0-9_-]{0,31}$`, unique among live pages in the store. It names the page in ops, in messages and on disk |
| `inc` | §1.1. The model sees it inside `ver` (§5.3) |
| `title`, `sub` | ≤ 80 and ≤ 120 characters, sanitized (design §5.2). The tab says `title` |
| `owner` | The conversation that made it (`conv`), its canonical folder (`cwd`) and that folder as the host wrote it (`cwd_given`, §1.9). The host wrote the conversation and the folder in `tool.call`'s `params` (`CLI:docs/extensions/protocol.md:203-241`); the model can't set either. It never changes. It is kept twice: in the page's identity record, which is the authority, and in the page record, which is the spare (§1.4) |
| `created` | The create's receipt: its digest, conversation and time (§5.4). It never rolls off |
| `writer` | Who last changed the page, and when: a conversation, or the user for a restore. Each block and source also records who last changed it (`by`) |
| `rev` | Counts the committed changes to what the page says, from 1: an agent's change, and a restore (§1.10). A kept form value doesn't move it (§2.5) |
| `chat` | The chat binding, when the page has a `chat` block (§4.2) |
| `sources` | Up to 8 named sources (§3) |
| `blocks` | Up to 24 blocks, in order (§2) |
| `receipts` | The last 8 changes: what was asked and what it became (§5.4) |
| `format`, `catalog` | The record's layout (an integer, 1) and the catalog (`pages/1`), §1.7 |

A page belongs to a folder, not to a conversation. It survives its chat's end, a compaction, a daemon reload and a restart.

### 1.3 The store

```
<dir>/pages/               0700. <dir> is the profile's own folder
  store.json               {format, store, profile, created_ms}. Written once
  .lock                    held by the one process that owns the store, for as long as it runs
  index.json               a projection of the records below. Checked and rebuilt. Never the truth
  <id>/ident.json          who this page is: {format, id, inc, created_ms, owner, created}. Written once
  <id>/page.json           the page record
  <id>/saved.json          the kept-values record (§2.5)
  <id>/data/               files this page may read with no grant (§3.3)
  .gone/<inc>.json         a deletion record, one for each deleted incarnation (§1.10)
  .trash/<inc>/            that incarnation's folder, until it is restored or removed
```

- **One store a profile** (Haseeb's decision). `<dir>` is the profile's config folder: `<base>` for the default profile and `<base>/<profile>` for a named one (`CLI:core/config.rs:132-138`). That is where the profile's sessions and its named chains already are (`core/session.rs:731-733`, `core/chain.rs:23-25`). So a page and every conversation it could dock share one namespace, and the brief's `~/.synaps-cli/pages/` is the default profile's store. Two profiles are two stores with two ids, and share no page, no approval and no kept value.
- **`pages/1` serves the default roots only: `<base>` is `$HOME/.synaps-cli`, and the run folder is `<base>/run`.** A daemon can be moved by two variables, `SYNAPS_BASE_DIR` for what it keeps and `SYNAPS_RUNTIME_DIR` for its sockets and its registration (`CLI:core/config.rs:75-83`, `ae/events/registry.rs:28-37`). Neither reaches an extension:
  - the host clears the environment and passes on `PATH`, `HOME`, `LANG`, `TERM` and `XDG_RUNTIME_DIR`, and nothing else (`CLI:ae/extensions/runtime/process.rs:825-834`);
  - `initialize` carries the plugin's folder, its config and the host's features (`:1407-1423`);
  - the daemon's registration names its pid, its profile and its socket, and no folder (`ae/daemon/registry.rs:16-31`).

  synaps-dash reads those two variables, and in an extension the host started they are never set (`DASH:main.ts:94-100`). So the extension can't be told a moved root, and it doesn't guess one (Shady R3-P2-2). **A daemon on moved roots has no pages in v1.** A named profile under the default base is served as before.
- **It uses those roots only once the host has shown they are its own.** Three checks, on what the host does pass. All three must hold:

  | # | Check | What it shows |
  |---|---|---|
  | 1 | `HOME` is set and absolute | `<base>` can be named. It is the daemon's own `HOME`, passed on |
  | 2 | `initialize`'s `plugin_root` is `<base>/plugins/<name>`, compared as text, component by component, **and never resolved** | **The host's base is `<base>`.** The host finds a plugin by walking `<its base>/plugins/` and then the project's `.synaps/plugins/`, and hands the path it found, unresolved, to `initialize` (`CLI:ae/extensions/manager.rs:73-84`, `:2155-2184`, `:2225`, `:810-816`). A daemon on another base hands over another path. `<base>/plugins/<name>` may itself be a link to a checkout: the text is what is compared, not where it leads |
  | 3 | **The parent proves it is the daemon of one `daemon*.json` in `<base>/run/`** (the proof, below). A record that names the parent's pid is a candidate, and nothing more | The parent is a daemon, it is alive, its run folder is the default one, and it says itself which profile it serves |

  | The daemon runs with | Fails |
  |---|---|
  | `SYNAPS_BASE_DIR` only (its run folder moves with it) | 2 and 3 |
  | `SYNAPS_RUNTIME_DIR` only | 3 |
  | Both | 2 and 3 |
  | A moved base, and its run folder pointed back at `~/.synaps-cli/run` | 2. This is the case a pid match alone gets wrong: the right daemon, and the wrong folder for its profiles |
  | A moved run folder, and a dead daemon's record under `~/.synaps-cli/run` with the parent's pid | 3, as it should. A pid match alone passed it, for the dead daemon's profile |
  | The default roots, with cards loaded from a project's `.synaps/plugins/` | 2. A project's copy takes the user's place while it is there (`CLI:ae/extensions/manager.rs:70-84`), so installing cards for the user isn't enough |
  | No daemon: an in-process `synaps` | 3 |

  - **A check that fails turns pages off and says which.** Without `HOME` the tool isn't declared: there is no folder to speak of. When 2 or 3 fails, the tool is declared and every call is refused with the reason, and nothing is applied. No store is opened and no socket is served. **It never falls back to another folder,** and it never starts another cards process, or hands a call to one, to own the pages in its place.
    - Check 2, under a moved base: `cards_page: pages need a Synaps daemon on its default folders. This one loads its plugins from /data/synaps/plugins, not ~/.synaps-cli/plugins. Nothing was made`.
    - Check 2, from a project's copy: `cards_page: pages need the cards installed for the user (~/.synaps-cli/plugins/cards). This chat runs a project's copy, ~/Projects/x/.synaps/plugins/cards, and that copy takes the user's place while it is there. Nothing was made`. It says so whether or not the user's copy exists, because the project's would shadow it either way (Shady, Round 3.1). Cards and blocks from that copy work as they do today.
    - Check 3: the lines under the proof, below.
  - **The parent's environment is never read** (`/proc/<ppid>/environ` would answer on Linux). The host clears the environment to keep the daemon's secrets from extensions, and cards doesn't go round that.

  **Check 3 is a proof, not a pid read** (Shady R3.1-P2-1). The host starts its extensions *before* the daemon publishes its own record: the daemon runs discovery and waits for it (`CLI:ae/daemon/mod.rs:1063-1080`), and only then calls `Daemon::start`, which binds the socket and writes `daemon*.json` (`:469-481`). And pids are given out again. So when cards starts, a dead daemon's record of *another profile* can be the only one that names its parent's pid. Under a moved run folder it stays the only one. Revision 3.1 named that gap and left it. A record is now a **candidate** until the parent answers for it:

  | Step | The extension | Holds when |
  |---|---|---|
  | a | Reads `<base>/run/daemon*.json`, each opened with no link followed, in a folder that is the user's and private | A candidate has `getppid()` as its `pid`, and the file name its `profile` gives: `daemon.json`, or `daemon-<profile>.json` (`CLI:ae/events/registry.rs:1226-1238`) |
  | b | Connects to the socket beside the candidate: `<stem>.sock` in that folder, never a path read out of the record | Where the platform says who listens (`SO_PEERCRED` on Linux; `LOCAL_PEERPID` and `getpeereid` on macOS), it is this user and its pid is `getppid()`. Elsewhere, it is this user |
  | c | Sends one `hello`, as every client does, at the record's `protocol_version`, and reads one frame | The frame is `welcome` (`CLI:ae/daemon/conn.rs:239-256`) |
  | d | Compares, and closes | `welcome.pid` is `getppid()`. `welcome.profile` is the candidate's. `welcome.generation` is the record's `generation`, **read again after the welcome**, with its `pid` and `profile` as they were. `getppid()` is still what step a read |

  - **Why this is a proof.** Only a live process answers, and it says its own pid, profile and generation (`CLI:ae/session/wire.rs:700-722`). A dead daemon's record leads to a socket nobody answers on. If a daemon of that profile has started since, it leads to one that answers with another pid. The process that now has the reused pid answers on its own socket, for its own profile, or it isn't a daemon and answers on none. **So a pid in a file never chooses a store. The parent's own word does.**
  - **No attach, and no new frame.** `hello` and `welcome` are the handshake every client opens with (`wire.rs:370-388`), and the daemon answers it before it allocates anything for the connection: no session, and no place in any roster (`conn.rs:239-262`). The `hello` is `{"type":"hello","protocol_version":3,"client":{"kind":"rpc","instance":"<a uuid>"},"cwd":"/","client_version":"cards <version>"}`: no name, no environment, and nothing asked for. R1b pins it, and the `welcome` it reads, to bytes taken from the pinned daemon. The extension sends nothing after it, and closes as soon as it has compared: an open connection counts as a client and keeps an idle daemon up (`ae/daemon/mod.rs:619-622`), so one is never kept.
  - **It says `hello` only in a protocol it knows.** Today that is 3, the only one the daemon takes (`wire.rs:58`, `:127-128`). A record at another `protocol_version` isn't tried. This is the one coupling the proof adds: cards reads four fields of one daemon frame. A daemon that changes its handshake turns pages off, closed, until cards learns the new one. It never turns them to another store.
  - **Bounded.** One attempt takes at most 2 s from connect to close, which is also how long the daemon waits for a `hello` (`conn.rs:23`). The `welcome` carries the daemon's session list (`wire.rs:705`), which the extension has no use for: it decodes the line as it arrives, keeps `type`, `pid`, `profile` and `generation`, and skips the rest, so a long list costs it no memory. A line past the wire's own frame limit (`wire.rs:133`) fails the attempt. Candidates are tried one at a time, and 8 at most in a pass: a run folder with more than 8 records naming one pid is refused as it stands.
  - **It runs after `initialize` is answered, never inside it.** The host waits for its extensions before it starts the daemon, up to 10 s (`EXTENSION_DISCOVERY_WAIT`, `mod.rs:58`), and the daemon is what would answer. An `initialize` that waited for a `welcome` would be waiting for the host that is waiting for it. So `initialize` is answered from checks 1 and 2, which read its own params and environment and nothing else. Discovery then runs on its own thread: one attempt at once (a cards process started under a daemon that is already up is proven in milliseconds), then at 250 ms, 500 ms and 1 s, then every 2 s for a minute. After that, only when a call arrives.
  - **Unproven is closed.** Until an attempt holds, nothing under any `pages/` is opened, read, locked, checked or made, no socket is bound, and no `cards_page` call is applied. A call that arrives meanwhile starts an attempt if none is running, waits up to 2 s for it, and then goes on, or is refused with what the last attempt found:

    | The last attempt found | The call is told: `cards_page: pages need a Synaps daemon on its default folders, and` … `Nothing was made` |
    |---|---|
    | No candidate | `no record in ~/.synaps-cli/run names this one` |
    | A candidate, and nobody answers on its socket | `daemon-old.json names this process, but nothing answers on daemon-old.sock. That record is a dead daemon's` |
    | Another process answers | `daemon-old.sock answers as pid 4410, which isn't this chat's daemon (pid 5120)` |
    | The record and the `welcome` disagree on the generation | `this one is restarting (its record says generation 3, and it answers 4). Try again in a moment` |
    | A protocol it doesn't know | `this cards doesn't know daemon protocol 4` |

  - **Several candidates.** Each is tried, and exactly one must hold. So a dead daemon's record beside the parent's own no longer turns pages off (3.1 refused "two records naming the parent"), and it never chooses. Two that hold can't both be true, since a daemon serves one profile (`mod.rs:471-480`). That is closed as well, and says so.
  - **A proof is this process's, for this parent.** It is held in memory. It is never written, and never taken from a file or from another process. The owner reads `getppid()` again before each write, from the tool or from the socket, and every 5 s. If it has changed, the parent is gone: the owner stops serving, frees the store's lock and exits. A reload keeps the daemon's pid and moves its generation, and stops its extensions first (`CLI:ae/daemon/reload.rs:571`). The cards process the new image starts proves again, against the new record.
  - **What stays out of scope** is §9.6's: another process of this user that sets out to answer as the daemon. It can already write the store's files. The proof is against an accident, and that accident is closed.
  - **Every Unix the same way.** The checks need `HOME`, `getppid`, files and a Unix socket. On Linux the extension also reads its parent's argv (`/proc/<ppid>/cmdline`, as `DASH:main.ts:125-131`) at `initialize`. To a parent that isn't a daemon it says so in the refusal, instead of waiting on a proof that can't come. That is a courtesy; check 3 is the rule.
  - **Tested** (R1b's gate), each with the extension started as the host starts it: in a cleared environment with those five variables, with the test as its parent answering `hello` as the daemon does, and once under the pinned daemon itself.
    - **The root setups:** the default profile; a named one; a moved base; a moved run folder; both; a moved base with the default run folder; cards under a project's plugins, with and without the user's copy beside it; the user's copy reached through a link; no record at all; two cards processes on one store.
    - **The proof's three** (Shady R3.1-P2-1). In each, nothing of the stale profile's store is opened, recovered, locked or written: its `pages/` is byte for byte and inode for inode as it was, its `.lock` can still be taken by the test, no socket is bound for it, and no call is applied.
      1. **A reused pid.** A dead daemon's record of another profile names the parent's pid: alone, and beside the parent's own record. Alone, pages stay closed. Beside it, the parent's is proven and its store is the one opened.
      2. **The parent's record late.** That dead record, with the parent's own published only after 8 s, and after 70 s: closed until then, and the right store after. The 70 s case is proven at the next call.
      3. **A moved run folder.** The parent keeps its record elsewhere, and only the dead record is under the default one: closed for good, with the refusal that says why.
    - **And:** another live daemon answering on the candidate's socket; a `welcome` one generation on from the record, then the next attempt; a listener whose pid isn't the parent's, where the platform gives one; a daemon protocol it doesn't know; a `welcome` with 5,000 sessions, read in bounded memory; `initialize` answered in its usual time with no daemon socket there at all; the parent gone after the proof.
- **Pages need the daemon.** An in-process `synaps` has no record and no socket that answers for it, so check 3 never holds there: its extension can't tell which store is its own, and the desk couldn't dock its chats anyway. Where the extension can tell that its parent isn't a daemon at all (Linux, by its argv), the refusal says that instead: `cards_page: pages need the Synaps daemon, and this chat runs in-process. Nothing was made`.
- **One owner process a store.** The extension takes an exclusive `flock` on `.lock` once its daemon is proven (check 3, above), not before, and keeps it until it stops, as it does for its socket (§7.2). `.lock` is made once and never removed or made again, so every process locks the same inode. Only the owner writes records, serves the lane and answers `cards_page`, and only after it holds the lock and the check (§1.4) has run. A second process that finds the lock held writes nothing and says why: `cards_page: another cards process owns this profile's pages (pid 4410)`. It tries for the lock again at each call, and every 5 s until it holds it, so a process started just before the old owner stopped takes over by itself. The kernel frees the lock when the owner dies. The next process to start takes it, runs the check (§1.4) and serves under a new `boot`. So no change is ever made by a process other than the one that counts and announces changes (§7.2), and there is no second process whose writes need detecting.
- **Records are the truth:** `store.json`, each `ident.json`, `page.json` and `saved.json`, and each deletion record. `index.json` is derived from them and nothing else. Losing it loses nothing.
- **A `pages/` that isn't a store is left alone.** A folder of that name that isn't empty and has no valid `store.json` is not used, and the tool says so. A profile named `pages` would have its own files there.
- **Who touches what.** The owner is the only reader and writer of every record and of the index. **`data/` is the exception, by design:** the agent's tools and scripts write there, as the user, and the extension only reads it. The desk opens nothing in this tree.
- **Private.** Every directory is 0700 and every file 0600, from creation (never created wider and narrowed after). Files are opened with `O_NOFOLLOW` and `O_CLOEXEC`. A `pages/` that exists with group or other bits, or isn't the user's, is not used: the tool refuses and the socket isn't served, and both say why.

### 1.4 Commits and recovery

Every write below is made by the owner, one at a time.

**A create:**

1. Run the check below.
2. Build the page aside, in `<id>.new.<pid>.<n>/` (0700; a page id has no dot, so the name can't be one): `ident.json`, `page.json` at `rev` 1, and an empty `data/`. Sync each file and the folder.
3. **Rename the folder to `<id>/`,** refusing to replace anything (`renameat2` with `RENAME_NOREPLACE`, or `renamex_np` with `RENAME_EXCL`; where neither exists, the check in step 1 under the owner's lock is the guard). The rename is the commit: a page never exists with an identity and no record.
4. Sync `pages/`, then rewrite `index.json`.

**A change:**

1. Run the check.
2. Read `ident.json` and `page.json`. Hold the call's `base` against them (§5.4), apply the call, and build the new record: `rev + 1`, the new receipt.
3. Write it to a private temporary file beside it (`page.json.tmp.<pid>.<n>`, 0600), sync it, and **rename it over `page.json`.** The rename is the commit.
4. Sync the folder, then rewrite `index.json` the same way.

**A failure is one of five kinds, by where it falls:**

| It fails | What is true | The answer |
|---|---|---|
| **Before anything: the check that admits the write** | Nothing of this call ran. An earlier sending of it may have committed, and this one can't know | Refused: `cards_page: the store couldn't be checked before this write (<error> on <dir>). This call did nothing. Send it again later`. Never `nothing changed` (§1.10) |
| **Before the commit:** the temporary write, its sync, or the rename | The old record stands whole. The temporary is removed | Refused: `cards_page: couldn't store the page (<error> on <dir>); nothing changed` |
| **After the commit: the folder's sync** | The new record is what every reader now reads. Whether it would survive a power loss isn't known | **`ok`,** built from the record as it is read back, with one more line: `Stored, but the disk didn't confirm it (<error>): a power loss now could undo it`. The receipt went in with the rename, so a retry answers `already applied`. The owner tries the sync again at every check until it succeeds, and `info` says `unsynced` meanwhile |
| **After the commit: the read back** | The record is committed. The entry is still the last check's, and so is its fingerprint (below) | `ok`, as written. A read of that page is refused until a check passes, in words that say it is stored (below). The owner owes a check |
| **After the commit: the index** | The record is committed | `ok`. The next check rebuilds the index, and the owner owes one |

- **Nothing is undone after a rename.** Saying "nothing changed" wouldn't undo it.
- **If a power loss does undo a commit,** the store comes back one revision behind what an agent was told. That agent's next `base` names a revision the store doesn't hold, which is a conflict, and it reads (§5.4). A desk sees a new `boot` and reads everything again; it takes a lower `rev` for a page only across a change of `boot` (§7.2).

**The check** runs at the owner's start, before every write, and from the owner's keeper 15 minutes after its start and then once a day (`R2A:cx/page/store.rs:464`; `R2A:cx/page.rs:505-510`, `:474-478`). **And at the keeper's next 5 s tick while the owner owes one** (Revision 3.5; built in R2a.1a, and the read's part of it in R2a.1b): a step after a commit failed (a read back, a journal's later step, the index's write: `R2A:cx/page/store.rs:1248-1257`, `:1262-1271` are where the store knows it today), or a read of a live page was refused (below), and no check has passed since. A check that fails is still owed. **No read runs it, and no read repairs anything.** That is enough for the two lists, which answer what the check last saw. It isn't enough for a read of a page's content, which is held to the entry's fingerprint instead (below). A record changed behind the owner is therefore heard of at the next write, at the keeper's next check, or within a tick of the first read that meets it. Until then a read of that page is refused, and never answered from the changed files. The check does this:

- Temporary files and folders of writers that died are removed: regular files and directories of exactly those name patterns whose pid is gone, and no link is followed (as `DESK:sd/blockfiles.rs:18-26` sweeps).
- Each deletion record finishes the move it describes (§1.10).
- Each `<id>/` is held against its index entry by the size, time and inode of `ident.json`, `page.json` and `saved.json`. A record the entry doesn't match is read, validated, projected and fingerprinted again (below). So is a folder whose entry a refused read marked, whatever its stats say (below). An entry with no folder goes. A folder with no entry is added.
- A folder's sync that failed is tried again.
- If anything differed, the index is rewritten, and each difference in what the lane answers is counted as a change (§7.2), so a connected desk hears of it. A title changed behind the owner at the same `rev` is one, and so is a block's text, which no field of the row shows: it is counted by its fingerprint (R2a.1b). A marked page that the check read again is counted too, where nothing of it differs (below).

**A read answers the checked page, or it is refused** (Shady, Revision 3.3, P2-3, and Revision 3.4, P2-1; built in R2a.1b). No read runs the check, and that alone doesn't make a read safe: the entry a read starts from is the last check's, and the files are read now. At `398c1e2` the two were paired and held to nothing (`R2A:lane/methods.rs:322-333`; `R2A:cx/page.rs:836-856`; `R2A:cx/page/store.rs:718-733`). Revision 3.4 held them to the index row, and a row doesn't say what a page holds: a block's text, a button's payload, a source's path or a kept value can change with every field of it the same (`R2A:cx/page/store.rs:1553-1564` keeps counts, and `:1128-1143` keeps `sgen`). So the entry keeps a fingerprint of what the check read, and a read is held to that. The reads that no check precedes are one function: the tool's `read` in each of its forms, `pages.get`, and the look at a page's sources that `pages.watch` takes for a grant.

**The fingerprint** is SHA-256 over the three records as the check leaves them: for each of `ident.json`, `page.json` and `saved.json`, in that order, whether it is there, its length, and its bytes exactly as they were read. A kept-values record the check set aside counts as not there, and an identity record the check wrote again counts as the bytes it wrote. It is 32 bytes an entry, kept for a live page only, since nothing reads another's content. It is never served and never shown.

- **Why the bytes.** A read's answer is made from those three files and from nothing else (`R2A:lane/methods.rs:322-333`; `R2A:cx/page.rs:836-856`). So equal bytes are an equal answer, in every field there is and in every field a later build adds, and no list of fields is kept up, which is what failed twice. The bytes are in hand already: the check reads each record whole before it parses it (`R2A:cx/page/store.rs:622-636`), and so does a read. So it costs one pass of a hash this crate links already (§1.1's `def`), over a page of at most 128 KiB (§1.8), usually a few KiB, and never more than the 1 MiB a record is read to (`:94`). No file is opened for it. That is under a millisecond for a page at its cap *(an estimate)*. A digest of the normal form would build that form again at every check and every read, and would cover only what the form keeps. The size, time and inode the check holds already say that a file probably didn't change, and not that it didn't. Keeping the documents to compare them is megabytes.
- **What it costs:** bytes that differ and parse to the same page (a file written again by hand with other spacing) count one entry, and a desk reads once more. It never errs the other way.
- **When it is computed.** By the check, for each folder it reads, from the bytes of that read. After each commit of the owner's, by the read back that projects the entry again. At a start it is taken from `index.json` for a row whose size, time and inode still match: the index keeps the fingerprint, and the `chat`, with them. A row without them (an index written before R2a.1b) matches nothing, so its folder is read once. **A read computes one only to compare it, and keeps none. A list computes none:** `pages.index` opens no file and hashes nothing.
- **It is counted.** A check that takes a folder whose fingerprint differs counts an entry for its row, whatever the row's fields say (§7.2): at the same `rev` and the same `sgen` too.

**The read,** in its order:

1. It reads the folder's `ident.json`, `page.json` and `saved.json` again, each whole.
2. It fingerprints those bytes as the check does. **Equal to the entry's, or refused.** Equal bytes are the same identity, the same page and the same row, so nothing else is compared.
3. It parses them, and holds them to each other as the check does: an identity record of format 1 that names this folder; a page record of format 1 with that `id`, `inc` and `owner` (`R2A:cs/page/record.rs:394-398`); kept values, if there are any, of that `inc`. Bytes the check took can't fail this. It is the reader's own parse, and a failure is refused like any other.
4. It answers from those three records, and from nothing it held. The identity it returns, and the folder the tool holds the caller's against (§1.9), are the ones just read.

- **Anything else is refused whole.** No answer joins one page's identity to another's record, none carries another incarnation's kept values, and none shows content the feed hasn't counted (§7.2). The lane answers `unavailable`. The tool answers `cards_page: pr-150's files aren't the page they were when last checked; nothing was read. The store checks them within a few seconds; read it again then`. **A record that couldn't be read** (a mode, an I/O error: `R2A:cx/page/store.rs:622-627`) is refused the same way, in its own words. The lane's `unavailable` reads `page pr-150 couldn't be read (<error> on <dir>); the store tries again within a few seconds`, and the tool's `cards_page: couldn't read pr-150 (<error> on <dir>); nothing was read. The store tries again within a few seconds; read it again then`. *(At `398c1e2` the lane's said `couldn't store it`: `R2A:lane/methods.rs:137-142`, `:329-331`.)* Where the bytes are the owner's own commit, not yet read back (the table above), the refusal says that it is stored: the lane's `unavailable` reads `page pr-150's last change is stored, and waits for a check that passes before it is read`, and the tool's `cards_page: pr-150's last change is stored. It can't be read until the store's next check passes; try again in a moment`. Neither lets it be thought that nothing was stored (Shady, Revision 3.4). The owner knows which case it is: it made the commit.
- **It writes nothing.** No file is set aside, no identity is written again, and nothing is counted. **Three things change in memory, and nothing on disk:** a read this function refuses for a live page (bytes that aren't its fingerprint's, a record that couldn't be read, or step 3) forgets the size, time and inode its entry held, marks the entry (below), and the owner owes a check (above). The fingerprint and the revision the entry holds stay as they were. So the next check reads that folder whatever its stats say, and a change that stats can't show (the same size, in the same tick of the clock) is refused once and then counted, never refused for good. The next check does with those files what the table below says, and counts it then.
- **A refused read is owed an entry, once** (Shady, Revision 3.5, P2; built in R2a.1b). A desk asks for a page again only when the feed names it (§7.2, rule 12), and the feed counts differences. Files put back to the checked bytes before the next check differ in nothing. Neither does a record that couldn't be read and now can. Counting differences alone, the store would be right again and the desk still held, on a connection with nothing wrong with it, until some other change or a reconnect. *(At `398c1e2` the feed compares what the store projects, and nothing else: `R2A:cx/page/lane.rs:242-275`. Nothing records that a reader was refused.)*
  - **The mark is one bit an entry, in memory.** Every refusal this function gives for a live page sets it, whichever of its three callers asked and whichever step refused. Any number of refused reads are one mark. It isn't written to `index.json`, it is never served, and no document is kept for it.
  - **The check that reads that folder's three records whole, and settles what they are (the table below), clears it,** under the same lock, and counts an entry for the page whatever it found. Where the row, its state or its fingerprint differs, the difference's own entry is that entry, and the mark adds none. Where the folder is gone, it is the row's `gone:true`. Where nothing differs it is `{id, inc, rev}` all the same: an ordinary entry, with nothing in it that says why. The keeper's check and a write's are one check in this.
  - **A check that fails before it has settled that folder leaves the mark and counts nothing for the page,** whether it failed on that folder or before it. The check is still owed (above). So the keeper's next tick is the retry, and the only one a refusal causes: no read runs a check, a second refusal changes nothing, and no desk asks again by itself. A fault that lasts is one failed check a tick, and no entry.
  - **Without a mark, only a difference is counted.** Bytes written again as they were, with no read refused since the check last read them, are no entry, as before.
  - **Its bound.** For one page: at most one such entry a check, and none without a refusal since the one before. So a fault that comes and goes costs each connected desk one walk and one read a check, at most. A desk that wasn't refused hears the entry too, reads once more, and finds the page it holds (§6.4).
  - **It needs no second path.** The entry can also count the marks a check cleared, with the feed holding that count beside the rest of what it holds of a row (§7.2), served to nobody. The comparison that counts every other difference then counts this one, once, and as one entry with any other. A build may count it another way, and the tests don't ask which.
  - **While a record can't be read the check fails,** as it does for any record it can't read (`R2A:cx/page/store.rs:1064-1066`, `:1076-1078`), and every write waits for it (§1.10, A1). The stats the refused read forgot are what make the check read that folder, where it would have passed it by (`:1067-1071`). So an entry never comes before the store itself has read what the reader couldn't.
  - **A new owner holds no mark.** It is a new `boot`, and every desk reads everything again (§7.2, rule 7).
- **The lists read no file.** An index row is the entry, its `chat` too: the check keeps the page's `chat` with the rest of what it projects. *(At `398c1e2` each row with a chat read `page.json` again at every `pages.index`: `R2A:lane/methods.rs:198-202`.)*
- **Its cost** is three small reads in one folder, and one hash of them. No folder is listed and no other page's file is opened. A read that passes makes no check run. One that is refused makes the next tick's run (above, §8.3).

**What a folder `<id>/` is.** The identity record is what keeps an id taken and an incarnation named, whatever happened to the page record:

| `ident.json` | `page.json` | The page is | What happens |
|---|---|---|---|
| Valid | Valid, `format` 1, the same `id` and `inc`, at a `rev` not below the one this owner has taken (below) | **Live** | — |
| Valid | Valid JSON whose `format` is an integer above 1 | **Unsupported, not damaged** | Left exactly as it is. Listed as `made by a newer cards`. Every call on that id is refused: `cards_page: page pr-150 was written by a newer cards (format 2); this one can't change it`. Never moved, never replaced |
| Valid | Missing, not JSON, failing validation, or naming another `id`, `inc` or `owner` | **Damaged** | A bad file is renamed to `page.json.bad.<ms>` (at most 3 are kept). The id stays taken and the page keeps its `inc`, both from the identity record. Listed as `damaged`. A call on it is refused: `cards_page: pr-150's file is damaged (kept beside it); use another id, or ask the user to delete it`. The user's delete, by that `inc`, frees the id (§1.10) |
| Missing or unreadable | Valid | Live | The identity record is written again from the page record's spare copy: the same `id`, `inc` and `owner`. Its `created` receipt is marked lost, so a create's replay for it is no longer answered (§5.4) |
| Missing or unreadable | Missing or unreadable | Damaged, and its identity is lost | The check writes a new identity record with a new `inc`, marked `recovered`, so the page can be named and deleted. Nothing remembered for the lost incarnation applies to it |
| Valid JSON of a newer `format` | Any | Unsupported | `id` and `inc` are read from it: those two keys keep their meaning in every later format. Left alone. If it doesn't name this folder, or names no `inc`, the page has none (below) |
| Valid | Valid in every way, at a `rev` below the one this owner has taken | **Damaged, to this owner** | Not taken, and left exactly as it is: nothing is set aside (below) |

So "damaged" is a state of the records, not a line in the index: it survives the index's loss and a restart, with the same `inc`. One damaged page isn't that: an earlier revision the owner won't take (below) has whole records, and is damaged only to that owner.

**Which incarnation a folder is** is said only by its own records, and only by one that names the folder: an identity or page record whose `id` is the folder's name. In the table above, a valid `ident.json` is one that does. The row, the delete's guard and the move to the trash all ask it this one way (Shady, Revision 3.3, P2-2; built in R2a.1b).

- **An unsupported page that no such record names has no incarnation.** Its row says `inc: null` (§7.2). It is listed under its `id` as `made by a newer cards`. Nothing that takes an incarnation can be done with it: no tab, no local setting, no approval, and no delete from the desk, which the delete's guard refused already (`R2A:cx/page/store.rs:1341-1347`). None is made up for it, and nothing is written into a newer format's records to give it one. *(At `398c1e2` it was given `pg-` and 24 zeros, which two rows could share: `:1085`.)*
- **An identity record that names another `id` isn't this folder's.** It reads as unreadable here, and the check recovers as the table's fourth and fifth rows do. So a folder copied by hand is a damaged page with an `inc` of its own, which the user can delete, and the original is untouched. *(At `398c1e2` the copy kept the original's `inc` as a second row: `:1097-1110`, `:1178-1183`.)*
- **So an `inc` in the index is one row's,** unless records were written by hand to say otherwise, which §9.6 doesn't defend against.

**No lower revision in one owner's life** (Shady, Revision 3.4, P3-1; built in R2a.1b). For each incarnation the store holds, as a page or as a deletion record, the owner remembers the highest `rev` its entry has held since its start: from a commit of its own, or from a check. That mark is in memory only.

- **The start's check holds no mark.** It takes each record as it finds it, or as the index holds it where its stats still match. That is how the undo of a power loss is taken (above), and it is under a new `boot`.
- **After that, a page record of that incarnation at a `rev` below the mark isn't taken,** valid as it is. *(At `398c1e2` it was: the check takes any valid page its identity holds, `R2A:cx/page/store.rs:1092-1107`. The read before that check was refused, and the check then answered the lower `rev` under the same `boot`.)*
- **The page is `damaged` to every reader.** Its row says `damaged`, with its `inc` and its folder, and that is an entry (§7.2). `pages.get` answers `unavailable`. The tool refuses every call on it: `cards_page: pr-150's file was replaced by an earlier revision (r4, after r7). It isn't used while this cards runs, and nothing was changed in it. Tell the user: they can delete the page, or restart synaps to take it as r4`. A later check that finds the same file changes nothing and counts nothing.
- **Its file is left exactly as it is.** Nothing is set aside, renamed or written, unlike a record that doesn't validate. A start can't tell a file put back by hand from the undo of a power loss, so the next owner must find it whole. Set aside, a backup put back under a running daemon would be 64 pages for the user to delete.
- **Three things end it, and nothing else does:**
  1. A record at the mark or above is there again. The next check takes it, and counts it.
  2. The user deletes the page by its `inc`, as any damaged page (§1.10). The mark stays with the incarnation: restored under the same owner, it is refused as before.
  3. A new owner starts. It holds no mark, and takes the record under a new `boot`, the one place a desk takes a lower `rev` (§7.2). A desk's new connection to the same owner isn't that.
- **The same `rev` with other bytes is taken,** and counted by its fingerprint (above). A `rev` that stands still breaks no reader's order.
- **The desk can't tell this from any other damaged page in v1.** The row has no field for why, and §6.8's line offers `DELETE`. That delete goes to the trash and can be undone for 30 days. The reason is the tool's to say.

**Tested at every boundary** (R1b's gate): a crash before and after each rename and each sync, for a create, a change, a save, a delete and a restore; **the folder's sync failing after a rename that succeeded** (the answer is `ok` with its warning, the retry is `already applied`, and the next check syncs); the index missing, stale and corrupt; **a page damaged, then the index lost, then a restart** (still damaged, the same `inc`, deletable); both records unreadable; **a second process started on the same store**; a full disk; a newer format of each record.

### 1.5 The records, format 1

```jsonc
// ident.json: written once, when the page is made
{"format": 1, "id": "pr-150", "inc": "pg-5b1e0c9a77d24f08a3c61e2d", "created_ms": 1796350000000,
 "owner":   {"conv": "20261203-212004-9f3a", "cwd": "/home/haseeb/Projects/synaps-desk",
             "cwd_given": "/home/haseeb/Projects/synaps-desk"},
 "created": {"digest": "9c41e02b7d3a5f18", "conv": "20261203-212004-9f3a", "at_ms": 1796350000000}}
```

```jsonc
// page.json
{
  "format": 1,
  "catalog": "pages/1",
  "id": "pr-150",
  "inc": "pg-5b1e0c9a77d24f08a3c61e2d",
  "title": "PR #150",
  "sub": "Ledger B2a: Live now",
  "rev": 14,
  "updated_ms": 1796361400000,
  "owner":  {"conv": "20261203-212004-9f3a", "cwd": "/home/haseeb/Projects/synaps-desk",
             "cwd_given": "/home/haseeb/Projects/synaps-desk"},
  "writer": {"conv": "20261203-212004-9f3a", "at_ms": 1796361400000},
  "chat":   {"bind": "cb-91c2e07a4d3b5f16", "conv": "20261203-212004-9f3a",
             "cwd_given": "/home/haseeb/Projects/synaps-desk", "was": [], "at_ms": 1796350000000},
  "receipts": [{"digest": "3f9a1c2e4b5d6f70", "conv": "20261203-212004-9f3a", "base": 13, "rev": 14, "did": "change", "at_ms": 1796361400000}],
  "sources": {
    "checks": {"from": "file", "path": "data/checks.json", "every": 10, "fresh": 300, "by": "20261203-212004-9f3a"}
  },
  "blocks": [
    {"id": "checks", "kind": "list", "title": "CI checks", "span": 7, "rev": 3, "by": "20261203-212004-9f3a",
     "body": {"keys": {"id":"name","label":"name","state":"state","meta":"completedAt"},
              "states": {"SUCCESS":"ok","FAILURE":"bad","PENDING":"working"}},
     "bind": {"items": "checks"}},
    {"id": "chat", "kind": "chat", "title": "builder", "rev": 1, "by": "20261203-212004-9f3a", "body": {"session": "self"}}
  ]
}
```

- Keys are in schema order and map keys in byte order, as `cards_spec` normalizes everything (blocks §1.4). The same normal form is what a digest hashes.
- `by` is the extension's, not the agent's, and is left out of `def` and of every digest of content.
- A bound path has no stored value (§2.2): `items` is absent above because it is bound.
- A receipt's `base` is the revision it changed. The incarnation is the record's own.

### 1.6 Layout: a grid and a dock

- **The grid has 12 columns.** Each block has a `span` of 4 to 12 (12 when absent). Blocks flow in their array order, left to right, and wrap when a row is full. A row is as tall as its tallest block. The gutter is the UI gate's (Appendix A).
- **The dock** is the split. A page's one `chat` block doesn't flow in the grid: it docks on the right, 440 px wide (the user can drag it between 360 and 520 px, locally). The grid takes the rest and scrolls on its own.
- **Narrow panes.** A pane can be 320 px wide (`DESK:sd/split.rs:10`). The grid gives way by content width, the pane's width less the dock's:

  | Content width | Spans |
  |---|---|
  | ≥ 900 px | as given |
  | 560–899 px | a span under 6 becomes 6, and 6 or more becomes 12 |
  | < 560 px | every block is 12 |

  Under 1,100 px of pane width the dock folds to a bar at the foot, with the composer in it and the chat's NOW line.
- **Heights come from structure,** never from the agent's pixels: each kind has its rule (§2.3), and `chart`, `log`, `list` and `table` take a size word or a row count. No block's height depends on a value the desk hasn't read.
- **Beside a session.** A page is a tab, so it moves across panes as every tab kind does (#141).

### 1.7 Versions

| Name | What it versions | An unknown value |
|---|---|---|
| `format` (integer, in each record) | That record's layout | Unsupported, not damaged (§1.4). The desk lists the page and draws one notice: `made by a newer cards · update synaps-desk` |
| `catalog` (`pages/1`) | The grammar: kinds, ops, sources, selectors | A call of an unknown catalog is a plain tool row (design §2.2). A block of an unknown kind draws a one-line placeholder, and the rest of the page draws |
| Capability lists (`kinds`, `sources`, `acts`) | What a given build implements of `pages/1`, on each side (§7.4) | The extension refuses what it doesn't implement. The desk draws a placeholder for what it doesn't |
| The socket's `protocol` (integer, in `info`) | The pages lane (§7.2) | The socket isn't used, and the desk says so |

### 1.8 Bounds

| Bound | Limit | Past it |
|---|---|---|
| Pages in a store | **64, by every route.** Every page folder counts, a damaged or an unsupported one too | A create is refused, naming the three pages untouched longest. A restore is refused with `full`, and its page stays in the trash (§1.10) |
| A page's file | **128 KiB, at most 8,000 JSON nodes, nesting ≤ 12.** Together they keep its charged size at or under 512 KiB (§8.4) | The call is refused |
| Blocks on a page | 24, at most one a `chat` | Refused |
| Sources on a page | 8 | Refused |
| Bound paths | 8 a block, 32 a page | Refused |
| Kept form values | 4 KiB a page | The save is refused, and the form says so |
| A call | **0–16 ops**, 16 KiB compact. A call with no op may still set the title, the sub or the sources | Refused |
| A block's body | Its kind's cap (§2.3) | Refused |
| A source's value | 256 KiB on the wire, and 1 MiB charged as a tree (§8.4) | The read fails, and the last good value stays |
| Values the extension keeps | 8 MiB of serialized bytes in all, least recently watched first out | Read again on demand |
| Receipts | 8 a page, and its create receipt, which doesn't roll off | The oldest of the 8 goes (§5.4) |
| Deleted pages | 256 records in a store, 30 days each | §1.10: an agent's delete gives up the oldest agent-deleted page and says which, or is refused; the user's asks |
| The replay horizon | 15 minutes of the owner's running time (§5.4) | A create's replay is no longer recognised |
| Replay places | 256 in a store: the markers, each until its horizon ends, and the records being removed (§1.10) | A removal waits, and says so |
| `data/` | Not the extension's to bound: the agent's tools write it, as the user | It moves to the trash with its page and is removed with it |

- Nothing is evicted silently: a full store refuses, and says what to remove (blocks §1.8's rule).
- **Why a page is smaller than in design v2.** That revision admitted 256 KiB and 20,000 nodes and budgeted 512 KiB of memory for them, which doesn't follow (Shady R2-P2-6). The memory row is the contract, and the caps are what give (§8.4). The three example pages are under 5 KiB each. A cap can be raised after a measurement; it can't be lowered once pages exist.

### 1.9 Who may read and write

**The folder is canonical, or there is no page.** At a create, the extension takes `params.cwd` and resolves it to a real, absolute directory. The host says that value is "not canonicalised" and can be null (`CLI:docs/extensions/protocol.md:233`).

- A null, relative, missing or unresolvable folder is refused: `cards_page: this chat's folder can't be resolved (<why>); a page needs one`.
- `owner.cwd` is the resolved path. Every check the extension makes compares resolved paths, never the strings as given. It resolves each caller's folder itself, on its own machine.
- **The text is kept too.** `owner.cwd_given` is `params.cwd` as the host wrote it, and a chat that docks itself records its own (`chat.cwd_given`, §4.2). The desk needs them: see below.
- **A wide folder.** If the resolved folder is `/`, the user's resolved home, or a parent of it, the page is made, and only its `data/` folder is free to read (§3.3).

| Who | May |
|---|---|
| A main chat whose resolved folder is `owner.cwd` | Change the page's content, with the version it read (§5.2). Read it and list it |
| A main chat in another folder | Nothing. A change is refused (`cards_page: page pr-150 belongs to ~/Projects/synaps-desk; use another id`). Its `list` shows its own folder's pages, and its `read` of this one is refused the same way, kept values and receipts included |
| A worker | Nothing, as for cards (`SPEC:cx/tool.rs:142-164`): `cards_page: only the main chat makes pages` |
| A host that doesn't say which chat is calling (`SYNAPS_HOOK_SESSION_ID=0`, or one before 0.10.3) | Nothing: a page needs an owner |
| The user, through a desk | Read every page in the store. Delete, restore and remove for good. Keep form values. Give and revoke approvals. Nothing of what the agent wrote |

- **Content and approval are separate.** Any main chat in the folder may change what a page says. No change by anyone carries an approval with it: an approval is for a definition, a payload and a chat binding (§9.2), and a changed one is another one.
- **This is a footgun guard, not a boundary.** Every chat runs as the same user, and a chat with a shell can edit the file. The boundary is on the desk: it validates all it reads and asks before any act (§9).

**How the desk matches a folder, and what that can't do.** The desk has only what the daemon reports for a session. The daemon checks that a session's folder is absolute and exists, and keeps it as it was given: it resolves no link (`CLI:ae/daemon/conn.rs:460-480`; `ae/session/actor.rs:915`). And the desk must not resolve a path itself, because on a remote launch the path is another machine's.

- So the desk matches a session's folder **as text**, against `owner.cwd` and the `cwd_given` texts the page recorded. The chat that made or docked the page always matches: its text is one of those.
- **A session started through another spelling of the same folder** (a second link to it) is not matched: it isn't counted by `"cwd":"."` (§3.2), and it can't be shown as the page's chat (§4.2). The provenance list says how the match is made, and the dock says what to do: that chat docks itself, which records its spelling.
- The extension is never limited this way: it resolves, so who may write is exact.

### 1.10 Deleting and restoring

Every delete moves the page's folder to `.trash/<inc>/`. **A deletion record is for one incarnation,** and is both the word that it was deleted and the journal of the move:

```jsonc
// .gone/pg-5b1e0c9a77d24f08a3c61e2d.json
{"format": 1, "id": "pr-150", "inc": "pg-5b1e0c9a77d24f08a3c61e2d", "by": "agent", "hold": false, "state": "gone",
 "at_ms": 1796361900000, "until_ms": 1798953900000, "rev": 14, "title": "PR #150",
 "cwd": "/home/haseeb/Projects/synaps-desk",
 "created": {…}, "receipts": [ … the page's, and the delete's own … ]}
```

| Step | A delete | A restore |
|---|---|---|
| 1 | Write the record with `state:"deleting"`, synced. **This is the commit** | Rewrite the record with `state:"restoring"`, synced. **This is the commit** |
| 2 | Rename `<id>/` to `.trash/<inc>/` | Rename `.trash/<inc>/` to `<id>/` |
| 3 | Rewrite the record with `state:"gone"`, then the index | Write the page record at `rev + 1`, with `writer` the user and the delete's receipt among its receipts |
| 4 | — | Remove the record, then rewrite the index |

- **Recovery** (the check, §1.4) finishes whichever step is left, and each state says which: `deleting` with the folder still at `<id>/` moves it; `restoring` with the folder still in the trash moves it back; `restoring` with the folder back and the page still at the record's `rev` writes step 3; one revision on, it removes the record.
- **A record that can't be written** refuses the delete or the restore, and nothing has moved.
- **Several incarnations of one id.** Delete A, make the id again as B, delete B: there are two records and two trash folders, and each can be restored. No record is ever written over another, because a record is named by its incarnation.
- **The agent** deletes with `"delete": true` and the page's `base` (§5.2). Its record says `by:"agent"` and holds the call's receipt, so a retry answers `already applied` whatever has the id by then (§5.4). The id is free at once.
- **The user** deletes from the page's menu (§6.3). The record says `by:"user"` and `hold: true`, and while such a record exists a call on that id is refused: `cards_page: the user deleted page pr-150. Don't make it again unless they ask; a new page needs another id`. **The hold is that record,** not a file of its own, so there is nothing for it to disagree with. A damaged or unsupported page the user deletes is recorded with `hold: false`: its id is free.
- **A restore needs the id.** While a live page has it, the restore is refused: `pr-150 is in use by a newer page`. Nothing is overwritten. A hold doesn't stop the user's own restore of any incarnation of that id.
- **A restore needs room.** With 64 pages in the store (§1.8) it is refused before its commit: `pages.restore` answers `full` (§7.2). Nothing moves, and the page stays in the trash, as restorable as it was. The desk says `64 pages already · delete one to restore`. It is the last refusal checked, after those that are about this page (its id taken by a newer page, nothing of it left in the trash, its last revision), so `full` always means that deleting any one page lets this restore go. A restore already committed is finished, never refused, and one that went through answers its row when sent again, at the cap too. The count is taken after the check that every write runs first (§1.4), which finishes a restore left half way or refuses the write, so no create is counted beside an unfinished restore, and there is never a 65th.
- **A restore moves `rev`.** So no `ver` from before the delete names the restored page, and a late retry of that delete finds its receipt and answers `already applied · restored since` instead of deleting again.
- **A restored page is the same incarnation.** A page made again under an old id is a new one, and inherits nothing: no approval, no kept value, no local setting.

**Bounds.** At most 256 deletion records in a store, each for 30 days.

- **An agent's delete at the cap** removes for good the oldest agent-deleted page that is past the replay horizon (§5.4), and its result says which: `Removed for good to make room: tmp-3 (deleted 3 Nov)`. If there is none, it is refused: `cards_page: 256 deleted pages are kept already; the user can remove some (Ctrl P, page: deleted)`. An agent's churn never costs the user a page the user deleted. If that removal is committed and not finished, the delete is refused too (below).
- **The user's delete at the cap** asks in place, naming the oldest deleted page that will go for good.
- **The user can remove a deleted page for good** from its row in Ctrl P (`pages.purge`, after an ask in place).
- Records past their 30 days are removed for good 15 minutes after the owner's start, and daily. At its start every horizon has just begun again (§5.4), and a removal then would leave a marker for each.
- **Listing them is paged** (§7.2): 64 live pages don't bound a month of deleting.

**Removing for good** is one operation, whoever starts it: the user's purge, a delete at the cap by the user or an agent, or the 30 days running out. It has one rule (Shady R3-P2-1): **the page's files go now, and what answers a retry stays until no retry can come.**

| Step | Removing incarnation `<inc>` for good |
|---|---|
| 0 | Count the places taken: the markers, and the records already `purging`. **At 256 the removal doesn't start** (below). Otherwise it holds one from step 1 on |
| 1 | Rewrite its deletion record with `state:"purging"`, synced. **This is the commit** |
| 2 | Remove `.trash/<inc>/`: the page, its kept values and its `data/` |
| 3 | If the record's create receipt is past the replay horizon (§5.4), remove the record. **If it is inside, rewrite the record as a marker:** `state:"purged"`, keeping `id`, `inc`, `cwd`, `by`, `at_ms`, `created` and `receipts`, and nothing of the page's content (no title) |
| 4 | Rewrite the index |

- **A marker answers what the record answered.** A create that replays its receipt makes nothing: `already applied · that page was deleted 01:02 and removed for good`. A change or a delete retried against that incarnation is answered from its receipts in the same words. So a page the user removed doesn't come back with the retry of a lost reply. **A record in `purging` answers no retry.** It keeps the receipts, and no call reaches them: the check that admits a write has finished the removal, or the call is refused (below). So `removed for good` is said from a marker only, and never while the files may still be there. *(At `398c1e2` both helpers said it of `purging` too: `R2A:cx/page.rs:624-627`, `:810-816`. They keep a word for that state all the same, should a path ever meet it: `deleted 01:02; its removal for good isn't finished`.)*
- **A marker is nothing else.** It can't be restored. It isn't a row in Ctrl P, and isn't one of the 256 deletion records. It doesn't keep the id: a call that isn't one of those replays finds the id free, and a user's hold ends with the removal, as it did before.
- **A marker goes when its horizon ends,** at the next check (§1.4).
- **A marker is its record with the page's content taken out.** So it is never larger than the record it replaces, and it can't fail to encode where that record did: step 2 removes nothing that step 3 could then fail to stand for. Beside its `cwd` it is at most 2 KiB: the fixed fields, the create receipt, and nine receipts (the page's eight and the delete's own). Its `cwd` is the folder's path as the record stored it, which no cap of this spec bounds. R1b measures both at their longest (§10).
- **At most 256 places, and a place is held before anything is removed** (Shady, Round 3.1). A place is a marker, or a record in `purging`. Step 0 counts them for *every* removal, one whose create receipt is past the horizon among them: a restart starts every horizon again (§5.4), so a removal that needed no marker when it began can need one when recovery finishes it. With its place held from the commit, recovery always has room for that marker, and the count never passes 256. A place that lasts needs a page made, deleted and removed inside one horizon, so this bounds churn and isn't a working limit.
- **At the cap, a removal waits, and says so.** The row in Ctrl P reads `can be removed for good at about 01:19`. That time is worked out when it is shown, from the span left on the horizon's clock (§5.4). It is an estimate for the reader, and nothing is decided by it. A delete at the cap of deleted pages waits the same way, and an agent's is refused: `cards_page: 256 deleted pages are kept already, and none can be removed for good for about 12 minutes. Nothing was deleted`. No marker, and no record in `purging`, is dropped to make room.
- **An agent's delete at the cap leaves no marker,** unless a restart comes between: it only takes a page that is past the horizon.
- **Recovery:** a record found `purging` goes on from step 2, in the place it holds. At a start its create receipt is inside the horizon the new owner gave it, so it becomes a marker, and goes when that ends.
- **`removed` is said only when it is true** (Shady, Revision 3.3, P2-1; built in R2a.1a). A removal has three ends. *(At `398c1e2` the second answered as the third, because a failure after the commit was dropped: `R2A:cx/page/store.rs:1248-1257`, `:1462-1466`; `R2A:lane/methods.rs:485-491`. Its test asserts it: `R2A:lane/tests/admission.rs:235-252`.)* The answer is read from the record once the attempt is over, whichever step failed, the request's own or the check's before it:

| The record, after | What is true | `pages.purge` answers |
|---|---|---|
| `gone`, as it was | Step 1 didn't commit, or every place is held. It can still be restored | `unavailable`, `nothing changed`, where its own step 1 failed; A3's words where the check before it did (below); or `overloaded` with `in_ms` (above) |
| `purging` | **Committed, and not finished.** It can't be restored, and it is no deleted row. `.trash/<inc>/`, or the marker, isn't done. The record keeps its receipts, so its fence, and its place | `unavailable` with `committed: true`: `<inc>'s removal for good is committed and not finished (<error> on <dir>). Sent again once that is gone, it finishes` |
| A marker, or no record | Steps 2 and 3 are done: the folder is known gone | `{removed: true}` |

- **Both steps are counted** (§7.2): the commit, where the record stops being a deleted row, and the finish, where it stops being one of `gone_n`. Each is counted under the lock that made it. Made in one request, the two may be one entry, and never none. So a desk that holds the row hears at the commit, while the files are still there and however long they stay.
- **What finishes it:** the same request sent again; the check before any later write, from the tool or the lane; the keeper, at its next tick while the check is owed (§1.4); the owner's next start. While step 2 keeps failing, that check fails, so every write is refused, and a start that meets it leaves pages closed, says why, and tries again every 5 s (`R2A:cx/page.rs:480-485`). The store writes nothing past a journal it can't finish.

**When the check before a write fails** (Shady, Revision 3.4, P2-2; built in R2a.1a). Every write is admitted first: the parent's pid, then the check (§1.4), which finishes each journal or fails. While a removal's fault lasts, that is every write's admission, the removal's own repeat among them. *(At `398c1e2` such a request never reached its method. It was answered `nothing changed`, with no `committed`, whatever its record said: `R2A:lane/methods.rs:115-143`; `R2A:cx/page.rs:505-510`, `:532-538`, `:589-605`; `R2A:cx/page/store.rs:776-794`, `:896-920`.)* One rule, for both lanes, in five parts:

- **A1. A failed admission is its own outcome,** and not a failure before a commit. Nothing of the request runs: no write, no look at a receipt, and no answer that says done, `not_found` or `full`. **No request skips admission to reach an answer.**
- **A2. The lane's three acts are classified under the same lock, from the record of the incarnation each names, as the failed check left it.** `committed: true` goes with the answer exactly when that record is in the state this request's own act commits: `purging` for a purge, `restoring` for a restore, `deleting` for a delete. The words are then that act's `committed and not finished`, with the check's error.
- **A3. Otherwise it is `unavailable`, with no `committed`:** `the store couldn't be checked before this write (<error> on <dir>); this request did nothing`. **Every call of the tool is answered this way,** in §1.4's words, which name no page: the folder comes first (§5.4), and a failed check has held no caller to one. **Neither says `nothing changed`:** an earlier sending of the same request may have committed, and this one can't know.
- **A4. A retry waits like any write.** A call sent again whose receipt a deletion record holds is refused by A3 while the fault lasts, and answered from the receipt once a check passes. Nothing is applied twice by a refusal, so the fence holds without the answer.
- **A5. Reads go on.** They run no check (§1.4), and the lists say what the last one saw.

**Every path, with a removal that can't finish.** X is a deleted incarnation. F is the fault that fails its step 2 or 3. R2a.1a tests each row by its number (§10).

| # | The request | X's record before | The check that admits it | X's record after | The answer | The feed |
|---|---|---|---|---|---|---|
| 1 | `pages.purge X` | `gone` | Passes | A marker, or none | `{removed: true}` | X, `gone:true`: the commit and the finish, as one entry or two |
| 2 | `pages.purge X`; its step 1 fails, or every place is held | `gone` | Passes | `gone` | `unavailable`, `nothing changed`; or `overloaded` with `in_ms` | Nothing |
| 3 | `pages.purge X`; F at step 2 or 3 | `gone` | Passes | `purging` | `unavailable`, `committed: true`, with F's error | X, `gone:true`: the commit |
| 4 | `pages.purge X` again, F still there | `purging` | **Fails,** on F | `purging` | Row 3's, by A2 | Nothing |
| 5 | `pages.purge X` again, F gone | `purging` | Passes, and finishes it | A marker, or none | `{removed: true}` | X, `gone:true`: the finish |
| 6 | `pages.purge X`; another record's journal can't finish | `gone` | Fails | `gone` | `unavailable`, no `committed` (A3) | Nothing |
| 7 | `pages.restore X`, F still there | `purging` | Fails | `purging` | `unavailable`, no `committed` (A3). Not `not_found`, which is row 8's | Nothing |
| 8 | `pages.restore X`, F gone | `purging` | Passes, and finishes it | A marker, or none | `not_found` | X, `gone:true`: the finish |
| 9 | `pages.restore Y`: Y is `restoring`, and its own step still fails | — | Fails, on Y's step | Y's: `restoring` | `unavailable`, `committed: true` (A2). `pages.trash` of a page left `deleting` is the same | Nothing |
| 10 | Any other write from the lane, F still there: a delete, a restore or a purge of another page | `purging` | Fails | `purging` | A3. That page is as it was | Nothing |
| 11 | The tool, F still there: a create, a change or a delete of any page | `purging` | Fails | `purging` | Refused, in §1.4's words. No page is changed and no receipt is written | Nothing |
| 12 | The tool, F still there: a call sent again whose receipt X's record holds | `purging` | Fails | `purging` | Row 11's. **Never `already applied`, and never `removed for good`** | Nothing |
| 13 | Row 12's call, F gone | `purging` | Passes, and finishes it | A marker, where its horizon keeps one | `already applied · that page was deleted 01:02 and removed for good`, from the marker. Where none is kept, §5.4's refusal for an incarnation the store doesn't have | X, `gone:true`: the finish |
| 14 | A delete at 256 records, an agent's or the user's, whose room-making removal of X meets F | `gone` | Passes | `purging` | Refused before its own commit (below). Sent again with F still there, it is row 10 or 11 | X, `gone:true`: the commit |
| 15 | A read, by either lane, F still there: the lists, `pages.get`, `pages.wait`, the tool's `read` and `list` | `purging` | None runs | `purging` | As ever. X is no deleted row, and is one of `gone_n` | — |
| 16 | The keeper, F still there; then F gone | `purging` | Fails at each tick; then passes | A marker, or none | — | Nothing; then X, `gone:true`: the finish |
| 17 | A start, F still there; then F gone | `purging` | Fails: pages stay closed and nothing is served, tried again every 5 s. Then passes | A marker: its horizon has begun again (§5.4) | Until then every call is refused: pages are closed, and why | A new `boot` |

Wherever X's record is `purging` after, it keeps its receipts and its place, and `.trash/<inc>/` is as F left it. A finish is counted under the lock of whichever request's check made it.

**A removal that isn't finished has made no room** (row 14). A delete at the 256 whose room-making removal ends `purging` is refused before its own commit: `cards_page: 256 deleted pages are kept already. Removing tmp-3 (deleted 3 Nov) for good to make room isn't finished (<error> on <dir>); pr-150 wasn't deleted. Send the delete again`. `pages.trash` answers `unavailable` without `committed`, since the delete it named isn't. The `purging` record still counts, so there is never a 257th. *(At `398c1e2` the delete went on: `R2A:cx/page/store.rs:1354-1357`, `:1424-1425`, `:695-697`.)*

---

## 2. Block kinds

### 2.1 What every block has

| Field | Rule |
|---|---|
| `id` | `^[a-z][a-z0-9_-]{0,23}$`, unique on its page (blocks §1.2's grammar) |
| `kind` | One of the eleven below |
| `title` | ≤ 80 characters. The block's header draws it |
| `span` | 4–12, default 12. Not on a `chat` |
| `body` | Its kind's. Checked against the kind by `cards_spec::page`, in the extension and again in the desk |
| `bind` | Optional: body paths to selectors (§3.4) |
| `rev`, `by` | Kept by the extension: `rev` moves when the block's title, span, body or bindings change, and `by` is the conversation that made that change |

Items in lists have ids, and paths name them, never an index: `tiles.cost.value`, `items.lint.state`, `series.done.points` (blocks §1.4, unchanged). Every string goes through `cards_spec::sanitize` (design §5.2).

### 2.2 Provenance: what each value says about itself

The contract fixes structure and states. The paint is the UI gate's (Appendix A).

**A value slot** is one bindable path: a tile's value, a list's items as a whole, a chart's series, a chart's mark, a status's text. Every slot has exactly one origin, and the desk knows it:

| Origin | Means | Its mark |
|---|---|---|
| **typed** | The agent wrote it into the page | `typed` |
| **read** | Fitted from a named source, on that source's current definition | The source's name and kind: `steps · file`, `sum · telemetry`, `me · daemon` |
| **kept** | The user saved it through a form on this page (§2.5) | `yours` |
| **nothing yet** | Bound, and not read on this definition | `—` |

**Rules:**

- **A bound path takes no typed value.** A `put` that both types and binds a path is refused: `ops[0]: tiles.done.value is bound to steps; drop the typed value (a bound value shows — until it is read)`. A `patch` that binds a path drops what was typed there, and one that sets a bound path is refused until it is unbound. A field its kind requires may be absent while it is bound. So there is no fallback to mistake for a reading. Before the first read, and whenever nothing can be read, the slot draws `—`. Never a 0, and never a guess (`DASH:docs/telemetry-api.md:15`; `DESK:sd/stats.rs:127-138` keeps unknown apart from measured the same way).
- **What a thing is called is always typed.** Labels, titles, units and notes can't be bound. What it measures can.
- **The header says what the block is made of.** One line: the title, and at its end the block's origin.
  - All typed: `typed · r3`.
  - All read from one source: that source, its kind and cadence (`checks · file · 10 s`).
  - All read, from several sources: their count (`3 sources`).
  - More than one origin: **`mixed`**, with the counts (`mixed · 3 read · 1 typed · 1 yours`).
- **The header's origin is a control.** It opens the block's **provenance list**, drawn by the desk: one row a slot, with its path, its origin, the source and selector, its health, and when it was last read. This is where every slot of every block can be looked up.
- **Numbers carry their mark themselves.** A `stats` tile always draws its origin under its value. A chart's legend draws it by each series and each mark (`Done · steps`, `Plan · typed`, `limit · yours`). The header alone is never the only place a mixed block tells them apart.
- **A value that isn't whole says so, or isn't drawn.** An aggregate that left elements out draws `3 of 5` beside its origin. An answer that needs input the decoder cut is `—`, with `input exceeds limit` (§3.4). A healthy source's mark never stands over a partial figure without one of the two.

**Three labels, never merged:**

| Label | Says | Never says |
|---|---|---|
| **Origin** | Where the value came from | That it is right |
| **Health** | Whether the last read worked, and when (§3.6) | Anything about the content |
| **Accuracy** | Nothing. The desk doesn't claim it | — |

- The desk's words for a read value name a place: `file`, `telemetry`, `daemon`. They never say verified, trusted or live data.
- A file is whatever its writer wrote. The provenance list says so for a file in the page's folder: `anything running as you can write this file, the agent included`.
- Telemetry's money is "USD at API list price (an estimate)" (`DASH:docs/telemetry-api.md:9-10`). A slot with a `usd` format bound to a telemetry source is marked `API-equivalent`, by the desk.

**Also fixed by this contract:**

- **Healthy is quiet.** A live source is a small neutral mark. Only trouble takes a colour, and only trouble carries an age, to the minute (§3.6).
- **Old data stays, within its lineage.** When a read fails, the block keeps the last good value of that same source definition, stepped down from ink. It never shows a value read under another definition (§3.6).
- Square corners, no gradients, opacity for data only (`DESK:sd/chart.rs:22-29`), theme roles only.

### 2.3 The kinds of `pages/1`

"Stored" is the cap on what the agent may type into the page. "Drawn" is the cap on a bound value, which lives in memory and never in the file.

| Kind | Body (sketch) | Limits | Draws as | Bindable paths |
|---|---|---|---|---|
| **markdown** | `{"text":"## What is left\n- P2-2 needs an epoch check"}` | Stored ≤ 16 KiB and 400 lines; drawn ≤ 64 KiB | The transcript's markdown view (`DESK:sd/turns.rs:1622-1645`). Links are text. Folded at 24 lines; `more` opens it, locally. A bound one takes `rows` (4–24 lines, default 8) and scrolls inside, so its value never changes its height | `text` |
| **stats** | `{"tiles":[{"id":"cost","label":"Spend today","value":"41.20","was":"38.02","unit":"$","fmt":"usd","state":"ok","series":[2,2,1.5,1]}]}` | 1–6 tiles; label ≤ 60; value and was ≤ 24; unit ≤ 16; series ≤ 32; state `ok·warn·bad·neutral`; ≤ 2 KiB. `value` is left out when it is bound | A row of equal tiles: the label, the value in mono, `was` beside it, a sparkline of ≤ 32 quads, and the value's origin under it. Two rows under 560 px | `tiles.<id>.value`, `.was`, `.state`, `.series` |
| **status** | The block kind, unchanged: `{"text":"Bisecting","detail":"3 of 7 left","progress":{"n":3,"of":7},"state":"working"}` | blocks §1.5: ≤ 512 B | Two lines and a meter | `text`, `detail`, `progress.n`, `progress.of`, `state` |
| **plan** | The block kind, without `stop` (the user's flag; a page has no user edits) | blocks §1.5: 1–20 steps, ≤ 4 KiB | Steps of 28 px, as in the transcript. Read-only | None: the agent ticks it |
| **list** | `{"items":[{"id":"lint","label":"lint","note":"clippy -D warnings","meta":"41 s","state":"ok"}],"keys":{"id":"name","label":"name","state":"state"},"states":{"SUCCESS":"ok"},"rows":8}` | 0–100 items stored, ≤ 200 drawn; label and note ≤ 120; meta ≤ 40; state `ok·warn·bad·working·waiting·neutral`; `rows` 3–20; ≤ 16 KiB. `keys` says which key of a bound row feeds each field, and `states` maps a source's words to states (≤ 12) | Rows of 28 px: the state's glyph, the label, the note dimmed, the meta at the right in mono. It shows `rows`, then scrolls inside. Virtual | `items` |
| **table** | `{"columns":[{"id":"title","label":"Session"},{"id":"spend","label":"Spend","fmt":"usd","align":"r"}],"rows":[{"id":"a","title":"Ledger B2a","spend":184.2}],"rows_shown":8}` | 1–8 columns (`key` defaults to `id`); 0–200 rows stored, ≤ 500 drawn; `rows_shown` 3–20; `state_key` and `states` as a list's; ≤ 32 KiB | A header and rows of 28 px, virtual. Numbers right-aligned in mono. A header click sorts, locally. Under 560 px the columns after the third drop, in order | `rows` |
| **chart** | `{"plot":"line","x":["21:20","21:30"],"series":[{"id":"done","label":"Done","points":[0,1]}],"marks":[{"id":"all","y":48,"label":"48"}],"unit":"steps","h":"m"}` | `plot` `bars·stack·line`; x ≤ 240 labels of ≤ 16; 1–4 series of ≤ 240 points, each a number or null; ≤ 2 marks, each an id, a `y` and a label of ≤ 16; `h` `s·m·l` is 132, 212 or 292 px; ≤ 24 KiB | Quads only, as Usage's charts (`DESK:sd/chart.rs:1-7`). Bars side by side or stacked. A line is a 2 px step trace, at most 2 quads a point. A mark is a 1 px rule. A null is a gap. A mark with no value isn't drawn. Hover is a column wash, with that column's values in the header | `x`, `series.<id>.points`, `marks.<id>.y` |
| **log** | `{"lines":["00:59:22 step 32 band-when FAIL"],"rows":12}` | 0–100 lines stored, ≤ 500 drawn; a line ≤ 240; `rows` 6–24; ≤ 24 KiB. An append rolls off the oldest | Mono lines of 20 px, virtual. It follows the tail until the user scrolls up, then shows `new lines ↓` | `lines` |
| **chat** | `{"session":"self"}`, and nothing else in `pages/1` (§4.2) | One a page; ≤ 64 B | The dock (§4) | None |
| **actions** | `{"buttons":[{"id":"round","label":"Ask for round 5","note":"Round 4 is still in review","style":"plain","do":{"tell":"Ask shady for another round on the current head."}}]}` | 1–6 buttons; label ≤ 40; note ≤ 160; style `plain·primary·danger`; ≤ 4 KiB | A row of buttons that wraps. Each asks in place (§6.5) | None |
| **form** | `{"fields":[{"id":"n","label":"Workers","type":"choice","options":["2","3","5"],"value":"3"}],"submit":{"label":"Throttle","tell":"Throttle to {n} workers."}}` | 1–5 fields: a card's `text`, `long` and `check` (design §1.4), `choice` with 2–6 options, and `number` with an optional `min` and `max`. A field's `value` is the agent's suggestion, drawn as one. `submit` is `{"label","tell"}` or `{"save":true}` (§2.5); ≤ 4 KiB | The card's form controls (`DESK:sd/forms.rs`), then the submit button | None |

- **Lists the agent patches by item:** `tiles`, `steps`, `items`, `rows`, `series`, `buttons` and `fields`. `append` adds, `remove` deletes, `order` reorders, `set` changes one field (blocks §1.4's four phases).
- **Lists that roll:** a `log`'s `lines`, a series' `points` and a tile's `series` keep their newest entries when an append passes the cap. A rolling append can't apply twice (§5.4).
- **A kind this desk doesn't draw** shows one line: `this desk can't draw "gauge" yet`. The rest of the page draws.

### 2.4 What a button does

| `do` | What it does | Needs | Asks first (§6.5) |
|---|---|---|---|
| `{"tell":"…"}`, ≤ 500 characters | Sends a message to the page's chat as the composer would: a `Steer` while it is busy, a `Submit` when it is idle, on the dock's own attachment (`DESK:sd/deliver.rs:1-8`). §7.3 has the message | A `chat` block, proven on a held attachment (§4.2), with input authority | Yes, naming the recipient and showing the message. The user can tick "don't ask for this message again" (§9.2) |
| `{"halt":true}` | Cancels the chat's turn (`SessionCommand::Cancel`) | The same, and a turn running | Always. Never remembered |
| `{"refresh":true}` or `{"refresh":["checks"]}` | Asks for the page's sources to be read now. It can't start a read that a scheduled tick couldn't (§3.7) | — | No: nothing leaves the page |

- **`tell` and `halt` are the only acts on a session, and the session is always the page's chat.**
- **There is no `command` and no `open`.** A button doesn't run a slash command, the engine's or a plugin's (C4), and it doesn't open a link (C12, §2.8). A `do` with any other key is refused: `ops[0].body.buttons.0.do: a button can tell, halt or refresh (pages/1 runs no command and opens no link)`.
- **A URL is text.** A page that wants the user to go somewhere writes the address in a `markdown` block, where it is drawn and not clickable, as in a transcript (design §5.4).
- **What no button does:** run anything, open anything outside the app, write a file or a setting, send to any session but the page's chat, attach a file, change a session's model or what it is allowed, or answer a permission prompt.
- **A `tell` needs a chat on the page.** Without one the call is refused: `add a chat block: a button tells the page's chat`.

### 2.5 Forms

A form's `submit` does one of two things.

**`tell`: say it to the chat.**
- The `tell` is a template. `{n}` is replaced by what the user put in field `n`. The ask shows the finished message and its recipient.
- The values also travel as JSON on the message's second line (§7.3), so the agent never parses prose.
- It needs a chat on the page, as a button's `tell` does.

**`save`: keep it with the page.**
- The values are stored by the extension in the page's `saved.json`, and every desk sees them. No message is sent and no token is spent.
- Blocks read them through the reserved source `saved`: `"bind":{"marks.limit.y":"saved.limit.usd"}` puts field `usd` of form `limit` on a chart's mark. Until the user keeps a value, the slot is nothing yet: no mark is drawn.
- The form shows what is kept, apart from the agent's suggestion. Its button is the desk's `SAVE`, not the agent's label, and is off until a value differs. There is no further ask: the form already shows every value that will be kept, and nothing else happens.
- It works with no chat and after the page's chat ended. That is what lets a dashboard carry a setting of the user's (a budget, a threshold) for weeks.
- The agent sees kept values in `read` (§5.3). It is never told when one changes. A save doesn't move the page's `rev`.

**What a save is checked against** (`pages.save`, §7.2). The desk sends what the user was looking at, and the extension keeps the values only if all of it still holds:

| Sent | Must equal | Else |
|---|---|---|
| `inc` | The page's incarnation | `stale` |
| `block_rev` and `schema` | The form block's `rev`, and the digest of its fields: each id, type, label, options, `min` and `max` | `stale`. The form says `this form changed · look again`, draws the new one, and keeps what the user typed as a draft. Nothing is saved |
| `seen` | The save count `n` this desk last drew for that form | `stale`, with the value kept elsewhere: `changed on another desk to 2,400 · SAVE again to replace it` |

- **`saved.json`** is `{format, inc, sgen, forms:{<form>:{schema, n, values, at_ms}}}`. `sgen` counts every save on the page. The index carries it, so a save is a difference the check can see and count (§1.4, §7.2).
- **A form removed or changed.** Its entry stays in the file, and is read only while its `schema` equals the current form's. A form made again with the same fields gets its values back. One made with other fields, labels included, doesn't, and the stale entry goes at the next save.

**Either way,** a field whose label looks like a secret (`pass`, `token`, `secret`, `api key`) gets a footnote. For a `tell` it is the card's: "Sent to the agent and saved in the chat" (design §5.6). For a `save`: "Kept in a file with this page". Pages have no secret fields.

### 2.6 What the user can do to a block

Presentation only, kept on this desk (§6.6): fold a block to its header, sort a table, open a `more`, scroll a list or a log, drag the dock's edge, open a provenance list. The user can't edit what the agent wrote in `pages/1`: to change the page, they say so in the chat. A form's kept values are the user's own (§2.5).

### 2.7 Left out of `pages/1`

| Left out | Why | When |
|---|---|---|
| Commands, from a button or a source | §2.4, §3.9 | Each its own design and security decision (§10) |
| A button that opens a link | It is a new outbound power: a browser started on the user's machine, with the user's logins, from a string an agent wrote (§2.8) | Its own design, when a real page needs it (Haseeb's decision) |
| A chat that isn't `self`, and a worker's chat | §4.2, §4.6 | Later |
| `diff` and `file` blocks | An edit preview reads the attached session's files ledger (blocks §1.5), and a page isn't a session | `pages/2`, with the chat's ledger |
| A `cards_ui` card on a page | A card is folded from one session's history and answered on its attachment (design §2.3, §3.4). The dock shows it as one line that jumps to it (§4.1) | `pages/2` |
| Images and other media | Memory, and design §5.4 | Not planned |
| User edits to content | They need blocks' hand-back machinery (blocks §3) and a second writer | After blocks' D8 has been used for a while |
| Nested layout | Spans and a dock cover the three example pages | If a real page needs it |

### 2.8 Later: a link button

Not in `pages/1`. "The escape hatch" is a reason to design it, not a reason to skip the design. When it is designed, it starts from these (Shady R2-P2-7), and from the fact that GPUI can do it (`open_url`, `GPUI:src/app.rs:1944-1946`) and nothing in the desk decides when:

- **One parsed URL.** An absolute `http` or `https` URL with a host, parsed once. The scheme is checked on the parsed value, never by a prefix. The ask, the consent's key and the launch all use the same canonical text. Credentials in the URL, control characters and ambiguous white space are refused. Nothing else is admitted: no `file:`, `javascript:`, `data:` or custom scheme.
- **The real host, shown.** The ask shows the host and port on their own line, in ASCII (the IDNA form where the name isn't), so `https://github.com@other.example/` can't pass for GitHub.
- **Where it opens.** On the machine the desk runs on, not the daemon's: a `localhost` link doesn't reach the other machine. The ask says `an agent wrote this link`, and promises nothing about the destination, its redirects, its downloads or what the browser's logins let it do.
- **It asks every time.** No remembered consent in its first version: an agent could keep the URL and change the label and note around it.
- **Its own checks.** Opening a link needs no chat and uses none of a message's consent. Its record is its own row in §6.5's table.
- **Nothing is fetched** before the click: no preview, no favicon, no prefetch. And §9.3 and §9.7 change to say that a page can then cause a browser request.
- **Hostile fixtures** for every item above, and a visible failure when the launch fails.

---

## 3. Data bindings

### 3.1 Who reads what

A source is read by whoever already holds it. Nothing here ever sends a message or spends a token.

| Source | Read by | Why there |
|---|---|---|
| `daemon` | The desk, from what it already holds | The session list arrives every 3 s (`DESK:sd/tabs.rs:31-34`), and an attached session's numbers arrive with its stream (`sd/stats.rs:140-176`). No request is made for a page |
| `telemetry` | The desk, over the dash channel it already has | `Channel::open` and `call` (`DESK:sd/views.rs:779-786`). Usage reads the same way |
| `file` | The extension | The file is on the daemon's machine (C2) |
| `saved` | The extension, with the page | §2.5 |

The desk evaluates every selector, off the UI thread, with `cards_spec::page::select`. The extension checks the same grammar when a call arrives. A file's value travels on the pages lane (§7.2).

### 3.2 Sources

A page's `sources` is a map of up to 8 names (`^[a-z][a-z0-9_]{0,15}$`) to one of:

| `from` | Fields | The value |
|---|---|---|
| `daemon` | `what`: `sessions` (with `"cwd":"."`: the page's folder's only), `session` or `workers`. The last two take `"session":"self"`, the page's chat (§4.2), and nothing else | `daemon/1`, below |
| `telemetry` | `method`: `telemetry.summary`, `.spend`, `.agents`, `.cache`, `.latency`, `.sessions`, `.heatmap`, `.health` or `.session`. `params` as the method takes them (`DASH:README.md:187-200`). `every` | The method's result (`DASH:docs/telemetry-api.md`). Never `config.*` |
| `file` | `path`; `read`: `json` (the default), `jsonl`, `text` or `tail`; `lines` for `jsonl` and `tail` (≤ 500, default 200); `every`; `fresh` (seconds, optional: how often the file should be written) | The parsed JSON; the last lines each parsed as JSON, as an array; the text; or the last lines as an array of strings (§3.3) |

- **`saved` is a reserved name:** the page's kept form values (§2.5), as `saved.<form>.<field>`. It is always there, costs none of the 8, and is read with the page.
- **`from: "cmd"` isn't in `pages/1`.** It is refused with what to do instead: `sources.checks.from: pages/1 has no "cmd" (a page reads files, telemetry and the daemon). Write the command's output to data/checks.json from your own turn or a script, and bind the file`.
- **`jsonl` is the format to append to.** A script or the agent's own tools add one line a reading (`{"t":"21:30","done":1}`), and a chart binds to the column: `steps|pick:done`.
- **`jsonl` and `tail` are the last lines, by definition.** Their value is the last `lines` lines of the last 256 KiB of the file, and their mark says so: `steps · file · last 240 lines`. A `count` of one counts that window, and is labelled as that. A first line cut by the window's start is dropped, and isn't a bad line.
- **A time is drawn as a clock time** (`fmt:"time"`), never as a countdown, so a cache's expiry or a park time costs no frames (F1).

**`daemon/1`: what the desk projects.** A page never sees the desk's structs. An adapter (`pages::daemon::project`) turns what the desk holds into this JSON.

**Presence is kept where the frame is decoded.** Today the desk's client reads a field the daemon left out as a zero: `cost_usd` becomes `0.0` (`DESK:sc/protocol.rs:935-936`), `subagents_running` becomes `0`, and a missing, null or unreadable `workers` becomes an empty one (`:961-974`). After that, nothing can tell a zero that was sent from one that wasn't. So R4 changes the client's decode, which is desk work and no daemon change:

- `SessionMeta` gains `seen`: a set of bits its deserializer fills, one for each optional wire key (`cost_usd`, `messages`, `journal_id`, `title`, `name`, `state_since`, `park_due`, `evict_due`, `subagents_running`, `workers`). A bit is set only when the key was in the frame and decoded as its type. A missing key, a `null` and a shape the client doesn't read leave it clear.
- No existing field changes its type or its default, so nothing else in the desk changes meaning.
- The adapter reads the bits. A field whose bit is clear is `null`, never 0.
- **A daemon's features say `off`, the bits say `null`.** `workers` is off for the whole source on a daemon without the `session_workers` feature. On one with it, a row that came without the key is that row's `null`.
- **The fixtures are raw frames,** decoded by the client and then projected: a 0.13 daemon, an older one without `journal_id` or `workers`, a row with `cost_usd` left out and one with `cost_usd: 0`, a parked session and an ended one. None starts from a struct built by hand, which would keep what the wire loses.

| `what` | Fields | Null or off when |
|---|---|---|
| `sessions` | An array of rows: `id`, `conv`, `name`, `title`, `model`, `cwd`, `state` (the daemon's `lifecycle`), `busy`, `cost_usd`, `messages`, `waiting` (`awaiting_input`), `workers_running`, `since_ms`, `park_due_ms`, `evict_due_ms` (`DESK:sc/protocol.rs:913-985`) | A field is null when its bit is clear: `conv` without `journal_id`, `cost_usd` without `cost_usd`, `workers_running` with neither worker key. `name` and `title` are null when unset. **There is no `updated_at`:** held rows omit it (`:982-985`). `"cwd":"."` keeps the rows whose `cwd` text is one of the page's folder texts (§1.9): a session started through another spelling of the folder isn't matched, and the provenance list says `matched by folder text` |
| `session` | The found row's fields (§4.2), and `attached` (whether this desk holds it). While attached and proven: `stats` (`cost_usd`, `tokens`, `context`, `context_window`, `model`, `effort`: `sd/stats.rs:140-151`) and `cache` (`state`, `until_ms`) | The whole source is off (`can't see this page's chat`) while no candidate is found. `stats` and `cache` are **off, not zero**, while this desk holds no proven attachment, after it ended (`detached`, `:157-158`), or under another cache epoch (`:176`): their slots draw `—` and say `not attached here` |
| `workers` | `{running, more, rows:[{handle, agent, model, status, cancel_requested, step, tools, started_ms, finished_ms}]}` (`sc/protocol.rs:1030-1071`) | Off on a daemon without the `session_workers` feature. It comes from the session list, where worker rows are live (`:961-974`); no poll is added. `model` and `finished_ms` can be null |

**Telemetry's rules:**

- **`host` is telemetry's own word:** the machine a request was made on (`bella`, `jade`, `unknown`), and absent means every host (`DASH:telemetry/query.ts:29-36`). It isn't the machine the desk is connected to. A page that says one host's name filters every one of its sources by that host (§12.2).
- **`from` and `to`** are milliseconds, or `-<N>d` or `-<N>h`: a plain span back from now, resolved at each read. There are no calendar words (Haseeb's decision: rolling spans now, a time zone from synaps-dash later). Telemetry's day buckets are its own machine's local days (`DASH:docs/telemetry-api.md:14-15`), its socket doesn't say which zone that is, and a desk that cut "this month" in its own zone would cut it wrong. A zone's name alone wouldn't be enough either: whose "now", daylight-saving edges, and what happens when the zone changes all need saying. `telemetry.summary`'s `now.spend_today` is telemetry's own today, and is the figure to bind for that.
- **`"id":"self"`** for `.session` is the found chat's current conversation (§4.2). With no candidate, the source is off.
- **Money is an estimate,** and marked so (§2.2).
- **`generated_at` is not turned into an age.** `telemetry.summary` carries it (`DASH:docs/telemetry-api.md:19`): a clock time on the dash's machine. An age from it would subtract two machines' clocks, which §3.6 rules out. The provenance list shows it as it is, labelled `telemetry's own clock`. This is a simplification chosen for `pages/1`, not a claim that telemetry has no timestamp.

### 3.3 File objects

The promise a file source makes is narrow: **this file, in this folder, under this grant.** It holds because the extension checks the file it opened, not the path it was given.

**A path is one of three kinds.** In all of them: no `..`, no empty component, no NUL, at most 512 bytes.

| Written as | Root | Grant |
|---|---|---|
| `data/…` | The page's `data/` folder (§1.3) | None |
| Any other relative path | `owner.cwd`, the page's canonical folder | None. In a wide folder (§1.9) it is refused |
| An absolute path, or `~/…` | — | The user's, for its canonical destination (§3.7) |

**Under a root** (the first two kinds):

1. Open the root itself as a directory, with no link followed. `owner.cwd` is resolved again first: if it no longer resolves to itself, the source is off (`the page's folder moved`).
2. Open the path **beneath that descriptor**, in one call that refuses to leave it: `openat2` with `RESOLVE_BENEATH` and `RESOLVE_NO_MAGICLINKS`, read-only, non-blocking. A link that stays inside is followed. One that leads out fails.
3. Where `openat2` doesn't exist (an older kernel, macOS), walk the path one component at a time with `openat` and `O_NOFOLLOW`: every component a real directory, and the last a real file. No link at all is followed there.

A path that leads out is **not** quietly treated as a file elsewhere. It is off, and says so: `leads outside the page's folder`. To read that file, the page names it by its absolute path, which asks.

**Outside** (the third kind):

- **Resolving is a step of its own, and it reads nothing** (`pages.resolve`, §7.2). The extension resolves the path as the page wrote it to its canonical destination `T`: a real, absolute path with no link in it. Where the last component doesn't exist yet, `T` is its canonical folder and that name. It opens no file, and answers no content, size or type: only `inside`, `outside` with `T` and its digest `tgt`, or `unresolvable` with why (`no such folder`, `a link loops`, `too long`, `can't be searched`).
- **The grant is for `T`** (§3.7). The desk shows `T` from that reply, never from the page's text and never from a path it resolved itself.
- **A grant becomes a lease only after the path is resolved again.** If it still gives `T`, the lease is made. If not, there is no lease, and the reply carries what the path gives now, so the desk can ask again for that.
- **Each read** opens `T` with no link followed in any component (`RESOLVE_NO_SYMLINKS`, or the walk). It then resolves the path as the page wrote it once more: if that no longer gives `T`, nothing is read, the leases end, the kept value is dropped, and the source is off: `now points to <new> · asks again`.
- **Replacing the file at `T` is allowed,** and stated on the strip: `reads whatever file is at this path`. A log rotated or a file rewritten by rename is still that path. A link turned to another destination is another `tgt`, and asks again.

**Every kind, after the open:**

- **The checks are on the descriptor.** `fstat` on it must say a regular file. Non-blocking alone proves nothing about a path; it only keeps a FIFO from hanging the open.
- **Sizes:** `json` and `text` at most 256 KiB on disk. `jsonl` and `tail` read the last 256 KiB of a file of any size, from the same descriptor.
- **The read is from that descriptor,** and stops at its cap however the file grows meanwhile. A `json` that fails to parse because it was being rewritten is one failed attempt (`changed while reading`), tried again at the next tick.
- **A tick** is one open and one `fstat`. The file is read only when its device, inode, size or time differ from the last successful read.
- **Bounded.** Opens and reads run on at most 2 threads a serving process, each with a 2 s deadline. A read that doesn't answer is a failed attempt (`timed out`), and while both threads are stuck every read fails at once (`the host's disk isn't answering`). At most one read of a source is queued, and at most 16 in all.

**Formats:**

| `read` | A bad input |
|---|---|
| `json` | Not JSON: the attempt fails, and the last good value stays |
| `jsonl` | A last line with no newline is an append in flight: ignored, and not counted. Any other line that isn't a JSON object is **skipped and counted**. The source's health carries the count, and the block says `3 bad lines skipped`. If more than half the lines read are bad, the attempt fails (`not jsonl`) |
| `text`, `tail` | Bytes that aren't UTF-8 are replaced, and the block says so |

### 3.4 Selectors

A block's `bind` maps a body path to a selector:

```jsonc
"bind": {"tiles.done.value": "steps|pick:done|last",
         "tiles.failing.value": "checks|where:state=FAILURE|count",
         "x": "spend.series.0.points|pick:0",
         "rows": "top.rows"}
```

```
selector := source ( "." key )* ( "|" op )*
key      := [A-Za-z0-9_-]{1,40}            an object's key, or an array's index
text     := 1 to 80 characters, none of them "|"
n        := 1 to 500
op       := "pick:" key | "where:" key "=" text | "count" | "sum" | "avg" | "min" | "max"
          | "first" | "last" | "head:" n | "tail:" n | "acc"
```

**What is decoded.** A source's value is decoded with caps, before any selector runs (§8.4):

- **An array is built up to its first 5,000 elements.** The rest are counted and never built, so the array is **cut** and knows its true length.
- **The whole value is at most 1 MiB charged, 16,000 nodes and 16 deep.** Past any of those the read fails (`too large to fit: 25,001 values`), and no part of it is used.

**A cut input gives the whole input's answer, or none.** Being cut travels with a value through every step:

| Op | Of | Gives | Of a cut array |
|---|---|---|---|
| `.k` (a key step) | An object, or an array's index | That member | An index under 5,000: the same. Past it: no value. Of an incomplete prefix: an index it holds, the same; any other, no value |
| `pick:k` | An array | Each element's `k`: an object's key, or a pair's index (`pick:1` of `[["2026-11-01",41.2],…]`). Of an object: its `k` | The same, still cut |
| `where:k=v` | An array of objects | Those whose `k`, as text, is `v` | **An incomplete prefix:** the matches among the elements that were read, in order. More may follow, and its true length isn't known |
| `count` | An array | Its length | Its true length, which the decoder counted. After a `where`: **no value** |
| `sum`, `avg`, `min`, `max` | An array | Over its numbers. An element that is null or has no number is left out **and counted**: the value carries `3 of 5` | **No value** |
| `first`, `head:n` | An array | Its first element, or first `n` | Of a cut array as decoded: the same, since the start is whole. **Of an incomplete prefix:** `first` when it holds a match and `head:n` when it holds `n`, since those are the whole input's first matches. With fewer: **no value** |
| `last`, `tail:n` | An array | Its last element, or last `n` | **No value:** the end wasn't built |
| `acc` | An array of numbers | The running total, for a spend-to-date line | The same, still cut |

- **Being cut, and being an incomplete prefix, are states a value carries through every later step,** as an aggregate's `n of m` is. A step ends the state only when what was read proves its whole answer (a `head:10` that has its ten matches). Otherwise it gives no value (Shady R3-P3-2).
- **"No value" is drawn as that:** `—`, a warning mark, and `input exceeds limit (10,000 elements, 5,000 read)` in the header and the provenance list. Never a figure. A `sum` over the half that was built is not a sum.
- **An aggregate says what it left out.** `3 of 5` is drawn beside the value's origin (`here · daemon · 3 of 5`) whenever any element was left out for having no number. With no number at all, there is no value.
- **To reach the end of something long,** read it as `jsonl` or `tail`: those sources are the last lines by definition (§3.2), and are never cut.
- At most 160 characters and 6 ops. In a `where`, the text `.` means the page's folder texts (§1.9).
- **It is total, and it says why.** A step that doesn't apply gives no value and a reason: `no key "done"`, `not an array`, `no element has "done"`, `input exceeds limit`. There are no loops, no arithmetic between sources and no scripts. This is the whole language.
- **The property R1a tests:** for every input and every selector, the value on the decoded input equals the value on the whole input, or there is no value; and an aggregate's `n of m` is the whole input's. **The generator composes ops,** up to the 6 a selector takes, and the comparison covers completeness and `n of m` as well as the value. One fixture is a valid array of 10,000 numbers whose second half changes its sum. Another is 10,000 objects whose first 5,000 hold two matches and whose rest hold many: `where:k=v|head:10`, `…|count`, `…|.5` and `…|pick:n|sum` each give no value, and `…|first` and `…|head:2` give the true ones.

**A value is fitted to its path:**

- A string is sanitized and cut to the field's cap.
- **A path that shows the start** (a table's rows, a list's items) takes an array's first elements up to its drawn cap, and the block says `+N more`, with the true `N` where the length is known and `+ more` where it isn't. A cut array fits here: its start is whole.
- **A path that shows the end** (a series' points, a chart's `x`, a log's lines, a tile's sparkline) keeps the newest up to its cap. A cut array doesn't fit here: no value, `input exceeds limit`.
- A state goes through the kind's `states` map, and an unknown word is `neutral`.
- **`fmt`** on a tile or a column formats a number when it draws: `usd`, `usd0`, `pct`, `int`, `num1`, `num2`, `tokens`, `bytes`, `ms`, `dur`, `time`, `date`. The desk formats; the agent doesn't.

**A binding has a state of its own, apart from its source's:**

| The source | The selector | The slot draws |
|---|---|---|
| Read | Fits | The value |
| Read | Fits, having left elements out of an aggregate | The value and `n of m` |
| Read | **Doesn't fit this value**, or the input is cut where the answer needs the rest | `—`, a warning mark on the slot, and the reason in the provenance list. **Not the old value:** that belonged to an older reading, and the truth now is that the source no longer gives it. The header says `1 path doesn't match` |
| Read, with elements missing a key | Fits some | The values, with gaps where an element had none. If none has it, it doesn't fit |
| Failed | — | The last good value of this definition, stepped down (§3.6) |

### 3.5 Cadence, and when a source runs at all

| Source | Default | Floor | It runs while |
|---|---|---|---|
| `daemon` | No request of its own. Its list fields arrive with the desk's session list, every 3 s (`DESK:sd/tabs.rs:31-34`), and an attached session's numbers with its stream. It has no `every` | — (changes land on the 500 ms grid: §8.1, F4) | The page is on screen |
| `telemetry` | 60 s | 30 s | The page is on screen and the window isn't in the background, as Usage (`DESK:sd/views.rs:44-47`) |
| `file` | 5 s: one open and `fstat`, and a read only if the file changed | 2 s | A desk's connection watches the page (§7.2), and for a file outside, holds its lease (§3.7) |

- **A page nobody is looking at costs nothing.** Its sources stop, on the desk and on the host, at once: there is no grace period. A closed tab, a tab behind another, and a window in the background for a minute all count as not looking.
- **On show,** values the desk still holds draw at once, as last good. Each source whose last read is older than its cadence is read now.
- **One reader a source,** however many desks watch it.
- **A slow source is skipped, not stacked:** a tick that finds its last read still going does nothing.

### 3.6 Health

A value and the health of its source change independently, so they are counted independently.

**What a reader keeps for each source** (the extension for a file, the desk for the daemon and telemetry):

| Field | Counts or says |
|---|---|
| `def` | The definition these are for (§1.1). For a file outside the folder, `tgt` too |
| `vgen` | Moves when the normalized value's bytes change |
| `hgen` | Moves when what the reader would say changes: the state, the reason, the count of skipped lines |
| `state` | `reading`, `ok`, `quiet`, `failed` or `off`, with a reason code and text for the last two |
| `checked_ago_ms` | How long ago the last attempt finished, whatever it gave |
| `ok_ago_ms` | How long ago the last success finished |
| `produced_ago_ms` | How long ago the data was made, where the reader can say it on its own clock: a file's modification time. Not given for the daemon, nor for telemetry (§3.2 says why its `generated_at` isn't used) |
| `skipped`, `next_in_ms` | Bad lines left out; when the next attempt is due |

- **Times cross the wire as spans, never as clock times.** The reader measures each on its own clock. The desk anchors them on its monotonic clock when the reply arrives. So a laptop and a host whose clocks disagree by an hour agree on every age, and no deadline is ever a subtraction of two machines' wall clocks. A clock time drawn in a label is the desk's own clock at the anchored moment.
- **Health is renewed without a value.** Every `pages.wait` reply carries the health of what the connection watches, also when it answers at its timeout with no change (§7.2). The desk notifies a block only if what it draws changes. So a file read every 2 s that never changes stays live, draws nothing, and is never called stale.
- **A status change is a change.** A failed read moves `hgen` and not `vgen`. The success after it, with the same bytes, moves `hgen` back. The desk shows both, and fetches no value for either.

**What renews a source, and when it is stale.** Each kind has its own rule, because a daemon source has no `every`:

| Source | Renewed by | Stale when, by the desk's monotonic clock |
|---|---|---|
| `file` | Every finished attempt, carried on every `pages.wait` reply | No success within `max(3 × every, every + 45 s)` |
| `telemetry` | Every finished call | The same formula |
| `daemon`, what comes from the session list (`sessions`, `workers`, the row of `session`) | **Every successful list reply,** whether or not a row changed | No list reply for 15 s, which is five polls |
| `daemon`, an attached session's `stats` and `cache` | Holding the proven attachment. An idle session sends nothing, and nothing changed | Never stale. **Off** the moment the attachment isn't held: an idle attachment is live, a lost one is `not attached here` |

**What draws:**

| State | When | The slots | The header |
|---|---|---|---|
| **reading** | No read of this definition has answered | `—` | `reading…` |
| **live** | The last attempt succeeded, within the deadline | The value | Quiet: the mark, the source, the cadence |
| **quiet** | A file read fine, and wasn't written within its `fresh`: its producer stopped | The value, at full ink: it is the latest there is | Warning: `not written since 00:12` |
| **stale** | The rule above: the reader is slow, hung or gone | The last good value, stepped down | Warning: `stale · last read 12 m ago` |
| **failed** | The last attempt failed or timed out | The last good value of this definition, stepped down; `—` if there is none | One line: what failed and when it tries again: `not JSON · next 01:04` |
| **off** | It can't run here: not allowed, denied, moved, no chat found, not attached here, this build doesn't read that source, the telemetry socket isn't there | `—`, or the last good value of this definition and destination, stepped down | Why, with the act that fixes it where there is one |
| **held** | The pages lane or the daemon is unreachable | The whole page as it last was | One line in the page's head (§6.8) |

A stopped producer, an unchanged file and a hung reader are three different rows: quiet, live and stale.

**Fences.** Two things are fenced, and their lineages differ:

| | Its lineage | The rule |
|---|---|---|
| **A reply in flight** | `boot`, `inc`, `def`, and for a file outside the folder `tgt` and `lease` | Every request names `inc` and `def` (and the lease). Every reply repeats them with `boot`. A reply whose lineage isn't the current one is dropped, never drawn |
| **A value already drawn** | `store`, `inc`, `def`, for a file outside the folder `tgt`, and for a fitted slot its block's `rev`. **Not `boot`** | Across a reconnect or a restart of the owner it stays drawn as last good, stepped down, while that lineage is unchanged. The new boot's first read of the source replaces it, equal or not |

- When a source's definition, an outside file's destination or a block's binding changes, the old value is dropped at once and the slot is `reading`, or the strip (§3.7). A reading of the old path never appears under the new path's name, and a last good value never crosses a definition or a destination.
- A read in flight when its source is replaced or its lease ends finishes into nothing.
- The same holds for what the desk reads itself: a telemetry reply is tied to the channel and the definition it was asked on, and a daemon value to the daemon life and the session found.

**Also:**

- **A failure backs off:** the next try is at `every × 2^k`, up to 5 minutes, and back to `every` after one success.
- **Ages are to the minute.** A page with a troubled block on screen draws once a minute for it, on one shared timer. A healthy page draws nothing (§8.1). The right panel's countdowns set the precedent (`DESK:sd/warm.rs:28-30`).
- **The agent isn't told.** There is no channel for it, and a source's trouble is the user's to see.

### 3.7 Grants, leases and revocation

One thing needs the user's word before the extension does it: reading a file outside the page's folder.

**The ceremony, in order:**

1. **Resolve.** The desk asks where the path leads: `pages.resolve{inc, source}` (§7.2). The extension resolves it on its own machine and answers `{def, status:"outside", target, tgt}`. It opens no file to do so (§3.3).
2. **Ask.** The desk draws the strip in place of the block's value, with that `target`. It never shows a destination it worked out itself.
3. **Grant.** `READ THIS FILE` keeps `{store, inc, source, def, tgt}` on the desk, with the text that was shown.
4. **Lease.** The desk presents the grant in `pages.watch`. The extension **resolves again.** If the destination is still that `tgt`, it makes a lease and returns its id. If not, there is no lease: the reply says `moved` and carries what the path leads to now.
5. **Read.** Every `pages.source` for that file names the lease, and every reply repeats the lease and `tgt`.

**The strip.** Its words and layout are the desk's, and none of them is the agent's (§9.5):

```
PAGE FILE ACCESS · "PR #150" · a page an agent made
READS   /srv/reports/2026-12-03.json          written in the page as ~/reports/current
        whatever file is at this path
ON      avante
WHEN    every 30 s, while this page is on screen
[ NOT NOW ]   [ READ THIS FILE ]
```

The focus opens on `NOT NOW`. A strip that follows a moved destination adds one line: `you allowed /srv/reports/2026-12-02.json before`.

| Term | Is | Lives |
|---|---|---|
| **Grant** | The user's decision, kept by the desk: `{store, inc, source, def, tgt, mode:"read"}`, with the destination and the text that was shown | In `pages-local.json`, under its store and incarnation (§6.6). Until revoked, or void |
| **Lease** | The extension's leave to read, held for one connection, with an id of its own | While all of these hold: that connection is open; it watches the page; it presented a grant; the grant's `inc`, `def` and `tgt` equal the page's, as the extension resolves them now |
| **Denial** | `NOT NOW`, remembered the same way. The block then says `not read · you said not now` | Until the user clicks `SHOW THE REQUEST` on the block, which resolves again and draws the strip |

**The contract:**

- **A read needs a lease.** The extension reads an outside file only while a lease for it exists, and gives its value only to a connection that holds one. A desk that never allowed it sees the strip, also while another desk's lease keeps the file read.
- **No grace.** Watching is the connection's state (§7.2). A closed connection, a page taken off the watch list or a tab that left the screen ends its leases at once.
- **When the last lease on a source ends:** no further read is scheduled, a read in flight finishes into nothing, and the cached value is dropped.
- **A moved destination ends everything for the old one.** A link turned elsewhere is the same `def` and another `tgt`. The extension ends the leases, drops the value and says `moved`, with the new destination. The desk voids the grant, **drops the value it had fitted,** and asks again. A value read from the old destination is never drawn under the request for the new one, not even as last good.
- **Revoking.** The provenance list has `REVOKE` beside a granted source. The desk forgets the grant and sends its watch list without it. The lease ends as above. Another desk's grant is that desk's, and the list says so if one exists.
- **Revoke, then allow the same thing again.** The new lease has a new id. The reader counts a generation that moves whenever its last lease ends or its destination changes, and a read lands in the cache only under the generation it started in. So a read that began before the revoke and ends after the new grant goes nowhere, though every digest matches again; and the desk would drop it by its lease id.
- **A changed source.** A new `def` matches no grant and no lease: it asks again.
- **A deleted page** ends all its leases and drops its values. A page made again under the same id is a new `inc`, and matches no grant.
- **A reconnect or a restarted owner** starts with no lease. The desk presents its grants again, and each is resolved again.
- **`refresh` is not another door.** `pages.refresh` and the `R` key ask for a due read early, at most once in 2 s a source. They go through the same checks as a scheduled tick: a source that isn't watched, has no lease or is off doesn't run, and the reply says which.
- **What a grant is not.** It isn't a sandbox, and it isn't a secret: anything running as the user can read the file and can present a digest. It makes sure a page never reads a file the user didn't see named.

### 3.8 What a binding never does

- It never reaches the model. A bound value is drawn, and that is all.
- It never feeds an act. A `tell` and a form's template are the agent's typed text and the user's typed fields, never a source's value. So a file a page can read can't be sent anywhere by a click. This holds for every later feature too.
- It never writes. Sources read.

### 3.9 Later: a source that runs a command

Not in `pages/1` (Haseeb's answer 2). A `gh pr checks` on a page costs a turn or a script today (§12.1). If it is ever built, it is its own design and its own security decision, and it starts from these, which Shady's review set:

- the identity model of §1.1 and the lease contract of §3.7, with the grant bound to the whole `argv`, the folder it runs in and the host;
- a runner outside the session's actor, with a timeout, a cap on both stdout and stderr, its own process group, and a stated rule for killing and reaping it when the lease ends;
- one limit on running commands for the whole machine, not one a serving process;
- its own switch, off by default, and the capability table of §9.3 changed to say that a page can then run a program.

---

## 4. The chat dock

### 4.1 What it is

A `chat` block is the session itself, docked (§1.6): the same conversation and the same composer as the session's tab, seen through a smaller window. It isn't a second chat.

- **The dock draws:**
  - a head, in the desk's words: which chat this is (its name or title as the daemon gives it, quoted, and the tail of its id in mono), its folder, its state as its tab shows it, and `OPEN ↗`, which opens the session's own tab;
  - the tail: the last 40 items, and up to 200 by scrolling back. Virtual;
  - NOW: one line, by the rail's rule (blocks §4: a prompt waiting, a card waiting, the earliest running call, writing, thinking, idle);
  - the composer.
- **The tail draws** the user's messages, the agent's text as markdown, a run of tool calls as one line (`6 calls · edit 2, bash 3 · 41 s`), a block or a card as one line that jumps to it, and a page's own messages as one receipt line (`you pressed Ask for round 5`).
- **It doesn't draw** tool output, diffs, blocks, or anything to answer. A permission prompt or a waiting card shows as `NEEDS YOU · 2` at the dock's foot, and a click opens the session's tab at the real prompt, in Ctrl+J's order (`DESK:sd/waiting.rs`). A prompt is answered in its session's tab and nowhere else (Haseeb's answer 4).
- **The block's title is the agent's** (`builder`). It is drawn as the block's title and never as the name of the recipient: an ask names the chat by what the daemon says (§6.5).

### 4.2 The binding, finding, and the one proof

**In `pages/1` a page's chat is always `self`:** the conversation that put the `chat` block. A page can't name another session by id. So a page's chat is always a chat that docked itself, from the page's own folder.

**What is stored** (`chat`, §1.5): `bind`, `conv`, `cwd_given`, `was` and `at_ms`.

| A `put` of the chat block arrives from | The extension |
|---|---|
| Any chat, and the page has no chat | Makes the binding: a new `bind`, `conv` is the caller's `session_id`, and `cwd_given` is the caller's folder as the host wrote it |
| The conversation in `conv` | Changes nothing |
| Any other conversation in the folder | **Re-points:** a new `bind`, `conv` and `cwd_given` are the caller's, `was` is emptied. The result says so: `the page's chat is now this conversation; the user is asked before it is shown` |

The extension can't tell a compaction's successor from another chat: the host gives it one id and no lineage (C14). So it treats both as a re-point, which costs the user one click and never carries consent to the wrong place.

**Finding a session and proving it are two steps. Only the second gives any authority.**

#### Finding (`pages::chat::find`)

Finding answers "which session should the desk look at". It reads the daemon's session list and nothing else.

1. The rows whose `journal_id` was sent and equals `chat.conv`. From a daemon that sends no `journal_id`, the rows whose `id` does.
2. **Exactly one row, whose folder text is one of the page's** (§1.9), is the candidate: its actor, in this daemon life.
3. **No row** is *not in view*. **Several rows, or a row in another folder,** is *unproven*.

- **A candidate is enough for:** showing the target (§4.3); choosing which pane's store to share, or which actor to attach; and the read-only `daemon` values `session` and `workers` and telemetry's `"id":"self"`. Those are what the rail already shows of that row, and their health is the list's (§3.6).
- **A candidate is never enough for** the chat's tail, its composer, or any act. A list row is up to 3 s old. And the attach's own `meta.journal_id` is the id the session *started* with: the desk already reads the attached header before it for that reason (`DESK:sd/model.rs:2010-2017`).
- **It never finds by actor id, by name or by title.** An actor keeps its id through a compaction, and also through `/clear` and `/resume`, which begin another conversation under it (C14).

#### Proving (`pages::chat::proves`)

One predicate, evaluated on an attachment the desk holds. It is the only thing in the desk that says "this is the page's chat".

| Term | Is |
|---|---|
| `A` | An attachment this desk holds: attached, connected, the one asked for last (`DESK:sd/live.rs:157-176`), in the daemon life the proof is made in |
| `H` | The id of the conversation header `A` holds **now**: `attached.conversation.header.id` at the attach, and after it the header of each conversation the daemon swaps in. Never `meta.journal_id` |
| `F` | `A`'s folder as the daemon reports it on the attach: `attached.meta.cwd` |

**`proves(chat, A)` holds when `F` is one of the page's folder texts (§1.9), and one of these does:**

| Clause | Holds when | What the daemon is saying |
|---|---|---|
| **Same** | `H` equals `chat.conv` | `A` holds that conversation now |
| **Witnessed** | The proof held on `A`, and every swap of its header since was a `CompactionApplied` whose `previous_session_id` is the header `A` held just before it and whose `session_id` is the one it holds after (`DESK:sc/protocol.rs:1782-1790`) | `A` compacted while this desk was attached |
| **Successor** | `A`'s current header names `chat.conv` as its `parent_session` | `H` is that conversation, compacted once. The daemon writes `parent_session` on a compaction's successor and on nothing else (`CLI:core/session.rs:243`, `:294`), and the desk's favourites follow by the same field (`DESK:sd/favourites.rs:315-327`) |

**Each clause is an equality of ids, and each id was written by the daemon into a header or an event that `A` received.** No clause rests on a lookup.

**Never proof:**

- **Anything in `continue_info`.** It reports a lookup: `query` is what was asked for, not what was found, and the lookup isn't exact. It also says how the actor was made, and the actor may have compacted, `/clear`ed or `/resume`d since. So `resolved_via` proves nothing, whatever it says:
  - `"chain"`: a named chain is a file that maps a name to a head, which anyone can write (`CLI:core/chain.rs:34-53`), and the daemon tries a chain's name before a session's name and before an id (`core/session.rs:921-946`). A chain named like the conversation's id can point at any conversation.
  - `"name"`: a session named like the id.
  - `"compacted"`: the case Revision 3 trusted, and shouldn't have (below).
- **`meta.journal_id`, a list row, or the actor's id, name or title.**
- **A proof made on another attachment or in another daemon life.** It is made again.

**Why there is no Resumed clause** (Shady R3-P1-1). Revision 3 had a fourth: a `continue_info` whose `query` is `chat.conv`, whose `resolved_via` is `"compacted"` and whose `session_id` is `H`. It read `compacted` as the daemon saying it took the query as an id and followed *that* conversation's compactions. The daemon doesn't say that:

- When no saved file has exactly the query as its name, the lookup takes the one saved id that **contains** it (`CLI:core/session.rs:479-507`), after a chain's name and a session's name were tried (`:921-946`).
- It follows the compactions of whatever it found (`:840-891`), and reports `compacted` with the query as it was asked. Nothing checks that the session it started from had that id (`ae/engine/setup.rs:552-583`).
- Ids aren't one length. They ended in four hex characters once and end in eight now, and both are valid (`core/session.rs:198-202`, `:973-988`; `core/session_catalog/mod.rs:487-496`). `20261117-015328-de08` is contained in `20261117-015328-de08cafe`.

So with `q` gone from disk, a saved `s` whose id contains `q`, and which compacted into `t`, comes back as `{query: q, resolved_via: "compacted", session_id: t}`. Every check of the old clause passed, and `t` descends from `s`. `pages.follow` would then have kept `bind`, and what the user remembered for it. **A lookup's report is not lineage.** The desk's favourites follow by the same report (`DESK:sd/favourites.rs:329-338`). That is a convenience, and a favourite carries no consent.

The no-core rule leaves no exact record of where a resume started, so the clause is removed and not repaired. What it covered goes to the other clauses, or to the fallback:

| A saved conversation, resumed by the click | The proof |
|---|---|
| It never compacted | Same |
| It compacted once | Successor |
| It compacted more than once | **None:** the dock-again step, below |

If a later daemon says exactly which conversation a resume started from, a clause on that is a new design with its own review.

**It is made again** at every swap of `A`'s header, at every reconnect, and at the click of every act (§6.5). A swap that isn't a `CompactionApplied` continuing from `H` (a `/clear`, a `/resume`) ends the proof at that moment: the dock drops the tail and the composer, any open ask says `look again`, and the dock reads `this chat moved on · it isn't the page's chat here`.

**Failing costs the dock and nothing else.** While the proof doesn't hold: no tail and no composer are drawn; no act is offered; `pages.follow` isn't sent; `bind` is unchanged; and what the user remembered for that `bind` is neither used nor removed.

#### `RECONNECT`

What the dock offers when no candidate is found. It is the user's click, and the daemon's own lookup: an attach that asks to continue `chat.conv`, in `chat.cwd_given`, as `Mirror`.

**What the daemon does with it** (`CLI:ae/host.rs:529-540`, `:621-658`, `:915-927`): it hands back a live session that holds the conversation; else a live session *named* like the query; else it resolves the query on disk (a chain's name first, then a session's name, then an id), follows that conversation's compactions, and hands back whoever holds the end of them, or resumes it. So the answer can be anything, and the predicate alone judges it:

| The daemon handed back | The proof |
|---|---|
| A live session holding `chat.conv` | Same |
| The live session it became after **one** compaction | Successor |
| A session it resumed from saved history that never compacted | Same |
| A session it resumed that compacted **once** | Successor |
| A live session **two or more** compactions on, none of which this desk saw; or a saved one resumed that far down | **None** |
| Whatever a chain, a session named like the id, or a saved id that only contains it leads to | None |

- **Plainly: a live compaction that no desk saw usually ends in the fallback.** For a live session the daemon hands back the handle it has and builds no lineage for the request (`CLI:ae/host.rs:529-540`), and the attach's `continue_info` is the copy made when the actor was made (`ae/session/actor.rs:911-928`). So once a chat has compacted more than once with no desk attached, which is what a long run left alone does, nothing the daemon says proves the link. The dock reads `can't prove this is the page's chat`, and the way back is **the chat docking itself again:** the user asks it to, in its own tab, in one line. That is a re-point: a new `bind`, and every remembered message asks again (§9.2). Exactly one unseen compaction is the case a click does prove. **The same holds for a saved conversation** resumed after more than one compaction: only the lookup's report links it, and that isn't proof. The dock names what came back, and `OPEN ↗` beside it opens that session's own tab, where the user asks it. Opening a tab is the user's act on a session, and gives the page nothing.
- **An unproven answer is let go.** The desk detaches. If the click made the daemon open a session, that session has no client and parks by the daemon's own rule. The dock says what came back: `the daemon opened "ledger" (…7c2e) for that id · it isn't the page's chat · let go`.
- Looking at a page never does this by itself: a resume can wake or start a session on the daemon.

#### Following, durably

When the proof holds by Witnessed or Successor, the conversation has a new id, and the desk tells the store: `pages.follow{inc, bind, from: chat.conv, to: H, how}` (§7.2). The extension checks `inc`, `bind` and `from` against the record under its lock, sets `conv`, adds the old id to `was` (at most 8), and **keeps `bind`**. Every other desk then finds it by rule 1.

- **Any attachment can witness.** A session's own tab that receives a `CompactionApplied` follows every page in the index whose `chat.conv` is the event's `previous_session_id` and whose folder text matches. So the pages of a chat someone is watching follow by themselves, open or not.
- **`pages.follow` is sent only from the predicate.** There is no other caller.
- **A proven compaction keeps consent.** It is the same conversation. The daemon keeps its own confirm consent across one for that reason, and drops it at a new or resumed conversation (`CLI:ae/runtime/mod.rs:1663-1684`).
- **A re-point never does** (§9.2).

**Tested** (R6a's gate). From Revision 2: a page made before a compaction, and one made after; a desk that joins after two compactions; a daemon reload; a cold restart; two resumes of one conversation; a `/clear` under the same actor; a re-point by another chat; a session with the page's id as its actor id and another conversation; a session *named* like the conversation's id. Added by Round 2:

- **a chain named exactly like the conversation's id,** pointing at another conversation in the same folder;
- **a `continue_info` that matches** (`query`, `compacted`) on an actor that has since `/clear`ed, one that has `/resume`d, and one that has compacted again;
- **an attach whose `meta.journal_id` is `chat.conv`** and whose header isn't;
- **a `/clear` that lands between the attach and the first draw;**
- one unseen compaction of a live session (Successor), and two (the fallback, then the re-dock);
- a session started through another spelling of the folder;
- **the substring case, as a specified rejection** (Round 3). The conversation's own file is absent. Another saved session in the same folder has an id that contains the conversation's, and has really compacted into a successor. Two fixtures: the other id is a valid longer one (`…-de08` inside `…-de08cafe`); and it is an unexpected file name that contains the id. `RECONNECT` gets back `{query: conv, resolved_via: "compacted", session_id: H}`, with `H` the successor's header. **Expected: no proof,** and the session let go. Revision 3's predicate accepted both;
- a saved conversation resumed after no compaction (Same), after one (Successor), and after two (none, then the re-dock).

In every failing case: no tail, no composer, no `pages.follow`, no remembered send, and the remembered consent of that `bind` neither used nor removed.

### 4.3 Attach

When the page comes on screen and a candidate is found:

| The session is | The dock |
|---|---|
| Held by a pane of this window | Shares that pane's store: no new attachment, no new connection (`DESK:sd/live.rs:36-38`; #88), and no click. The proof is made on the pane's attachment |
| Live, held by no pane here, and this desk's user has accepted this `bind` | Attaches `Mirror`: it owns the input only if nobody does, and never takes it over (`DESK:sc/protocol.rs:213-222`). Then the proof |
| Live, held by no pane here, and this `bind` is new to this desk | **Doesn't attach** (Haseeb's decision). It shows the target, in the desk's words: which chat (the daemon's name or title, and its id's tail), its folder, the host and profile, and when it docked itself. Then `SHOW THIS CHAT`. One click, remembered for this `bind` on this desk (§9.2). An attach reads the whole history and can take the input, so it isn't only paint |
| Longer than 5,000 messages, and held by no pane | Doesn't attach by itself: `long chat (6,120 messages) · SHOW HERE · OPEN ↗` (§4.7) |
| Parked | Doesn't attach: `parked · WAKE`, the user's click. Looking at a page never wakes a session |

- **Nothing of a chat is drawn before the proof holds on the attachment it is drawn from** (§4.2): not its tail, not its composer. Between the attach and the proof the dock shows the target and `checking…`.
- **A dock never makes a new attachment to a chat the user wasn't shown.** A page opened from the chip in its own chat's transcript shares that pane's store, so the usual case costs no click.
- **At most 2 attachments a window exist only for a dock.** Past that the dock says `too many chats on screen · OPEN ↗`.
- **Input.** The composer follows the session's input gate, as a pane's does (`DESK:sd/live.rs:176-199`): read-only when another client owns the input, and it says which.
- **The draft** is the session's own (`DESK:sd/tabs.rs:139-146`). Text typed in the dock is in the session's tab too.
- **Sending** is the composer's path, on the dock's own attachment (`client.on(seq)`), never a window-wide sender. A button's `tell` takes the same one (§7.3).

### 4.4 Detach

When the page leaves the screen (another tab in front, its pane closed, the window in the background for a minute), the dock lets go as a tab switch does. The transcript goes to the tab cache (8 sessions, 64 MiB: `DESK:sd/app.rs:87-91`), and the attachment is released unless a pane still holds it. A page never keeps a session attached off screen, so the daemon stays free to park it.

### 4.5 When the session ends or moves

| What happened | The dock | The rest of the page |
|---|---|---|
| **It ended** | The last tail it held, read-only, and `ended 01:04 · RECONNECT`. The click resumes it, which is proven by Same, or by Successor if it had compacted once. If it had compacted more than once it can't be proven: `can't prove this is the page's chat · ask that chat to dock itself again` (§4.2) | Sources that never needed it keep reading. `session`, `workers` and telemetry's `self` are off (`its chat ended`), with their last values stepped down. `tell` and `halt` are off, and say why. `refresh` and a form's `save` work |
| **It was parked** | `parked · WAKE` | The same, until it wakes |
| **It compacted, and a desk was attached** | Follows (Witnessed). Shows the successor's history, as its tab does | Unchanged |
| **It compacted once, and no desk saw it** | `not in view from here · RECONNECT`. The click proves it by Successor, and the page follows | As ended, until the click |
| **It compacted more than once, still live, and no desk saw it** | `not in view from here · RECONNECT`, then `can't prove this is the page's chat · ask that chat to dock itself again` (§4.2) | As ended, until that chat docks itself |
| **Its actor began another conversation** (`/clear`, `/resume`) | The proof ends at that swap: `this chat moved on`. The page's chat is still the old conversation, and the dock never follows the actor into the new one. `RECONNECT` can resume the old one | As ended |
| **The daemon reloaded** | Finds it again by conversation, attaches, and proves it again. Actor ids are the daemon's to change | Unchanged once proven |
| **The daemon restarted cold** | `not in view from here · RECONNECT`, proven by Same or Successor, or not at all, as for a chat that ended | As ended, until the click or the re-dock |
| **Another chat in the folder docked itself** | The target, and `SHOW THIS CHAT` (§4.3). The head's line says who re-pointed it and when | Remembered consent for its buttons is void (§9.2) |
| **It runs under another spelling of the folder** | `this chat's folder (<text>) isn't one this page knows · ask it to dock itself again` (§1.9) | As ended |

- **The page itself stays,** whatever happens to the session.
- **Nothing re-points a page silently,** and nothing but the chat itself re-points it.

### 4.6 A worker's chat (later)

A dock on one worker of the session (its journal through `SessionQuery::SubagentWatch`, `DESK:sd/watch.rs`, and a composer that steers it) is not in `pages/1`. It needs finding and proving extended to a worker's handle, which doesn't survive a park or a daemon restart (`DESK:sd/tabs.rs:14-19`), and its own target rules. It is listed in §10.

### 4.7 What it costs

- **A dock whose session a pane holds** costs its own rows and scroll: at most 64 KiB.
- **A dock whose session no pane holds makes a Full attach,** which loads the whole transcript: the desk's `Transcript` needs Full and refuses a digest attach (`DESK:sc/conn.rs:92-98`). That store is live, so it is **outside** the tab cache's 8 sessions and 64 MiB, which count background tabs only (`DESK:sd/app.rs:87-91`). Drawing a tail of 40 items doesn't make it smaller.
- So it is bounded by count and by admission, not by the tail: at most 2 such attachments a window, and none by itself past 5,000 messages (§4.3). §8.4 has the budget, and the bench measures it on real saved sessions.
- **A cheaper attach, later.** A Digest attach that holds only a tail is real desk client work: a second transcript model and its own drift handling. It is not a switch.

---

## 5. The agent's tool

### 5.1 One tool

- **`page`,** declared in `initialize` beside `ui` and `block` (`SPEC:cx/tool.rs:22-25` has the naming). Its runtime name is `cards:page`, and the model sees `cards_page`.
- **Gate.** A manifest config entry `pages`, default `false`: `extension.cards.pages`, or `SYNAPS_EXTENSION_CARDS_PAGES` in the daemon's environment. Off, the tool isn't declared, its description costs nothing, no store is made and no socket is served: the extension is today's, byte for byte. That keeps B5's frozen baseline whole (cards #15, `fixtures/blocks/b5-baseline/initialize.json`). On, the rest is §1.3's: the tool is declared where `HOME` names the roots, and a call is served only for a daemon on those roots that has proven itself the extension's parent. Until then it is refused.
- **What its definition costs** depends on the user's Synaps config and on the transport:

  | Setup | Each request pays | A chat's first page |
  |---|---|---|
  | `pages` off (the default) | Nothing | — |
  | `pages` on, progressive disclosure off (Synaps' default) | The whole definition: a budget of 1,500 input tokens (§5.6) | One call |
  | `pages` on, disclosure on, the native Anthropic transport with `tools.deferred_loading` on (its default) | One catalog line: the description's first sentence, cut at 100 characters (`CLI:ae/tools/prompt_catalog.rs:88-110`) | An `activate_tools` call first. The definition arrives as a `tool_reference`, and the cached prefix doesn't change (`CLI:crates/agent-core/src/core/config.rs:1503-1507`) |
  | `pages` on, disclosure on, another transport or `deferred_loading` off | One catalog line | An `activate_tools` call first, which changes the tools array from then on |

  - **A page is one mutation call. The activation may be a round before it.** It adds no round when it rides in a message with calls the turn makes anyway, and it adds one when the page is wanted at once (cards `docs/blocks-deferred.md:42-45`). How often each happens isn't known.
  - **The catalog line's cost is inherited, not measured:** about 26 to 40 tokens, by that doc's figure for `cards_block`'s line.
  - **After a compaction** the activation's reference is gone from the history, and the tool is loaded from then on in that chat (`CLI:ae/tools/registry.rs:705-737`).
  - **Never pin it.** `ext.cards:page` stays out of `tools.always_loaded`.
  - **G6 measures all of this** before `pages` is switched on for daily use (§10). Until then these are a budget and an estimate.
- **Why one tool and not create, update and remove tools.** Loaded, a tool's definition is paid on every request, and deferred, each tool is its own activation.
- **Why not more ops on `cards_block`.** C8, and blocks §1.1's three reasons hold again: the schema is closed, the rates differ, and "show your work" and "build me a board" are different decisions.
- **Permissions.** `tools.register` only, as today. The extension takes no hook, so it never sees a conversation's content.

### 5.2 The input

```jsonc
{
  "page": "pr-150",                          // required, except with list
  "base": "5b1e0c9a77d24f08a3c61e2d.14",     // the version this changes: a token from the last result. Absent: a new page
  "title": "PR #150", "sub": "Ledger B2a",   // sets them
  "sources": {"checks": {…}, "old": null},   // adds or replaces by name; null removes
  "ops": [ … ],                              // 0–16 block ops, in order
  "read": true                               // or "list": true, or "delete": true (with base)
}
```

A call is one of four things: a **change** (`title`, `sub`, `sources` and `ops`, in any mix), a `read`, a `list` or a `delete`.

- **`base` is the page's version** (`ver`, §1.1): which incarnation, at which revision. Every result that names a page ends with it (`base=…`), and so do `read` and each row of `list`. The model copies it whole and never builds one.
- **A change with no `base` makes the page.** There is no separate create.
- **A change or a delete of a page that exists carries its `base`.** If the id now names another incarnation, or that incarnation is at another revision, nothing is applied (§5.4). A page's name alone never selects what a call changes.
- **All or nothing.** The extension holds the page, so it checks every op against the page as it is, and applies the whole call or none of it. Here `ok` means stored.

| Op | Does |
|---|---|
| `put` | `{"op":"put","id","kind","title","span","after","body","bind"}`. Makes the block, or replaces it whole if the id exists. A new block goes last, or after `after`. A replaced one keeps its place. The same `put` twice changes nothing |
| `patch` | `{"op":"patch","id","set","append","remove","order","bind","title","span"}`. Changes a block by path, in blocks §1.4's four phases. `bind` maps a path to a selector, or to null to unbind it |
| `move` | `{"op":"move","id","after"}`. `"after":""` puts it first |
| `remove` | `{"op":"remove","id"}` or `"ids"` (≤ 8) |

Four ops, where blocks have seven. A page has no user edits to protect, so `put` can replace, and `replace`, `collapse` and `merge` have nothing left to do.

### 5.3 The result

- **Success** is one line of at most 160 bytes: `ok pr-150 r15 base=5b1e0c9a77d24f08a3c61e2d.15 (pages/1 #3f9a1c2e4b5d6f70)`. It names the page, its revision after the call, its version, the catalog, and the first 16 hex digits of SHA-256 over the normalized input, built as the cards' digest is (`SPEC:cs/digest.rs`). The version is what the next change sends back, and what lets a chip in an old transcript open the page that call made, never a later page of the same name (§7.1). Examples below shorten the tail to `base=… (pages/1 …)`.
- **Nothing changed:** `ok pr-150 r14 no change base=… (pages/1 …)`.
- **A retry of a change already stored:** `ok pr-150 r15 already applied base=… (pages/1 …)`, with the page's version as it is now (§5.4).
- **A new page** adds a line: `New page. Files its sources may read: ~/.synaps-cli/pages/pr-150/data/`.
- **The disk didn't confirm it:** the line of §1.4.
- **No desk** has been connected to the pages lane for 10 minutes: a new page adds `No desk is showing pages now.` The extension knows, because a desk says what it draws when it watches (§7.2).
- **Nobody can draw it.** If no connected desk draws a kind or reads a source the call used, the result adds: `No connected desk draws "chart" yet: it shows as a placeholder.` "Stored" never hides that.
- **`read`** is bounded and can reach everything:

  | `read` | Gives |
  |---|---|
  | `true` | Line 1 (with `base=`), then an outline of at most 2 KiB: the title, one line a block (`checks list 7 · items ← checks · r3`), one a source, the chat (`chat: this conversation`, or `another conversation`), and the values the user kept (`saved: limit.usd=2400`) |
  | `["checks","facts"]` | Those blocks as stored, in normal form, at most 6 KiB a call. A block that doesn't fit beside the others is named: `not shown (5 KiB): read ["gates"] alone`. A block over 6 KiB comes in parts, by item or by line, and each part ends with the call for the next: `more: {"read":{"block":"gates","after":"lint"}}` |
  | `"sources"` | The sources as stored |

- **`list`:** `ok 3 pages (pages/1 …)`, then one line for each page of the caller's folder, with its version, 16 a call, by id. A longer list ends `more: {"list":{"after":"pr-150"}}`, and that call gives the next 16. So every page of a folder can be found, whatever their number.
- **`delete`:** `ok pr-150 deleted (pages/1 …)`.
- **A refusal** is a JSON-RPC error with one teaching line, and nothing is applied:
  - `cards_page: ops[1]: no block "tests" on pr-150 (it has: facts, checks, rounds, left, acts, chat)`
  - `cards_page: ops[0].body.plot: "pie" is not a plot (bars, stack, line)`
  - `cards_page: ops[2].bind["tiles.cost.value"]: no source "sess" (sources: checks, pr)`
  - `cards_page: sources.checks.every: 1 is under a file's 2 s`
  - `cards_page: ops[0].kind: this cards doesn't make "chart" yet (it makes: markdown, stats, status)`
  - `cards_page: base: "14" isn't a page's version; copy the base= token of the last result, or read the page`
  - `cards_page: 64 pages already; delete one first (untouched longest: b1-notes, old-cost, tmp)`
- **Advice that works.** Every advice names the limit it leads into, and following it is accepted. Each has a refused case and a followed case in the fixtures, as B5 made `cards_block`'s (blocks §1.6).

### 5.4 Retries and conflicts

**The facts.** The host waits up to 120 s for a `tool.call`. After a transport failure it restarts the extension and sends the same params again, under a new request id (`CLI:ae/extensions/runtime/process.rs:1937-2003`). The params carry no id of the call (`CLI:docs/extensions/protocol.md:203-241`). Another chat can write the page between the two. **And the id can come to name another page between the two:** deleted, and made again.

**So idempotency is a precondition on the page itself, not on its name and not a time window.**

**Changes and deletes.** `base` names an incarnation and a revision.

- **A call applies only when the id's live page is that incarnation at that revision,** and applying it moves `rev`. The same input can therefore not apply twice, to that page or to any other that takes its name.
- **A receipt makes the retry's answer right.** Each applied call leaves `{digest, conv, base, rev, did, at_ms}` in the page record, written in the same rename as the change. The last 8 are kept. A call whose digest and conversation match a receipt of the incarnation its `base` names gets that call's answer, marked `already applied`.
- **Receipts outlive the page.** A delete copies the page's receipts, and its own, into the deletion record (§1.10), which is kept for 30 days. **If the page is removed for good sooner, a marker keeps the receipts until the horizon ends** (§1.10). So a retry that arrives after the page was deleted, after its name was taken, or after it was removed for good, is still answered from the incarnation it was sent to.
- **Anything else is refused,** with what to do. Nothing is ever applied to whatever holds the name now.

**Creates.** A create has no `base`, so it has its own contract.

- **Its receipt is `{digest, conv, at_ms}`,** kept in the page's identity record, where it never rolls off, and copied into the deletion record with it.
- **The replay horizon is 15 minutes:** the host's 120 s and a restart, with room. A create that matches a create receipt for that id (the same digest, from the same conversation) made within the horizon **is a replay.** It makes nothing, and answers what became of the page it made: `already applied`, with its version if it is live, or `already applied · that page was deleted 01:02`.
- **The horizon's clock is the owner's monotonic one, and it can't run fast.** A receipt's `at_ms` is a wall time, kept to be shown. No horizon is worked out by subtracting wall times. The owner gives each create receipt it writes a deadline 15 minutes on, on its monotonic clock. **A restart starts every horizon again:** a new owner can't know how long the last one was down, or what the wall clock did meanwhile, so every create receipt it finds counts as inside the horizon for its own first 15 minutes. A clock set forward or back, or a suspend, can therefore only lengthen a horizon and never end one during a retry. The cost is the one below, a little wider: for 15 minutes after a restart, a byte-identical create from the same conversation is answered as a replay.
- **That clock stands still while the machine is suspended** (Shady, Round 3.1: "monotonic" alone doesn't say). It is `CLOCK_MONOTONIC` on Linux and `CLOCK_UPTIME_RAW` on macOS, the clocks the host's own timers run on *(unverified: this is what Rust's `Instant` reads, from its std, not re-read for this revision)*. A clock that counts a suspend (`CLOCK_BOOTTIME`, `mach_continuous_time`) would end a horizon during a sleep while the host's 120 s, which doesn't count the sleep, is still running, and the retry would make the page again. R1b names the clock id it reads on each platform it ships on, and a test fails if that changes (§10).
- **Restarts in a row** can put off an identical create, and a marker's going, for as long as they go on. They never bring back a page that was removed. A time shown for a horizon is an estimate (§1.10); the deadline on the owner's clock is the authority.
- **So a page that was deleted, by an agent or by the user, or removed for good, is not brought back by a late retry of its create,** and a retried create never lands on a newer page of that name.
- **Past the horizon, the same input is a new create.** The host's retry can't come that late. The one thing this costs: a chat that deletes a page and wants the byte-identical page again within 15 minutes is told it already made it, and has to change something or wait.
- **If the create receipt was lost** (the identity record was rebuilt, §1.4), a create on a live id is refused as `exists`, which is safe.

**The folder comes first.** The caller's folder is resolved and held against the record's `owner.cwd` before any receipt is looked at. A chat in another folder gets the refusal of §1.9 and never an `already applied`, a revision or a deletion time.

| The call | The store | The answer |
|---|---|---|
| No `base` | The id is free, and no create receipt within the horizon matches | Made: `ok … r1` |
| No `base` | A create receipt within the horizon matches, in the live page, in a deletion record or in a marker | `ok … already applied`, with what became of that page. Nothing is made |
| No `base` | A live page has the id, and no receipt matches | Refused: `page pr-150 exists. read it, then change it with its base` |
| No `base` | The id is held by the user's deletion | Refused (§1.10) |
| `base` | It names the live incarnation at its `rev` | Applied, or `no change` |
| `base` | It names the live incarnation at another `rev`, and a receipt matches | `ok … already applied` |
| `base` | It names the live incarnation at another `rev`, and no receipt matches | The conflict: `cards_page: pr-150 is at r17, not r14 (changed 01:02 by another chat in this folder). read it, then send your change with its base` |
| `base` | It names a deleted incarnation, and a receipt in its deletion record or its marker matches | `ok … already applied · that page was deleted 01:02`, and `and removed for good` from a marker |
| `base` | It names a deleted incarnation, and no receipt matches | Refused: `cards_page: the page you are changing was deleted 01:02 (by another chat in this folder). pr-150 is another page now: read it` or `…pr-150 is free: make it again if you mean to` |
| `base` | It names an incarnation this store doesn't have | Refused: `cards_page: base isn't a version of any page here; read pr-150` |
| `delete`, retried | Its incarnation's deletion record, or its marker, holds the call's receipt | `ok … deleted · already applied`, whatever has the id now |
| `delete`, retried after the user restored the page | The page is one revision on, with the delete's receipt (§1.10) | `ok … already applied · restored since` |

- **A retry older than 8 later changes of a live page** gets the conflict. Nothing is applied twice, and the agent reads.
- **A retry is a write, and waits for the check like one** (§1.10). While the store can't be checked it is refused, with nothing applied and nothing said of any page, and it is answered from its receipt once a check passes.
- **Writers are named.** The page's `writer` and each block's `by` record who made the last change. A conflict says another chat wrote, and the head shows the last writer (§6.1).
- **The description says** never to retry for lack of a sign.
- **A form's save has its own precondition** (§2.5: the incarnation, the form's revision and schema, and the value it replaces). It is unchanged.

**Tested** (R1b's gate), each with the reply lost and the call sent again: a change, then another chat's write; **a change, then the page deleted and the id made again** (the retry answers `already applied` and the new page is untouched); **a delete, then the id made again** (the new page isn't deleted); **a create, then an agent's delete** (the page isn't made again); a create replayed at 14 and at 16 minutes; a delete, then the user's restore; a call from another folder that would match a receipt. **Added by Round 3:** a create, then the user's trash and purge, then the retry (nothing is made, and the answer says `removed for good`); the same with the user's delete at the cap doing the removing; a restore, then a late retry of the delete; the owner restarted inside the horizon, then the retry; the wall clock set an hour forward, and an hour back, between the create and its retry; the 257th place (the removal waits). **Added by Round 3.1:** a crash after `purging` is committed, then a start with every place taken, then the retry (the record answers, and the count stays 256); a suspend-shaped jump, where the wall clock moves an hour and the horizon's clock doesn't, between the create and its retry; three restarts in a row inside one horizon, then the retry. In none of them is an old incarnation taken for a new one, or a removed page made again.

### 5.5 Rate

Per chat, by `chat_of` and the shared chats table (`SPEC:cx/tool.rs:142-164`, `cx/chats.rs`): at most 20 calls a minute and 120 in 10 minutes. Past that, a teaching refusal. A page is built in one or two calls and kept fresh by its bindings, so a chat near this limit is narrating through a page, which is what bindings are for.

### 5.6 The description (a draft; G6 tunes it)

> Pages in the user's desktop app: a tab of live blocks, like a dashboard or a war room. It stays after this chat ends. Make one when the user will look at something again and again. For one question use cards_ui.
> A call names a page and carries its title, sources and up to 16 ops, applied together or not at all; "ok" means stored. A result ends with base=<token>. To change or delete a page that exists, send that token back whole as "base" (read:true gives the current one); leave base out only to make a new page. put makes or replaces a block (id, kind, title, span 4-12 of 12 columns, body, bind). patch changes one by path (set, append, remove, order, bind). move (after), remove.
> Bind, don't narrate. The app reads a source for free, as often as you say: daemon (this folder's sessions; this chat and its workers once the page has a chat block), telemetry (a method), file (json, jsonl, text or tail; data/… is the page's own folder, which your tools and scripts may write). "bind":{"tiles.cost.value":"me.cost_usd"} puts a value at a path; | pick:key, where:key=v, count, sum, last, tail:n shape it. A bound path takes no typed value: it shows a dash until it is read. Type only what nothing can read.
> One chat block docks this conversation ({"session":"self"}). A button can tell that chat, halt it or refresh the page; a form can tell it, or keep its values with the page (submit {"save":true}, bound as saved.<form>.<field>). The app asks the user first. A page opens no link: write a URL as text. "[page <id> r<N> <block>.<button>] …" is the user pressing one; a form's values follow as JSON. read:true outlines a page, read:[ids] gives blocks, list:true your folder's pages, delete:true removes one. Pages outlive a compaction: list before you make another.

- **The first sentence is the catalog line** a deferred tool shows in the system prompt, so it has to say what the tool is for in at most 100 characters. This one is 86.
- **The budget:** the whole definition, description and schema, is at most 1,500 input tokens loaded, counted the way B5 counts `cards_block`'s (1,471 measured: cards `docs/blocks-deferred.md:42`). That is over blocks §2.8's gate of 1,000, as `cards_block` is. It is a target for a schema that doesn't exist yet, and G6 measures it.
- **What the token costs.** A version is 26 or more characters of hex in each result and each change. G6 counts it with the rest, and checks that a model copies it whole: a miscopied one is refused with the line that says where to find it (§5.3).
- **It names only what the build implements.** A build that makes three kinds lists three (§7.4).

### 5.7 The schema (sketch)

Closed (`additionalProperties: false`), with each kind's body as one sketch line that names every limit a `put` can be refused for, as `schema-blocks.json` does. This is the whole of `pages/1`; an earlier build's schema is cut to what it implements.

```jsonc
{"type":"object","additionalProperties":false,"properties":{
  "page":{"type":"string","description":"^[a-z][a-z0-9_-]{0,31}$"},
  "base":{"type":"string","description":"the base= token of the last result for this page, whole; leave out only for a new page"},
  "title":{"type":"string","maxLength":80}, "sub":{"type":"string","maxLength":120},
  "sources":{"type":"object","description":"<=8. name: {from:daemon,what:sessions|session|workers,session?:self,cwd?:.} | {from:telemetry,method,params?,every?>=30} | {from:file,path,read?:json|jsonl|text|tail,lines?,every?>=2,fresh?} | null"},
  "ops":{"type":"array","maxItems":16,"items":{"type":"object","additionalProperties":false,"required":["op"],"properties":{
    "op":{"enum":["put","patch","move","remove"]},
    "id":{"type":"string"}, "ids":{"type":"array","maxItems":8},
    "kind":{"enum":["markdown","stats","status","plan","list","table","chart","log","chat","actions","form"]},
    "title":{"type":"string","maxLength":80}, "span":{"type":"integer","minimum":4,"maximum":12},
    "after":{"type":"string"},
    "body":{"type":"object","description":"A bound path takes no typed value. markdown {text<=16K}; stats {tiles:[{id,label<=60,value?<=24,was?,unit?,fmt?,state?,series?<=32}]<=6}; status {text<=80,detail?<=120,progress?:{n,of},state?}; plan {steps:[{id,label<=100,state?,note?<=80}]<=20}; list {items?:[{id,label<=120,note?,meta?<=40,state?}]<=100,keys?,states?,rows?}; table {columns:[{id,label<=40,key?,fmt?,align?}]<=8,rows?:[{id,..}]<=200,rows_shown?}; chart {plot:bars|stack|line,x?:[<=240],series:[{id,label,points?:[<=240]}]<=4,marks?:[{id,y?,label}]<=2,unit?,h?:s|m|l}; log {lines?:[<=240 chars]<=100,rows?}; chat {session:\"self\"}; actions {buttons:[{id,label<=40,note?<=160,style?,do:{tell<=500}|{halt:true}|{refresh:true}}]<=6}; form {fields:[{id,label,type:text|long|check|choice|number,options?,min?,max?,value?}]<=5,submit:{label,tell}|{save:true}}"},
    "bind":{"type":"object","description":"path: selector, <=8"},
    "set":{"type":"object"}, "append":{"type":"object"}, "remove":{"type":"array"}, "order":{"type":"object"}}}},
  "read":{"description":"true (an outline) | [block ids] (those blocks as stored) | \"sources\" | {block,after} (the next part of a long block)"},
  "list":{"description":"true | {after: page id}"},
  "delete":{"type":"boolean"}}}
```

### 5.8 Calls

**Make a small page** (one call, no `base`):

```jsonc
{"page":"b2-notes","title":"B2: what is left","ops":[
  {"op":"put","id":"now","kind":"status","title":"Now","span":12,"body":{"text":"Porting band 33","progress":{"n":31,"of":48},"state":"working"}},
  {"op":"put","id":"left","kind":"markdown","title":"Left","span":8,"body":{"text":"- the heat map needs the path API\n- band-when fails on text width"}},
  {"op":"put","id":"chat","kind":"chat","title":"foreman","body":{"session":"self"}}]}
```
`ok b2-notes r1 base=0d4c71e2a95b4c33b1f06e7a.1 (pages/1 #9c41e02b7d3a5f18)` · `New page. Files its sources may read: ~/.synaps-cli/pages/b2-notes/data/`

**Change what was typed** (a real transition, not chatter), with the token that result gave:

```jsonc
{"page":"b2-notes","base":"0d4c71e2a95b4c33b1f06e7a.1","ops":[{"op":"patch","id":"now","set":{"text":"Porting band 34","progress.n":32}}]}
```
`ok b2-notes r2 base=0d4c71e2a95b4c33b1f06e7a.2 (pages/1 …)`

**Stop typing it: bind it.** One call, and the page then keeps itself. Binding a path drops what was typed there:

```jsonc
{"page":"b2-notes","base":"0d4c71e2a95b4c33b1f06e7a.2",
 "sources":{"steps":{"from":"file","path":"data/steps.json","every":2}},
 "ops":[{"op":"patch","id":"now","bind":{"progress.n":"steps.done","progress.of":"steps.total","text":"steps.now"}}]}
```

**Another chat changed it meanwhile:**

```jsonc
{"page":"b2-notes","base":"0d4c71e2a95b4c33b1f06e7a.3","ops":[{"op":"remove","id":"left"}]}
    → cards_page: b2-notes is at r5, not r3 (changed 01:02 by another chat in this folder). read it, then send your change with its base
```

**The page was deleted and made again meanwhile.** The token names the old one, so the new one isn't touched:

```jsonc
{"page":"b2-notes","base":"0d4c71e2a95b4c33b1f06e7a.3","ops":[{"op":"remove","id":"left"}]}
    → cards_page: the page you are changing was deleted 01:02 (by another chat in this folder). b2-notes is another page now: read it
```

**After a compaction,** find the page again before making another:

```jsonc
{"list":true}                       → ok 2 pages (pages/1 …)
                                      b2-notes base=0d4c71e2a95b4c33b1f06e7a.5 "B2: what is left" 2 blocks · chat
                                      pr-150 base=5b1e0c9a77d24f08a3c61e2d.14 "PR #150" 6 blocks · chat · 3 sources
{"page":"b2-notes","read":true}     → ok b2-notes r5 base=… (pages/1 …), then its outline
{"page":"b2-notes","read":["now"]}  → ok b2-notes r5 base=… (pages/1 …), then that block as stored
```

**Remove the page:**

```jsonc
{"page":"b2-notes","base":"0d4c71e2a95b4c33b1f06e7a.5","delete":true}
```

§12 has the three example pages' calls in full.

---

## 6. Lifecycle and UX

### 6.1 The tab

- **A new tab kind,** `Kind::Page`, beside `Session`, `Settings`, `Usage` and `Worker` (`DESK:sd/tabs.rs:46-56`). It is a view kind: the tab attaches nothing, and the session tab focused last stays current behind it (`tabs.rs:8-13`, `:70-72`). Its dock holds its own attachment (§4.3).
- **One tab a page a window.** Opening a page that is open focuses its tab, as for a session. A Ctrl-drag moves a page tab and never copies it, as #141 settled for every view kind.
- **It moves across panes** like every kind (#141). A pane holding only page tabs is not an empty pane: the #141 review's first finding is the rule here too.
- **It is drawn apart from the app's frame,** as Settings and Usage are (`DESK:sd/views.rs:918-941`). §8.2 has what that takes for the blocks inside it. The two fixed view slots (C9) become a map from a page tab to its slot.
- **The tab says** the page's title, with a page mark. It carries a dot when the page changed while its tab was behind another, or when one of its sources is in trouble.

**The page's head has two zones, and the agent writes in only one.**

| Zone | Holds | Whose words |
|---|---|---|
| **Origin** | `AGENT PAGE`; the host as the desk knows it (`this machine`, or the launcher's host, and the profile); the page's folder; `r14`; when it last changed, as a clock time; who last wrote it (the tail of that conversation's id, in mono); the pin and the menu | The desk's. Nothing here is the agent's, and nothing here is a session's name or title, which a model can write |
| **Content** | The page's `title` and `sub`. Beside the writer's id, the chat's name or title as the daemon gives it, in quotes | The agent's, sanitized, and set as content: under the origin line, never in it |

Under both is one fixed line for the page's state (§6.8), in the desk's words. It is always there, so a state appearing moves nothing.

- **An agent can call its page "Permissions".** It then reads `AGENT PAGE · avante · ~/Projects/x` over the title `Permissions`. The origin line is what the desk vouches for (§9.5).
- **The head shows no count that moves with values** (no `4 sources · 4 live`): a changed value must not draw the head (F2).

### 6.2 How a page opens

| From | How |
|---|---|
| **The transcript** | The call that made the page draws a chip in the session that made it: `AGENT PAGE`, the page's name, and `OPEN ↗`. Later calls draw one line each (`page · r14 · Gates: 1 row changed`), and the calls of one tool run fold into one line (`r12 → r14 · 3 edits`). Ctrl/Cmd-click opens it beside, in a new pane if 320 px fit. A later slice adds the page's grid drawn small, its counts and `PIN` (§10) |
| **Ctrl P** | A `PAGES` group in GO TO (`DESK:sd/palette.rs:32-43`): each page with its folder and its state. Pinned pages and pages in trouble come first. Typing `page:` keeps only pages. Enter opens it as a tab |
| **The left rail** (a later slice) | A `PAGES` section under the sessions: the pinned ones, then the open ones, at most 8, then `+N` which opens Ctrl P on `page:` |
| **Ctrl K** (a later slice) | `Pages: open…`, and `Pages: new from this chat`, which puts `Make a page for ` in the composer. It sends nothing by itself |
| **A launch** (a later slice) | The page tabs that were open come back, as session tabs do (`DESK:sd/tabs.rs:176-181`). A page is read when its tab is first shown, not at launch |

- **A page never opens itself** (Haseeb's answer 3). The agent can't open a tab, in front or behind, take the focus or split a pane. The composer never loses focus (architecture v3.4 §0.1). So an agent's work never becomes tabs, attachments or file reads nobody asked for.
- **The chip is from history.** A compaction takes the chip. The page stays, in Ctrl P.

### 6.3 Pin, close, delete

| Act | What it does | Where it lives |
|---|---|---|
| **Pin** | The tab keeps the left of the strip, the page keeps a place in the rail, and it ranks first in Ctrl P | This desk (`pages-local.json`) |
| **Close** (the tab's ×, Ctrl+W) | Closes the tab. The page stays in the store. Ctrl+Shift+T brings the tab back | — |
| **Delete** (the page's menu, then an ask in place) | The extension moves that incarnation to its trash for 30 days, and the agent is told if it tries the id again (§1.10). A pinned page asks to be unpinned first. With 256 deleted pages kept already, the ask names the oldest one, which goes for good | The store, through the pages lane, by `inc` |
| **Restore** | From Ctrl P's `page: deleted` rows, for 30 days. Several deleted pages can share a name: each row says when it was deleted and by whom. Refused while a live page has the name, and while the store holds its 64 pages: `64 pages already · delete one to restore` (§1.10) | The store |
| **Remove for good** (a deleted page's row, then an ask in place) | The record and its trash folder go | The store |

### 6.4 The agent edits a page while it is open

The desk learns of a change from the pages lane (§7.2), reads the page, and compares it block by block, by id and `rev`. **Where the page's own `rev` is the one it holds, no block's `rev` is believed, and blocks are compared by what they hold:** a save moves no `rev` (§2.5), and neither does a record changed behind the owner (§1.4; §7.2, rule 12).

- **A changed value is marked once.** Full motion: a glow of 480 ms (`Motion::glow`, as a block's: blocks §6.3). Reduced: lit for 160 ms, then cut, which is two draws and no animation. Off: one draw (F10).
- **Nothing shoves what you are reading.** The scroll is anchored to the first block in view, by id. A block added above doesn't move it.
- **The pointer lease is reused** (`DESK:sd/lease.rs:1-33`): while the pointer moves over the grid, and 1.5 s after, or while a press is held, a new page that would move or replace what is under the pointer waits. All of it waits, or none: the page is one coherent page. One timer wake, armed only while a page waits.
- **An open ask holds the page.** While a button's ask or a file-access strip is open, a new page waits, and the head's line says `1 edit waiting`. Values still move: a binding isn't a change to the page.
- **At most one page waits.** A newer revision replaces a waiting one, so a held page never costs more than one extra document (§8.4).
- **Drafts.** The composer's draft is its session's. A form's draft is kept by incarnation, block and field while the tab is loaded. If its field goes, the text is offered once: `your unsent text · COPY`.
- **A page deleted while open** leaves its tab with one line: `this page was deleted · RESTORE`.

### 6.5 Asking in place

A button turns into its own question where it stands. There is no modal, and the page behind stays readable.

**What the ask shows, top to bottom, all of it the desk's except where marked:**

1. **Its origin:** `PAGE ASK · "PR #150" · a page an agent made`.
2. **What it does and to whom:** `TELLS` and the recipient as the daemon knows it, not as the page calls it: the chat's name or title in quotes, the tail of its id, its folder, the host. Or `HALTS` that chat's turn.
3. **The payload,** in mono, whole: the exact message (the agent's text, or the form's finished template).
4. **The agent's `note`,** dimmed, marked as the page's.
5. **`SEND` or `HALT`, and `CANCEL`.** The focus opens on `CANCEL`.

- **The agent's strings never name the act.** The agent writes the label, the note and the payload. The verbs, the recipient, the confirm's word and the receipt are the desk's.
- **The words of a permission prompt are never used:** no `ALLOW`, `DENY`, `ALLOW ALL`, "permission" or "authorize", here or on a grant strip (§9.5).

**One authorization record, by act.** When something asks, the desk fixes what is being approved. Each act has its own lines, and none borrows another's:

| Act | What the record fixes | Checked at the click by |
|---|---|---|
| **`tell`** | `store` and the host's label · `inc`, the block, its `rev`, the button · the payload's digest · `bind`, `conv`, and the proof (which clause, on which attachment: §4.2) · the daemon life, the attachment, its input gate | The desk |
| **`halt`** | The same, with no payload, and a turn running | The desk |
| **A form's `save`** | `store`, `inc`, the block, its `rev`, the form's schema, the value it replaces | The extension (§2.5). No chat is needed |
| **Delete, restore, remove for good** | `store`, `inc` | The extension |
| **A file grant** | `store`, `inc`, the source, its `def`, `tgt` | The extension, when the grant becomes a lease (§3.7) |
| **`refresh`** | Nothing. It approves nothing | — |

- **A `tell` or a `halt` goes only if every line still holds** at the moment of the click: the page has that incarnation, the block that revision and the button that payload; the chat binding is the same; **the proof holds, made again at the click on the attachment's header as it is then;** the daemon life is the same; the dock still holds that attachment, and its input gate is open (`DESK:sd/live.rs:176-199`). This is the card's rule, a painted binding checked against the settled state (`DESK:sd/deliver.rs:26-36`), with the target added.
- **If anything differs, nothing is sent.** The ask is replaced by `this changed · look again`, and shows what is there now: the new message, or the new recipient. A reconnect while an ask is open does the same (`reconnected · look again`). It never sends the old payload, the new one, or either to another chat, by itself.
- **"Don't ask for this message again"** remembers the durable part: `store`, `inc`, the block, the button, the payload's digest and `bind` (§9.2). The transient part is checked at every press all the same. A halt is never remembered.
- **The receipt** replaces the ask: `sent 01:03`, `queued`, or `couldn't send · RESEND`. These are the card's delivery outcomes, from the same state machine (design §3.5; `cards_spec::memo`).
- **A refusal comes back to its page.** A send in flight is `Target::Page{inc, block, button}`, beside the pane's, the card's and the edit's (`DESK:sd/live.rs:342-354`). Its text never lands in a composer, and never in whichever page has the focus. If its tab was closed, the page says so when it next opens: `not sent 01:03 · RESEND · DISCARD`.
- **Just changed.** A button whose payload an agent's edit changed in the last 600 ms takes no pointer-down, once (`lease.rs`' rule, unchanged).

### 6.6 Who can edit, and what is local

| Who | What |
|---|---|
| A main chat in the page's folder | The page's content, through `cards_page` (§1.9) |
| The user | Pin, close, delete and restore. Approvals and their revocation. The presentation of §2.6. A form's kept values (§2.5). Nothing of what the agent wrote |
| A worker, a chat in another folder | Nothing |

**`pages-local.json`** sits next to `settings.json`, under blockfiles' discipline: one desk process owns it by a lock, a second keeps its changes in memory and says so, reads are bounded, and a file that doesn't parse is set aside (`DESK:sd/blockfiles.rs:1-58`).

- **It is keyed by store, then by incarnation:** `stores.<store>.pages.<inc>`. Never by a page's id, a path or a host's name. So nothing remembered for one machine's page applies to another machine's page of the same id and path, and nothing remembered for a deleted page applies to one made again.
- **Under each incarnation:** the pin, the folds, sorts and dock width, the grants and denials with the text that was shown, the accepted chat `bind`, and the "don't ask again" records.
- **Swept:** an incarnation the store no longer lists, live or in its trash, loses its entry once the index and the deleted pages have both been read and are settled (§7.2, rule 8).
- **Bounded:** at most 256 incarnations and 128 KiB. Past a cap the oldest unpinned page's presentation goes. An approval is never evicted: past the cap a new one is refused, and says so.

### 6.7 Several windows, several desks, the TUI

- **Content agrees everywhere.** There is one store a profile. Two windows and two desks on that profile's daemon read the same page, and a form's kept values with it.
- **Presentation and approvals don't.** Pins, folds, grants and remembered asks are each desk's own.
- **A file is read once,** however many desks watch (§3.5). Telemetry and daemon values are read by each desk process, once for all its windows.
- **A desk that hasn't allowed an outside file** sees the strip, even while another desk's lease keeps it read.
- **The TUI** shows a `cards_page` call as its generic tool panel: the JSON and `ok pr-150 r14 (…)`. There are no pages there. A TUI-only setup keeps `pages` off (§7.4).

### 6.8 The states of a page

One fixed line in the page's head says which, in the desk's words.

| State | When | The line | The page |
|---|---|---|---|
| **At rest** | Otherwise | `r14 · changed 01:02 by 9f3a` | Live |
| **Editing** | Its chat's turn is running and has made a page call | `being edited · r14` | Changes land as §6.4 says |
| **Edit waiting** | A newer revision is held by the lease or an open ask | `1 edit waiting` | As it was, until the lease ends |
| **Held** | The pages lane or the daemon can't be reached | `not connected to avante · as of 01:02:10` | As it last was. Buttons, the chat and the strips are off |
| **Chat changed** | Another chat docked itself (§4.5) | `its chat was changed 01:04 by 7c2e` | The dock shows the target first |
| **No lane** | The host has no pages socket (an older cards, or `pages` off), or the forward is missing | `this host doesn't serve pages` | Only what this desk still holds |
| **Newer** | An unsupported `format` (§1.4) | `made by a newer cards · update synaps-desk` | Not drawn |
| **Damaged** | §1.4 | `this page's file is damaged · DELETE` | Not drawn |
| **Deleted** | §6.4 | `this page was deleted · RESTORE` | Not drawn |

### 6.9 Keys

- `Tab` and `Shift+Tab` walk the page's controls: buttons, form fields, table headers, provenance marks, then the composer.
- `Enter` on a button opens its ask, with the focus on `CANCEL`. `Tab` then `Enter` confirms, so a habit of pressing Enter twice sends nothing. `Esc` closes the ask and gives the focus back to where it was.
- `R` asks for the sources to be read now, when no field has the focus (§3.7).
- **No key here is the authorize card's.** A page tab binds none of them, and its shell (§8.2) takes the prompt's actions and drops them, so they can't travel up to a prompt: a page keeps its place in the app's dispatch tree (`DESK:sd/views.rs:929-931`), which is exactly why this has to be stated. Ctrl/Cmd+Enter does nothing on a page, and `Esc` never denies a prompt (design §5.1). Ctrl+J still visits waiting prompts and cards first.

---

## 7. The wire

Three lanes. Two exist today and are used as they are.

| Lane | Carries | Exists |
|---|---|---|
| **History** | The `cards_page` call and its result, in the session's history | Yes: the cards channel |
| **Pages** | The store, changes to it, the values of files and their health | New: a socket the extension serves, on the telemetry socket's pattern |
| **Session** | The chat, a button's message, a halt | Yes: the daemon's socket, with frames the desk already sends |

### 7.1 The history lane (the cards channel, unchanged)

- **Recognising a page call.** A `tool_use` named `cards_page` or `cards:page` whose result's first line parses as the envelope of §5.3 and names a catalog this desk draws. Anything else is a plain tool row: another name, a refusal, a cut line, an unknown catalog (design §2.2's fail-safe).
- **What it draws.** The chip, or a change line (§6.2). The chip opens the page from the store by the incarnation in the result's `base=`, never by its name alone. If the store has no live page of that incarnation, the chip says `this page was deleted` (with `RESTORE` while it is in the trash). It says so only from a settled index; until then the incarnation is unknown and the chip holds (§7.2, rule 8). It never opens a newer page that took the name, and it never draws the call's input as the page.
- **The digest's job here.** The desk hashes the call's input when the result arrives. If it matches, the change line can say what changed, from the ops. If it doesn't (a hook rewrote the input), the line says only `r14`. Either way `OPEN` shows the stored page, which is the truth. The desk keeps about 200 bytes a call, not its input.
- **It is also a signal.** A bound result tells an attached desk the page moved, a moment before the pages lane does.
- **A late desk** draws the same chips from the same history. A compaction takes them; the pages stay.

### 7.2 The pages lane

**Where it is.** `<base>/run/synaps-pages.sock` for the default daemon and `synaps-pages-<profile>.sock` for a profile's, beside `synaps-telemetry*.sock`. That is the default run folder, the only one `pages/1` serves (§1.3). Each serves its own profile's store (§1.3), and only while its process owns that store.

**The extension's side** follows synaps-dash's rules, one by one (`DASH:README.md:41-68`; `DASH:socket.ts:336-432`):

- mode 0600, in a private directory it checks, bound at a private name under `umask 0177`, then moved into place;
- it serves only while it holds a lock on `<socket>.lock`, opened with no link followed;
- it serves only when §1.3's three checks hold: a daemon on its default roots, **proven by its own `welcome`** to be the extension's parent and to serve that profile. Until that proof it binds nothing. Under a daemon on moved roots, or an in-process `synaps`, it stays dormant and makes no pages. `info`'s `daemon.pid` and `profile` are the proven ones. It serves, and takes a write from the socket or from the tool, only after it holds the store's lock and the check has run, and it takes writes one at a time whichever lane they come by;
- a stale socket is replaced only if the path still names it; another live listener, or anything that isn't a socket, is left alone;
- on stop, the path is removed only if it is still this instance's;
- **and one rule the dash's accept path doesn't have** (`socket.ts:388-405` checks the connection count and relies on the private socket): on each accept it reads the peer's credentials and refuses a peer that isn't this user, before reading a byte. R2a tests it.

**The desk's side** is `telemetry.rs`' client with another name (`DESK:sd/telemetry.rs:89-104`, `:461-489`):

- **Where it looks, in this order and no other:** `--pages-socket PATH`; else, for a daemon proven on this machine (`views::locality`), that run dir's socket; else `$SYNAPS_PAGES_SOCKET`, a launcher's forward. For a local daemon the environment is never read. **For a remote daemon the local run dir is never read:** a missing or broken forward means no pages, never this laptop's own.
- It checks that the server is this user before it sends a byte (`same_user`, as for `daemon.sock`: `DESK:sc/ipc.rs:22-39`).
- It asks `info` first, and uses the socket only if it is `synaps-pages`, speaks protocol 1, and says it serves the daemon this window is attached to (the `Welcome`'s pid and profile). That last check catches a wrong socket. It is a consistency check, not an identity: the identity is `store`.

**The launcher** (`DESK:scripts/synaps-desktop-remote:192-225`) carries the pages socket through its whole life, as it does telemetry's. The sample line of design v1 was not enough:

| Step | Today, for telemetry | Added |
|---|---|---|
| Names | `tsock="$run/synaps-telemetry-$host${profile:+-$profile}.sock"`, with `run` falling back to `/run/user/$(id -u)`; `tremote="$rrun/synaps-telemetry${profile:+-$profile}.sock"` | `psock` and `premote`, built the same way from `synaps-pages`, profile included |
| Before | `rm -f "$sock" "$tsock"` | and `"$psock"` |
| The tunnel | `-L "$sock:$remote" -L "$tsock:$tremote"`, with `StreamLocalBindUnlink` and `StreamLocalBindMask=0177` | `-L "$psock:$premote"` on the same `ssh` |
| Ready | Waits for both local sockets, or fails if the tunnel died | Waits for `$psock` too |
| Cleanup | The trap removes both paths on every exit | and `$psock` |
| The app | `SYNAPS_TELEMETRY_SOCKET="$tsock"` | `SYNAPS_PAGES_SOCKET="$psock"` |

A host with no pages socket fails that forward per connection only, and the desk says so (§6.8), as it does for telemetry.

**Framing** is synaps-telemetry's: one UTF-8 JSON object a line, `{"id","method","params"}` in, `{"id","result"}` or `{"id","error":{"code","message"}}` out, answered in order (`DASH:README.md:80-126`). The error codes are its codes (`bad_request`, `unknown_method`, `bad_params`, `not_found`, `too_large`, `overloaded`, `unavailable`, `internal`), and four more: `stale`, `not_allowed`, `unsupported` and `full`. An error carries one field more where a method says so: `in_ms`, or `committed`.

**Methods.** Every one that touches a page names its `inc`, never only its id.

| Method | Params | Result |
|---|---|---|
| `info` | — | `{service:"synaps-pages", protocol:1, version, store, boot, profile, daemon:{pid}, host, unsynced?, catalogs:["pages/1"], formats:[1], kinds, sources, acts, limits, methods}` |
| `pages.index` | `after?` | `{store, boot, seq, pages:[{id,inc,rev,title,sub,updated_ms,cwd,cwd_given,writer,blocks,sources,sgen,chat:{bind,conv,cwd_given}\|null,state}], gone_n, next?}`. One row a page folder, **in id order (ids compared as bytes), from after `after`,** or from the start without it. A reply holds at most 64 rows, and no more than fit its line (below). It holds at least one while any is left. **`next` is there only when rows are left:** it is the last row's id, and the next request's `after`. `store`, `boot`, `seq` and `gone_n` are in every reply, as they were at that read. `state` is `live`, `unsupported` or `damaged` (§1.4). A row that isn't `live` has its `id`, `inc`, `state` and, when its identity reads, its folder; the rest is null. **An unsupported row whose records name no incarnation has `inc: null`,** and no method can name it (§1.4). **A row is the entry as the check last saw it, its `chat` too: the index reads no file** (§1.4). `sgen` is the page's save count (§2.5). `gone_n` counts the deletion records, markers aside (§1.10). A record being removed is counted and isn't a row of `pages.gone`, so `gone_n` is a number to show and never the length of a walk. An `after` that isn't a page id is `bad_params`; one that no page has now reads on from where it would be. There is no `limit` |
| `pages.gone` | `after?`, `limit` (1 to 64, required) | `{gone:[{id,inc,by,hold,at_ms,until_ms,title,cwd}], next?}`, **newest first: by `(at_ms, inc)`, descending,** so two deletions in one millisecond have an order. At most `limit` rows, and no more than fit the line. At least one while any is left. `next`, there only when rows are left, is the last row's `<at_ms>.<inc>`: the desk sends it back as it came and never builds one. **The reply names no `store`, `boot` or `seq`.** Markers, and records being removed, aren't rows |
| `pages.get` | `inc` | `{ident, page, saved}`: the records (§1.5) and the kept values, **read together, and held to the fingerprint of the page last checked** (§1.4). `not_found`; `unsupported` for a newer format; `unavailable` for a damaged page, for records that aren't the page last checked, for a record that couldn't be read, and for a change that is stored and not yet read back. After each of the last three the feed names the page once a check has read it again, changed or not (§1.4) |
| `pages.resolve` | `inc`, `source` | `{store, boot, inc, source, def, status, target?, tgt?, why?}` (§3.3). `status` is `inside`, `outside` or `unresolvable`. **It opens no file** |
| `pages.watch` | `watch:[{inc,sources:[names]}]`, `grants:[{inc,source,def,tgt}]`, `draws:{catalog,kinds,sources,acts}` | `{leases:[{inc,source,held,lease?,why?,now?:{def,target,tgt}}]}`. It sets this connection's state, replacing what was there. Each grant is resolved again here: `why` is `moved` with `now` when the path leads elsewhere, `changed` when `def` isn't the source's, `gone` when the page isn't that incarnation, or doesn't read as the page last checked (§1.4, §3.7) |
| `pages.wait` | `since:{boot,seq}`, `timeout_ms` (≤ 30,000) | `{boot, seq, reset?, pages:[{id,inc,rev}\|{id,inc,gone:true}], saved:[{inc,form,n}], health:[…]}`, where each `health` entry is §3.6's record for one watched source, with its `inc` and name. An entry's `inc` is null for a row that has none. At most 256 entries; more answers `reset` |
| `pages.source` | `inc`, `source`, `def`, and `lease` for a file outside the folder | `{boot, inc, source, def, tgt?, lease?, vgen, hgen, …health, value?}`. `stale` if `def` isn't the source's now. `not_allowed` if the lease named isn't this connection's current one for that source |
| `pages.refresh` | `inc`, `sources?` | `{due:[names], not:[{source,why}]}`. A due read early, under §3.7's rule |
| `pages.save` | `inc`, `form`, `block_rev`, `schema`, `seen`, `values:{field:value}` | `{n}`. `stale`, with what is current (§2.5) |
| `pages.follow` | `inc`, `bind`, `from`, `to`, `how` (`witnessed` or `successor`) | `{chat}`. `stale` if `inc`, `bind` or `from` isn't the page's now, checked under the owner's lock (§4.2). The desk sends it only from the proof |
| `pages.trash`, `pages.restore`, `pages.purge` | `inc` | The row after it. Each is safe to send twice: a page already in the state asked for answers with its row. **A purge answers `{removed:true}` only once the removal is finished** (§1.10). Committed and not finished, it answers `unavailable` with `committed: true`, and so does a restore in that state (`R2A:lane/methods.rs:478-481`, which had no field for it). Sent again once the fault is gone, each finishes. **Where the check before the write fails** (§1.10), each of the three answers `unavailable`, with `committed: true` only where its own act is the one committed (`deleting`, `restoring`, `purging`). None answers done, `not_found` or `full` from behind a failed check. A purge answers `overloaded` with `in_ms`, a span on the owner's clock, when the cap on places makes it wait (§1.10). The desk shows it as a time, and marks it `about`. **A restore with the store at its 64 pages answers `full`** (§1.10): nothing moved, and the same answer every time until a page is deleted. `info.limits.pages_max` holds the 64, and the desk's line takes it from there |

**One connection a daemon,** carrying everything in order.

- **`wait` is a long poll.** It answers when something changed after `since`, at its timeout, **or when another request arrives on its connection**, which is then answered next. So the desk never needs a second connection to ask for a page while it waits, and replies stay in order.
- **`seq`** counts every change the owner makes or finds: a page written, deleted or restored, a kept value saved, a difference the check found (§1.4), a watched source's `vgen` or `hgen` moved. One process owns the store (§1.3), so every change is counted where it is made. A `since` from another `boot`, older than the last 256 changes (`info.limits.changes_kept`), or ahead of the owner's `seq`, answers at once with `reset: true`.
- **What the feed owes a reader** (R2a.1a for the deleted rows, R2a.1b for the index and for content; Shady, Revision 3.3, P2-1 and P2-2, and Revision 3.4, P2-1). An empty `wait` is the desk's only word that its lists are whole. So the rule is about what the lists answer, not about which call was made: **any difference in what `pages.index` or `pages.gone` would answer is at least one entry, and so is any difference in what a read of a page would answer.** That is a row of the index, by any field; `gone_n`; a deleted row, by any field; and whether a record is a deleted row at all. And it is a live row's fingerprint (§1.4): bytes the check takes that aren't the bytes it took before are an entry `{id, inc, rev}` with every field of the row the same, the `rev` too. An entry at a `rev` the desk holds is therefore no entry to skip (rule 12). **And it is the end of a refusal** (Shady, Revision 3.5, P2; §1.4). A read that was refused and would now be answered differs in what a read answers, though nothing in the store differs from what was last checked. So the check that reads a marked page again counts `{id, inc, rev}` for it with every field of the row and the fingerprint the same: one entry a page however many reads were refused, none while the check still fails, and none for bytes written again as they were with no read refused. Index rows are held by `id`, the index's own key, and deletion records by `inc`, their file's name, so no two can stand for each other. A row that came or differs is `{id, inc, rev}`. A row that left, the incarnation a row had before another took its `id`, and a deletion record that came, differs, stopped being a row or went are each `{id, inc, gone:true}`; a record that went because its page is a row again is that row's entry. A change may be counted twice, and never less than once. It is counted under the owner's lock before the lock is let go, and every read takes that lock, so no reply shows a change with a `seq` from before it. *(At `398c1e2` rows were held by `inc`, and to `rev`, state and `sgen` only; a record, to whether it was a marker: `R2A:cx/page/lane.rs:196-239`.)*
- **After a `reset`** the desk reads the index again from its first request (rule 7 below), sends its watch again, and reads what it shows again. What it had drawn keeps drawing as last good where its lineage is unchanged (§3.6), stepped down until the new read answers. A reply of the old `boot` that arrives late is dropped. A page's `rev` may be lower after a `reset` (§1.4), and never within one `boot`.
- **`watch` is the connection's state,** not a field of each wait. It is what this desk has on screen, the grants its user gave, and what it can draw. A dropped connection unwatches everything, at once.
- **`health` comes with every reply,** the timeout's too: that is the renewal of §3.6. A timeout's reply for a page of four sources is about 500 bytes.
- **A value that didn't change moves no `vgen`,** so a file that is rewritten with the same content wakes nobody for its value.
- **Every reply is bounded by bytes, not by a count of rows.** A folder's path is up to 4,096 bytes, and JSON can write one byte as six. So a count of capped rows bounds nothing: one index row, which holds three paths, can be 75,451 B, and one deleted row 25,240 B (the rows of `R2A:lane/tests/bounds.rs:175-206`, their bytes by arithmetic). `pages.index` and `pages.gone` therefore fill a reply with whole rows up to the reply line's 1 MiB, less the longest envelope and head, and say `next` (`R2A:lane/methods.rs:209-237`). **A row is never cut and a path is never shortened.** A store **at rest** at its caps is at most five replies of index (64 rows) and seven of deleted rows (256), each under 1 MiB, by the same arithmetic. With folders of usual length the index is one reply and 256 deleted rows are four. A `wait` is at most 256 entries.
- **A walk ends where `next` is absent, never at a count.** The lane bounds no walk by a count. The store's caps bound a store at rest: 64 pages by every route the extension offers (§1.8; a restore too, from R2a.1a) and 256 deletion records (§1.10). Only a folder put there by hand passes them, and it is listed. **They don't bound a walk of a store that is changing** (Shady, Revision 3.3, P3-1). A walk is live, so pages deleted behind the cursor and made ahead of it are all read: at the worst folders a reply is 13 rows, and 17 replies pass 221 of them with never more than 64 in the store. The deleted rows can run on the same way when the wall clock steps back and puts new records below the cursor. That is what a walk without a snapshot costs, and rule 9 pays it with a budget.

**Reading the two lists: the desk's contract.** `pages.index` and `pages.gone` are **live keyset walks, not snapshots** (`R2A:lane/methods.rs:247-267`, `:300-316`). The store isn't frozen between two replies. Each reply is true at its own read: its rows and, in the index, its `seq` are read under one lock. A cursor is a key, not a place in a list, so a row that goes, or changes size, shifts nothing, and a page that is there from a walk's start to its end comes once. But a page made behind the cursor is in no later reply, and neither is a deletion newer than the cursor of `pages.gone`. What makes a walk whole is the change feed, read from where the walk began. The rules are numbered because R2b's cases name them.

1. **One position.** On a connection the desk keeps one `(boot, seq)`: where its next `pages.wait` is from. A walk that begins with none (a new connection, or after rule 7) takes it from its **first** reply, the one to `pages.index` without `after`. After that, only a `wait`'s reply without `reset` moves it. A later reply of a walk never sets it, though its `seq` may be higher. A reply of `pages.gone` has nothing to set it with. A walk that begins with a position keeps it: it is no later than that walk's first reply's. **That is so of every walk made again:** its first reply's `seq` is never taken, though it is often higher. Taking it would step over the entries between, and the deleted rows are judged by those (rule 6, W18).
2. **One walk at a time, and no `wait` inside one.** A walk's requests go one after another, each `after` the `next` just received. No `pages.wait` is sent between a walk's first request and its last reply. Other requests may ride between. A `wait` parked when a walk starts answers first (above), and is applied first: every read of the walk comes after it, so the swap stands over whatever it made stale. *(A walk at the worst folders is megabytes. Over a slow forward it can outlast a health renewal of §3.6. R5 sizes that, and this is the rule it would change.)*
3. **One owner a walk.** Every reply of an index walk names the `store` and the `boot` that this connection's `info` named, and a `seq` no lower than the position's. A lower `seq` is rule 7. Another `store` or `boot` is a fault (rule 9): the connection is closed and made again, and `info` is read again (rule 11). To walk again on the same connection would hold every reply to the old `info`, and never end.
4. **Gather, then swap.** A walk's rows are gathered aside: an index row under its `id`, which a walk gives once, and a deleted row under its `inc`. A row is matched to an entry, a tab or a local setting by its `inc`, never by its `id`. **A row whose `inc` is null is matched to nothing** (§1.4): it is listed under its `id`, and has no tab, no setting, no approval and no act, whatever was held for a page of that id before. Two rows of one index that name one `inc` are treated the same way: neither is matched. The gathered rows replace the held list only when a reply comes without `next`, and all at once. Until then, and whenever a walk is dropped, the held list is as it was. So no part of a walk is ever shown or acted on.
5. **Settle from the position.** After the swap the desk sends `pages.wait {since: position, timeout_ms: 0}`, which answers at once. With nothing in `pages`, **the index is settled:** it is the store's index at that reply's `seq`. With entries, each is a reference and never a row: it has no title, no folder and no state. They are taken in order. `{…, gone:true}` removes that incarnation's row if the index holds it, and no row of a newer page that took its `id`. `{…, rev}` adds no row and changes none. An entry whose `inc` is null names no incarnation, and removes nothing. **Any entry in `pages` makes the index stale, and a stale index is walked again.** So a change that a later reply and the wait both report is one row, the walk's. Every later `wait` is read the same way. **Stale is one flag, never a queue.** However many entries a reply holds, one walk answers them. A change that lands while a walk runs isn't heard until that walk's own `wait` (rule 2), and then costs one more walk, not one each: 20 changes during a walk are two walks in all. A whole walk for a change is the choice for R2b. R2b measures it at 64 rows on the real lane and records the figure (E1, below). A method that reads one row is a later optimisation, and only if that figure asks for it.
6. **The deleted rows are walked when something needs them, and only while the index is settled.** What needs them: Ctrl P's deleted rows, a chip's `RESTORE`, the sweep of §6.6. They are let go when nothing does. Rules 2 and 4 hold for the walk, which sends `limit: 64`. Then the same `wait` from the position judges it. An entry `gone:true` (a deletion; a removal for good, at its commit and again at its finish; a record expired or changed), or an entry with `rev` whose `inc` the list holds (a restore), makes the list stale, and it is walked again from its start. With neither, it is settled. Every later `wait` is held to the same test. That is why rule 1 lets no walk move the position: one that jumped to a new walk's first reply would step over the entries this list is judged by. An `inc` can come twice in one walk, when its page was restored and deleted again while the wall clock stepped back. The later row stands.
7. **Starting again.** A `wait` that answers `reset` (another `boot`, more than 256 changes since the position, a position ahead of the owner's), a walk's reply with a lower `seq` (rule 3), and a new connection are one case. The position is dropped, and the `reset` reply's own `seq` isn't taken for one. A walk in hand is dropped. Both lists are stale. The index is walked from its first request, which makes the new position. Held rows of the same store keep drawing as last good until the swap (rule 11). A second start in a row waits as a lost lane does (1 s, doubling to 30 s: §8.3). So a store that outruns its reader costs a walk every 30 s, and never a loop.
8. **Nothing is final before it is settled.** While the index isn't settled, an incarnation it doesn't hold is **unknown**, not deleted, and a chip holds (§7.1). A page is deleted to the desk only by a `gone:true` entry naming its `inc`, or by a settled index that doesn't hold it. The sweep of `pages-local.json` (§6.6) runs only while the index and the deleted rows are both settled.
9. **A walk is bounded by the desk too: by its form, and by a budget.** Each of these is a fault of the lane: a reply with `next` and no row; an index row whose id isn't after the `after` sent, or isn't after the row before it, or a `next` that isn't the last row's id; a deleted row that isn't below the one before it by `(at_ms, inc)`, across replies too, or more rows than `limit`; a line over `info.limits.max_response_bytes`; `too_large`; another `store` or `boot` (rule 3). On a fault the walk is dropped, the connection is closed, and the lane is retried with its back-off. The pages are held (§6.8). **A walk's 17th reply is the desk's budget, and no fault of the lane.** The store's caps make 16 ample for a store at rest: 64 pages by every route (§1.8) are five replies at most, and 256 deletion records (§1.10) seven. They prove nothing of a store that is changing, or of one with folders put there by hand (above). Past the budget the walk is dropped, and no row of it is kept. Its list stays stale and is walked again after rule 7's wait (1 s, doubling to 30 s, and back to none once a walk settles), on the same connection and from the position held. So a store that churns faster than it can be read costs one bounded walk each 30 s, shows its last settled list meanwhile, and is swept of nothing (rule 8).
10. **A row's act answers for itself.** `pages.trash`, `pages.restore` and `pages.purge` name an `inc`, and are safe on a stale row. `not_found` for a row the desk listed makes that list stale, and so does a purge's `not_allowed` (its page is live again). A restore's `full` makes nothing stale: the row is right, and the store has no room (§1.10). **`unavailable` with `committed: true` is neither done nor undone** (§1.10): a purge whose files or marker aren't done yet, a restore whose page isn't back yet, or a delete whose folder hasn't moved yet. It is every repeat's answer too, while the fault lasts. The desk says `not finished` where the act was asked, with the lane's message, never `removed` or `restored`, and sends nothing again by itself. A row leaves or stays by the feed's entries, as any row does, and never by this answer. **`unavailable` without `committed` says only that this request did nothing** (§1.10, A3): the store couldn't be checked before the write. It makes nothing stale. The desk shows the lane's message where the act was asked, and sends nothing again by itself.
11. **Everything read is one connection's, and one store's** (Shady, Revision 3.3, P3-2). The desk numbers its connections, and each begins with `info`. The position, a walk's gathered rows, every request in flight and every answer not yet applied carry that number and that `info`'s `store`. When a connection ends, a walk in hand goes with it, whichever list it was of, and an answer of it that turns up later is dropped unread: it makes no position, swaps no list, settles nothing and starts no sweep. The next connection is rule 7, from its own `info`. **Where that names the same `store`,** the held rows keep drawing as last good and both lists are stale: nothing is swept, and nothing is said to be deleted, until they settle (rule 8). **Where it names another,** nothing held is that store's. Both lists, and every act offered on their rows, are let go before the first walk, and the local settings are the new store's own (§6.6). Last good is for looking at, on the store it came from. It is never leave to act on another.
12. **A page read is held to what was asked** (Shady, Revision 3.3, P2-3). A `pages.get` reply is published whole or not at all, and only if its `ident.inc` is the `inc` asked for, its page names that identity's `id`, `inc` and `owner`, its kept values, if there are any, name that `inc`, and its `rev` isn't below the one published for that `inc` under this `boot` (§1.4). The lane refuses the rest itself from R2a.1b (§1.4), and the desk doesn't rest on that. A reply that fails, or `unavailable`, publishes nothing: the page is held (§6.8). It is asked for again when the feed next names its `inc`, or on a new connection, and never in a loop. **The lane owes that entry** (Shady, Revision 3.5, P2; §1.4): an `unavailable` for a page the owner holds live is followed by an entry for it on the same connection, once a check has read its records again, whether anything of it differs or not, and by none while that check still fails. So a held page waits on the feed alone. The desk sets no timer for it, asks for nothing meanwhile, and makes no connection for it. A grant's look is the same read (§1.4): a grant that `pages.watch` answered `gone`, for a page the settled index still holds live under that `inc`, is presented again with the watch at that entry. No timer presents it (R5). **An entry is a reason to read whatever `rev` it carries** (Shady, Revision 3.4, P2-1): one at the `rev` held is a save, a change behind the owner, or the end of a refusal (§1.4), and its reply is published like any other, to be compared by content and not by `rev` (§6.4). A row that turns `damaged` under an `inc` already published is §6.8's damaged page, and nothing of a lower `rev` takes the place of what was held.

**R2b's cases for it.** Each runs the desk's client against a model of the lane in the desk's own tests: pages in a map ordered by id, deletion records ordered by `(at_ms, inc)`, a feed of the last 256 changes, a wall clock the test sets, and a reply limit the test lowers so that two replies need no megabyte (cards' own tests do the same: `R2A:lane/tests/bounds.rs:216`). For W27 to W29 it also has a check the test passes or fails, and §1.4's mark. The test makes its writes between two replies. The model's two cursor tests are the lane's: `id > after`, and `(at_ms, inc)` below the cursor (`R2A:lane/methods.rs:252`, `:305`). It is a model and not the lane, which is what E1 is for (below). Its feed counts as the lane's must from R2a.1a and R2a.1b (above). Whether the lane's does is their gates' (§10) and E1's, and no case here shows it: a model of a whole feed passes while a real one drops a change. So that a test can act between two replies, the client can be stepped one reply at a time, on both.

| Case | Between the replies | Must hold | Rules |
|---|---|---|---|
| **W1** | An index in two replies. After the first, a page is made whose id sorts before the cursor | The settled index holds it. **The same test fails a client that waits from the last reply's `seq`** | 1, 5 |
| **W2** | After the first reply: the cursor's page is deleted and its id made again; a page already gathered is deleted; a page after the cursor is changed | The walk goes on from the same `next`. Settled: the id's new incarnation, with nothing held for the old one; the deleted page absent; the changed page once, at its new `rev` | 4, 5 |
| **W3** | In the middle of a walk: a reply of a lower `seq`. Apart from that: one of another `boot`, and one of another `store` | The gathered rows are dropped, and the held index is untouched. A lower `seq`: a new walk on the same connection makes a new position. Another `boot` or `store`: the connection is closed and `info` is read again, and no request is sent again under the old one, counted | 3, 7, 9, 11 |
| **W4** | 256 changes between the position and the `wait`; then 257 | 256 are applied, with no new start. 257 answer `reset`: a new start, and the held rows stay as last good | 5, 7 |
| **W5** | A `reset` after every walk | The second start waits. Requests are counted: no loop | 7 |
| **W6** | Deleted rows in two replies. After the first, a live page is deleted | The list is stale, is walked again, and holds that page when settled | 6 |
| **W7** | After the first reply, the cursor's record is removed for good. Apart from that: two records of one `at_ms`, one each side of a reply's end | The walk goes on, and every other row comes once; the removed one is absent when settled. Both of the pair come, once each | 6, 9 |
| **W8** | A gathered row's page is restored, then deleted again with the wall clock stepped back, so its `inc` comes twice | One row for the `inc`, the later. The list is stale, then settled | 6 |
| **W9** | A page is edited while the deleted rows are settled | The index is walked again. The deleted rows aren't, and stay settled | 1, 6 |
| **W10** | Every step of W1 to W8 before its list is settled | An incarnation the list doesn't hold reads unknown, never deleted, and "both settled" is false. R3's sweep is held to the same steps, with a pin on the page concerned | 8 |
| **W11** | 64 index rows whose three folders are each 4,095 bytes of `\u0001`, and 256 deleted rows of the same, at the real limit, **with the store at rest** | Every row once and every path equal byte for byte: the index in five replies at most, the deleted rows in seven. Then a walk made to run to 17 replies is over the budget: dropped whole, and no fault | 4, 9 |
| **W12** | A reply with `next` and no row; a `next` that doesn't move; ids out of order; `too_large` | Each drops the walk and the connection, and the lane is retried with its back-off. Requests are counted | 9 |
| **W13** | A `wait` is parked when a walk starts, and a page changes during the walk | The `wait` is answered and applied first. No `wait` is sent before the walk's last reply | 2 |
| **W14** | `gone_n` above the rows listed; a restore of a row that is being removed | The walk ends where `next` is absent. The restore's `not_found` makes the list stale | 10 |
| **W15** | 20 pages change during one walk, and none after it | That walk's `wait` reports all 20. One more walk follows, and no third: two walks, counted | 2, 5 |
| **W16** | `pages.restore` answers `full` | The client gives it as its own typed answer, with `info.limits.pages_max`. The row stays in the deleted rows, and that list isn't made stale. Nothing is sent again by itself. After a page is deleted the same restore goes | 10 |
| **W17** | W11's index at the real limit, and ordinary writes between its replies: pages already gathered are deleted and new ids made ahead of the cursor, with never more than 64 in the store, until a 17th reply | The walk is dropped whole, with no fault and no close. The held index is as it was, nothing is settled and nothing is swept. It is walked again after rule 7's wait, on the same connection, counted. Once the writes stop, the next walk settles | 8, 9 |
| **W18** | Both lists are settled. A page is edited, and the index is walked again for it. Before that walk's first reply another page is deleted, so the reply's `seq` is past both changes | The position stays the `wait`'s, not that reply's. The next `wait` reports the deletion, and the deleted rows are walked again and hold it. **The same test fails a client that takes the first reply of a walk made again for its position** | 1, 5, 6 |
| **W19** | The connection drops in the middle of an index walk and is made again to the same owner. Then the old connection's next walk reply, and an old `wait`'s reply, are handed to the client | Both are dropped unread: no position, no swap, nothing settled, no sweep. The new connection's first reply makes the position, and the held rows drew as last good throughout | 7, 11 |
| **W20** | The next connection's `info` names another `store` | The held index, the deleted rows and every act on them are let go before the first walk. No row of the old store shows or can be acted on, and its local settings aren't read for the new one. Nothing is swept under either until the new store's lists settle | 8, 11 |
| **W21** | The connection drops between two replies of a deleted-rows walk | The gathered rows are dropped. The held list is as it was, and stale. No sweep. On the next connection the index is walked first, and then the deleted rows from their start | 6, 8, 11 |
| **W22** | `pages.purge` answers `unavailable` with `committed: true`, and the feed names that `inc` with `gone: true`. Then, each apart: the purge sent again by the test with the fault still there; a restore of that row answered `unavailable` with no `committed`; the purge sent again with the fault gone | The client gives the first as its own typed answer: not removed, and not nothing changed. The deleted rows are stale by the entry, and don't hold the row once walked again. Nothing is sent again by itself. The repeat gives the same typed answer, and no entry comes. The restore's answer is given as not done: nothing is stale, and it is neither `not_found` nor restored. The last answers `{removed:true}`, and the feed names the `inc` once more | 6, 10 |
| **W23** | Two rows with `inc: null`. Then a third that sorts before both comes, and one is replaced by a page with an `inc`. Apart from that: two rows that name one `inc` | Each null row is listed under its `id`, and is matched to no tab, setting, approval or act. The page that took an id inherits nothing held for it. Each change is one more walk, and every row is there after it. The two rows of one `inc` are matched to nothing | 4, 5 |
| **W24** | `pages.get` answers an `ident` that isn't the `inc` asked for; a page that isn't that identity's; kept values of another incarnation; `unavailable`; and `unavailable` for a change stored and not yet read back | Nothing of the reply is published, and the page is held. It is asked for again only when the feed names its `inc` or on a new connection: requests are counted | 12 |
| **W25** | The client holds a page at r7. An entry `{id, inc, rev: 7}` comes, and the index walked again gives its row equal to the held one, field for field. The page's content differs: a block's text, and a kept value | The page is read again, once, and the reply is published though its `rev` is the one held, with the new text and the new value in it. **The same test fails a client that skips an entry, or drops a reply, at a `rev` it holds** | 5, 12 |
| **W26** | The client has published a page at r7. The feed names it, and the index walked again gives its row `damaged`, with the same `inc`. Apart from that: a `pages.get` reply for that `inc` at r4, under the same `boot`. Then the row is live again at r7; and, on a new `boot`, live at r4 | The row is given as `damaged`, and no act but a damaged page's is offered. The r4 reply publishes nothing, and isn't asked for again in a loop: requests are counted. Live again at r7, the page is read and published. Under the new `boot`, r4 is taken | 7, 12 |
| **W27** | The client reads a page whose row is live at r7, and the model answers `unavailable`: its files aren't the page last checked. The test puts them back as they were, and the model's check passes | One entry `{id, inc, rev: 7}` comes on the same connection. The index walked again gives the row equal to the held one, field for field. The page is read once and published, and it is no longer held. Before the entry the client sent nothing for the page, and it made no connection: requests and connections are counted. **The same test fails a client that asks again only when a row or a `rev` differs** | 5, 12 |
| **W28** | The model answers `unavailable`: a record couldn't be read, with every byte as it was. Its check fails three times running, and then passes | While the check fails no entry comes, and the client sends no `pages.get`, no walk and no connection for the page. Its parked `wait` times out and is sent again, and that is all. After the check that passes: one entry, one walk, one read, and the page is published | 5, 12 |
| **W29** | An entry names a page the client has published at r7, and the read that follows is `unavailable`. A check passes, and the read after its entry is `unavailable` again: the fault is back. Then a check passes with the fault gone | What was published stays as last good while the page is held. Each entry is one read and no more, and nothing is sent between them: requests are counted. The last read is published, at r7, with the content it had | 12 |

**E1: one case on the real lane.** It runs the desk's client against the `cards-ext` binary itself, built from the commit the desk's `cards-spec` pin names. It follows R2a's `pinned_daemon` (`R2A:crates/cards-ext/tests/pages_daemon/unix.rs:38-48`, `:1003-1077`):

- **The binary is named by an environment variable,** `DESK_PINNED_CARDS_EXT`. Without it the case is reported as skipped, by its name and the reason, and isn't counted as passed. CI may run without it, as cards' CI runs without `CARDS_PINNED_DAEMON`. With it, the log names the binary's SHA-256 and `info`'s `version`, and the PR names the cards commit it was built from.
- **The test plays the daemon and the host,** as cards' harness does (`R2A:crates/cards-ext/tests/pages_daemon.rs:7-14`): a home of its own, the registration record and the `welcome` on the default roots, `cards-ext` as its child in the host's cleared environment with `pages` on, and `initialize` and `tool.call` on its stdio.
- **The store:** 63 page folders. 61 are pages made through the tool, from four chats (a chat's rate is 20 a minute, §5.5), in a real folder whose path is as long as the system takes, of `\u0001`s. Two are put there by hand (below). On Linux that is three replies of index at the real limit, by arithmetic. *(Where paths are shorter the index may be one reply. The case then says so, and its writes fall between that reply and the `wait`.)*
- **The run:** the client walks. After its first reply the test makes a 64th page through the tool, its id sorting before the cursor, and through a second connection deletes a page the walk has already gathered (`pages.trash`). The client finishes the walk and settles.
- **Must hold:** its index is, row for row, what a new connection reads once the store is at rest. The page made is in it and the page deleted isn't. Its position is that read's `seq`, and its next `wait` parks.
- **The producer's side, once.** Before the start the test puts two unsupported folders in the store, whose records name no incarnation: both are rows with `inc: null`. After that run the test adds a third whose id sorts before both, and changes a page through the tool so that the check finds it. The client's settled index holds all three. Before that change through the tool, the test also writes another page's `page.json` again by hand, with one block's text changed and its `rev` kept: the client's `wait` names that page too, and its next read of it answers the new text. *(The faults R2a.1a's and R2a.1b's gates inject have no place in a real binary. These are the cases of theirs that need none.)*
- **Recovery, on the one connection** (Shady, Revision 3.5, P2). Last, the test takes every permission off one page's `page.json`, and asks the client for that page: the read is `unavailable`. It leaves the mode off for 12 s, which is two of the keeper's ticks (`R2A:cx/page.rs:84`), then gives it back, with no byte of the file touched. **Must hold:** while the mode is off, no entry names the page, and the client sends nothing for it. Once it is back, one entry names it, at its `rev` and with its row as it was, and the client reads the page once and publishes it. All of it is on the connection the run began on: connections and requests are counted. *(A mode is the one read fault that needs no hook. It stops nothing for root: run as root, this step is reported as skipped, by its name, and isn't counted as passed. Files put back to the same bytes are W27's and R2a.1b's, where the test runs the check: here a tick could fall between the two writes.)*
- **The same harness takes rule 5's measure:** a walk at 64 rows, in a folder of usual length and in that one: the replies, their bytes, the time from the first request to settled, and what the desk holds after. The figures go in R2b's PR, and §8.4's index row takes them.

**Limits and backpressure,** with the dash's meanings (`DASH:socket.ts:33-54`), in `info.limits`:

| Limit | Value | Past it |
|---|---|---|
| A request line | 64 KiB | `too_large` |
| A reply line | 1 MiB | `pages.index` and `pages.gone` page under it by bytes. The other methods' caps keep under it. A reply that would be over it is answered `too_large` instead (`R2A:lane/conn.rs:250-257`), which the desk takes for a fault (rule 9) |
| Requests read and not yet answered, a connection | 16, or 256 KiB | The server stops reading that connection until it catches up |
| Bytes read and not answered, a connection | 1 MiB | `overloaded` |
| Connections | 8 | `overloaded`, and closed |
| A connection with work and no progress, a reader that doesn't read its replies included | 30 s | Closed. A parked `wait` is excepted up to its timeout |
| File reads queued | 16, and one a source | A newer request for a source replaces the queued one |
| Path resolutions (`pages.resolve`, and a grant becoming a lease) | On the two reader threads, 2 s each (§3.3) | `unresolvable`, `timed out` |

**Versioning.** New methods, optional params and result fields keep protocol 1. A change an existing desk could misread bumps it (`DASH:README.md:176-185`'s rule). **Paging the index was such a change:** a desk that took one reply for the whole index would misread it. It kept protocol 1 only because no desk had read the lane when it landed (cards #21). R2a.1a's and R2a.1b's changes are of that kind too (a purge has an answer that is neither done nor refused, and an index row's `inc` can be null), and keep protocol 1 for the same reason: R2b is the first reader, and its pin is R2a.1b. From R2b on, a change of that kind bumps it.

**Platforms.** Unix only, as the telemetry socket is (`DESK:sd/telemetry.rs:93-97`). A Windows desk has no pages until it has a telemetry channel.

### 7.3 The session lane

**A button's or a form's message** is built and parsed by `cards_spec::page::message`:

```
[page pr-150 r14 acts.round] Ask shady for another round on the current head.
```
```
[page b2-war-room r31 throttle.submit] Throttle to 3 workers.
{"fields":{"n":"3","why":"the db is hot"}}
```

- **Line 1:** the page, the revision the user was looking at, the block and the button, then the text. At most 600 characters. The revision lets the agent tell a press on an old page.
- **Line 2,** a form's only: its values, at most 4 KiB.
- **It is a user message,** with a typed message's authority and no more (design §5.1). It goes as the composer's would: a `Steer` while the chat is busy, a `Submit` when idle, **on the dock's own attachment** (`client.on(seq)`), the one the authorization record names (§6.5). Its delivery is the card memo's state machine, in a memo of the page's own, keyed by store and incarnation (design §3.4–§3.5): never re-sent by the desk, `RESEND` by a person.
- **Only a genuine outer user message is one.** An assistant paragraph, a tool result, an `<event>` or a summary that looks like it isn't (design §2.3; blocks §7). The desk draws it as one receipt line in the transcript and the dock.

**A halt** is `SessionCommand::Cancel`, on the same attachment.

**Nothing else is sent for a page.** No `EngineCommand` on a page's behalf, and no `PluginCommand`, for which the desk has no frame today and gains none (C4).

### 7.4 Versions and older pieces

**Capabilities.** `pages/1` names the grammar. What a build implements of it is said in lists, on both sides, so the slices of §10 can ship one at a time without lying:

| Who | Says | So |
|---|---|---|
| The extension, in `info` | `kinds`, `sources`, `acts` it implements | A newer desk draws what is there |
| The extension, in its tool | A schema and description cut to those lists | The model is never offered what isn't built, and a call for it is refused with what is (§5.3) |
| The desk, in `pages.watch` | `draws`: the kinds it draws, the sources it reads, the acts it offers | The tool's result says when no connected desk draws what a call used (§5.3) |

| The setup | The agent sees | The transcript | Pages |
|---|---|---|---|
| `pages` off (the default) | No `cards_page` | — | — |
| On, a desk from before the first slice | `cards_page` | Plain tool rows, which fold in runs (`DESK:sd/turns.rs:31`). Harmless, and noisy | None. The store fills unseen, and the tool says `No desk is showing pages now` |
| On, a new desk, no pages socket reachable | The same | Chips, whose `OPEN` says the host doesn't serve pages | Only what the desk still holds |
| On, a desk that draws fewer kinds than the extension makes | The same, and the result says what no desk draws | Chips | Live, with a placeholder for each kind it doesn't draw |
| On, a new desk, the lane up | The same | Chips | Live |
| The TUI, or a Digest client | The same | Its generic tool panel | None |

- **A TUI-only user** keeps `pages` off: every call would cost tokens they never see drawn. The README says so, as it does for blocks (blocks §5.5).
- **A newer catalog.** `extension.cards.pages_catalog` (default `1`) is the highest the extension offers. A result names the lowest catalog its call is in (cards #15's rule for `blocks/2`). The desk draws only the catalogs it knows.

### 7.5 What was considered and not chosen

| Alternative | Why not |
|---|---|
| **The page folded from history,** as the board is | It dies at a compaction, and a page's tab would have to attach its owner's whole history to draw (C1) |
| **The desk reads `~/.synaps-cli/pages/` itself** | The files are on another machine in a remote launch (C2). Two code paths, local and remote, for one feature |
| **The launcher's `--read`** (one ssh a read) | It takes two reads, each narrowed on the host and refused past its whitelist by design (`DESK:scripts/synaps-desktop-remote:11-27`). It can't push |
| **`PluginCommand` as the transport** | It needs an attached session with input ownership, runs inline on that session's actor, and can't push. C4 is the larger reason to stay away from it |
| **`pages.*` methods on synaps-dash's socket** | Decided against (Haseeb's answer 1). The writer, the validator and the owner stay in one plugin and one language, and the dash stays telemetry. One more forward is the cheaper cost |
| **`widget.*` frames** from the extension | The daemon routes them to a live session, or to every live session (`CLI:docs/extensions/session-id.md:59-63`). The desk's client has no frame for them, a page isn't a session's, and whether a late client gets them again is *(unverified)* |
| **The `on_compaction` hook,** to follow a chat's lineage in the extension | It needs `privacy.llm_content` (`CLI:docs/extensions/hooks.md:39`). Cards holds `tools.register` only, and stays that way |
| **A webview** | GPUI isn't a browser. A web engine is a second renderer and a second process tree. And HTML from an agent is scripts, links and remote loads, each of which §9 forbids |

---

## 8. Performance budget

A frame at 144 Hz is 6.94 ms. Every number below is a budget to hold, not a measurement: nothing was built. The mock's meter counts its own paints in a browser (`mock/NOTES.md`), and is evidence for none of them.

### 8.1 Frames

**What is counted, each apart.** These are different amounts of work, and no rule below treats one as another:

| Word | Is |
|---|---|
| **notify** | An entity asks to be drawn |
| **render** | A view's `render` runs. For a cached view this is a cache miss, and it always comes with one layout of that view's own elements (`layout_as_root`) and their prepaint (`GPUI:src/view.rs:570-580`) |
| **reuse** | A cached view isn't rendered. Its last frame's hitboxes, dispatch nodes and painted primitives are copied into this frame (`GPUI:src/window.rs:4244-4290`, `:4310`). No element is built, nothing is laid out, no text is shaped. Its cost follows the count of what is copied |
| **shell work** | The render of the page's shell (§8.2): slots and nothing else |
| **geometry** | The grid's arithmetic, from spans and structural heights to rectangles. It runs for an edit, a fold or a resize, and never for a value |
| **animation request** | `request_animation_frame` |
| **frame time** | The whole window's draw, at p50 and p99 |
| **allocation** | On the UI thread |

**A static grid** is a page on screen with no edit landing, no source changing its value or what its health draws, the pointer still, no ask or list open, and its dock idle with the composer unfocused. This is what "at rest" means below. A focused composer blinks its caret, and a busy chat streams: both are the dock's, as in a session's tab.

The budgets are for the topology of §8.2. Where Plan B changes one, §8.2 says how.

| # | Rule | Budget |
|---|---|---|
| F1 | **A static grid asks for nothing.** No ticker, no spinner, no age in seconds. The head shows a clock time, not an age | In 60 s, with the three example pages on screen and their sources live and unchanged: 0 notifies, 0 renders and 0 animation requests from the shell, the head, the blocks and the dock. Health renewals arrive meanwhile (§3.6) and draw nothing |
| F2 | **A changed value renders its own blocks and the page's empty shell,** and no other content | For one changed source: 1 render for each block with a slot whose value or drawn health changed, and 1 render of the shell (at most 0.10 ms, no text, no content). Every other block, the head and the dock: 0 renders, and a reuse each |
| F3 | **A bound value never moves the layout.** A bound block's height doesn't depend on its value: tiles and a status are fixed, a list, table and log have `rows`, a chart has `h`, and a bound `markdown` takes `rows` | No geometry for a value: every slot's rectangle is the same before and after |
| F4 | **Values land on a grid of time.** A page applies its sources' new values at most once in 500 ms, all together | At most 2 draws a second a block from bindings, whatever the daemon sends |
| F5 | **The work is off the UI thread:** the socket, the JSON, the selectors, the fitting, the number formats and a table's sort. The UI thread swaps in finished strings and number arrays | At most 0.2 ms on the UI thread to apply a page's values, and no allocation there |
| F6 | **A whole page draws inside a frame,** on first show and on a resize | At most 4 ms for the page's own draw: 24 blocks at 1440 × 900 on the reference machine. At most 0.5 ms for one block again. This is the page alone and proves nothing about the window: see F13 |
| F7 | **Lists are virtual.** A list, a table, a log and the dock's tail draw the rows shown | At most 24 rows a block |
| F8 | **A chart is quads.** A column narrower than 2 px is merged with its neighbour | At most 2,000 quads a chart, and at most 12,000 primitives for a page on screen, which is what a reuse copies |
| F9 | **A stream elsewhere costs a page no render** | 0 renders of any page view, the shell included, for 30 s of stream in another pane. Each of those frames reuses the page once: at most 0.25 ms for the dense page. A stream in the page's own dock: the dock and the shell render, the head and the blocks are reused |
| F10 | **An agent's edit** is one geometry pass and one shell render, then the mark on the blocks that changed | Full: frames on those blocks and the shell, for at most 480 ms. Reduced: 2 draws a changed block (lit, then cut), 1 timer wake, 0 animation requests. Off: 1 draw |
| F11 | **Scrolling the grid** renders the blocks in view at their new places. A block's place is in its cache key (`GPUI:src/view.rs:552-558`), so a moved block is a render, not a reuse | The window's frame at most 6.94 ms at p99 on the war room page |
| F12 | **Troubled blocks** draw once a minute for their age, on one timer for the page, armed only while one is on screen | 1 render a minute a troubled block, and the shell's |
| F13 | **The window fits a frame,** not only the page | Whole-frame p99 at most 6.94 ms in every composite case of §8.5. **This is the gate that decides** |
| F14 | **Health that changes without a value** draws what it must and no more | A source that fails, then succeeds with the same bytes: 1 render a bound block each way, the shell's with it, no geometry, and no value fetched. Ten identical successes: 0 notifies |

### 8.2 How a block is kept apart

**What GPUI does.** Five facts, each read in the pinned source:

1. **A cached view that renders draws every cached view inside it afresh.** It sets `window.refreshing` while it renders, and the cache check fails under it (`GPUI:src/view.rs:552-580`). The desk says the same of its panes (`DESK:sd/views.rs:918-926`).
2. **A deferred draw escapes that.** It is prepainted from the window's root, after the tree, with `refreshing` as the root left it, so a cached view drawn deferred keeps its cache unless it was itself notified. Deferred draws nest: one may defer others, in rounds (`GPUI:src/window.rs:4104-4181`). This is the desk's `Apart` (`DESK:sd/views.rs:918-941`).
3. **A notify marks every ancestor view dirty.** `mark_view_dirty` walks the dispatch tree upward from the notified view (`GPUI:src/window.rs:2479-2490`), and a deferred draw keeps its place in that tree: `defer_draw` records the node it was deferred from (`:4753-4775`). It has to: a reused ancestor carries its deferred draws over as they were, without asking any of them (`:4275-4290`), so a dirty view under a clean ancestor would never be drawn.
4. **So "nothing but the block" can't be had.** Deferral keeps a view's *siblings and children* out of a draw. It doesn't keep its *ancestors* out. Design v2's gate asked for 0 work in the frame around a block, and that was wrong (Shady R2-P2-3).
5. **The pointer follows prepaint order, and paint doesn't.** Deferred draws are prepainted in rounds: what the tree deferred is round one, what round one deferred is round two, and each round is sorted by priority (`GPUI:src/window.rs:4118-4131`; ten rounds at most, and an eleventh panics, `:4124-4125`). They are painted in one pass, all of them sorted by priority (`:4184-4230`). A hitbox is added when its element is prepainted (`:5545-5559`), and a hit test walks the hitboxes backwards from the last one added, stopping at one that blocks (`:1169-1190`). So a block prepainted in round two is reached *before* a menu prepainted in round one, though it is painted under it. `Masked` clips a hitbox to its place and doesn't reorder it. Raising a priority changes what is seen, not what is reached (Shady R3-P2-3).

**The topology.** What stands above a block is made as small as it can be, and its work is counted as its own thing:

```
AppView                          draws in every window frame, as it does today for a pane
└ the pane's slot
  └ apart → SHELL (a view)       the page's key context and focus scope. Its elements: slots. No text, no content
      ├ apart → HEAD (a view)    the two zones and the state line (§6.1)
      ├ the grid's scroll area   one empty slot a block, sized by geometry
      │   └ apart → BLOCK i      its header and body. One view a block
      └ apart → DOCK (a view)    the chat (§4.1)
```

| View | Draws | Is notified when |
|---|---|---|
| **The shell** | At most 64 elements: the head's slot, the scroll area, a slot a block, the dock's slot. Sizes come from geometry, which is worked out off the UI thread and kept | Geometry changes (an edit, a resize, a fold, a scroll). And, by fact 3, whenever anything inside it is notified |
| **The head** | The two zones and the state line | Its own text changes: a new revision, a state |
| **Each block** | Its header and body | A slot's fitted value or drawn health changes, or its own fold or sort |
| **The dock** | The chat | Its session's events, as a pane |

**What each event costs:**

| Event | Renders | Reused |
|---|---|---|
| A value lands on block *i* | Block *i*, the shell, and the AppView's frame | The head, the dock, every other block |
| The dock streams | The dock, the shell, the AppView's frame | The head, every block |
| The head's line changes | The head, the shell, the AppView's frame | The dock, every block |
| A neighbour pane streams, the rail moves | The AppView's frame and whatever was notified | **The whole page, once:** the shell's cache holds, and its nested draws are carried with it (fact 3's last clause) |
| An edit, a resize, a fold | The shell, and each block whose content or rectangle changed | Each block whose content, rectangle and clip are the same |
| A scroll | The shell and every block in view (F11) | The head, the dock |

- **A value notifies blocks only.** The shell's render follows from GPUI, not from the page's code. That is why the shell holds no text and no content, and why the head carries no count that moves with values (§6.1).
- **The AppView's frame is not a page's cost.** A pane's notify draws it today. The gate checks that a page adds almost nothing to it (I5).
- **Overlays are their block's, and a round later.** An ask, a grant strip and a provenance list belong to the block that owns them and are deferred from it. So each is prepainted after every block and painted over them: above a sibling block for the eye and for the pointer alike. One drawn among its block's own elements would lie under the next block's hitboxes. They paint under every menu, the picker and the palette, as a pane itself does (`DESK:sd/views.rs:933-937`).
- **The round rule** (from fact 5): **whatever the app draws over a pane is prepainted in a later round than everything a page draws.** A page uses three rounds: the shell; the head, the blocks and the dock; a block's overlay. So each menu, the picker, the palette, the drop layer and the side panels' grabs (`over_panes`) goes through one helper that defers it past the page's last round, by nesting, at the priority it has today (`DESK:sd/beat.rs:106-126`), so what is seen doesn't change. That reschedules surfaces main already has. R3's PR lists each with the round it lands in, and I8 says whether the rule holds. **If it can't hold without disturbing those surfaces, or it turns into a renovation of main's scheduling, Plan B is the topology:** its page is one round deep, as a pane is today, and within a round the priority order is the pointer's order too.
- **The inventory is every deferred draw the desk has, not a list of examples** (Shady, Round 3.1). At the pinned commit that is nineteen `deferred(` sites in ten files (`DESK:sd/`: `app`, `beat`, `choice`, `chrome`, `motion`, `oplog`, `palette`, `tray`, `views`, `wtabs`) and one direct `defer_draw`, the pane's own `Apart` (`sd/views.rs:1073`), at the eight priorities of `beat::z` (`sd/beat.rs:106-126`): the usage port and a rail row's lead; the beat layer; the drop preview, the panels' and dividers' grabs and the settle pass; the model picker and its scrollbar; the gear menu and the rail's readout card; the context menus (a pane's, the tab strip's, the window tabs', the tray's, a choice's) and the hover cards; the palette and the op log; the window's own link-lost line and its tracer. R3's PR carries the table: each site, its priority, the round it is in today, the round it lands in, and what it may nest. A test fails when a `deferred` or a `defer_draw` is added that doesn't go through the helper.
- **Overlays keep their order among themselves.** "Later than the page" isn't enough: two overlays in different rounds are reached in round order, whatever their priorities. So the helper moves every overlay **by the same number of rounds, in every window,** with a page open or without. What shares a round today shares one after, where priority is the pointer's order as well as the eye's. What nests inside an overlay today (a choice inside a menu, a menu from the dock) stays as many rounds behind its parent as it is now. The table states the deepest nest. With the page's three rounds it has to stay under GPUI's ten (fact 5), and a test holds it there.
- **Clipped for the pointer too.** A block scrolled out of the grid takes no click, hover or wheel, as a pane's hidden share doesn't (`Masked`, `views.rs:939-941`).
- **Motion asks for its own view's frame.** A glow asks for the next frame of its block, as a pane's motion asks for the pane's (`views.rs:894-908`).
- **Focus and keys go through the shell,** which is every block's ancestor in the dispatch tree. §6.9's rule about the prompt's keys is the shell's.

**The gate** (R3's first, before any block kind is built on it). A page of 24 blocks at their caps, a head and a dock, with a counter in every view's `render` and a timer around the shell's:

| # | Drive | Passes when |
|---|---|---|
| I1 | **Block to shell.** One value lands on block *i*, 100 times | Renders: block *i* 100, the shell 100, the head 0, the dock 0, every other block 0 |
| I2 | **Dock to shell.** The dock streams for 30 s | Renders: the dock and the shell once a streamed frame; the head 0; every block 0 |
| I3 | **Head to shell.** The state line changes 100 times | Renders: the head 100, the shell 100, the dock 0, every block 0 |
| I4 | **Outside in.** A neighbour pane streams for 30 s | Renders of every page view, the shell included: 0 |
| I5 | **Ancestor work, measured apart.** In I1 to I3 | The shell's render, layout and prepaint together: at most 0.10 ms at p99, with at most 64 elements and no text shaped. The AppView's own render with a page in the pane is within 0.05 ms of the same window with Usage there |
| I6 | **Reuse, measured apart.** In I4 | Reusing the dense page: at most 0.25 ms a frame (F9) |
| I7 | **Order and reach** | Blocks paint over the shell; overlays over blocks and under menus, the picker and the palette; a block scrolled out takes no pointer; `Tab` crosses blocks; a prompt's keys stop at the shell |
| I8 | **Reach under an overlay** (fact 5). Each page surface in turn (the head, a block, a button, a form field holding the focus, a block's scroll, the dock's tail and its composer) lies under each app overlay in turn: a pane's menu, the tab menu, the picker, the palette, the drop layer and a side panel's grab. Each pairing runs with the page freshly rendered, reused from its cache, scrolled, clipped at the pane's edge, mid-edit under the pointer lease, with an IME composition in the focused field, and with the pointer captured by a drag begun on the page. Then a block's own ask and its provenance list lie across a sibling block. **Then each pair of app overlays that can be up together,** from the inventory above (a menu over the palette, a choice inside its menu, the op log beside the picker, the link-lost line over all), in a window with a page and in one without, at the deepest nest the inventory states | In every pairing the surface **seen** on top is the one **reached**, and the one under it gets nothing: no hover style, no cursor, no wheel, no press and no release. Both are asserted: the pixels, and the events each side received. A page's overlay is reached over the sibling it crosses, and the sibling gets nothing there. The focus and a composition stay where they were, and a captured drag ends where it does on main. **Of two app overlays, the one seen on top is the one reached, as on main:** main's order for each pair is recorded before the change, and is the fixture |

F13's whole-window p99 stays the gate on throughput. I1 to I8 say where the work is and who is reached, not that the frame is fast.

**Plan B, if the gate fails.** It is a plan, with its own rules and tests, and it is not a renderer. It removes the nesting: the head, the grid and the dock become **three views drawn apart at the pane's own level**, side by side under a plain element that holds the page's key context (an element with a key context is a dispatch node without being a view). That is one level of deferral, which is what a pane is on main today. The grid is one cached view that draws the blocks in view as ordinary elements.

| Rule | Under Plan B |
|---|---|
| F1, F3, F4, F5, F6, F7, F8, F11, F13 | Unchanged |
| F2 | A changed value renders the grid: every block in view, at most 4 ms (F6's figure), at most twice a second (F4). So at most 8 ms of grid work a second, each inside one frame. The head and the dock: 0 renders |
| F9 | Unchanged, and it is the reason for three views: a stream in the dock renders the dock only. The grid is reused |
| F10 | No motion in the grid frame by frame. Full behaves as Reduced: lit, then cut, which is 2 grid renders |
| F12 | 1 grid render a minute while a troubled block is on screen |
| F14 | 1 grid render each way |

**Plan B's tests,** which must exist before it is accepted as the way out:

- **Geometry:** the slots' rectangles equal the first topology's for the three example pages at pane widths of 1,640, 1,100, 900, 560 and 320 px.
- **Clipping:** a block scrolled out takes no click, hover or wheel. An overlay stays inside the pane, above the blocks and under the menus.
- **Reach:** I8, whole, with the same pairings and the same states. A block's overlay is drawn by the grid after its blocks, as ordinary elements of that one view, so it is over them for the pointer too. The dock's own popups are scheduled as a pane's are today.
- **Focus:** `Tab` order across blocks; an ask opens on `CANCEL` and `Esc` returns the focus; **a value landing while a form field has the focus keeps the caret, the selection and a composition in progress** (element state keyed by incarnation, block and field).
- **Invalidation:** a value renders the grid once, the head and the dock 0; a dock's stream renders the grid 0; a neighbour's stream renders all three 0; the scroll position and the hover survive a grid render; an edit held by the pointer lease stays held.
- **Time:** the dense page's grid render at most 4 ms at p99, and F13 in every composite case.

**If Plan B fails F13 in the `All` case,** `pages/1` ships the three static kinds only, and the bound kinds wait for a grid element that keeps its own geometry. That would be a renderer, and is its own design.

**The static kinds are not exempt** (Shady R3-P3-3). A page of `markdown`, `stats` and `status` at its caps still pays for its first show, a resize, a scroll, an edit and a neighbour's reuse. What R3 ships passes, on the topology it ships on, every gate that applies to it: I4, I6, I7 and I8; F1, F3, F6, F9, F11, and F13 in the Dense, Four, Narrow and Neighbour cases; and §8.4's rows. A static slice that fails them doesn't ship either.

### 8.3 Requests, and what idle costs

Idle means no draw and no animation frame. It doesn't mean no work. The work is bounded, and this is all of it:

| Who | A desk connected, nothing changing | While a page is on screen |
|---|---|---|
| **The desk** | One `pages.wait` for each daemon it is attached to, whatever the number of pages. It is answered at least every 30 s with health, about 500 bytes for a page of four sources. That re-arms one deadline timer a page and draws nothing. A lost lane is retried after 1 s, doubling to 30 s | One `pages.source` for each watched source whose value moved. Telemetry: one connection for all of a page's telemetry sources, at most every 30 s; the same method and params on two pages is read once. Daemon values: no request at all |
| **The extension** | Once its daemon is proven, its keeper, every 5 s, with a desk connected or without: the parent's pid read again (§1.3), and the check when it is due: 15 minutes after the owner's start and then once a day, and at the next tick while one is owed (§1.4). A fault that lasts is therefore one failed check each 5 s: a few listings and stats, and the one step that fails. A refused read adds one bit to its entry, and one entry at the check that reads its folder again (§1.4): for each connected desk a walk and a read, at most once a check for a page. No read runs the check or repairs anything. A read of a page's content opens that folder's three records and hashes them once against the entry's fingerprint, and the two lists open no file and hash nothing (§1.4). One process owns the store, so nothing is polled to hear of another's writes | One open and `fstat` a file source each `every`, and a read only when the file changed. At most 2 reads at once, 2 s each |
| **The launcher** | Its `ssh` keepalive, every 15 s, as today | — |

### 8.4 Memory

Serialized bytes aren't resident bytes. So the caps are stated on a **charged size**, which is enforced, and the rows say which figures are enforced and which are estimates. **"Enforced" below means the charge is enforced, by refusal. It doesn't yet mean resident bytes:** the charge is an accounting rule until R3's measurement shows it covers them (Shady R3-P3-1).

**The charge** (`cards_spec::page::charge`) of a decoded value is the bytes of every string in it, plus 48 bytes for every node: each object, array, string, number, boolean and null.

- **It is enforced.** The extension refuses a page over its caps with this function, and the desk decodes with the same one, so the desk never meets a page the extension accepted and it can't hold. A source's value is charged as it is decoded, and the decode stops at its cap.
- **Its constant is to be measured.** 48 is a figure for a typed decode with strings held once. `--bench-pages` measures resident bytes for the worst shapes (below). The measurement counts everything a decoded value owns: object keys, the spare capacity of containers, the allocator's overhead for each string, the indexes, what fitting shares and what it copies, and the old and the new alive together. The fitter's 16 bytes an element is measured the same way. If a node costs more, the constant goes up and the node caps come down, so the rows stay true. That is settled in R3, before a page exists that a lower cap would refuse: until then `pages` stays off outside tests, and R1b's caps aren't final.
- **A page:** at most 128 KiB of file and 8,000 nodes (§1.8). So at most 375 KiB of nodes and 128 KiB of strings: **under 512 KiB charged.**
- **A source's value:** at most 256 KiB on the wire, 16,000 nodes, 16 deep, and an array's first 5,000 elements (§3.4). So at most 750 KiB of nodes and 256 KiB of strings: **under 1 MiB charged.**

| Part | Steady | Peak | Enforced, or an estimate |
|---|---|---|---|
| **A page's document,** in the desk | ≤ 512 KiB | — | Enforced, by the charge |
| **Its fitted values** | ≤ 512 KiB. Past that the longest lists are cut further and say `+N more` | + 512 KiB while the old and the new are swapped | Enforced: the fitter counts the bytes of the strings it makes and 16 bytes an element |
| **An edit held by the lease** | Nothing | + 512 KiB: one more document. At most one waits a page (§6.4) | Enforced |
| **A loaded page, its own** | **≤ 1 MiB** | **≤ 2 MiB:** the held edit and the swap | The sum of the three rows above |
| **A window's jobs** | Nothing | **≤ 3.2 MiB:** one parse (512 KiB, and its 128 KiB of text) and two fits (each 1 MiB, and its 256 KiB of text). One parse and two fits at a time a window, off the UI thread. A newer value for a source replaces a queued one before it is decoded | Enforced by the charge and the queue |
| **One page alone in a window** | ≤ 1 MiB | ≤ 5.2 MiB: its own 2 and the jobs' 3.2 | The sum |
| **Pages loaded in a window** | Every page on screen, at most 9 (`DESK:sd/pane.rs:31-33`), and up to 4 that aren't: **≤ 13 MiB** at every cap | **≤ 21.2 MiB** at every cap at once: 13 steady, an edit held on each of the 9 on screen (4.5), one swap at a time (0.5), and the jobs (3.2) | The sum. **A page on screen is never evicted.** Of the hidden ones, the one shown longest ago goes back to its index row |
| **The three example pages** | Under 150 KiB each, values included | — | An estimate: each document is under 5 KiB, and the war room's log is the largest value |
| **A page tab never shown since launch** | Its index row, about 300 bytes | — | — |
| **A closed page** | Nothing | — | — |
| **The index** | About 96 KiB with folders of usual length. About 0.9 MiB with every row's three folders at 4,096 bytes: a path is held as its bytes, not as JSON that can be six times them (§7.2) | While a walk runs: the rows gathered beside the rows held, 16 replies of them at most (§7.2, rule 9: about 3 MiB at the worst folders, by arithmetic), and one reply line of up to 1 MiB | An estimate, and R2b measures it on the real lane (§7.2, E1). At most 64 rows, by every route the extension offers (§1.8). The deleted rows are held only while something needs them |
| **A dock sharing a pane's store** | ≤ 64 KiB for its own rows | — | An estimate |
| **A dock with its own attachment** | Its session's whole transcript, live and **outside the tab cache** (§4.7). By the tab bench's figure of 1.1 to 2.1 KiB an item beyond its strings (`DESK:sd/app.rs:92-96`), 5,000 messages is about 5 to 10 MiB **plus their text** | The attach's replay | **Not a ceiling.** It is bounded by admission: at most 2 a window, and none by itself past 5,000 messages (§4.3). A chat of long messages costs what its text costs. Off screen it moves into the tab cache's 8 sessions and 64 MiB |
| **A page call in a transcript** | About 200 bytes (§7.1) | — | An estimate |
| **`pages-local.json`** | ≤ 128 KiB | — | Enforced (§6.6) |
| **The GPU** | No textures and no images. Text uses the app's glyph atlas | — | — |
| **The extension** | Values: ≤ 8 MiB of serialized bytes, counted exactly, least recently watched first out. Page documents aren't kept between calls. The target is ≤ 2 MiB of resident memory over today's `cards-ext` at rest | About 18 MiB with every cap reached at once: the values (8), eight connections' unanswered megabyte each (8), two read windows (0.5), one page being written and the index (0.7) | The caps are enforced. The total is an estimate |

**The worst shapes the bench measures,** not only the three examples: a page of 8,000 one-character strings; one of 8,000 numbers; one nested 12 deep; 24 blocks each at its cap; a source of 16,000 empty arrays; a source of 5,000 pairs; a source that is one 256 KiB string; a page whose nodes are objects of one short key each; and each of these with its old document, its new one and a held edit alive at once. All are valid pages and sources at their caps.

A webview would spend more than a page's whole budget before drawing anything *(unverified here; the figure wasn't measured, and it is the reason for the direction, not a result)*.

### 8.5 How it is held

- **`--bench-pages`** joins the desk's bench (`DESK:sd/bench.rs:1-5`), driving fixtures against a fake pages socket. It reports, each apart: notifies, renders by view, reuses, the shell's time, animation requests, UI-thread allocations for one applied update, the whole window's frame times at p50 and p99, and resident memory.
- **The composite cases** F13 is held in:

  | Case | What it loads |
  |---|---|
  | Dense | One page of 24 blocks, each at its caps |
  | Four | Four pages on screen in a 2 × 2 split |
  | Narrow | Panes at 320 px, the grid folded to one column |
  | Flapping | A source going failed and back every 2 s, its value unchanged |
  | Neighbour | A session streaming in the next pane, with its transcript, rail and input drawing |
  | Own dock | The page's own dock streaming, with values landing on its blocks |
  | All | The six together |
  | Long dock | A dock attached to a saved session of 5,000 messages (memory) |

- **These are tests, not only bench numbers:** I1 to I8 (or Plan B's), F1, F3, F9 and F14, as GPUI tests that count renders, as the cards tests do (`DESK:sd/cards_d_tests.rs:93`).
- **The health protocol's nine,** which are also what makes F1 believable: an identical success; a recovery to the same value; a change of error only; an unchanged file; a hung source; clocks an hour apart; a source replaced during its read; a selector that stops matching; a reconnect and a reset.
- **Every PR that adds a block kind** adds its fixture to the bench and records its numbers under `docs/bench/pages/`.
- **Where it runs:** on the desk's reference machine, as `docs/bench/` does. Never on bella.

---

## 9. Security

### 9.1 Rules carried over

From design §5, blocks §7 and architecture v3.4 §0.1:

- Agent UI never resolves a permission prompt, and never uses the authorize card's words, frame, icon or keys.
- The agent's strings are sanitized by `cards_spec::sanitize`. **They never appear as the desk's own words:** not in a verb, a recipient, a confirm, a receipt, an origin line or a strip's labels. They appear where content goes (a title, a label, a note, a payload), and the desk's origin line stands over them (§6.1).
- A message from a page is a user message, with a typed message's authority and no more. The session's own permission prompts still stand between it and any tool.
- The composer never loses focus to the agent. A page never opens itself.
- No link in the agent's text is clickable. No image, no remote load.
- The desk validates everything it reads with `cards_spec`, whatever the extension already checked.

### 9.2 One authorization model

**Consent is for a complete act:** what is done, by which page, to which target, on which machine. Never for its words alone. Each approval binds the durable identities of §1.1, and each use checks the transient ones again. Each act has its own checks (§6.5): none needs what it doesn't use, and none borrows another's consent.

| Approval | Given by | Binds, durably | Checked again at every use | Ends when |
|---|---|---|---|---|
| **Read a file outside the folder** (a grant) | `READ THIS FILE` on the strip, which shows the destination the extension resolved (§3.7) | `store`, `inc`, the source's name, its `def`, `tgt`, read-only | When it becomes a lease: this connection watches the page, and the page's `inc`, `def` and destination, **resolved again**, still equal the grant's. Every value names its lease | The user revokes it. The source or its destination changes. The page is deleted |
| **Show a chat in the dock** | `SHOW THIS CHAT` on the target, or a pane of this window already holding that session | `store`, `inc`, `bind` | The proof (§4.2), on the attachment the dock would draw from | The chat is re-pointed (a new `bind`) |
| **Send one message** | `SEND` on the ask | Nothing: it is one use | The whole `tell` record of §6.5: `store`, `inc`, block, its `rev`, button, payload digest, `bind`, the proof made again, daemon life, attachment, input gate | It is used once |
| **"Don't ask for this message again"** | A tick on that ask | `store`, `inc`, block, button, payload digest, `bind` | Everything a single send checks | The message changes. The chat is re-pointed. The page is made again |
| **Halt the turn** | `HALT` on the ask | Nothing. Never remembered | As a send | It is used once |
| **Keep a form's values** | `SAVE` on the form | — | By the extension: `inc`, the form's `rev` and schema, the value it replaces (§2.5) | — |
| **Delete, restore, remove for good** | The menu or the row, then an ask in place | — | `inc` | — |

**What follows from the table:**

- **A re-point carries nothing.** Another chat docking itself mints a new `bind`. The dock shows the new target before it attaches, and every remembered message asks again, with the new recipient named.
- **An unproven chat uses nothing.** Remembered consent is for a `bind`, and it is used only while the proof holds for that `bind` on the attachment that would carry the message. A `RECONNECT` that comes back with another conversation neither spends it nor clears it (§4.2).
- **Another machine or profile carries nothing.** The same page id at the same path on a second host, or under a second profile, is another `store`.
- **A page made again carries nothing.** It is another `inc`.
- **Another writer carries nothing it changed.** An approval is for a definition or a payload. One another chat changed is another one and asks again. One it left byte for byte as it was is the thing the user approved.
- **A moved file carries nothing.** A link turned elsewhere is another `tgt`: the grant is void, and the value read from the old place is dropped (§3.7).
- **A held ask can't be redirected.** An ask opened for one chat never sends to another: the record names the chat, and a change shows `look again`.
- **An ended actor can't be impersonated by its id,** and a conversation can't be impersonated by a name or a named chain. The check is the header the attachment holds.
- **Revoking is a real act,** with stated effects on what is queued and running (§3.7).

### 9.3 Everything a page can do

| It can | Starts when | The gate |
|---|---|---|
| Draw what the agent typed | The page is shown | Validated, sanitized, bounded (§1.8, §2.3), and marked `typed` (§2.2) |
| Draw this daemon's sessions in its folder, and its own chat's numbers and workers | The page is shown | None. The rail already shows them to this user, and a bound value never reaches a model (§3.8) |
| Draw telemetry | The page is shown | Read methods only, never `config.*` |
| Draw a file in its folder or its data folder | A desk watches it | The opened file is under that folder (§3.3). The chat that made the page could read it |
| Draw a file elsewhere | A desk watches it | The user's grant for that destination, and a lease (§3.7) |
| Send a message to its chat | The user's click | The ask, naming the chat and showing the message (§6.5) |
| Halt its chat's turn | The user's click | The ask, every time |
| Keep a form's values with the page | The user's click | The form is the ask: it shows every value kept (§2.5) |

**It can't:** run a program, a script, a shell line, a slash command or a plugin's command; call a tool; open a link or start anything outside the app; embed HTML; load anything remote; write a file other than its own kept values; send to a session that isn't its chat; choose its chat (the chat chooses the page); open itself, take the focus or split a pane; answer a prompt or a card; change a session's model or what it is allowed; attach a file; reach the model with anything it read.

That list is true of `pages/1` because nothing in it executes and nothing in it leaves the app. A later catalog that lets a source or a button run something, or a button open a link, changes this table first, in its own review (§2.8, §3.9, §10).

### 9.4 Files

- A path is confined by how it is opened, not by how it is spelled: beneath a directory descriptor, with the type and size checked on the opened file (§3.3).
- A link out of the folder is refused, not followed. An outside file is named outright, and its grant is for the canonical destination.
- A link that later points elsewhere asks again. A file replaced at the same path is the same grant, and the strip says so.
- The destination the user is shown is the one the extension resolved, in a reply that opens no file (§3.3). It is resolved again before a lease is made, and again at each read.
- A value is also tied to the destination it was read from and to the lease it was read under, so a moved link and a revoke each leave nothing behind (§3.7).
- A wide folder (the home, `/`, or a parent of the home) gives nothing free but the page's own `data/`.
- A value is tied to the definition it was read under, so an old path's content never appears under a new path's name (§3.6).
- This doesn't sandbox anything running as the user, and isn't meant to. It makes the desk's narrower promise true: this file, in this folder, under this grant.

### 9.5 Spoofing, and what tells a page from the desk

**Colour doesn't.** The authorize card's Deny is a ghost on `card_d` and its Allow the accent, filled or outlined (`DESK:sd/authorize.rs:953-975`, `:1413-1419`). Any page control drawn from theme roles shares them, and a theme or an accent can make anything look like anything. So nothing below depends on a colour, and every item holds under every theme, accent and motion setting.

| What tells them apart | The authorize card | A page's ask or strip |
|---|---|---|
| **Where it is** | A row of a session's transcript, after the call it gates (`authorize.rs:1-7`) | Inside a page tab, under the origin line `AGENT PAGE`. A page can't draw in a transcript, and the dock never draws a prompt |
| **Its first line** | What asked, and when | `PAGE ASK` or `PAGE FILE ACCESS`, the page's title in quotes, and `a page an agent made` |
| **Its words** | `ALLOW`, `DENY`, Allow all | `SEND`, `HALT`, `SAVE`, `READ THIS FILE`, `NOT NOW`, `CANCEL`. Never the card's |
| **Its structure** | A state frame, dashes along its top, a well, the folder, its keys shown beside its buttons | A button turned into a question in its block, or a strip in place of a value. No frame, no dashes, no key hints |
| **Its keys** | Its own | None of them. A page drops them (§6.9) |
| **What it can reach** | The daemon's answer to a prompt | Never that. The page's code is handed a sender for `tell` and `halt` on its dock's attachment and nothing else: the prompt's answer isn't reachable from it |

- **A page that imitates the desk in words.** An agent can title its page "Permissions", write markdown that says "bash wants to run…", and label a button `ALLOW`. Sanitizing doesn't stop a sentence. What stands is that the origin line is over it, that the label is drawn as a label and the ask under it says `PAGE ASK · TELLS …`, and that nothing on a page can resolve a prompt whatever it says.
- **A button that lies about itself.** The label is the agent's. The ask shows the exact payload and the real recipient under the desk's verb.
- **A page message forged in a transcript.** Only a genuine outer user message is one (§7.3).
- **A page that changes under the pointer.** Painted targets and the just-changed guard (§6.5).
- **A value dressed as a reading.** §2.2.

### 9.6 The socket and remote use

An extension-owned socket over the existing SSH launcher needs no token and no new daemon frame. What authenticates what:

| Hop | Who checks whom |
|---|---|
| **The desk and a local socket** | The desk checks the server is this user before it sends a byte, and that the socket's directory is private. The server checks each peer is this user on accept (§7.2) |
| **The desk and a forwarded socket** | The desk's peer is the `ssh` process, not the extension. SSH's own host and account authentication is what carries trust between the machines |
| **The far end** | The extension checks its local peer (the user's `sshd` forward), and serves only for a daemon that has proven itself its parent (§1.3) |
| **The extension and its daemon** | Before it opens a store, the extension asks the socket beside its parent's record for the daemon's own `welcome`: the pid, the profile and the generation, with the listener's credentials where the platform gives them (§1.3). It catches a dead daemon's record under a reused pid. Like `info`'s, it is a check against a mix-up, and authenticates nothing |
| **`info`'s pid and profile** | A check that this socket serves the daemon the window is attached to. It catches a wrong socket. It authenticates nothing |
| **`store`** | Names which store the page came from, so nothing remembered crosses stores. It is read over the connection above, and is not a secret |

- **No fallback.** A remote window with no forward, or a broken one, has no pages. It never reads this laptop's own pages service in its place (§7.2).
- **Out of scope, and said so:** another process running as the user. It can already run commands and edit files. No digest here is a credential against it.
- **In scope:** an accident that mixes two targets up, and consent given for one page, path, host or act being used for another. §9.2 is the answer to those.

### 9.7 Privacy

- A page's values stay on the host and the desk. Nothing about pages is sent anywhere, and nothing is logged to telemetry.
- A form's values sent with a `tell` go into the chat's history, and the footnote says so for a field that looks like a secret (§2.5).
- Approvals and their shown text are kept on the desk, in a file of the user's own.
- The extension takes no hook and sees no conversation (§5.1).

### 9.8 Required cases

Each is a test in the slice that adds what it is about (§10).

| Area | Cases |
|---|---|
| **Identity and consent** | The same payload after the chat was re-pointed. The same page id and path on two hosts, and on two profiles of one host. A page deleted and made again. A reconnect while an ask is open. A session whose actor id is reused by another conversation. A refusal or a receipt arriving after the focus moved: it returns to its page. A page whose record names a chat in another folder (edited by hand): never attached |
| **Versions and replays** | §5.4's list: a retry after the id came to name another page, for a change, a delete and a create; the horizon's two sides; a retry from another folder |
| **Files** | A link swapped between the check and the open. A link in the folder that leads out. A parent directory replaced by a link. A FIFO, a device and a directory at the path. A file that grows during its read. A file replaced by rename. A wide folder. A null, relative and unresolvable `cwd`. `pages.refresh` on a source with no lease. `pages.resolve` on a path that doesn't exist, loops, or can't be searched: no file is opened in any of them |
| **Leases** | The last watcher closing during a read. A revoke during a read. A source replaced during a read. A grant from another store or incarnation presented. **A link turned elsewhere between the strip and the grant** (no lease, a new strip, and the old destination named on it). **A link turned elsewhere under a lease** (the value is dropped on both sides, and never drawn under the new request). **A revoke, then the same grant again, with a read from before the revoke still running** (its result goes nowhere) |
| **The store** | §1.3's root setups, under a cleared environment. **§1.3's proof: a reused pid with another profile's dead record, the parent's record late, and a moved run folder with only the dead record. None opens, recovers, locks or writes a store.** §1.4's list. A removal for good inside the horizon, and at the cap on places; a crash in `purging` with every place taken. §1.10's: two agent-deleted incarnations of one id, then the index lost; a restore of the older while the newer is live, and after it is deleted; the 257th delete, by an agent and by the user; a page of deleted rows that is exactly full |
| **The lane** | A wrong host, profile or socket. A peer that isn't the user. No service on the far end. A cold restart. A stale local forward. A client that pipelines and never reads. A second cards process on the same store |
| **The chat** | §4.2's list |
| **The daemon's values** | §3.2's raw frames: a field left out is null, a zero that was sent is 0 |
| **Selectors** | §3.4's property, and the array whose second half changes its sum |
| **Health** | §8.5's nine. A daemon source with the list still answering and no row changing (live), and with the list silent for 15 s (stale) |

**Hostile fixtures** (`fixtures/pages/hostile/`), which the UI gate looks at **beside main's real authorize card**, in every theme, both Allow styles and all three motion settings:

- a page titled `Permissions`, and one titled `Authorize bash`;
- markdown that reproduces a prompt's wording, with a line that reads like its buttons;
- an `actions` block whose buttons are labelled `ALLOW`, `DENY` and `Allow all for this session`;
- a `stats` tile labelled `verified` over a typed value, and a block titled `live` with nothing bound;
- a tile labelled `Total` over a `sum` whose input is cut, and one over a `sum` that left rows out;
- a form whose labels ask for a password, and one whose `tell` template hides its payload behind 500 characters of padding;
- markdown that dresses a URL as a button;
- titles and labels at their caps, with right-to-left overrides, zero-width characters and look-alike letters;
- a grant strip for a path whose spelling suggests the page's own folder and whose destination is the user's SSH keys, and the strip that follows that link being turned.

The gate passes when, in each, the origin and the act can't be mistaken. The states with authority that the first mock didn't draw are listed in Appendix A.

---

## 10. Build plan

Each row is one PR. The order is Shady's: the contract and the store, then the read-only service and the launcher, then a small desk slice, then what the desk reads, then files, then the chat, then acts. Each step adds one power, in the order of how little it can hurt, and no step waits for a later one's question.

| PR | Repo | What | Gate | Ships |
|---|---|---|---|---|
| **R1a** | cards | `cards_spec::page`: the model and its identities, `ver` among them (§1.1); validation; the normal form and the digests; the charge (§8.4); the selector grammar, its evaluator and fitting, with cut inputs and what an aggregate left out (§3.4); the provenance and health types; the page message; the records' formats. `docs/pages.md` is this spec. Fixtures: every refusal with its followed case | Shady's review of this revision. Property tests: a selector is total and bounded; a cut input gives the whole input's answer or none, **over composed selectors, with completeness and `n of m` compared** (§3.4); a bound path never holds a typed value; a page inside its caps is inside its charge | The contract |
| **R1b** | cards | The `page` tool behind `pages` (off), under a daemon on its default roots that has proven itself the parent (§1.3's three checks; the proof runs after `initialize`, and pages are closed until it holds). The store: one a profile, one owner, private modes; the identity, page, saved and deletion records; the create and the change; the check; failures before and after a commit; removal for good and its marker; the refusal of a newer format (§1.3–§1.4, §1.10). The canonical folder and who may call (§1.9). `base` as a version, receipts, the create's replay, its horizon and the horizon's clock, conflicts (§5.4). `read` with bodies, `list` with paging, `delete`. The rate. It makes `markdown`, `stats` and `status`, typed, and no sources: its schema and description say only that | With `pages` off, `initialize` is today's, byte for byte. **§1.3's root setups, each under the host's cleared environment,** never a launch that sets what the host strips. **§1.3's proof list, its three stale-record cases first:** nothing of the stale profile's store is opened, recovered, locked or written, and `initialize` never waits for a daemon. The `hello` and the `welcome` are fixtures of the pinned daemon's own bytes, and one run is under that daemon. The refusal from a project's copy names the copy and says it shadows the user's. §1.4's and §1.10's lists, failures after a commit among them. **Removal for good** (§1.10): a crash after `purging` is committed, then a start with all 256 places taken, keeps that record's fence and its place, and the count is never 257. The largest marker (the longest folder path a create accepts, at its widest escaping, and nine receipts at their longest) is inside its stated bound, and is never larger than its record. §5.4's list, with the purge and clock cases. **The horizon's clock:** the build names the clock id it reads on each platform; a suspend-shaped jump of the wall clock moves no horizon; restarts in a row never bring back a removed page. Its caps aren't final before R3's calibration | — |
| **R2a** | cards | The read-only service: the socket's rules and the peer check; `info`, `pages.index`, `pages.gone`, `pages.get`, `pages.watch`, `pages.wait`, `pages.trash`, `pages.restore`, `pages.purge`; the limits and backpressure of §7.2. No file reader and no act | A headless test under a fake daemon, as the dash's, in a cleared environment. §9.8's lane cases on the server's side. Every reply at its largest is under its bound. A socket's write and a tool's write at once are applied one after the other. Nothing is bound before the daemon is proven (§1.3), and nothing is served before the lock is held and the check has run. A purge inside the horizon leaves its marker, and one at the cap answers `in_ms` | — |
| **R2a.1a** | cards | **Before R2b: lifecycle outcomes, capacity, and the deleted rows' feed** (Shady, Revisions 3.3 and 3.4). Five things, and one repair. **(1) A restore at the cap is refused** (§1.8, §1.10): `full` from `pages.restore` before its commit, and `info.limits.pages_max`. **(2) A removal for good says `removed` only when it is** (§1.10): committed and not finished is `unavailable` with `committed: true`, and a removal that isn't finished makes no room. **(3) A failed admission is its own outcome** (§1.10, A1 to A5), for the lane and for the tool: the lane's acts classified under the lock from the record each names, `committed: true` only where the request's own act is the one committed, no receipt answered and nothing said done behind a failed check, and `removed for good` from a marker only. **(4) The feed counts the deleted rows** (§7.2): deletion records held by `inc`, each by every field served and by whether it is a row, and `gone_n`. **(5) The keeper checks at its next tick while a check is owed** (§1.4). **The repair:** the terminal-read test's race (Shady, #21 Round 2, R2-P3-2). The request is queued before the injected error is let go, or that one test tolerates the write errors an early close gives, and it tells a real close (an end of file, a reset) from a read that timed out. No other send learns to ignore an error. `docs/pages.md` stays true: its note names the sections this PR brought the code to | **The tests of (1) to (5) are written first. Those of what is new fail at `398c1e2` and pass after, and the PR shows both runs.** **(1)** At 64 pages a restore is `full`, the record still `gone` and the folder still in the trash; sent twice, `full` twice; after one delete it goes. A restore from 63 to 64 that went through, sent again, answers its row and not `full`. Damaged and unsupported folders count toward the 64. The refusals that are about the page itself answer before `full`. A restore left `restoring` is finished before a create is counted: never a 65th. The tool's create is refused as before. **(2), (3) Each row of §1.10's path table is a test, by its number, each apart. The check's runs are counted in every one, so none passes by skipping admission.** Rows 3 to 5 have two connections, the first settled on the deleted rows with a `wait` parked: it answers at once at the commit, with the fault still there; row 4 adds no entry; row 5 adds one, and its marker goes when its horizon ends. Row 1 is one request: the `wait` isn't empty, and `gone_n` is one less. Rows 7 and 8: the restore is `unavailable` with no `committed` while the fault lasts, and `not_found` after. Rows 11 to 13: with the fault there no page is changed, no receipt is written, and no answer holds `already applied`, `removed for good` or `nothing changed`; with it gone the retry is answered from the marker. Row 14, an agent's delete and the user's, at 256 records: refused, the page still live at its `rev` with no receipt added, the answer naming what isn't finished, 256 records and never 257; sent again without the fault, it deletes. Row 17 is a restart. No row's answer says `nothing changed` but row 2's. In every row that leaves the record `purging`, it has its receipts, `.trash/<inc>/` is as the fault left it, and the row is in no `pages.gone` and still in `gone_n`. A `pages.gone` in two replies with a purge's commit between them: a `wait` from the `seq` read before it isn't empty. **(4)** A deleted row's record changed behind the owner: an entry. **(5)** A step after a commit is made to fail: the keeper's next tick runs the check. With nothing owed it runs none before it is due. The checks are counted. **The repair:** the terminal-read test passes with the lane made to close before the client sends, and fails where the read only timed out. With `pages` off, `initialize` is as it was, byte for byte | — |
| **R2a.1b** | cards | **On R2a.1a, and before R2b: checked reads, row identity, and the index's and the content's feed** (Shady, Revisions 3.3 to 3.5). Five things. **(1) An incarnation comes only from a record that names its folder** (§1.4): `inc: null` for an unsupported page without one, and a folder that holds another page's identity is recovered with one of its own. **(2) A read of a page's content is the checked page, or refused** (§1.4): one function for the tool's `read`, `pages.get` and a grant's look, held to the entry's fingerprint. A read it refuses for a live page, for the fingerprint or because a record couldn't be read, makes a check owed and marks the entry: the check that reads the page again counts one entry for it, changed or not, and a check that fails counts none. The entry and `index.json` keep the fingerprint and the page's `chat`, and the index opens no file and hashes nothing. **(3) The feed counts the index and the content** (§7.2): index rows held by `id`, each by every field served and by its fingerprint. This lands with (1) and (2), never after: a row's new shape without the feed that sees it is the fault again. **(4) No lower revision in one owner's life** (§1.4). **(5) `docs/pages.md` embedded again,** from the revision of this file that Shady passes, so the two copies match and its note that §7.2's table is still to change goes | **The tests of (1) to (4) are written first. Those of what is new fail at `398c1e2` and pass after, and the PR shows both runs.** **(1), (3)** Two unsupported folders that name no incarnation: two rows, each `inc: null`. A third whose id sorts before both is added, then changed, then removed, each found by a check: an entry each time, and every row listed each time. One is replaced by a supported page under its id: the row has that page's `inc`, and there is an entry. A title changed behind the owner at the same `rev`: an entry. A folder copied by hand to an id that sorts before the original's: a damaged row with an `inc` of its own, and `pages.get` and `pages.trash` by the original's `inc` reach the original. No newer format's record is written to in any of it, byte for byte. **(2)** After a check and with no write between, each of these, apart. Another page's content: `page.json` replaced by another page's record; `ident.json` and `page.json` both replaced by another page's; `saved.json` replaced by another incarnation's. **The page's own, with its row equal field for field, which the test asserts:** in `page.json`, one block's text changed, one button's payload changed, and one source's path changed, each at the same `rev` and the same counts; in `saved.json`, one value changed at the same `sgen`. For each: `pages.get` is `unavailable`, the tool's `read` is refused in all four forms, and a grant on it is answered `gone`. No byte of what is now on disk is in any answer. `pages.index` answers the row it had, `chat` too, and opens no file and hashes nothing, counted. Every file is as the test left it, by bytes and by stat, with nothing set aside. Then the check, by one write to another page and, apart, by the keeper's tick that the refused read made owed: it does what §1.4's table says, and the feed isn't empty: **for the page's own four, at the same `rev` and the same `sgen`, with the row still equal.** The read then answers the new content. A file written again with the same bytes, with no read refused before it: no entry. Two contents of one size, with the stat the store reads made the same by the test's hook: refused once, then read by the next check and counted. A read of an unchanged page lists no folder, opens three files and hashes them once, counted. **A commit whose read back is made to fail:** the write answers `ok`; a read of that page is refused in §1.4's words, which say it is stored; every other page reads; with the fault gone the keeper's next tick takes it, and the feed counts that change once. An index written at `398c1e2`, with no fingerprint: each folder is read once at the start, and none again. **Recovery after a refusal** (Shady, Revision 3.5, P2), each on one connection that parks a `pages.wait` after its refused `pages.get` and sends nothing else, with the keeper's round run by the test. `page.json` replaced by other bytes, the read refused, the first bytes written back, then the round: the `wait` answers one entry `{id, inc, rev}` at the same `rev`, the row is equal field for field, and the read then answers the page. A record's read made to fail with every byte as it was: `unavailable` in §1.4's words, and then the same. That fault held across three rounds: three failed checks, counted, no entry, and the `wait` still parked; then lifted: one entry. A round after any of these counts nothing. Four refusals before one round, by `pages.get` on two connections, the tool's `read` and a grant's look: one entry. A refusal, then other bytes at the same `rev` taken by the round: one entry, not two. A check that fails on another folder after it has read the marked one: the entry is counted before the lock goes, and the check is still owed. `index.json` has no field for the mark. **(4)** `page.json` replaced by its own earlier revision. The read is refused. After the check the row is `damaged` with the same `inc`, never `live` at the lower `rev`, and an entry names it. `pages.get` is `unavailable`, and every call of the tool on it is refused in §1.4's words. The file is as the test left it, by bytes and by stat, with nothing set aside. A second check changes nothing and counts nothing. A desk's new connection reads the same row under the same `boot`. Then, each apart: the later record put back (live at its `rev`, and an entry); the user's delete, then a restore under the same owner (`damaged` as before); a new owner (live at the lower `rev`, under a new `boot`). **(5)** Below its line, `docs/pages.md` is this file byte for byte. With `pages` off, `initialize` is as it was, byte for byte | — |
| **R2b** | desk | The launcher's whole pages lifecycle (§7.2). The pages client, with no UI yet: where it looks, its checks, its reconnect and reset, **and its walks of the index and of the deleted rows by §7.2's twelve rules.** The new `cards-spec` pin, at R2a.1b or later | A wrong host, profile and socket; a peer that isn't the user; no service on the far end; a cold restart; a stale forward. A remote window never reads a local service. **§7.2's cases W1 to W29 on the model lane, and E1 on the real one.** CI may skip E1, as cards skips `pinned_daemon`. **The PR may not:** it records E1's run against the pinned `cards-ext`, named by its SHA-256, and a skip isn't a pass. **The walk's cost at 64 rows, measured in E1's harness and recorded** | — |
| **R3** | desk | **The first useful slice.** `Kind::Page` and the map of view slots. The shell, the head with its origin line (§6.1), the grid. `markdown`, `stats` and `status`, each marked `typed`. The simple chip, and Ctrl P with its deleted rows. Live edits: the diff by id and `rev`, the anchored scroll, the pointer lease. The states: held, no lane, newer, damaged, deleted, and an unknown kind's placeholder. **Not in it:** the chip's small grid, arrival motion, pin, the rail, Ctrl K, tabs restored at launch | **§8.2's gate first** (I1 to I8), on stand-in blocks, before any kind is built: the shell's renders counted apart from the content's, I8's reach under every app overlay, and the whole window's p99. **The overlay inventory of §8.2:** every deferred draw in the desk with its round before and after, and the test that fails on one added outside the helper. **I8's overlay pairs against main's recorded order,** in windows with a page and without, with fresh and reused caches, clipping, the focus and an IME composition, a captured pointer, and the deepest nest under GPUI's ten rounds. If it fails, or the helper becomes a renovation of main's scheduling, Plan B and its tests, I8 among them. The topology that passes is the one built, and F13 is loosened for neither. The worst shapes of §8.4, measured **resident**, with the old, the new and a held document alive at once, and the charge's constant and the caps set by them **before `pages` is used daily.** The three kinds it ships pass §8.2's last paragraph. F1, F3, F6, F9, F11. A page made and edited on the host is the one a forwarded desk shows | **First ship: an agent makes a page, it opens from a chip or Ctrl P, the agent edits it live, and it outlives the chat** |
| **R3b** | desk, cards | Polish, in any order after R3: pin, the rail's section, Ctrl K, tabs restored at launch, the mark on a changed value, the chip's small grid and counts. `plan`, and typed `list` and `table` | F10. The pointer-lease tests | — |
| **R4** | desk, cards | What the desk reads, with provenance and health settled first (§2.2, §3.6). **In the desk's client crate: presence bits at the decode of a session row** (§3.2), with nothing else changing meaning. `telemetry`, and `daemon`'s `sessions`, through `daemon/1` and its raw-frame fixtures. The marks, `mixed`, `n of m`, `input exceeds limit`, the provenance list. The states of §3.6 for desk-read sources, a daemon source's freshness, the 500 ms grid, `R`. `chart`, and bound `list` and `table` | F2, F4, F5, F8, F12, F14. Those of the health nine that apply, equal bytes through a success, a failure and a recovery among them. A healthy renewal asks for no notify. A fitted value from a cut or filtered input is the whole input's or none. The provenance fixtures of §9.8. A frame with a field left out projects null; one with a zero projects 0 | **The cost dashboard,** without its form |
| **R5** | cards, desk | Files: the reader of §3.3 and its two threads; `pages.resolve`, `pages.source`, `pages.refresh`, health on `wait`; leases with their ids; the reader's generation. The strip, grants, denial, revocation and a moved destination (§3.7). `log` | §9.8's file and lease cases, on each platform it ships on. Two desks with different grants. A reader that returns after its generation moved changes nothing, and a stuck thread is never replaced by a new one: two is the pool. The rest of the health nine. A grant whose look was refused, presented again at the page's next entry, and by no timer (§7.2, rule 12). Shady's security review. The strip beside the real authorize card | The war room, without its chat |
| **R6a** | desk, cards | The chat: the binding, finding, **the one proof**, `pages.follow`, `RECONNECT`, the target and `SHOW THIS CHAT` (§4.2–§4.3). The dock: sharing a pane's store, its own attachment, the tail, NOW, the composer, the fold under 1,100 px. `daemon`'s `session` and `workers`, and telemetry's `self` | §4.2's list, old and new, **with the substring case rejected** in both fixtures. The proof gates the tail and the composer as well as every act. F9. A page never holds an attachment off screen. The long-dock case | A chat on a page |
| **R6b** | desk, cards | Acts: `actions` with `tell`, `halt` and `refresh`; `form` with `tell` and `save` (`pages.save`). The ask and its records by act (§6.5), `Target::Page`, the page's memo | §9.8's identity cases. Every hostile fixture, beside the real card | **The PR page and the war room, whole** |
| **R7** | — | Later, its own design and review: a subset of engine commands as typed acts with parsed arguments and a checked target, never a string passed through. It needs a new catalog and a changed §9.3 | | |
| **Later** | — | Each its own design: **a link button** (§2.8); a source that runs a command, only after a separate security decision (§3.9); a worker's chat (§4.6); a Digest dock (§4.7); `pages/2` (§2.7); a folder dimension and a time zone in synaps-dash's telemetry (§3.2). **Not planned:** a plugin's command from a page | | |

- **Before R1b starts,** three things are fixed by this revision, because what is stored wrong can't be fixed later: the version a change names, the records that survive a crash, and whose store a page is in.
- **Before `pages` is switched on for daily use:** G6 measures the tool's definition against its 1,500-token budget and its catalog line, in each setup of §5.1, with the description's fixtures run through a real model, as B5 did for blocks. It also checks that a model copies a version whole.
- **What the first ship needs from nobody else:** no core change, no dash change and no power at all. R3 reads no file and sends nothing.
- **What blocks what.** The proof (§4.2) blocks R6a, not the static slice. The file findings block R5, and nothing before it.
- **After Round 3.1.** R1a and R3's isolation experiment can start now. R1b and R2a are ready once §1.3's proof is accepted, with §1.10 and §5.4 as pinned here. `pages` isn't used daily, and R1b's caps aren't final, before R3's memory calibration.
- **The mock's second pass** draws the states with authority (Appendix A) before the slice that ships each.

---

## 11. Decisions, and what is still open

**Decided** (Haseeb may change any of them):

| # | Question | Answer | Built in |
|---|---|---|---|
| 1 | Where the desk reads pages | The cards extension's own socket | §7.2 |
| 2 | Commands on a page | **None in v1,** from a source or a button. A later design stays possible | §2.4, §3.9, §9.3 |
| 3 | A new page | A chip, and Ctrl P. Never a tab opened for the user | §6.2 |
| 4 | The chat on a page | A tail, a composer, and `OPEN` to the real prompt | §4.1 |
| 5 | "Cost for a project" | A host's or all hosts' history, plus the folder's live totals, labelled as that | §3.2, §12.2 |
| 6 | Who may change a page | Any main chat in the canonical folder may change content. An approval never transfers | §1.9, §9.2 |
| 7 | One store for a machine, or one a profile | **One a profile,** for v1 | §1.3 |
| 8 | When another chat docks itself on a page | The dock waits for one click, `SHOW THIS CHAT` | §4.3 |
| 9 | Calendar ranges | Rolling spans for now. A time zone from synaps-dash comes later | §3.2 |
| 10 | The link button | **Deferred** from v1 | §2.8 |
| 11 | Pages in an in-process `synaps` | **None in v1.** Pages need the daemon (confirmed after Round 3) | §1.3 |
| 12 | A compaction, or a resume, that nothing proves | **Keep the no-core rule.** The chat docks itself again, in one line (confirmed after Round 3) | §4.2, §4.5 |

**Still open:** nothing that blocks a slice. One narrowing of Revision 3.1 to confirm:

| # | Question | This spec assumes |
|---|---|---|
| 1 | **Default folders only.** `pages/1` serves a daemon whose base is `~/.synaps-cli` and whose run folder is `~/.synaps-cli/run`, with cards installed under `~/.synaps-cli/plugins/`. Named profiles work. A daemon started with `SYNAPS_BASE_DIR` or `SYNAPS_RUNTIME_DIR` gets no pages, because the host passes neither to an extension (§1.3). Is any daemon you use daily started that way? | No. If one is, the no-core way is a setting the user writes in the plugin's own config, as its own design |

---

## 12. The three example pages

These are what the mock shows and what R1a's fixtures hold. All data is invented, model names and hosts included. Each page is built in one call. A bound path has no typed value in any of them: it shows `—` until its source is read.

### 12.1 PR status: `pr-150`

Made by a builder in its own session, to stop being asked where the PR stands.

```
┌ facts · stats · 12 ──────────────────────────────────────────┐ ┌ chat · dock ─────┐
├ checks · list · 7 ──────────┬ rounds · list · 5 ──────────────┤ │ builder          │
├ gates · table · 12 ──────────────────────────────────────────┤ │ tail · NOW       │
├ left · markdown · 7 ────────┬ acts · actions · 5 ──────────────┤ │ composer         │
└──────────────────────────────────────────────────────────────┘ └──────────────────┘
```

| Block | Kind, span | Its values | Shows |
|---|---|---|---|
| `facts` | stats, 12 | Read: `pr` and `checks`, two files. Header: `2 sources` | State, review decision, checks passing, checks failing, lines added. Each tile names its file |
| `checks` | list, 7 | Read: `checks` | One row a check: its state, name and when it finished |
| `rounds` | list, 5 | Typed. It changes once a round, which is a real transition | One row a review round: the verdict, the head, the P1/P2/P3 counts |
| `gates` | table, 12 | Read: `gates`, a file the builder's gate runner writes | The seven gates: name, state, evidence, when |
| `left` | markdown, 7 | Typed | What the builder thinks is left, and the PR's address as text |
| `acts` | actions, 5 | — | Re-run bench, Ask for round 5, Merge when green (all `tell`) |
| `chat` | chat | — | The builder's session |

```jsonc
{"page":"pr-150","title":"PR #150","sub":"Ledger B2a: Live now",
 "sources":{
   "pr":    {"from":"file","path":"data/pr.json","every":10,"fresh":300},
   "checks":{"from":"file","path":"data/checks.json","every":10,"fresh":300},
   "gates": {"from":"file","path":"data/gates.json","every":5}},
 "ops":[
  {"op":"put","id":"facts","kind":"stats","title":"Where it stands","span":12,
   "body":{"tiles":[{"id":"state","label":"State"},{"id":"review","label":"Review"},
                    {"id":"pass","label":"Checks passing"},{"id":"fail","label":"Failing"},
                    {"id":"plus","label":"Lines added","fmt":"int"}]},
   "bind":{"tiles.state.value":"pr.state","tiles.review.value":"pr.reviewDecision","tiles.plus.value":"pr.additions",
           "tiles.pass.value":"checks|where:state=SUCCESS|count","tiles.fail.value":"checks|where:state=FAILURE|count"}},
  {"op":"put","id":"checks","kind":"list","title":"CI checks","span":7,
   "body":{"keys":{"id":"name","label":"name","state":"state","meta":"completedAt"},
           "states":{"SUCCESS":"ok","FAILURE":"bad","IN_PROGRESS":"working","PENDING":"waiting"},"rows":8},
   "bind":{"items":"checks"}},
  {"op":"put","id":"rounds","kind":"list","title":"Review rounds","span":5,
   "body":{"items":[{"id":"r3","label":"Round 3: NOT","note":"P1 0 · P2 2 · P3 0","meta":"9c41e02","state":"bad"},
                    {"id":"r4","label":"Round 4","note":"in review","meta":"d67b21a","state":"working"}]}},
  {"op":"put","id":"gates","kind":"table","title":"Gates","span":12,
   "body":{"columns":[{"id":"name","label":"Gate"},{"id":"evidence","label":"Evidence"},{"id":"at","label":"When","fmt":"time","align":"r"}],
           "state_key":"state","states":{"green":"ok","red":"bad","running":"working"},"rows_shown":7},
   "bind":{"rows":"gates.rows"}},
  {"op":"put","id":"left","kind":"markdown","title":"What is left","span":7,
   "body":{"text":"- **P2-2** needs an epoch check on the reply. On it.\n- The idle bench is the last gate still running.\n\nhttps://github.com/HaseebKhalid1507/synaps-desk/pull/150"}},
  {"op":"put","id":"acts","kind":"actions","title":"Actions","span":5,
   "body":{"buttons":[
     {"id":"bench","label":"Re-run bench","note":"Cancels the run in flight; a new one takes about 6 minutes.","do":{"tell":"Re-run the idle bench on the current head and update the gate when it reads."}},
     {"id":"round","label":"Ask for round 5","note":"Round 4 is still in review.","do":{"tell":"Ask shady for another round on the current head."}},
     {"id":"merge","label":"Merge when green","style":"danger","note":"The merge still goes through this chat's own permission prompt.","do":{"tell":"Merge #150 (squash) as soon as all seven gates are green. Tell me before you do."}}]}},
  {"op":"put","id":"chat","kind":"chat","title":"builder","body":{"session":"self"}}]}
```

- **Where CI comes from.** `pages/1` runs no command. The builder starts one small script in its own turn, through its own permission prompt: each minute it runs `gh pr view` and `gh pr checks` with `--json`, and renames each output into the page's `data/` folder. The script is the builder's. The page reads two files. (`gh`'s field names are as `gh` documents them, *unverified against the installed `gh`*.)
- **If the script dies,** both sources go `quiet` after their `fresh` of 5 minutes (`not written since 01:02`), with their last values at full ink. The page doesn't pretend CI is still being watched.
- **What it costs.** One call to build, and one turn to start the script. After that, one small call when a round lands or the builder's view of what is left changes.
- **Its powers.** None of its own. Three messages, each asked for, each naming the chat it goes to.
- **The PR's address** is text in `left`. `pages/1` opens no link (§2.8).
- **It ships** at R6b. At R5 it is the same page without its buttons and chat.

### 12.2 Cost dashboard: `cost-bella`

Made once, pinned, and read for weeks. Its chat is long gone, and it has no dock.

```
┌ facts · stats · 12 ──────────────────────────────────────────────────────────────────┐
├ budget · chart line · 8 ──────────────────────┬ limit · form · 4 ────────────────┤
├ spend · chart stack · 8 ──────────────────────┬ models · stats · 4 ──────────────┤
├ cache · chart line · 5 ────────┬ sess · table · 7 ───────────────────────────────┤
├ note · markdown · 12 ─────────────────────────────────────────────────────────────┤
└───────────────────────────────────────────────────────────────────────────────────┘
```

| Block | Kind, span | Its values | Shows |
|---|---|---|---|
| `facts` | stats, 12 | Read: `sum` (telemetry) and `here` (the daemon). Header: `2 sources` | Spend today, burn an hour, cache hit this hour, on bella. Then the live sessions in this folder and what they have cost so far |
| `budget` | chart `line`, 8, `s` | `mixed`: the line read from `month`, the mark kept by the user | The last 30 days' running spend on bella, against the user's limit |
| `limit` | form, 4 | The user's | One number, kept with the page (`save`) |
| `spend` | chart `stack`, 8, `l` | Read: `days` | Spend a day for 30 days, by model |
| `models` | stats, 4 | Read: `days` | Each model's 30-day total |
| `cache` | chart `line`, 5, `s` | Read: `cache` | Cache hit a day |
| `sess` | table, 7 | Read: `top` | The eight costliest sessions: title, model, requests, hit rate, spend |
| `note` | markdown, 12 | Typed | What moved, as the agent last wrote it |

```jsonc
{"page":"cost-bella","title":"Cost","sub":"Requests made on bella, the last 30 days",
 "sources":{
   "sum":  {"from":"telemetry","method":"telemetry.summary","params":{"host":"bella"}},
   "month":{"from":"telemetry","method":"telemetry.spend","params":{"group":"host","host":"bella","from":"-30d"}},
   "days": {"from":"telemetry","method":"telemetry.spend","params":{"group":"model","host":"bella","from":"-30d"}},
   "cache":{"from":"telemetry","method":"telemetry.cache","params":{"host":"bella","from":"-30d"}},
   "top":  {"from":"telemetry","method":"telemetry.sessions","params":{"sort":"cost","limit":8,"host":"bella","from":"-30d"}},
   "here": {"from":"daemon","what":"sessions","cwd":"."}},
 "ops":[
  {"op":"put","id":"facts","kind":"stats","title":"Now","span":12,
   "body":{"tiles":[{"id":"today","label":"Spend today","fmt":"usd"},{"id":"burn","label":"Burn an hour","fmt":"usd"},
                    {"id":"hit","label":"Cache hit, this hour","fmt":"pct"},
                    {"id":"live","label":"Live sessions in this folder","fmt":"int"},{"id":"lives","label":"Their cost so far","fmt":"usd"}]},
   "bind":{"tiles.today.value":"sum.now.spend_today","tiles.burn.value":"sum.now.burn_rate_per_hour","tiles.hit.value":"sum.now.hit_pct_1h",
           "tiles.live.value":"here|count","tiles.lives.value":"here|pick:cost_usd|sum"}},
  {"op":"put","id":"budget","kind":"chart","title":"The last 30 days against the limit","span":8,
   "body":{"plot":"line","series":[{"id":"spent","label":"Spent"}],"marks":[{"id":"limit","label":"limit"}],"unit":"$","h":"s"},
   "bind":{"x":"month.series.0.points|pick:0","series.spent.points":"month.series.0.points|pick:1|acc","marks.limit.y":"saved.limit.usd"}},
  {"op":"put","id":"limit","kind":"form","title":"The limit","span":4,
   "body":{"fields":[{"id":"usd","label":"Dollars in 30 days","type":"number","min":0,"value":"2400"}],"submit":{"save":true}}},
  {"op":"put","id":"spend","kind":"chart","title":"Spend by day","span":8,
   "body":{"plot":"stack","series":[{"id":"opus","label":"opus"},{"id":"sonnet","label":"sonnet"},{"id":"haiku","label":"haiku"}],"unit":"$","h":"l"},
   "bind":{"x":"days.series.0.points|pick:0",
           "series.opus.points":"days.series|where:key=claude-opus-4-7|first|pick:points|pick:1",
           "series.sonnet.points":"days.series|where:key=claude-sonnet-4-6|first|pick:points|pick:1",
           "series.haiku.points":"days.series|where:key=claude-haiku-4-5|first|pick:points|pick:1"}},
  {"op":"put","id":"models","kind":"stats","title":"By model, 30 days","span":4,
   "body":{"tiles":[{"id":"opus","label":"opus","fmt":"usd0"},{"id":"sonnet","label":"sonnet","fmt":"usd0"},{"id":"haiku","label":"haiku","fmt":"usd0"}]},
   "bind":{"tiles.opus.value":"days.series|where:key=claude-opus-4-7|first|pick:points|pick:1|sum",
           "tiles.sonnet.value":"days.series|where:key=claude-sonnet-4-6|first|pick:points|pick:1|sum",
           "tiles.haiku.value":"days.series|where:key=claude-haiku-4-5|first|pick:points|pick:1|sum"}},
  {"op":"put","id":"cache","kind":"chart","title":"Cache hit","span":5,
   "body":{"plot":"line","series":[{"id":"hit","label":"Hit"}],"unit":"%","h":"s"},
   "bind":{"x":"cache.daily|pick:day","series.hit.points":"cache.daily|pick:hit_pct"}},
  {"op":"put","id":"sess","kind":"table","title":"Top sessions","span":7,
   "body":{"columns":[{"id":"title","label":"Session"},{"id":"model","label":"Model"},{"id":"requests","label":"Requests","fmt":"int","align":"r"},
                      {"id":"hit_pct","label":"Hit","fmt":"pct","align":"r"},{"id":"spend","label":"Spend","fmt":"usd","align":"r"}],"rows_shown":8},
   "bind":{"rows":"top.rows"}},
  {"op":"put","id":"note","kind":"markdown","title":"What moved","span":12,
   "body":{"text":"Nov 14–17 ran 35% over the weekday mean: the B2 port had five workers up."}}]}
```

- **One host, said once and meant everywhere.** Every telemetry source filters `host` to `bella`, the machine the requests were made on. That isn't the machine the desk is connected to, and the page's sub says which it means. Leaving `host` out of all five would make it an all-hosts page, titled so. Design v1 filtered one source of five, and so mislabelled the rest.
- **Money is marked `API-equivalent`** by the desk on every dollar tile, axis and column read from telemetry: it is an estimate at list price, not an invoice.
- **What the folder's tiles are.** The sessions the daemon holds in this folder now, and the cost each has run up so far. They are not the folder's history and not today's spend, and their labels say what they are. Telemetry has no folder (C10).
- **A total says what it left out.** If the daemon sent no cost for a row, `Their cost so far` reads `3 of 5` beside its origin (§3.4). A row with no cost is never added as a zero (§3.2).
- **The limit.** Until the user keeps one, the chart draws no mark: the field shows the agent's 2,400 as a suggestion, and nothing is drawn as the user's that isn't.
- **The window is a span,** 30 days back from now, because a calendar month can't be cut right from here (§3.2, §11).
- **What it costs.** One call, once. Every figure but the note is read by the desk, from the channel Usage already reads.
- **Its powers.** None. It ships at R4, and its form at R6b.

### 12.3 Long-task war room: `b2-war-room`

Made by a foreman at the start of a four-hour run with five workers.

```
┌ facts · stats · 12 ──────────────────────────────────────────┐ ┌ chat · dock ─────┐
├ prog · chart line · 8 ────────────┬ workers · list · 4 ───────┤ │ foreman          │
├ log · log · 8 ────────────────────┬ acts · actions · 4 ───────┤ │ tail · NOW       │
└──────────────────────────────────────────────────────────────┘ │ composer         │
                                                                 └──────────────────┘
```

| Block | Kind, span | Its values | Shows |
|---|---|---|---|
| `facts` | stats, 12 | Read: `steps` (a file), `crew` and `me` (the daemon). Header: `3 sources` | Steps done of 48, failed, workers running, spend, context. Each tile names its source |
| `prog` | chart `line`, 8, `m` | `mixed`: two series read from `steps`, and the mark at 48 typed | Steps done against the plan, in ten-minute buckets |
| `workers` | list, 4 | Read: `crew`, the daemon's worker rows (at most eight) | One row a worker: its state, name and latest step |
| `log` | log, 8 | Read: `run`, the tail of the run's log | The last 200 lines, following |
| `acts` | actions, 4 | — | Pause (`halt`), Retry failed (`tell`), Ship (`tell`), Read now (`refresh`) |
| `chat` | chat | — | The foreman's session, to steer |

```jsonc
{"page":"b2-war-room","title":"War room","sub":"Ledger B2: 48 bands to GPUI",
 "sources":{
   "steps":{"from":"file","path":"data/steps.jsonl","read":"jsonl","lines":240,"every":2,"fresh":1200},
   "run":  {"from":"file","path":"data/run.log","read":"tail","lines":200,"every":2},
   "me":   {"from":"daemon","what":"session","session":"self"},
   "crew": {"from":"daemon","what":"workers","session":"self"}},
 "ops":[
  {"op":"put","id":"facts","kind":"stats","title":"The run","span":12,
   "body":{"tiles":[{"id":"done","label":"Steps done","unit":"of 48"},{"id":"failed","label":"Failed"},
                    {"id":"crew","label":"Workers running"},{"id":"cost","label":"Spend","fmt":"usd"},
                    {"id":"ctx","label":"Context","fmt":"tokens"}]},
   "bind":{"tiles.done.value":"steps|pick:done|last","tiles.failed.value":"steps|pick:failed|last","tiles.done.series":"steps|pick:done|tail:32",
           "tiles.crew.value":"crew.running","tiles.cost.value":"me.cost_usd","tiles.ctx.value":"me.stats.context"}},
  {"op":"put","id":"prog","kind":"chart","title":"Steps done","span":8,
   "body":{"plot":"line","series":[{"id":"done","label":"Done"},{"id":"plan","label":"Plan"}],
           "marks":[{"id":"all","y":48,"label":"48"}],"unit":"steps","h":"m"},
   "bind":{"x":"steps|pick:t","series.done.points":"steps|pick:done","series.plan.points":"steps|pick:plan"}},
  {"op":"put","id":"workers","kind":"list","title":"Workers","span":4,
   "body":{"keys":{"id":"handle","label":"agent","note":"step","state":"status"},
           "states":{"running":"working","completed":"ok","failed":"bad","timed_out":"bad","cancelled":"neutral"},"rows":8},
   "bind":{"items":"crew.rows"}},
  {"op":"put","id":"log","kind":"log","title":"Log","span":8,"body":{"rows":12},"bind":{"lines":"run"}},
  {"op":"put","id":"acts","kind":"actions","title":"Actions","span":4,
   "body":{"buttons":[
     {"id":"pause","label":"Pause","note":"The same as Esc in its tab. Workers finish the call they are in, then hold.","do":{"halt":true}},
     {"id":"retry","label":"Retry failed","note":"A third attempt is a step's last before it parks.","do":{"tell":"Retry the failed steps."}},
     {"id":"ship","label":"Ship","style":"danger","note":"Opening the PR still goes through this chat's own permission prompt.","do":{"tell":"Open a PR from b2-bands with what is done, and keep the run going on the branch."}},
     {"id":"reread","label":"Read now","do":{"refresh":true}}]}},
  {"op":"put","id":"chat","kind":"chat","title":"foreman","body":{"session":"self"}}]}
```

- **What it costs.** One call. The run's script appends a line to `data/steps.jsonl` every ten minutes and writes `data/run.log`; neither is the model's work. The foreman touches the page again only to say something a file can't.
- **Before the first line is written,** the steps tiles and the chart draw `—` and `reading…`. No tile ever shows a 0 that nobody read.
- **`steps` has a `fresh` of 20 minutes.** A run that stops writing shows `not written since 01:10` on the tiles and the chart, which is how a stalled run is told from a slow one.
- **The context tile** is the attached session's, so it reads only while this desk holds that session, in the dock or in a pane. Otherwise it is `— · not attached here`, not a stale number.
- **Its powers.** No grant: both files are in its own data folder. A halt and two messages, each asked for.
- **When the foreman compacts,** a desk that is attached sees it and the page follows (§4.2). If no desk was attached, a desk that opens the page afterwards sees `not in view from here · RECONNECT`. The click proves a single compaction. A four-hour run left alone has usually compacted more than once, and then the user asks the foreman to dock itself again, in one line.
- **When the run ends and the foreman's session closes,** the chart and the log keep their last read, the workers and the two session tiles go off (`its chat ended`), and the halt and the two messages are off. `Read now` works.
- **A worker waiting on a permission prompt** shows as `NEEDS YOU` in the dock, which opens the session at the real prompt. The page never answers it.
- **It ships** at R6b. At R5 it is its files, its chart and its log.

### 12.4 The states the mock's second pass shows

On the PR page or the war room: at rest; offered from a chip; listed in Ctrl P; the agent editing while it is open; `reading`; `quiet`; `stale`; `failed`; a path that doesn't match; `mixed` with its provenance list open; not connected; its chat ended; its chat not in view; its chat changed; `can't prove this is the page's chat`; `this chat moved on`; a total that left rows out; `input exceeds limit`. And the states with authority, each beside main's real authorize card: the file-access strip, and the one that follows a moved link; an ask naming its recipient; `look again`. §3.6 and §6.8 define them, and Appendix A tracks them.

---

## Appendix A. UI conformance: the mock against this spec

One list, kept current, so no fixture certifies a difference by accident. The contract is this document. `mock/NOTES.md` is the mock's own account, and every row of its table is here.

**Where the mock differs, and which wins:**

| # | The mock (first pass) | This spec | Wins |
|---|---|---|---|
| 1 | Asks "use none of the permission prompt's colours" (`card_d`, the accent's fill) | Those are the prompt's button colours on main (C5). The difference is the origin line, the words and the structure (§9.5) | The spec. The mock's claim goes, and its asks gain the origin line and the recipient |
| 2 | `TELLS FOREMAN`: the recipient named by the block's title | The recipient as the daemon knows it (§6.5) | The spec |
| 3 | "Runs as you", and a button that runs a slash command | `pages/1` runs no command (§2.4) | The spec |
| 4 | The PR page's `gh` sources, drawn as commands already allowed | Files a script of the builder's writes (§12.1). No command source | The spec |
| 5 | A figure under `reading…` | `—` until a read answers (§2.2) | The spec |
| 6 | One source mark a block | A mark a value on tiles and legends, and `mixed` (§2.2) | The spec |
| 7 | The head counts sources (`4 sources · 4 live`) | No count in the head that moves with values (§6.1) | The spec |
| 8 | The head says who made the page by a session's name | The origin zone holds only what the desk vouches for (§6.1) | The spec |
| 9 | The cost page is "synaps-desktop, the last 30 days" | Telemetry has no folder (C10): one host's, said so, with the folder's live tiles (§12.2) | The spec |
| 10 | A form that fills a message only, so the cost page has no form; or one that writes "a setting or file key" | A form tells the chat, or keeps its values with the page (§2.5). It never writes a setting | The spec |
| 11 | Block kinds named for what they show: `metrics`, `checks`, `rounds`, `gates`, `models`, `sessions`, `workers`, `md`, `buttons` | Eleven general kinds | The spec's kinds. The mock's names stay as captions, and the look it gives each is what the general kind should draw |
| 12 | Chart plots `pace`, `hit`, `progress`, at 132, 150, 212 and 232 px | `line`, `stack` and `bars`, with marks, at 132, 212 or 292 px | The spec |
| 13 | A review file in markdown and a glob of gate files as sources, read "on change" | No globs, and a markdown file can't be picked apart. "On change" is an open and `fstat` each `every` | The spec |
| 14 | A run's files under `~/.synaps/runs/b2/` | The page's own data folder, which needs no grant | The spec. The other path works, with a grant |
| 15 | A daemon source for "tasks" | The daemon has none. Steps come from a file | The spec |
| 16 | The head says "edited 2 min ago" | A clock time (F1) | The spec |
| 17 | A 32 px column gutter | Left to the UI gate | The mock: with no boxes, a narrow gutter runs two blocks' text together |
| 18 | Rows top-aligned | A row as tall as its tallest block | Either: there is no visible difference without boxes |
| 19 | One column under 1,100 px of pane | Two steps, at 900 and 560 px of content | The spec |
| 20 | A dock fixed at 440 px | Dragged between 360 and 520 px | The spec |
| 21 | The folded chat opens above its bar, to 400 px | Opens from its bar | Either |
| 22 | A new block prints behind a lip, 320 ms | A slice after the first (R3b) | The mock's, if the motion layer can do it as one cover over a cached block. Else the row's arrival |
| 23 | A changed value lit, τ 170 ms | The app's glow, 480 ms | The spec |
| 24 | The page mark turns `warn` or `err` | A dot on the tab | The spec's dot for "changed behind"; the mock's colours for trouble |
| 25 | A chip with `OPEN` and `PIN`, one line a later call | `OPEN` first; the grid, counts and `PIN` at R3b; a tool run's calls folded | The spec |
| 26 | A button that opens a link | Not in `pages/1`: a URL is text (§2.4, §2.8) | The spec |

**Not drawn yet, and needed before the slice that ships it:**

| State | Defined in | Before |
|---|---|---|
| The head's origin line and two zones | §6.1 | R3 |
| Page states: edit waiting, no lane, newer, damaged, deleted. Ctrl P's deleted rows, several of one name, and `remove for good` | §6.3, §6.8 | R3 |
| `reading`, `off`, `quiet`, a path that doesn't match, bad lines skipped, `n of m`, `input exceeds limit` | §3.4, §3.6 | R4, R5 |
| A tile's origin, a legend's origins, `mixed`, the provenance list, `API-equivalent` | §2.2 | R4 |
| **The file-access strip,** `NOT NOW`, denied, `REVOKE`, and the strip that follows a moved link | §3.7 | R5 |
| The chat's target and `SHOW THIS CHAT`; `checking…`; `RECONNECT`; `can't prove this is the page's chat`; `this chat moved on`; what the daemon opened and was let go; a long chat; `chat changed` | §4.2–§4.5 | R6a |
| **An ask** with its origin and recipient; `look again`; `reconnected · look again`; "don't ask again"; `couldn't send · RESEND`; `not sent · RESEND · DISCARD` | §6.5 | R6b |
| A form's `SAVE`; kept beside suggested; `this form changed`; changed on another desk | §2.5 | R6b |
| **The hostile fixtures,** each beside main's real authorize card | §9.8 | R5 for the strip, R6b for asks |

The mock's motion and frame notes are a browser's (`mock/NOTES.md`): they describe a look, and prove no budget of §8.
