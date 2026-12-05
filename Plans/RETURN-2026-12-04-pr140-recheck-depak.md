<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 483: #140 (`cpu:` / `fb:` lines) narrow re-check — Depak

Date: 2026-12-04. Dispatch: `Plans/DISPATCH-2026-12-04-relays-482-485-ot123.md`.
Reviewed head: **`c7932ceb62b94621aac9a78d4d7c6916a33cda8f`**, `claude/ot123-fb-masks`
(the branch tip at review time).
Fix range: `25346507..c7932ceb` (rebased; the old pre-rebase head is not an
ancestor, so the range was compared as a tree diff).
RETURN branch: `codex/pr140-recheck-depak`, based on `origin/main` at
`9977fcdddc05067418169adcd23c49ff8500b21c`.

**Verdict: PASS.** Both dispatch items hold. The `fb:` line and its refusal
are emitted before the 32-bpp assertion on the unsupported path, and the
other #140 findings are unchanged by the rebase. One optional body-text
staleness is noted at the end; it is not a checklist failure.

All source line numbers below are at the reviewed head `c7932ceb`.

## 1. The `fb:` line prints before the bpp assertion — PASS

`fb::init` runs the ordering plan first and reaches the unchanged bpp
assertion only afterwards:

- `kernel/src/drivers/fb/mod.rs:161` — `init`.
- `:167-175` — the `FbMode` is built from the Limine fields, colour masks
  included (`red_mask_size/shift`, `green_mask_size/shift`,
  `blue_mask_size/shift`).
- `:176-186` — `for step in identity_logic::init_plan(framebuffer.bpp)`:
  `RecordMode` stores the mode (`:178`); `ShowRefusal` calls
  `show_refusal` (`:180-182`).
- `:188-193` — the existing `assert!(bpp == 32, ...)`, after the loop.

For every non-32 depth the plan is `[RecordMode, ShowRefusal, Refuse]`
(`kernel/src/drivers/fb/identity_logic.rs:179-189`), so `Refuse` is a no-op
and the assertion is what stops the boot. `show_refusal`
(`kernel/src/drivers/fb/mod.rs:129-153`) is the work that runs before it:

- `:132-134` — formats `FbLine(mode)` and `RefusalLine(mode)` into fixed
  160-byte `LineBuf`s (no heap needed).
- `:138` — prints each with `serial_println!`.
- `:139-150` — draws each into the framebuffer through
  `identity_logic::draw_text`, byte by byte (`write_volatile`), at rows 0
  and 1.
- `:152` — `crate::log::flush()`.

`draw_text` (`identity_logic.rs:210-244`) writes `0xFF`/`0x00` into every
byte of a pixel, so the glyph is white/black without needing a mask; the
pitch padding is not touched (KAT at `tools/boot-identity-logic-tests/src/lib.rs:157-184`).
`bytes_pp = bpp / 8` (`:219`), so 16-bpp writes two bytes and 24-bpp three.
The panic path does not clear what was drawn: `panic_takeover`
(`kernel/src/drivers/fb/progress.rs:133-159`) only steals the lock and
marks the first panicking CPU; it never fills the framebuffer, and with
`progress::start` not yet reached `CONSOLE` is `None`, so `ACTIVE` stays
false and the refusal lines remain the screen's content. The panic bar, if
drawn, is confined to the bottom 80 rows (`kernel/src/panic.rs:68-78`).

The line carries every field the item names: width, height, pitch, the
derived pixel count, bpp, and all three colour masks
(`identity_logic.rs:132-157`).

**Concrete input — 24-bpp.** Limine framebuffer `width=1024`,
`height=768`, `pitch=3072`, `bpp=24`, `red=8@16`, `green=8@8`,
`blue=8@0`. `init_plan(24)` is `[RecordMode, ShowRefusal, Refuse]`; the
screen is drawn (then serial-printed with the `[ kernel ] ` prefix) with:

```text
fb: 1024x768 pitch=3072 (1024 px) bpp=24 r=8@16 g=8@8 b=8@0 layout=OTHER (colours will be wrong; we draw xrgb8888)
fb: REFUSED bpp=24 - this kernel draws 32-bpp only; boot stops here
```

**Concrete input — 16-bpp.** `width=1024`, `height=768`, `pitch=2048`,
`bpp=16`, `red=5@11`, `green=6@5`, `blue=5@0` (RGB565). The lines are:

```text
fb: 1024x768 pitch=2048 (1024 px) bpp=16 r=5@11 g=6@5 b=5@0 layout=OTHER (colours will be wrong; we draw xrgb8888)
fb: REFUSED bpp=16 - this kernel draws 32-bpp only; boot stops here
```

Both are 114 characters, inside the 160-byte `LineBuf`; the unscaled
drawing grid is `width / 8`, so a 1024-px mode has 128 columns and the line
fits, and at narrower modes only the tail after the masks can be clipped,
never the fields the item names.

On the supported path `init_plan(32)` is `[RecordMode, Continue]`
(`identity_logic.rs:180-181`), exactly the old store-and-continue; the line
is printed later by `log_identity` from `progress::start`
(`kernel/src/drivers/fb/progress.rs:60`, `mod.rs:103-119`), as before.

The new KAT `an_unsupported_depth_is_shown_before_the_boot_stops`
(`tools/boot-identity-logic-tests/src/lib.rs:124-135`) pins the plan order
for 8/15/16/24 and the 32-bpp continue. It tests `init_plan`, not the kernel
function, so the boot ordering itself is established by `fb::init`
executing that plan literally at `mod.rs:176-186`; the two-line drawing is
pinned separately by `text_is_drawn_byte_wise_at_24_bpp` (`:157-184`) and
`text_is_clipped_and_16_bpp_is_two_bytes` (`:186-200`).

## 2. The other #140 items still hold; nothing weakened — PASS

The old head `25346507` → new head `c7932ceb` diff of the three #140 files
is `+270 / -2` (`identity_logic.rs +125`, `mod.rs +52/-2`,
`lib.rs +95`). The only deletions are the two lines of the old
`*MODE.lock() = Some(FbMode { ... })` store, replaced by the identical
store in `RecordMode` (`mod.rs:167-178`). Nothing else is removed or
relaxed; `git diff --check` on the three files is clean.

- **CPUID signature decode — unchanged.** `signature`
  (`identity_logic.rs:36-52`) and `vendor` (`:54-61`) are untouched; the
  diff appends only from line 160 onward (`InitStep`, `init_plan`,
  `RefusalLine`, `draw_text`, `LineBuf`). The A8-6410 decode remains
  `(0x16, 0x30, 1)` and `AuthenticAMD`.
- **CPUID leaf guards — unchanged.** `mod.rs:106-114` still guards leaf 7
  with `l0.eax >= 7` and `0x8000_0007` with `ext_max >= 0x8000_0007`.
- **Host KATs — the six old oracles are intact, five were added.**
  `lib.rs:36-118` is byte-identical; the new tests are
  `:124-211`. I ran the crate at `c7932ceb` in a detached worktree:
  `cargo test -p boot-identity-logic-tests --offline` → **11 passed,
  0 failed** (the six original plus the five review-fix tests).
- **Only a boot that is already stopping uses the new writer.** The new
  `show_refusal` is reachable only from `fb::init` under
  `fb-progress-console`, and only when `init_plan` sees `bpp != 32`
  (`identity_logic.rs:179-189`, `mod.rs:176-186`) — i.e. on the path where
  the assertion stops the boot. On 32 bpp the only new work is the
  `MODE` store that already existed; no existing branch, driver path or
  policy is changed.
- **Prior-art item — corrected.** PR #140's body now has a `## Prior art`
  section and says the PR is **full-alone** because the host-test crate
  adds `Cargo.toml`/`Cargo.lock` (the relay-451 item-5 finding). Its
  "main.rs is untouched" claim holds for the PR diff: the net file list is
  `Cargo.lock`, `Cargo.toml`, `kernel/src/drivers/fb/{identity_logic,mod,progress}.rs`,
  and the test crate. The CI run below is full-tier, matching the body.

## Verification

- Reviewed from the repository at `c7932ceb`; branch tip and PR head both
  `c7932ceb62b94621aac9a78d4d7c6916a33cda8f` (base `27471ec8c`).
- `cargo test -p boot-identity-logic-tests --offline` at `c7932ceb`:
  **11 passed, 0 failed**.
- Full-tier CI [run 47415678988](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47415678988):
  `conclusion: success` on `c7932ceb`; Host Tests/Format/Lint, Build Checks
  (product build, feature clippy, SPDX, identity), Production RNG seed
  boot, Product kernel boot (WHPX XSAVE), and all four QEMU shards green.
- `git diff --check 25346507 c7932ceb -- <the three files>`: clean.
- RAG health at `127.0.0.1:8404` was connection-refused; used direct pinned
  source reads and `git show`, not RAG.

## Minor (not a checklist failure)

The PR body's `## Evidence` still says "6 tests" while `## Review fixes`
correctly says 11 in all. That is stale text only; both the code and the
run above show 11. Optional to update before merge.

A second boundary note: `init_plan` refuses 15 bpp and names it, but
`draw_text` uses `bpp / 8 = 1` byte per pixel for 15 bpp (the real packed
depth is two bytes), and `FbLine`'s derived `(N px)` divides the pitch by
that same one byte. The item's required fields (`pitch`, `bpp`, masks)
still print before the refusal, and 16/24 are exact; this only affects the
derived count and glyph placement on a 15-bpp mode.

## Handoff

#140's relay-451 item 2 and item 5 are both cleared at `c7932ceb`. No code
change is requested; the only follow-up is the optional body count. No
implementation or PR body was changed by this review, and no QEMU run was
requested for this review-only RETURN.
