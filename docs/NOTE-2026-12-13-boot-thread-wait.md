<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# The boot thread's wait for user processes, in every test kernel (B-17)

The design note for `docs/BACKLOG.md` B-17. That row arrives with #249; this note is written against main
`469e4f42e` with #249's change in mind. The build is on `claude/b17-boot-wait`, stacked on #249's head
`79404d038`: `6cabfb5da` (the change) and `b6809191d` (relay 1014 F1, the fallible park). Revision 4 answers
relay 1014: section 2's loop table, section 3's capacity and `tick_preempt_ring3` items, section 6's
pitfall table and section 7's run results.

## 1. The finding

While user processes run, the kernel's boot thread waits for them in a loop like this:

```rust
while process::any_user_process() {
    sched::yield_now();      // without `wait-multiplex`
    sched::reap_and_drain();
}
```

`yield_now` leaves the thread Ready, so on the boot CPU (CPU 0) it is runnable for the whole session: one
more thread in CPU 0's rotation, and a cost per turn that follows the host. #249 found it as tid 6 in
`tick_preempt_ring3` (four runnable threads where the limit assumed three) and parked it for that scenario
only. With `wait-multiplex` the loop sleeps one tick per check instead (`wait_any::sleep_ticks(1)`).

## 2. Which kernels

Counted from `tools/xtask/src/main.rs`'s scenario table and the feature closure of each scenario's kernel
feature in `kernel/Cargo.toml` (main `469e4f42e` plus #249):

| | Scenarios |
|---|---|
| All scenarios in the table | 611 |
| Kernel has `wait-multiplex`: the loop already sleeps a tick per check | 105 |
| Kernel lacks `wait-multiplex`: the loop yield-spins | 506 |
| Of those 506, kernel already has `tick-sleep` | 12 on main (`threads_tls`, `usb_hotplug`, `usb_storage_unplug`, `wire_rx_demux`, `net_tick_retransmit`, and seven `audio_hda_*`); 13 with #249 (`tick_preempt_ring3`) |

Revision 2 (relay 977 item 1): the first count read 610 and 104. Its pattern missed one row,
`setup_menu_lang` (kernel `neo-test-setup-lang-boot`, which has `wait-multiplex`), because a comment
sits between its `name:` and `feature:` lines. The recount strips comments first. It finds 615
`TestScenario {` blocks, of which four are not table rows: the struct's definition and three
`..scenario` / `..by_name(...)` updates. That leaves 611 rows.

The loop only runs while a user process exists, so a scenario is affected only if it runs user code.

**The loops, and the scenarios that run each one** (revision 4, relay 1014 item 2: reconciled with the build
at `b6809191d`; every loop below calls `sched::user_wait_pass`). Two in `kernel/src/main.rs`, 18 in
`kernel/src/test_harness.rs`:

| # | Loop (at `b6809191d`) | Scenarios that run it |
|---|---|---|
| 1 | `main.rs:530`, `spawn_neo_init`'s wait | every scenario that calls `_ipc_smoke()`: 75 call sites. `tick_preempt_ring3` keeps its own 1000-tick park instead (`main.rs:522`, see section 3) |
| 2 | `main.rs:340`, `spawn_std_real_smoke`'s wait | `std_real_smoke` |
| 3 | `test_harness.rs:3114` | `servo_host_smoke` |
| 4 | `:3198` | `stylo_smoke` |
| 5 | `:3291` | `servo_closure_smoke`, `servo_closure_smoke_avx` (its feature implies the first) |
| 6, 7 | `:3362`, `:3383` | `cxx_runtime_smoke` |
| 8 | `:3434` | `swgl_smoke` |
| 9 | `:3489` | `swgl_atrium_smoke` |
| 10 | `:3580` | `swgl_grant_smoke` |
| 11 | `:3675` | `browser_io_smoke` |
| 12 | `:3734` | `webrender_smoke` |
| 13 | `:3785` | `layout_smoke` |
| 14 | `:3846` | `mozjs_smoke`, `mozjs_smoke_single` |
| 15 | `:3924` | `mozjs_smoke_oom`, `mozjs_smoke_crash`, `mozjs_smoke_exit` (the first process and the recovery process both wait here) |
| 16 | `:4059` | `script_page_smoke`, `script_layout_smoke`, `script_render_smoke` |
| 17 | `:15116`, `spawn_std_real_panic` | `std_real_smoke` |
| 18 | `:15163`, `spawn_std_real_threads` | `std_threads` (three spawns) |
| 19 | `:15202`, `spawn_std_real_module_with` | `std_real_smoke` (its entropy leg), `std_entropy`, `std_sealed`, `std_sealed_ambient` |
| 20 | `:15253`, `ring3_fault_probe_run` | all seven `ring3_fault_*`: `_db`, `_de`, `_gp`, `_mf`, `_ss`, `_ud`, `_xm` |

That is **31 distinct direct-loop scenarios**: `std_real_smoke`, `std_entropy`, `std_sealed`,
`std_sealed_ambient`, `std_threads`; `servo_host_smoke`, `stylo_smoke`, both servo-closure variants,
`cxx_runtime_smoke`, `swgl_smoke`, `swgl_atrium_smoke`, `swgl_grant_smoke`, `browser_io_smoke`,
`webrender_smoke`, `layout_smoke`; the five `mozjs_smoke*`; the three `script_*_smoke`; the seven
`ring3_fault_*`. `ring3_fault_ss` and `ring3_fault_xm` are `ignored` in xtask's table on main
(`tools/xtask/src/main.rs:4216`, `:4237`; not changed here), so 29 run.

Revision 3 listed these by loop owner and was wrong in two places: it named `layout_smoke (3)` for loops 14 to
16, which `layout_smoke` does not run, so the five `mozjs_smoke*`, `script_page_smoke`, `script_layout_smoke` and
`servo_closure_smoke_avx` were missing; and it said `main.rs`'s std wait (loop 2) was shared by the four
`std_*` module scenarios, which use loop 19.

Kernel-only scenarios (no user process) never enter any of these loops and are unchanged.

The product image is unchanged. Its kernel is `desktop`, which has `wait-multiplex`, so its loop already
sleeps. The change below applies only where `neo-test` is on, and the product build's identity hash proves it.

## 3. The change

One helper, used by every loop above in place of its own `yield_now` / `sleep_ticks` choice:

```rust
/// One check of a wait for user processes: park a tick, never spin.
pub fn user_wait_pass() {
    #[cfg(feature = "wait-multiplex")]
    wait_any::sleep_ticks(1);          // as today, with the multiplex
    #[cfg(all(not(feature = "wait-multiplex"), feature = "tick-sleep"))]
    tick_sleep::sleep_ticks(1);        // new: every test kernel
    #[cfg(not(any(feature = "wait-multiplex", feature = "tick-sleep")))]
    yield_now();                       // a kernel with neither
}
```

`neo-test` gains `tick-sleep`, so every test kernel parks. #249's scenario-specific 1000-tick park then
becomes this general one-tick park, plus that scenario's own longer park. Its window and runnable-set check
stay as they are and keep guarding it.

What changes in each affected kernel:
1. **CPU 0's rotation.** The boot thread is Blocked except for one short turn per tick (check, reap, park).
   It is still in the rotation once per tick, but no longer for whole slices. With nothing else runnable,
   CPU 0's idle thread runs.
2. **Reap latency.** The waiter checks and reaps once per wake instead of once per turn. A parked
   sleeper is made Ready at its deadline tick, not run at it (relay 977 item 2). It then runs when CPU 0's
   rotation reaches it. So after the last process exits, the reap comes within
   1 + (R − 1) + D ticks:
   - one tick to the deadline;
   - R − 1 slices of the other threads runnable on CPU 0 (R counts the waiter), each at most one tick
     because the tick preempts;
   - D, the ticks the CPU spends with preemption disabled or deferred in that span.

   There is no fixed constant. With the last user process gone, R is usually 1 or 2. Today's spinning
   waiter pays the same R − 1 and D already; the only addition is the one tick to the deadline. Scenario
   budgets are seconds, against ticks of 10 ms.

   **This bound is for the general helper, not for `tick_preempt_ring3`** (relay 1014 item 3). That scenario
   keeps #249's park of **1000 ticks** by design (`kernel/src/main.rs:522`), so its measurement window has
   exactly three runnable user threads and no waiter turns. Its reap can therefore wait up to about 1000
   ticks after the last exit: with R = 1 and D = 0, a last exit just after the park waits almost the whole
   1000. That is #249's measurement isolation, kept as it is; the scenario's budget covers it.
3. **`tick-sleep`'s other users** park instead of spinning in test kernels as they already do in the
   product: `usb::nap_ticks`, the touchpad's polled fallbacks and the boot input check. That moves the test
   kernels closer to the product, not further.
4. **Two capacities, both falling back to the yield loop** (revision 4, relay 1014 F1). A tick-sleep park
   needs a slot in two tables, and they fill independently:
   - **`tick_sleep`'s own table: 8 slots.** The boot thread takes one, and today's other users take at most
     one each. A full table falls back to the old yield loop and counts it (`full`).
   - **The scheduler's token slots: 16 per CPU** (`TOKEN_PARKED_SLOTS`), shared with every other token park
     on that CPU: the futex, thread join, storage I/O, wait-any. A process with its 16 threads all parked
     in futex waits on the boot CPU fills them while the sleep table has room.

   Revision 3 said only the first. The build at `6cabfb5da` parked through the infallible
   `block_current_with_token_and_guard`, which panics on the second (`scheduler.rs:2523`), where the old
   yield waiter needed no token and survived (Chad, relay 1014 F1, a static schedule). The build at
   `b6809191d` parks through `try_block_current_with_token_and_guard` (its cfg gains `tick-sleep`): with no
   token slot free, the guard comes back untouched, the sleep yield-spins to its deadline, and it is counted
   (`tokens_full`). That keeps CP-81's rule for both capacities: a full table is slower, never wrong.

   The alternative was to reserve token capacity for kernel waiters. It was not taken: a reserve of k
   slots still fails at k + 1 kernel waiters, so it moves the panic rather than removing it, and it lowers
   the futex's user-visible limit by k on every CPU.

   Discriminator: `boot_wait_tokens_full` parks kernel threads on the boot CPU, one at a time, until one is
   refused (on QEMU: 16 held, 1 refused), checks the sleep table still has a free slot, then runs the boot
   thread's wait pass (`user_wait_pass`) three times. PASS needs three `tokens_full` fallbacks, then every
   holder woken and joined. Its control, `neo-test-boot-wait-tokens-full-control`, compiles the old
   infallible park and must FAIL: it panics with "token parked table full". A check of `full == 0` alone
   could not see this case.

Kill switch: `neo-test-boot-wait-spin` restores the yield loop in the helper, the previous layer,
bit-for-bit. Its identity is checked against main's test kernels.

## 4. How it is shown that no scenario's verdict depends on the spinning thread

**Static, before building.** Find every verdict that could see CPU 0's rotation or the boot thread's turns,
and classify each one:

| Class | Where | Verdict |
|---|---|---|
| Gap and fairness limits on CPU 0 | `tick_preempt_ring3` (#249: its own window and runnable set); `generate_corunner_liveness` (250 ms, about 25 slices of headroom) | Unaffected, or strengthened |
| Exact scheduler-counter baselines | `phase2_perf_proxy` (`PERF_PROXY_EXPECTED_CONTEXT_SWITCHES` = 3) | Its own kernel-local yield loop with no user process, so not one of the loops above: unchanged. Confirm in the gate run. |
| Lower-bound counters | `inference_preemptible_liveness` (context-switch delta > 0) | A park adds switches, never removes them: unchanged |
| Idle counts on CPU 0 (`IDLE_TICKS`, read through `SYS_TEST_IDLE_TICKS`) | `desktop_idle_parks`, `desktop_idle_spins` and `login_cut`, the only readers | Their kernels have `wait-multiplex`, so their loop already sleeps: outside the change. Any new reader in a non-multiplex kernel would see idle ticks rise, and is listed in the build's PR. |
| Frame and leak audits after neo-init exits | the scenarios that check frames after `spawn_neo_init` | The loop drains before the audit as today. A frame audit run before the final reap would show it; the gate run is the check. |
| Reap-sensitive ordering | the harness loops that reap and then read a process's exit code | Unchanged: the read stays after the loop |
| Verdicts sampled **while** waiting (relay 977 item 3) | see below | Analysed one by one |

**The four verdicts that sample inside the wait loop.** A slower cadence (one check per wake, not per
turn) changes when they sample.
- **`stylo_smoke`, `swgl_grant_smoke`, `browser_io_smoke`: the frames peak** (`frames_not_observed`
  unless the peak exceeds the count before spawning).
  - Each loop takes its first sample before its first wait. `spawn_user` has already loaded the process
    (its page tables, ELF segments and stack), so that sample is already above the "before" count.
  - Later samples can only raise the peak. Fewer of them lower it at most to the first sample, which
    already passes.
  - So pass → fail can't happen. Fail → pass needs a peak above "before" that only later samples could
    see, which can't happen either.
  - To keep this from resting on the loop's shape, the build takes that first sample explicitly, right
    after the spawn and before the loop, so the verdict holds whatever the cadence.
- **`servo_host_smoke`: "smoke alive at the OOM"** (`smoke_not_alive_at_oom`). This one does depend on
  cadence.
  - The loop notices the OOM twin's exit on its next check, then asks whether the smoke process is still
    registered.
  - Parking delays that check by up to the reap bound above. If the smoke process exits inside that
    delay, a pass becomes a fail. The reverse can't happen: a later check never finds a process that has
    already gone.
  - The build makes the verdict event-based instead. Each spawned exit record gets a test-only exit
    sequence number, taken when the exit is recorded, and the verdict compares them: the smoke process
    exited after the OOM twin. Exit order is fixed by the processes alone, not by when the waiter looks.
  - The sequence number is allocated at the same synchronisation point as the exit record (while the
    exit-record lock is held), so two concurrent exits can't record out of order (relay 985).
  - The same check runs on main's spinning waiter first, to show the new verdict agrees with the old one
    where the old one was sound.
  - **Publication rule for the test-only exit order** (relay 1014 item 1): `exit_order::record` stores the
    pid before the sequence number, so a reader racing an exit could see the pid with sequence 0. `seq()` is
    therefore read only after the wait loop has seen no user process (`any_user_process()` takes the same
    `PROCESSES` lock as the recording), when every exit is complete. A future reader that runs earlier must
    publish and check the sequence first.
- **`servo_closure_smoke` and `servo_closure_smoke_avx`: the futex-waiter peak** (`test_harness.rs:3285`,
  `:3305`), a fifth verdict sampled inside the wait (relay 1014 item 3, omitted by revision 3). The six
  waiters hold their futex wait for 500 ms (`userland/servo-closure-smoke/src/main.rs:761`, `:780`), about
  50 ticks, while the parked waiter samples once per tick plus the reap bound. A 50-tick hold against a
  one-tick cadence leaves ordinary headroom; both variants are in the local run.

**Dynamic, by gate.** A full-tier run with the change, compared scenario by scenario with a main baseline at
the same base:
- the same pass/fail set;
- the same named failure for every control;
- every QEMU job's timing table showing no scenario slower by more than one tick of reap latency plus its
  noise.

Any scenario whose result changes is a finding of its own and is listed in the PR, not tuned away.

**By control.** `NEO_TEST_EXTRA_FEATURES=neo-test-boot-wait-spin` run over the same set must reproduce main's
results: the kill switch is the previous layer.

## 5. The gate run it needs

- `gate-plan` puts it in `full-alone`: it changes the scheduler-adjacent wait loops of every test kernel and
  the `neo-test` feature set. Its PR run is the full tier, all 8 shards, and its merge evidence is a batch of
  one.
- Before that run:
  - local QEMU of all 29 runnable direct-loop scenarios in section 2's table (the two ignored
    `ring3_fault_*` are recorded as skipped, not passed), plus `tick_preempt_ring3` and its six controls,
    plus `phase2_perf_proxy_baseline`, plus `servo_host_smoke` under the kill switch, plus
    `boot_wait_tokens_full` and its control, plus the other `tick-sleep` users (`threads_tls`,
    `usb_hotplug`, `wire_rx_demux`, `net_tick_retransmit`, and two `audio_hda_*`), since the fallible
    park changes every tick-sleep kernel. The results are in section 7;
  - the identity hash of the product kernel (`product,real-lm`) and of a kernel-only scenario
    (`neo-test-lapic-timer`), both unchanged.
- Cross-family review: SMP and scheduler-adjacent (the boot thread's parking, CP-81's lost-wake rule in
  `tick_sleep`), so a Codex reviewer at high effort, per the routing table.

## 6. Pitfall-bank consultation (relay 1014 item 3)

`docs/concurrency-pitfalls.md`, for the change at `79404d038..b6809191d`: the boot thread's wait pass parks
through `wait_any::sleep_ticks(1)` (kernels with `wait-multiplex`) or `tick_sleep::sleep_ticks(1)` (every
other test kernel); `tick_sleep`'s park becomes fallible; the test-only exit order.

| Entry | What it guards | This change | Discriminator |
|---|---|---|---|
| CP-14, lost wakeup (park/unpark ordering) | the check-to-park window | **Guard, both paths.** `tick_sleep`: the deadline check and the slot install hold `TABLE` with IF off, and the switch releases it on the new stack (`tick_sleep.rs:110`, `park_until`); the tick takes tokens under `TABLE` and wakes after dropping it. `wait_any`: a tick before the park sets `fired`, which the park checks under `WAIT_TABLE` (`wait_any.rs:225`) before it installs the token. The fallible park keeps this: on `Err` nothing was installed and the guard is dropped, so no tick can find a half-installed sleeper. | `usb_hotplug`'s tick-sleep selftest (parked, not woken early, woken by the tick) and its `full = spins = 0` check; `wait_any_core`. No exit-event wake is needed: the timer ends every park, so an exit between `any_user_process()` and the park is reaped a tick later. |
| CP-81, a nap whose sleep path is compiled out becomes a yield loop | a waiter that spins because its sleep is not built | **Guard.** This is B-17 itself: `neo-test` gains `tick-sleep`, so no test kernel waits by spinning. Kill switch `neo-test-boot-wait-spin` restores the spin. | `tick_preempt_ring3` (runnable set; its spin-waiter control FAILs `runnable_set`); `servo_host_smoke` with and without the kill switch |
| **CP-126**, a park with two capacities, where the waiter checks only its own (added to the bank at `38c821292`) | a sleep with room in its own table but none in the scheduler's token slots, through an infallible park | **Introduced by `6cabfb5da`, guarded by `b6809191d`.** Shape: `tick_sleep` checked only its own 8 slots; the 16 per-CPU token slots are shared with futex, join and I/O parks, so user threads could fill them and the boot thread's sleep panicked. Guard: the fallible park, a counted yield fallback (`tokens_full`). | `boot_wait_tokens_full` (fills the token slots, sleep table free; PASS with 3 fallbacks); control `neo-test-boot-wait-tokens-full-control` (old park) FAILs `kernel_panic` "token parked table full" |
| CP-31, off-ring token parking must keep re-entry capacity | a wake that finds the ready ring full | **Not applicable (unchanged).** The boot thread parks and is woken through the same token and `push_ready_locked` path as every token park; B-17 adds no admission. Under `browser-runtime` the live-count cap still bounds re-entry. | existing `token_wake_ring_pressure` |
| CP-16, wake path under a foreign lock | lock order on the wake | **Guard (unchanged order).** `tick_sleep`: `TABLE` → scheduler in the park; the tick wakes after dropping `TABLE`. `wait_any`: `WAIT_TABLE` → scheduler. The boot thread holds no other lock across the helper. | `tick_sleep` and `wait_any` selftests as above |
| CP-58, a periodic rescuer hides a missing wake | a tick that masks a lost event wake | **Not applicable.** The waiter has no event wake to lose: the tick is its only wake, by design, and the loop re-checks `any_user_process()` each pass. | none needed; recorded so a later exit-event wake is tested on its own |
| CP-69, trusting a tick that never arrives | a timed park with no tick | **Leave, with a bound.** Every test kernel now depends on the tick to end the wait, as `wait-multiplex` kernels already did. QEMU's tick is the PIT or the LAPIC timer (`lapic_timer_tick` scenario); a stopped tick hangs the scenario until xtask's timeout, which names it. | `lapic_timer_tick`; the scenario timeout |
| CP-98, a kill that assumes its target is Ready or parked | a force-kill finding a thread in a token slot | **Not applicable to the boot thread** (a kernel thread with no process). The fallible park's `current_must_not_park` check returns without parking for a dying process's thread; `tick_sleep` returns at once in that case (`Park::Refused`), so a user thread napping through `SYS_TEST_TLS` op 3 leaves instead of waiting. | `threads_tls` (its op-3 nap) |
| CP-8, shootdown to a published-but-not-ready CPU | TLB shootdown ordering | **Not applicable.** No mapping or shootdown change. (`tick_sleep.rs`'s header cites CP-8 beside CP-14 for its no-lost-wake rule; the bank's CP-8 is the shootdown entry, so that citation should read CP-14 alone, to fix with the next `tick_sleep` change.) | none |
| Test-only exit order (relay 985, 1014 item 1) | a sequence read racing its writer | **Guard by precondition.** `record` runs inside `record_exit_code`'s `PROCESSES` section; `seq()` is read only after `any_user_process()`, under the same lock, finds none. The pid is published before the sequence, so an earlier reader is not supported (section 4). | `servo_host_smoke`: both the sampled and the event verdict are logged; both runs show the same |

## 7. Local run results (build `b6809191d`, NEO_SMP=4, one attempt each)

Run 2026-12-13 and 2026-12-23 on Seat N's container, logs kept in the seat's scratch.

| Scenario | Result |
|---|---|
| `boot_wait_tokens_full` | PASS: holders=16, refused=1, sleep table free, tokens_full=3 |
| `boot_wait_tokens_full` + `-control` (old park) | FAIL `kernel_panic`: "token parked table full" (expected) |
| `std_real_smoke`, `std_entropy`, `std_sealed`, `std_sealed_ambient`, `std_threads` | PASS |
| `ring3_fault_db`, `_de`, `_gp`, `_mf`, `_ud` | PASS (`_ss`, `_xm`: ignored on main, skipped) |
| `phase2_perf_proxy_baseline`, `atrium_surface_protocol`, `atrium_input_routing` | PASS |
| `threads_tls`, `usb_hotplug`, `wire_rx_demux`, `net_tick_retransmit`, `audio_hda_codec_identity`, `audio_hda_no_vtd` (tick-sleep users) | PASS |
| `servo_host_smoke` | PASS; `exit order oom=Some(1) smoke=Some(2) sampled_alive_at_oom=true` |
| `servo_host_smoke` + `neo-test-boot-wait-spin` (main's spinning waiter) | PASS; the same line: the event verdict agrees with the sampled one |
| `stylo_smoke`, `servo_closure_smoke`, `servo_closure_smoke_avx`, `cxx_runtime_smoke`, `swgl_smoke`, `swgl_atrium_smoke`, `swgl_grant_smoke`, `browser_io_smoke`, `webrender_smoke`, `layout_smoke`, `mozjs_smoke`, `mozjs_smoke_single` | PASS |
| `tick_preempt_ring3` | PASS |
| its controls | spin-waiter FAIL `runnable_set`, slow-preempt FAIL `starved`, starve-spinner and starve-late FAIL `thread_starved`, marker-linger and boot-busy PASS: as on #249 |
| **Not yet run on `b6809191d`** | `mozjs_smoke_oom`, `mozjs_smoke_crash`, `mozjs_smoke_exit`, `script_page_smoke`, `script_layout_smoke`, `script_render_smoke` (stopped at the 2026-12-23 hour's end). `script_render_smoke` passed on `6cabfb5da`. |

Product identity (`product,real-lm`) at `b6809191d`: `4bbbb34659f9598b`, unchanged.
