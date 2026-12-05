<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: #171 second re-check (Atlas)

Reviewed `b99b0336` (`9a6e0ee5..b99b0336`). **PASS** on all three checks.

- The no-IOMMU notice uses `progress::write_fmt_drawn`; `draw_cell` reports success only when the framebuffer lock was acquired and the console remained active for drawing. `NOTICE_ON_CONSOLE` records that complete write result.
- The console lock wait is bounded at 1,000,000 `try_lock` attempts (`dma_isolation.rs`, `CONSOLE_ATTEMPTS`). A held lock, including one left held by a faulting or panicking CPU, cannot make this caller wait indefinitely: it gives up, records false, and emits the “notice was not drawn” diagnostic. Framebuffer contention also makes a glyph undrawn and causes false. The init call is on the BSP after `progress::start()` and before `smp::bring_up_aps()`, so other CPUs have not started yet; the bound also prevents waiting forever if the lock is stuck.
- On the normal path, `print_except_progress` sends the formatted notice once to serial and the log sink without mirroring it, then `write_fmt_drawn` draws it on the console. If panic ownership is already active, the direct print uses the panic path once and the drawn-write refuses to draw, so it is not mirrored a second time.
