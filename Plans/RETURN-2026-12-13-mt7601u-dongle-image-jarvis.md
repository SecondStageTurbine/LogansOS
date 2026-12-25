<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 979 — MT7601U firmware module check and image flag

**Review result: mixed.** The pure checker, pin consistency, boot gating, test-feature separation and license bytes are sound. I found two image-path gaps and one boot-log mismatch: `--wifi-dongle` validates after userland compilation; a normal unflagged build stages the newly fetched licence when the blob is present; and refusal boot logs repeat the verdict. The public-CI firmware decision remains open as the design says.

Reviewed `claude/ot131-mt7601u-dongle-image`, exactly `469e4f42e..9769906da` (two commits; branch tip was `9769906da`). Semantic search was unavailable; I used direct reads of the range and the relay-967 design revision.

## 1. Blob, fetch and CI artifact boundary — PARTIAL / OPEN

- **No committed firmware bytes: PASS.** The range adds no binary file (`git diff --name-status` lists only text/source files); its only byte generator is the synthetic test formula at `kernel/src/drivers/usb/mt7601u/fw_check_logic.rs:53-56`. Its fixed byte arrays are digest pins, not firmware bytes. `.gitignore:10,19` ignores `*.bin` and the staged licence path.
- **Pinned raw fetch and mismatch cleanup: PASS.** `scripts/fetch-mt7601u-firmware.sh:22-31` pins the source commit, source paths, lengths and digests; `:42-55` uses HTTPS raw paths, checks both length and SHA-256, and deletes both destinations and partials on mismatch. Its `ERR` trap also cleans up on a failed fetch.
- **Test fixtures: PASS.** `kernel/Cargo.toml:2507-2514` gates the QEMU cells behind `neo-test-mt7601u-fw-check*`; the cell stages a generated same-length synthetic blob, with `TEST_PIN` distinct from `PRODUCT_PIN` (`fw_check_logic.rs:45-56`). The range changes no CI workflow to fetch the vendor blob, and the test cells do not use the product pin.
- **Strict “cannot reach a CI artifact” guarantee: FAIL / open condition.** Ordinary image assembly uses `FirmwareStage::IfPresent` (`tools/xtask/src/main.rs:31405-31423`) and stages any on-disk blob, without checking whether it is a CI job (`:13572-13580, :13661-13679`). Concrete input: if a CI workspace has `kernel/assets/firmware/mediatek/mt7601u.bin` from an out-of-band cache or setup step, a normal image build stages it; if the matching licence is present, that is staged too. The fetch script says it is not for CI, but no code prevents this path. The design's public-CI decision is explicitly open, so this RETURN makes no policy decision.

## 2. Pure check and pins — PASS

`kernel/src/drivers/usb/mt7601u/fw_check_logic.rs:61-129` has no kernel dependency and checks in order: absent (`:115-117`), short then long (`:118-123`), then digest only at exact length (`:124-128`). The five results and exact words are at `:61-88`. `tools/ai-ops-tests/src/fw_check_tests.rs:18-36` asserts the synthetic generator's known prefix and literal independent digest against `TEST_PIN`; `:39-68` reads the fetch script and asserts the product/licence pins equal the kernel pins. `cargo test -p ai-ops-tests` passed all 324 passed tests (one ignored), including all five new firmware-check host tests.

## 3. Boot check, logging and accessor — PARTIAL

- **Before USB host controllers: PASS.** `kernel/src/drivers/usb/mod.rs:359-363` calls `mt7601u::init()` before `xhci::init()` and `ehci::init()`; `kernel/src/main.rs:828-830` calls USB init before other later device bring-up.
- **Driver only after `ok`: PASS.** `mt7601u/mod.rs:5469-5489` stores one of five result codes, returns on all non-`Ok` cases and registers only after setting the validated slice.
- **Exactly one verdict line: FAIL.** The dedicated verdict is printed at `mt7601u/mod.rs:5480`, but a refusal prints the verdict again in the disabled line at `:5481-5485`. Concrete input: absent module prints both `mt7601u: firmware module absent` and `mt7601u: driver disabled for this boot (firmware module absent)`. Neither line includes bytes, length, digest or other blob-derived data; the duplicated verdict is the mismatch.
- **Accessor: PASS.** `firmware_blob()` returns only `VALIDATED_FIRMWARE` (`mt7601u/mod.rs:97-102`), set only by the successful `init` path (`:5488`). The other direct kernel lookup is the boot check (`:130-140`); test-harness lookups at `kernel/src/test_harness.rs:19140, :19149, :19175` inspect fixtures, not a production firmware upload path. The cold upload consumes the accessor at `mt7601u/mod.rs:2093-2098`.

## 4. `--wifi-dongle` and default image — PARTIAL / FAIL

- **Both files pinned and diagnosed: PASS.** `tools/xtask/src/main.rs:31358-31379` checks blob and licence against the shared pins, and reports each verdict and path, including missing or wrong files.
- **Refusal before compiling: FAIL.** `build_product_image_kernel_with` validates before the kernel compile at `:9686-9699`, but `cmd_iso_with_model` compiles userland first at `:13522-13526` (also `measure_image_a` at `:9821-9826`). Concrete input: run `cargo xtask iso --with-model … --wifi-dongle` with the firmware absent; the userland build begins before `dongle_firmware_on_disk()` can refuse.
- **Whole licence staged: PASS.** The flag path returns the validated file bytes (`:31384-31390`), and assembly writes those bytes unchanged as `mt7601u-fw-licence` beside `mt7601u-fw` (`:13663-13666`).
- **Only the driver feature added: PASS.** `WIFI_DONGLE_KERNEL_FEATURES` is exactly `&["mt7601u"]` (`:10099`); the new call adds that list only for the flag (`:9686-9690`). The scan-logic and redaction features are explicitly deferred in the comment at `:10095-10098`.
- **Unflagged image unchanged: FAIL for the assembled ISO; kernel claim unverified here.** Seat R reports identical kernel text/read-only data and five panic-line-number data bytes, but I did not reproduce that build. Independently, `IfPresent` now also stages the licence whenever a blob is on disk (`:31405-31423`). Concrete input: stage both files with the fetch script, then build without `--wifi-dongle`; the old path staged the blob, while this range adds a new licence module and module line. The kernel feature set remains unchanged without the flag, but the whole image is not byte-for-byte unchanged in that case.

## 5. QEMU cells and control — SOURCE PASS; QEMU NOT RUN

`tools/xtask/src/main.rs:7465-7487` registers both non-ignored scenarios. In `kernel/src/test_harness.rs:19131-19184`, the main cell checks boot `ok`, driver registration and validated-slice identity, then feeds short, long, hash-mismatch and absent cases through `check_firmware_bytes`. The eight-module limit means short is cut from staged valid bytes and hash-mismatch from the staged long module (`test_harness.rs:19124-19129, :19149-19170`; xtask staging at `:31394-31403`). These two variants exercise the same `check_firmware_bytes` and pure check used by boot, but do **not** exercise boot module lookup, verdict logging or registration for those variants; only the valid boot module takes that full path. The absent cell asserts boot absent, no registered `mt7601u`, and no validated slice (`:19186-19200`).

The named failure `driver_registered_without_firmware` is present at `test_harness.rs:19194-19196`; a registration-without-check mutant must also fail the absent cell's preceding `boot_check_not_absent` assertion at `:19191-19193` if it leaves the result unset. The commit message reports the control QEMU run, but I did not run QEMU, so that is the seat's result, not mine. I ran the host suites only: `cargo test -p ai-ops-tests` (324 passed, 1 ignored); `cargo test -p xtask wifi_dongle` (2 passed); and `cargo test -p xtask firmware_stage_for_the_cells` (1 passed).

## 6. Departures from the cleared design — NOTED

Compared with relay 967's note §1 (`3a63706c9`, lines 45-79):

1. **The boot check runs in every build with `mt7601u`, not only a flagged image.** This is explicit at `mt7601u/mod.rs:5462-5468`. It deliberately prevents an unchecked warm dongle binding; absent/bad firmware now disables even a warm device for that boot. This is a safe fail-closed tightening, with the availability cost stated by the design.
2. **The flag adds only `mt7601u`.** The design also named `mt7601u-scan-logic` and `net-log-redact`; code comments say these join when their separate changes land (`tools/xtask/src/main.rs:10095-10099`). This is a scope narrowing for section A, not a claim that the full lease image is ready.
3. **The flag requires a pinned licence file as well as pinned firmware.** `dongle_firmware_at` rejects either mismatch (`xtask/src/main.rs:31358-31379`), whereas design §1.1 says the image refuses without firmware. This enforces the adjacent licence requirement in §1.2 and is a reasonable stricter precondition.
4. **The QEMU matrix uses two staged modules and derives two refusals.** The 8-module boot limit is recorded at `test_harness.rs:19124-19129`; short/hash-mismatch are slices of the valid/long fixtures and use the same check function. This preserves validator coverage but narrows full boot-path coverage to valid and absent cases.

## 7. Licence and prior art — PASS / OPEN POLICY

The script pins the source licence file and its exact 2,100-byte digest (`scripts/fetch-mt7601u-firmware.sh:31-34`); the flag validates and stages the complete bytes unchanged as noted above. This matches design §1.2 (`3a63706c9:56-60`): unmodified redistribution with the complete notice and disclaimer, with no endorsement claim. The existing MT7601U prior-art and trap work is in `docs/ADR-054-phase-7.5-mt7601u-driver.md` and `Plans/RESEARCH-2026-06-14-mt7601u-bringup-trap-mine-FINDINGS.md`; this range changes the firmware check/staging, not the hardware protocol. Whether a public CI image may carry the vendor blob remains the design's open question (`3a63706c9:553-555`); this code does not settle it.

No QEMU, product build or firmware fetch was run. The fetched RAG endpoint was unavailable. The RETURN workspace was based on `origin/main`; only this file is changed.

Cleanup: removed the detached review worktree and its Cargo output (425.9 MiB), then removed this RETURN worktree after pushing; no other worktree or pre-existing untracked file was removed.
