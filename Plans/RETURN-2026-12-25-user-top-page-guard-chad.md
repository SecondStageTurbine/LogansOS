<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1051 — user top page and user return RIP

**PASS. Clear to land.** No blocking finding in PR #270 at
`c88943cd607f9b2fe9c56cc166b8a170b4835307` (`claude/user-top-page-guard`).
Reviewed that exact commit, not a later tip, against its main parent
`6d7fd9f911d01b91659aed70baf1d9a444144386`. Fetched main was
`f9cab198240475645b0b60babc5ca971923c6f4f`; its intervening kernel change is
in `kernel/src/drivers/usb/hid_keyboard.rs`, with no intervening changes to
the entry/exit, loader, pmap, or process files reviewed here. All source
line references below are at the reviewed commit.

RAG was unavailable; discovery and verification used direct source reads.

1. **PASS — placement limit and the deliberately different data limits.**
   `kernel/src/mm/pmap.rs:119` defines the exclusive end as
   `0x0000_7fff_ffff_f000`. The loader first checks overflow and the canonical
   boundary (`kernel/src/loader/elf.rs:176`), then rejects *every* PT_LOAD
   ending above the new limit, irrespective of its permissions (`:183`).
   The subsequent page rounding (`:195`) cannot map the reserved page when
   the byte end is at or below this page-aligned limit. An end exactly equal
   to the new limit is accepted. `e_entry` must be inside a loaded segment
   (`:264`, `:270`), so it cannot bypass the segment check. Both thread-entry
   syscall checks use the constant (`kernel/src/arch/x86_64/syscall.rs:8920`,
   `:8990`); the stack-top assertion is `kernel/src/sched/process.rs:4624`.

   The PR table is right to leave `validate_user_buf` at the canonical
   boundary (`kernel/src/arch/x86_64/syscall.rs:1728`, `:1732`): range
   validation does not promise that pages exist, and the user-copy recovery
   handles an unmapped buffer. The FS-base check also correctly remains
   canonical (`:9175`): setting a base does not map it or make it an entry
   point. A base in the reserved page is harmless until user code accesses
   it, when the ordinary user fault applies.

   Audited all pmap mapping callers. `SYS_MAP_REGION` (`:8579`) and
   `SYS_VM_MAP(size, prot, guard)` (`:8628`) have kernel-chosen placement,
   not a caller-supplied destination. Their cursors stop at
   `USER_HEAP_LIMIT = 0x7000_0000_0000`
   (`kernel/src/mm/pmap.rs:101`, `:846`, `:916`). `SYS_BUFFER_MAP` uses
   `map_borrowed_region` (`kernel/src/arch/x86_64/syscall.rs:9816`), with the
   same ceiling (`kernel/src/mm/pmap.rs:1260`); `SYS_STDIO_TERM_MAP` forwards
   through that mechanism (`kernel/src/arch/x86_64/syscall.rs:2670`). Thread
   stacks use the guarded allocator; the initial stack ends at the fixed
   stack top and is NX (`kernel/src/loader/elf.rs:287`, `:294`).
   `SYS_VM_PROTECT` only reflags existing pages and refuses an absent leaf
   (`kernel/src/mm/pmap.rs:1034`). Unmap creates no mapping. The remaining
   direct mapping callers are the loader, stack allocator, and kernel-built
   test fixtures. `Pmap::map_user` itself is not a universal top-page fence;
   this is safe for the audited callers, and a future caller accepting an
   arbitrary destination must preserve the placement invariant. There is no
   current mapping syscall that installs executable bytes in the last page.

2. **PASS — predicate, offsets, and live state.**
   `kernel/src/arch/x86_64/mod.rs:25` tests the high dword with `0xffff8000`.
   Those are exactly RIP bits 47 through 63. The result is zero exactly for
   `[0, 2^47)`: every noncanonical value and every canonical kernel-half
   value is refused, and no user address is refused. This is the tree's
   four-level user-address policy. The return guard intentionally tests the
   canonical user range; the separate placement policy excludes its last
   page.

   | Return path | Check site | Frame at check |
   |---|---|---|
   | FXSAVE syscall exit | `kernel/src/arch/x86_64/syscall.rs:1003` | RIP at RSP; high dword at RSP+4 |
   | XSAVE syscall exit | `kernel/src/arch/x86_64/syscall.rs:1109` | Same, after all GP pops and RCX/R11 reloads |
   | FXSAVE timer return | `kernel/src/arch/x86_64/timer.rs:193` | RIP at RSP in the copied frame; high dword at RSP+4 |
   | XSAVE timer return | `kernel/src/arch/x86_64/timer.rs:331` | Same |
   | Device/IPI macro | `kernel/src/arch/x86_64/idt.rs:608` | From-ring-3 word at RSP, RIP at RSP+8; high dword at RSP+12 |
   | Initial process entry | `kernel/src/arch/x86_64/context.rs:315` | RIP at RSP; high dword at RSP+4 |
   | Created-thread entry | `kernel/src/arch/x86_64/context.rs:473` | Argument already popped into RDI; RIP at RSP |

   There is no register operand or register clobber. Kernel arithmetic flags
   change, but IRETQ reloads the saved user's flags. RAX's syscall result,
   RCX/R11's sanitized values, the created thread's RDI, and all restored GP
   registers survive the passing check. Timer/IRQ checks are inside their
   user-return branches, so kernel RIPs are not accidentally rejected.
   Independently executed the equivalent encoded TEST/JNZ predicate for all
   131,072 high-17-bit patterns, each with low 47 bits all zero and all one,
   at both frame offsets: **524,288 checks passed**. Frame layout and
   register preservation were additionally checked in source and product
   disassembly; that host probe does not execute a privilege transition.

3. **PASS — complete return and frame-writer inventory.**
   The table above covers every ring-3 IRETQ family. The IRQ macro expands
   for TLB and reschedule IPIs, AHCI, NVMe, virtio-blk, virtio-accel, xHCI,
   spurious, and the feature-selected keyboard, touchpad, audio, and test
   vectors (`kernel/src/arch/x86_64/idt.rs:617`). No unchecked user IRETQ or
   user-supplied saved-RIP writer was found.

   The two constructors write user RIP at `kernel/src/sched/thread.rs:572`
   and `:658`; they flow through the checked trampolines. Syscalls push RCX
   at `kernel/src/arch/x86_64/syscall.rs:931` and `:1033`. Both timer variants
   copy the CPU frame (`kernel/src/arch/x86_64/timer.rs:105`, `:242`). None
   escapes the corresponding check. There is no signal/upcall return API.

   No exception handler returns to ring 3. Routed user exceptions enter the
   diverging kill (`kernel/src/arch/x86_64/idt.rs:725`), and user page faults
   do so at `:1064`. The returning breakpoint handler (`:893`) is reachable
   through a DPL-0 gate only (`:274`); user INT3 instead gets #GP. Debug
   exceptions are contained. NMI halts (`:1435`), machine check diverges
   (`:1170`), and double fault and STOP do not return. The user-copy shim's
   explicit IRETQ (`:206`) follows an explicit saved-CPL-0 test (`:186`)
   and writes a fixed kernel recovery RIP (`:203`), not user data.
   There is **no SYSRET instruction** in the source inventory or rebuilt
   product disassembly. Mentions in comments are not executable paths.

4. **PASS — refusal context, ownership, and containment.**
   All checks branch before the user-restoring SWAPGS. Thus the refusal
   routine always has **kernel GS**. Syscalls use the current thread's
   kernel stack selected at entry (`kernel/src/arch/x86_64/syscall.rs:924`,
   `:1026`). Timers initially arrive on IST, but copy the frame to the
   current thread's kernel stack and switch there before the body
   (`kernel/src/arch/x86_64/timer.rs:90`, `:102`, `:112`, and its XSAVE
   counterpart). Device/IPI user entries use TSS.rsp0 on that thread's
   kernel stack; they use no IST. Both first-entry trampolines use the
   newly constructed thread's kernel stack. No refusal runs on user RSP or
   on the timer's shared IST stack.

   The IRQ target skips precisely its flag word (`kernel/src/arch/x86_64/syscall.rs:1791`).
   The shared target disables interrupts, captures RIP, aligns RSP to 16
   before CALL, and never returns (`:1795`). The Rust body resets x87/MXCSR
   before the kill/log work (`:1812`), stages its diagnostic (`:1815`), and
   invokes the existing process fault kill (`:1821`). Product disassembly
   confirms FNINIT/LDMXCSR precede the first Rust call. The stage-only log
   mode preserves nesting and does not wait for a preempted sink owner
   (`kernel/src/log/block_sink.rs:684`, `:691`).

   This is a boundary after the syscall body has unwound and cleared its
   in-syscall state with interrupts disabled (`kernel/src/arch/x86_64/syscall.rs:1646`).
   IRQ bodies have returned and released their guards; EOIs are already
   done (`kernel/src/arch/x86_64/idt.rs:1195`, `:1216`, and sibling bodies).
   The timer body's work and scheduler call have returned (`kernel/src/arch/x86_64/timer.rs:385`,
   `:421`); scheduler rotation drops its guard before an ordinary switch
   (`kernel/src/sched/scheduler.rs:1447`). Switch variants that carry locks
   release them on the new stack before reaching a trampoline
   (`kernel/src/arch/x86_64/context.rs:78`, `:100`, and XSAVE equivalents).
   No newly added path forgets a guard or releases a lock it did not acquire.

   A nested maskable interrupt from a kernel body saves CPL 0, skips the
   guard, and returns to that body; it cannot fault-kill the interrupted
   lock holder through this new path. The eventual outer user return has
   no body locks live. IF is zero in IRQ/timer/trampoline tails; the normal
   syscall tail already disables it, and the refusal stub also does CLI.
   Pre-existing fatal NMI/machine-check policies are not new nested kill
   routes. The kill derives the current PID, rejects KERNEL_PID
   (`kernel/src/sched/process.rs:5728`), drains only that PID's siblings
   (`:5773`, `:5809`), and defers heavy teardown to reap. Its scheduler exit
   acquires its own lock and releases it only after leaving the dying stack
   (`kernel/src/sched/scheduler.rs:2539`). It cannot return to the refused
   frame or kill an unrelated process through a user-supplied PID.

5. **PASS — scenarios and controls; coverage residual explicitly retained.**
   `one_page_program` builds one RX PT_LOAD at `0x7fff_ffff_f000`, with end
   `2^47` and entry `2^47 - 7`. The final bytes are
   `b8 ff ff 00 00 0f 05`: unknown syscall `0xffff`, ending exactly at the
   boundary (`kernel/src/test_harness.rs:15672`). The `top-page` spawn must
   return **`SpawnError::Elf(ElfError::SegmentAtUserTop)`**, matched by
   variant, not by a log substring (`:15682`, `:15690`). Then `ordinary`
   must run and exit 7 (`:15701`).

   The second scenario, `user_top_page_belt`, enables
   `user-top-page-mappable` itself (`kernel/Cargo.toml:829`): it deliberately
   gets the same page mapped through the old loader, executes SYSCALL, and
   demands exactly one new refusal count (`kernel/src/test_harness.rs:15711`,
   `:15726`), followed by another successful ordinary process (`:15729`).
   The loader control with its switch cannot satisfy `by_name` and fails at
   `:15699`; the belt control with its switch gets `refused = 0` and fails
   at `:15727`, even if the emulator's later user #PF kills the process.
   Both scenarios are registered, not ignored (`tools/xtask/src/main.rs:9417`,
   `:9428`).

   Seat Q reports both fixed scenarios passing and both controls failing,
   plus the listed entry/exit regressions passing. **Those boot results are
   Seat Q's, not runs by this reviewer.** QEMU was unavailable here.
   The refusal counter proves only the syscall refusing path in those
   scenarios. With the placement switch on, timer/device/IPI returns can
   in principle be driven by arranging interrupt delivery at the boundary
   after the final instruction; ordinary asynchronous timing does not make
   that deterministic. A test-only saved-frame injection at each stub
   would deterministically exercise its refusal and stack handling. Both
   first-entry sites can similarly be exercised with a kernel-built bad
   entry frame, but ordinary ELF/thread-create inputs are rejected before
   such a frame exists, even with the placement switch restoring `2^47`.
   Those deterministic refusing-branch tests are absent. Their shared
   predicate, offsets, GS, stack and control flow are reviewed here; their
   end-to-end refusing branches remain a disclosed coverage residual, not
   a demonstrated defect.

6. **PASS — kill switches and passing-path cost.**
   The placement switch restores the old constant and removes the new
   error/check (`kernel/src/mm/pmap.rs:122`, `kernel/src/loader/elf.rs:182`);
   the return switch expands the macro to nothing
   (`kernel/src/arch/x86_64/mod.rs:40`) and excludes the refusal machinery
   (`kernel/src/arch/x86_64/syscall.rs:1777`, `:1786`, `:1807`).
   Independently built the product feature list from
   `tools/xtask/src/main.rs:9915`, at opt-level 3, one codegen unit,
   `-Zub-checks=no`, with the same explicit build ID. Built the reviewed
   commit with both switches, then its main parent plus exactly the two
   feature declarations with both switches, in the same checkout path.
   Compared section bytes, not just lengths:

   | Section | Bytes on each side | Comparison |
   |---|---:|---|
   | `.text` | 1,633,093 | Identical |
   | `.rodata` | 198,256 | Identical |
   | `.got` | 304 | Identical |

   The fixed product also builds. This review's fixed build measured
   `.text` 1,633,413 (+320), `.rodata` 198,384 (+128), `.got` 304.
   The local size delta is not a reproduction of Seat Q's +384 text result;
   the required switched-off byte equality does reproduce. Product
   disassembly contains 13 TEST/JNZ sites, each with its memory test and
   conditional branch before SWAPGS. The steady-state cost is **two extra
   instructions per syscall and per interrupt return to ring 3**, and two
   once per first user entry. Kernel-return branches skip them. No cycle
   latency claim is inferred from instruction count.

7. **PASS — raw vendor manuals close the unsourced architectural point.**
   Read the raw Intel SDM PDF and AMD APM PDF, not an instruction-summary
   website. Intel's reference sections are named instruction entries inside
   chapter 3; AMD's IRET entry is in chapter 4, rather than having a separate
   numbered IRET subsection.

   * **Intel:** SDM Volume 2A, order 253666-093US, September 2026, chapter 3,
     **IRET/IRETD/IRETQ**, “64-Bit Mode Exceptions,” printed p. 3-498:
     **“If the return instruction pointer is non-canonical.”** This is a
     `#GP(0)` condition. In “Operation,” **RETURN-TO-OUTER-PRIVILEGE-LEVEL**,
     printed p. 3-493, the raw pseudocode says
     **`IF RIP is non-canonical THEN #GP(0); FI;`** before the CPL assignment
     on p. 3-494. Thus, for this kernel's ring-0 IRETQ, the noncanonical-target
     fault is at the old privilege, ring 0, rather than after successful
     entry into ring 3. This privilege conclusion follows from the ordering
     in the manual. [Raw Intel PDF](https://cdrdv2-public.intel.com/929353/253666-093-sdm-vol-2a.pdf#page=611).

   * **AMD:** APM Volume 3, publication 24594, revision 3.36, March 2024,
     chapter 4, **IRET/IRETD/IRETQ**, “Exceptions,” printed p. 399:
     **“The target offset exceeded the code segment limit or was non-canonical.”**
     This is under general protection. “Action,” **IRET_PROTECTED**, p. 394,
     tests **`temp_RIP is non-canonical`** and raises **`EXCEPTION [#GP(0)]`**
     before dispatching to IRET_PROTECTED_TO_OUTER_PRIV, whose first step
     changes CPL on p. 395. AMD therefore also specifies the old-privilege,
     ring-0 fault for this case. Read the unmodified publisher manual from
     this [raw PDF mirror](https://www.scs.stanford.edu/~zyedidia/docs/x86/amd-manual-v3.pdf#page=436);
     its [publisher PDF location](https://www.amd.com/content/dam/amd/en/documents/processor-tech-docs/programmer-references/24594.pdf)
     did not download successfully in this review.

   **The vendors do not differ on this IRET case.** The PR's expected
   ring-0 #GP from a noncanonical return RIP is right. It is distinct from
   the Intel/AMD SYSRET distinction. On the old path SWAPGS has already
   restored user GS, and the faulting instruction still belongs to ring 0;
   the kernel's fatal-CPL-0 policy follows (`kernel/src/arch/x86_64/idt.rs:725`,
   `:807`). The reported emulator #PF is not hardware evidence to the
   contrary. No real-hardware or KVM run was performed here.

8. **PASS — entry/exit pitfall consult is present and holds.**
   The PR body contains the required explicit consult, including classes,
   introduce/guard/not-applicable decisions and discriminators. Independently
   read `docs/concurrency-pitfalls.md`: CP-39 (`:1569`), CP-40 (`:1597`),
   CP-41 (`:1719`), CP-43 (`:1883`), CP-44 (`:1977`), CP-46 (`:2097`),
   CP-50 (`:2211`), CP-45 (`:2383`), CP-47 (`:2476`), CP-65 (`:3094`), and
   CP-71 (`:3434`), plus the CP-86/CP-93 return-boundary discipline.
   The checks preserve the DF/AC masks and sanitized registers. The new
   post-FPU-restore Rust call has a control reset, stack alignment, kernel
   GS and staged logging, as verified in items 2–4. No new governance lock
   or lock-order edge is added. The proposed new pitfall is consistent with
   CP-50's existing residual discussion of a faulting IRETQ.

   Also checked the prior-art principle on 2026-12-25 against
   [Linux v6.12 `page_64_types.h`](https://raw.githubusercontent.com/torvalds/linux/v6.12/arch/x86/include/asm/page_64_types.h),
   SPDX GPL-2.0: the four-level task limit subtracts a page from `1 << 47`.
   This verifies the principle; the PR's recollection of a particular
   explanatory comment is not needed as authority. No Linux code is copied
   into this change.

9. **PASS — built-image scan, with its extent stated.**
   Independently rebuilt all bins of `neo-init`, `neo-worker`, `neo-shell`,
   `neo-arthur`, `template-app`, `fault-probe`, and `fetch-broker` with their
   default features, using the unchanged userland sources at the main
   parent. Scanned ELF64 PT_LOAD headers, checking `p_vaddr + p_memsz`
   rather than file length or entry alone. Fourteen segment-bearing ELFs
   were below the limit; the largest end was `fetch-broker` at `0x58dc10`.
   The template output had no PT_LOAD and contributes no mapped segment.
   All seven explicit user linker scripts start at `0x400000`
   (for example `userland/neo-init/linker.ld:28` and
   `userland/fetch-broker/linker.ld:13`). The other user target uses a small,
   static code model (`userland/x86_64-unknown-neoplutarch.json:17`), with
   no discovered high-address linker placement in the build configurations.
   No ordinary built program in this scan occupies the last page. The
   intentionally constructed `top-page` harness ELF is the exception by
   design. I did not build every feature combination, the browser, or the
   full std-overlay suite; their complete artifact scan is not claimed.
   The loader check remains the enforcing boundary for any unscanned image.

Validation performed here: source/caller/IRET inventory; raw manuals;
exhaustive high-bit predicate execution; product fixed and switched-off
builds; same-path main-plus-declarations section comparison; product
disassembly; an additional successful FXSAVE build with `--no-default-features
--features browser-runtime,user-copy-fixup` (the default
`inference-preemptible` would otherwise select XSAVE), and disassembly of
its syscall exit, timer return and argument trampoline; and the
userland builds/header scan above. No close-gate run,
QEMU scenario, control boot, KVM run, or hardware run was performed. Seat Q's
reported scenario and regression executions remain attributed to Seat Q.

Cleanup: after pushing this RETURN, cleaned the relay build outputs and removed the relay-created `.review-1051` and `.base-1051` worktrees, their generated logs/PDF/tools, and pruned worktree metadata; no pre-existing files or outputs were removed.
