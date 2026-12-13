# RETURN — relay 873

Reviewed `claude/lenovo-run-image-rebased` at `4e364f63329f45895e446cd15439a39b897be937`,
for the requested range `02664b69b..4e364f633`, restricted to
`kernel/src/drivers/pci.rs`.

1. **CLOSED** — `kernel/src/drivers/pci.rs:388`, `kernel/src/drivers/pci.rs:1314-1327`.
   The new access calls `config_read_u32(..., 0x2c)`. That helper writes only the
   CF8 address port and reads CFC; it does not write PCI configuration data. The
   new code does not call either configuration-write helper, so it has no device
   configuration write or driver side effect.

2. **OPEN** — `kernel/src/drivers/pci.rs:381-410`.
   The match is reached once for each enumerated function and is guarded by
   `NetworkKind::Other` plus `dev.class_code == CLASS_NETWORK`, so supported
   network kinds and non-network classes do not get this line. However, there is
   no cap, rate limit, or aggregate fallback: a bus with many unsupported
   network functions can emit one line per function and flood the screen/log.

3. **CLOSED** — `kernel/src/drivers/pci.rs:388-398`.
   The low 16-bit word is formatted first as the subsystem vendor, and the high
   16-bit word second as the subsystem device. This matches PCI configuration
   register 0x2c ordering.

4. **CLOSED** — `kernel/src/main.rs:746-747`, `kernel/src/main.rs:828`,
   `kernel/src/drivers/console/serial.rs:203-205`.
   The framebuffer progress console starts before `drivers::net::init`, which
   invokes the PCI scan; `serial_println!` mirrors the line to that console.

5. **CLOSED** — `kernel/src/drivers/pci.rs:389-398`.
   The fields are PCI BDF, vendor/device IDs, subsystem IDs, class triplet, and
   revision. No serial number, MAC, firmware identifier, or memory/network
   address is printed.

6. **OPEN** — `kernel/src/drivers/pci.rs:389-398`.
   Any boot containing an unsupported network-class function gains this line,
   so a scenario that compares the serial transcript byte-for-byte with the
   prior image will no longer match. No exact-output test was run here.

7. **CLOSED** — `kernel/src/drivers/pci.rs:384-402`.
   The requested range has exactly one commit and `git diff --name-status`
   reports only this file.

Prior-art check: the required licensed/date-stamped prior-art survey is present
in `docs/THINK-2026-12-04-lenovo-80e3-bringup.md:333-335`.

Checks run: `git diff --check 02664b69b 4e364f633`; commit/range/file-scope
inspection. QEMU, hardware boot, and a full build were not run.

No throwaway checkout or worktree was created; nothing was removed.
