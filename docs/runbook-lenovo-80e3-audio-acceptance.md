<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Lenovo 80E3: audio acceptance run (OT-126 R2), one page

**For:** J.c., at the laptop. **Needs:** R1B and R2A on `main`, and the bring-up image (below). The general boot
procedure (stick, firmware settings, boot menu, photo technique) is `docs/runbook-baremetal-lenovo-80e3.md`; this
page adds only the audio steps. **Have ready:** wired headphones (a plain 3.5 mm plug).

## 1. What to boot

A **bring-up image**, never the product image. It holds the playback capability only for neo-init's first step,
which plays a test program and then closes the capability. After that neo-init idles: **this image starts nothing
else, so there is no desktop**. The kernel refuses to build that capability into the product image.

    cargo xtask iso --audio-bringup        # NOT BUILT YET: the one step left before this run (see the end)

Write it to the stick as usual (DD mode, check the target by its size) and boot it from the USB 3.0 socket.
**Nothing is plugged into the headphone jack at boot.** Volume keys do nothing here: the driver sets the gain
itself, starting 20 dB below full.

## 2. What you'll hear

The program plays **three times**, back to back, starting about when the `audio-hda:` lines appear:

| Time in each 2 s pass | Speaker | Listen for |
|---|---|---|
| 0.0–0.5 s | **left only**, steady high beep (1 kHz) | only the left side; quiet, not harsh |
| 0.5–1.0 s | **right only**, higher beep (1.5 kHz) | only the right side |
| 1.0–1.5 s | **both**, left 1 kHz + right 1.5 kHz | both sides at once |
| 1.5–2.0 s | silence | no hiss or buzz; no click at the stop |

**During the second pass, plug the headphones in.** The sound should move to the headphones within about a
quarter of a second, and the speakers go quiet. **During the third pass, unplug them**: the sound moves back.

## 3. Which lines to photograph

Take each photo straight-on, with the newest line (just above the blank row) in frame.

1. **After the third pass**, the block of `audio-hda:` lines, ending with `audio-bringup: ...`. If they've
   scrolled off, two photos. This is the main photo. It must show:
   - `audio-hda: controller 1022:780d ...` and `audio-hda: snoop 0x42=0x.. ... set, read back`
   - `audio-hda: codec cad=.. 14f1510f ssid=....:....` (**write down the ssid**: it's new to us)
   - every `audio-hda: w ..` line (the codec's real graph: **this is the gate for the codec fixture**)
   - `audio-hda: route spk ...`, `route hp ...`, `active=spk ... attenuation_qdb=80`
   - `audio-hda: jack ... hp=in` and `route switch to=hp`, then `hp=out` and `route switch to=spk`
   - `audio-bringup: played=3 root=closed`
2. **Anything with `readback`, `refused`, `quarantined` or `FAILED` in it**, if it appears.
3. **The last line**, `audio-bringup: done; neo-init idles ...`: the step finished and the machine is still up
   (no panic screen). There is no desktop in this image.

## 4. Pass or fail

**Pass:** all of the following.
- You heard left, right, both and silence, three times, in that order.
- The plug and unplug moved the sound.
- There was no loud pop at start or stop.
- Photo 1 shows the lines above, with no `readback` line.
- The run ended on the `neo-init idles` line, not a panic screen.

**If it fails, the photo says where:**

| What you saw or heard | Look for this line | What it means |
|---|---|---|
| Nothing at all | `not a supported controller`, or no `audio-hda:` lines | Wrong controller bound (bank A3) |
| Silence | `dma=refused (snoop-not-set)` | Snoop didn't take; no DMA ran (A1) |
| Silence | `codec ... timeout`, or no `codec` line | Codec didn't answer (A2) |
| Silence | `graph differs from CX20751/2 profile: ...` | The BIOS describes the pins differently (A4) |
| Silence | `readback <what> nid=.. got=.. want=..` | That setting didn't take (A5) |
| Silence, no `readback` line | — | Every setting took, so suspect EAPD polarity or the amplifier itself (A6); say so in the notes |
| Left and right swapped, or mono | — | Note it: the route is fine and channel mapping is the next fix |
| Too loud | — | Note it: the attenuation step is the next fix (A7) |
| Plug in, sound doesn't move | `jack ... hp=out` with headphones in | Jack sense stuck or inverted (A8) |
| `played=3 with restarts` | — | The service fell behind (gaps heard, nothing lost); note it (A11) |
| `audio-bringup: FAILED ... root=closed` | the `audio-hda:` lines above it | A repeat didn't complete (a lost lap, FAILED, or a stop); the lines say which |
| `eapd-off not confirmed` | — | An amplifier may still be on after a failure: say so in the notes |

**Record:** add a row to the runbook's "Recording a run" table:
- the date and the image's `main` commit;
- pass or fail, and the bank entry;
- the **ssid**;
- "graph recorded: yes/no".

The `w` lines from photo 1 are what replace the shape-only test fixture with the board's real graph.

---
**Not built yet (the one step left before this run):** `cargo xtask iso --audio-bringup`. It builds a non-product
kernel with `audio-bringup` and neo-init with its `audio-bringup` feature. Today `cargo xtask iso` builds only the
product image, which can't carry the playback capability, and nothing selects neo-init's feature. It follows R2A's
review.
