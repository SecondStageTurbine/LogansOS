<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1033 — interrupt-window primitive, round 4 — Janus

**Verdict: OPEN / request changes to the comparator and its claims.** R3.1 is closed, the two new counted USB locks pass, and every earlier runtime pass is retained with its previous qualifications. I independently reproduced the tip's byte-identical feature-off/on `.text`. However, the comparator still calls a demonstrated pair of behaviorally different ELF fixtures IDENTICAL, and one malformed-input parse error still exits 1 instead of 2. I cannot give the requested all-items-clear PR verdict yet. Neither finding is evidence of a runtime defect in the rebuilt primitive.

Reviewed exactly `af7849455..6dd25c38c`, eight commits, with the prior relay-1021 RETURN and the rebased core SMP/memory context. Reviewed tip: `6dd25c38ce08364cd72bf4f78612579ecc413400`. RETURN branch: `codex/irq-window-primitive-r4-janus`, starting from fetched `origin/main`, `10e199f73cb5b4e15a787edb1940fe50ed98e5a9`. Source citations below are at the reviewed tip. The two-static conversion is `fabbfb6ff` in this range; the dispatch's older `b37a9b3a8` object was unavailable, so I reviewed the actual rebased patch rather than assuming that label resolved.

Semantic search was unavailable; used direct file reads.

| Dispatch item | Result |
|---|---|
| R3.1 routing, fault-kill contract, host discriminator | **CLOSED**, with the existing stage-or-counted-drop durability contract, not a lossless-output guarantee |
| Ungated stage enter/leave CPU reads | **CLOSED on current call paths**; kernel GS is the justification, but “only fault-kill” is not an accurate caller inventory |
| Comparator: prior absolute-value and anonymous-byte counterexamples | **CLOSED**; both now exit 1, and both still exit 0 with the old script |
| Comparator: actual PC-relative target / IDENTICAL claim | **OPEN, R4.1**, instruction with a trailing immediate resolves into the wrong object |
| Comparator: every parse error exits 2 | **OPEN, R4.2**, oversized section-table offset raises uncaught `OverflowError` |
| Text comparison and which kernels change | **CLOSED**; reproduced tip off/on, historical comparisons remain seat evidence |
| Degraded-state reader wording | **CLOSED** |
| EVIDENCE and SEEN counted-lock conversions | **CLOSED** |
| CP-127 and report table | **CLOSED** |
| Every earlier pass | **Retained**, as detailed below |

**1. R3.1 — closed.** `kernel/src/log/stage_route.rs:21` returns false for mask zero without invoking `own_bit`; returns true for a nonzero mask and unreadable GS without invoking it; otherwise tests this CPU's bit. `kernel/src/log/block_sink.rs:709` passes the CPU read as a closure/function value, not an eagerly evaluated ID. Evaluating the readiness argument itself is an atomic load, not a GS read (`kernel/src/sync/held_kernel.rs:69`, `:182`).

For the original interleaving, CPU 0 sets its stage bit, CPU 1 marks global GS readiness unknown, then CPU 0 prints: `block_sink.rs:523` routes to `write_fmt_staged` and returns. Both acquisitions there are single tries (`:715`, `:722`); `StageOnly::write_str` only copies or counts a drop (`:638`). Neither the blocking inner acquisition at `:217` nor `flush_locked` is reached. A reader that sampled healthy readiness before the remote mark can instead read its own still-valid GS, find its own bit, and stage. With local interrupts disabled the fault-kill's CPU identity and enclosing bit cannot change between entry and these prints.

The actual fault-kill scope starts before its first diagnostic (`kernel/src/sched/process.rs:5742`) and ends immediately before scheduler exit (`:5823`). Its admission withdrawal calls `cancel_pid` (`:5806`), whose traces use nested stage-only scopes (`kernel/src/ai/admission.rs:355`, `:375`, `:408`); that cancellation path does not call `flush_pending`. Nesting preserves the caller's bit (`block_sink.rs:685`, `:692`). The remaining retirement work does not explicitly install, flush, or invoke the waiting sink delivery. The reaper drains staged output later (`kernel/src/sched/scheduler.rs:3783`). Thus the stated normal fault-retirement no-sink-wait/no-block-I/O contract at `process.rs:5712` holds; this is not a claim that arbitrary panic, custom formatting, or direct calls to the public `flush()` API are made safe by the bit alone.

**Outside the section, safe does not mean lossless.** If CPU 0 has a section open, readiness is false, and CPU 2 prints, CPU 2 also stages. Successful staging sets `FLUSH_PENDING` under the sink locks (`block_sink.rs:728`); the flusher takes those same locks before clearing the flag and flushing (`:741`, `:746`, `:749`). A failed try leaves pending work for a later attempt. There is no wait for the stage mask to become zero, and unknown readiness does not prevent normal-context `flush_pending`. This introduces neither a sink-lock wait nor a flag-clear/staging race on that CPU.

It can, deliberately, lose the durable copy: with all 4,096 staging bytes occupied, CPU 2's next nonempty fragment copies zero bytes and increments `DROPPED_CONTENDED_LOGS` (`:643`, `:647`). Contention similarly drops and counts (`:715`, `:722`). The serial path writes to an installed UART before entering this sink (`kernel/src/drivers/console/serial.rs:432`, `:460`), but UART absence or terminal shutdown prevents any unconditional promise that every line survives somewhere. CP-127 explicitly accepts delayed durability or a counted drop. I accept that existing contract; I do **not** confirm the stronger literal assertion that staging every CPU cannot lose output. A stopped system also cannot promise eventual durable draining.

**Host evidence is enough to close this routing repair.** All 20 host tests passed. Temporarily replacing only `must_stage`'s body with `mask != 0 && gs_ready && mask & own_bit() != 0` made `open_section_with_gs_unknown_stages_without_reading_gs` fail at `tools/irq-window-logic-tests/src/lib.rs:34`; the other two routing tests passed. The original source was restored and all 20 tests passed again. The panic-on-read callback checks laziness, while source inspection establishes its integration with the actual writer. The unknown-GS scenarios select the NMI/PF feature sets (`kernel/Cargo.toml:2638`, `:2645`; `tools/xtask/src/main.rs:9143`, `:9161`), not a durable-sink scenario; their results do not exercise this conjunction. A combined guest discriminator would improve coverage, but its absence is not a separate blocker for this small pure decision and audited call path. The seat's sink-held fault-kill test/control results remain the seat's runs.

**Ungated enter/leave reads are justified, but not by “only fault-kill.”** `block_sink.rs:684`, `:691`, `:697` require a locally valid kernel GS. User-fault entry establishes it before containment (`kernel/src/arch/x86_64/idt.rs:727`, `:1020`); exit-group is a kernel syscall path inside `without_interrupts` (`process.rs:5854`), and the test fault-exit stand-in disables interrupts (`:5760`). Other current callers include admission traces (`admission.rs:409`), HID pump diagnostics (`kernel/src/drivers/usb/hid_keyboard.rs:450`, `:467`) and the i8042 pump (`kernel/src/drivers/ps2/i8042.rs:918`). These are ordinary kernel-GS paths, not the unknown-local-GS fatal handlers. The device diagnostics can also run in normal kernel context; they do not park or migrate within these short print scopes. A remote fatal marker or failure to publish global READY does not invalidate their local kernel base. Adding the global gate to enter/leave would lose the identity needed to maintain the mask. No current bad-local-GS caller was found; a future entry path must establish this precondition explicitly.

**2. Comparator — earlier fixes confirmed, two items still open.**

| Mechanism | Check and ruling |
|---|---|
| Absolute symbol | `tools/irq-window-logic-tests/reloc-compare.py:214` compares name/value/addend. The value-1/value-2 fixture at `reloc-compare-tests.sh:89` now exits 1. **Closed.** |
| Anonymous data | `reloc-compare.py:170`, `:177`, `:197` use the target's section and hash the entire selected gap, with length/offset; the byte-40 fixture at `reloc-compare-tests.sh:105` now exits 1. **Closed for the prior counterexample**; selecting the correct gap still depends on target resolution, as R4.1 shows. |
| Unmapped target | `reloc-compare.py:182`, `:185` reject a target for which the fallback finds no acceptable section. The documented absolute/undefined/sized-symbol and past-end-marker cases have their own representations (`:214`, `:216`, `:218`, `:227`), so this is not universal validation of every symbol's address. **Closed for the former common `unmapped` token.** |
| Image-end marker | `reloc-compare.py:227` compares name/addend/section/distance beyond section end. The real tip kernels parse successfully with this rule. **Closed within the stated exclusion of section/segment layout.** |
| Four-byte PC-relative target | `reloc-compare.py:73`, `:229` always add four. Correct for the usual trailing displacement/call field, **not every PC32 instruction: R4.1 open**. |
| Parse error exit | `reloc-compare.py:263` catches the previously observed truncation/index/value failures, and the shipped malformed fixtures exit 2. **R4.2 open** for the uncaught conversion overflow. |

I ran all ten shipped fixtures successfully. Running those same fixtures against the script from `af7849455` reproduces exactly three failures: absolute-value difference accepted, anonymous byte-40 difference accepted, and truncation exits 1 instead of 2.

**R4.1 — a trailing immediate makes PC32 resolve one byte short.** These two small linked ELF comparison fixtures differ only in the final byte below: 7 in A, 8 in B. Assemble with GNU `as --64` and link each with `ld -m elf_x86_64 --emit-relocs -e f`.

```asm
.text
.globl f
.type f,@function
f: cmpb $7, .Lblob(%rip)
   sete %al
   movzbl %al, %eax
   ret
.size f, .-f
.section .rodata
.globl prefix
.type prefix,@object
prefix: .byte 42
.size prefix, .-prefix
.Lblob: .byte 7                 # B uses 8
```

Observed unchanged comparator output for A/B:

```text
symbols: 1 functions, 1 objects, 15 bytes, 1 relocations
RESULT: IDENTICAL
```

Exit status is **0**. I also linked each object to the same host wrapper, `extern int f(void); int main(void) { return f(); }`: A returns **1**, B returns **0**. This is a functional difference, not different unused padding.

The instruction is seven bytes; its relocation field starts two bytes in and is followed by the one-byte immediate. The relocation is `R_X86_64_PC32 .rodata - 4`. With `.rodata` at `0x402000`, the actual load reaches `0x402001`, `.Lblob`. `reloc-compare.py:229` instead computes `0x402000`, and `:230` finds the unchanged sized `prefix`. It never hashes the anonymous byte. The correct instruction-relative adjustment here is five bytes from relocation place to next RIP, not four. The comment at `:71` explicitly mentions a short immediate but still uses the wrong adjustment.

The report's target description at `Plans/REPORT-2026-12-13-irq-window-primitive.md:203` therefore is **not exact**: the computed address is not always “the address it reaches.” The narrow dictionary predicate at `:210` does describe the script's record equality, but its surrounding actual-target/anonymous-data interpretation does not hold for this input. The changed byte is referenced data, not the unreferenced bytes or section/segment layout excluded at `:212`. Fix or reject this unsupported resolution and add this negative fixture before relying on that inference. Even after fixing it, record equality is not general program equivalence or whole-image equality.

**R4.2 — a parse error still exits 1.** Start from either valid fixture above and replace the ELF64 `e_shoff` field (eight little-endian bytes at offset `0x28`) with `0xffffffffffffffff`. Comparing the original with that file raises `OverflowError: Python int too large to convert to C ssize_t` in `struct.unpack_from` at `reloc-compare.py:103`. `load`'s exception list at `:268` omits `OverflowError`, so the observed process exit is **1**, not **2**. The report's universal exit-2 claim (`:207`) and Round 4 table row (`:33`) remain false. Validate section-table offsets against the input length and route this parse failure to exit 2; retain a fixture for it. This is an error-classification defect, not another accepted-equal pair.

**3. Text — closed, with independently reproduced tip evidence.** I built the exact tip twice from `kernel/`, using the pinned toolchain and `cargo rustc -Zjson-target-spec --release --features product[,syscall-irq-windows] -- -C link-arg=--emit-relocs`, in a relay-local target directory. Both builds succeeded. The comparator reports **1,208 functions, 468 objects, 5,388,151 bytes, 31,026 relocations; IDENTICAL**. Independently reading the ELF sections, without relocation normalization, gives:

| Section | Size in both | Address, size and stored bytes |
|---|---:|---|
| `.text` | 1,200,880 | Equal |
| `.rodata` | 152,208 | Equal |
| `.data` | 44,848 | Equal |
| `.got` | 144 | Equal |
| `.rela.dyn` | 15,072 | Equal |
| `.bss` | 4,210,449 | Equal address/size; no stored bytes |

Whole ELF files differ. The independent raw-section results support this particular off/on pair despite R4.1; they do not repair the general comparator.

The report now distinguishes the pairs correctly (`:224`, `:230`, `:232`, `:233`): the rebased tip off/on pair above; the pre-rebase off/on pair; round-3 off versus round-4 off **before the rebase**, differing only in the `write_fmt` record (1,983 to 1,972 bytes, unchanged total text size); and round-2 off versus round-3 off. The latter explanation names the PF marker, sink gate, inlined `lock_site!` line-number constant, and conservative anonymous-gap differences (`:235`). The whole branch's counting/lock migrations affect both feature configurations (`:244`). I confirmed the relevant source changes and the corrected distinction; I did not independently rebuild the historical three-commit comparison or certify its 515-record breakdown. In particular, “only `write_fmt`” is not asserted for all changes from rebased `af7849455` to this tip, which also converts the new USB locks.

**4. Degraded-state wording — closed.** The report at `:105` now says readers that **observe** degraded state refuse GS and a read already started on a healthy CPU may finish. That matches the Acquire check in `held_kernel.rs:69` and the gates in `switch_mutex.rs:66`, `:324`. A remote mark does not drain in-flight readers or invalidate their local base. Terminal handlers mark before their own affected reads and never resume; the timer has its separate kernel-GS contract (`held_kernel.rs:156`). This is the qualification requested in relay 1021.

**5. New counted locks — closed.** `EVIDENCE` is counted at `kernel/src/drivers/usb/boot_eth0.rs:32`. Its writer `record` copies the result of boot bring-up (`:231`, `:235`); `evidence_summary` copies it, drops that guard, then copies `SEEN` before printing/flushing (`:255`). The summary is called at the boot evidence point (`kernel/src/main.rs:1171`). No EVIDENCE guard is held across printing or device pumping.

`SEEN` is counted at `kernel/src/drivers/usb/mod.rs:235`; `note_seen` updates its fixed-size log (`:239`), and `seen_devices` copies it (`:257`). Writers are the device-offer/enumeration path (`:326`, `:346`), reached during boot or normal hotplug port service (`:448`, `:458`). The actual xHCI MSI handler only drains a bounded event burst through its IRQ-safe event state (`kernel/src/drivers/usb/xhci.rs:866`, `:874`); it does not enumerate devices or reach these evidence locks. Its entry establishes kernel GS (`kernel/src/arch/x86_64/idt.rs:620`, `:1263`). Neither new mutex is acquired in an interrupt path that strands a thread-held lock or breaks charge balance. Early/unpublished readiness uses BOOT; later acquisitions charge the published thread; release uses the saved charge (`held_kernel.rs:76`, `:113`). The patch changes the types/constructors only, not lock scopes or masking.

**6. Pitfalls and all earlier passes — retained.** CP-127 has both an index row (`docs/concurrency-pitfalls.md:163`) and a full entry (`:5075`), with the actual remote-mark/full-buffer schedule, the safe fallback, and its explicit durability cost. The report row at `:272` matches the implemented repair and host discriminator. This satisfies the required pitfall section for this concurrency change; its stated source is this project's observed case.

| Earlier pass | What I rechecked at this tip |
|---|---|
| F1 permanent poison / exact drain | `kernel/src/sync/held.rs:51`, `:74`: CAS updates never clear POISON; saved charges still exist after poisoning. Exact-limit/overflow/underflow/drain host tests pass. |
| F2 saved charge, switch, reap | `held.rs:128` swaps the pointer to null once; `switch_mutex.rs:301`, `:356`, `:394` discharge before unlock. `scheduler.rs:943` publishes beside thread identity; `:2618` discharges the exit token before switching, while physical unlock occurs on the new stack. `thread.rs:294`, `:326` release owned resources but quarantine nonzero-counter storage. |
| F2 costs and migration qualification | Quarantine still permanently retains one Thread allocation plus allocator overhead and has no recovery after a later force-unlock; repeated kernel lock leaks can exhaust memory. Deferred totals still require a clean syscall return. Saved-counter lifetime remains valid; held-lock migration and future scheduler stealing require the previously stated separate evidence/contracts. |
| F3 current lock audit / grouped alias | `tools/irq-window-logic-tests/src/lib.rs:449`, `:518`, `:610`, `:656`, `:676`, `:698`: grouped-use walk, sync wrapper rule, export/foreign-type/dependency audits pass. `sync/spin.rs:21` exports the counted mutex. This remains source spelling plus review, not type-resolution completeness; the heap's IF-off exception and dependency caveats remain. |
| F4 returning skip/deferred reports | `irq_window.rs:78`, `held_kernel.rs:45`, `:53`, `scheduler.rs:1995`: returning skip paths only record totals; printing requires zero held count before the syscall-return scheduler lock. An unexpected debug skip still intentionally asserts. |
| F5 caller IF | `irq_window.rs:137`, `:143`, `:154`: IF=1, IF=0/skip and IF=0/success restore the incoming state on returning enabled paths. Feature-off is direct `f()` (`:129`). |
| F6 ordered-lock and fatal-PF fixes | `switch_mutex.rs:84`, `:121`, `:136` gate identity and release by saved key. `idt.rs:1028` marks before PF tracing (`:1060`); `observability.rs:418` gates its CPU read. The NMI/DF/MC/common fatal markers and previously checked overlay/allocator/test-witness gates remain; no Round 4 edit removes them. |
| Three F7 fixes | `irq_window.rs:143` restores skipped IF=0; `held_kernel.rs:104` avoids asserting again just because a counter is already poisoned; `timer.rs:356`, `:421` compare the interrupted thread's own counter rather than shared BOOT. |
| F7 acceptance legs and controls | `test_harness.rs:46855`, `:46943`, `:47038`, `:47071`, `:47104`, `:47144` retain counted tries/initializers, caller-IF changes, switch/SIMD, quarantine, poison and cross-CPU/Once witnesses; `:47146` explicitly skips the cross-CPU leg on one CPU. `tools/xtask/src/main.rs:26547`, `:26567`, `:26577` require the diagnostics, including real NMI/PF evidence. These are source checks, not new guest runs. |
| Primitive scope / core instruction sequence | `irq_window.rs:73`, `:99`, `:116`, `:129` retain exact-zero eligibility, off-mode inert bodies and the memory-clobbering `sti; nop; cli`. No production caller was added. |
| Remaining pitfall rows | Report `:269` through `:284` retain the counted-lock/STI-shadow, GS-entry, deferred-log, compiler/order/publication, stack/counter-lifetime, SIMD, stopped-holder, Once, ABA, kill/return and deferred copy/shootdown assessments. Their earlier limited claims remain valid; they do not claim that a syscall now uses a window. |

The prior coverage debt remains: a real release-build skip, a held-lock migration, and actual ring-3 NMI entry were not newly demonstrated. The first syscall integration still needs its own kill/copy/shootdown boundary discriminators. None is a new Round 4 runtime failure.

**What I ran / did not run.** Ran the 20-test host suite before and after the temporary old-expression control; all ten comparator fixtures; the old-script fixture regression; the two new comparator probes above; both exact-tip release product builds; per-symbol and independent raw-section comparisons; and `git diff --check`. Product builds succeeded with their reported warnings. I did not run QEMU (no executable available), clippy, the historical product pairs, or other feature-set builds. The seat's one/four-CPU primitive/control runs, 59/60 local sweep, USB scenarios and sink-held controls are attributed to the seat. `lapic_timer_tick_x2apic` is excluded as dispatched and is not a finding here. No close-gate or disk-reclaim operation was run. Only this RETURN is committed.

Cleanup: removed the relay-created `.relay-1033-review` worktree and pruned its registration, removed all relay probe sources/binaries/ELFs/build logs, and cleaned the relay-local `target-relay1033` with `cargo clean`; no build output was created outside the worker folder, and pre-existing work was left alone.
