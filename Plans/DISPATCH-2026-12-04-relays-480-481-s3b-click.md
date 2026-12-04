<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 480-481: OT-61 S3b, a click through the input path (2026-12-04)

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail. Push each RETURN to its named branch
(`git fetch origin && git checkout -B <branch> origin/main`).

- **Head:** `e5678790` on `claude/ot61-s3b-click`, stacked on #151 (`51c6cff4`, cleared, waiting to land). **Review
  range:** `51c6cff4..e5678790`. There is no PR yet: it opens after #151 lands, with a rebase. Review now so the
  review isn't waiting on the landing queue; the PM checks after the rebase that the code tree is unchanged.
- Full tier green on all 4 shards: run 47415585579 (`script_click_smoke` in shard 2).
- **Design:** `docs/THINK-2026-12-04-ot61-s3b-click-input-path.md` on the branch. One departure the PM confirmed:
  the stand-in window manager in the test is **its own process** (`neo-worker`'s `script-click-wm` role, the only
  holder of the input-system grant), not the browser's content process.

## Section 480: Janus, the code
**MODEL** GPT-6-Luna, **EFFORT** high. Contained userland and a scenario; no SMP core, no new syscall.
- [ ] **The click's path:** the WM logs `route live`, the click is injected after it, the record is forwarded once
  (consume-once), delivered as kind 3 and read by `input::recv`, and the page's script fires `click`. Give the
  lines for each step.
- [ ] **The pixel oracle (F2):** every pixel is checked against a frame derived by hand, and the recorded hash
  `4f8beaffc285c765` is reproduced by a host test from a separate derivation, plus FNV-1a's published vectors.
  Nothing in the expectation is computed by the code under test.
- [ ] **The negative legs can fail:** N1, the same WM role started with no handles, gets EPERM on activate and on
  the pointer claim; N1b, the probe's own focus is refused before the WM activates it; N3, a replayed press's tag
  gets EALREADY and the probe sees exactly one press.
- [ ] **No WM calls in `std`:** the first version added three WM calls to `std` and the platform manifest; confirm
  none remains, so no browser process carries them.
- [ ] **The S3a correction:** `Cargo.toml.head` gains the `rayon` line the generated `Cargo.toml` already had. Confirm
  regeneration now reproduces the committed `Cargo.toml`.
- [ ] **CP table:** the cross-process rows (the grant over a channel, a WM that dies mid-route, a stale tag) each
  have a discriminator.
- [ ] **Nothing weakened;** prior art and the pitfall rows are present.

**RETURN:** `Plans/RETURN-2026-12-04-s3b-click-review-janus.md` on `codex/s3b-click-review-janus`.

## Section 481: Depak, the security read of the input grant (standing in for Muse)
**MODEL** DeepSeek. J.c.'s rule of 2026-12-04: Muse is the last option, and a DeepSeek reviewer does the security
read first. The author is a Claude seat. Start the RETURN with one line saying this is the security read.
1. **Only the WM holds the input system.** The browser's content process never holds the input-system grant, in
   the test or in the product. Show where the grant is created, who receives it, and that nothing passes it on.
2. **The activator is ACTIVATE-only.** The probe gives the WM an activator over a channel; check its rights are
   exactly ACTIVATE, that it can't be used to read input or claim the pointer, and what the kernel does with any
   other right on it.
3. **A forged or replayed click is refused.** A process that isn't the WM can't inject a record; a replayed tag gets
   EALREADY; a record for one surface can't be delivered to another.
4. **Focus can't be taken.** The probe can't receive input before the WM activates it (N1b), and can't keep focus
   after the WM moves it.
5. **The test roles reach no product image:** `script-click-wm` and any test feature added here.
6. **Nothing weakened.**

**RETURN:** `Plans/RETURN-2026-12-04-s3b-click-security-depak.md` on `codex/s3b-click-security-depak`.
