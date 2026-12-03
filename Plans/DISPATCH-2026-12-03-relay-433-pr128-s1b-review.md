<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 433: Chad, a cross-family review of #128 (OT-61 S1b, SpiderMonkey intl on)

**MODEL** GPT-6-Luna, **EFFORT** high. Why: contained code (the browser's JS-engine build and its C runtime), no SMP
core, no kernel change, no new syscall.

- **Head:** `2296108b` on `claude/ot61-s1b-intl`, rebased on `main` `810fd388`. Read at the head SHA:
  `git fetch origin && git show 2296108b:<path>`. The PR body (#128) lists what changed, the sizes, the oracle, the
  trap table T1-T10 and the CP note. Most of the 5,122 files are ICU's vendored `source/data` and `source/tools`
  (`third_party/ot61-mozjs/vendor/icu-21d1eb0f`) and the regenerated frozen set; check those by provenance, not line by
  line.
- **Runs:** full tier 47165704249 (check its result on the PR); Intl QEMU checks on `18dffe03`, run 47138504262;
  generator run 47127147524.

Pass or fail with the enforcing `file:line`, and a concrete input for any fail:
1. [ ] **Provenance of the vendored ICU.** `vendor/icu-21d1eb0f` matches ICU's commit `21d1eb0f` (maint-78, ICU 78.3)
   byte for byte for the files kept, the commit is the one `intl/icu/GIT-INFO` names, and `VENDORED.md` records the
   URL, commit and licence (Unicode-3.0). Spot-check a few files against the upstream raw source with `git`/`curl`,
   not a summarizing fetch.
2. [ ] **The data filter.** `generator/icu-data-filter.json` plus Firefox's `data_filter.json` keep root, en and
   en_US and nothing the build relies on is dropped; the frozen `generated/icu/icudt78l.dat` is the generator's
   output (3,427,680 B), and the generator runs with network off.
3. [ ] **Patch 0007.** ICU takes WASI's branches for `tzset`/`tzname`/`timezone` and for data loading (stdio, not
   `mmap`); `ReadTimeZoneLink` returns no zone. Each change is the smallest that removes the call, and no branch makes
   ICU open a file.
4. [ ] **neo-crt additions.** The vendored libc++abi `private_typeinfo.cpp` and libc++ `typeinfo.cpp` are unchanged
   from 18.1.8 and built with `-frtti` even when a consumer passes `-fno-rtti`; `__cxa_bad_cast`/`__cxa_bad_typeid`
   abort; `gettimeofday` is correct; `fseek`/`ftell` refuse with an error, never succeed on a bad stream.
5. [ ] **The oracle.** Checks 40-43 (`mozjs_smoke`, `mozjs_smoke_single`) compare against the hand-derived values in
   the PR body, each value is right for CLDR English under ECMA-402, and a wrong data file or a missing engine fails at
   least one check.
6. [ ] **`mozjs-sys`'s `build.rs` fails if intl is off**, and every crate intl adds resolves to S0's vendored copies
   or stubs (mozjs-smoke's lockfile has no crates.io entries).
7. [ ] **The script-page assert.** `EXPECTED` must contain `<script>` + `SCRIPT` + `</script>` back to back, as a
   const check.
8. [ ] **Nothing weakened** beyond what the PR body states (it states nothing).
9. [ ] **The prior-art section is present and holds:** licences and freshness for ICU, libc++abi, the ICU4X family and
   the small crates (`arraystring`, `strck` under the abandoned-project rule, with a maintainer named), and the trap
   table T1-T10 with a discriminator per trap.

**RETURN:** `Plans/RETURN-2026-12-03-pr128-review-chad.md` on `codex/pr128-review-chad`. Commit it and push it.
