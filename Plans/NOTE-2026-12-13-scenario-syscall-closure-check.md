<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: a host check that a scenario's programs only call syscalls its kernel compiles

**Status:** design, before the build. Seat P, 2026-12-13, for the PM.
**Read first:** Seat D's two per-scenario tests, `d124e2ce3` (K1, `claude/k1-dial-socket-lineage`) and `177659586`
(K0, `backup/k0-netdial-holders`).

## The defect class

A syscall exists in a kernel only if its dispatch arm in `kernel/src/arch/x86_64/syscall.rs` is compiled, and each
arm is behind a `#[cfg(any(feature = ...))]` list. A scenario's kernel is built with `neo-test` plus the scenario's
one feature; whether an arm is in it depends on that feature's closure in `kernel/Cargo.toml`. The user programs that
call the syscall are in other crates, built with other features. Nothing ties the two together.

Twice on 2026-12-13 a PR's first full run failed this way: #215 (a test stage called handle-info on the product
kernel) and #235 (K1's worker read "no such syscall" as "not a dial capability" and the scenario hung four times).
Seat D's fix adds a test per scenario that names the syscalls by hand. This note is the general check.

Measured on `main` (`0ac95f9ee`+): 131 syscall constants, 134 dispatch arms, 614 scenarios. 56 syscall numbers are
compiled in every scenario kernel; the other 75 depend on the scenario. So the exposure is real and wide.

## What the check decides

For every scenario S:

- **K(S)**, the syscall numbers its kernel compiles;
- **U(S)**, the syscall numbers its user programs may call, as built for S;
- every number in **U(S) minus K(S)** is a finding, reported as
  `scenario, program, syscall name and number, where it is called from`, unless the allow-list covers it.

It runs as `cargo xtask syscall-closure` and as a host test in xtask, so it is in the push CI's host job. No kernel
build, no QEMU.

## K(S): the kernel side (exact)

1. Parse `[features]` in `kernel/Cargo.toml` and take the closure of what the harness really passes for S. Today
   that is `neo-test`, the scenario's `feature` and the default features; the check calls the same function the
   harness uses to build that list, so the two cannot drift.
2. Parse the `pub const SYS_*: u64 = N;` items in `syscall.rs` with their `#[cfg]`.
3. Parse the arms of `syscall_dispatch`'s `match num { ... }` with their `#[cfg]`.
4. A number is in K(S) when an arm naming its constant is compiled and the constant is compiled.

This half is exact: it evaluates the same predicates the compiler does, over a syntax that is regular (an attribute,
then `SYS_A | SYS_B =>`). The parser refuses, loudly, anything in the match it does not recognise, so a new arm shape
fails the check instead of being skipped.

**The catch-all trap (Seat D).** If a constant is compiled out and an arm that names it is not, `SYS_X => ...` is no
longer a constant pattern: it is a binding that matches every number, and every syscall below it is unreachable. The
check reports, for every scenario kernel (and for the default and product feature sets), any arm that is compiled
while a constant it names is not. It also reports an arm whose pattern is a lower-case name other than `_`. On
`main` today this finds nothing; it is there so it stays that way.

## U(S): the user side (an over-approximation, on purpose)

"May call" means: after `#[cfg]` is applied for the features S builds the program with, the syscall is reachable in
the source. It is a superset of what runs. That is the right direction for a gate: a miss is a hung scenario, a
false alarm is an allow-list line with a reason.

**Which programs, with which features.** The four programs every scenario builds (`neo-init`, `neo-worker`,
`neo-shell`, `neo-arthur`), with the feature lists `build_user_with_feature` computes from the scenario's
`user_feature`. That function is a 900-line `match` today; the build moves its four lists into a pure function
(`user_feature_plan`) that both the build and the check call. Same lists, one source.

**Features across crates.** A program feature can turn on a library's feature (`"libneo/atrium-launch"`), and an
optional dependency. The check resolves features the way cargo does for these crates: per crate, default features
unless turned off, `dep/feature`, `dep:name`, and the union over everything that depends on the crate in this build.
Only path dependencies inside `userland/` are followed; registry crates make no syscalls.

**Applying `#[cfg]` to source.** A small Rust-aware scanner (comments, strings and raw strings skipped; brackets
matched) finds each `#[cfg(...)]` and `#![cfg(...)]`, evaluates it against the crate's resolved features, and blanks
what it governs when false: the item, statement, block, match arm or field that follows. `mod x;` under a false cfg
drops the file. Predicates it cannot evaluate (`target_os`, `debug_assertions`) count as true; `test` is false.
`cfg!(...)` in an expression is not evaluated: both branches count as reachable.

**Finding the calls.** Through libneo's wrappers, as the PM says:

1. In `libneo` (as cfg-applied for this build), every function is mapped to the `SYS_*` constants it names and the
   other libneo functions it names. The closure of that gives, per function, the syscalls it can reach.
2. In the program crate and the other `userland/` libraries it links, every name used in cfg-applied code is looked
   up: a `SYS_*` constant used directly counts (neo-init has a few of its own), and a libneo function name counts
   with everything it reaches.
3. In the program crate itself, all cfg-applied code counts as reachable. (Its dead code is already kept out by
   `-D warnings` under each feature set.) In library crates only what is reachable by name from the program counts,
   because a program uses a small part of each library.

Names are matched as identifiers, not resolved as paths or types. Two functions with the same name in two libraries
are both taken. That can only add findings, never hide one.

**Calls behind a runtime condition.** They count. The #235 failure was exactly that: a call made on one branch. If a
program calls a syscall only when something at run time says the kernel has it, that is a probe, and it goes on the
allow-list with its reason.

## What it does not see (stated, so nobody relies on it)

- **Programs with real `std`** (`std-real-smoke` and the browser stack). Their syscalls go through the std overlay
  and `neo-std-pal`, and the harness already checks their syscall sites in the built ELF
  (`verify_std_real_syscall_sites`). A second stage of this check can cover them from the same two source files.
- **The extra staged programs** (`fetch-broker`, `fault-probe`, the terminal, editor and Files apps) in the first
  version. They are added by listing them with the scenarios that stage them; the machinery is the same.
- **A syscall whose arm is compiled but whose body returns `ENOSYS`** under some feature. The check is about the
  dispatch arm, as the two failures were.
- **Kernel-side tests** that call `syscall_dispatch_for_test` with a number.
- **A syscall number written as a literal**, or computed. The check reports any `syscallN(` call in user code whose
  first argument is not a `SYS_*` name, so there are none it silently skips.

## The allow-list

`tools/xtask/data/syscall-probes.tsv`, one line per entry:

```
<syscall name>	<program, or * for any>	<scenario name, a prefix ending in *, or *>	<reason>
```

Rules, enforced by a host test:

- The reason is required and must say why the program is correct when the syscall is absent (for example "falls back
  to the RDTSC seed when SYS_GETRANDOM answers ENOSYS; libneo/src/lib.rs getrandom").
- **An entry that matches nothing fails the check.** A stale entry cannot linger and hide a later regression.
- An entry cannot be `* * *`: at least the syscall and one of program or scenario must be named.

libneo already has a handful of deliberate fallbacks (its comments say "ENOSYS without the kernel's `net-info`" and
the like). Those are the first entries. I expect the first run over `main` to show whether the list stays short. If
it does not, that is a finding about the design, and I will report it instead of padding the list.

## Keeping false alarms out, so the check is not ignored

- **Report by cause, not by scenario.** One missing syscall can hit hundreds of scenarios. The output groups them:
  `SYS_X: called by neo-worker via libneo::foo; absent in 212 scenario kernels (first: a, b, c ...)`, with the
  arm's feature list printed, so the fix (add the scenario's feature to the arm, or drop the call) is one edit.
- **Name the path.** Every finding prints how the program reaches the syscall (program file and line of the name,
  then the libneo functions between). A finding that cannot show a path is a bug in the check and is printed as
  such.
- **Two self-checks on the check.** (a) A known-answer test: fixture crates with a wrapper behind a feature, a call
  behind a cfg'd module, a probe, and the catch-all trap, each with the expected finding. (b) The two real failures:
  with Seat D's fix reverted in a fixture copy of the arm's cfg, the check must report K1's three syscalls for both
  lineage kernels, by name.
- **The cfg scanner is checked against the compiler once, by hand, and the result reported.** For a few
  (program, feature set) pairs I will compare the scanner's surviving function names with
  `rustc -Zunpretty=expanded`. That comparison needs a target build, so it is a one-off for the report, not part of
  the host test.
- **It fails only on what it can prove by its own rule.** Anything it could not parse (an arm, a cfg predicate, a
  `Cargo.toml` shape) is an error that names the file and line, never a silent pass and never a guess.

## Build order

1. Extract `user_feature_plan` from `build_user_with_feature` (no behaviour change; a test pins a sample of
   scenarios' lists before and after).
2. The kernel side and the catch-all trap, with tests.
3. The cfg scanner and the feature resolver, with tests.
4. The user side, the allow-list, the grouped report.
5. Run over `main`; report every hit as a real defect or an allow-list entry with its reason.

## As built (2026-12-13): what changed from the design above

The check is `cargo xtask syscall-closure` (`tools/xtask/src/syscall_closure.rs`), and the host test
`every_scenario_kernel_compiles_the_syscalls_its_programs_call` runs the same thing in `cargo test`. Running it over
`main` changed six points of the design. Where this section and the text above disagree, this section is right.

1. **The allow-list has a fifth field, `when`.** It is `-` or `!feature[,!feature]`: the entry holds only for a build
   of the program with none of those features. It exists for calls that are compiled in every build but can only run
   with a feature (the WM's `SYS_TRY_*` calls run only on a `Link` whose constructors need `atrium-apps` or
   `arthur-contained`). Without `when`, such an entry would also hide the real miss: a build with the feature on a
   kernel without the syscall.
2. **`if cfg!(..)` is read.** `if cfg!(p) { A } else { B }`, `if !cfg!(p)`, and a false `cfg!(p) && ..` drop the
   branch the build cannot take. Any other use of `cfg!` leaves the code live.
3. **A free function of the program that nothing names is dropped**, repeatedly, so a helper whose only caller was
   configured out does not count. Methods, `main`, and exported or handler functions always stay.
4. **A trait method is reached with its type**, when its module is in sight: `Drop` and `Display` run without being
   named. **A library's item-level macro calls are roots** (`register_custom_getrandom!(neo_getrandom)`).
5. **A kernel arm whose body is only `ENOSYS` is not a handler, however it is written** (relay 942 item 1): bare
   (`#[cfg(not(feature = "net-info"))] SYS_NET_IF_STATUS => ENOSYS`), in a block or parentheses, after `return`,
   or by path, decided after `#[cfg]` is applied to the body for that kernel. Its number counts as not compiled. A
   body that does anything else is a handler. A bound pattern, `n @ (SYS_A | SYS_B)`, is read.
6. **Raw calls.** The entry points are libneo's `rawN` and the PAL's `syscallN`. A literal number is a call of that
   number, reported under the constant with that number (or `SYS_0x..` when this build has none). A number that is
   neither a `SYS_*` name nor a literal is a problem and fails the check. An `asm!` with a `syscall` instruction
   must name a `SYS_*` constant inside it.

A reason that starts `KNOWN DEFECT` marks an entry that is not a probe: the scenario is wrong, the entry keeps the
check green meanwhile, and it must go when the scenario is fixed (a stale entry fails the check).

**Limits that remain.**
- Method calls are matched by name. The module-in-sight rule keeps `x.lock()` on one type from counting as another
  module's `lock`; the cost is that a method of a library module the program never names, reached only through a
  value handed to it, is missed.
- A function pointer stored in a library `static` and called through it is not followed.
- Macros are not expanded (relay 942 item 3). A call that exists only in a macro's expansion is seen where the
  macro is defined, if that is first-party source the check reads (a `macro_rules!` body is scanned as code, and its
  names count where it is defined), and not at all if a procedural macro or a registry crate's macro writes it.
- Registry crates are taken to make no syscalls.
- The programs checked are the four every scenario builds (neo-init, neo-worker, neo-shell, neo-arthur, with the
  features `user_feature_plan` gives them) and the no_std programs `staged_programs` lists: `fetch-broker` and
  `fetch-content` for `fetch_broker`, and the fault probes for the `ring3_fault_*` scenarios. The desktop apps are
  modules of neo-worker, so they are covered there.
- The std-linked programs are read from the std overlay, not from their own source (next section).
- `phase3_aarch64_virtio_barrier_lane` is skipped: it builds neither this kernel nor these programs.
- `NEO_TEST_EXTRA_FEATURES` and the bare-metal extras are not modelled: the check is of the gate's builds.

**Known answer.** On `claude/k1-dial-socket-lineage` before its fix (`1240b32ca`) the check, with this allow-list
and no other change, reports five findings: `SYS_HANDLE_INFO` and `SYS_SCHED_YIELD` in neo-init and neo-worker and
`SYS_TRY_RECV` in neo-worker, each for `net_socket_lineage`, `net_socket_lineage_up` and `net_socket_lineage_off`.
Those are the three syscalls of #235's hang. On the fix (`d124e2ce3`) it reports none.

## The std-linked programs (2026-12-13)

`std-real-smoke`, `browser-app` and the Servo, Stylo, SWGL, WebRender, layout, script, cxx and mozjs smokes link std
through the overlay. `std_real_bins_for` says which binaries each of 23 scenarios stages.

**The two checks that already exist, and what this one adds.**
- The A4 gate (host; `neo-std-pal`'s `build.rs` and `ot61_c05_tests`) is lexical: the std overlay and the PAL name
  only syscalls in `tools/ot61-pal-manifest.toml`, each constant equals the kernel's number, and there is one
  trampoline per file.
- The ELF backstop (run when a scenario builds a std binary, so in the QEMU jobs) disassembles the binary: every
  `syscall` instruction sits in one of the two trampolines.
- Both compare against the kernel source's whole table. Neither knows which arms a scenario's kernel compiles. A
  syscall can be listed, correctly numbered, issued only from the trampoline, and still answer ENOSYS in the kernel
  a scenario stages the program on. That is the only thing this check looks at.
- They catch what this one cannot: a syscall site outside the layer (third-party asm, a build script), a wrong
  number, an unlisted syscall. This check relies on them: it reads the overlay because they guarantee nothing else
  in a std binary can issue a syscall.

**How a std binary is read.** Every manifest syscall is issued from one file, `neoplutarch_rt.rs`. Its functions
are split in two:
- the base: functions std itself uses (threads, futex, clock, files, the allocator, random, the process id). Any
  Rust code reaches these through ordinary std, so every std binary is taken to call all of them;
- functions only `std::os::neoplutarch` uses (Atrium buffers, the channel calls, input focus). Only first-party code
  names that module, so these are read per binary, by name, from its root file, its modules and the first-party
  crates it depends on, with every `#[cfg]` taken as on.

A test requires every manifest syscall to be in the base or behind an os function some binary names, so a syscall
added to the manifest cannot go unread.

**What it finds on main.** No binary names an Atrium, channel or input function on a kernel that lacks it. The base
gives one group: `std_real_smoke`, `std_entropy` and `std_sealed` stage std binaries on kernels without
`browser-runtime`, so the thread, futex, clock and yield calls are not compiled there (and the process id and
handle info on the first two). These are the C0 scenarios: std without the thread runtime, by design. They are in
the allow-list, per scenario.

**Is each of those handled on purpose, or only tolerated?** Read from the overlay, per call:
- `SYS_THREAD_SET_TLS` (the one that could have been a silent startup dependence): it is not called at startup.
  `tls::current_tcb` uses a static block until FS is installed, and the only caller of
  `tls::ensure_initial_installed` is `Thread::new` (a spawn). Its doc says what a failure means ("the process must
  stay single-threaded"), and `Thread::new` returns the errno as an `io::Error`. So is the create itself, and
  std-real-smoke asserts `thread::Builder::spawn` is `Unsupported`. The other thread calls follow a successful create.
- `SYS_FUTEX_WAIT`/`WAKE`: issued by a contended lock or a park. A process that cannot spawn has one thread.
- `SYS_CLOCK_GETTIME`: `Instant::now` panics with "no monotonic clock" when it fails: a deliberate loud failure.
  The four binaries take no time.
- `SYS_SCHED_YIELD`: `thread::yield_now` ignores the result.
- `SYS_PROCESS_SELF`: `process::id` panics with "no pids on this platform" without it. `std_sealed`, whose binary
  asks for its pid, has a kernel that compiles it.
- `SYS_HANDLE_INFO`: `std::fs` asks it for a RootDirCap and refuses the open with `PermissionDenied` when there is
  none; std-real-smoke asserts that.

**A counted prefix in the allow-list.** The syscall field may be `SYS_THREAD_*#6`: the six syscalls that start
`SYS_THREAD_`. The number is how many distinct syscalls the entry allowed when it was written. If it comes to match
any other number (a syscall added to the family later), the check fails and prints the names, until someone has
looked and written the new count. A prefix needs more than `SYS_` and stands for at least two.

**Limit.** The base is everything std itself can issue, for every std binary. A std binary that only some scenarios
give threads to cannot be told apart from one that needs them everywhere; the allow-list entry is per scenario.
