<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 989 — MT7601U dongle image re-check

**Result: (a), (c), (d) CLOSED; (b) module regression CLOSED and CI-variable guard PASS, but the unconditional public-CI exclusion remains OPEN.** The existing preview container does not receive `CI`, so an on-disk blob can still enter that CI-built image without the flag.

Reviewed exactly `9769906da..0bb48bd85` (one commit) on `claude/ot131-mt7601u-dongle-image`; fetched tip was `0bb48bd85ac623f355e6ac387435c03dc6a70781`. Compared staging against `469e4f42e`, before the whole range. All source references below are at `0bb48bd85` unless explicitly marked otherwise. RETURN branch starts from `origin/main`; only this RETURN is committed.

Semantic search was unavailable; used direct source reads and exact-symbol searches.

## (a) Refuse before product compilation — CLOSED

`tools/xtask/src/main.rs:13509-13510` checks immediately after parsing `iso --with-model` flags, before model validation and before userland compilation at `:13526`. `image-kernel-build` does the same at `:9710-9712`. `measure_image_a` checks as its first operation at `:9821`, before the userland/kernel builds at `:9826-9827`; it does not itself parse image flags. The helper at `:31434-31438` calls the pinned blob-and-licence check at `:31362-31383`.

Searched all flag setters/parsers and callers. The only production setter is `parse_image_flags` (`:10106-10136`), called by those two commands. `vm-image` delegates to `cmd_iso` before disk construction (`:30843-30844`), inheriting the check. Plain `iso` rejects the flag in `parse_build_options` before `build_user` (`:9460-9469`, `:9490`); `iso --product-kernel` rejects it at `:13246`; `size-budget` rejects it at `:9744`. No additional accepting route compiles product code first. The kernel builder also retains its check at `:9686-9689`.

Executed the built xtask with absent firmware: `iso --with-model missing.neom --wifi-dongle`, `image-kernel-build --wifi-dongle`, and `vm-image --with-model missing.neom --wifi-dongle` all refused for absent firmware before attempting the model or any product build. Plain `iso`, product-kernel ISO and size-budget rejected the unsupported flag. Building the host xtask itself is necessary to execute these checks.

## (b) Default modules and CI boundary — PARTIAL / OPEN

**Default module regression CLOSED.** At `469e4f42e`, `tools/xtask/src/main.rs:13514-13515,13596-13597` selected the on-disk blob and copied it alone. Now `:31405-31429` returns exactly `mt7601u-fw` with the original bytes outside CI; it never reads or stages a licence. Assembly writes those bytes at `:13666-13669`. This restores the pre-range module set for an ordinary readable blob, including when a licence is beside it. Without a blob it returns no modules. This is a source/module comparison, not a claim that I reproduced byte-identical whole ISOs or kernels. CI suppression is the requested intentional difference from the old behavior.

**Guard and host test PASS.** `running_under_ci` feeds the environment value into `ci_value_means_ci` (`:31388-31396`): unset, trimmed empty, `0`, and case-insensitive `false` mean false; other Unicode strings mean true. The if-present path returns no modules under true (`:31412-31418`), selected by `:31464`. `if_present_refuses_the_blob_under_ci` (`:32897-32925`) tests a present synthetic blob plus licence under both booleans, exact blob-only bytes outside CI, missing blob, and unset/empty/0/false/FALSE/true/1 parsing. I ran it successfully. It tests the helper paths and parser separately, not actual workflow environment propagation.

No workflow passes `--wifi-dongle` (searched all of `.github/workflows`), and neither does the preview build script. Direct product CI uses unflagged commands (`.github/workflows/ci.yml:1367,1431-1433`). With a truthy `CI` reaching xtask, no other firmware staging route consumes the vendor blob: `Nothing` is empty and `TestBlob` generates synthetic bytes (`tools/xtask/src/main.rs:31451-31464`). Explicit flag staging intentionally precedes the CI guard (`:31444-31449`). Assembly deletes the old staging tree (`:13553-13560`), so stale module files are not another route.

**OPEN: existing preview container loses the CI marker.** `.github/workflows/preview-image.yml:193-211` runs Docker Compose with an explicit environment list that omits `CI`; `docker-compose.yml:35-48` mounts the checkout and sets no `CI`. The Dockerfile also defines no `CI`. `scripts/preview/build-in-container.sh:26` invokes unflagged `vm-image --with-model`, which delegates through ISO assembly. Thus the inner process sees unset `CI` and selects blob-only staging.

Concrete input/sequence: have a readable vendor blob at `kernel/assets/firmware/mediatek/mt7601u.bin` in the checkout mounted by the existing preview job, then execute its unchanged container build. The unset inner `CI` makes `running_under_ci()` false and `if_present_modules` returns the blob. It is copied into the ISO, then `boot.raw` (`tools/xtask/src/main.rs:30883-30886`) and the preview package (`scripts/preview/build-in-container.sh:29`). The workflow uploads that package at `.github/workflows/preview-image.yml:223-232` and permits scheduled publication at `:234-237`. This is source-traced, not a reproduced container/image run. The normal fresh hosted checkout does not itself supply the blob; this finding is conditional on the on-disk input explicitly requested by the checklist.

**Public-CI decision remains unresolved.** The range does not fetch or commit vendor firmware automatically. It does, however, leave the above existing route available without a deliberate flag, workflow or policy change once a blob is present. Therefore the blanket claim that a vendor blob can reach any CI-built image only through an explicit flag is not established. Forwarding a truthy CI marker into the preview build would close this specific route without deciding to permit vendor redistribution.

## (c) Boot verdict — CLOSED for the production boot path

`kernel/src/drivers/usb/mt7601u/mod.rs:5481-5488` has mutually exclusive prints: refusal prints `mt7601u: firmware module <word>; driver disabled for this boot` and returns; success prints `mt7601u: firmware module ok`, then stores the validated slice and registers at `:5489-5490`. The word comes solely from fixed enum strings (`fw_check_logic.rs:94-101`); neither line contains bytes, lengths, digests, headers or device identifiers. The single boot call is `kernel/src/main.rs:830` → `kernel/src/drivers/usb/mod.rs:362`, before host controllers. This closes relay 979's duplicated refusal verdict.

Test-only qualification: `kernel/src/test_harness.rs:19167` still emits separate, explicitly labeled variant diagnostics after the successful boot verdict. “One” describes the boot verdict, not the total number of firmware-prefixed lines in that test scenario.

## (d) Coverage limit in commit message — CLOSED

The message of `0bb48bd85` explicitly says short/hash-mismatch QEMU variants use `check_firmware_bytes` without boot lookup, logging or registration; only ok and absent exercise that path end to end. Source agrees: `kernel/src/test_harness.rs:19155-19167` passes slices to the checker; `:19134-19146` and `:19191-19198` assert actual boot state. The message's QEMU PASS claims are Seat R's results; I did not rerun QEMU.

## Prior art and validation

Existing dated trap bank remains present at `Plans/RESEARCH-2026-06-14-mt7601u-bringup-trap-mine-FINDINGS.md:4-7,193`; `docs/ADR-054-phase-7.5-mt7601u-driver.md:45-46` identifies Linux v6.6/GPL-2.0. Its out-of-band module model at `:82-96` still matches staging; its older warm-firmware exception at `:94` is historical and has been tightened by the boot gate (`mt7601u/mod.rs:5465-5468`). This narrow commit changes neither protocol nor upstream-derived register logic. No new prior-art gap found in this delta; no new legal conclusion is made.

Ran `cargo test -p xtask if_present_refuses_the_blob_under_ci` (1 passed), `cargo test -p xtask wifi_dongle` (2 passed), `cargo test -p xtask firmware_stage_for_the_cells` (1 passed), `cargo build -p xtask`, the six CLI refusal/rejection probes above, and range whitespace checks. No firmware fetch, product/kernel/ISO build, container build, QEMU or close-gate run. Whole-image equivalence and QEMU logging remain source-reviewed here.

Cleanup: ran cargo clean in the throwaway review worktree (392.2 MiB removed); removed `.relay-989-review` and pruned worktree registrations after pushing; no other checkout or pre-existing untracked content removed.
