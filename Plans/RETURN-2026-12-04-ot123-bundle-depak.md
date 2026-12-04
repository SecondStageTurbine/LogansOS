<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 451: OT-123 Lenovo bundle review (Depak)

**Dispatch:** `Plans/DISPATCH-2026-12-04-relays-451-453-ot123-lenovo-fixes.md`, read from `origin/main` at `31754731`.
**Branch:** `codex/ot123-bundle-depak`.
**Reviewed heads:** PR bodies were read through the GitHub API; each head matched the dispatch.

| PR | Reviewed head | Branch |
|---|---|---|
| #140 | `25346507f879fd5bb5daf013e999dd998b55f38b` | `claude/ot123-fb-masks` |
| #141 | `c11007373be420397d8ea574b14935a39323d743` | `claude/ot123-storage-line` |
| #144 | `9a1b78eacafcd57f92957a9c532a4ed898736ab7` | `claude/ot123-cpuid-guards` |
| #145 | `3af267046b764cca68e1199511eb8d0561c22941` | `claude/ot123-usb-summary-ehci` |

**Verdict:** **#140 FAIL** (item 2; and the prior-art section's scope/gate claim).
**#141 PASS.** **#144 FAIL** (prior-art section absent; both code items pass).
**#145 FAIL** (prior-art section absent; both code items pass).

## #140 — `25346507`: `cpu:` and `fb:` identity lines

1. **PASS — CPUID signature decode.** `signature()` at
   `kernel/src/drivers/fb/identity_logic.rs:36-52` applies the SDM/APM rules
   correctly: the extended family is added only when the base family is `0xF`,
   and the extended model only when the base family is `0x6` or `0xF`. On the
   A8-6410's `CPUID.1:EAX = 0x0073_0F01` it yields `(0x16, 0x30, 1)`: base
   family `F` + extended `7`, base model `0` + extended `3`, stepping `1`.
   Vendor decoding at `:55-61` reads EBX/EDX/ECX in the correct order and
   decodes the raw `68747541-69746E65-444D4163` as `AuthenticAMD`.

2. **FAIL — the `fb:` line is still behind the bpp assertion, so a mode we
   do not handle is not named on screen.** `fb::init` stores the mode in
   `MODE` at `kernel/src/drivers/fb/mod.rs:130`, then asserts `bpp == 32` at
   `:141-145`. The line is only formatted and printed by `log_identity`
   (`mod.rs:116`), and `log_identity` is only called from
   `progress::start` at `kernel/src/drivers/fb/progress.rs:60`.
   `kernel/src/main.rs:731-732` calls `initialize_framebuffer` (which calls
   `fb::init` at `main.rs:568`) and only then calls `progress::start`.
   **Concrete input:** a Limine framebuffer of `1024x768`, `bpp=24` (or `16`).
   `fb::init` panics at `mod.rs:141` before `progress::start`; the `fb:` line
   never reaches the screen. The existing `framebuffer:` line at
   `main.rs:556-563` is serial-only and does not carry the colour masks. The
   KAT `a_24_bpp_mode_is_not_ours` (`tools/boot-identity-logic-tests/src/lib.rs:105-118`)
   only formats an `FbMode`; it does not exercise this boot ordering. The mode
   has to be emitted before the assert (a pre-console draw, or the console
   brought up before the bpp gate), not after it.

3. **PASS — host KATs pin Intel and AMD decodes by hand.** `signatures()` at
   `tools/boot-identity-logic-tests/src/lib.rs:35-43` uses literal,
   hand-computed tuples: the A8-6410 `(0x16, 0x30, 1)`, an Intel family-6
   part `(6, 0x9E, 0xA)`, and family 5 `(5, 4, 3)`.
   `the_a8_6410_line` at `:45-52` pins the full A8 line from the raw dump.
   Ran the crate at the reviewed head: **6 passed, 0 failed**. The oracles are
   literal values, not values computed by the code under test.

4. **PASS — it only prints on a machine that already boots.** The net diff
   adds the formatting module, the workspace test crate, and the
   `log_identity` call; it does not change an existing branch, policy, or
   driver path. The only new CPUID reads are guarded at `mod.rs:112-113`
   (`l0.eax >= 7`, `ext_max >= 0x8000_0007`).

5. **FAIL — common prior-art item: the section is present, but one of its
   claims does not hold.** The `## Prior art` section says “Everything is
   under `kernel/src/drivers/fb/` … the PR takes the quick tier.” The net diff
   (`git diff --name-only origin/main...25346507`) also adds `Cargo.toml`,
   `Cargo.lock`, and `tools/boot-identity-logic-tests/**`.
   `cargo xtask gate-plan --base origin/main --head 25346507` prints
   `tier=full-alone` / `reasons=core path Cargo.lock; core path Cargo.toml`
   (`CORE_PATHS` at `tools/xtask/src/main.rs:13427-13461`, with `Cargo.toml`
   and `Cargo.lock` at `:13444-13445`). The actual PR run
   [47285205172](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47285205172)
   is full-tier (four QEMU shards plus the product boot) and green, so the
   evidence is stronger than the body says; correct the body to
   full-alone/full-tier. The prior-art facts themselves hold: the CPUID bit
   positions are the SDM/APM ones, cross-checked against the raw dump, and no
   code is borrowed.

## #141 — `c1100737`: name every storage controller we do not drive

1. **PASS — every unhandled mass-storage class function is named, including
   IDE mode.** `scan_storage_devices` walks every bus/device/function
   (`kernel/src/drivers/pci.rs:186-207`); the new arm at `:281-301` catches
   every `StorageKind::Other` whose class is mass-storage (`0x01`). It prints
   the BDF, vendor, device, `class_triplet()` (class/subclass/programming
   interface, `:69-71`) and a hint by subclass: `0x01` gets the IDE/AHCI
   hint, `0x04` RAID, `0x06` SATA-without-AHCI. The FCH IDE case
   `1022:7800` / `01:01:8f` therefore prints `class=0x01018f` and the “set
   SATA mode to AHCI” hint. The scan runs from `drivers::block::init`
   (`kernel/src/drivers/block/mod.rs:740-742`) at `kernel/src/main.rs:789`,
   after `progress::start` at `:732`, so the line is on the fb console. The
   pre-existing Intel VMD/RAID arm at `pci.rs:260-275` still handles that case
   first.

2. **PASS — the new path only reads configuration space.** The arm only
   formats and calls `serial_println!`; it does not call `probe_pci`,
   `config_write*`, enable bus mastering, or claim a device. The scan's
   existing AHCI/NVMe/virtio probes are unchanged.

3. **PASS — a machine with no unhandled controller prints nothing new.** When
   every mass-storage function is AHCI/NVMe/virtio, the new arm is not taken;
   the catch-all `StorageKind::Other => {}` at `pci.rs:303` covers
   non-mass-storage functions and prints nothing.

4. **PASS — common prior-art item.** The `## Prior art` section is present and
   cites the THINK §1.2 IDE-mode fact and Linux's `quirk_amd_ide_mode` as
   principle-only. The 21/204 (about 1 in 10) figure matches THINK §1.2. No
   code is borrowed.

## #144 — `9a1b78ea`: guard the CPUID leaf-7 and 0x8000_0008 reads

1. **PASS — all three call sites are guarded by their maximum leaf.** The safe
   defaults are:
   - `kernel/src/ai/ops/qk_matmul.rs:1174-1176`: max basic leaf below `7` ⇒
     `runtime_available_uncached()` returns `false` (no AVX2; the scalar path
     is used).
   - `kernel/src/acpi/mod.rs:513-517`: max extended leaf below
     `0x8000_0008` ⇒ `phys_bits = 36`.
   - `kernel/src/drivers/i2c_hid/touchpad.rs:845-850`: same ⇒
     `phys_bits = 36`; `clamp(36, 52)` keeps it at `36`.

2. **PASS — behaviour is unchanged where the leaves exist.** The two
   `0x8000_0008` sites read the same leaf and mask as before. The AVX2 site
   still requires OSXSAVE+AVX in leaf 1 (`qk_matmul.rs:1158-1161`), XCR0
   XMM|YMM (`:1166-1169`), a max basic leaf of at least 7 (`:1174-1176`),
   and leaf 7 EBX bit 5 (`:1177-1178`). A CPU with the leaves and OS AVX
   state gets the same decision as before.

3. **FAIL — common prior-art item: the PR body has no prior-art section.**
   The body contains only “What changes”, “Evidence”, “Weakened” and
   “Review” ([PR #144](https://github.com/SecondStageTurbine/LogansOS/pull/144)).
   The one technical claim it does make — that the other leaf-7 read at
   `kernel/src/arch/x86_64/mod.rs:376` was already guarded — holds
   (`:367-377`). The common item requires the section, so this item fails
   even though both code items pass. Add a short prior-art section naming the
   SDM/APM sources for the `36`-bit default and the leaf-7 rule; no code is
   borrowed.

## #145 — `3af26704`: name the USB host controllers we do not drive

1. **PASS — EHCI/OHCI/UHCI controllers are listed by programming interface.**
   `log_usb_summary` at `kernel/src/drivers/usb/xhci_silicon.rs:617` adds the
   loop at `:643-662`: it walks `pci::enumerate_all()`, filters class `0x0C`
   subclass `0x03`, skips xHCI programming interface `0x30`, maps `0x00`
   UHCI, `0x10` OHCI and `0x20` EHCI, and prints the BDF, `vendor:device`,
   `present, NOT driven`, and the xHCI-socket hint. It is called from
   `input_evidence_summary` at `kernel/src/drivers/usb/mod.rs:434-436`, which
   `kernel/src/main.rs:1010` calls on the product image's no-hold path (the
   bring-up path calls `input_evidence_hold_for` at `usb/mod.rs:462`). Both run
   after `progress::start` at `:732`, and the loop is after the xHCI census
   lines at `xhci_silicon.rs:635-638`. The Lenovo's two EHCI functions
   (`1022:7808` at `00:12.0` and `00:13.0`) match.

2. **PASS — read-only, and xHCI is unchanged.** `pci::enumerate_all`
   (`kernel/src/drivers/pci.rs:113-132`) reads configuration space with
   `config_read_u16`/`config_read_u8` and `read_device`; it writes nothing.
   The new loop does not touch the xHCI MMIO, census or choice state: it is
   inserted after the census lines and before the handoff lines. The xHCI
   controllers we drive behave as before.

3. **FAIL — common prior-art item: the PR body has no prior-art section.**
   The body contains only “What changes”, “Evidence”, “Weakened” and
   “Review” ([PR #145](https://github.com/SecondStageTurbine/LogansOS/pull/145)).
   Its “Correction to the THINK's audit” is useful and holds — the product
   image `desktop` (`tools/xtask/src/main.rs:8356`) pulls in `usb-hotplug`
   (`kernel/Cargo.toml:249-252`, `:2209`), which pulls in `xhci-silicon`
   (`:2205`), so the summary is built — but a correction note is not a
   prior-art section. Add a short prior-art section (no borrowed code; this
   is a diagnostic-only loop).

   Minor note: `pci.rs:109-112` still says `enumerate_all`'s only caller is
   BUILD-V; #145 adds a second caller, so that comment is stale. Not a
   checklist failure.

## Verification

- Ran `cargo test -p boot-identity-logic-tests --target x86_64-unknown-linux-gnu`
  at `25346507`: **6 passed, 0 failed**.
- Ran `cargo xtask gate-plan --base origin/main --head <sha>` for each head:
  #140 `full-alone` (`Cargo.lock`, `Cargo.toml`); #141, #144 and #145 `quick`.
- Observed the PR runs through the GitHub API: #140
  [47285205172](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47285205172)
  is full-tier green (four QEMU shards plus product boot); #141
  [47289094344](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47289094344),
  #144
  [47300546197](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47300546197)
  and #145
  [47300551502](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47300551502)
  are quick-tier green. These are observations of existing runs, not a new
  gate.
- RAG health at `127.0.0.1:8404` was connection-refused; used direct pinned
  source reads.

## Handoff

The code at the four heads is source-reviewed above. #141 is ready. #144 and
#145 need a prior-art section added to their PR bodies; their code items pass.
#140 cannot close until the `fb:` line is emitted before the bpp gate (the
`1024x768`/`bpp=24` input above) and the body's quick-tier claim is corrected
to full-alone; the existing full-tier run is green. No implementation or PR
body was changed by this review, and no QEMU run was requested for this
review-only RETURN.
