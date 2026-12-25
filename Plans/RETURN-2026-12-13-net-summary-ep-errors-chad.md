# Relay 993 — `ep_errors` network summary review

Reviewed `f56a8fe7b` (`claude/net-summary-ep-errors`), the single commit in `b1bd10bad..f56a8fe7b`, stacked on PR #234's head. The change is not on `origin/main`.

## Checklist

1. **FAIL — the evidence and source counter are wired, but the read can spin.** `Evidence` adds `ep_errors` (`kernel/src/drivers/usb/boot_eth0_logic.rs:100-104`); `record` reads it from `debug_primary_io()` each time it records (`kernel/src/drivers/usb/boot_eth0.rs:231-245`), and that snapshot reads the class driver's `DeviceStats.ep_errors` atomic (`kernel/src/drivers/usb/cdc_ecm.rs:333-350, 875-888`). The counter load itself is a nonblocking `AtomicU64::load(Relaxed)`, updated on bulk completion errors (`cdc_ecm.rs:643-645, 676-678`). However, the snapshot first acquires `PRIMARY.lock()` (`cdc_ecm.rs:876`), whose `SwitchMutex::lock` spins until acquired (`kernel/src/sync/switch_mutex.rs:180-188`). If another CPU holds `PRIMARY` while `record` runs, this read spins; therefore the accessor does not guarantee the requested cannot-block property. The counter itself takes no lock in interrupt context.

2. **FAIL — formatting and cap pass; worst-case line width does not.** The field is appended after `fence_refusals` and formatted through `Count` (`kernel/src/drivers/usb/boot_eth0_logic.rs:213-250`); `Count` caps at ten digits plus `+` (`boot_eth0_logic.rs:213-228`). At the runbook's 1366-pixel display width (`docs/runbook-baremetal-lenovo-80e3.md:175`) and the 8-pixel glyph width (`kernel/src/drivers/fb/font.rs:11`), the row has 170 columns. A concrete maximum input—`status=NoDevice`, `attempts=attempts_max=u32::MAX`, and all six `u64` counters at `u64::MAX`—formats to 201 characters, so it wraps. Ordinary small counts fit.

3. **PASS — the whitelist only admits the new decimal count shape, and the relay-899 case is still rejected.** The only whitelist change is the exact key `ep_errors`, routed to `is_dec` (`tools/boot-eth0-logic-tests/src/lib.rs:241-247`); `is_dec` accepts ASCII digits up to ten characters or the exact saturated form `9999999999+` (`:221-228`). Production output uses `Count`, so `ep_errors` can only contain digits, optionally followed by the saturation `+` (`kernel/src/drivers/usb/boot_eth0_logic.rs:221-249`). A concrete twelve-digit value such as `ep_errors=020000001234` fails `is_dec`; the MAC scan also rejects any 12-character hexadecimal run (`tools/boot-eth0-logic-tests/src/lib.rs:291-308`). The existing relay-899 input `rx_frames=020000001234` remains in the negative test cases (`:355-362`). The added key does not widen the accepted shapes.

4. **PASS — nonzero output is tested.** `endpoint_errors_are_printed` sets the count to 2, checks the status-line suffix, and passes the line through the privacy validator (`tools/boot-eth0-logic-tests/src/lib.rs:366-374`). The same file's cap test exercises `Count`, and the extreme evidence case includes `ep_errors=u64::MAX` (`:377-390, 396-406`).

5. **FAIL — the runbook overstates which pipes are counted.** The counter increments for non-success, non-short bulk OUT and bulk IN completions (`kernel/src/drivers/usb/cdc_ecm.rs:634-645, 654-681`). Notification/interrupt completions are handled separately and do not increment it (`cdc_ecm.rs:685-705`). The runbook currently calls these errors on the adapter's “USB pipes” (`docs/runbook-baremetal-lenovo-80e3.md:227`); describe it as the bulk data-pipe completion error count so a zero does not imply the notification endpoint was counted.

## Runs

- `cargo test --manifest-path tools/boot-eth0-logic-tests/Cargo.toml` at the reviewed commit: **17 passed, 0 failed**.
- No kernel build or QEMU run. The semantic search endpoint was unavailable; I read the relevant files directly.
- Cleanup: removed `.worktrees/relay993-review`, pruned worktree metadata, and ran `cargo clean` in this worker folder.
