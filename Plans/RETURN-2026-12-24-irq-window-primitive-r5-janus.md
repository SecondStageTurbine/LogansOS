<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1037 — IRQ-window primitive, Round 5 — Janus

**Verdict: OPEN on the image comparator's loader-equality claim and a minor caller-inventory omission. R4.1 and R4.2 are CLOSED.** The actual tip's off/on load segments compare byte-identical, and its positive control is detected. No new runtime defect in the primitive was established. Earlier runtime passes remain retained with their earlier qualifications; I cannot yet give the requested all-items-clear PR verdict.

Reviewed exactly `48fc94a10..787c1e6a8`, two commits (`4c936114b`, `787c1e6a8`), at tip `787c1e6a8a51ffb553aa33b6c5d8872aff134083`. Round 3 resolves to `712f07fb4`. RETURN branch: `codex/irq-window-primitive-r5-janus`, based on fetched `origin/main` at `9501021f2dacff7a760ba8efc8f7b92ac2883770`. Citations are at the reviewed tip unless explicitly external.

Semantic search was unavailable; used direct file reads and exact-symbol searches.

| Dispatch item | Result and enforcing evidence |
|---|---|
| Kernel delta | **CLOSED.** `git diff` shows only six added doc-comment lines in `kernel/src/log/block_sink.rs:684`; no kernel executable change in this two-commit range. |
| Image comparison mechanics | **CLOSED for the stated projection.** `tools/irq-window-logic-tests/image-compare.py:49` reads type/machine/entry; `:55` walks program headers; `:62` records every PT_LOAD's virtual address, file/memory sizes, flags, alignment and file bytes; `:65` and `:78` record every allocated section's listed metadata and bytes, with NOBITS represented by size. `:96` compares the records. No symbol or relocation interpretation. |
| IDENTICAL establishes the loaded kernel | **OPEN, R5.1 below.** `image-compare.py:58` discards every non-PT_LOAD program header, including this kernel's PT_DYNAMIC. Equality proves the pre-relocation load-segment projection, not all loader inputs or the post-loader state. |
| Bounded reads / exceptions | **CLOSED for file-range reads and read/parse exceptions.** `image-compare.py:37` checks ranges before slicing; header unpacking uses bounded buffers; `:65`, `:69`, `:75`, `:77` bound section headers, names and content. `:82` catches ordinary read/parse exceptions and exits 2. This is not complete ELF semantic validation: R5.1 supplies an invalid dynamic header that is silently ignored. |
| Actual tip off/on | **CLOSED for equality; count discrepancy noted.** Independently rebuilt both: IDENTICAL, 3 PT_LOAD segments, **1,413,840** loaded file bytes, 15 allocated sections. The report's **1,413,648** total was not reproduced (difference: 192 bytes). Both local builds have the same count; `.text` is 1,200,880 bytes. No cause for the count discrepancy is asserted. |
| Unknown-GS 2 → 4 control | **CLOSED.** Changed only `kernel/src/sync/held_kernel.rs:26` in the temporary checkout, rebuilt product/off, and compared with unmodified off: DIFFERENT, exit 1; first differing address `0xffffffff800c5fde`, PT_LOAD 0 and `.text`, exactly as reported. Restored the source afterward. |
| R4.1 diagnostic target | **CLOSED for the prior finding.** `reloc-compare.py:211` starts at S+A, `:214` walks coverage through S+A+8, retaining each symbol/offset; missing coverage falls back to the whole-section representation at `:164`. The trailing-immediate instruction reaches S+A+5, so the former guessed +4 resolution is gone. `reloc-compare-tests.sh:133` reproduces my pair and exits 1; its equal control at `:134` exits 0. |
| R4.2 diagnostic error | **CLOSED.** `reloc-compare.py:92` bounds the section table against the input length before unpacking; `:250` catches ordinary read/parse exceptions, with explicit error exits preserved. The `e_shoff = 0xffffffffffffffff` fixture at `reloc-compare-tests.sh:139` exits 2. Both image-comparator oversized-offset fixtures also exit 2. |
| CP-127 durability | **CLOSED.** `docs/concurrency-pitfalls.md:5087` explicitly says stage-or-counted-drop, with later flush and busy/full drop cases. This matches `kernel/src/log/block_sink.rs:677` and the retained Round 4 contract. |
| Kernel-GS precondition | **CLOSED.** `kernel/src/log/block_sink.rs:685` requires this CPU's valid kernel GS and explains why remote readiness degradation does not invalidate local identity. The implementation at `:703` still reads that local identity. |
| Complete caller inventory | **OPEN, R5.2 below.** The report's `:29` lists all production categories, but omits the test-only fault-exit entry. |
| Round 5 table / tool claims | **PARTLY CLOSED.** `Plans/REPORT-2026-12-13-irq-window-primitive.md:25` and `:26` accurately close the prior regressions; `:27` diagnostic noise was reproduced: 5 direct changes and 971 through `.text`. `:240` correctly limits the symbol tool to a diagnostic. `:17`, `:24`, `:229`, `:232` still need the R5.1 scope correction, and `:29` needs R5.2. |
| Prior-art / pitfall requirement | **CLOSED for this narrow round.** The existing pitfall table remains at `Plans/REPORT-2026-12-13-irq-window-primitive.md:296`; CP-127's shape, rule, guard, discriminator and source are present at `docs/concurrency-pitfalls.md:5075`. This range changes no concurrency implementation; earlier review qualifications remain in force. |

## R5.1 — PT_DYNAMIC is a loader input that IDENTICAL ignores

The product kernel is ET_DYN. `kernel/linker.ld:21` emits PT_DYNAMIC, and `kernel/linker.ld:92` assigns `.dynamic` to it as well as the data load segment. `boot/limine.conf:20` enables KASLR. Comparing the allocated `.dynamic` and `.rela.dyn` bytes is necessary, but does not compare the program header that tells the loader where to find its dynamic records.

**Concrete comparison input:** use the independently built product/off ELF as A. Make B a copy with only the fourth program header's `p_filesz` changed to zero: the header starts at file offset `0xe8`, and this eight-byte field starts at `0x108`. All PT_LOAD headers, all PT_LOAD bytes, all allocated sections, and the entry point remain unchanged. Running the tip's image comparator on A/B returned:

```text
image: 3 PT_LOAD segment(s), 1413840 loaded file bytes, 15 allocated section(s)
RESULT: IDENTICAL
```

Exit status was **0**. This comparison control was not booted. The pinned loader's source establishes the missing distinction: `Dockerfile:77` pins Limine v8.6.0; its `common/lib/elf.c:243` locates PT_DYNAMIC and `:251` rejects a zero file size for ET_DYN. Its relocation pass at `:282` also uses the dynamic header's file offset and size to locate dynamic entries. Thus one accepted-equal input is rejected before execution. See [Limine v8.6.0 ELF loader](https://github.com/limine-bootloader/limine/blob/v8.6.0/common/lib/elf.c#L243).

The comparison should cover the loader-relevant program headers (and validate supported load semantics), or explicitly restrict IDENTICAL to the unrelocated PT_LOAD/allocated-section projection and separately check the missing loader inputs before claiming loaded-image equality. No relocation interpretation is needed merely to compare the dynamic header and its referenced raw bytes.

**What the current actual pair does establish:** I additionally compared its ELF header and all four program headers byte-for-byte; they are equal. The program-header table ends at byte 288, before the first PT_LOAD at file offset `0x1000`. This extra check closes the specific dynamic-header omission for these two builds. Their raw load bytes, zero-fill extents and entry agree, so under the same loader, relocation slide and boot inputs they supply the same kernel image. Their entire ELF files differ. This evidence supports the actual feature-off/on result; it does not make the tool's unconditional claim true.

**Other boundaries:** `image-compare.py:57` discards `p_paddr`; `:58` skips all other program-header types. The test does not compare the bootloader, firmware, boot responses, independently loaded/executed userland modules (`boot/limine.conf:25`), or the selected KASLR slide. Those must be fixed assumptions, not consequences of IDENTICAL. The report's blanket statement that symbol/string/relocation tables are not loaded (`:229`) is also too broad: this product ELF has allocated `.dynsym`, `.dynstr` and `.rela.dyn`, and the tool correctly compares their raw bytes. Distinguish those from the nonallocated `.symtab`, `.strtab` and `--emit-relocs` diagnostic sections.

## R5.2 — one test caller is absent from the list

The complete direct call-site inventory, excluding the forwarding wrapper `kernel/src/log/mod.rs:36`, is:

| Caller | Source |
|---|---|
| Ring-3 fault kill | `kernel/src/sched/process.rs:5742` |
| Test-only `fault_exit_current_for_test` | `kernel/src/sched/process.rs:5762` |
| Exit-group | `kernel/src/sched/process.rs:5855` |
| Admission trace wrapper | `kernel/src/ai/admission.rs:410` |
| HID keyboard diagnostics, two sites | `kernel/src/drivers/usb/hid_keyboard.rs:450`, `:467` |
| i8042 pump | `kernel/src/drivers/ps2/i8042.rs:918` |

**Concrete sequence for the omission:** enable `neo-test-kill-at-exit`; the kernel-thread producer `kernel/src/test_harness.rs:24321` calls `fault_exit_current_for_test` at `:24323`, which disables interrupts and enters stage-only at `process.rs:5762`. It is a stand-in for the fault-retirement tail, not an actual ring-3 exception. Its kernel GS is valid; this is an inventory correction, not a new invalid-GS runtime finding. Add this test caller, or explicitly label the current list as production callers only.

## Runs and limits

- Ran all **23** shipped fixtures successfully (13 diagnostic, 10 image). R4.1 and R4.2 results above are my runs, not copied seat results.
- Built pinned tip release `product` off, `product,syscall-irq-windows` on, and the isolated UNKNOWN_GS control, from `kernel/`, with `cargo rustc -Zjson-target-spec --release --features <features> --target-dir ../.review-target -- -C link-arg=--emit-relocs`.
- Ran both comparators on off/on and off/control. Off/on diagnostic: 1,208 functions, 468 objects, 5,388,151 bytes, 31,026 relocations; IDENTICAL. Control diagnostic: the reported five handlers plus 971 section-reference differences.
- Inspected ELF program/section tables independently with `readelf`, compared the actual pair's complete ELF/program headers, and ran the PT_DYNAMIC metadata comparison control described above.
- Did not run QEMU, the broad kernel regression sweep, host logic tests, or historical-round rebuilds. Those retained runtime results remain prior-review/seat evidence. Did not rerun old scripts against fixtures; the current fixture results suffice to verify the two narrow fixes.

Cleanup: restored the temporary constant edit, ran `cargo clean` for the relay target directory, and removed the relay-created `.relay-1037` worktree with its fixture/ELF/log outputs; no pre-existing checkout or build output was removed.
