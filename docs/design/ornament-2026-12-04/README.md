<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Ornament experiment (OT-127, backlog B-10), 2026-12-04

The smallest honest test of one idea from the interface THINK (§6b): can a palette and a motif drawn from Arthur's own
model give Home a look of its own? Host only; nothing here ships in an image. J.c. decides from the pictures.

## The pictures

| File | What it is |
|---|---|
| `fields.png` | The three raw fields, before any ornament rule except a blue-to-amber diverging map |
| `palette-motifs.png` | The six-colour palette, two motifs with their friezes, and a **control**: the same values shuffled |
| `home-threshold.png` | Home today: the Threshold backdrop, no ornament |
| `home-derived.png` | The same Home with the derived palette in the lights and rings, and a frieze under the bar and above the field |

## Exact inputs

- **Model:** the file Arthur loads by default, `model-qwen2.5-0.5b.neom` (`userland/neo-arthur/src/main.rs`,
  `MODEL_05B_PATH`), 669,799,936 bytes (the size xtask pins), SHA-256
  `5f67cc353a1dbae612b69970ba5ff158487b7cee7541b2970aefc766797009df`.
  Built here with `neomc import`, as `scripts/preview/build-in-container.sh` does, from
  `Qwen/Qwen2.5-0.5B-Instruct-GGUF` @ `9217f5db79a29953eb74d5343926648285ec7e67`, file
  `qwen2.5-0.5b-instruct-q8_0.gguf`, 675,710,816 bytes, SHA-256
  `ca59ca7f13d0e15a8cfa77bd17e65d24f6844b554a7b6c12e07a5f89ff76844e` (Apache-2.0). No model bytes are committed.
- **Prompt:** `Good morning, Arthur. What is on my desk today?`, framed as Arthur frames a turn
  (`Model::frame_prompt`): 31 tokens.
- **Fields**, read with the kernel's own forward pass (`tools/quant-drift-tests` path-mounts `kernel/src/ai`):
  - **E:** the input embedding row of each prompt token, 31 × 896.
  - **W:** layer 0's query projection, head 0, 64 × 896.
  - **A:** the residual stream after layer 12 at each position, 31 × 896.

## Regenerate

```
cargo run --release -p quant-drift-tests --example ornament_fields -- <dir>/model-qwen2.5-0.5b.neom <dir>/fields.bin
cargo run -p neo-atrium --example ornament_mock -- <dir>/fields.bin <out-dir>
for f in <out-dir>/*.ppm; do convert "$f" -strip "${f%.ppm}.png"; done   # ImageMagick, host only
```

The `.vocab` sidecar must sit beside the `.neom`. Both steps are deterministic; the palette printed is
`7D4B73 7B48D0 7E7C6D 7E809E 7DAD70 84C3D4`.

## What is the model's and what is ours

The model only supplies numbers. Every step from numbers to colour and shape is a rule in `ornament_mock.rs`:
- **The palette:** one point per hidden dimension, with three features (A's mean, E's mean, the norm of W's column),
  z-scored. Clustered into six with deterministic k-means; each centre's three z-scores read as R, G and B.
- **The motifs:** a vector laid on a grid, cut into six levels by quantile, painted dark to bright, and mirrored
  into a frieze.
- **The derived backdrop:** today's geometry and Void ground, with the lights and rings recoloured to the two most
  saturated palette entries.

A different rule would give a different look from the same model. Arthur's model reads text, so none of this is
"what the model sees". It is the model's structure and its state, laid out as grids.

## My judgement (Seat M)

- **The motifs are noise.** The control settles it: the shuffled copy can't be told from the real one. The order of
  a model's hidden dimensions carries no spatial meaning, so laying 896 numbers on a 28 × 32 grid makes static
  whatever the numbers are. In `home-derived.png` the frieze reads as interference on a cable, not as ornament.
- **The palette is something, but not much.** It's a coherent, muted family (plum, violet, olive, slate, sage,
  powder blue), and in the room it gives a violet variant of today's backdrop that looks fine. But nothing in it is
  recognisably the model's. Most of the look comes from my mapping rule, and a palette picked by hand would be just
  as defensible.
- **The one real structure is in the raw fields, along axes that mean something.** In A, a few dimensions run as
  bright vertical lines down every position (the model's large-activation dimensions), and the first position's row
  stands apart. W splits into two banded halves. That structure is position against dimension. It survives only
  when the picture keeps those axes, which a tile reshape destroys.
- **If J.c. wants to go further, the next honest try keeps meaningful axes.** One option is the attention pattern
  over the prompt: positions × positions, square, often near-symmetric, and different for each sentence Arthur
  reads. Another is a motif made from the strong-dimension lines in A. Either is a few more cycles of the same
  host-only kind. As it stands, I would not put this frieze or this palette into I4.
