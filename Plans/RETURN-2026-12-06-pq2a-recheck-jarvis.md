<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 586 — narrow re-check of relay 577 items 3 and 4 (Jarvis)

Dispatch: `Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md`, relay 577,
as narrowed by relay 586. Reviewed `claude/ot129-pq-2a-signer` at
`074d057831cb9b35737311caecfb18298f34bffb`, range `c6fc6c0a2..074d05783`.
All source references below are at that head. RETURN branch: `codex/pq2a-recheck-jarvis`,
based on `origin/main` at `c3f19a6f46bc588cec4c7cf8f7a9eea3394e922f`.

**Verdict: PASS for the requested narrow re-check.** Item 3's reproduced refusal gap is fixed;
item 4's backend pin is explicitly a mandatory 2b plan requirement. This does not assert that
the target backend pin or target measurements are implemented in 2a, or reopen the other review items.

RAG: `curl --max-time 4 -sS http://127.0.0.1:8404/health` returned connection refused (exit 7).
Used direct source reads. Built and tested the exact reviewed head in detached worktree
`/tmp/jarvis-pq2a-recheck-074d05783` with the repository-pinned `nightly-2026-04-16`.

1. **PASS — item 3: version-1 rotation refused before signing or writing.**
   `tools/neo-sign/src/main.rs:300` parses the version and optional previous seed, then
   `main.rs:302` immediately rejects any rotation with a version below 2. This precedes
   the first seed load (`main.rs:309`), both signing paths (`main.rs:324`, `main.rs:326`),
   and the output write (`main.rs:329`). Thus the rejected command cannot sign or create/truncate output.
   The regression at `tools/neo-sign/tests/cli.rs:532` covers versions 0 and 1, a missing
   previous seed, and valid version-2 rotation/version-1 anchor controls.

   Reran the original reproduction using the same test-only seeds: root A = 32 bytes of
   0x11 then 32 of 0x12; root B = 32 of 0x31 then 32 of 0x32; release = 32 of 0x21
   then 32 of 0x22. Derived `release.pub`; made the version-1 root A anchor and release
   manifest with policy epoch/key/minimum key versions 1, sequence 1, applies-over 0,
   product `logansos`, platform `x86_64-uefi`, version `0.1.0.0`, created 0, and
   `kernel:kernel:kernel` whose artifact bytes are `kernel`.

   ```sh
   neo-sign root --seed root-b.seed --previous-seed root-a.seed \
     --out bad-rotation.bin --root-version 1 --release-public release.pub \
     --policy-epoch 1 --release-key-version 1 --min-release-key-version 1
   # Exit 1:
   # neo-sign: --previous-seed makes a rotation, and a rotation needs --root-version 2 or higher: a device applies it only at its root version plus one
   # bad-rotation.bin does not exist.
   ```

   Additional direct checks: precreated `bad-rotation.bin` with `preserve-this-sentinel`;
   the same command refused and preserved those exact bytes. With both seed paths replaced
   by nonexistent files, versions 0 and 1 still returned the same version guard and created
   no output, confirming rejection before seed I/O. Controls: the version-1 anchor and release
   verify successfully; changing the rotation version to 2 writes 20,086 bytes and applying
   it verifies the same release successfully with root version 2. Reproduction artifacts:
   `/tmp/jarvis-pq2a-recheck-repro-vlo4yne0`.

2. **PASS — item 4: backend pin written into 2b's plan.**
   `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md:205` adds "Carried into rung 2b";
   `:207` makes its entries conditions of the rung. Requirement 1 at `:210` mandates
   `--cfg curve25519_dalek_backend="serial"` in every image build, a build check rejecting
   any other emitted backend, and size/stack/timing measurements on the pinned backend.
   This addresses the distinction from relay 577: dependency version pins alone do not
   constrain runtime arithmetic backend selection. Actual image wiring, measurements and
   exact target dependency-closure qualification remain 2b admission work; this re-check
   confirms the mandatory plan text, not its implementation. The same section at `:224`
   records the contextual rotation checks that still require the trusted root's metadata.

Validation: `cargo test --locked -p neo-sign` **PASS**, all 8 CLI tests (0 failed/ignored),
including the new version-1 refusal regression. Direct reproduction, output-preservation,
missing-seed, anchor and rotation controls above **PASS**. RETURN-only `git diff --check`
**PASS**. Documentation-only RETURN; no close-gate run or disk reclaim, per dispatch.
