<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: HID keyboard report table on heap

**Relay:** 1042 (atlas)

**Reviewed:** `527f3b732bee3dab8c727582c52960f8d2af4dc8` against `origin/main` `76160bbfb8a381ba7e9ab7b8eea5a6cff47baadb`

**Range read:** `a754cab03` (keyboard allocation change) plus `527f3b732` (B-30 row). The named commit itself contains only `docs/BACKLOG.md`; its parent contains the `hid_keyboard.rs` change. Together, the range changes exactly those two files.

## Review

1. **PASS — report-table behavior and lifetime.** In `kernel/src/drivers/usb/hid_keyboard.rs`, `Inner::post_report` still stores `Some(slot)` at the endpoint submission index (`:284`), and `drain` still takes from that same completion index (`:298`). The table length and index expression are unchanged, so bounds and slot mapping are unchanged. `Box::new([const { None }; SLOT_TABLE])` constructs one zeroed table while binding (`:139`); it is owned by `Inner` (`:264`) and is dropped with `Inner`. On hot-plug replacement, the existing `mem::forget(replaced)` deliberately leaks the entire replaced `Keyboard` to protect controller-referenced rings (`:171-174`), so that replaced table is likewise retained under the existing policy. Box allocation has the same infallible allocation behavior as the neighboring `Arc::new` (`:159`): allocation failure does not return a partially bound `Keyboard` or install it in `PRIMARY`.

2. **PASS — receive path.** `drain` only dereferences the boxed table for lookup and `take` (`:288-299`). No allocation or new lock was added there. The enclosing `try_read_byte` continues to run it under `without_interrupts` and the existing device lock (`:403-410`).

3. **PASS — DMA separation.** The table stores CPU-side endpoint-index-to-report-slot bookkeeping (`:281-285`, `:293-299`). The device-facing report buffer remains `DmaBuffer` allocated in the arena (`:114`) and submitted only after `fence_report_slot` returns its `FencedDmaAddr` (`:282-283`). No device is given the boxed table.

4. **PASS for the keyboard change; residual noted.** The seat-reported measurements are 27,768 / 29,768 bytes on main and 19,656 / 21,656 bytes on this branch at the deepest hot-plug points. I did not independently measure these frame depths. At the reported ~6.2 KB, `bind_inner` still moves `Inner` into the mutex and then the `Arc`, but after boxing the table the seat reports `Inner` is 256 bytes; the fields visible in the initializer are handles, bounded vectors, and decoder state, with no other large inline table apparent (`:135-160`, `:257-278`). The remaining frame names and estimates are seat-reported: `address_and_describe` ~3.8 KB, `offer_device` ~2.7 KB, and `configure_endpoints` ~2.2 KB.

   The HID mouse does have the same inline report-table pattern: `kernel/src/drivers/usb/hid_mouse.rs:141-153,241-252,255-269`. `usb_hotplug` scripts a keyboard add, remove, and re-add, not a mouse (`tools/xtask/src/main.rs:20418-20441`); I found no evidence that the mouse's same-shaped table was measured on that exact scenario. The USB Ethernet/CDC class driver does not use this report-table pattern. The mouse is a separate residual stack-risk follow-up; it does not change the review result for this keyboard-only patch.

5. **PASS — scenario coverage, with scope stated.** `input_path_console` covers the keyboard input path (`tools/xtask/src/main.rs:6263`); `usb_hotplug` explicitly covers keyboard bind, unbind, and re-bind (registration at `:6954-6958`; HMP sequence at `:20418-20439`). The `usb_hid_mouse` scenario covers mouse enumerate/claim/bind and report delivery (`:6932-6936`), and the USB Ethernet scenarios cover their class-driver paths (`:7768-7779`). `setup_menu_net` exercises the setup network page over the USB Ethernet product path (`:5981-5988,2739-2748`). These sources establish scenario intent; I did not run them. Only `usb_hotplug` explicitly exercises unbind/re-bind.

6. **PASS — B-30 guard-page statement.** `docs/BACKLOG.md:35` says kernel thread stacks are 32 KiB heap allocations with no guard page and can silently overwrite neighboring heap objects. That accurately states the missing guard-page condition: the default stack size is 32 KiB (`kernel/src/sched/thread.rs:58`) and the stack is allocated as a boxed slice (`:350`), with no adjacent guard mapping in this allocation path. The report-table change does not alter stack size or guard-page behavior.

7. **PASS — prior art / containment.** This is an internal storage-layout change to the existing HID keyboard driver; it adds no protocol behavior, dependency, or third-party implementation. The module header already states the I-14 DMA boundary and arena-fenced report path (`kernel/src/drivers/usb/hid_keyboard.rs:1-7`), which remains true after the change. No new external source or licensing claim was introduced, so no new source/license/date survey is applicable to this diff.

## Execution and result

I read the exact reviewed range and the relevant driver, scheduler, backlog, and scenario sources. The local semantic-search service was unavailable, so I used direct file reads. I did not run a build, QEMU, or the named scenarios; the stack-depth numbers above are the seat's report, not measurements from this review.

**Clear to land.**

Cleanup: no throwaway worktrees or build output were created, and nothing was removed.
