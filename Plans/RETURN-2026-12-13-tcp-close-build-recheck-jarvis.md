<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 885 — TCP close build recheck — OPEN

Reviewed `backup/tcp-close-fin-build` at exactly `6bf7def6d`, range
`1240b32ca..6bf7def6d`. Read both the previously unread `46c3c5734` and the
fix round `46c3c5734..6bf7def6d`, and compared with relay 874's RETURN.
References are to `6bf7def6d` unless explicitly marked `origin/main`
(`8281fcbad`). K1 is a prerequisite, not a newly reviewed implementation.

The double admission, owner ledger, reset header and several weak legs are
fixed. The retained-byte claim, exchange-completion retirement/lock-order
claims, and the particular exit/kill mutation discriminator remain open.
Item 7 distinguishes the requested literal main equivalence from equivalence
to the already supplied K1 base; it identifies no new K1 regression.

## 1. Double close and real syscall legs — CLOSED

`kernel/src/net/tcp.rs:654` samples `orphan` under `inner`, with `tx` already
held. The short circuit at `:655` reserves neither bytes nor a ledger slot
again for an existing orphan. Only the first admission writes the deadline
(`:673`). Closing-state rows send no second FIN
(`kernel/src/net/tcp_close_logic.rs:89`). Terminal-state closes delete without
another reservation. Release cannot make a live closing socket appear newly
unreserved: every release path has first reached CLOSED or TIME-WAIT.

`kernel/src/arch/x86_64/syscall.rs:7051,7058` shares the actual syscall body,
including handle release followed by explicit object close (`:7059,7073`).
C1 calls it at `kernel/src/test_harness.rs:51768`; C1b installs two handles
and closes both through it (`:51779,51783,51786`). The expected line requires
one slot after each close, no second FIN, and zero after completion
(`tools/xtask/src/main.rs:27561`). These legs now cover the actual double-call
path. They perform the closes at the same clock value, so preservation of the
first deadline is established by the source guard, not a timed C1b assertion.

## 2. Ledger, terminal races, and tick work — OPEN

**Ledger and exactly-once release: CLOSED by source inspection.** The fixed
ledger admits at most 64 globally and 16 per owner, with both counts changed
under its single mutex (`kernel/src/net/tcp_close_logic.rs:98,101,150,169`;
`kernel/src/net/tcp.rs:657,700`). Failed admission selects reset/delete
(`tcp_close_logic.rs:77`; `tcp.rs:659`). The connection's atomic swap at
`tcp.rs:699`, rather than the ledger's owner count, prevents two terminal
callbacks from releasing the same reservation. A second release for an owner
who still owns another socket would otherwise consume that other slot; the
ledger alone does not enforce per-connection release.

Completion clears retained segments under `inner`, then removes/releases
(`tcp.rs:1990,2000,715`). Peer RST sets CLOSED and takes the transmit queue
before the same cleanup (`:1824,1827,1832`). Data reset uses the hand-off
(`:1858`); deadline closes under `inner` (`:580,584`); both finish through
`:610,637`. Identity-checked removal is repeatable (`:1224`).

| Pair of ends | Why the reservation is released once |
|---|---|
| Completion / peer RST | `inner` orders terminal state updates; both cleanups share the swap. |
| Completion / data reset | An already requested reset may still run after completion, but cannot obtain a second successful swap. |
| Completion / deadline | Completion first makes expiry's state check a no-op; expiry first makes receive see CLOSED. Both eventual cleanups use the swap. |
| Peer RST / data reset | RST's cleanup and an already pending reset can both remove; only one releases. |
| Peer RST / deadline | RST first makes expiry a no-op; expiry first retains its cleanup even if RST releases first. |
| Data reset / deadline | `tx` serializes serving; pending expiry outranks reset (`tcp.rs:1203`), and any later cleanup shares the swap. |

Host tests now exercise ledger release, both caps, contention, and byte
admission (`tools/action-logic-tests/src/lib.rs:908,927,941,970`). They do not
execute the kernel's atomic latch or those six races.

**Retained-byte/work claim: OPEN.** Admission checks
`snd_nxt - snd_una` (`tcp.rs:657,2523`), not the bytes actually retained in
`unacked`. Partial ACKs advance `snd_una` but remove a segment only when its
whole end sequence is acknowledged (`:1874,1879`). Retransmission clones its
whole original payload (`:2026,2032`); expiry takes and drops the whole queue
(`:584,992,638`).

Concrete input using ordinary socket-send sizes: after growing the congestion
window sufficiently, send 2048 bytes, ACK 2047 of them, then send 31 more
2048-byte segments and one 2046-byte segment without further ACKs. There are
65,535 outstanding data sequence numbers, so close admits the orphan; its
queued payloads total **67,582 bytes**, plus the FIN. The next due tick copies
all 67,582 payload bytes, and expiry drops those payload allocations. The
2048-byte sends are permitted by `kernel/src/net/socket.rs:22` and
`kernel/src/arch/x86_64/syscall.rs:6833`. No sequence wrap or malformed ACK is
needed. Larger direct `send_stream` segments increase the discrepancy.

Thus outstanding sequence space is capped, but the asserted 64 KiB retained
payload/copy/free bound and the derived 4 MiB aggregate payload claim
(`tcp_close_logic.rs:102`) do not follow. This is not a claim that every tick
is unbounded: nonempty segments consume sequence space, and bounded send sizes
give a larger calculable bound. Account for retained payloads (including a
partially acknowledged front segment), segment overhead and retained queue
capacity before claiming the stated memory/work bound. `TICK_BUDGET` limits
socket visits (`tcp.rs:1695,1734`), not bytes copied within a visit. A deadline
also remains eligibility for service, subject to the rotating visit and a
successful `try_tx` (`:1702`), rather than an unconditional wall-clock bound.

## 3. TIME-WAIT exclusion and retirement — OPEN

The new **deadline** retirement is coordinated correctly:
`kernel/src/net/tcp.rs:1022` removes the identity-matched connection and
inserts TIME-WAIT while holding `CONNECTIONS`; if a replacement already owns
the tuple, no entry is inserted. `insert_connection` holds that same lock
while consulting TIME-WAIT (`:1314,1326`), refuses passive admission with Busy
(`:1329`), and removes the entry only for SYN-SENT active admission (`:1331`).
This closes the old remove/insert gap for that retirement path, and fixes the
unconditional supersession in `46c3c5734`.

**Exchange completion still bypasses it.** FIN-WAIT-2 plus peer FIN, or
CLOSING plus its FIN ACK, sets TIME-WAIT and calls `insert_time_wait` under
`inner` (`tcp.rs:1968,1974,1985`). Only afterwards does
`end_orphan_if_done` take `CONNECTIONS` to remove the socket (`:2000,721`).
Concrete sequence: an orphan is in FIN-WAIT-2; receive processes its peer's
FIN, inserts the TIME-WAIT entry at `:1985`, then is delayed before `:2000`.
The same tuple is in both tables, and a concurrent active insertion returns
Busy at `:1315`, before reaching its supersession rule. With a still-handled
socket closed by `shutdown_write`, completion leaves this two-table state
until that socket is explicitly closed, because `:716` declines non-orphans.
Consequently the promised universal one-step retirement is not implemented.

Precision: the old socket in this example is already in the terminal
TIME-WAIT state. I found no supported-path interleaving that installs a new
ESTABLISHED connection beneath this entry: the old connection still blocks
insertion until removal, and admission then checks the entry atomically.
The defect established here is the uncoordinated completion path and its
observable Busy window, not a demonstrated stale entry over a replacement
ESTABLISHED socket. No peer segment removes an entry: input only reads it or
refreshes its deadline (`:2250`); supersession is the local admission operation.

## 4. Refused SYN reset and SYN|ACK — CLOSED

`kernel/src/net/tcp.rs:2265` now sends RST|ACK, SEQ 0,
ACK `SEG.SEQ + payload_length + 1`, with wrapping sequence arithmetic and no
payload. This is the reset form for a refused SYN without ACK, including SYN
data, in [RFC 9293 §3.10.7.1](https://www.rfc-editor.org/rfc/rfc9293.html#section-3.10.7.1).
For example, SYN SEQ 9000 without data produces ACK 9001; a SYN whose SEQ is
the maximum 32-bit value produces ACK 0. SYN|ACK maps to Drop, with RST taking
precedence (`kernel/src/net/tcp_close_logic.rs:209`). Neither deletes the entry.

C10 requires the ACK flag and ACK 9001 (`test_harness.rs:52045`); the host test
requires SYN|ACK to drop (`action-logic-tests/src/lib.rs:1019`). C10 does not
assert SEQ 0; that part is checked from the wire constructor's arguments, not
claimed as mutation-tested by C10.

## 5. Receive/TLS destruction and stated lock order — OPEN

**The receive/TLS fix is CLOSED.** Graceful close takes those objects out under
`inner` (`kernel/src/net/tcp.rs:677`), returns `Served::Orphaned`, releases
`tx` at `:561`, then drops them at `:617`. Deleted parts similarly reach
`:638` outside those guards. A `TxGuard` releases its transmit guard before
serving a handed-off request (`:1216`).

**The universal lock-order claim is OPEN.** The same FIN-WAIT-2/peer-FIN input
from item 3 takes `inner` at `tcp.rs:1847` and then `TIME_WAITS` through
`:1985,2217`. It has neither released `inner` nor acquired `CONNECTIONS` as
the design's section 6 requires. The deadline path follows the newly stated
order, but normal completion does not. In addition, the literal statement
that no lock is taken under TIME-WAIT omits the reaper's cursor mutex:
`:1676,1677` calls `round`, which takes `cursor.lock()` at `:1756`.
I found no reverse-edge deadlock in these paths; these are concrete deviations
from the promised order, not an asserted lock cycle.

## 6. Real paths and previously surviving mutations — OPEN

The requested paths are now real: C4/C5 spawn a user process with the socket
handle, execute SYS_EXIT or call `terminate`, and reap it
(`kernel/src/test_harness.rs:51727,51733,51825`). C8 installs a NetDial parent
and revokes it (`:51908,51926,51928`). C13 fills TIME-WAIT and checks an actual
completion at the cap (`:52097`); C14 advances ticks and records disappearance
(`:52115`). Exact on/off summary matching is enforced at
`tools/xtask/src/main.rs:27300,27561,27562`.

| Previously surviving change | Would the revised leg fail? Source result; kernel mutations not executed |
|---|---|
| Remove exit's `drained.close_net()` | **Still survives C4.** `process.rs:5304` is followed by `drop(drained)` at `:5323`; `Detached::drop` calls `release` (`:2086`), whose `release_net` closes it anyway (`:2064,2312`). C4 waits until reap is finished before examining FIN. |
| Remove kill's `drained.close_net()` | **Still survives C5.** `process.rs:6746` has the same fallback at `:6761`. The leg waits for completed termination/reap. To distinguish early socket release, observe it before the fallback drop, rather than only after teardown. |
| Remove FIN retransmission | **Fails C6:** `test_harness.rs:51844` counts retransmitted FINs, and the expected count is 20. |
| Move the deadline from 60 to 65 ticks | **Fails C6:** it records the first reset's tick (`:51849`) and requires `rst_at:60`, not 65. |
| Remove ancestor-revoke routing to reset | **Fails C8:** the actual parent revoke must produce RST (`:51928`); ordinary graceful close would produce FIN. |
| Remove FIN-WAIT-2 data reset | **Fails C9b:** it first requires FIN-WAIT-2, then requires RST and zero orphans after payload (`:51951,51963,51972`). |
| Remove peer-RST orphan cleanup | **Fails C9c:** after injected RST it requires zero orphans and no connection (`:51978,51980`). |

Removing *all* socket release during exit/kill would now fail C4/C5. That is
different from the specific early-`close_net` mutations described in relay
874, which the fallback still masks. This remaining discriminator gap is the
reason item 6 is OPEN; the new tests do improve real-path coverage.

C13 requires `cap:1024/skip:1/no_tw`; C14 requires `60`. Their evidence is
source-only here. They do not schedule the completion/insertion race in item
3, and C1b does not separate its two closes with clock ticks.

## 7. Feature off versus main — OPEN as literally requested

The **TCP-FIN-feature delta is CLOSED**, as in relay 874: without it,
`kernel/src/net/tcp.rs:125` selects 10 ticks, the cap/overflow branch at
`:2220` is absent, and the TIME-WAIT input rule is absent (`:1468`). With K1
also off, `:490,1360` is main's direct silent-close/removal path. Main has
10 ticks and uncapped insertion (`origin/main:kernel/src/net/tcp.rs:122,1507`).

However, turning off **only** `tcp-close-fin` does not imply that the close
path is exactly main's. The supplied off scenario explicitly keeps K1
(`kernel/Cargo.toml:2357`); that selects `tcp.rs:499,533`, not main's
`origin/main:kernel/src/net/tcp.rs:413`. Concrete interleaving: a sender holds
`tx`; another caller closes the socket. The off control sets a pending close
and returns while the old state remains visible, until the sender releases
`tx`. Main's close instead sets CLOSED under `inner` immediately. This is
pre-existing K1 behavior from the supplied base, not introduced by the fix
round. The accurate guarantee is equivalence to the same K1 configuration
with this feature absent, or main's close when K1 is absent too. TIME-WAIT's
off length and absence of a cap are exactly main's in either configuration.

## 8. Design sections 6 and 9, and required prior art — OPEN

The pitfall bank and dated/licensed survey are present
(`docs/THINK-2026-12-07-tcp-close-fin.md:290,314`). The survey distinguishes
semantic precedent from copied code, and explicitly labels the FreeBSD row
as literature rather than a fetched implementation (`:329`). No third-party
code is added. I rechecked the reset rule against the primary RFC; I did not
repeat the whole earlier implementation survey or reopen the excluded
remote-fill design question.

Sections 6 and 9 accurately describe idempotent admission, per-owner/global
ledger limits, deferred receive/TLS drops, the shared syscall body, actual
process/revoke legs, and the new cap/time legs. But they do not fully match:

- Section 6's CP-54 bound (`:296`) fails for item 2's partial-ACK/send input;
  the helper's claimed 4 MiB retained-payload bound fails for the same reason.
- Section 6's lock order (`:294`) and section 9's universal one-step retirement
  claim (`:354`) fail for item 3's FIN-WAIT-2 completion sequence. Only the
  deadline path calls the new coordinated retirement helper.
- The host release test named at `:299,304` tests owner-ledger arithmetic;
  it does not test idempotent kernel close, the atomic orphan swap, or racing
  terminal callbacks. This is a proof-attribution gap, not a newly established
  double release.
- Section 9's "today's close bit for bit" (`:344`) needs the K1 configuration
  qualification in item 7. The off TIME-WAIT constants/cap claim itself holds.

## Verification and limitations

- Fetched origin and read the standing dispatch and exact relay 885 line.
  RETURN branch starts at `origin/main` (`8281fcbad`); only this RETURN is added.
- Semantic-search health was unavailable; used direct file reads.
- Ran `cargo test -p action-logic-tests`: **21 passed**, including nine TCP
  tests. After restoring mutations, all nine TCP tests passed again.
- Independently ran five host mutations: remove global cap condition, remove
  per-owner cap condition, suppress total decrement on release, bypass byte
  admission, and treat SYN|ACK as refused rather than dropped. **All five
  were detected by their corresponding host tests.** Restored the exact source
  after each. These are my executions, not the seat's reported runs.
- From `kernel/`, ran `cargo -Zjson-target-spec check --features
  neo-test-tcp-close-fin` and the corresponding `neo-test-tcp-close-fin-off`
  check: **both passed**, with warnings. `git diff --check
  1240b32ca..6bf7def6d` passed.
- **Not run:** QEMU/in-guest on/off scenarios, any kernel-leg mutation,
  linked-kernel/ISO boot, or close-gate. QEMU was unavailable. The kernel
  discriminator results and interleavings above are source conclusions, not
  runtime reproductions. I do not adopt the seat's runtime claims as mine.

Cleanup: removed this relay's `.relay-885-review` worktree, its build output and temporary logs, and pruned worktree metadata; no output was created outside the worker folder.
