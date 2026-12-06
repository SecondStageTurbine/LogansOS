<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-127 look-and-feel pictures (2026-12-04)

Drawn on the host with the Atrium's own code: `neo-atrium`'s Threshold backdrop, cached region blur, glass formula,
`TrustState` table and rounded-rect coverage, and `neo-text`'s bundled Inter and IBM Plex Mono. Nothing here is a
screenshot of a running image; these are options for J.c. to choose between, cited from
`docs/THINK-2026-12-04-interface-gap-and-ladder.md`.

Regenerate:

    cargo run --release -p neo-atrium --example interface_mock -- <dir>
    for f in <dir>/*.ppm; do convert "$f" -strip "${f%.ppm}.png"; done   # ImageMagick, host only

## I4 app hues (`claude/ot127-i4-app-hues`)

Both are host previews of the palette only: no shipped scene draws these hues yet (see `app_hues.rs`).

- `i4-app-hues-host.png` (640×420): the **first proposal** (HSV saturation 0.62, value 0.92), which failed the
  colour-vision check and was replaced. Drawn by the `hues_preview` test as it stood at commit `0998ca881`
  (`userland/neo-atrium/src/app_hues_tests.rs`, 640×420):

      git checkout 0998ca881
      NEO_ATRIUM_HUES_PREVIEW=<dir>/i4-app-hues-host.ppm \
        cargo test -p neo-atrium --lib --features app-hues -- --ignored hues_preview

- `i4-app-hues-colour-vision-host.png` (1050×520): the approved palette under normal vision, protanopia,
  deuteranopia and tritanopia (Machado 2009, severity 1). Drawn by today's `hues_preview` test
  (`userland/neo-atrium/src/colour_vision_tests.rs`):

      NEO_ATRIUM_HUES_PREVIEW=<dir>/i4-app-hues-colour-vision-host.ppm \
        cargo test -p neo-atrium --lib --features app-hues -- --ignored hues_preview

  Re-rendered on `claude/ot127-i4-hues-wiring` with Settings at `#BB7CC2` (was `#B373BF`; the rendered chip check
  found the old violet at 2.85:1 on the real chip). Same command.

Each PPM was converted to PNG with Python's Pillow (no resampling, no colour management), not ImageMagick:

    python3 -c "from PIL import Image; import sys; Image.open(sys.argv[1]).save(sys.argv[2])" <in>.ppm <out>.png
