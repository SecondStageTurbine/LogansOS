<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 592 — R14 item 3 narrow re-check (Janus)

**OPEN / FAIL.** Reviewed `claude/ot131-r14-pci-cmd-helpers` at
`04e1d9072b686c72dea6c74d14b59f710c45a94d`, delta
`cd3df22fa..04e1d9072`. The delta changes only
`tools/pci-write-logic-tests/src/lib.rs`. Scope is relay 583 item 3 only;
items 1, 2, 4, 5 and 6 are not re-adjudicated here. All scan references below
are to that file at the reviewed head.

The original controls are now covered, but the stronger scan contract and
unused-entry requirement are not fully met:

1. **PASS for ordinary direct calls of every width.** `:379-410` scans the
   `config_write` prefix rather than four fixed names, accepts the three- and
   five-argument shapes, and rejects other shapes. `:411-430` rejects recognized
   literal offsets 0x04 through 0x07 before consulting the allowlist; non-literals
   require the file/function/exact-offset tuple in `ALLOWED_WRITES` (`:177-274`).
   Independent controls exercised all four offsets across u8/u16/u32/future
   writer names, including decimal and suffixed literal forms, in an allowlisted
   function; all were rejected. An unknown two-argument writer was rejected too.

2. **PASS for the requested regression controls.** `:555-626` includes the old
   patterns, my `write_config` wrapper example (`:579-584`), u8 COMMAND and STATUS
   writes (`:585-590`), a computed offset (`:591-594`), and a raw CF8 write
   (`:595-597`). Its exact expected hits pass: the wrapper body fails with
   `UnlistedOffset`, both byte writes with `CommandLiteral`, the computed offset
   with `UnlistedOffset`, and raw CF8 with `RawPort`.

3. **FAIL: a direct writer can still disappear from the scan.** `:387-391`
   requires `(` immediately after whitespace following the name. This concrete
   input in `drivers/sample.rs` produces zero hits:

   ```rust
   fn bad(dev: Device) {
       pci::config_write32 /* note */ (dev, 0x04, 7);
   }
   ```

   This is a direct call to the existing writer with a literal COMMAND offset;
   it needs no function pointer, runtime analysis, new writer or macro. Thus
   “every config writer” and literal 0x04–0x07 failing anywhere remain open.

4. **PASS for the current port-user inventory; FAIL for general coverage.**
   `PORT_USERS` at `:278-286` lists `drivers/pci.rs::{config_read_u32,
   config_write_u32}` and `acpi/power.rs::gas_write8`. Their current port sites
   are respectively `kernel/src/drivers/pci.rs:1285-1286,1309-1310` and
   `kernel/src/acpi/power.rs:531-532`. However, `:436-450` recognizes only exact
   token spellings and requires the port literal's physical line to contain
   `port`. Each of these inputs in an unlisted `drivers/sample.rs` function
   produces zero hits:

   ```rust
   fn multiline() {
       unsafe { Port::<u32>::new(
           0xCF8
       ).write(0x8000_0004); }
   }
   fn padded() {
       unsafe { Port::<u32>::new(0x0CF8).write(0x8000_0004); }
   }
   ```

   These use the same raw CF8 port as the supplied control, without an alias,
   inline assembly or ECAM. CFC has the same matcher limitation.

5. **FAIL: unused allowlist entries do not reliably fail.** `:523-535` searches
   source text without distinguishing comments from calls. In the archived
   `kernel/src/drivers/pci.rs:908`, deleting the sole forwarding call from
   `config_write16` makes `every_allowlist_entry_is_still_used` fail as intended.
   Replacing it with the following leaves the same entry unused but makes the
   test pass:

   ```rust
   // config_write_u16(dev.bus, dev.device, dev.function, offset, value)
   ()
   ```

   Independently, `:541-550` only checks that each `PORT_USERS` function's
   declaration exists. Replacing `config_read_u32`'s entire body with `{ 0 }`
   leaves its port allowlist entry unused, yet the unused-entry test still
   passes. It must check actual recognized port uses to enforce that requirement.

**Stated limits: accurate but incomplete, so not honest as the full coverage
claim.** `:160-173` correctly disclaims indirect calls/name-building macros,
runtime values at allowed sites, alternate port names/assembly/ECAM, and code
outside `kernel/src`. Those limits do not explain the direct-call comment,
ordinary multiline port construction, equivalent numeric spelling, or stale
entries above. The broad promises at `:9-12,142-158` overstate the implemented
guard. This remains a useful source-pattern regression test, not exhaustive
enforcement of item 3.

Validation: extracted the exact reviewed head's `kernel/src` and test crate into
a temporary directory. Built its dependency-free host suite with
`CARGO_MANIFEST_DIR=<snapshot>/tools/pci-write-logic-tests rustc --edition=2024
--test <snapshot>/tools/pci-write-logic-tests/src/lib.rs`; **8/8 tests passed**.
Additional temporary scan controls reproduced all three zero-hit evasions and
verified the width/literal/unknown-shape controls above. Source mutations in
that temporary snapshot reproduced the unused-entry results. No reviewed code
was changed. RAG health at `http://127.0.0.1:8404/health` was unavailable
(connection refused). Docs-only RETURN; no close-gate run and no disk reclaim.
