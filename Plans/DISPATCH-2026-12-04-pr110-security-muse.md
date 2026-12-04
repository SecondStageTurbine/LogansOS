<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Muse security read: #110, OT-100 R3 (the persistence area on the boot stick)

Reviewer: Muse (Gwen), a different model family from the author (Claude). Read the files at the head SHA from the repo,
not from a summary. Answer each item pass or fail with the enforcing `file:line`, and give a concrete input for any
fail. Muse can't push, so J.c. pastes the RETURN to the PM, who files it as
`Plans/RETURN-2026-12-04-pr110-security-muse.md`.

- **Repo:** `SecondStageTurbine/LogansOS`. **Branch:** `claude/ot100-r3-area-mount`. **Head:** `c51306b1`.
- **Design:** `docs/THINK-2026-11-10-ot100-usb-persistence.md` (§2.2, §2.3, §4, §5, §5.1, §9).
- **What it does:** LogansOS saves work to a NeoFS partition on its own USB boot stick. It must never write the
  laptop's internal drive.

## Checklist
1. **Writes reach only the boot stick's persistence partition.** Read `kernel/src/boot_medium.rs`,
   `kernel/src/drivers/block/partition.rs`, `kernel/src/drivers/block/mod.rs` and
   `kernel/src/drivers/block/write_guard_logic.rs`. Check:
   - the boot stick is identified from what the firmware booted, not from a guess;
   - read-write is granted only to the LogansOS-typed partition on that device;
   - every other disk, including an internal NVMe or SATA disk carrying another OS, stays read-only.
2. **The write guard covers every write-like request.** Check that flush, write-protect and Flush requests are gated
   the same way as writes (commit `fd16c53c`), and that `tools/block-guard-logic-tests/src/gate_tests.rs` tests each
   one.
3. **The command line can't widen write access.** Check `persist=` parsing (`kernel/src/limine_file_logic.rs`,
   `kernel/src/persist_logic.rs`): no value of it makes a non-boot device writable, and a malformed value falls back
   to read-only.
4. **No network secret reaches the volume.** Check the THINK §6 rule (commit `d4e6fd5c`): no setting can write a Wi-Fi
   key or other network secret to the persistence area. Name the enforcing check and its test.
5. **A lost volume stays read-only.** After the loss flip (`kernel/src/fs/neofs/cache.rs`), check:
   - no path writes to the device again: fsync, drains, the writeback worker, and the directory operations;
   - the flip can't be undone without a reboot.
6. **The image tooling is honest.** `tools/xtask/src/persist_image.rs` builds the stick image. Check that it writes
   only to its output file, and that the partition type GUID and layout match what the kernel's census accepts.
