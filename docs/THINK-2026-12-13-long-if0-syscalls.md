<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: syscalls that run long with interrupts off — the fix (r2, 2026-12-13)

Seat L. Design only; no code. SMP-core and core-memory: it changes when a syscall body can be preempted, adds
per-thread lock accounting that the context-switch path must keep right, and reworks `pmap`'s map loop. So it needs a
cross-family review before any build. The inventory it starts from is `docs/SURVEY-2026-12-07-if-off-syscalls.md` (on
`claude/tick-gap-witness`, `2540e3359`). Source references are to main `5b7db29a0` unless marked.

**r3** answers relay 935 (§13): MAP_REGION leaves "built now" for its own design read; the console write goes
forward with the primitive, with its measurement and window made exact; the shared service contract is stated as
rejecting no-window builds only, and the safety of a window is left to per-site tests; and the primitive gets its own
equivalence acceptance.

**r2** answered Janus's relay 910 (FAIL), `Plans/RETURN-2026-12-13-long-if0-syscalls-think-janus.md`. §12 maps each of
its items to where it is answered. In short:
- a window needs a resumable boundary, not just "no lock" (§3);
- the held-lock count covers every spin primitive, or the type is forbidden (§5);
- the release-build skip is containment, not success (§5.3);
- the off control is today's body, not today's helper (§8);
- every row has a falsifier that fails on today's code, or is moved to its own design read (§6);
- the default flip is a separate design with its own audit (§4).

## 1. The problem

A syscall enters at `IF=0`: SYSCALL's SFMASK clears IF, and `syscall_dispatch` never turns interrupts back on. A body
runs at `IF=0` from start to end unless it opts in. The opt-ins are `with_interrupts_enabled` (`arch/x86_64/mod.rs`),
`vfs_body_if_on` (`syscall.rs`), and a few direct flips that the survey lists. The survey found long bodies that never
opt in. A long `IF=0` body is a defect on real hardware whatever the 2026-12-07 stalls turn out to be:
1. **It can panic the kernel** (CP-64). A shootdown-ready CPU must ACK within the sender's 50 ms
   (`mm/tlb_shootdown.rs`, `SHOOTDOWN_FINAL_TIMEOUT_MS`). A body longer than that, on a ready CPU, panics the machine
   the first time another CPU unmaps.
2. **On the BSP it stops time.** The scheduler tick, PIC IRQ0 or the LAPIC timer, goes to the BSP only
   (`arch/x86_64/timer.rs`, `lapic_timer.rs`). A long body there stops preemption, futex and sleep expiry, and the
   input pump.
3. **It is latency the owner sees.**

## 2. What holds today (relay 910 item 1: PASS, with its qualifications)

- **The timer may switch away from kernel code** when IF=1. `on_tick` runs whatever ring was interrupted. It
  doesn't switch under `PREEMPT_DISABLE_DEPTH` or a handoff deferral, or when nothing else is ready
  (`sched/scheduler.rs`, `on_tick`). So an `IF=1` stretch inside a syscall *permits* a switch; it doesn't force one.
- **A thread preempted inside a syscall isn't freed raw** (OT-93, CP-95). It stays alive, finishes or unwinds its
  syscall, and exits at `leave_syscall`. The kill path after a resume must keep the existing rule that a killed
  thread doesn't park again (`scheduler.rs`, the must-not-park-after-kill checks).
- **The FPU is saved** by both timer stubs around their body.
- **The deadlock.** A holds a `SwitchMutex` and opens interrupts, and a tick schedules B. B enters a syscall at
  `IF=0` and spins for that lock (`sync/switch_mutex.rs`), so A can't run again. An interrupt handler that takes A's
  lock deadlocks the same way, even before another thread runs.
- **`IrqSafeMutex` disables interrupts while held**, but that's only the intended rule: an explicit `sti` inside
  its guard defeats it. So a window must check for it too (§5).
- **APs have no scheduler tick.** A window there services IPIs (shootdowns, reschedules) and nothing more.

## 3. When a window may open: a resumable boundary (relay 910 item 2)

"No lock held" is necessary, not enough. A window is legal only at a **committed, resumable operation boundary**:
every piece of state the operation touches is either private and owned by this thread for the whole suspension, or
published consistently, with every lifetime and ordering obligation met. This holds for the whole `IF=1` stretch,
callees included, not only at its start.

| # | Rule | The sequence it excludes |
|---|---|---|
| B1 | **No spin lock of any kind held** (§5's count is zero) | §2's deadlock |
| B2 | **Nothing half-published.** A page is initialized before it is mapped, a table before it is linked, an object's pinning reference taken before its key is published. A window comes only between complete publications | a sibling reads a page mapped before it was zeroed; a close frees an object published but not yet pinned (the creator-retain, install, release order at `syscall.rs`'s tensor create is the model) |
| B3 | **No unfinished invalidation.** A PTE cleared and a frame not yet safe to reuse may not span a window: the shootdown completes, then the frame is freed, as `pmap.rs`'s unmap orders them today. The sender's stack payload stays alive until every ACK. A remote shootdown *arriving* in the window is wanted | a frame reused while a stale translation still reaches it |
| B4 | **User access closed.** Each copy chunk closes its SMAP/AC interval, finishes its fault and partial-count handling, and drops any peer-frame borrow (`cross_pmap_copy`) before the window. Never a window inside a `with_user_access` closure (it refuses nesting, CP-49). After the window, mappings are re-acquired and revalidated; a fault after a good prefix reports the prefix | scheduling with AC set; a peer frame unmapped and reused under a held pointer (CP-99) |
| B5 | **No CPU-local assumption** across the window: no cached CPU id, no CPU-local guard, no local quiesce or readiness state. After the window, CPU-local state is re-read, since the thread may have been stolen to another CPU. `LocalShootdownQuiesce` is CPU-scoped, so a quiesced section never contains a window | a quiesced thread resumed on another CPU republishes the wrong readiness bit |
| B6 | **Kill-safe resumption.** After a window the thread may find its process killed. It finishes to its boundary, and a closure that can park keeps the must-not-park-after-kill rule | a killed thread parks for good |

Each window site states, in its comment, which of B2–B6 apply and why they hold there; B1 is checked mechanically
(§5).

## 4. Options

**A. Turn interrupts on at syscall entry** (Linux and FreeBSD do this; §9). It is the end state that lasts longest.
It needs a whole-kernel audit, and **the count in §5 is not that audit** (relay 910 item 4). A count of held locks
identifies neither which locks an interrupt handler also takes nor where they were acquired. If A holds a plain lock
with interrupts on and a handler takes the same lock, it deadlocks without any window check running. So A needs:
- an IRQ-safe classification of every lock, with a context check: a lock taken in interrupt context may only be taken
  elsewhere at `IF=0`;
- a preemption policy for ordinary spin-lock holders (no switch while the count is non-zero, for one);
- the mapping, user-copy and CPU-local audits that §3 does per site.

That is its own OT row, with its own falsifiers. B is a first stage toward it, not its audit.

**B. Windows at resumable boundaries in the long bodies** (chosen now).

**C. Leave the shootdown-ready mask** for a section that can't be split. It fixes point 1 of §1, not point 2. Spawn
uses it today. Last resort.

**Recommendation: B, starting with the primitive and two rows** (§6: MAP_REGION and the console write). Those two
have falsifiers the review passed and boundaries that are simple to state. Every other row gets its own design read
before its build, with the falsifier contract in §7. A follows, as its own design.

## 5. The primitive and the held-lock count (relay 910 item 3)

```text
irq_window()         // a brief window at a resumable boundary: enable, take pending interrupts, disable
with_irqs_on(f)      // a new IF-on stretch: f runs with interrupts on; the caller's IF is restored after
```

The existing `with_interrupts_enabled` is unchanged. Its callers keep today's behaviour, and §8's control depends on
that.

### 5.1 What the count covers

A per-thread count of spin locks held. Every spin primitive in the kernel counts, or may not be used:

| Primitive | Uses on main | Counted by |
|---|---|---|
| `SwitchMutex` (incl. `lock_ordered`, `try_lock` success) | 124 declarations | acquire and every release path, the switch token included |
| `IrqSafeMutex` | 44 | **counted once**, through its inner `SwitchMutex`. The wrapper adds nothing, and the nesting is symmetric on every path |
| `TicketMutex` (the capability graph's `CAP_GRAPH` among them) | 7 | its guard, the same way |
| raw `spin::Mutex` | 32 files, e.g. `atrium/buffer.rs`'s `present_serial`, the net stack's tables (the heap's is the one exception, below) | **migrated** to a counted `sync::SpinMutex` (a newtype that counts) in the primitive's build; afterwards a CI lint forbids `spin::Mutex` and `spin::RwLock` in `kernel/src` outside `sync/` |
| `spin::Once` / `spin::Lazy` (an initializer another thread waits on, CP-82) | 33 files | through counted wrappers in `sync/`: the count is held while an initializer runs, so an initializer can't open a window. The same lint forbids the raw types |

A lock the count can't see can't be held at a window because, after the migration, no such lock exists; the lint
keeps it that way. One audited exception: the heap's raw lock (`mm/heap.rs`, `IrqSafeHeap`) is only ever taken inside
`without_interrupts` and never held across a call out of the allocator, so no window can run under it. It stays raw,
named in the lint's allow-list with that reason, since counting it would put an atomic in every allocation. Lockdep's exemptions (unordered locks, a full
table) don't carry over: the count is a safety predicate, not a diagnostic.

### 5.2 Keeping the count right

- **Owner.** Per thread, keyed by the acquiring thread. The scheduler advances the current thread's id before the
  switch token releases the scheduler lock (`scheduler.rs`, the switch paths). So every release decrements the key
  stored at acquire, never the current thread's.
- **Exactly once.** A guard's drop decrements once. The switch token is consumed by value and releases once. A guard
  that is `forget`-ed must call the release explicitly, and the debug build asserts there is no underflow. Lockdep's
  idempotent bit-clear doesn't carry over: an integer must be decremented exactly once.
- **Interrupts.** A handler borrows the interrupted thread's count. Everything it acquires is released before it
  returns, and `on_tick` asserts that the count equals the value it had on entry before it may switch. The counter
  is a per-thread atomic, reached without the scheduler lock (no recursion).
- **Before the scheduler runs** (boot, no current thread), windows are refused and the count is kept in a boot slot.
- **Cross-thread release** happens only through the switch token, with the stored key. `SwitchMutexGuard` stays
  `!Send`.

### 5.3 What a skip means (the release build)

If the count isn't zero at a window, debug builds assert. Release builds **skip the window**:
- for `irq_window()`, nothing happens;
- for `with_irqs_on(f)`, `f` still runs exactly once, at the caller's IF;
- the skip is counted (`irq_window_skipped`) and logged, rate-limited.

A skip is **containment, not success**. It introduces no new deadlock, but it keeps today's defect: that call has no
bounded service time, and a shootdown can still time out. Every test requires zero skips, and a skip in a gate run
fails it. "Never a deadlock" in r1 overstated this: it means no *new* window-under-lock deadlock, nothing more.

## 6. Per syscall (relay 910 items 5 and 10)

**Built under this design: the primitive (§5, with §8's equivalence acceptance), then the console write.**

| Syscall | The boundary | Falsifier (fails on today's code) | Review class |
|---|---|---|---|
| `SYS_WRITE` to the console (`serial.rs`'s `write_bytes`, 256-byte chunks) | Between chunks: each chunk's user copy is closed, its output written under SERIAL and the fb CONSOLE lock, and both released (`syscall.rs`'s chunk loop; `serial.rs`, `drivers/fb/console.rs` guards). The position in the user buffer is private | A 1 MiB write to the real console with the durable log sink off, so no sink I/O can park. Before the body, a futex waiter is armed, and its deadline is recorded on **calibrated, ordered TSC** reads (the waiter's resumption is read the same way). The deadline must fall between the body markers; a late wake can't move it. Pass: lateness (resumption minus deadline) ≤ the bound, fixed here before any build compares: **two ticks plus 2 ms** (the futex expires on ticks, so its granularity is part of the bound). The off build runs the same workload against the same bound and must fail it. **Shootdown leg (§7), same body:** CPU 1 sends shootdowns spread across the write, with the body's CPU in the target set. Pass: every one ACKed, and the largest service gap (body ends included) ≤ **5 ms** on TCG, fixed here before any build compares. One 256-byte chunk to the serial port and the framebuffer console is well under that. If the primitive's acceptance run measures a chunk above 1 ms, the dispatch halves the chunk size rather than raise the bound. Today: woken only after the write, so lateness is the rest of the body, and the gap is the whole body | contained, once the primitive has passed its own acceptance (relay 935 item 10) |

**`SYS_MAP_REGION` / `SYS_VM_MAP` is out of "built now"** (relay 935 item 5). r2's batch design reserved the range
and zeroed privately, but it did not publish whole. After the first batch is mapped and the lock dropped:
- a sibling thread sharing the address space can see the mapped prefix;
- it can unmap that prefix with `SYS_VM_UNMAP`, which has no ownership check, so A returns a range with a hole;
- an OOM rollback then has to tell frames the sibling already freed from frames A still owns.

Its own design read must choose one of these:
- **whole-range invisibility:** the population is unreachable until a commit, for example built in tables not yet
  linked, with the range refused by unmap and protect until then;
- **incremental publication:** publication by batch, stated, with reservation-aware unmap and protect, and a rollback
  that owns exactly what it mapped.

It also needs these tests: forced prefix-unmap and prefix-protect schedules, a successful return, OOM, frame
identities, quota, and cursor and guard-page behaviour. A hardware walker never sees many leaf stores at once, even
today, so "atomic visibility" is not claimed as an existing property. Its review class stays core memory.

**Each with its own design read before any build** (the review found their r1 falsifiers incomplete). The falsifier
each must carry:

| Syscall | What its design must settle | Its falsifier (must fail on today's code) |
|---|---|---|
| `SYS_MAP_REGION` / `SYS_VM_MAP` | the publication unit and the visibility allowed (above), unmap and protect against a reservation still being populated, and rollback ownership | the service contract (§7) **plus** the per-site safety tests above, including a sibling's prefix unmap during the call and a retained-translation oracle (§7) |
| `SYS_SPAWN` | today it is quiesced (`LocalShootdownQuiesce`) through the ELF build, so remote shootdowns already succeed by excluding it; windows need the quiesce narrowed to the page-table install (B5) | BSP tick and co-runner progress **inside the ELF-copy interval** (markers); readiness evidence during the copy; the child's image and zero tail byte-identical |
| `SYS_TENSOR_CREATE`, `SYS_TENSOR_WRITE` | two legs: CREATE allocates, zeroes and copies; WRITE copies; both copy from user first (B4 per chunk) | each leg separately: valid mutable handles, actual bytes copied, body markers, a co-runner and the largest gap inside the copy, a data oracle and the partial-fault result |
| `SYS_BUFFER_CREATE`, `SYS_GPU_COMPUTE_SUBMIT_BLUR` | a dedicated zero-fill boundary; the blur's CPU path and its driver-present fallback are separate, and the fallback holds `COMPUTE_IO_GATE` over its row loops today (CP-18: serialization must stay) | a zero-fill leg with valid dimensions; both blur paths with pixel equality against today's output; the gate's scope proven unchanged or redesigned |
| `SYS_SEND` / `RECV`, `SYS_PIPE_WRITE` | the channel guard is held across the whole copy, so a per-page window breaks B1 even after the peer pmap guard drops; a per-call cap is the IPC owner's decision first; PIPE_WRITE is a separate staged design. Likely SMP-core (parked-peer ownership) | per path: a copy-interval co-runner test at the decided cap, with close, kill and partial-transfer behaviour proven after the scope change |
| `SYS_MODEL_LOAD`'s build | the preloaded-model and IF-on I/O paths run before the build, so a whole-call check passes today | a non-preloaded model, a marker bracketing **only** the hash and copy, including one large single weight (the hash itself windowed inside, not only between tensors) |
| `SYS_FB_PRESENT` | `ab8004061` is instrumentation, not windows: `present_serial` (a raw spin lock, migrated by §5.1) and the framebuffer closure are held over every row. A row-band window needs a new serialization design first | a large-damage blit, fixed against off, with pixel and epoch checks and a co-runner inside the blit |
| `SYS_MOUNT`, `SYS_INSTALL_RUN` | separate volume-read and hash intervals; the installer takes a `SwitchMutex` around claim I/O, so every lock acquired inside a proposed stretch is audited, not just the entry locks | mount and install as separate legs, each with its own interval markers; the bundle hash bracketed alone |

`SYS_INFER_RUN` and `SYS_GENERATE` already run their long parts IF-on.

## 7. The falsifier contract every row meets (relay 910 item 6, relay 935 item 6)

**What this contract proves, and what it doesn't.** The shared contract below rejects a build with **no** window, or
with a window too rare: an IF-off body can't take a tick pending inside its markers, and an early window followed by
a long tail fails the largest-gap bound. It does **not** prove that a window is **safe**. A window that publishes half a
range, or frees a frame before its remote invalidation completes, can service every shootdown on time. So every row
also carries per-site safety tests for the classes it introduces (§10). For any row that frees or remaps, that
includes a **retained-translation oracle**: a sibling keeps a translation into the page while its ACK is held back,
and the frame must not be reused before the ACK. That oracle comes with a deliberately wrong-order control, which
frees first and must fail.

- **Markers:** a body-start and a body-end marker in test builds; all evidence is taken inside that interval.
- **Shootdowns:** spread across the body, counted against actual targeted IPIs and their ACKs. **The body's CPU must
  itself be in the target set**: an empty or other-CPU target set is no evidence of its service. The largest service
  gap includes body-start → first service and last service → body-end, and **its numeric bound is fixed in the row's
  design before any build is compared**. Zero timeouts alone isn't the pass: an early window can ACK while a later
  unchanged stretch still runs 60 ms.
- **Independent clock:** deadlines and co-runner progress are judged on calibrated, ordered TSC reads (`rdtscp`, or
  `lfence; rdtsc`), calibrated once at boot. `refclock` calibrates counter deltas against reference hardware; it is
  not itself the deadline clock. Each row names which counter it reads. Never on ticks alone.
- **Quiesced bodies** (spawn): the control can't time out, because readiness is withdrawn, so the discriminator is
  tick progress and readiness inside the interval. No fabricated timeout.
- **Short bodies** (under 50 ms on TCG): a test hook leaves a tick pending inside the markers and asserts it is taken
  at a verified window. The hook doesn't enable IF itself, and a tick taken after the end marker isn't credited.
  Random arrival can miss a brief call.
- **The window itself takes interrupts:** `irq_window()` is `sti`, at least one instruction past STI's
  interrupt shadow (a `nop`), then `cli`. A bare `sti; cli` would take nothing.
- **Zero skips** in every leg.
- **Host KAT on the production bookkeeping** (not a model of it):
  - nested acquisitions of each primitive;
  - `try_lock` success and failure;
  - an interrupt-handler acquisition attributed to the interrupted thread;
  - the switch from A to B with A's release counted to A and nothing taken from B;
  - the token consumed exactly once;
  - underflow and overflow;
  - a thread key reused after the thread exits.
- **Guest tests** for what a host test can't reach:
  - a timer switch inside a window;
  - a kill while a thread is preempted in a window;
  - a thread stolen to another CPU across a window;
  - SIMD state across the new window path.

## 8. The kill-switch, and what "off" equals (relay 910 item 7)

The feature is `syscall-irq-windows`.
- **Off:** `irq_window()` compiles to nothing. `with_irqs_on(f)` runs `f` once at the caller's IF, so it does **not**
  turn interrupts on. The existing `with_interrupts_enabled` is unchanged in both builds. The caller's IF is restored
  in every case, nested uses included.
- **Each row's restructuring is behind the same feature.** MAP's reserve-then-batch loop has a `cfg` twin: the
  current single-guard loop, verbatim, is the off build (when MAP's own design comes). So off runs today's body,
  failure behaviour included, not today's helper around a new body.
- **The primitive's own acceptance (relay 935 item 7, before either row lands).** The count and the lock, `Once` and
  `Lazy` migration are in both builds, so on/off row results can't isolate a regression common to both. So the
  primitive build proves its functional equivalence with main's locks on its own, using the production KAT plus the
  guest timer, switch, kill and steal tests. It covers:
  - mutual exclusion, and acquire and release ordering;
  - a failed `try_lock`, which restores IF as `IrqSafeMutex::try_lock` does today;
  - IRQ-state restoration;
  - `Once` and `Lazy` initialization, completion and poison behaviour;
  - the switch token's release order;
  - thread-key and boot lifetime;
  - the allocator exception.

  It also audits the public guard traits and every explicit-unlock or forgotten-guard call site. Binary and timing
  equality are not claimed.
- **What off does not equal:** the held-lock count, and the migration of raw spin locks to counted ones, stay in
  both builds. They are the primitive's own change, and its tests cover them. The control therefore shows the row's
  behaviour with the windows and the restructuring off; it isn't binary-identical to main, and the PR says so. If a
  row's restructuring can't sensibly be twinned, that row narrows the claim in its own design read.

## 9. Prior art (principle only; nothing vendored), checked 2026-12-13

| Source (pinned) | Licence | What it shows |
|---|---|---|
| Linux `09a36f3815fa2b8b490d085bd52abe1817fe9b25` (head 2026-12-13): `include/linux/entry-common.h` enables interrupts before syscall work; `kernel/sched/core.c`'s conditional scheduling checks the resched state and the IRQ state | GPL-2.0 (headers and entry), GPL-2.0-only (scheduler core) | syscalls run interrupts-on; long loops yield at points that are legal by the preemption count, which tracks preemption and interrupt context, **not** a count of mutexes held. Non-RT spin locks disable preemption while held |
| FreeBSD `fc71b89d21ee2ef577faf1854315ed46e490c81a` (head 2026-12-13): `sys/sys/systm.h` and `kern_switch.c` (critical-section depth defers preemption), `kern_synch.c`'s `maybe_yield`, `amd64/exception.S` (interrupts on at syscall entry) | `kern_switch.c` BSD-2-Clause; `systm.h`, `kern_synch.c` BSD-3-Clause; `exception.S` a three-clause BSD header | a per-thread depth gates preemption (it is not disabling interrupts), and `maybe_yield` is a voluntary scheduling call, not a lock validator |

Pins and licences are from relay 910's own check (Janus fetched the raw sources, 2026-12-13). I relied on them, not
on memory, and copied nothing. The analogy is only that a depth gates a yield point; our count gates a window. Neither
upstream is the model for A's lock classification, which §4 leaves to its own design.

## 10. Pitfall classes (relay 910 item 8): introduced, relied on, or guarded

| CP | Exposure here | Discriminator |
|---|---|---|
| CP-64 (long `IF=0` while shootdown-ready) | **guarded**, per row | §7's shootdown leg with the largest-gap bound |
| CP-2, CP-37, CP-56 (a spin wait that needs this CPU's interrupt; a lock taken both preemptibly and at `IF=0`; IF discipline at one lock only) | **introduced** by any window, **guarded** by B1 and §5's complete count | the KAT's interrupt-handler attribution, and a guest test that forces a window holding a counted lock: debug asserts, release skips and counts (control: count disabled, which must deadlock or time out) |
| CP-49 (SMAP across a switch), CP-99 (user copy fault recovery) | **introduced** by copy-loop windows, **guarded** by B4 | a guest test that unmaps the user source during the window between chunks: the copy reports the good prefix, no frame is reused under a pointer |
| publication and refcount (B2) | **introduced** by any row that publishes across a window; **not** by the console write (it publishes nothing) | per row, in its own design read: MAP's forced prefix-unmap and prefix-protect schedules and its visibility rule (a zero-bytes check alone passes a half-published range, relay 935 item 8); for tensor create, the close and kill interleaving against its pin-before-install order |
| invalidation order (B3) | **relied on**, unchanged by the console write; **introduced** by any row that frees or remaps across a window | the retained-translation oracle with a delayed ACK and a wrong-order control (§7), per such row |
| CPU-local state across migration (B5) | **introduced**, **guarded** | the guest steal-across-a-window test |
| the count's own bookkeeping (owner, token) | **introduced** | the host KAT (§7) |
| CP-18 (single-in-flight device) | **introduced** as well as relied on, if the blur's gate scope changes | the blur's own design read must name a runnable discriminator: submit, wait and complete serialized across the changed scope |
| SIMD state across the window path | **relied on** (timer stubs save it) | a guest test with live vector registers across `irq_window()` |
| CP-95 (kill of a thread Ready in a syscall) | **relied on** | the existing kill control, plus §7's kill-in-window test |
| CP-93 (the return decided at `IF=0`) | **relied on**: every window closes before `leave_syscall` | code reading at each site |
| CP-16 (wake path with a foreign lock held) | N/A **only** where a site proves no foreign lock is live through the whole stretch and its wake path | per site |
| CP-82 (a lazy-init `Once` waited on at `IF=0`) | **guarded**: an initializer holds the count (§5.1) | the KAT |

## 11. For the PM

1. **Build order.**
   - The primitive first (§5), SMP-core, with a cross-family lens: the count, the migration of raw spin locks with
     the lint, and the host KAT and guest tests of §7.
   - The primitive's own equivalence acceptance (§8) passes before any row lands.
   - Then the console write, contained.
   - Every other row of §6, MAP_REGION now among them, gets its own design read first.
2. **Option A** (interrupts on at entry) is its own OT row, with its own design and audit.
3. **The channel copy cap** is the IPC owner's decision, before its row.
4. **The exact IF=0 measurement** stays parked (relays 726, 737). §7's markers and gap bound are per row and don't
   need it.

## 12. Relay 910, item by item

| Item | Verdict | Where answered |
|---|---|---|
| 1 | PASS | §2, with its qualifications: a window permits a switch, the BSP tick may be the LAPIC's, a killed thread is left to unwind, and `IrqSafeMutex` is an intended rule, not a guarantee |
| 2 (resumable boundary; publication, invalidation, user access, CPU-local, kill) | FAIL → | §3, rules B1–B6 with the sequence each excludes (MAP has since moved to its own design read, §13) |
| 3 (every spin primitive; owner; exactly once; interrupts; the skip's meaning) | FAIL → | §5.1 (every primitive counted or forbidden by lint), §5.2, §5.3 |
| 4 (the count is not A's audit) | FAIL → | §4: A as its own design, with what it needs |
| 5 (a falsifier per row) | FAIL → | §6: two rows built with passed falsifiers, sharpened; the others with the falsifier each must carry, behind their own design reads |
| 6 (the shared test is not enough) | FAIL → | §7 |
| 7 (off ≠ today) | FAIL → | §8 |
| 8 (introduced classes) | FAIL → | §10 |
| 9 (licences and pins) | FAIL → | §9, with relay 910's pins and the corrected licences |
| 10 (routing) | FAIL → | §6's review class column: MAP is core memory, and IPC is likely SMP-core; §11 |

## 13. Relay 935, item by item

| Item | Verdict | Where answered |
|---|---|---|
| 1, 2, 3, 4, 7, 9, 10 | CLOSED | unchanged; item 7's "(f)" equivalence proof is now the primitive's acceptance (§8), and item 10's admission order is in §11 |
| 5 (MAP doesn't publish whole; a sibling can unmap the prefix; rollback ownership) | OPEN → | §6: MAP moved to its own design read, with the choice it must make and the schedules it must test. The console row's measurement is now exact: calibrated, ordered TSC; the deadline recorded before the body and inside the markers; a bound fixed in advance; the same bound for the off control |
| 6 (the contract rejects no-window builds but not unsafe windows) | OPEN → | §7: what the contract proves, stated; the gap's ends, the target-set rule, the bound fixed in advance; the window's interrupt-shadow instruction; per-site safety tests with the retained-translation oracle and its wrong-order control |
| 8 (discriminators that don't prove their class) | OPEN → | §10: B2 and B3 marked per row (not introduced by the console write); MAP's visibility schedules and the tensor pin interleaving required in their own design reads; CP-18 marked introduced with a runnable discriminator required |
