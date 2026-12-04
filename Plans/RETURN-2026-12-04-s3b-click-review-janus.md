<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-61 S3b code review (Janus)

**Review head:** `e567879085e3ab3bb85a2ddb9114c75c2279ed62`  
**Range:** `51c6cff4..e5678790`  
**Review type:** contained code review; Section 480

1. **PASS — The click's path.** The WM logs its live route before the HMP script injects the move, press, and release (`userland/neo-worker/src/click_wm.rs:125-128`; `tools/xtask/src/main.rs:2465-2468`). It forwards each record and replays the press tag, requiring `EALREADY` (`userland/neo-worker/src/click_wm.rs:172-188`). The probe reads kind-3 events with `input::recv`, decodes and sends them to Servo (`userland/script-closure-probe/src/click_logic.rs:12-20`; `userland/script-closure-probe/src/script_click.rs:228-236`; `userland/script-closure-probe/src/host.rs:600-625`). It requires one press and release at (50,50), then one script `click` (`userland/script-closure-probe/src/script_click.rs:271-290`).

2. **PASS — Pixel oracle (F2).** The expected BGRA frame is built from the hand-described 200-by-100 blue rectangle over white (`userland/script-closure-probe/src/click_logic.rs:86-107`). F2 is compared pixel-for-pixel to that frame and to the pinned hash (`userland/script-closure-probe/src/script_click.rs:302-349`). The xtask host test checks the probes, rectangle boundaries, pixel count, and recorded hash, then checks FNV-1a's empty-string and `a` vectors (`tools/xtask/src/s3b_click_tests.rs:101-145`). The renderer under test does not compute the expected frame.

3. **PASS — Negative legs.** The no-handle WM role requires both activate and pointer claim to return `EPERM` (`userland/neo-worker/src/click_wm.rs:68-94`); the harness first spawns that role without handles (`kernel/src/test_harness.rs:3885-3893`). Before granting the WM its activator, the probe checks its own focus returns `PermissionDenied` (`userland/script-closure-probe/src/script_click.rs:191-201`). The WM requires a replayed press tag to return `EALREADY`, and the probe requires exactly one press (`userland/neo-worker/src/click_wm.rs:179-188`; `userland/script-closure-probe/src/script_click.rs:271-275`).

4. **PASS — No WM calls in `std`.** The PAL manifest permits focus creation, activator minting, and receive, but contains no activate, pointer-claim, or pointer-forward syscall (`tools/ot61-pal-manifest.toml:55-56`). Those WM operations are direct `libneo` calls in `userland/neo-worker/src/click_wm.rs:113-124,172-188`; the review range does not modify std or the PAL manifest.

5. **PASS — S3a manifest correction.** `Cargo.toml.head` now contains the `rayon` dependency (`userland/script-closure-probe/Cargo.toml.head:94-96`). Running `python3 gen-patch.py Cargo.lock` at the review head reproduced the committed `Cargo.toml` byte-for-byte.

6. **FAIL — CP table lacks the WM-death discriminator.** The grant rendezvous has a discriminator, and the route epoch/replay paths identify `EPERM`/`EALREADY` (`docs/THINK-2026-12-04-ot61-s3b-click-input-path.md:104-107`). The CP-14 row only handles the probe dying and waking the WM with `EPIPE`; it does not state what distinguishes the WM dying while a route is active (`docs/THINK-2026-12-04-ot61-s3b-click-input-path.md:107`). The WM has a no-click timeout, but that does not exercise or identify a mid-route WM death (`userland/neo-worker/src/click_wm.rs:130-149`). **Concrete input:** terminate the WM after it forwards the press and before it forwards the release. Add an explicit scenario/discriminator for that case, including the expected client-visible result and route cleanup; as written, this cross-process failure mode has no named CP-table guard.

7. **PASS — Nothing weakened; prior art and pitfall rows remain.** The parent design retains its servoshell/WebRender prior-art references and the concurrency pitfall rows (`docs/THINK-2026-12-04-ot61-s3-render-loop.md:103-105,120-135`). The S3b design adds its route rows without deleting those rows (`docs/THINK-2026-12-04-ot61-s3b-click-input-path.md:100-108`).

**Verification note:** The dispatch reports full-tier green run `47415585579`; I reviewed the stated source head and checked manifest regeneration, but did not rerun the full tier.
