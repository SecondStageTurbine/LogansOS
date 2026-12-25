<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1066 — PR #271 after #265, Seat J

The requested relay-1063 edits and the merge ordering **PASS**. Dropping `checked_cpu_bit` does **not reopen relay-1061 open 1** on the reviewed production NMI, machine-check or boot paths. One coverage qualification remains: other test verdict hooks bypass the terminal record, so CP-130's unrestricted fatal-trap-print claim still needs narrowing or those hooks need entry protection. No remaining production blocker was identified in this narrow review.

Reviewed the exact range `3ee00003c..5dc1e2e7f` on `claude/irq-entry-stage-only`, including `ba3b712d1`, `0237dc3f2`, `b2c66dd47` and `5dc1e2e7f0daf3f56624b3399416b8e41cef35bf`. The fetched branch tip matched that last commit. Unless explicitly qualified, file:line references below name that tip. The RETURN branch starts at fetched `origin/main`, `67aef29bf9cb440428e7c1d5eae63745aa2140a7`; only this RETURN changes. Main incorporated by the reviewed branch is `6b49c15fd`, not the later fetched main.

Semantic search was unavailable; used direct source reads.

## 1. `ba3b712d1` — requested closures PASS; additional test bypasses remain

**PASS: first statement and inference guard.** At `ba3b712d1`, `kernel/src/arch/x86_64/idt.rs:846` records terminal entry as the first executable statement of `fatal_kernel_trap`, before the diverging `ring0_fault_reached_halt` hook at `:849`. The inference-stack guard-hit branch records at `:1173`, before both its panic and ordinary print at `:1183`. The merged equivalents are IDT `:850`, `:857`, `:1191` and `:1201`. These close the two specific exceptions in relay 1063.

**PASS: #BP qualification.** `docs/concurrency-pitfalls.md:5297` identifies #BP as ordinary printing outside the guarantee. `kernel/src/arch/x86_64/idt.rs:944` calls `dump` and returns; no terminal record should permanently mark this returning handler. No `int3` was found in the reviewed switch window.

**OPEN / FAIL of an all-test-path terminal-record claim, not a newly demonstrated product deadlock.** #BP is not the only bypass:

- The #GP hook at `kernel/src/arch/x86_64/idt.rs:1003` and #DF hook at `:1173` call `test_harness::syscall_msr_trap` before either terminal record. The hook establishes kernel GS if necessary (`kernel/src/test_harness.rs:12280`), then can print an ordinary unexpected-trap FAIL at `:12290` and exit at `:12301`. Its recursive-trap fallback uses raw UART rather than the block sink (`:12249`), which is a separate, safe exclusion for implicit block I/O. The compatibility-mode #PF hook at IDT `:1081` has the same pre-record route.
- The generic expected-#PF verdict hook at IDT `:1105` precedes the helper at `:1126`. `kernel/src/test_harness.rs:7803` can print a wrong-CR2 failure; `:7808` and `:7811` can print successful expected-fault verdicts. They diverge without reaching the record. These hooks were already present at `ba3b712d1` (`handle_page_fault` at test-harness `:7486`, `syscall_msr_trap` at `:11927`); the merge did not introduce this coverage limit.

Concrete existing input/sequence for the failed universal-record property: run `neo-test-smep-catch` on a CPU with SMEP. `kernel/src/test_harness.rs:14917` arms the expected kernel-mode SMEP #PF, and the probe executes its user page from ring 0. The #PF enters IDT `:1046`, reaches `handle_page_fault` at `:1105`, and calls `pass` at test-harness `:7808`. `pass` emits its frame and exits (`:16107`) before IDT `:1126` can record terminal entry. Thus a terminal test-trap verdict prints without the record even on its intended input. This is a source-traced sequence, not a guest run by this reviewer. It does not establish that the intended SMEP test runs inside the scheduler publication window or holds a block gate.

The statement that **every** fatal-trap print is covered (`docs/concurrency-pitfalls.md:5295`) therefore needs an explicit test-hook exclusion, or records before the non-returning hook diagnostics. The now-correct helper ordering itself is not a failure. Product handlers reaching that helper, NMI, and the inference-guard print have no additional uncovered ordinary-print path found here. Existing explicit `log::flush`/test exit behavior remains outside the implicit-drain guarantee, as CP-130 already says at `:5329`.

## 2. Merge `0237dc3f2` — PASS

**Route retained.** At the merge, `kernel/src/log/block_sink.rs:834` retains #265's `stage_route::must_stage` and readiness argument, with the then-present checked-bit closure; the off/control arm at `:841` uses the same pure route. After `b2c66dd47`, the common route remains at block-sink `:828`. `kernel/src/log/stage_route.rs:22` handles zero mask without evaluating the bit, `:25` stages a nonzero mask when readiness is false, and only `:28` evaluates the bit.

**Fatal helper order.** `kernel/src/arch/x86_64/idt.rs:850` records terminal entry, `:854` marks GS unknown, then `:857` enters the test verdict hook; panic/ordinary diagnostics follow at `:868`, `:872` and `:873`. Both operations are lock-free and GS-independent (`kernel/src/log/block_sink.rs:866`, `kernel/src/sync/held_kernel.rs:212`). No print in this helper precedes them. The pre-helper exceptions are item 1, not a merge-order defect.

**NMI sender gates.** Both `send_nmi_ipi` and its separate `send_ipi_low` body list `neo-test-sink-gate-nmi` and `neo-test-irq-window-nmi`, alongside the existing power-stop and serial tests (`kernel/src/arch/x86_64/apic.rs:231`, `:309`). Neither test loses its sender during the merge.

**All five switch sites match.** The order is current-thread id, canary check, held-counter publication at each site in `kernel/src/sched/scheduler.rs`:

| Site | `set_current_thread_id` | `stack_canary::at_switch` | `held::publish` |
|---|---:|---:|---:|
| `rotate_compute` | 942 | 950 | 951 |
| `block_current_into` | 2858 | 2860 | 2861 |
| `block_current_into_with_guard` | 2926 | 2928 | 2929 |
| `block_current_with_token_and_guard` | 2991 | 2993 | 2994 |
| `try_block_current_with_token_and_guard` | 3073 | 3075 | 3076 |

No site differs. Scheduler initialization at `:608`/`:611` adopts and publishes a thread without a raw switch; it is not a sixth switch site. The scheduler file and IDT file are unchanged between `0237dc3f2` and the reviewed tip.

**Depth carry remains correctly placed against #265.** All three wrappers enclose both FPU variants in `carry_irq_depth!` (`scheduler.rs:1323`, `:1356`, `:1396`). The macro takes the outgoing execution's depth at `:1306`, switches, and restores that suspended execution's saved depth when it resumes at `:1310`. The underlying take exchanges `gs:[28]` with zero (`kernel/src/arch/x86_64/per_cpu.rs:290`); restore writes the saved value at `:307`. This is after next-thread held publication and after the canary check, before the raw switch. It does not infer depth from the published thread or alter the held-counter pointer.

Sequence checked: A runs at depth 1 in a switching interrupt; the scheduler publishes B's id, checks A's canary, and publishes B's held counter. The wrapper saves A's depth on A's suspended stack and clears the CPU word. B resumes with B's saved depth, or starts at zero on first entry. When A resumes, another switch has already republished A's held counter, and A's own wrapper restores 1 before its interrupt epilogue decrements it. No carry is restored for an outgoing execution that never resumes. #265's charged lock guards release against the stored acquisition counter, including forgotten guards' release tokens (`kernel/src/sync/switch_mutex.rs:341`, `:356`), so publication before release does not discharge B for A's locks. A canary panic before publication still charges A's counter, as the merge comment at scheduler `:943` explains.

## 3. `b2c66dd47` — PASS for reviewed production paths and test isolation

**Both simulated GS-zero legs now obey #265's lock contract.** In `kernel/src/test_harness.rs`, the mask leg marks unknown at `:24962`, sets GS=0 at `:24964`, prints, restores GS at `:24966`, then undoes its mark at `:24967`. The zero-mask leg does the same at `:24988`, `:24990`, `:24993`, `:24994`, with print and panic drain inside. This fixes the missing mark by source inspection. The earlier fault in `current_cpu_id` and the subsequent scenario/control outcomes are the seat's reported observations; I did not reproduce them.

The mark is needed before taking the sink's counted locks, not just for the mask predicate: `held_kernel.rs:76` falls back to BOOT when STATE is not exactly READY, and `switch_mutex.rs:324` skips GS-relative diagnostic ownership in that state. The previous unmarked GS-zero simulation violated both assumptions.

**Checked reader redundant on the reviewed actual entry paths; relay-1061 open 1 stays closed.** NMI marks unknown before any hook or print (`kernel/src/arch/x86_64/idt.rs:1491`); #MC does so at `:1228`, #DF at `:1168`, and the fatal helper at `:854`. Before those marks, entry shims and the entry operations themselves do not print. An NMI/#MC nesting in that short pre-mark interval performs its own mark before its own print; after it halts, the interrupted handler cannot resume into an unmarked print. There is no interleaving in which the original NMI prints first and only then marks unknown. The NMI control deliberately omitting its mark is an excluded test control, not a product entry.

With another CPU's stage bit set, an unknown-GS print that reaches `must_stage(mask, false, cpu_bit)` returns true at `stage_route.rs:25`, without `current_cpu_id`. Enabled terminal paths usually return still earlier through the CPUID-based terminal table (`block_sink.rs:812`). Before BSP GS exists, STATE starts at zero (`held_kernel.rs:24`), and per-CPU readiness is only published after setup (`kernel/src/arch/x86_64/smp.rs:166`, `:318`). A boot print therefore never invokes the bit reader: zero mask returns false without it, nonzero mask returns true without it. The earlier interrupt-depth query uses the checked MSR-based slot reader and also avoids `gs:` (`per_cpu.rs:275`, `:226`).

This is a caller-contract result, not proof that the global readiness flag validates arbitrary GS bases. A newly added ordinary print on user GS before its handler's mark would invalidate it and would also violate #265's counted-lock contract. No such production print was found in the requested paths. The stale preceding comment at `block_sink.rs:822` still mentions naming through a checked base although the actual mask reader now relies on the mark; update that comment when convenient.

**Leave hook absent from product.** `debug_leave_unknown_gs` is gated by `neo-test-sink-gate-gs` (`kernel/src/sync/held_kernel.rs:219`). That feature enables `neo-test` (`kernel/Cargo.toml:1241`), and the mask feature enables the same parent at `:1243`. Its only two callers are the above gated scenario. A product build without `neo-test` contains neither hook nor callers. The subtraction undoes one simulated entry after restoring kernel GS; it does not clear unrelated fatal marks. This is not a product recovery API.

**Mask leg acceptable as a regression test, with a narrower discriminator claim.** With the mark in place, the mask leg returns through #265's common route before the unchecked gate-query control, so that control is expected to pass this leg too. The documentation now says this explicitly (`docs/concurrency-pitfalls.md:5324`). CP-127's pure mounted tests at `tools/irq-window-logic-tests/src/lib.rs:21` use a panicking bit-reader closure: `:33` requires a nonzero-mask/unknown-GS result of true without evaluating that closure, `:43` covers zero mask, and `:51` covers ready/own-bit selection. Together with the guest leg's stage-route count and buffer-space assertions (`test_harness.rs:24978`), this is acceptable coverage of the merged route. The host test does not prove handler mark placement or hardware entry; the source audit above supplies that separate check. It is no longer valid to call the mask guest/control pair itself a failing negative discriminator.

## 4. Kill switches and prior art — PASS by source; binary equality not independently measured

With both `irq-depth-off` and `sink-gate-stage-off`, the IRQ count asm is empty, switch wrappers expand to their old raw-switch bodies (`scheduler.rs:1313`), terminal records/table/checks are elided (`idt.rs:849`, `block_sink.rs:835`), gate staging and panic-drain guards are elided (`block_sink.rs:584`, `:730`), and `on_stage_only_cpu` reduces to main's `must_stage` call at `:828`. The checked-slot readiness support is elided in both-off mode (`per_cpu.rs:218`, `:225`). The new leave hook is test-only. I compared the source against incorporated main `6b49c15fd`; #265's held publication remains on both sides. This supports functional off-mode identity for the requested changes.

The **2,028-function equality is the seat's measure supplied in the relay**, not a binary comparison run here. I did not rebuild or reproduce it, compare loaded images, or claim identity against the later fetched main, which contains unrelated changes. No new off-mode source discrepancy was found.

The required pitfall material is present: CP-127 (`docs/concurrency-pitfalls.md:5151`) describes the unknown-GS restrictive route and its host discriminator; CP-129 at `:5211` describes IRQ depth, carry and exclusions; CP-130 at `:5252` describes gate ownership, independent terminal identity, limits and revised GS-mask coverage. Source attribution is present at `:5158`, `:5249`, `:5332`; the Linux mention is principle-only, not a claim of copied code. The broad test-hook coverage qualification in item 1 remains the issue with its claims.

## Verification and disposition

Ran the prescribed fetch, standing-dispatch and queue reads, exact-commit source/diff inspection, prior RETURN comparison, handler/hook/switch/cfg searches, incorporated-main source comparison, and `git diff --check` on the reviewed range and this RETURN. Confirmed `5dc1e2e7f` changes only `Plans/PM-STATE.md` and `Plans/RELAY-QUEUE.md` relative to its first parent. Did not build, run host tests, run QEMU or guest scenarios/controls, reproduce faults, or repeat the seat's binary measurement. No close-gate run was performed. Checked this public RETURN for machine-specific information before commit.

**What remains:** protect the additional non-returning test-hook diagnostics before their prints, or explicitly exclude those pre-helper verdict paths from CP-130's universal fatal-trap wording. The named relay-1063 closures, #265 merge order, production GS routing, test-only leave-hook isolation and revised mask-test role pass. **Not clear to land against an unqualified all-test-path claim; no remaining production blocker identified in this narrow check.**

Cleanup: no throwaway checkout/worktree or build output was created; nothing removed, and no cargo clean was needed.
