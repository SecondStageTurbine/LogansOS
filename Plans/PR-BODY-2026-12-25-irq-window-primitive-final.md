<!-- SPDX-License-Identifier: CC-BY-4.0 -->
The interrupt-window primitive: a held-spin-lock count per thread, every kernel spin lock counted, and `irq_window()` / `with_irqs_on()` behind `syscall-irq-windows`. **Nothing calls the window yet.** Design: `docs/THINK-2026-12-13-long-if0-syscalls.md` r3, cleared by relay 952. The full evidence, per-finding tables for every round, the fatal-path GS audit, the forgotten-guard audit and the pitfall table are in `Plans/REPORT-2026-12-13-irq-window-primitive.md` on this branch.

**Tier:** `full-alone` (SMP/concurrency core: the scheduler, `idt.rs`, `smp.rs`, every lock). Its merge evidence is a batch of one.

## What this does

- **A held-spin-lock count per thread.** It covers `SwitchMutex` and `IrqSafeMutex`, `TicketMutex`, and counted `Once`/`Lazy` while their initializer runs.
  - Each lock remembers the counter it charged, so a release after a switch discharges the acquirer, exactly once.
  - Overflow or underflow poisons the counter for good, so that thread never gets a window again.
  - A thread that exits with a lock charged is quarantined: its storage is never reused.
- **The migration:** kernel code moves from `spin::` to `crate::sync::spin::` (two statics main added later, in `usb/boot_eth0.rs` and `usb/mod.rs`, are included). A lint fails on any uncounted spin lock outside `sync/`, except the allocator's.
- **GS-unknown handling:** NMI, #MC, #DF, `fatal_kernel_trap` and a ring-0 #PF mark GS unknown before any per-CPU read. Every lock and checked reader that observes that state refuses GS.
- **`irq_window()`** runs `sti; nop; cli` at count 0 and is a counted, lock-free skip under a held lock. **`with_irqs_on()`** restores the caller's IF on every path. With the feature off, both just call the closure.

## Review history (cross-family: Janus, Codex)

- **Relay 973 (round 2):** F1–F7. Fail-closed count, quarantine, lint, lock-free skip, IF restore, NMI-safe locks, new guest legs.
- **Relay 999 (round 3):** closed F1, F2, F4, F5 and the F7 fixes. Fixed: F6 (lockdep and the #PF trace read GS after the mark) and F3 (a grouped `use` alias got past the lint).
- **Relay 1021 (round 4):** closed F6 and F3.
  - Fixed R3.1: the log sink's stage-only check fell back to the blocking path when readiness was false. This was live with the primitive off. New pitfall CP-127.
  - The comparator's false equalities were fixed.
- **Relay 1033 (round 5):** closed R3.1.
  - The off-mode claim moved from a per-symbol comparator to the loaded image (`image-compare.py`), with the per-symbol script kept as a diagnostic.
  - Its R4.1 (a trailing immediate) and R4.2 (an oversized `e_shoff`) were fixed.
- **Relay 1037 (round 6):** closed R4.1 and R4.2; no runtime defect.
  - **What changed after 1037**, all in tools and wording, no kernel code:
    - R5.1: `image-compare.py` compares every program header in full and the PT_DYNAMIC entries, with every table they point to. An unknown program-header type or dynamic tag is an error. The claim now says exactly what it proves, and what it doesn't.
    - R5.2: the caller inventory lists `fault_exit_current_for_test`.
    - Six new fixtures on a PIE linked as the kernel is; three exit 0 on the round-5 tool.

## Evidence

- **Host tests:** `tools/irq-window-logic-tests`, 20 tests: the count, the lint and the stage-only routing. `open_section_with_gs_unknown_stages_without_reading_gs` fails on the round-3 expression.
- **Comparator fixtures:** `reloc-compare-tests.sh`, 29 cases, all pass.
- **Guest scenarios:** `irq_window_primitive` (1 and 4 CPUs) and its control `irq_window_count_off_control`; `irq_window_nmi_unknown_gs` and `irq_window_pf_unknown_gs`, whose controls are ignored in the gate and fail when run by hand.
- **Local QEMU:**
  - Round 4, `NEO_SMP=4`: 60 scenarios, 59 pass, including `admission_park_kill_sink_held` (CP-71), whose control times out 4/4. The one failure, `lapic_timer_tick_x2apic`, fails identically on plain main in the same container (`reason=apic_mode_not_x2apic mode=xAPIC`, QEMU 8.2.2).
  - Round 5, rebased tree: 10/10.
- **Feature off vs on, release `product`:** `image-compare.py` IDENTICAL. That is 4 program headers (3 `PT_LOAD`, 1 `PT_DYNAMIC`), 1,413,648 loaded bytes, 13 dynamic entries, 2 dynamic-referenced tables and 15 allocated sections.
  - So the two builds give the loader the same input, and the same image after load under the same loader, slide and boot inputs.
  - Not covered: the loader, firmware, boot responses, modules and the KASLR slide.
  - Positive control: `UNKNOWN_GS` 2 → 4 gives DIFFERENT.
  - The rounds' own fixes do change the off kernel; the report lists exactly what, and this PR is not binary-equal to main.
- **Close-gate:** satisfied (host side). The branch is on main `af3c1995e`, unrebased so the reviewed commits keep their SHAs. On a throwaway copy rebased onto main `69742886a`, the gate is satisfied too (merges cleanly).

## Weakened anything?

Two changes, each with its reason, both made after the PR's first CI run (51693961883):

- **A budget raised:** image A's kernel `.text` ceiling, 1,633,221 → 1,709,957 B (`tools/size-budget.toml`, reason in the file). CI measured this PR at 1,710,597 B against main's 1,629,509 B. Moving the count's two leak paths out of line as `#[cold]` takes about 33 KB back (fee1d7396). The rest is the count itself, inlined at every lock site; making acquire/release out of line measured larger. The ceiling is expected + 32 KiB and gets replaced by the CI measurement.
- **A test check changed (`obj_quota`, worker role 1):** it failed 4/4 with code 116. The kernel does as designed: a refused channel create closes its first endpoint, and the table slot that endpoint made stays charged, for the next install to reuse (#165 F2). The old check assumed a refusal leaves nothing, which held on main only because the leftover after the last pair was under one slot; bigger channel objects moved that boundary. Check 6 now compares the account after the last created pair, and new check 7 bounds the refusal's residue to under one pair (15ccaacf8). It passes here and on main with the same change.

Otherwise no test, budget, timeout or guard. `TicketMutex` counts only on the kernel target (`cfg(target_os = "none")`), because a host crate mounts it; the kernel is always built for that target. The two unknown-GS controls are ignored by default, as every control is, and were run by hand.

## Prior art and pitfalls

The pitfall table (`docs/concurrency-pitfalls.md`) is in the report:
- **introduced and guarded:** CP-2/37/56, CP-44, CP-127/71;
- **relied on:** CP-73/22, CP-10/11, CP-17/27, CP-30/36/35, CP-38/41, CP-105, CP-95;
- **guarded:** CP-82, CP-12;
- **N/A here:** CP-93, CP-64, CP-49/99.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AF7X2LtrdXVmDEFUzWawKC
