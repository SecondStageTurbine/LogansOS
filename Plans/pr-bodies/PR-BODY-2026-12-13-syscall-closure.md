<!-- SPDX-License-Identifier: CC-BY-4.0 -->
<!-- PR body draft, Seat P, 2026-12-13. Not a PR: the body to use when the PM says to open it. -->
# xtask: a host check that a scenario's programs only call syscalls its kernel compiles

## What it checks

Twice a PR's first full run failed for a reason source review cannot see: a scenario's user program called a syscall
that the kernel built for that scenario does not compile (#215, and #235's `net_socket_lineage` hang). The call gets
"no such syscall", the program reads that as something else, and the scenario fails or hangs in QEMU.

`cargo xtask syscall-closure` finds that on the host. The same check runs in `cargo test` as
`every_scenario_kernel_compiles_the_syscalls_its_programs_call`, so the host job cannot skip it. For every scenario:

- **Kernel side (exact).** The scenario's kernel features, closed over `kernel/Cargo.toml`; the `SYS_*` constants and
  the arms of `syscall_dispatch`, each with its `#[cfg]`. An arm whose body is only `ENOSYS` (in any wrapping, after
  `#[cfg]` is applied) is a kill-switch, not a handler.
- **User side (an over-approximation, on purpose).** The features each program is built with for that scenario, the
  source with `#[cfg]` and `if cfg!(..)` applied, and the syscalls reachable by name through libneo's wrappers. A call
  behind a runtime condition counts.
- **The trap Seat D found.** An arm that is compiled while its constant is not: the pattern then binds every number.
  Zero hits on main.

The build and the check take a scenario's features from one place: `user_feature_plan` and
`scenario_kernel_features`, split out of `build_user_with_feature` and `build_test_kernel`. What they build is
unchanged (relay 942 item 2).

Programs read: neo-init, neo-worker (the desktop apps are its modules), neo-shell, neo-arthur; `fetch-broker` and
`fetch-content`; the fault probes; and the std-linked binaries, read from the std overlay (below).

## Known answer

On `claude/k1-dial-socket-lineage` before its fix (`1240b32ca`), with no change to the tool or the allow-list, the
check reports exactly `SYS_HANDLE_INFO` and `SYS_SCHED_YIELD` (neo-init and neo-worker) and `SYS_TRY_RECV`
(neo-worker) for `net_socket_lineage`, `net_socket_lineage_up` and `net_socket_lineage_off`: the three syscalls of
#235's hang. On the fix (`d124e2ce3`) it reports none. The reviewer reproduced both (relay 942 item 4).

## The two existing std checks, and what this adds

- The A4 gate (host) is lexical: the std overlay and the PAL name only syscalls in `tools/ot61-pal-manifest.toml`,
  each constant equals the kernel's number, one trampoline per file.
- The ELF backstop (in the QEMU jobs) disassembles a built std binary: every `syscall` instruction sits in a
  sanctioned trampoline.
- Both compare against the kernel source's whole table. Neither knows which arms a scenario's kernel compiles. That
  gap is the only thing this check covers, and it relies on the other two: it reads the overlay because they
  guarantee nothing else in a std binary can issue a syscall.

A std binary's reach is the overlay's `neoplutarch_rt`: every function std itself uses is in every std binary's
reach; the functions only `std::os::neoplutarch` uses are read per binary, by name. A test requires every syscall
the PAL manifest allows to be in one of the two.

## The allow-list: `tools/xtask/data/syscall-probes.tsv`

46 entries, five fields each (syscall, program, scenario, when, reason). An entry that matches nothing fails the
check. Every entry was confirmed from source by the reviewer (relays 942 item 5 and 964).

- **25 deliberate probes or ENOSYS assertions**: the shell's stdio probe, the record guard's file replace, the WM's
  pointer route (ADR-074 fallback), Arthur's sized READY (OT-133 fallback), the net-info kill-switch scenario,
  `mount_authority`'s ENOSYS sweep by number, and the raw socket calls asserted ENOSYS on a `net-dial-cap` kernel.
- **`when`.** The WM's four `SYS_TRY_*` entries hold only for a build without `atrium-apps` and `arthur-contained`
  (the only constructors of the links that reach those calls), so a build with either on a kernel without the
  syscall is still reported.
- **16 entries for the three C0 scenarios** (`std_real_smoke`, `std_entropy`, `std_sealed`): std without the thread
  runtime, by design. The note records, per call, how std handles the failure.
- **Counted prefixes.** `SYS_THREAD_*#6` and `SYS_FUTEX_*#2`: the entry must allow exactly that many distinct
  syscalls. A syscall added to the family later changes the count and fails the check, with the names printed,
  until someone has looked.
- **5 entries marked `KNOWN DEFECT`**, four scenario groups whose program relies on a syscall its kernel lacks:
  `mount_authority` (handle info), `exit_codes_bounded` (yield, init and worker), `kill_ready_in_kernel` (yield),
  `desktop_apps_reuse_boot` (futex wait). Seat K's PR (`claude/scenario-syscall-closure-fixes`) fixes the scenarios
  and removes these five lines. **This PR lands first**; a stale entry fails, so the order matters.

## Limits (in the note)

- Methods are matched by name, with a module-in-sight rule. A method of a library module the program never names,
  reached only through a value handed to it, is missed.
- Function pointers in library statics are not followed. Macros are not expanded. Registry crates are taken to make
  no syscalls.
- For std binaries the base is everything std can issue; a per-binary reading is done only for
  `std::os::neoplutarch`.
- `phase3_aarch64_virtio_barrier_lane` is skipped (its own kernel and programs). `NEO_TEST_EXTRA_FEATURES` and the
  bare-metal extras are not modelled.

## Prior art

No survey: this is a check of this repository's own build tables against its own sources, not a feature with an
upstream. The method (close the features, apply `#[cfg]`, match against the dispatch table) follows Seat D's two
per-scenario tests on `claude/k1-dial-socket-lineage` and `backup/k0-netdial-holders`, generalised.

## Weakened

Nothing. No test, budget, timeout or guard is loosened. The test-weakening guard is clean.

## Evidence

- Design and as-built: `Plans/NOTE-2026-12-13-scenario-syscall-closure-check.md`.
- Reviews: relay 942 (`Plans/RETURN-2026-12-13-scenario-syscall-closure-chad.md`, six of seven pass; the one fail,
  refusal detection, is fixed here) and relay 964 (narrow re-check, all closed, cleared at `fec2052de`).
- Close-gate satisfied on `fec2052de`; 311 xtask tests pass; the check is clean over main (610 scenarios, 350
  program builds). Cost: about 35 to 50 s added to the host test job.
- Five deliberate breakages of the check each fail a test; the kernel parser refuses five mutated dispatch tables.
- Head, PR run and close-gate after the final rebase: FILL IN AT OPEN.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AF7X2ND4npNFRxA5WQ4hes
