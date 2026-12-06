<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 583: R14, PCI COMMAND and Link Control writes that never clear status bits (Janus, GPT-6-Luna, high)

MODEL: GPT-6-Luna, EFFORT: high. Contained code: PCI config writes in several drivers, no SMP core, no new syscall.

BRANCH: `codex/r14-pci-cmd-janus` (`git fetch origin && git checkout -B codex/r14-pci-cmd-janus origin/main`).
RETURN: `Plans/RETURN-2026-12-06-r14-pci-cmd-janus.md`.

Read with `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relay-583-r14-pci-cmd.md`, then
`git fetch origin claude/ot131-r14-pci-cmd-helpers && git diff e816fb057 cd3df22fa`. Seat R's branch, head
`cd3df22fa0e6b5260eae9bc77524844b2cb20b95`, 2 commits. Trap R14 (`docs/NOTE-2026-12-05-be211-groundwork.md` §7): a
read-modify-write of COMMAND as a dword at 0x04 writes back STATUS's write-one-to-clear error bits and clears them;
the same applies to Link Control and Link Status at cap+0x10. RAG: `http://127.0.0.1:8404/health`; if it's down, note it.

Answer pass/fail with `file:line`; a concrete input for any fail.

1. `pci::write_command` writes the dword at 0x04 with the STATUS half zero, and `pci::write_link_control` writes the
   dword at cap+0x10 with the Link Status half zero after checking the capability pointer. Both match the PCI spec's
   layout and the byte oracles in `tools/pci-write-logic-tests`.
2. Every COMMAND and Link Control write in `kernel/src` goes through one of the two helpers (Seat R's list: `bar_size`
   twice, the enable and clear bus-master helpers, the stop path's INTx write, rtl8125's `bind_containment` and
   `pci_prepare`, the touchpad's BAR restore and `assign_bar0`). Name any you find outside them.
3. The source-scan test catches each old write pattern (its control proves it), and wouldn't miss a write spelled
   another way (a different width, a helper wrapping `config_write32`, an offset computed at run time); say what it
   can't see.
4. Behaviour otherwise unchanged: the touchpad and RTL8125 differ only in no longer clearing STATUS or Link Status
   bits; every bit the old code meant to set or clear is still set or cleared.
5. `config_write16` now serves only rtl8125's PMCSR write, and that write can't touch a write-one-to-clear field.
6. Note: when #172 lands, its BE211 probe's own COMMAND write (`pci::config_write32` at 0x04) will trip the scan;
   whichever lands second switches it to `pci::write_command`. Confirm that's the only collision.

RETURN is docs-only: no close-gate run and no disk reclaim.
