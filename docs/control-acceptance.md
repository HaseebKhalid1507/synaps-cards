# App control: manual acceptance gates

`docs/control.md` §6 asks the clock canary to cover suspend and resume, and a
wall-clock change, on macOS. A hosted CI runner can do neither, so CI covers
what it can (the deployed clock APIs, fresh ids, the relay's lane and a relay
restart on macOS: `clock-canary-macos` in `.github/workflows/ci.yml`) and the
rest is this gate. It is an explicit exception to §6's test placement (Shady's
review of #26, G2), not evidence that these cases already pass.

## Gate M1: suspend, resume and a wall-clock change (macOS and Linux)

**Owed before D2 is approved.** Run on a real Mac (and a Linux laptop) with
the cards plugin built from the head under review, `extension.cards.control`
on, and the daemon running. Record the commands' output in the D2 PR.

```sh
SD=synaps-desk                 # or <plugin>/target/release/synaps-desk
# 1. Before: an id, its boot tag, and the relay's boot.
RID=$($SD request-id); echo "$RID"
$SD info                       # note relay_boot via a hello, below
python3 - <<'PY'
import json, os, socket
s = socket.socket(socket.AF_UNIX); s.connect(os.path.expanduser("~/.synaps-cli/run/synaps-desk-control.sock"))
s.sendall(b'{"id":0,"method":"hello","params":{"role":"cli","protocol":1}}\n'); print(s.recv(4096).decode())
PY
# 2. Suspend for at least 2 minutes (macOS: pmset sleepnow; Linux:
#    systemctl suspend), resume, then:
RID2=$($SD request-id); echo "$RID2"
# 3. Set the wall clock an hour ahead (macOS: sudo date; Linux: sudo
#    timedatectl set-time), then mint again, and set it back:
RID3=$($SD request-id); echo "$RID3"
# 4. Resend the first id: it is still fresh, or expired, by the boot clock
#    alone (never by the wall clock).
$SD --request-id "$RID" state
```

**Pass when:**
1. The three ids carry the same boot tag (the second field), across the
   suspend and the wall-clock change: neither is a new boot.
2. Their ms (the third field) grow across the suspend by at least the time
   asleep (the monotonic clock counts sleep), and the wall-clock jump moves
   them by no more than the seconds the commands took.
3. Step 4 answers by the boot clock: `unknown_outcome: expired` once mint + 15
   minutes has passed on that clock (suspend included), otherwise the call's
   ordinary answer, and never `bad_request` (from the future).
4. The relay is still bound after resume (same `relay_boot`), or, if the
   daemon reloaded the extension meanwhile, a new `relay_boot` on the same
   path, and the desk redials it within its backoff (1 s up to 30 s).

**If it fails:** if the boot tag changes across a wall-clock change (macOS's
`kern.boottime` is wall-clock based), revise the tag's source in the contract
(`cards_spec::control::rid`) rather than this test: Shady's G2 ruling.
