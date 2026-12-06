<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Return: Relay 569 app hues re-check (Atlas)

Reviewed `claude/ot127-i4-app-hues` from `ed304da41` through `13a00f97a`.

RAG was unavailable: `http://127.0.0.1:8404/health` refused the connection.

## FAIL 4 — CLOSED

The statement is accurate. `userland/neo-atrium/src/app_hues.rs:22-34` explicitly
limits this change to palette data, records that the icons and scene accents
remain Electric Blue, and identifies `every_accent_shows_on_the_chip` as the
3:1 palette floor rather than a rendered-scene check. The test's floor and
constant are at `userland/neo-atrium/src/app_hues_tests.rs:6-12`.

The wiring checks are named sufficiently to establish rendered contrast when
implemented as described: a readback/KAT over painted chip pixels must verify
each accent at least 3:1 against the actual chip background, and the chip name
at least 4.5:1. Those checks use the real paint result/background rather than
the palette floor. The future wiring must reconcile the current app-icon text
path's `LABEL_SECONDARY` at `userland/neo-atrium/src/scene.rs:1660-1680` with
the comment's stated `LABEL_PRIMARY` requirement; this does not affect the
palette-only claim or the current hue tests.

## FAIL 5 — CLOSED

`docs/design/interface-2026-12-04/README.md:14-35` records both preview
generators, their dimensions, the source test/commit for the first proposal,
and the PPM-to-PNG Pillow command. I reproduced the approved generator on
`13a00f97a` with the documented command; the ignored test passed and emitted a
`1050×520` PPM. The committed PNG is also `1050×520`. Pillow is not installed
in this environment, so I could not perform the final local PPM-to-PNG byte
comparison.
