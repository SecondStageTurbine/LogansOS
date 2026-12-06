<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Return 569: app hues review

Reviewed `claude/ot127-i4-app-hues` at `ed304da41911d6f42716e10ea1561996a73f6bde` against `b5f6201d8`.

1. **PASS — Machado matrices and linear RGB.** The severity-1 protan, deutan and tritan matrices in `userland/neo-atrium/src/colour_vision_tests.rs:29-43` match the published values in colorspacious 1.1.2's reference table. `linear` decodes sRGB before matrix multiplication, and `lab` clamps the result (`:51-82`). References: [Machado et al. (2009)](https://doi.org/10.1109/TVCG.2009.113), [colorspacious reference implementation](https://github.com/njsmith/colorspacious/blob/master/colorspacious/cvd.py).

2. **PASS — CIEDE2000 vectors.** `SHARMA` contains the 34 Table 1 pairs and expected values (`colour_vision_tests.rs:145-301`); the test checks each order to `1e-4` (`:303-315`). The feature test run passed. Reference: [Sharma, Wu and Dalal (2005), paper and supplementary test data](https://hajim.rochester.edu/ece/sites/gsharma/ciede2000/ciede2000noteCRNA.pdf).

3. **PASS, with stated fallback — app distinctions.** App-to-reserved distances are checked against 8.0 for all four vision matrices and reserved-to-reserved against 7.0 (`colour_vision_tests.rs:355-383`). App-to-app uses 6.0 under normal vision only (`:385-393`). Files–Terminal fall below 6.0 under all simulations: protan 1.22, deutan 2.67, tritan 5.48 ΔE00. Their distinction is carried by their icon drawings and names: the tests require at least 50% silhouette difference and unique names (`:435-473`), matching `app_hues.rs:13-16`.

4. **FAIL — the palette is not applied to the UI, so rendered contrast is not established.** `app_hues` is exported only for tests or the `app-hues` feature (`lib.rs:215-223`); no renderer references it. `scene.rs:947,998,1023,1067,1092` still paints accents with `ELECTRIC_BLUE`. The contrast test checks only each hue against `#222A3C` at 3:1 (`app_hues_tests.rs:6-13`); it does not exercise the actual app icon/name rendering with the new colors. The 3:1 ring floor is a useful check, but it does not establish text contrast or integration.

5. **FAIL as written — scope and image provenance.** No dependency was added; `Cargo.toml` adds only the `app-hues` feature. The two PNGs are under `docs/design/interface-2026-12-04/`, outside `neo-atrium`. The 1050×520 colour-vision image corresponds to the ignored host preview renderer (`colour_vision_tests.rs:502-667`), which writes PPM; the PPM-to-PNG conversion is not recorded. The 640×420 first-proposal image has no generation method recorded in the changed files (the commit message only says it shows the first proposal).

6. **PASS, with a coverage limit.** `cargo test -p neo-atrium --lib --features app-hues` passed: 103 passed, 0 failed, 4 ignored. A hue that duplicates another app under normal vision fails `the_apps_are_apart_under_normal_vision` (`colour_vision_tests.rs:385-393`); app/reserved collisions also fail the all-vision test. App-to-app collisions limited to a CVD simulation are not asserted, consistent with the documented name/icon fallback in item 3.

The RAG health endpoint at `127.0.0.1:8404/health` was unavailable; review used the diff and source directly. No close-gate run or disk reclaim performed.
