<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 841 — MSI clears MSI-X re-check

Reviewed `claude/pci-msi-clears-msix-stacked` at the requested pinned range `dd245f058..be18a80bc` (one commit), not beyond it. The range is exactly one commit and changes only `kernel/src/drivers/pci_cap_logic.rs` and `tools/pci-logic-tests/src/lib.rs`.

## Item 4 — CLOSED

The three formerly partial host tests now assert their complete write traces:

- The refused-MSI-X fallback asserts the mask write, MSI-X disable write, and all four MSI writes in order: `tools/pci-logic-tests/src/lib.rs:1092-1102`.
- The refused-MSI/no-address case asserts the sole MSI-X disable write: `tools/pci-logic-tests/src/lib.rs:1106-1116`.
- The already-off case asserts the four MSI writes and no MSI-X write: `tools/pci-logic-tests/src/lib.rs:1120-1136`.

The commit message states the evidence boundary honestly: no QEMU device leaves MSI-X enabled, so no QEMU scenario reaches the turn-off path; the turn-off path is proven by host KATs. I did not run QEMU. I ran the pinned host suite with `cargo test --manifest-path tools/pci-logic-tests/Cargo.toml`: 39 passed, 0 failed.

## Item 5 — CLOSED

Both kernel comments now cite PCI 3.0 §6.8.3.3 for the never-both-enabled rule: `kernel/src/drivers/pci_cap_logic.rs:304-306` and `kernel/src/drivers/pci_cap_logic.rs:373-381`. The test comment retaining §6.8.2.3 for MSI-X Message Control bits is correctly scoped: `tools/pci-logic-tests/src/lib.rs:1153-1165`.

The commit message carries the requested trap table, including each trap, source/licence/date, and discriminating test. It identifies PCI 3.0 §6.8.3.3 (PCI-SIG, rev. 3.0, 2004-02-03; not open, register semantics only), and states that no BSD-licensed source was read.

## Item 3 — CLOSED

Nothing else changed in the requested range: `git diff --name-only dd245f058 be18a80bc` lists only the two files named above; `git rev-list --count dd245f058..be18a80bc` is `1`.

The local semantic-search endpoint was unavailable; I used the pinned Git blobs and direct source reads. No QEMU run was performed.

Cleanup: removed the temporary `.relay841-check` worktree and pruned worktree metadata; its temporary build output was removed with it.
