<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# The boot thread's wait for user processes, in every test kernel (B-17)

The design note for `docs/BACKLOG.md` B-17. That row arrives with #249; this note is written against main
`469e4f42e` with #249's change in mind. It is a note only: nothing is built until #249 lands and the PM
dispatches it.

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

The loop only runs while a user process exists, so a scenario is affected only if it runs user code. The
loops are:
- `kernel/src/main.rs:513`, the wait after `spawn_neo_init`. Every scenario that calls `_ipc_smoke()` goes
  through it: 75 call sites in `kernel/src/test_harness.rs`.
- `kernel/src/main.rs:339`, the std module spawn wait (`spawn_std_real_smoke`). It is shared by
  `std_real_smoke`, `std_entropy`, `std_sealed` and `std_sealed_ambient` (relay 977).
- 18 harness-local loops in `kernel/src/test_harness.rs`: `servo_host_smoke`, `stylo_smoke`,
  `servo_closure_smoke`, `cxx_runtime_smoke` (2), `swgl_smoke`, `swgl_atrium_smoke`, `swgl_grant_smoke`,
  `browser_io_smoke`, `webrender_smoke`, `layout_smoke` (3), `script_render_smoke`, `std_real_smoke`,
  `std_threads` (2), and the ring-3 fault probe loop. That last loop is shared by every `ring3_fault_*`
  scenario (`_db`, `_de`, `_gp`, `_mf`, `_ss`, `_ud`, `_xm`; relay 977). All of them yield-spin.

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
3. **`tick-sleep`'s other users** park instead of spinning in test kernels as they already do in the
   product: `usb::nap_ticks`, the touchpad's polled fallbacks and the boot input check. That moves the test
   kernels closer to the product, not further.
4. **Table capacity.** `tick_sleep` has 8 slots. The boot thread takes one, and today's other users take at
   most one each. A full table falls back to the old yield loop and counts it (`full`), so it is slower,
   never wrong. The gate run checks `full` stays 0.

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
  - local QEMU of every loop owner's scenarios, including the shared loops' users (`std_real_smoke`,
    `std_entropy`, `std_sealed`, `std_sealed_ambient`, and all seven `ring3_fault_*`), plus
    `tick_preempt_ring3` and its six controls, plus `phase2_perf_proxy`;
  - the identity hash of the product kernel (`product,real-lm`) and of a kernel-only scenario
    (`neo-test-lapic-timer`), both unchanged.
- Cross-family review: SMP and scheduler-adjacent (the boot thread's parking, CP-81's lost-wake rule in
  `tick_sleep`), so a Codex reviewer at high effort, per the routing table.
