<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-127 look-and-feel pictures (2026-12-04)

Drawn on the host with the Atrium's own code: `neo-atrium`'s Threshold backdrop, cached region blur, glass formula,
`TrustState` table and rounded-rect coverage, and `neo-text`'s bundled Inter and IBM Plex Mono. Nothing here is a
screenshot of a running image; these are options for J.c. to choose between, cited from
`docs/THINK-2026-12-04-interface-gap-and-ladder.md`.

Regenerate:

    cargo run --release -p neo-atrium --example interface_mock -- <dir>
    for f in <dir>/*.ppm; do convert "$f" -strip "${f%.ppm}.png"; done   # ImageMagick, host only

## I1b picker glass (`claude/ot127-i1b-picker-glass`)

Host previews of `neo-atrium`'s `picker_glass` over the 1080p glass desktop (`BaseScene::new(1920, 1080, 640, 400,
Mode::Glass)`), not a screenshot of a running image:

- `i1b-picker-suggested-host.png` (1920×1080): Arthur suggested `notes.txt`, still selected; "whenever" off.
- `i1b-picker-moved-whenever-host.png` (1920×1080): the owner moved down one (`recipes.txt`) and turned "whenever" on.

Both are drawn by the `picker_preview` test (`userland/neo-atrium/src/picker_glass_tests.rs`), which writes
`picker-suggested.ppm` and `picker-moved-whenever.ppm` into the directory it is given:

    NEO_ATRIUM_PICKER_PREVIEW=<dir> cargo test -p neo-atrium --lib -- --ignored picker_preview

Each PPM was converted to PNG with Python's Pillow (no resampling, no colour management; `optimize=True` only
changes the compression):

    python3 -c "from PIL import Image; import sys; Image.open(sys.argv[1]).save(sys.argv[2], optimize=True)" <in>.ppm <out>.png
