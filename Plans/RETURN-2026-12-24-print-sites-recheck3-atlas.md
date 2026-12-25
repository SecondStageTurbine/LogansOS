# RETURN 1034 — print-sites narrow re-check

Reviewed `claude/print-sites-build` at `a59a19aff` (`a943c4de2..a59a19aff`, one commit). The branch was rebased as described in the dispatch; the reviewed predecessor is the same content.

## 9c — after-lock checker

- **Closed:** An after-lock event outside the legs' number range is rejected at `tools/xtask/src/main.rs:24223`. `seq=124` with `PID999`, inserted before the final clear line, is rejected as outside `1..123`; appending that line after the final clear line also rejects. `seq=0` before the first leg rejects at the same check. A duplicate `seq=5` rejects at `:24161`; the two earlier seq-5 inputs (wrong principal and wrong kind) still reject at `:24164`'s fixture expectation check.
- **Closed:** An event inside the counted `22..23` omission rejects both before and after the omission line, through the ordering/overlap coverage checks at `:24168` and `:24207`.
- **Closed:** Three unreadable `accel-sched: ` forms (unnumbered event, unknown kind, malformed principal) reject at `:24126`.
- **Closed:** A backwards omission (`0 more`, `130..129`) rejects without panicking at `:24187`.
- **Open:** The unreadable-line guard at `tools/xtask/src/main.rs:24126` matches `accel-sched: ` including the required trailing space. A transcript consisting of the valid baseline fixture plus `accel-sched:garbage` before its final clear line still passes: `parse_trace_line` returns `None`, but the unreadable-line guard does not classify this as an `accel-sched:` line. The checker should reject any unparseable line beginning with `accel-sched:`.

## Other requested checks

- **(a) Confirmed:** The SMP chained scenario's checker is unchanged in this commit. It still permits wire inversion because it stores events by sequence and evaluates `seen.values()` in `BTreeMap` order. A concrete accepted transcript uses summary `seq=1..5`, followed by sequence numbers `1, 2, 4, 3, 5` with the valid chained fixture's event content; `tests::admission_trace_lines` has this inversion pattern at `tools/xtask/src/main.rs:33488` and its completed valid form at `:33498`.
- **(b) Pass:** The baseline after-lock fixture transcript passes, asserted at `tools/xtask/src/main.rs:33598`.

## Validation

Ran `cargo test -p xtask admission_after_lock_rejects_reversed_replay`: **1 passed**. Did not run QEMU or a full build. No prior-art section applies to this host-side test-checker-only change.

Print-sites work is **not clear for its PR** while the unreadable `accel-sched:` prefix case above remains open.

Cleanup: removed the temporary review worktree and its Cargo build output (614 files, 226.6 MiB), then pruned worktree metadata.
