<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: proving one of our byte-format parsers in Rattle

**Question (J.c., queued 2026-12-20, sent 2026-12-23).** Can Rattle (`github.com/anthropics/rattle`, Apache-2.0,
research preview) prove a small byte-format parser of ours? What would the proof catch that our hand-laid byte
examples miss, what can't it express, and does Rattle have a freestanding target yet?

**Subject:** the `.neom` v1 header reader (`parse_header`, `kernel/src/ai/model_logic.rs:1062`), checked against
ADR-028's authoritative worked example (`docs/ADR-028-neom-v1-format-and-model-object.md`, "Authoritative worked
example"). Every byte value below comes from ADR-028 itself (Decision 1's field table and the worked example),
read from `origin/main` at `b2e055fcd`.

**Limits kept:** research only. Rattle was cloned to a scratch directory outside our repo and never built into
anything of ours. No Rattle code is committed here beyond short quoted lines. Its two Agent Skills
(`skills/rattle`, `skills/antt`) were read for this test only. Nothing was filed upstream.

**Source read:** `anthropics/rattle` at `3237c1496bb7566637d2bacf51c67d8c984d4e56` (2026-12-17). Read:
- `README.md`, `rattle/README.md`, `rattle/docs/GUIDE.md` and `rattle/docs/THREAT_MODEL.md`;
- both `SKILL.md` files;
- `library/core/src/num/bits.rt` (the `from_le_bytes` contract);
- `bootstrap.sh` and `bootstrap/steps.sh`.

## 1. Can it be built here?

**Where it got to (2026-12-23): the bootstrap was stopped in stage 1; no proof was run.** Rattle has no
prebuilt compiler: the only route is `rattle/bootstrap.sh`, which builds AnTT with Cargo and then builds the
compiler from AnTT in five stages. The README's figure is 4–6 h on 12 cores and 32 GiB. This container has 4 cores and
15 GiB.

| Step | Result here |
|---|---|
| Clone (`--depth 50`, 1.0 GB) and `rustup target add x86_64-unknown-linux-musl` | done |
| Stage 0: AnTT, `cargo build --release` (nightly-2026-08-15) | done, in 18 min of machine time, peak about 3.4 GB RSS for one `rustc` |
| Stage 1: the first compiler, built by AnTT with no prover (`reference/stage0`, 76 crates) | front end done after about 53 min; at 16:07 it reached MIR with 2679 batches, and was still running at 16:40 |
| Stages 2–5: the whole compiler with the prover, then twice at O3, the last two compared byte for byte | not reached |
| `bazel` for a proved build of our crate | not installed. `releases.bazel.build` is refused by this container's network; GitHub is reachable, so Bazelisk from its GitHub releases is the route. Bazel's module registry may need its own host, untested. |

Memory has stayed well under the limit (1–4 GiB used). The bootstrap picks its job count from free memory, at 4.3 GB
a job. Disk use is about 4 GB so far. No error has appeared.

**What remains, in cycles:**
1. finish stage 1, then stages 2–5 (one machine-bound run; the README's 4–6 h on 12 cores means several times
   that here, if memory holds through the prover stages);
2. get Bazel and its module dependencies;
3. the 20–60 proof cycles of §2.

**Stopped at 16:59 UTC, in stage 1's MIR step (the step files in flight were numbered near 48,000), on the PM's word.** The
paper assessment answers the question, the recommendation is not to adopt, and nothing is to run past the build
window. Stages 2–5, Bazel and the proof were never reached.

The proof couldn't run inside this session's build window, so §2–§6 below are the paper assessment, from the docs and
the library's own contracts. A later trial, on a machine that fits the bootstrap, would record the proof's actual
cycle count and what it found.

## 2. The proof, as it would be written

Rattle proves Rattle code, not Rust: our `parse_header` would be ported into a `.rt` crate. The port is small: 22
little-endian field reads and four checks, with no pointers and no allocation. It uses only parts of Rattle the
guide documents as supported:
- slices;
- `u32::from_le_bytes` / `u64::from_le_bytes`, whose library contract already states
  `result ≡ specs.bits.of_little_endian bytes`;
- `Option` / `Result`;
- `#![targets("x86_64-linux")]`, so a `usize` is 64 bits.

**Four statements to prove:**
1. **Safety and totality, for every input.** The function is `#[total]`: it has no undefined behaviour, never panics
   and always terminates, for every byte slice. Every index and every `off + 4` needs a proof (GUIDE, "Operators need
   proofs"), so a missing length check is a build failure, not a fuzz finding.
2. **Functional correctness against a spec.** `ensures { result ≡ specs.decode bytes.now }`, where `specs.decode` is
   an AnTT function written from ADR-028 Decision 1's table. It reads field *k* as the little-endian number at its
   offset and width, and applies Decision 2 check 1 in order: magic, version, flags, header_size, total_size against
   the file length. This is a statement about every input, not one fixture.
3. **The worked example as a theorem about the spec.** The worked example's 96 header bytes (in an AnTT list written
   by hand from the ADR table, not from our writer) are stated to decode to the ADR's values:
   `specs.decode adr028_example ≡ Ok { tensor_count = 1, …, weight_blob_off = 4096, total_size = 4100 }`. It closes
   by evaluation. This checks the *spec* against the independent hand-laid bytes; statement 2 then carries that to
   the code for every input.
4. **The size hint agrees with the parser.** Statement 4 is optional: `neom_total_size_hint` returns
   `Ok(total_size)` exactly when the header passes the same checks that `parse_header` makes. Today these are two
   hand-written copies of one check (`model_logic.rs:1028` and `:1062`).

A contract sketch, written by us to show the shape (it is not Rattle code and was not checked):

```rattle
#![targets("x86_64-linux")]

#[total]
pub fn parse_header_v1(bytes: &[u8]) -> Result<Header, FormatError>
    ensures { result ≡ specs.decode bytes.now }
```

**Effort, in cycles, not time.** The skill's own loop (`skills/rattle/SKILL.md`, "The loop") is: write the spec,
code and contracts; run `bazel run //PKG:NAME.dev` after each edit (seconds for a small crate); close goals one at a
time; "expect twenty runs or more". For this crate:

| Step | Cycles | Nature |
|---|---|---|
| Bootstrap the toolchain | 1 run, machine-bound (README: 4–6 h on 12 cores / 32 GiB, about 45 min to rebuild after) | one-off, no skill |
| Port `parse_header` to `.rt` | 1–3 `--unproved` builds | mechanical |
| Write `specs.decode` (AnTT) | 3–6 `.dev` runs | the real work: the spec has to be read off the ADR |
| Statement 1 (safety, total) | 5–15 `.dev` runs | mostly the default tactic; bounds lemmas for `off + 4 ≤ len` |
| Statement 2 (refines the spec) | 10–30 `.dev` runs | one lemma linking `from_le_bytes` on a sub-slice to the spec's field read |
| Statement 3 (worked example) | 1–3 runs | closes by computation |
| Full `bazel build` (the verdict) | 1–2 | the only run that counts |

So it is roughly 20 to 60 proof cycles after a one-off bootstrap. The work is low to medium in uncertainty: no
pointers, no concurrency and no I/O, which is the easiest class of Rattle program. The uncertain step is
statement 2's lemma: `from_le_bytes` takes an array, so getting a `[u8; 4]` out of a slice at an offset needs either a
library contract that may not exist yet (GUIDE, "What is missing: library contracts") or a short lemma of our own.

## 3. What the proof would catch that our hand-laid examples do not

Our byte-oracle rule (CLAUDE.md, "Format/ABI specs require an independent byte oracle") checks *one input*. A proof
checks all of them. Here is what that adds, concretely, for this reader.

**(a) The worked example can't tell some fields apart.** ADR-028's worked example has:
- `node_table_off = io_table_off = 0xC0`;
- `flags = node_count = string_len = 0`.

So a reader that swaps the offsets at 0x28 and 0x30, or reads `string_len` from any zero field, still decodes that
example correctly. Our host fixture (`tools/model-logic-tests/src/lib.rs`, `valid_neom`) uses distinct table offsets
(96, 192, 248, 408), but it also has zero fields, and it is not the ADR example: no test asserts the ADR worked
example's exact bytes. Statement 2 rules out every field swap and wrong width, for every input.

This one needs no Rattle. It is a cheap fix to our own oracles: a hand-laid example should give every field a
distinct, non-zero value wherever the format allows it. A test should also assert the ADR's own worked example byte
for byte. Recommended below.

**(b) Panics and overflow, for every input.** The proof would show no panic, no out-of-range index and no overflow
for every input: truncated buffers, `off + len` near `usize::MAX`, and so on. Today `parse_header`'s indexing is guarded
by `bytes.get(off..off + 4)` with constant offsets, so this is already easy to see by reading. It matters more for the
table-bounds checks of Decision 2 check 2, which do arithmetic on file-supplied offsets (`*_off + count * sizeof`).

**(c) Check order and error identity.** `specs.decode` fixes which error wins when several checks fail (BadMagic before
BadVersion before InvalidHeader). Our tests check each error on its own, one at a time.

**(d) One spec instead of two copies.** Statement 4 would prove that the size hint and the parser can't disagree on
which headers they accept.

**What it would not have caught: the BUILD-2 defect.** BUILD-2's defect (blob-relative `weight_off`; ADR-028
"Defect note") was a *spec-reading* error, made the same way in both writer and reader. A Rattle proof of a reader
against a spec written with the same wrong reading would have verified that wrong reading. Statement 3 is what
closes this: it checks the spec against bytes laid out by hand, independently. So a proof doesn't replace the byte
oracle. It is the oracle's lever: the oracle checks the spec on one input, and the proof carries that to the code on
every input.

## 4. What it can't express, or can't reach

- **Our code.** The proof is about a Rattle copy of `parse_header`, not about our Rust. Rattle can't import a Rust
  crate (README, "Incremental adoption" is an open question), so a translation gap remains between the proved copy and
  the shipped one.
  - The only bridge is differential: run both on the same inputs (the worked example, mutations of it, fuzzed headers)
    and compare.
  - That brings back testing at the one seam that matters.
- **The kernel.** There is no freestanding target (see §5). It also has no `include_bytes!`, `repr(packed)` or `asm!`
  (GUIDE, "What is missing").
- **Trust in the result** (THREAT_MODEL):
  - The surface-to-MIR front end is trusted and "silently miscompiles some programs". The proof is about the MIR it
    produced.
  - Contracts can say less than they appear to ("Misleading contracts"). A reviewer still has to read
    `specs.decode` against the ADR.
  - AnTT has had stale-cache soundness holes, which can make it accept false statements.
- **Resources.** A verified program can still run out of stack, and the theorem holds trivially for a run that
  overflows its stack (THREAT_MODEL, "What a verified build guarantees"). That is irrelevant for this reader, but it
  matters for any recursive parser.
- **The rest of Decision 2.**
  - Op support, ref validity and per-op dtype checks are finite table lookups and would be fine.
  - The no-cycles check (topological sort) is a real proof: termination plus a correctness statement about a graph.
    It is many more cycles than the header.

## 5. Does Rattle have a freestanding target yet?

**No.** At `3237c149` (2026-12-17) the README lists "Rattle for kernel development" under *Open questions*: it "needs a
freestanding target, model of the hardware, and assembly stubs that don't conform to the calling convention".
Under "More targets" it says "We currently only support x86-64 Linux with no glibc." The proofs end at a model of an
x86-64 Linux user process (`x86-model/x86-user`). Nothing in a kernel without Linux under it is covered.

## 6. Recommendation

1. **Don't adopt Rattle for kernel code now.** There is no freestanding target, and the proof would be about a
   Rattle copy of our Rust, not our Rust. Revisit when the README's kernel-development question is closed.
2. **Do the cheap part of the lesson now, without Rattle.**
   - A host test that asserts ADR-028's worked example byte for byte (today none does).
   - A rule for new hand-laid byte examples: every field gets a distinct, non-zero value wherever the format allows
     it, so a field swap or wrong width can't pass. It is a one-line addition to the byte-oracle rule, and it closes
     finding 3(a) in every format we have, not only `.neom`.
3. **Optional, host-only spike, when a machine fits it.** Bootstrap Rattle once on a box with 12+ cores and 32 GiB
   (README's figure), then prove statements 1–3 for the header reader (about 20–60 proof cycles). Use a differential
   test against our Rust copy as the bridge. The spike's value is to learn whether `specs.decode` can be our
   spec-of-record for byte formats: one AnTT function checked against the hand-laid example. It is not a guarantee
   about the kernel. Nothing from it goes into the product build.
