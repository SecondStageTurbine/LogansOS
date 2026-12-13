<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 912 — serial print ring THINK reread

Reviewer: chad. Date: 2026-12-13. **Overall: OPEN; revise before BUILD.**

Reviewed `docs/THINK-2026-12-13-serial-print-ring.md` on
`claude/serial-print-ring-think` at exactly
`520986c4d6099c28a287d25f86d5ac9dfd495dda`, the fetched branch tip. Its parent is
the rebased r1 `bd5c48d24`; the revision changes only the THINK. Compared all eleven
items in relay 902's `Plans/RETURN-2026-12-13-serial-print-ring-think-chad.md`.
Kernel/host references below are from fetched main `050fda216`. THINK references
always mean the reviewed commit, not this RETURN branch.

**Verdicts:** 1 OPEN, 2 OPEN, 3 OPEN, 4 OPEN, 5 OPEN, 6 CLOSED, 7 OPEN,
8 OPEN, 9 OPEN, 10 CLOSED, 11 CLOSED. Items 1 and 11 were previously passes;
item 1's requested probe-visibility follow-up still needs a lifecycle rule.
Section 16 is a useful response map, but its claims need the qualifications below.

**1. OPEN — cost corrections are closed; the absent-UART probe report can disappear.**

`docs/THINK-2026-12-13-serial-print-ring.md:29-58,98-117,559-562`.
Checked the approximate 260.4 microseconds per wire character / 20.8 ms per
80 wire characters, pipeline headroom, BS/DEL expansion, remote lock wait,
unmeasured hardware status, and QEMU shorthand. Those corrections are closed.
The two scratch patterns, restoration of the original scratch value, all-ones
LSR rejection, and independent mirror policy are now explicit and sound.

Concrete remaining sequence: boot without a UART; `serial::init` probes and emits
the proposed normal result before the first print. Main calls serial init at
`kernel/src/main.rs:618`; the framebuffer mirror starts only at `:744-746`.
`kernel/src/drivers/fb/progress.rs:204-206` discards writes while inactive.
`kernel/src/log/block_sink.rs:547-552` likewise returns when no sink is installed.
Thus the sole early `uart: com1 absent ...` report reaches neither recipient and
cannot appear in the promised boot photo or later sink. Persist the probe result
and replay/report it when each configured recipient becomes ready, with a test
that installs the sink and mirror after the absent result. Calling `_print` once
at init is insufficient; disabled recipients need no delivery promise.

**2. OPEN — bounded ordinary producers and most IRQ rules are specified; activation contradicts boot order.**

`docs/THINK-2026-12-13-serial-print-ring.md:129-134,154-184,188-254,428-429`.
Checked short copied commits, Acquire/Release byte ownership, a counted drop
after the 16-microsecond `RING` acquisition budget, release of `RING` before
trying `DRAIN`, and the single `DRAIN` then `RING` nesting order. Normal printers
do not wait behind a long drain. CPU 0 is named as the tick drainer. UART presence
plus two observed tick increments gates ring activation; a missing timer retains
sync mode. These answer the corresponding r1 omissions.

Checked boot-time BSP-only IRQ routing, disabling unused RX/status interrupts,
the tick-only `serial-stdin` choice, one IIR read, the stated 16-byte ISR budget,
empty-ring IER clear/recheck, and the tick backstop for a lost THRE edge. These
replace the RX-caused IIR loop from r1. The routing invariant matches
`kernel/src/arch/x86_64/ioapic.rs:135-161`.

Concrete activation failure: main starts APs at `kernel/src/main.rs:922`, then
calls `sched::init_bsp` at `:935`. That function starts the LAPIC timer or programs
and unmasks the PIT at `kernel/src/sched/scheduler.rs:376-398`. At the promised
pre-AP mode store, CPU 0 has not yet established those two ticks. Waiting there
cannot satisfy the prerequisite; switching after ticks occur instead invalidates
the claim that no concurrent sync call can straddle the store. Specify either a
changed, reviewed boot order or a synchronized handoff that quiesces legacy
`SERIAL` writers before `DRAIN` becomes UART owner. Keep IRQ routing before APs
separate from that later mode transition.

Clarification, not an additional fail: the clear/recheck's instruction to "push"
at `:237` must share the original ISR's remaining 16-byte budget; it must not
start another load after the first load exhausted that budget. The hard bound at
`:250-251` should govern this branch too.

**3. OPEN — whole-call formatting and oversized handling contradict the stated contract.**

`docs/THINK-2026-12-13-serial-print-ring.md:123-146,167-170,258-271,384-396`.
Closed subpoints: a record is explicitly a print call rather than a logical line;
small records publish only after their complete copy; sink/mirror order is now
honestly allowed to differ; a normal serialized consumer resumes a partial
record; the acquired critical path retains drain ownership across backlog and
its own output.

Concrete oversized sequence: `Display` writes 513 bytes, then recursively prints
an oversized diagnostic, then returns `fmt::Error`. At byte 513 the proposed
writer takes IRQ-safe `DRAIN`, writes the buffered prefix, and continues executing
arbitrary `Display` while holding that lock with IF off (`:136-141`). The nested
oversized call now waits on the same lock until its counted drop, and the outer
error cannot retract bytes already sent. Consequently "before any lock", "no
lock held", and "if the format fails, nothing is published" do not apply to this
case. A slow formatter also defeats a bound derived just from copied bytes.
Choose an explicit compatible oversized-format contract and storage strategy;
do not claim arbitrary-length single-pass atomic rollback using only a 512-byte
buffer and immediate streaming. Include overflow-then-error and nested-format
cases in the model.

There is also an explicit whole-call regression: CPU A calls `write_bytes` with
1024 bytes; it commits its first 512, CPU B commits a kernel record, then A commits
the second 512. Section 4 expressly permits this (`:144-145`), contrary to its
one-call record definition and this relay's requirement that oversized calls go
synchronously and whole. Send that borrowed byte slice whole while it is still
valid, or obtain an explicit change to the required atomic unit. Its size is
already known; it needs no second formatting pass.

The busy-`DRAIN` critical fallback at `:394-396` explicitly accepts interleaved
bytes. That exception must not be presented as whole-record ordering or allowed
to defeat terminal ownership; see item 4.

**4. OPEN — terminal sites are covered on paper; the claim does not revoke in-flight UART ownership.**

`docs/THINK-2026-12-13-serial-print-ring.md:273-352,388-399`.
Checked all requested sites: all four debug exits through `write_debug_exit_port`,
the trap-in-trap writer before its raw output, K3 power-off, the reset chain,
error-halt callers before `cli`, panic in every feature-on build, and NMI/fatal
`dump` before diagnostics. Checked bounded `RING`/`DRAIN` acquisition, capture of
committed `H`, draining only through `H`, abandonment without reading unowned
ring bytes, a per-wire-byte cap, a cumulative closing line, and a bounded bit-6
TEMT wait. These are substantial improvements over r1.

The requested interleavings distinguish working arbitration from remaining gaps:

- **Two CPUs enter terminal paths:** A wins the `TERMINAL` CAS; B sees another
  owner and halts. This arbitration works for competing terminal claimants; it
  does not by itself quiesce an ordinary writer already active on another CPU.
- **A print is in flight at freeze:** if it is only copying under `RING` and
  releases within 1 ms, the fence waits, then includes its committed end in `H`;
  that part works. Instead pause A mid-copy after its admission check. B freezes,
  times out waiting for `RING`, captures the old `H`, drains and closes. A resumes,
  completes its pre-freeze copy, publishes beyond `H`, releases `RING`, and takes
  its inline `DRAIN` path. There is no stated terminal check at that point to
  prevent transmission of the supposedly abandoned late record.
  In another variant, A already owns `DRAIN` for an oversized or critical write
  when B claims. B's 10 ms drain wait expires and it emits its marker and final
  lines lock-free. A has never entered a terminal path: it remains live and
  resumes UART writes concurrently. The CAS does not revoke A's previous UART
  permission. A closing line can be followed or split by A's old write. The
  critical fallback can likewise bypass the freeze because it takes no `RING`.
  Tick/IRQ drainers and all direct/sync writers need an ownership/revocation
  rule too, including entry to the legacy mode. An admission check alone is
  insufficient.
- **Panic inside the owner's drain:** A has claimed the terminal state and holds
  `DRAIN`, then faults/panics. Section 8 step 4 correctly says not to reacquire
  its own lock; the nested path should abandon and emit panic through the capped
  writer. But the same-owner rule also says an idempotent repeat "only waits for
  TEMT" (`:327`), without distinguishing an unfinished drain from a completed
  fence. There is no phase distinguishing claimed, draining, emitting, and
  sealed, or rule for superseding the old terminal kind. Specify the nested
  emergency transition, marker, and prohibition on resuming the interrupted
  writer; then demonstrate it with `panic_holding_drain`.

Define ownership for every actual UART access and a bounded takeover protocol.
An unacknowledged live writer cannot be assumed stopped because its lock timed
out. If exclusive takeover cannot be established, state and visibly classify
that transcript as unreliable rather than promise no interleaving/reopening.

The closing boundary is also premature: `finish(Power)` emits its one cumulative
closing line, returns, and the owner prints K4/reset/final diagnostics while
other CPUs can add `after_close` drops. The repeated `finish` only waits TEMT,
so the old line is neither last nor cumulative through those later drops.
Separate acquisition/drain from final sealing within the terminal protocol;
emit final owner records, then the authoritative closing counts, then TEMT
immediately before each irreversible action, including each attempted reset.

The numeric total-time bound also needs wire-byte accounting: `:313-320` budgets
16 KiB as about 4.27 s healthy / 8.5 s stuck, while the legacy encoding retained
at `:431-432` expands each BS/DEL into three transmitted bytes. A backlog made
mostly of those bytes can approach three times that wire work (minus record
headers). State whether the ring stores expanded bytes or input bytes and budget
accordingly. ISR/FIFO and terminal per-byte caps must count actual transmitted
bytes, including expansion, rather than treating one input byte as one UART byte.

**5. OPEN — class reserves and consumer markers are present, but the reserve is reusable only after consumption.**

`docs/THINK-2026-12-13-serial-print-ring.md:354-399,484-495`.
Checked the 12 KiB user limit, kernel limit of 16 KiB minus 256 bytes, separate
class/contended counters, consumer emission after flood-then-silence, ordering
after accepted records and before a new accepted record, and the four named
overflow tests. These close the r1 "wait for another print" omission.

Concrete reserve-exhaustion sequence: hold `DRAIN` on A. Fill to the kernel
admission ceiling, then drop a kernel record to open episode 1. B's next attempt
commits its marker from the 256-byte reserve and closes that episode, but its
own record still cannot fit. That drop opens episode 2. More attempted prints
repeat "commit marker, fail record" while no consumer frees bytes. After enough
iterations the supposedly reserved 256 bytes are occupied by previous markers;
there is no space for the next marker. The design specifies no admission rule
for this state and can neither guarantee the marker nor its claimed fit rule.

Keep pending episode deltas until the marker can be committed safely, and define
when a new episode may begin relative to marker consumption and successful
admission. Include ring headers and the maximum encoded marker length in the
reserve budget. Test repeated failed admissions while an earlier marker remains
queued, not just one drop followed by a successful print. Item 4 also applies
to critical output bypassing the ring.

**6. CLOSED — the old sync-mode equivalence error is corrected.**

`docs/THINK-2026-12-13-serial-print-ring.md:403-443,500-505`.
Checked the default-off feature preserves all seven named legacy bodies; runtime
sync calls the legacy writer instead of enqueueing into a finite ring. Thus the
r1 17 KiB enqueue/truncation counterexample no longer applies in sync mode.
The proposed comparison uses the actual legacy BS/DEL wire transformation and
accounts for the added terminal closing line. The model case list includes NUL,
invalid UTF-8, wrap, partial-line calls, simultaneous producers, synchronous
insertion, terminal backlog, and overflow. RX ownership and the other raw bodies
are included in the audit. This closes the prior contract/test-plan item, not
evidence that the unbuilt model or kernel passes. Activation and terminal
handoff still have the separate OPEN findings in items 2 and 4.

**7. OPEN — the pacing clock and IRQ split are corrected; the timing witness is not a handshake yet.**

`docs/THINK-2026-12-13-serial-print-ring.md:445-495`.
Checked refusal of a zero/unverified TSC rate with a specific failure, common
wire-time pacing with host bytes preserved, the honest polling/backstop scope,
a separate IIR/IER/self-IPI THRE model, and a THRE leg with serial tick draining
disabled. Checked pinned CPUs, no timed sink/mirror/ISR printing, a specific
`reason=tick_gap_periods` control failure, the host-stall caveat, and the extra
masked-IRQ, silence, overflow, oversized and SMP legs.

Concrete missing witness: CPU 1 stores `HELD`, then performs its print before
CPU 0 is scheduled. It releases the lock before CPU 0 attempts acquisition.
CPU 0's later small lock wait says nothing about contention during that print.
Pinning and CPU 1's one-way flag do not prevent this; there is no sampler ACK
before step 3. Require a per-round attempt/ACK protocol and reject a round that
did not witness the sampler attempting the held lock.

Also, an IF-off print can have **no tick sample inside its interval**. For the
legacy control's approximately 21 ms print, comparing only pairs "inside the
print intervals" can yield an empty set precisely when service was suppressed.
Specify bracketing tick timestamps (last before through first after), observed
tick-count deltas, required samples, and how empty/missing data fails. The
control must fail on the measured gap, not on a missing witness or another
failure. These definitions are needed before this is a reliable discriminator.

**8. OPEN — the exit choke point is corrected; two suite runs do not establish preservation of all evidence.**

`docs/THINK-2026-12-13-serial-print-ring.md:188-214,301-305,329-352,497-505`.
Verified main's single `write_debug_exit_port` at
`kernel/src/test_harness.rs:45440-45448`, `debug_exit` at `:45466-45474`, the
two q7c direct users at `:13758,13773`, and the recursive trap exit at
`:11487-11501`. Fencing inside that choke point fixes the direct-exit bypass;
replacing the trap's raw writes before reaching it is explicitly planned.
The raw-user audit, negative controls, reboot/power and multi-boot cut points,
and feature-on plus forced-backlog suite runs are all now required. They are
necessary validation, not runs that have happened.

Concrete remaining loss even on unpaced QEMU: A holds `DRAIN` and is paused;
B emits ordinary 512-byte kernel records at IF=0, repeatedly failing its inline
`try_lock(DRAIN)`. With 4-byte headers, 31 such records consume 15,996 bytes;
the next 516-byte record exceeds the 16,128-byte kernel ceiling. The last
PASS/INFO proof can be that dropped call. Fast THRE does not help B while A
owns the drainer, so `:190`'s "ring can't grow from prints alone" claim is false
under SMP contention. The closing counter cannot reconstruct the proof token.

Existing callers print PASS **before** `debug_exit`/the new fence (for example
`kernel/src/test_harness.rs:45433-45437`). The claim that the owner's final PASS
is made after `finish` does not move these calls. Define which evidence records
must bypass ordinary loss and fence their emission. Add contention and flood
cases where those actual matcher-required INFO/PASS records would otherwise be
dropped; testing only a final backlog does not test rejected admission. The
terminal takeover gaps in item 4 remain relevant to both suite configurations.

**Uncooperative termination:** the limits at `:341-352` are now honest. A host
kill, unexpected triple fault, or external reset cannot run the fence. The host
can see a prefix of already-drained records, a partial wire record/FIFO tail,
no terminal PASS/FAIL, and no closing line. A pending ring suffix or loss marker
can be entirely absent; the host must report termination/incomplete evidence,
not infer success from silence or a drop count.

For ordinary debug-exit scenarios, a host-timeout kill cannot become PASS merely
because an earlier token was printed: main returns an error on timeout at
`tools/xtask/src/main.rs:23209-23231`; normal passing also requires debug-success
status at `:23464-23474`, BEGIN and exactly one PASS at `:27426-27464`, and any
scenario-specific tokens (e.g. PASS plus INFO at `:23870-23881`). An unexpected
reset/triple fault cannot substitute that debug-success status either. Keep
these requirements, and audit the distinct expected-reset/multi-boot matchers
rather than claim they inherit the ordinary rule.

There is still no general completeness check: the closing line is explicitly
ignored (`:321-322`). A normal successful exit with BEGIN/PASS and all matched
tokens already sent can be accepted after a capped UART failure loses the
closing suffix or unasserted diagnostic tail. Thus passing the matcher does
not prove a complete transcript. State that distinction and require closure/
loss-policy checks wherever complete serial evidence is claimed. Fault-inject
truncated or missing final frames and closure, and verify each termination class
cannot be silently upgraded to a pass.

**9. OPEN — consultation is present and factual corrections landed; some "Guarded" rows overclaim.**

`docs/THINK-2026-12-13-serial-print-ring.md:507-525`;
`docs/concurrency-pitfalls.md:48-57,115-122,150-159`.
Checked CP-69's readiness rule; CP-72/75's removal of the RX/IIR loop; CP-76's
correct BSP-only boot-routing invariant; CP-109's explicit NMI/fatal handling;
cursor ownership; and the added lock-order, publication, emergency-ownership,
and empty/IER rows. The r1 factual errors about IOAPIC serialization and NMI
panicking first are corrected.

Remaining concrete counterexamples: the CP-2/3 bounded-work claim at `:511`
still admits the oversized `Display` executing arbitrary code with `DRAIN`/IF
off (item 3). CP-105 and emergency ownership at `:517,523` still permit the live
old drainer to write after another CPU closes (item 4). The "real-UART-only path"
guard at `:525` relies on a timing witness that can miss its interval (item 7).
Update these guard claims with the corrected protocols and discriminators;
the presence of rows alone does not close their reachable counterexamples.

**10. CLOSED — prior-art provenance and scope are corrected.**

`docs/THINK-2026-12-13-serial-print-ring.md:527-555`.
Checked all eight rows against relay 902's pinned primary-source findings.
The table now supplies exact commits, snapshot committer dates and licenses,
and honestly attributes those pins to the earlier review instead of pretending
they identify the author's unpinned r1 reads. The 8250 header is GPL-2.0+;
FreeBSD's synchronous kernel console is distinguished from tty interrupt TX and
msgbuf storage; Hermit's deferred-buffer limitation is retained; Asterinas,
Redox and the specifically named Theseus basic driver are not generalized into
deferred-console precedents. `check_present` is correctly described as available
in 0.10 and already listed in 0.8.1. The unsupported absolute claim about other
projects' evidence is replaced by this repository's own requirement.

Fresh primary-source reads confirmed Linux's two-frame-time/fallback poll and
all-ones rejection, FreeBSD's bounded `ns8250_putc` outside the Hyper-V exception,
Hermit's 512-byte deferred buffer and unchecked panic guard, the crate changelog,
and the named Linux/FreeBSD/Asterinas/Redox/Theseus console/driver source paths.
The broader license/date findings remain those explicitly recorded in relay
902; no implementation code was copied and no new upstream runtime result is
claimed.

**11. CLOSED — the five review decisions are adopted.**

`docs/THINK-2026-12-13-serial-print-ring.md:576-586`.
Checked configurable 16 KiB with evidence before increasing it; separate kernel,
user and contention accounting plus reserves; unchanged 38400 baud; mirror
availability independent of UART presence; and a separate crate migration with
a small reviewed probe/capped backend here. Removing a recursion flag is sound
for the small-record path that formats without locks; item 3 identifies why that
reason does not yet cover oversized streaming. No new decision is needed on the
five questions.

Ran: fetch; dispatch and queue reads; exact-commit THINK, parent/diff and prior
RETURN inspection; line-numbered source reads of boot/timer initialization,
serial entry points, mirror/sink readiness, IOAPIC routing, power/reset,
test-exit paths and host matchers; pinned upstream primary-source HTTP reads.
Semantic-search health was unavailable; used direct reads. Browser retrieval of
upstream raw files failed; direct HTTP retrieval succeeded. Did not run a build,
QEMU, hardware timing, a close-gate, or model/scenario tests. All scenario results
in this THINK remain proposed validation. No disk reclaim performed. Only this
RETURN is changed on its review branch.

Cleanup: no throwaway checkouts/worktrees or build outputs were created; nothing removed.
