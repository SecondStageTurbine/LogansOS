<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: design for a check that a syscall accepts the handle kind a scenario gives it

Seat P, 2026-12-13, for the PM. Design only; nothing is built. It extends the scenario syscall-closure check
(`Plans/NOTE-2026-12-13-scenario-syscall-closure-check.md`) and would land after that check's PR, not in it. It
starts from Seat D's list, `Plans/NOTE-2026-12-13-cfg-in-syscall-bodies-seatd.md`.

## The miss

#235's second boot: `net_socket_lineage_off` failed T9 with code 25. The leg closes a dial capability
(`sys_close(FileHandle(z.0.0))`, neo-init `main.rs:9178` at `d5000293e`) and checks the result. `SYS_CLOSE` is
compiled in that kernel, so the existing check is satisfied. But inside `sys_close_impl` the arm that accepts
`Handle::NetDial` is under `#[cfg(feature = "net-dial-public-only")]`, which neither lineage kernel has, so the
close answered `EBADF`. The fix (`787b1d2d0`) widens that `cfg`.

The class: **the syscall exists, and refuses this handle kind in this kernel.**

## 1. How the pair is declared, so that it cannot go stale

Seat D's point stands: the kind cannot be recovered by reading the leg. The line above is the proof: the leg wraps
a dial capability as a `FileHandle` to pass it to `sys_close`, so even the types say "file".

**The declaration is code in the program, next to the call, not a table elsewhere.** A libneo macro that expands to
nothing at run time:

```rust
libneo::kernel_accepts!(SYS_CLOSE, NetDial);
if sys_close(FileHandle(z.0.0)) != 0 { return Err(25); }
```

Why this form:
- **It lives and dies with the leg.** It sits in the same function, under the same `#[cfg]` and `if cfg!(..)`. The
  check reads it with the scanner it already has, so a leg that a build configures out takes its declaration with
  it, and a scenario's pairs are exactly those of the programs and features it builds. There is no per-scenario
  list to keep in step with the scenario table.
- **The compiler checks its names.** The macro refers to `libneo::SYS_CLOSE` and to a `HandleKind::NetDial`
  constant, so a misspelt or removed syscall or kind fails the user build, not just the host check.
- **Better still where a typed wrapper exists.** `NetDialCap::close(self)` in libneo, with the declaration inside
  it, makes the call itself the declaration: a leg that closes a dial capability through it cannot forget. The
  check attributes the pair to every program that reaches that function, by the same reachability it uses for
  syscalls. I would add such wrappers for the kinds legs close or send on today (dial capability, TCP socket,
  listener, process, buffer) and keep the bare macro for the rest.

**Staleness rules the check enforces.**
1. A declaration whose syscall the program cannot call in that build (by the existing user-side reading) fails:
   the leg changed and the declaration stayed.
2. A declaration whose kind is not a variant of the kernel's `Handle` enum fails.
3. A declaration that no scenario's build reaches fails (as a stale allow-list entry does).

**What cannot be enforced:** a leg that checks a result and declares nothing. Nothing in the source says which
calls a leg "checks". The typed wrappers shrink this (the common closes declare themselves); beyond them it is a
review item for a new scenario, and the note for scenario authors says so. I would also flag, as a warning in the
check's output and not a failure, a `FileHandle(` built from another handle type's inner field, since that cast is
how this one hid.

## 2. What the check decides from the kernel source, and what it cannot

For a declared pair (syscall, kind) and a scenario kernel:

1. Find the syscall's dispatch arm and the function it calls (`SYS_CLOSE => sys_close_impl(..)`); the existing
   parser already has the arm.
2. Apply `#[cfg]` and `if cfg!(..)` for that kernel's feature closure to that function and to the helpers it calls
   by name in `syscall.rs` and `sched/process.rs`, to a fixed depth (Seat D's list needed two levels). Where a
   helper has several `#[cfg]` variants (`closes_object` has three), exactly one survives.
3. In what survives, collect every place that sorts handles by kind: a `match` arm, a closure's `match`, a
   `matches!(h, Handle::A { .. } | Handle::B { .. })`.
4. Decide:
   - **accepted**: some surviving arm names `Handle::<Kind>` and its body is not a refusal;
   - **refused**: the kind is named only in refusing arms, or is not named and every fall-through refuses;
   - **cannot tell**: anything else. This is reported as a problem, not passed.

A **refusal** is a body that is only `false`, an errno constant, `return <errno>`, or `Err(<errno>)`, after `cfg`,
in any wrapping (the same normalisation the ENOSYS-arm rule uses). `matches!` is an accept list: a kind in it is
accepted, a kind not in it falls through to `false`.

**Cannot decide, by design:**
- **Refusals by argument value.** `sys_close_impl` returns `EBADF` for slot 0 or 1 before it looks at the kind
  (Seat D's "slots 0 and 1" row). The check sees kinds, not slot numbers.
- **Which error comes back.** Seat D's `SYS_SOCKET_SEND` row (a dead TCP handle gives `ENOSYS` in the off kernel,
  `EBADF` in the on kernel) is a difference in the refusal's code. The check says accepted or refused, nothing
  finer. A leg that asserts a particular errno is not covered.
- **Rights and state.** A kind can be accepted and the call still fail on rights, on a revoked handle, on quota.
- **Deeper callees** (the TCP stack, IPC internals) and gates on struct fields, as in Seat D's scan.
- **Kind decided by a lookup helper's return type** rather than a `match` on `Handle` is read only if the helper is
  within the depth and has such a `match`; otherwise "cannot tell".

## 3. A `match` on handle kind with cfg'd arms and a cfg'd fall-through

`sys_close_impl` is the model case, at `d5000293e`:

```rust
let removed = process::close_handle(&proc, fd, |h| match h {
    Handle::File { .. } | Handle::Channel { .. } => true,
    #[cfg(feature = "net-dial-public-only")]
    Handle::NetDial { .. } => true,
    #[cfg(feature = "pipe")]
    Handle::Pipe { .. } => true,
    other => closes_object(other),
});
```

- **cfg'd arms.** Each arm's `#[cfg]` is evaluated for the kernel; a dropped arm does not exist. In a lineage
  kernel the `NetDial` and `Pipe` arms are gone.
- **The fall-through.** `other => closes_object(other)` is a binding arm whose body is a call to a helper: the
  check follows the helper. `closes_object` has three definitions under `#[cfg]`; the one that survives in a
  lineage kernel is `fn closes_object(_: &Handle) -> bool { false }`: a refusal for every kind. With
  `close-object-handles` it is a `matches!` list instead, and the kinds in the list are accepted.
- **A fall-through that is itself cfg'd** (`#[cfg(..)] _ => true` beside `#[cfg(not(..))] _ => false`): one
  survives and is read as above.
- **A fall-through that accepts** (`_ => true`, or a body that is not a refusal and not a followed call): every
  kind not named is accepted.
- **A fall-through the check cannot read** (a call to something outside the depth, a body with its own logic):
  "cannot tell" for every kind not named, reported as a problem. That keeps the check from passing what it did not
  understand.
- **Several matches in one body.** `sys_close_impl` has a second, on the result (`Ok(Handle::NetDial { .. }) =>
  0`, also cfg'd). A kind must be accepted by the match that guards the operation; the check requires that no
  surviving match refuses it, so a kind accepted by the predicate and then turned into an error by the result
  match is refused.

## 4. Known answer

- **On #235's head `d5000293e`**, with `kernel_accepts!(SYS_CLOSE, NetDial)` at T9 in neo-init's lineage test
  (built for `net_socket_lineage`, `net_socket_lineage_up` and `net_socket_lineage_off`): the check must report
  `SYS_CLOSE` refusing `NetDial` in both lineage kernels (`neo-test-net-socket-lineage` and
  `neo-test-net-socket-lineage-off`; neither closes over `net-dial-public-only`), naming the leg's line and the
  `#[cfg]` that dropped the arm.
- **On the fix `787b1d2d0`**: nothing. The arm's `cfg` is `any(net-dial-public-only, neo-test-net-socket-lineage,
  neo-test-net-socket-lineage-off)`, so it survives in both, and the result match's arm likewise.
- **Controls from Seat D's list**, as fixture tests rather than declarations in real legs: `SYS_CLOSE` of a
  `Process` handle is refused without `close-object-handles` and accepted with it; `SYS_CLOSE` of a `TcpSocket` is
  refused in every kernel (no arm, and the fall-through refuses).

The known answer needs the declaration added to the K1 leg. That is one line in Seat D's scenario and should be
Seat D's commit, or mine with Seat D's agreement.

## 5. Allow-list, cost, order

- A pair the scenario means to be refused (a leg that asserts `EBADF`) is declared with the other macro,
  `kernel_refuses!(SYS_CLOSE, TcpSocket)`, and the check requires the refusal. No allow-list file is needed: the
  expectation is in the leg.
- "Cannot tell" has no allow-list either at first. If real legs hit it, the answer is to teach the check that
  shape or to say in the note that it is out of reach, case by case.
- It reuses the kernel parser, the feature closure, the `cfg` scanner and the user-side reachability. New code: the
  macro and wrappers in libneo, the handle-sort reader, the three staleness rules.
- It is a follow-up PR to the syscall-closure check (which must land first), full-alone because it changes xtask.
  The libneo macro touches userland, so that PR is kernel-adjacent and takes a cross-family review of the reader's
  soundness: the question to put is "can it say accepted for a kind the kernel refuses".

## 6. The PM's answers (2026-12-13) and the migration list

1. **Both**: the macro, and typed wrappers in libneo, which is where the declaration becomes automatic.
2. **The cast** (a `FileHandle` built from another handle type's field) is a **warning** in the first version. It
   becomes a failure in a later commit, once the wrappers exist and the legs below have moved to them.
3. **Seat D** adds the declaration to K1's T9, on this macro, after K1 lands. Until then the known answer uses a
   fixture copy of the leg, as the controls do.

Build order: after the retry-visibility change. The review's first question: can the check say "accepted" for a
kind the kernel refuses.

**Closes that go through the cast today.** `sys_close` takes a `FileHandle`; each line below wraps something else,
or a bare number, as one. Found with `grep -rnE "FileHandle\(" userland/*/src | grep close`, leaving out the plain
`FileHandle(fd)` forms; on main at `b989a75db`, and on #235's head `d5000293e` for K1.

Result **checked** (these are the ones the check is for):

| Where | What is closed | Checked how |
|---|---|---|
| `userland/fetch-broker/src/main.rs:124` | `ROOT_DIAL`, the broker's root dial capability | `!= 0` fails |
| `userland/neo-init/src/main.rs:10542` | a handle index in a refusal sweep | must be `EBADF` |
| `userland/neo-worker/src/stdio_probe.rs:120`, `:161` | slots 1 and 2 (pipe ends) | `!= 0` fails |
| K1, `userland/neo-init/src/main.rs:9178` at `d5000293e` | the dial capability `z` (T9) | `!= 0` fails: the miss |
| K1, `main.rs:11277` at `d5000293e` | a handle index in a refusal sweep | must be `EBADF` |

Result **ignored** (`let _ =`): not a failure today, but each is a handle that stays open if the kernel refuses the
kind, so they move to the wrappers too:

| Where | What is closed |
|---|---|
| `userland/libneo/src/lib.rs:1285`, `:1346` | a scope handle |
| `userland/neo-arthur/src/main.rs:2865` | a grantable handle |
| `userland/neo-init/src/desktop_session.rs:5068` | a handle unpacked from a word |
| `userland/neo-init/src/desktop_session.rs:5161`, `:6596`, `:6685` | a file-like field of another type |
| `userland/neo-init/src/desktop_session.rs:5382` | a runtime handle |
| `userland/neo-init/src/desktop_session/editor_launch.rs:147` | a launch handle |
| `userland/neo-init/src/main.rs:6011`, `:6340` | `memory_child` |
| `userland/neo-shell/src/main.rs:642` | a table entry's handle |
| K1, `main.rs:9158` | the dial capability `y4` |
| K1, `main.rs:9197`, `:9242`, `:9275` | TCP listeners (Seat D: never closable by `SYS_CLOSE`, in any kernel) |
| K1, `main.rs:9489`, `:9490` | the two ends of a channel |

I have not checked the kind of each ignored one beyond what the name says; the migration reads each as it moves it.

## 7. As built (2026-12-13)

In `tools/xtask/src/syscall_closure.rs`, part of `cargo xtask syscall-closure` and of its host test. Where this
section and the design above differ, this section is right.

- **The declaration.** `libneo::kernel_accepts!(SYS_X, Kind)` and `kernel_refuses!`, each expanding to a constant
  of `(u64, KernelHandleKind)`, so the compiler checks both names. `KernelHandleKind` lists the kernel's `Handle`
  variants; a host test holds the two lists equal.
- **Wrappers are free functions, not `close` methods:** `sys_close_net_dial(NetDialCap)` and
  `sys_close_process(ProcessHandle)`, and `sys_channel_close` now carries its declaration. The check finds calls by
  name, and a method called `close` would be reached by any `.close()` in a program. The fetch broker's close of
  its root dial capability is the first real use (`userland/fetch-broker/src/main.rs`).
- **A declaration is not a call.** Its `SYS_X` is left out of what the program is taken to call. Without that the
  first staleness rule could never fire (found by its own test).
- **The verdict.** The check starts at the functions the syscall's dispatch arm calls, in `syscall.rs`, and reads
  every `match` with a `Handle::<Kind>` arm and every `matches!` over one. A match whose patterns are wrapped
  (`Ok(Handle::..)`) sorts what the operation returned; the others decide whether it is allowed. A kind is
  **accepted** when some deciding sort accepts it and no result sort refuses it by name; **refused** when none
  accepts it; **cannot tell** otherwise, which is a failure. A fall-through that calls a helper with the handle is
  followed into the helper (two levels), which must be `true`, `false` or a sort.
- **Staleness.** A declaration whose syscall the program cannot call, a kind the kernel does not have, and a
  declaration in a program's own source that no scenario's build reaches each fail. A declaration inside a libneo
  wrapper nobody calls yet is not stale.
- **The cast** is a warning: `cargo xtask syscall-closure` prints one line for each `FileHandle(x.0)` and does not
  fail. 28 on main today.
- **Scanner fix this needed.** A configured-out `match` arm with a struct pattern (`Handle::NetDial { .. } => ..`)
  left its `=> body` behind, so every kind looked accepted. `#[cfg]` now removes the whole arm, through `|`, a
  guard and `=>`. The syscall check had the same scanner; there the effect was only to count a configured-out
  arm's calls, the safe direction.

**Known answer, as run.** With the real `syscall.rs` and `kernel/Cargo.toml` at each commit: at `d5000293e`,
`SYS_CLOSE` of `NetDial` is refused in `neo-test-net-socket-lineage` and `neo-test-net-socket-lineage-off` and
accepted in `neo-test-fetch-broker`; at `787b1d2d0` it is accepted in all three. The tests keep `sys_close_impl`
and `closes_object` from both commits as fixtures (`tools/xtask/src/fixtures/`) and run a fixture copy of the T9
leg through the whole check: one finding naming both lineage scenarios before, none after.

**Where it can say "accepted" for a kind the kernel refuses** (the review's first question):
1. **Acceptance on a side path.** `sys_close_impl` accepts a `NetDial` in slot 1 through its own `matches!`, under
   its own `cfg`. The check counts a kind as accepted if any deciding sort accepts it; it does not know that sort
   guards only one slot. A kind accepted only on such a path, and refused on the main one, reads as accepted.
2. **A fall-through with logic.** A fall-through whose body is neither a refusal nor a followed call counts as
   accepting every unnamed kind. If that body refuses some kinds by rights or state, the check does not see it.
3. **Refusals outside `syscall.rs`**, or deeper than two helpers, are not read: the check then says what the part
   it read says.
4. **A second handler.** If the dispatch arm calls several functions of `syscall.rs`, their sorts are pooled.
