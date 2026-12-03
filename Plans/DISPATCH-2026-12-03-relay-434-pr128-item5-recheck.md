<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 434: Chad, a narrow re-check of #128 item 5 (the data file is the filtered one)

**MODEL** GPT-6.1-Sol, **EFFORT** medium. Why: it re-checks the reviewer's own item-5 FAIL from relay 433.

- **Head:** `029b019c` on `claude/ot61-s1b-intl`, rebased on `main` `adaf0c10`. Your earlier RETURN:
  `Plans/RETURN-2026-12-03-pr128-review-chad.md` on `main`. Read at the head SHA:
  `git fetch origin && git show 029b019c:<path>`.
- Seat D found item 5 was a real filter defect, not only a missing check: Firefox's `data_filter.json` gave
  `locales_tree` its own `featureFilters` entry, which replaced the locale filter for that tree, so all of the main
  tree's locales stayed in. The entry is removed and the frozen set re-generated (generator run 47186106148).
  `icudt78l.dat` is now 1,537,008 B (was 3,427,680 B).
- **Runs:** generator on the head 47188512481; closure build 47188512636; full tier 47189582310 (check its result on
  the PR).

Pass or fail with the enforcing `file:line`, and a concrete input for any fail:
1. [ ] **The filter keeps only root, en and en_US in every tree**, the main tree included: the removed `locales_tree`
   entry no longer overrides the locale filter, and `en_US_POSIX` stays out. Check the frozen `icudt78l.dat`'s table of
   contents (for example with ICU's `icupkg -l`) for any other locale.
2. [ ] **Check 44** (`mozjs_smoke` and `mozjs_smoke_single`) computes
   `supportedLocalesOf(['de','fr','ja']).length*10 + supportedLocalesOf(['en-US']).length`, expects 1, and xtask
   requires its `ok(44)` line. With Firefox's full file it would give 31 (your earlier counterexample), so it fails.
3. [ ] **It tests ICU4C's data, not ICU4X's.** `Intl.NumberFormat`'s available locales come from
   `mozilla::intl::Locale::GetAvailableLocales()` (`uloc_countAvailable`/`uloc_getAvailable` over the `.dat`'s main
   tree), and ECMA-402's lookup drops subtags but never falls back to root, so `de`/`fr`/`ja` can't match through root.
   Note the last-ditch `en-GB` in `SharedIntlData::ensureAvailableLocales` and confirm it doesn't change the expected 1.
4. [ ] **Checks 40-43 still pass** on the smaller file, and T6 in the PR body now says check 44 is what catches a
   substituted data file.
5. [ ] **No build-time hash guard, and that's acceptable:** the generator's drift check fails if the committed `.dat`
   isn't what the filtered build produces, and the `.incbin` names that path. Say whether you see a gap this leaves.
6. [ ] **Nothing weakened**, and the frozen set's only changes are `icudt78l.dat` and `icu_data_hashed.S`.

**RETURN:** `Plans/RETURN-2026-12-03-pr128-item5-recheck-chad.md` on `codex/pr128-item5-recheck-chad`. Commit it and
push it.
