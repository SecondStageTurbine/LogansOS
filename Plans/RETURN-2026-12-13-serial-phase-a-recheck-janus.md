<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 962 — serial phase A narrow re-check

Reviewed `claude/serial-phase-a` at **86aa7e520010c02b42aa5e62a129ea1b636000b7**, exactly the one-commit range `397958bff..86aa7e520`; the fetched branch tip matched. References below are at that reviewed tip; `note` denotes `docs/THINK-2026-12-13-serial-phase-a.md`, and shortened source names refer to the full paths introduced below. RETURN branch starts from `origin/main` at `4b4afe97a` and changes only this file.

**Result: item 2, relay 912 item 1, 3A and 3C CLOSED. Item 3B's implementation is repaired, but its requested exact-line test coverage remains OPEN.**

**2 — CLOSED: actual delivery counts and recorded sink failure.**

`kernel/src/drivers/console/serial.rs:229`, `:241`, `:243`, `:254` and `:258` use atomic `fetch_add` for successful deliveries and failed attempts. The duplicate control calls the mirror hook a second time at `kernel/src/drivers/fb/progress.rs:71`; the exact comparison at `kernel/src/test_harness.rs:32708` rejects mirror=2 with `delivery_counts`. It can no longer hide a duplicate behind a success flag.

The failed-sink injection sets degradation before the direct write at `kernel/src/log/block_sink.rs:580`; the writer returns false at `:586`, and the probe increments `SINK_FAILED`. `serial.rs:276` selects `failed`, and both summary formats include `probe_sink` at `:693` and `:708`. The new scenario requires successful counts 1/1/0, failure counts 0/1, and zero probe lines after sink flush/readback (`test_harness.rs:32663`, `:32681`, `:32702`, `:32716`). Its exit must say `probe_sink=failed` (`tools/xtask/src/main.rs:23674`).

**Relay 912 item 1 is now CLOSED for the current one-shot boot/install call graph:** separate direct recipient deliveries, actual counts, acknowledged mirror drawing, and a separately recorded failed sink attempt. This does not promise successful delivery to a degraded sink. The duplicate-control failure and failed-sink QEMU PASS in note section 9 are Seat J's results; this review source-checked their discriminators, without rerunning QEMU.

**3A — CLOSED: both UART endpoints inside interrupts-off.**

`kernel/src/drivers/console/serial.rs:444` and `:550` place the starting read and `UART.record` inside the same `without_interrupts` closure in `_print` and `write_bytes`. `record` takes the ending timestamp at `:634`. The old timer-preemption/migration windows outside the closure are gone; absent ports do not record a sample. Small documentation correction: note `:160` and `:361` say the first read is after the port check, but it is before `SERIAL.lock()`/the check, correctly including lock wait. This does not reopen 3A.

**3B — OPEN for exact-line coverage; runtime accounting CLOSED.**

`serial.rs:747` increments `SUMMARY_MIRROR_FAILED`; `:684`, `:693` and `:708` carry it in every later summary. `:752` sends the not-drawn line through the existing sink writer, with that writer's normal best-effort/degraded-sink limitations. Each scenario performs a drawn summary, stops the mirror, then performs an undrawn summary (`test_harness.rs:32657`); it checks both results at `:32719`. Every exit requires failure count 1 (`xtask:23682`). Exit output precedes the final flush (`test_harness.rs:45603`, `:45609`).

The remaining gap is the requested **exactly one not-drawn line in every scenario**:

- Absent UART: `xtask:23649` enforces the line count only in the present branch. The absent fixture at `:32233` explicitly accepts an exit line with no not-drawn line. Sink readback counts only `uart: com1 ` (`test_harness.rs:32681`), not the summary failure line. Concrete regression: omit the sink write at `serial.rs:752` while retaining the failure increment; the absent scenario's assertions still pass although its only immediate not-drawn notification is lost. Check exactly one such line in the healthy sink readback for this scenario; debugcon does not receive the direct UART-only warning.
- Present UART: `xtask:23637` uses a prefix ending in `summary_mirror_failed=1`. With an otherwise valid present transcript and exit count 1, a warning containing `summary_mirror_failed=10` passes. Two warnings containing counts 1 and 2 also pass, because the second is excluded from the count. Count all not-drawn lines, require exactly one, and parse its count as exactly 1.

I compiled the unchanged parser/checker functions into a temporary host executable and confirmed all three acceptances: absent with no warning, present with warning count 10, and present with two warning lines (1 and 2). This is an oracle gap, not a claim that the current one-failure scenario emits those malformed UART transcripts. Section 10 qualifies its line-count promise to UART-present cases; that is narrower than this relay's checklist.

**3C — CLOSED for the requested exit-line parser and rejection cases.**

`tools/xtask/src/main.rs:23534` parses scoped fields, rejects duplicate keys, requires every field, and parses unsigned numbers. `:23587` validates the invariant bit/status enums; `:23598` rejects worst above total; `:23628` requires exactly one exit. Scenario-specific UART, mirror, sink-status and failure-count checks follow at `:23639` through `:23686`. The unit test at `:32200` rejects relay 944's malformed line, missing rate, nonnumeric total, bad status, worst above total, wrong failure count, duplicate probe report, absent-UART mismatch and wrong failed-sink status. The separate not-drawn-line bug is item 3B above.

**Section 2 additions — PASS.**

The nontransactional snapshot qualification (`note:192`) matches independent relaxed updates/loads (`serial.rs:635`, `:641`). The lost-newline replay qualification (`note:203`) matches the unbounded-by-tries replay after acquiring `CONSOLE` (`progress.rs:199`). The cross-CPU TSC qualification (`note:181`) correctly distinguishes constant rate from synchronized counters: the code only reads the CPUID invariant bit (`serial.rs:658`) and does not establish synchronization. These statements accurately qualify the existing measurements.

**Scope and text gate — PASS on source and attributed seat evidence; no independent ELF comparison.**

The seven-file diff contains the requested fixes, scenario/features, parser/tests and note updates; no admission/completion changes. Runtime changes remain feature-gated. Section 9 (`note:343`) reports main and features-off `.text` both 1,612,293 bytes with SHA-256 prefix `3fdd75ae60e53e79`; features-on is 1,617,925 bytes with prefix `d9faa4068ce51a10`: **+5,632 bytes**. These are the seat's published prefixes and byte-equality claim, not full hashes or measurements obtained here. The note pins its comparison to `899c75114`; this review does not independently establish binary equality against today's moving main.

**Required consultation — PASS for this narrow change.** The pitfall table remains at `note:259`: shared counters avoid new GS access; UART retains synchronous IF-off locking; exclusive mirror delivery remains before AP startup; waiting sink delivery remains in normal install context. Compared the CP-2/3, CP-37, CP-44 and CP-71 descriptions with `docs/concurrency-pitfalls.md:48`, `:83`, `:90`, `:117`. The repaired timing placement now matches the table. Prior-art pins/licenses remain at `note:299`; the referenced dated/licensed survey is available at `520986c4d:docs/THINK-2026-12-13-serial-print-ring.md:527`. No phase-B design is re-reviewed here.

**Validation.** Ran the host tests compiled at the reviewed tip:

```text
cargo test -p serial-logic-tests -p fb-progress-logic-tests -p xtask --locked
```

Final full run: **297 passed, 0 failed, 1 ignored** (serial logic 2; framebuffer logic 10; xtask 285), both doc-test suites successful with zero tests. The ignored test requires real QEMU. An initial run passed all unit tests but failed the final doc-test because I switched to the RETURN branch prematurely; the complete command was rerun successfully with the reviewed commit kept checked out throughout.

Also ran the three temporary checker counterexamples described under 3B, diff whitespace checks, and RETURN privacy/scope checks. Semantic search was unavailable; used direct source reads. Did not run QEMU, build a kernel/ISO, measure hardware or ELF hashes, run a close-gate, or reclaim unrelated disk space. Seat-reported QEMU and text results remain explicitly attributed above.

Cleanup: ran `cargo clean` in the worker folder, removing this review's host build outputs and temporary extracted-checker source/executable/log; no throwaway checkout/worktree or build output outside the worker folder was created, and no uncommitted or unpushed source work was removed.
