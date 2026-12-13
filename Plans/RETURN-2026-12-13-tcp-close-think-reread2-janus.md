<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: tcp-close-fin THINK narrow reread

Reviewed `docs/THINK-2026-12-07-tcp-close-fin.md` at `7f59858ae` (r3), the requested endpoint of `e7a2b12e3..7f59858ae` on `backup/tcp-close-fin`. This was a design-only reread; I changed no code and ran no build, host test, or QEMU run. I read the named commits directly. The semantic-search API was unavailable, so I used direct file reads.

## Relay 840's five open items

1. **OPEN — close table vs RFCs.** The state table now covers SYN-SENT, SYN-RECEIVED, simultaneous close, TIME-WAIT, and data arriving after close (`docs/THINK-2026-12-07-tcp-close-fin.md:53-81`). However, it explicitly keeps `TIME_WAIT_TICKS` at 10 seconds and says this is not RFC 1122's 2×MSL (`:80-81`); it does not resolve the original RFC requirement that active close remain in TIME-WAIT for 2×MSL. Concrete sequence: actively close; receive the peer FIN and enter TIME-WAIT; let the proposed 10 ticks expire before 2×MSL; then receive a delayed segment from the old connection or accept a new SYN on the reused four-tuple. The described protection has expired before 2×MSL, so this remains unresolved against the cited RFC requirement.

2. **CLOSED — close ordering and reuse of the FIN path.** The design now requires K1's per-socket `tx` serialization for send data, shutdown FIN, close FIN/RST, and revoke RST, and specifies acquiring `tx` before `inner`, recording FIN state under `inner`, then queueing before releasing `tx` (`:94-112`). This addresses the send-before-FIN race and sequential duplicate FIN concern identified in relay 840. It is explicitly contingent on K1 landing first.

3. **CLOSED — orphan lifecycle.** The revision specifies atomic reservation capped at 64, timer feature and units, all terminal paths, TIME-WAIT protection after deadline RST, retained-memory/accounting bounds, and RST cleanup for accepted-but-unclaimed connections (`:118-159`). These answer the five lifecycle holes from relay 840 at design level.

4. **CLOSED — lock order, context, and concurrency classes.** The pitfall map now states the lock order and deadline path, IF-off tick context, bounded tick work, object drops outside locks, and discriminators for send/close, stale tick snapshots, expiry vs exchange, cap contention, and slot release (`:207-219`).

5. **CLOSED — scenario control and teardown timing.** The off control now asserts expected absence of FIN/RST and zero orphans across applicable legs; added cases cover data after close, TIME-WAIT input, and simultaneous close (`:186-205`). Graceful-close teardown waits for peer exchange or bounded orphan expiry before checking baseline, while revoke and listener RST paths remain immediate (`:168-177`).

## Previously passed items

The revision introduces nothing that conflicts with the two parts passed in relay 840. The smoltcp survey still makes the same cited close/abort and licence claims; FreeBSD remains expressly design-only and unread, and Linux remains principle-only (`:236-245`). The kill-switch still says feature-off preserves today's close behavior, with no FIN, orphans, or TIME-WAIT input rule, and the build remains after K1 (`:181-184`, `:7-12`).

No throwaway checkout/worktree or build output was created, so none was removed.
