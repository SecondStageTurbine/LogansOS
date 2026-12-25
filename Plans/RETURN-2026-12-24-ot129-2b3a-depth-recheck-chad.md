<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 1030 — OT-129 2b.3 depth re-check (Chad)

Reviewed 2026-12-24. **F1 and F2 closed; F3 partly repaired but OPEN.** The original assembly loop now
fails, but the accounts are not fully held to the instructions. The requested scenario changes are present.
The unconditional depth proof remains **OPEN**: the actual checker fails on both images, as the seat reports;
832 bytes is not an enforced XSAVE ceiling; interrupt non-nesting remains a premise; and machine-check depth
is omitted contrary to the design. These are analysis/proof findings, not an observed kernel overflow.

Fetched and read the standing dispatch and queue line 1030. Read Seat Q's section 9 first. Reviewed exactly
`2ad7d23ca..5beaa88e9` on `claude/ot129-pq-2b-3a`, ending at the named commit. Its first-parent additions are
merge `63e28cd41`, checker `5cc14a9bf`, scenarios/RETURN `3552f0075`, and count correction `5beaa88e9`.
The three seat commits change only the checker, xtask scenario plumbing, test harness, three test features,
and RETURN; production changes brought in by the main merge are not changes made to obtain a passing check.
All implementation citations below are at `5beaa88e9`. Design citations are
`docs/THINK-2026-12-13-ot129-2b3-install-admission.md` at `b8575f2b5`, as in relay 1026; that design note is on
the design branch. Semantic search was unavailable; used direct reads and exact-symbol searches.

1. **F1 — CLOSED for the requested rejection, classification and recorded-frame checks.**

   `tools/xtask/src/stack_depth.rs:1092` examines every disassembled function containing `iretq`.
   `:1097` exempts the two named ring-3 returns; `:1100` separates the known maskable entries from exception
   names; an unclassified return fails at `:1104`. Exception treatment has a separate design failure below.
   `:1113` bounds the entire entry, including its account and reachable callees. An unresolved entry sets
   `reserve = None` and appends a failure (`:1125`); subsequent successful entries cannot restore a number.
   An orphan named handler fails (`:1139`), as does no recognized interrupt entry (`:1160`). `:1174` prints
   NOT BOUNDED. The zero used for synchronous-only comparisons at `:1212` and `:1326` does not turn that
   failure into success or print a fabricated interrupt total. `tools/xtask/src/main.rs:10001` through
   `:10014` propagates any such failure to the command's error exit.

   The gap includes the maximum of **all** recorded frames, including frames outside any followed chain
   (`stack_depth.rs:1245`, `:1266`), and fails at or above the extent (`:1273`). This closes the lost oversized
   recorded timer frame. It does not cure the assembly parsing hole under F3.

   Independently ran the two regression tests at `:1697` and `:1755`: the 2,097,152-byte timer frame with an
   indirect call is rejected, carries the oversized-frame failure and reports no reserve; the recursive
   timer handler is rejected. The first fixture lacks a stub and also correctly trips the orphan rule;
   the second uses the whole fixture with a real accounted stub. Tests at `:1791` and `:2015` also pass for
   an unknown `iretq` and a huge otherwise unreachable recorded frame.

2. **F2 — CLOSED for the requested complete direct-caller calculation.**

   `Graph::above` builds reverse edges for every direct call/tail transfer (`stack_depth.rs:858`), visits
   every ancestor (`:872`), and accepts a root only as the named `syscall_entry` base (`:185`, `:865`). A base
   which itself has a direct caller fails. Pointer-reachable callers/target fail at `:885`; a root without
   a recognized base fails at `:892`; callers' frame/stack-pointer problems fail at `:905`; reverse cycles
   fail at `:946`. The dynamic program takes the deepest predecessor chain, charging each caller frame
   and eight-byte return address (`:958`). Loaded data is scanned at every byte offset (`:553`); its code
   pointers and code constants feed the pointer rejection (`:1281`).

   `:1324` adds that whole chain, the inventory's own chain and any known asynchronous reserve, comparing
   against the whole 32,768 bytes (`:1331`). An unknown reserve already makes the overall check fail under
   F1. Independently ran the original 20,000-byte caller / 16,000-byte inventory test (`:1816`): it rejects
   the exact **38,342-byte** total. Also ran the unknown-root, data/code pointer, cycle and multiple-caller
   tests (`:1832`, `:1847`, `:1880`, `:1897`). This closes the old half-stack-only rule. The number remains
   conditional on the stack and XSAVE premises in item g.

3. **F3 — OPEN: accounts are required, but some downward adjustments bypass enforcement.**

   The original failure is repaired: without frame metadata `frame` requires a matching `ASSEMBLY` entry
   (`stack_depth.rs:96`, `:660`, `:665`). Accounted PUSH/positive-immediate SUB totals and backward loops
   containing those instructions are checked (`:250`, `:671`, `:677`); unlisted dynamic loads and the number
   of XSAVE reservations are checked (`:693`). A recorded function receives no name-based exception there.
   Independently ran my original 65,536-push loop at `:1925`: it fails both without an account and under
   `fpu_save_area_asm`'s accounted name. The replacement account tests at `:1958` also pass.

   However, the parser discards **any** immediate AND/ADD into RSP (`:411`) and any LEA mentioning RSP/RBP
   as its base (`:415`). It checks neither the alignment mask against 63 bytes nor a downward LEA against
   the account. Those instructions do not enter `dynamic_rsp`, `pushed`, `largest_sub`, or `grows_at`.
   `frame` and `stack_pointer_problems` therefore cannot hold the account to them. The global assembly gap
   scan (`:1251`) cannot recover these missing steps either.

   Two independently executed concrete analyzer inputs, using the unchanged passing `whole()` and
   `whole_sizes()` fixture at `:1600` and `:1647`:

   - Replace only the timer instruction at synthetic address `0x15004`, `andq $-0x40, %rsp`, with
     `andq $-0x200000, %rsp`. `check` returns **zero failures**, reserve 1,279 and gap 1,079 bytes. That mask
     can lower an eight-byte-aligned RSP by up to 2,097,144 bytes, beyond both the 63-byte alignment account
     and the 1 MiB guard. The account was not held to the changed instruction.
   - Make the timer's Rust handler call `0x18000`, and append an unrecorded function named
     `fpu_save_area_asm` there with `leaq -0x200000(%rsp), %rsp; movb $0, (%rsp);
     leaq 0x200000(%rsp), %rsp; retq`. `frame` returns **Ok(0)**; the whole `check` returns zero failures,
     reserve 1,287 and gap 1,079, despite a 2 MiB downward adjustment before the write.

   These inputs are disassembly text supplied to the analyzer, not executed kernel assembly. I found no
   such changed instruction in the reviewed kernel. Reject/account these adjustments before claiming
   every account is mechanically held to its code. Thus the original loop is closed; the broader F3
   requirement and universal assembly-gap claim remain open.

4. **4.3 — CLOSED for the additional optimized test-kernel scenario; limited evidence for a product.**

   `tools/xtask/src/main.rs:6448` selects `neo-test-signed-install-stack` for
   `install_signed_stack_product`. `:10549`, `:10576`, `:13496` and `:13510` apply the product constants:
   opt-level 3, one codegen unit and `-Zub-checks=no` (`:9885`, `:9893`, `:9909`). Medium preparation,
   timeout and output oracle use the same signed-stack scenario path (`:17528`, `:17775`).

   This supplies an optimized execution of the test kernel's stack/canary, hashing-depth and contention
   scenario. Seat Q reports one passing run and 95,664-byte high-water; I did not rerun QEMU. It does not
   run the product feature set (`:9772`), prove every profile that might ship, or establish product-wide
   interrupt capacity. In contrast, `stack-depth`'s product **static** build does add that feature list
   (`:10029`). Those two uses of “product” must remain distinct.

5. **4.4 — CLOSED for asserting daemon-thread heartbeat under held-stack contention.**

   `kernel/src/test_harness.rs:51000` kicks the daemon every poll, sampling heartbeat only after observing
   BUSY. Reset and first/last subtraction are at `:51017` and `:51024`. Two simultaneous verifiers must see
   a positive difference (`:51610`). In both generation/verification orders the first holder stays parked
   until a second arrival has yielded at least three times and the sampled heartbeat has advanced at least
   twice (`:51747`, `:51769`); only then is it released (`:51780`). Start/stop bracket both legs (`:51882`).

   Scope: two BUSY observations during the free-running verifier leg do not show uninterrupted occupancy
   between samples; the parked-holder leg does provide that continuous interval. The assertion proves
   daemon-thread scheduling progress, not actual reclaim/prefetch throughput: `residency_daemon.rs:71`
   starts disabled, `start` only spawns (`:307`), and `:333` through `:336` increments heartbeat even when
   disabled. This scenario does not enable it. The seat's daemon-removed negative run is reported evidence,
   not a run I performed. These limits do not negate the requested new heartbeat assertion.

6. **4.5 — CLOSED for wiring the three existing discriminators with `signed-install`.**

   `kernel/Cargo.toml:1913` through `:1915` combine each original feature with `signed-install`, which brings
   the wide guard and inference-stack path (`:1837`). Scenario registrations are
   `tools/xtask/src/main.rs:4614`, `:4621`, `:4628`; the ready-kill case keeps its userland discriminator.
   Harness names select the same original test bodies (`kernel/src/test_harness.rs:290`, `:302`, `:382`,
   `:7119`, `:7122`). Test-anchor injection is scoped to these names and reset after the build
   (`main.rs:10545`, `:10561`, `:13550`). The two extended-state cases retain QEMU's max CPU selection
   (`:19136`), preventing a silent fallback from standing in for the intended XSAVE exercise.

   Seat Q reports all three passed. They preserve existing feature-on batteries; they do not inject an
   interrupt at maximum signature depth or test every switch instruction with live register patterns.
   Independently ran shard coverage: 613 scenarios, exactly once each across eight shards.

7. **g — Rule on each printed premise (`stack_depth.rs:1351`).**

   - **832-byte extended-state area: OPEN as an unconditional bound; yes, it needs the cap before reliance.**
     `:61` substitutes 832 for the former guessed 16 KiB ceiling. The enabled mask is fixed, but the kernel
     computes a size from CPUID and publishes it without an upper check (`kernel/src/arch/x86_64/fpu.rs:308`).
     `fpu_logic.rs:39` takes the maximum of EBX, legacy/header and enabled components' ends, rounded up.
     Concrete input: BSP CPUID reports EBX=16,384, with AVX offset=576 and size=256. The kernel accepts and
     reserves 16,384; this analyzer still charges 832. For example the reported dev synchronous hashing
     total alone grows from 22,807 to 38,359 by replacing the syscall area's 832 with 16,384, before any
     interrupt. A boot cap on the computed, rounded published size at 832 would enforce this premise;
     existing AP checks already reject a CPU needing more than the published policy (`fpu.rs:229`,
     `fpu_logic.rs:106`). A fixed mask and printed warning do not enforce the ceiling. I made no cap change.
   - **32 KiB thread stack: CLOSED for these two static configurations.** The checker constant at `:69`
     matches `kernel/src/sched/thread.rs:58` and the allocation's `STACK_WORDS` (`:66`). The exceptional
     real-brain test feature uses 256 KiB (`:65`); neither static configuration selects it. Taking 32 KiB
     there would be conservative anyway. A future smaller stack must update/rebind this premise; the
     checker does not read it automatically.
   - **One interrupt at a time: CONDITIONAL, OPEN as a mechanically established universal bound.** Interrupt
     gates clear IF (`kernel/src/arch/x86_64/idt.rs:311`); the inspected scheduler path keeps IF masked
     (`scheduler.rs:1445`), and IRQ-safe lock restoration respects the saved state
     (`sync/irqsafe_mutex.rs:134`). These support the current source intent. The tool expressly does not
     prove it (`stack_depth.rs:1354`). Concrete analyzer input: replace the fixture timer handler's RET
     with `sti; nop; retq`, keeping its recorded 200-byte frame. Independently confirmed zero failures and
     the same one-entry reserve. If further interrupts arrive after STI while prior frames remain live,
     that reserve is insufficient. This is a proof condition requiring an audited/enforced invariant,
     not evidence that current handlers actually nest or a request to change scheduler policy here.

8. **h — OPEN against the design: machine check cannot be excluded with synchronous fatal faults.**

   Listing/excluding NMI and double fault from this stack's reserve is appropriate because their ISTs are
   separate (`kernel/src/arch/x86_64/idt.rs:297`). Treating faults caused by the verifier under its fatal
   contract is also distinct from bounding normal success. But the design explicitly includes machine
   check on the interrupted stack in the asynchronous reserve (design `:101`, `:368`). Its IDT entry has
   no alternate stack (`idt.rs:291`); its handler uses that stack before halting (`:1167`). Fatality alone
   does not satisfy that explicit requirement.

   `stack_depth.rs:1094` only discovers entries containing IRET, then excludes matching exception names
   (`:1101`, `:1164`). The real non-returning machine-check path does not even enter that inventory; the
   report's “exception entries: 2” is not a list of every installed exception. Concrete independently
   tested input: append `kernel::arch::x86_64::idt::machine_check` at `0x18000`, with
   `subq $0x80000, %rsp; ud2`, record its frame as 524,288 and leave the passing whole fixture unchanged.
   The analyzer returns zero failures, exception count zero and reserve 1,279. A machine check arriving
   during verification would require the excluded space. Account for this required path, or have the
   design changed by its owner; this relay does neither.

9. **i — Section 9.8 disclosure checked; some allowances remain conditions, not closure.**

   The table is at Seat Q's RETURN `:405`. The 16 KiB to 832-byte reduction weakens an assumed ceiling;
   neither old nor new number was enforced. Item g rules on the new one. Removing
   `assembly_without_a_recorded_frame_counts_what_it_pushes` is justified: it blessed the F3 behavior being
   rejected. Its replacement refusal and account tests are stronger for the original inputs, although
   the additional hole above remains. Twelve old tests minus one removed plus sixteen added gives 27.

   Removing the half-thread-stack subchain rule is justified by F2's whole-stack calculation. The command
   now fails rather than succeeding with guessed interrupt sizes, which strengthens rejection; it is still
   not wired into a gate. Test-root use is appropriate for the three non-installing test configurations and
   is not product trust-root evidence. Excluding machine check is an unapproved relaxation of the cited
   design, not an acceptable closure. The reported feature-specific clippy failures are disclosed; I did
   not rerun those lint configurations or establish their claimed baseline equality. The three seat
   commits add no ignored test, raised timeout or raised measurement budget. “No test was ignored or
   loosened” must be read alongside the explicitly acknowledged removed test, not as “none was deleted.”

10. **j — CLOSED for section 9.3's actual maskable-entry list, reason counts and conditional figures.**

    I built both images and independently reproduced:

    | Entry | Dev | Product |
    |---|---|---|
    | `timer_isr_entry` | 34 reasons | 22 reasons |
    | `reschedule_ipi_entry` | 2 non-panic non-returning paths | `sched::exit` non-returning |
    | `ahci_msi_interrupt_entry` | 1 indirect lazy-initializer call | 1 indirect `spin::Once` call |
    | `xhci_msi_interrupt_entry` | bounded at 1,511 bytes | 3 indirect `spin::Once` calls |
    | `i2c_hid_interrupt_entry` | absent | 21 reasons |

    The timer categories in the seat's text match the output: allocator/drop/serial/scheduler/BLAKE3
    recursion, indirect logging/formatting/drop/lazy-initializer calls, non-panic non-returning scheduler
    paths, and seven unaccounted BLAKE3 assembly functions. Product I2C-HID's reasons equal the product
    timer's set minus `sched::exit`. The analyzer walks the unspecialized call graph: for example the
    reschedule IPI's exit branch is guarded by `from_ring3 != 0` (`idt.rs:1197`), so this rejection is
    conservative for an interrupted kernel verifier. A failure is not a claim that every flagged branch
    can execute in that particular ring-0 context.

    Six entries are bounded in each build: 6/9 dev, at most 1,687 bytes; 6/11 product, at most 1,223.
    Signature entry/switch figures match 61,376/63,040 dev and 93,024/94,688 product. The recorded maximum
    frames/gaps match 43,640/43,648 and 51,832/51,840. Hashing above/below/totals match
    20,143/2,664/22,807 and 7,375/1,368/8,743. Enforcement/report sites are `stack_depth.rs:1113`, `:1191`,
    `:1245`, `:1287`, `:1324`; the seat's table is at RETURN `:279` through `:305`.

    I found no additional current maskable entry falsely declared resolved in that list. Its bounded
    rows are synchronous or per-entry figures **under the printed premises**, not a bound for verification
    plus all asynchronous arrivals. In particular they cannot bound machine check, validate 832 on every
    admitted BSP, or close F3's universal assembly-gap claim. The statement that overflow catching holds
    simply because the recorded largest frame is small (seat RETURN `:311`) is stronger than this evidence:
    recorded frames alone do not account for every assembly adjustment. The missing interrupt capacity
    remains the PM/design-owner question in 9.3; no production fix or design choice was made here.

Prior-art item: **CLOSED for this re-check's scope.** Seat RETURN section 9.9 (`:419`) supplies the pitfall
account: CP-63 daemon/waiter progress, CP-74 depth, CP-38/41 extended state, CP-95 ready-kill. Checked these
against `docs/concurrency-pitfalls.md:84`, `:87`, `:109`, `:120`, `:141` and the cited changes. These are
reused mechanisms and test/host changes, not a new driver requiring a new external survey. The offered
parser pitfall is apt, but the AND/LEA inputs show it is not fully guarded yet.

Validation performed: `cargo test -p xtask stack_depth` — 27 passed, none failed/ignored;
`cargo xtask stack-depth` — both dev and product kernels built, then exit 1 with exactly the entries/counts
above; an additional `--elf` check of the dev artifact also exited 1; `xtask shard-coverage 8` — 613 scenarios
partitioned exactly once. Four temporary host tests independently confirmed the two account counter-inputs,
the STI premise and the omitted machine-check path; their successful assertions confirm analyzer acceptance,
not safety of those inputs. Temporary probes changed no tracked reviewed source. I did not run QEMU, the
23 scenarios, feature clippy, the workspace suite, close-gate, CI or hardware tests. Runtime measurements
and the negative daemon control quoted above belong to Seat Q's report.

Cleanup: removed relay worktree `.relay-1030-review`, its build output, temporary probes and logs after pushing; no build output was created outside the worker folder.
