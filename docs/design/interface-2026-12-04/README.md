<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-127 look-and-feel pictures (2026-12-04)

Drawn on the host with the Atrium's own code: `neo-atrium`'s Threshold backdrop, cached region blur, glass formula,
`TrustState` table and rounded-rect coverage, and `neo-text`'s bundled Inter and IBM Plex Mono. Nothing here is a
screenshot of a running image; these are options for J.c. to choose between, cited from
`docs/THINK-2026-12-04-interface-gap-and-ladder.md`.

Regenerate:

    cargo run --release -p neo-atrium --example interface_mock -- <dir>
    for f in <dir>/*.ppm; do convert "$f" -strip "${f%.ppm}.png"; done   # ImageMagick, host only
